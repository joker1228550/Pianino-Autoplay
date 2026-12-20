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
            let front = (1. - a * 2.4).max(0.0);
            let back = (1. - (a - 0.74).abs() * 2.9).max(0.);
            for y in 0..rows {
                let v = y as f32 / l.scale;
                let ink = if v < top {
                    let base = fade(0x0e1022, 0x15112c, a);
                    fade(base, 0x0f4357, 0.52 * front * (1. - v / 95.))
                } else {
                    let envelope = (1. - (v - top) / height).clamp(0., 1.);
                    let base = fade(BG, 0x122948, front * envelope * 0.71);
                    fade(base, 0x37205f, back * envelope * 0.69)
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
            for k in 0..16 {
                let d = k as f32 / 15.;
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

impl Canvas<'_> {
    pub(super) fn wash(&self, (x, y, w, h): (i32, i32, i32, i32), radius: i32, a: u32, b: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let r = radius.min(w / 2).min(h / 3);
        if !self.palette.decoration() {
            self.round_as(Role::Surface, (x, y, w, h), r, a);
            return;
        }
        self.round(x, y, w, h, r, b);
        // Short vertical gradient with constant-colour caps leaves the
        // rounded outline intact, also under fractional scaling.
        let band = (h - 2 * r).clamp(1, 24);
        self.round(x, y, w, h - r, r, a);
        for i in 0..band {
            let t = r + i * (h - 2 * r) / band;
            let end = r + (i + 1) * (h - 2 * r) / band;
            self.bar(x, y + t, w, end - t, mix(a, b, i, band));
        }
    }
    pub(super) fn panel(&self, x: i32, y: i32, w: i32, h: i32, accent: u32) {
        if !self.palette.decoration() {
            self.round_as(Role::Surface, (x, y, w, h), 16, SURFACE);
            return;
        }
        self.round(x, y, w, h, 16, mix(BORDER, accent, 12, 100));
        self.wash(
            (x + 1, y + 1, w - 2, h - 2),
            15,
            mix(SURFACE, accent, 4, 100),
            0x0e1022,
        );
    }
    pub(super) fn cta(&self, x: i32, y: i32, w: i32, h: i32, active: bool) {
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
        if active {
            self.round(x, y, w, h, 11, 0x96ffe9);
            self.wash((x + 1, y + 1, w - 2, h - 2), 10, 0x63ffe4, 0x27e1e7);
        } else {
            self.round(x, y, w, h, 11, 0x343955);
            self.wash((x + 1, y + 1, w - 2, h - 2), 10, 0x20253f, 0x191c34);
        }
    }
    pub(super) fn beam(&self, x: i32, y: i32, w: i32, h: i32, accent: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        if !self.palette.decoration() {
            self.round_as(Role::Accent, (x, y, w, h), 2, accent);
            return;
        }
        for r in (1..=5).rev() {
            self.round(
                x - r,
                y - r,
                w + 2 * r,
                h + 2 * r,
                r + 1,
                mix(SURFACE, accent, (6 - r) * (6 - r), 100),
            );
        }
        self.round(x, y, w, h, 2, accent);
    }
    pub(super) fn led(&self, x: i32, y: i32, r: i32, accent: u32) {
        if !self.palette.decoration() {
            self.circle(x, y, r, CYAN);
            return;
        }
        for i in (1..=4).rev() {
            self.circle(x, y, r + i * 2, mix(SURFACE, accent, (5 - i) * (5 - i), 54));
        }
        self.circle(x, y, r, accent);
    }
    pub(super) fn brand(&mut self, label: &str) {
        let x = 36;
        // Sloping piano keys with a notch for each accidental.
        for (i, (start, end)) in [(0, (24, 44)), (1, (18, 46)), (2, (22, 40)), (3, (17, 35))] {
            self.round(x + i * 9, start, 7, end - start, 3, mix(CYAN, PURPLE, i, 3));
        }
        self.label((85, 32, 151), label, 18, 500, WHITE, 0);
    }
}
