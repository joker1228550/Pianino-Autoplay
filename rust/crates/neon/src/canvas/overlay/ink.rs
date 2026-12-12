//! Native-size premultiplied coverage. Only a new text mask needs a larger
//! raster. The keyboard, strings and all unchanging geometry survive a tick.
use super::*;
use crate::{hud::over, layer::Dib};

pub(super) struct HudFace<'a> {
    pub pixels: &'a mut [u32],
    pub width: i32,
    pub height: i32,
    pub scale: f32,
    pub letters: &'a mut Letters,
}
pub(super) const WHITE_INK: u32 = 0xf5faff;
pub(super) const DIM: u32 = 0xb8c9df;
pub(super) const AQUA: u32 = 0x68ecff;
pub(super) const CORAL: u32 = 0xff546d;

#[derive(Clone, Copy)]
pub(super) struct Paint(pub u32, pub u32, pub u32);
pub(super) fn flat(color: u32) -> Paint {
    Paint(color, color, 255)
}
pub(super) fn wash(color: u32, alpha: u32) -> Paint {
    Paint(color, color, alpha)
}
pub(super) fn fade(top: u32, bottom: u32) -> Paint {
    Paint(top, bottom, 255)
}

impl HudFace<'_> {
    pub fn shape(&mut self, rect: [f32; 4], radius: f32, fill: Paint) {
        self.draw(rect, radius, fill, 0.);
    }
    pub fn glow(&mut self, rect: [f32; 4], radius: f32, fill: Paint, blur: f32) {
        self.draw(rect, radius, fill, blur);
    }
    // Signed distance to a rounded box at physical pixel centres. A linear
    // one-pixel coverage ramp handles fractional boundaries at every zoom.
    fn draw(
        &mut self,
        [x, y, w, h]: [f32; 4],
        radius: f32,
        Paint(from, to, alpha): Paint,
        blur: f32,
    ) {
        if w <= 0. || h <= 0. {
            return;
        }
        let s = self.scale;
        let (l, t, r, b) = (x * s, y * s, (x + w) * s, (y + h) * s);
        let rad = (radius * s).min((r - l).min(b - t) * 0.5);
        let blur = blur * s;
        let pad = blur + 0.5;
        let x0 = ((l - pad).floor() as i32).clamp(0, self.width);
        let x1 = ((r + pad).ceil() as i32).clamp(0, self.width);
        let y0 = ((t - pad).floor() as i32).max(0);
        let y1 = ((b + pad).ceil() as i32).min(self.height);
        let cx = (l + r) * 0.5;
        let hw = (r - l) * 0.5 - rad;
        for row in y0..y1 {
            let py = row as f32 + 0.5;
            let dy = (t + rad - py).max(py - b + rad);
            let rgb = if from == to {
                from
            } else {
                mix(
                    from,
                    to,
                    ((py - t) / (b - t) * 255.).clamp(0., 255.) as i32,
                    255,
                )
            };
            let base = row * self.width;
            for (i, pixel) in self.pixels[(base + x0) as usize..(base + x1) as usize]
                .iter_mut()
                .enumerate()
            {
                let dx = ((i as i32 + x0) as f32 + 0.5 - cx).abs() - hw;
                let d = if dx > 0. && dy > 0. {
                    (dx * dx + dy * dy).sqrt()
                } else {
                    dx.max(dy)
                } - rad;
                let coverage = if blur > 0. {
                    let k = (1. - d.max(0.) / blur).max(0.);
                    k * k
                } else {
                    (0.5 - d).clamp(0., 1.)
                };
                if coverage > 0. {
                    *pixel = over(*pixel, rgb, (coverage * alpha as f32 + 0.5) as u32);
                }
            }
        }
    }
    // Runner images can have system font smoothing disabled. Rasterise a
    // single line at 4x, average its coverage, then tint directly on the
    // real (possibly translucent) background. No ClearType colour fringes.
    pub fn text(
        &mut self,
        (x, y, width): (i32, i32, i32),
        text: &str,
        size: i32,
        weight: i32,
        color: u32,
        align: i32,
    ) {
        if text.is_empty() || width < 1 {
            return;
        }
        let s = self.scale;
        let max_width = ((width as f32 * s).round() as i32).max(1);
        let px = (size as f32 * s * 4.).round().max(16.) as i32;
        let Some(mask) = self.letters.get(text, px, weight, max_width) else {
            return;
        };
        let left = (x as f32 * s).round() as i32 + (max_width - mask.w) * align / 2;
        let top = (y as f32 * s).round() as i32 - mask.h / 2;
        for (row, line) in mask.coverage.chunks_exact(mask.w as usize).enumerate() {
            let yy = top + row as i32;
            if !(0..self.height).contains(&yy) {
                continue;
            }
            for (col, &a) in line.iter().enumerate() {
                if a == 0 {
                    continue;
                }
                let xx = left + col as i32;
                if (0..self.width).contains(&xx) {
                    let i = (yy * self.width + xx) as usize;
                    self.pixels[i] = over(self.pixels[i], color, u32::from(a));
                }
            }
        }
    }
}
struct Mask {
    w: i32,
    h: i32,
    coverage: Vec<u8>,
}
#[derive(Default)]
pub(super) struct Letters {
    masks: BTreeMap<(i32, i32, i32), BTreeMap<String, Mask>>,
    stored: usize,
    fonts: BTreeMap<(i32, i32), H>,
    tiles: BTreeMap<(i32, i32), Dib>,
}
impl Drop for Letters {
    fn drop(&mut self) {
        for &font in self.fonts.values() {
            // SAFETY: each draw restores its DC font before returning.
            unsafe {
                DeleteObject(font);
            }
        }
    }
}
impl Letters {
    fn get(&mut self, label: &str, px: i32, weight: i32, max_width: i32) -> Option<&Mask> {
        // Elapsed time and score can change indefinitely.
        if self.stored >= 512 {
            self.masks.clear();
            self.stored = 0;
        }
        let entries = self.masks.entry((px, weight, max_width)).or_default();
        if !entries.contains_key(label) {
            let face = if weight == 500 {
                "Unbounded"
            } else {
                "Manrope"
            };
            let font = *self.fonts.entry((px, weight)).or_insert_with(|| {
                // SAFETY: name is terminated and consumed synchronously.
                unsafe {
                    CreateFontW(
                        -px,
                        0,
                        0,
                        0,
                        weight,
                        0,
                        0,
                        0,
                        1,
                        0,
                        0,
                        3,
                        0,
                        wide(face).as_ptr(),
                    )
                }
            });
            if font == 0 {
                return None;
            }
            let data = wide(label);
            let h = (px * 2 + 3) / 4;
            let stride = (max_width * 4 + 63) & !63;
            let rows = (h * 4 + 31) & !31;
            let tile = match self.tiles.entry((stride, rows)) {
                std::collections::btree_map::Entry::Vacant(v) => {
                    v.insert(Dib::new([stride, rows]).ok()?)
                }
                std::collections::btree_map::Entry::Occupied(o) => o.into_mut(),
            };
            let mut w = 0;
            let pixels = tile.draw_mask(|dc| {
                let mut r = Rect::default();
                // SAFETY: select only into this private DIB. Data stays alive
                // for both calls, no modification of the UTF-16 buffer.
                unsafe {
                    let old = SelectObject(dc, font);
                    SetBkMode(dc, 1);
                    SetTextColor(dc, 0xffffff);
                    let flags = 0x20 | 0x800;
                    DrawTextW(dc, data.as_ptr(), -1, &mut r, flags | 0x400);
                    w = ((r.r + 3) / 4).clamp(1, max_width);
                    r = Rect {
                        l: 0,
                        t: 0,
                        r: w * 4,
                        b: h * 4,
                    };
                    DrawTextW(dc, data.as_ptr(), -1, &mut r, flags | 4 | 1 | 0x8000);
                    SelectObject(dc, old);
                }
            });
            let mut coverage = Vec::with_capacity((w * h) as usize);
            for y in 0..h {
                for x in 0..w {
                    let mut sum = 0;
                    for yy in 0..4 {
                        let start = ((y * 4 + yy) * stride + x * 4) as usize;
                        sum += pixels[start..start + 4]
                            .iter()
                            .map(|p| p & 255)
                            .sum::<u32>();
                    }
                    coverage.push(((sum + 8) / 16) as u8);
                }
            }
            entries.insert(label.to_owned(), Mask { w, h, coverage });
            self.stored += 1;
        }
        entries.get(label)
    }
}
