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

use pianino_neon::appearance::raster::rounded_gradient;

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

    // Test-only component comparison: the previous native GDI primitives
    // versus the new antialiased renderer, with the same ordered menu shapes.
    #[test]
    #[ignore = "explicit native menu raster performance comparison"]
    fn measured_native_menu_raster() {
        use crate::canvas::{
            BG, BORDER, CYAN, Dib, Ellipse, GetStockObject, MUTED, Polygon, PURPLE, RoundRect,
            SURFACE, SelectObject, SetDCBrushColor, bgr,
        };
        use pianino_neon::appearance::raster::Shape;
        use std::{hint::black_box, time::Instant};

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> usize;
            fn GetProcessTimes(
                process: usize,
                creation: *mut u64,
                exit: *mut u64,
                kernel: *mut u64,
                user: *mut u64,
            ) -> i32;
        }
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetGuiResources(process: usize, flags: u32) -> u32;
        }

        fn cpu() -> u64 {
            let (mut creation, mut exit, mut kernel, mut user) = (0, 0, 0, 0);
            assert_ne!(
                unsafe {
                    GetProcessTimes(
                        GetCurrentProcess(),
                        &mut creation,
                        &mut exit,
                        &mut kernel,
                        &mut user,
                    )
                },
                0
            );
            kernel + user
        }

        fn gui() -> [u32; 2] {
            // SAFETY: numeric process-wide observation of this test process.
            unsafe {
                [
                    GetGuiResources(GetCurrentProcess(), 0),
                    GetGuiResources(GetCurrentProcess(), 1),
                ]
            }
        }

        #[derive(Clone, Copy)]
        struct Button {
            bounds: [i32; 4],
            radius: i32,
            color: u32,
        }

        for scale in [1.0_f32, 1.5, 2.0] {
            let px = |v: i32| (v as f32 * scale).round() as i32;
            let (width, height) = (px(880), px(520));
            let mut dib = Dib::new([width, height]).unwrap();
            let dc = dib.context();
            // SAFETY: use the same borrowed stock objects as the real Canvas.
            unsafe {
                SelectObject(dc, GetStockObject(8));
                SelectObject(dc, GetStockObject(18));
            }
            let mut buttons = Vec::new();
            for row in 0..10 {
                for col in 0..6 {
                    let (x, y) = (24 + col * 140, 74 + row * 39);
                    buttons.push(Button {
                        bounds: [px(x), px(y), px(x + 128), px(y + 33)],
                        radius: px(7),
                        color: if (row + col) % 7 == 0 { CYAN } else { SURFACE },
                    });
                }
            }
            let panel = Button {
                bounds: [px(12), px(65), px(868), px(485)],
                radius: px(14),
                color: BORDER,
            };
            let draw = |dib: &mut Dib, smooth: bool| {
                dib.pixels_mut().fill(BG);
                for b in std::iter::once(&panel).chain(buttons.iter()) {
                    let [l, t, r, bottom] = b.bounds;
                    if smooth {
                        dib.paint_opaque(Shape::Rounded {
                            bounds: b.bounds.map(|v| v as f32),
                            radius: b.radius as f32,
                            colors: (b.color, b.color),
                        });
                    } else {
                        unsafe {
                            SetDCBrushColor(dc, bgr(b.color));
                            RoundRect(dc, l, t, r + 1, bottom + 1, b.radius * 2, b.radius * 2);
                        }
                    }
                }
                for col in 0..6 {
                    let x = px(43 + col * 140);
                    let y = px(90);
                    let radius = px(5);
                    let bounds = [x - radius, y - radius, x + radius, y + radius];
                    let points = [[px(70 + col * 140), px(83)],
                                  [px(82 + col * 140), px(90)],
                                  [px(70 + col * 140), px(97)]];
                    if smooth {
                        dib.paint_opaque(Shape::Rounded {
                            bounds: bounds.map(|v| v as f32),
                            radius: radius as f32,
                            colors: (PURPLE, PURPLE),
                        });
                        dib.paint_opaque(Shape::Triangle {
                            points: points.map(|p| p.map(|v| v as f32)),
                            color: MUTED,
                        });
                    } else {
                        unsafe {
                            SetDCBrushColor(dc, bgr(PURPLE));
                            Ellipse(dc, bounds[0], bounds[1], bounds[2] + 1, bounds[3] + 1);
                            SetDCBrushColor(dc, bgr(MUTED));
                            Polygon(dc, points.as_ptr(), 3);
                        }
                    }
                }
                // Synchronize before measuring completion on both paths.
                black_box(dib.pixels_mut()[0]);
            };
            draw(&mut dib, false);
            let old = dib.pixels_mut().iter().map(|p| p & 0xffffff).collect::<Vec<_>>();
            draw(&mut dib, true);
            let new = dib.pixels_mut().iter().map(|p| p & 0xffffff).collect::<Vec<_>>();
            assert_eq!(old[0], new[0]);
            assert_eq!(new[0], BG);
            let centre = (px(74 + 16) * width + px(24 + 100)) as usize;
            assert_eq!(old[centre], new[centre]);
            assert!(new.iter().any(|p| ![BG, BORDER, SURFACE, CYAN, PURPLE, MUTED].contains(p)));
            assert_ne!(old, new);

            let before = gui();
            for pair in 0..7 {
                let run = |dib: &mut Dib, smooth| {
                    let ticks = cpu();
                    let start = Instant::now();
                    for _ in 0..20 {
                        draw(dib, smooth);
                    }
                    (start.elapsed().as_nanos(), cpu() - ticks)
                };
                let (legacy, smooth) = if pair % 2 == 0 {
                    (run(&mut dib, false), run(&mut dib, true))
                } else {
                    let smooth = run(&mut dib, true);
                    (run(&mut dib, false), smooth)
                };
                eprintln!(
                    "PN_NEON_RASTER_PAIR width={width} height={height} pair={pair} iterations=20 legacy_ns={} smooth_ns={} legacy_cpu_100ns={} smooth_cpu_100ns={} geometry_checked=true",
                    legacy.0, smooth.0, legacy.1, smooth.1
                );
            }
            let after = gui();
            eprintln!(
                "PN_NEON_RASTER_GUI width={width} height={height} before_gdi={} after_gdi={} before_user={} after_user={}",
                before[0], after[0], before[1], after[1]
            );
            assert_eq!(before, after, "component retained a GUI object");
        }
    }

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
