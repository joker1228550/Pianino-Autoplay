//! Native-size premultiplied coverage. Only a new text mask needs a larger
//! raster. The keyboard, strings and all unchanging geometry survive a tick.
use super::*;
use crate::{hud::over, layer::Dib};

pub(in crate::canvas) struct HudFace<'a> {
    pub pixels: &'a mut [u32],
    pub width: i32,
    pub height: i32,
    pub scale: f32,
    pub scale_y: f32,
    pub letters: &'a mut Letters,
    pub palette: Palette,
    pub text_role: Role,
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
    pub(super) fn shape(&mut self, rect: [f32; 4], radius: f32, fill: Paint) {
        self.draw(rect, radius, fill, 0.);
    }
    pub(super) fn glow(&mut self, rect: [f32; 4], radius: f32, fill: Paint, blur: f32) {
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
        let s = self.scale.min(self.scale_y);
        let (l, t, r, b) = (
            x * self.scale,
            y * self.scale_y,
            (x + w) * self.scale,
            (y + h) * self.scale_y,
        );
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
        pos: (i32, i32, i32),
        text: &str,
        size: i32,
        weight: i32,
        color: u32,
        align: i32,
    ) {
        self.draw_text(pos, text, (size, weight), color, align, (false, None));
    }

    /// Clip to the caller's reserved logical vertical slot. Horizontal
    /// fitting/ellipsis uses the same shared Neon font cache.
    pub fn bounded_text(
        &mut self,
        pos: (i32, i32, i32),
        text: &str,
        font: (i32, i32),
        color: u32,
        align: i32,
        bounds: (i32, i32),
    ) {
        let px = |n: i32| (n as f32 * self.scale).round() as i32;
        let py = |n: i32| (n as f32 * self.scale_y).round() as i32;
        let clip = (px(pos.0), py(bounds.0), px(pos.0 + pos.2), py(bounds.1));
        self.draw_text(pos, text, font, color, align, (false, Some(clip)));
    }
    // The editor has already segmented the text. One cell may contain
    // multiple code points, for example a Cyrillic letter and a breve.
    pub fn cell(&mut self, pos: (i32, i32, i32), text: &str, size: i32, color: u32) {
        self.draw_text(pos, text, (size, 700), color, 1, (true, None));
    }
    fn draw_text(
        &mut self,
        (x, y, width): (i32, i32, i32),
        text: &str,
        (size, weight): (i32, i32),
        color: u32,
        align: i32,
        (cell, clip): (bool, Option<(i32, i32, i32, i32)>),
    ) {
        if text.is_empty() || width < 1 {
            return;
        }
        let s = self.scale;
        let max_width = ((width as f32 * s).round() as i32).max(1);
        let px = (size as f32 * s.min(self.scale_y) * 4.).round().max(16.) as i32;
        let Some(mask) = self.letters.get(text, px, weight, max_width, cell) else {
            return;
        };
        let left = (x as f32 * s).round() as i32 + (max_width - mask.w) * align / 2;
        let top = (y as f32 * self.scale_y).round() as i32 - mask.h / 2;
        for (row, line) in mask.coverage.chunks_exact(mask.w as usize).enumerate() {
            let yy = top + row as i32;
            if !(0..self.height).contains(&yy)
                || clip.is_some_and(|(_, lo, _, hi)| yy < lo || yy >= hi)
            {
                continue;
            }
            for (col, &a) in line.iter().enumerate() {
                if a == 0 {
                    continue;
                }
                let xx = left + col as i32;
                if (0..self.width).contains(&xx)
                    && clip.is_none_or(|(lo, _, hi, _)| xx >= lo && xx < hi)
                {
                    let i = (yy * self.width + xx) as usize;
                    let ink = self.palette.text_on(self.text_role, color, self.pixels[i]);
                    self.pixels[i] = over(self.pixels[i], ink, u32::from(a));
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
impl Mask {
    // A wide key legend must keep both edges even on the extended bass
    // keyboard. Integrate the full glyph into the available columns once,
    // at cache fill time. The cap height and baseline stay the same.
    fn fit(&mut self, width: i32) {
        if width >= self.w {
            return;
        }
        let src = self.w as usize;
        let dst = width as usize;
        let mut scaled = Vec::with_capacity(dst * self.h as usize);
        for row in self.coverage.chunks_exact(src) {
            for x in 0..dst {
                let (a, b) = (x * src, (x + 1) * src);
                let mut sum = 0;
                for (i, &alpha) in row.iter().enumerate().take(b.div_ceil(dst)).skip(a / dst) {
                    let overlap = b.min((i + 1) * dst) - a.max(i * dst);
                    sum += overlap * usize::from(alpha);
                }
                scaled.push(((sum + src / 2) / src) as u8);
            }
        }
        self.coverage = scaled;
        self.w = width;
    }
}
#[derive(Default)]
pub(in crate::canvas) struct Letters {
    masks: BTreeMap<(i32, i32, i32, bool), BTreeMap<String, Mask>>,
    stored: usize,
    fonts: BTreeMap<(i32, i32), H>,
    tiles: BTreeMap<(i32, i32), Dib>,
    measures: BTreeMap<(i32, i32, String), (i32, i32)>,
    measuring: Option<Dib>,
    audit: Vec<TextMeasurement>,
    auditing: bool,
}

pub(in crate::canvas) struct TextMeasurement {
    pub text: String,
    pub position: [i32; 3],
    pub font: [i32; 2],
    pub natural: Option<(i32, i32)>,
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
    fn font(&mut self, px: i32, weight: i32) -> H {
        *self.fonts.entry((px, weight)).or_insert_with(|| {
            let face = if weight == 500 {
                "Unbounded"
            } else {
                "Manrope"
            };
            // SAFETY: the terminated family name is consumed synchronously.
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
        })
    }

    /// Natural advances from the same private font, 4x raster height and
    /// DrawText flags as get(). CALCRECT does not render or fit an ellipsis.
    pub(in crate::canvas) fn measure(
        &mut self,
        text: &str,
        size: i32,
        weight: i32,
        scale: f32,
    ) -> Option<(i32, i32)> {
        let px = (size as f32 * scale * 4.).round().max(16.) as i32;
        let key = (px, weight, text.to_owned());
        if let Some(&value) = self.measures.get(&key) {
            return Some(value);
        }
        let font = self.font(px, weight);
        if font == 0 {
            return None;
        }
        if self.measuring.is_none() {
            self.measuring = Dib::new([1, 1]).ok();
        }
        let tile = self.measuring.as_mut()?;
        let text = wide(text);
        let mut rect = Rect::default();
        let mut ok = 0;
        tile.draw_mask(|dc| {
            // SAFETY: only this private DC is selected; the old font is
            // restored before returning, just as in the drawing path.
            unsafe {
                let old = SelectObject(dc, font);
                ok = DrawTextW(dc, text.as_ptr(), -1, &mut rect, 0x20 | 0x800 | 0x400);
                SelectObject(dc, old);
            }
        });
        if ok == 0 && text.len() > 1 {
            return None;
        }
        let value = ((rect.r + 3) / 4, (rect.b + 3) / 4);
        if self.measures.len() >= 512 {
            self.measures.clear();
        }
        self.measures.insert(key, value);
        Some(value)
    }

    pub(in crate::canvas) fn begin_audit(&mut self, enabled: bool) {
        self.audit.clear();
        self.auditing = enabled;
    }
    pub(in crate::canvas) fn record(
        &mut self,
        position: (i32, i32, i32),
        text: &str,
        size: i32,
        weight: i32,
        scale: f32,
    ) {
        if !self.auditing || self.audit.len() >= 256 || text.is_empty() {
            return;
        }
        let natural = self.measure(text, size, weight, scale);
        self.audit.push(TextMeasurement {
            text: text.to_owned(),
            position: [position.0, position.1, position.2]
                .map(|n| (n as f32 * scale).round() as i32),
            font: [size, weight],
            natural,
        });
    }
    pub(in crate::canvas) fn audit(&self) -> &[TextMeasurement] {
        &self.audit
    }

    fn get(
        &mut self,
        label: &str,
        px: i32,
        weight: i32,
        max_width: i32,
        cell: bool,
    ) -> Option<&Mask> {
        // Elapsed time and score can change indefinitely.
        if self.stored >= 512 {
            self.masks.clear();
            self.stored = 0;
        }
        let font = self.font(px, weight);
        let entries = self.masks.entry((px, weight, max_width, cell)).or_default();
        if !entries.contains_key(label) {
            if font == 0 {
                return None;
            }
            let data = wide(label);
            let h = (px * 2 + 3) / 4;
            // DrawText with DT_END_ELLIPSIS can turn a single @, % or W
            // into dots. Give the glyph its natural width, then fit its ink.
            let single = cell || label.chars().nth(1).is_none();
            let limit = if single { max_width.max(h) } else { max_width };
            // Bucket backing DIBs to reuse them across the different label
            // widths of the studio, editor, training, and MIDI views.
            let stride = ((limit * 4).max(64) as u32).next_power_of_two() as i32;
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
                    w = ((r.r + 3) / 4).clamp(1, limit);
                    r = Rect {
                        l: 0,
                        t: 0,
                        r: w * 4,
                        b: h * 4,
                    };
                    let overflow = if single { 0 } else { 0x8000 };
                    DrawTextW(dc, data.as_ptr(), -1, &mut r, flags | 4 | 1 | overflow);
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
            let mut mask = Mask { w, h, coverage };
            mask.fit(max_width);
            entries.insert(label.to_owned(), mask);
            self.stored += 1;
        }
        entries.get(label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_neon_text_cannot_write_outside_its_reserved_slot() {
        let mut letters = Letters::default();
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let mut pixels = vec![0; 320 * 160];
            let mut face = HudFace {
                pixels: &mut pixels,
                width: 320,
                height: 160,
                scale,
                scale_y: scale,
                letters: &mut letters,
                palette: Palette::Neon,
                text_role: Role::Text,
            };
            face.bounded_text(
                (12, 32, 120),
                "Вокал · Щука",
                (17, 700),
                0xffffff,
                0,
                (29, 35),
            );
            let top = (29.0 * scale).round() as usize;
            let bottom = (35.0 * scale).round() as usize;
            assert!(pixels[top * 320..bottom * 320].iter().any(|&p| p != 0));
            assert!(pixels[..top * 320].iter().all(|&p| p == 0));
            assert!(pixels[bottom * 320..].iter().all(|&p| p == 0));
            let left = (12.0 * scale).round() as usize;
            let right = (132.0 * scale).round() as usize;
            for row in pixels.chunks_exact(320) {
                assert!(row[..left].iter().all(|&p| p == 0));
                assert!(row[right..].iter().all(|&p| p == 0));
            }
        }
    }

    #[test]
    fn normal_p09_text_slot_keeps_cyrillic_ink() {
        let mut letters = Letters::default();
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            for (text, size, weight) in [
                ("Вокал · Щука", 17, 700),
                ("Пауза · μs", 13, 600),
                ("Время: 1 439:59", 11, 600),
                ("Проверка файла", 12, 500),
            ] {
                let mut normal = vec![0; 400 * 160];
                let mut bounded = normal.clone();
                let pos = (12, 32, 160);
                HudFace {
                    pixels: &mut normal,
                    width: 400,
                    height: 160,
                    scale,
                    scale_y: scale,
                    letters: &mut letters,
                    palette: Palette::Neon,
                    text_role: Role::Text,
                }
                .text(pos, text, size, weight, 0xffffff, 0);
                let height = size + 4;
                let top = pos.1 - height / 2;
                HudFace {
                    pixels: &mut bounded,
                    width: 400,
                    height: 160,
                    scale,
                    scale_y: scale,
                    letters: &mut letters,
                    palette: Palette::Neon,
                    text_role: Role::Text,
                }
                .bounded_text(
                    pos,
                    text,
                    (size, weight),
                    0xffffff,
                    0,
                    (top, top + height),
                );
                assert!(normal.iter().any(|&p| p != 0), "{text}");
                assert!(bounded == normal, "clipped ink: {text} at {scale}");
            }
        }
    }

    #[test]
    fn narrow_keys_keep_the_full_ink_of_every_legend() {
        let mut letters = Letters::default();
        for mapping in [Mapping::Virtual, Mapping::Studio] {
            for symbol in (0..=127).filter_map(|p| mapping.label(p)) {
                for px in [39, 56, 70] {
                    let rows = |mask: &Mask| {
                        let width = mask.w as usize;
                        mask.coverage
                            .chunks_exact(width)
                            .map(|row| {
                                row.iter().copied().map(f32::from).sum::<f32>() / width as f32
                            })
                            .collect::<Vec<_>>()
                    };
                    let natural = rows(letters.get(symbol, px, 700, 40, false).unwrap());
                    assert!(natural.iter().any(|&a| a > 0.));
                    for width in [5, 8, 11] {
                        let fitted = letters.get(symbol, px, 700, width, false).unwrap();
                        assert!(fitted.w <= width);
                        let ink = rows(fitted);
                        assert_eq!(natural.len(), ink.len());
                        assert!(
                            ink.iter()
                                .zip(&natural)
                                .all(|(a, b)| (a - b).abs() <= 0.501),
                            "{symbol} at {width}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn cyrillic_score_cells_fit_the_whole_glyph_without_ellipsis() {
        let mut letters = Letters::default();
        for (size, width) in [(17, 12), (19, 13)] {
            for symbol in ["Э", "Ф", "Д", "Ж", "ю", "ы", "и\u{306}", "Е\u{308}"] {
                let px = size * 4;
                let natural = letters.get(symbol, px, 700, 48, true).unwrap();
                assert!(natural.coverage.iter().any(|&a| a > 0));
                for span in [5, width] {
                    let natural = letters.get(symbol, px, 700, 48, true).unwrap();
                    let mut expected = Mask {
                        w: natural.w,
                        h: natural.h,
                        coverage: natural.coverage.clone(),
                    };
                    expected.fit(span);
                    let actual = letters.get(symbol, px, 700, span, true).unwrap();
                    assert_eq!(actual.coverage, expected.coverage, "{symbol} at {span}");
                    if symbol.chars().count() == 1 {
                        let scalar = letters.get(symbol, px, 700, span, false).unwrap();
                        assert_eq!(scalar.coverage, expected.coverage, "{symbol} at {span}");
                    }
                }
            }
        }
    }
}
