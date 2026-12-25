//! Small vector-style notification icon rendered as cached coverage at the
//! actual physical client size. No font glyph, enlarged bitmap or GDI object.
use super::mix;

// Coordinates are in the 34 x 38 logical hit target. Round joins/caps come
// from the union of capsules; the badge never overlaps the outline.
const BELL: &[[f32; 2]] = &[
    [8.5, 25.2],
    [10.3, 23.2],
    [11.4, 20.2],
    [11.4, 15.5],
    [11.8, 13.2],
    [12.8, 11.6],
    [14.5, 10.5],
    [17.0, 10.0],
    [19.5, 10.5],
    [21.2, 11.6],
    [22.2, 13.2],
    [22.6, 15.5],
    [22.6, 20.2],
    [23.7, 23.2],
    [25.5, 25.2],
    [8.5, 25.2],
];
const CLAPPER: &[[f32; 2]] = &[
    [14.4, 28.6],
    [15.2, 29.6],
    [17.0, 30.1],
    [18.8, 29.6],
    [19.6, 28.6],
];

fn distance_squared(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let v = [b[0] - a[0], b[1] - a[1]];
    let d = [p[0] - a[0], p[1] - a[1]];
    let t = ((d[0] * v[0] + d[1] * v[1]) / (v[0] * v[0] + v[1] * v[1])).clamp(0., 1.);
    let x = d[0] - t * v[0];
    let y = d[1] - t * v[1];
    x * x + y * y
}

fn coverage(distance: f32, scale: f32) -> u8 {
    ((0.5 - distance * scale).clamp(0., 1.) * 255.).round() as u8
}

#[derive(Clone, Copy)]
struct Pixel {
    bell: u8,
    dot: u8,
    focus: u8,
}

#[derive(Default)]
pub(super) struct Mask {
    size: (i32, i32),
    pixels: Vec<Pixel>,
}

pub(super) struct Style {
    pub ink: u32,
    pub badge: u32,
    pub focus: u32,
    pub unread: bool,
    pub focused: bool,
}

impl Mask {
    fn prepare(&mut self, width: i32, height: i32) {
        if self.size == (width, height) {
            return;
        }
        self.size = (width, height);
        self.pixels.clear();
        self.pixels.reserve((width * height) as usize);
        let scale = (width as f32 / 34.).min(height as f32 / 38.);
        for y in 0..height {
            for x in 0..width {
                let p = [
                    (x as f32 + 0.5) * 34. / width as f32,
                    (y as f32 + 0.5) * 38. / height as f32,
                ];
                let distance = BELL
                    .windows(2)
                    .chain(CLAPPER.windows(2))
                    .map(|edge| distance_squared(p, edge[0], edge[1]))
                    .fold(f32::INFINITY, f32::min)
                    .sqrt();
                let dot = (p[0] - 27.5).hypot(p[1] - 8.) - 2.4;
                // Focus outline stays inside the unchanged clickable target.
                let dx = (p[0] - 17.).abs() - 8.;
                let dy = (p[1] - 19.).abs() - 10.;
                let edge = dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - 7.5;
                self.pixels.push(Pixel {
                    bell: coverage(distance - 1.1, scale),
                    dot: coverage(dot, scale),
                    focus: coverage(edge.abs() - 0.65, scale),
                });
            }
        }
    }

    pub(super) fn draw(
        &mut self,
        pixels: &mut [u32],
        (width, height): (i32, i32),
        [left, top, right, bottom]: [i32; 4],
        style: Style,
    ) {
        let (w, h) = (right - left, bottom - top);
        if width <= 0
            || height <= 0
            || w <= 0
            || h <= 0
            || w > 512
            || h > 512
            || pixels.len() != width as usize * height as usize
        {
            return;
        }
        self.prepare(w, h);
        for y in top.max(0)..bottom.min(height) {
            for x in left.max(0)..right.min(width) {
                let mask = self.pixels[((y - top) * w + x - left) as usize];
                let pixel = &mut pixels[(y * width + x) as usize];
                for (color, alpha) in [
                    (style.focus, if style.focused { mask.focus } else { 0 }),
                    (style.ink, mask.bell),
                    (style.badge, if style.unread { mask.dot } else { 0 }),
                ] {
                    if alpha != 0 {
                        *pixel = mix(*pixel, color, i32::from(alpha), 255);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_bell_coverage_is_smooth_disjoint_and_preserves_header() {
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.5, 3., 4.] {
            let w = (34_f32 * scale).round() as i32;
            let h = (38_f32 * scale).round() as i32;
            let mut mask = Mask::default();
            mask.prepare(w, h);
            assert!(mask.pixels.iter().any(|p| p.bell == 255));
            assert!(mask.pixels.iter().any(|p| (1..255).contains(&p.bell)));
            assert!(mask.pixels.iter().any(|p| p.dot == 255));
            assert!(mask.pixels.iter().any(|p| (1..255).contains(&p.dot)));
            assert!(mask.pixels.iter().all(|p| p.bell == 0 || p.dot == 0));
            let size = (w + 8, h + 6);
            let original: Vec<_> = (0..size.0 * size.1)
                .map(|i| 0x102030 + i as u32 % 17)
                .collect();
            let mut actual = original.clone();
            let rect = [3, 2, 3 + w, 2 + h];
            let ptr = mask.pixels.as_ptr();
            mask.draw(
                &mut actual,
                size,
                rect,
                Style {
                    ink: 0xa7afd0,
                    badge: 0x44ffdf,
                    focus: 0xaa87ff,
                    unread: false,
                    focused: false,
                },
            );
            assert_eq!(mask.pixels.as_ptr(), ptr);
            for y in 0..size.1 {
                for x in 0..size.0 {
                    let index = (y * size.0 + x) as usize;
                    let inside = (3..3 + w).contains(&x) && (2..2 + h).contains(&y);
                    if !inside || mask.pixels[((y - 2) * w + x - 3) as usize].bell == 0 {
                        assert_eq!(actual[index], original[index]);
                    }
                }
            }
            let read = actual.clone();
            actual.copy_from_slice(&original);
            mask.draw(
                &mut actual,
                size,
                rect,
                Style {
                    ink: 0xa7afd0,
                    badge: 0x44ffdf,
                    focus: 0xaa87ff,
                    unread: true,
                    focused: false,
                },
            );
            for (i, p) in mask.pixels.iter().enumerate() {
                let index = (i / w as usize + 2) * size.0 as usize + i % w as usize + 3;
                if p.dot == 0 {
                    assert_eq!(actual[index], read[index]);
                }
            }
            assert_ne!(actual, read);
        }
    }
}
