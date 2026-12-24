//! Shared visual primitives. The decorative light pattern depends on geometry,
//! never on the song, the transport or a running timer. Only the top band is
//! rasterised and cached, not a second full-size copy of the window.
use super::*;

#[link(name = "gdi32")]
unsafe extern "system" {
    fn SetDIBitsToDevice(
        dc: H,
        left: i32,
        top: i32,
        width: u32,
        height: u32,
        sx: i32,
        sy: i32,
        first: u32,
        lines: u32,
        pixels: *const u32,
        info: *const u32,
        mode: u32,
    ) -> i32;
}

#[derive(Default)]
pub(super) struct Lights {
    size: (i32, i32, u32, bool),
    pixels: Vec<u32>,
}

fn fade(a: u32, b: u32, t: f32) -> u32 {
    mix(a, b, (t.clamp(0., 1.) * 255.).round() as i32, 255)
}

impl Lights {
    fn build(&mut self, l: &Layout, studio: bool, rows: i32) {
        let w = l.width;
        self.pixels.resize(w as usize * rows as usize, BG);
        let logical_w = l.w as f32;
        let top = 64.;
        let height = if l.h < 680 { 85. } else { 106. };
        let mid = top + height * 0.5;
        for x in 0..w {
            let u = x as f32 / l.scale;
            let a = u / logical_w;
            let front = (1. - a * 2.15).max(0.0);
            let back = (1. - (a - 0.74).abs() * 2.9).max(0.);
            for y in 0..rows {
                let v = y as f32 / l.scale;
                let ink = if v < top {
                    let base = fade(0x0e1022, 0x15112c, a);
                    fade(base, 0x07545a, 0.48 * front * (1. - v / 95.))
                } else {
                    let envelope = (1. - (v - top) / height).clamp(0., 1.);
                    let base = fade(BG, 0x10434e, front * envelope * 0.59);
                    fade(base, 0x40235c, back * envelope * 0.58)
                };
                self.pixels[(y * w + x) as usize] = ink;
            }
            // Intersecting filaments mark the song area, away from text and
            // controls. This decorative motif is not a waveform or meter.
            if !studio || logical_w < 980. {
                continue;
            }
            let left = (logical_w * 0.44).max(547.);
            let t = (u - left) / (logical_w - 230. - left);
            if !(0.0..1.0).contains(&t) {
                continue;
            }
            let env = (t * std::f32::consts::PI).sin().powi(2);
            let color = fade(0x08fadc, 0xac55ff, (t * 1.65 - 0.2).clamp(0., 1.));
            for k in 0..7 {
                let d = k as f32 / 6.;
                let q = t * 10. + d * 2.;
                let center = (mid
                    + env
                        * height
                        * (0.21 * q.sin() + 0.095 * (q * 1.6 + d * 2.).cos() + 0.19 * (d - 0.5)))
                    * l.scale;
                let radius = 6. * l.scale;
                let start = ((center - radius).floor() as i32).max(l.px(65));
                let stop = ((center + radius).ceil() as i32).min(rows);
                for y in start..stop {
                    let distance = (y as f32 - center).abs() / l.scale;
                    let strength =
                        (0.95 - distance).max(0.) * 0.52 + (1. - distance / 6.).max(0.) * 0.043;
                    let p = &mut self.pixels[(y * w + x) as usize];
                    *p = fade(*p, color, env * strength);
                }
            }
        }
    }
    pub(super) fn draw(&mut self, c: &Canvas<'_>, studio: bool) {
        if !c.palette.decoration() {
            return;
        }
        let l = c.layout;
        let h = l.px(if l.h < 680 { 149 } else { 170 }).min(l.height);
        let key = (l.width, h, l.scale.to_bits(), studio);
        if key != self.size {
            self.size = key;
            self.build(l, studio, h);
        }
        let mut info = [0u32; 10];
        info[..4].copy_from_slice(&[40, l.width as u32, (-h) as u32, 1 | (32 << 16)]);
        // SAFETY: 40-byte BITMAPINFOHEADER, uncompressed top-down BGRX with
        // no colour table. One aligned u32 per pixel, all rows live here.
        unsafe {
            SetDIBitsToDevice(
                c.dc,
                0,
                0,
                l.width as u32,
                h as u32,
                0,
                0,
                0,
                h as u32,
                self.pixels.as_ptr(),
                info.as_ptr(),
                0,
            );
        }
    }
}

// The opaque Studio DIB is already at the native window resolution. Render
// coverage at physical pixel centres rather than enlarging logical pixels.
// Only corner bands need distance math; solid spans use one slice fill.
fn rounded_gradient(
    pixels: &mut [u32],
    (width, height): (i32, i32),
    [left, top, right, bottom]: [f32; 4],
    radius: f32,
    (from, to): (u32, u32),
) {
    if right <= left || bottom <= top {
        return;
    }
    let radius = radius.min(0.5 * (right - left).min(bottom - top));
    let centre_x = (left + right) * 0.5;
    let centre_y = (top + bottom) * 0.5;
    let half_w = (right - left) * 0.5 - radius;
    let half_h = (bottom - top) * 0.5 - radius;
    let x0 = (left.floor() as i32).clamp(0, width);
    let x1 = (right.ceil() as i32).clamp(x0, width);
    let y0 = (top.floor() as i32).clamp(0, height);
    let y1 = (bottom.ceil() as i32).clamp(y0, height);
    for y in y0..y1 {
        let py = y as f32 + 0.5;
        let dy = (py - centre_y).abs() - half_h;
        let color = if from == to {
            from
        } else {
            fade(from, to, (py - top) / (bottom - top))
        };
        let inset = if dy > 0. { radius + 1. } else { 1. };
        let solid_start = ((left + inset).ceil() as i32).clamp(x0, x1);
        let solid_end = ((right - inset).floor() as i32).clamp(solid_start, x1);
        let row_start = (y * width) as usize;
        let row = &mut pixels[row_start..row_start + width as usize];
        let mut apply = |x: i32, coverage: f32| {
            let alpha = (coverage.clamp(0., 1.) * 255.).round() as i32;
            if alpha > 0 {
                let pixel = &mut row[x as usize];
                *pixel = mix(*pixel, color, alpha, 255);
            }
        };
        let coverage_at = |x: i32| {
            let dx = (x as f32 + 0.5 - centre_x).abs() - half_w;
            let distance = if dx > 0. && dy > 0. {
                (dx * dx + dy * dy).sqrt()
            } else {
                dx.max(dy)
            } - radius;
            0.5 - distance
        };
        for x in (x0..solid_start).chain(solid_end..x1) {
            apply(x, coverage_at(x));
        }
        if dy > radius - 0.5 {
            for x in solid_start..solid_end {
                apply(x, 0.5 - (dy - radius));
            }
        } else {
            row[solid_start as usize..solid_end as usize].fill(color);
        }
    }
}

impl Canvas<'_> {
    pub(super) fn soft_round(
        &mut self,
        (x, y, w, h): (i32, i32, i32, i32),
        radius: i32,
        a: u32,
        b: u32,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        let scale = self.layout.scale;
        let size = (self.layout.width, self.layout.height);
        // The flush is required when switching from GDI into CPU drawing.
        rounded_gradient(
            self.bitmap.pixels_mut(),
            size,
            [x, y, x + w, y + h].map(|v| v as f32 * scale),
            radius.max(0) as f32 * scale,
            (a, b),
        );
    }

    pub(super) fn smooth_studio_keys(
        &mut self,
        keys: Keyboard,
        lit: &[u32; 128],
        y: i32,
        bottom: i32,
    ) {
        let scale = self.layout.scale;
        let size = (self.layout.width, self.layout.height);
        let pixels = self.bitmap.pixels_mut();
        let mut draw = |(x, y, w, h): (i32, i32, i32, i32), radius: f32, colors| {
            rounded_gradient(
                pixels,
                size,
                [x, y, x + w, y + h].map(|v| v as f32 * scale),
                radius * scale,
                colors,
            );
        };
        let height = bottom - y;
        // The black keys overlap the whites. One CPU pass retains the same
        // layer order and avoids flushing GDI once per key.
        for black in [false, true] {
            for pitch in keys.first..=keys.last {
                let key = keys.key(pitch);
                if key.black != black {
                    continue;
                }
                let (x, w) = (key.x, key.width);
                let h = if black { height * 3 / 5 } else { height };
                let active = lit[usize::from(pitch)];
                let (border, from, to) = match (black, active) {
                    (true, 0) => (0x0a0e20, 0x303b56, 0x151b34),
                    (false, 0) => (0x8291b6, 0xf1f5ff, 0xc1cbe6),
                    (_, c) => (mix(BG, c, 50, 100), mix(WHITE, c, 76, 100), c),
                };
                draw((x, y, w, h), 3.5, (border, border));
                draw((x + 1, y + 1, w - 2, h - 4), 3., (from, to));
                if active != 0 && w >= 6 && h >= 13 {
                    draw((x + w / 2 - 2, y + h - 10, 4, 4), 2., (0x173343, 0x173343));
                }
            }
        }
    }

    /// Native-resolution antialiased geometry for ordinary controls while
    /// retaining the system high-contrast role and border contract.
    pub(super) fn smooth_role_round(
        &mut self,
        role: Role,
        bounds: (i32, i32, i32, i32),
        radius: i32,
        color: u32,
    ) {
        if self.palette.decoration() {
            self.soft_round(bounds, radius, color, color);
        } else {
            self.round_as(role, bounds, radius, color);
        }
    }

    pub(super) fn wash(&mut self, bounds: (i32, i32, i32, i32), radius: i32, a: u32, b: u32) {
        if !self.palette.decoration() {
            self.round_as(Role::Surface, bounds, radius, a);
            return;
        }
        self.soft_round(bounds, radius, a, b);
    }

    pub(super) fn panel(&mut self, x: i32, y: i32, w: i32, h: i32, accent: u32) {
        if !self.palette.decoration() {
            self.round_as(Role::Surface, (x, y, w, h), 16, SURFACE);
            return;
        }
        self.soft_round(
            (x, y, w, h),
            16,
            mix(BORDER, accent, 23, 100),
            mix(BORDER, accent, 6, 100),
        );
        self.soft_round(
            (x + 1, y + 1, w - 2, h - 2),
            15,
            mix(0x11152a, accent, 5, 100),
            0x0c1020,
        );
    }

    pub(super) fn cta(&mut self, x: i32, y: i32, w: i32, h: i32, active: bool) {
        if self.palette.high_contrast() {
            self.round_as(
                if active {
                    Role::Selection
                } else {
                    Role::Button
                },
                (x, y, w, h),
                11,
                SURFACE,
            );
            return;
        }
        let (edge, from, to) = if active {
            (0x94fff0, 0x68ffdf, 0x30dfec)
        } else {
            (0x374061, 0x232942, 0x171c32)
        };
        self.soft_round((x, y, w, h), 11, edge, edge);
        self.soft_round((x + 1, y + 1, w - 2, h - 2), 10, from, to);
    }

    pub(super) fn beam(&mut self, x: i32, y: i32, w: i32, h: i32, accent: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        if !self.palette.decoration() {
            self.round_as(Role::Accent, (x, y, w, h), 2, accent);
            return;
        }
        let halo = mix(SURFACE, accent, 18, 100);
        self.soft_round((x - 2, y - 2, w + 4, h + 4), 4, halo, SURFACE);
        self.soft_round((x, y, w, h), 2, accent, accent);
    }

    pub(super) fn led(&mut self, x: i32, y: i32, r: i32, accent: u32) {
        if !self.palette.decoration() {
            self.circle(x, y, r, CYAN);
            return;
        }
        for i in (1..=3).rev() {
            let radius = r + i * 2;
            let halo = mix(SURFACE, accent, (4 - i) * (4 - i), 43);
            self.soft_round(
                (x - radius, y - radius, radius * 2, radius * 2),
                radius,
                halo,
                halo,
            );
        }
        self.soft_round((x - r, y - r, r * 2, r * 2), r, accent, accent);
    }

    pub(super) fn brand(&mut self, label: &str) {
        let x = 36;
        // Four smooth piano-key cuts carry the same cyan-to-violet accents
        // as interactive controls, not a second unrelated accent palette.
        for (i, (start, end)) in [(0, (24, 44)), (1, (18, 46)), (2, (22, 40)), (3, (17, 35))] {
            let color = mix(CYAN, PURPLE, i, 3);
            if self.palette.decoration() {
                self.soft_round((x + i * 9, start, 7, end - start), 3, color, color);
            } else {
                self.round(x + i * 9, start, 7, end - start, 3, color);
            }
        }
        self.label((85, 32, 151), label, 18, 500, WHITE, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::rounded_gradient;

    #[test]
    fn soft_corner_has_partial_coverage_and_a_solid_core() {
        let mut canvas = [0; 144];
        rounded_gradient(
            &mut canvas,
            (12, 12),
            [1.25, 1.25, 10.75, 10.75],
            4.,
            (0xffffff, 0xffffff),
        );
        assert_eq!(canvas[0], 0);
        assert_eq!(canvas[6 * 12 + 6], 0xffffff);
        assert!((0..0xffffff).contains(&canvas[12 + 6]));
        assert!(canvas[12 + 6] > 0);
        assert_eq!(canvas[12 + 6], canvas[10 * 12 + 6]);
    }

    #[test]
    fn partially_offscreen_rounded_controls_use_only_the_visible_rows() {
        let mut canvas = [0; 16];
        rounded_gradient(
            &mut canvas,
            (4, 4),
            [-6., -2., 5., 3.],
            2.,
            (0xffffff, 0xffffff),
        );
        assert_eq!(canvas[4], 0xffffff);
        assert_eq!(canvas[15], 0);
        let previous = canvas;
        rounded_gradient(
            &mut canvas,
            (4, 4),
            [7., 8., 9., 10.],
            1.,
            (0xffffff, 0xffffff),
        );
        assert_eq!(canvas, previous);
    }
}
