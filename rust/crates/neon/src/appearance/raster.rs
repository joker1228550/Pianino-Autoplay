//! Shared opaque RGB vector coverage for the native Neon surfaces. Physical
//! coordinates are never enlarged from an intermediate low-resolution image.
//! No window, font, GDI object or platform dependency belongs to this module.

pub enum Shape {
    Rounded {
        bounds: [f32; 4],
        radius: f32,
        colors: (u32, u32),
    },
    Triangle {
        points: [[f32; 2]; 3],
        color: u32,
    },
}

fn valid_target(pixels: &[u32], width: i32, height: i32) -> bool {
    width > 0
        && height > 0
        && (width as usize).checked_mul(height as usize) == Some(pixels.len())
        && pixels.len() <= 16_777_216
}

fn mix(a: u32, b: u32, n: i32, total: i32) -> u32 {
    let channel = |s: u32| {
        (((a >> s) & 255) * (total - n) as u32 + ((b >> s) & 255) * n as u32) / total as u32
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

fn fade(a: u32, b: u32, t: f32) -> u32 {
    mix(a, b, (t.clamp(0., 1.) * 255.).round() as i32, 255)
}

pub fn paint(pixels: &mut [u32], size: (i32, i32), shape: Shape) {
    match shape {
        Shape::Rounded {
            bounds,
            radius,
            colors,
        } => rounded_gradient(pixels, size, bounds, radius, colors),
        Shape::Triangle { points, color } => triangle(pixels, size, points, color),
    }
}

// The opaque Studio DIB is already at the native window resolution. Render
// coverage at physical pixel centres rather than enlarging logical pixels.
// Only corner bands need distance math; solid spans use one slice fill.
pub fn rounded_gradient(
    pixels: &mut [u32],
    (width, height): (i32, i32),
    [left, top, right, bottom]: [f32; 4],
    radius: f32,
    (from, to): (u32, u32),
) {
    if !valid_target(pixels, width, height)
        || ![left, top, right, bottom, radius]
            .into_iter()
            .all(f32::is_finite)
        || right <= left
        || bottom <= top
        || radius < 0.
    {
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
    // At these bounded, exact integer horizontal edges all physical pixel
    // centres in the flat middle have full coverage. Fractional coordinates,
    // clipping and unusual colours still use the unchanged edge path.
    let integer_edges =
        left.fract() == 0. && right.fract() == 0. && left.abs().max(right.abs()) <= 32_768.;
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
        if integer_edges && dy <= 0. && dy <= radius - 0.5 && color <= 0xffffff {
            row[x0 as usize..x1 as usize].fill(color);
            continue;
        }
        let mut apply = |x: i32, coverage: f32| {
            let alpha = (coverage.clamp(0., 1.) * 255.).round() as i32;
            if alpha > 0 {
                let pixel = &mut row[x as usize];
                *pixel = if alpha == 255 {
                    color & 0xffffff
                } else {
                    mix(*pixel, color, alpha, 255)
                };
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

// Signed distance to each of three oriented edges. Only the bounded
// physical footprint is touched; background outside the glyph is retained.
fn triangle(pixels: &mut [u32], (width, height): (i32, i32), points: [[f32; 2]; 3], color: u32) {
    if !valid_target(pixels, width, height) || !points.iter().flatten().copied().all(f32::is_finite)
    {
        return;
    }
    let [a, b, c] = points;
    let cross = |a: [f32; 2], b: [f32; 2], p: [f32; 2]| {
        (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
    };
    let area = cross(a, b, c);
    if !area.is_finite() || area.abs() < f32::EPSILON {
        return;
    }
    let sign = area.signum();
    let mut edges = [[0.; 4]; 3];
    for (i, (a, b)) in [(a, b), (b, c), (c, a)].into_iter().enumerate() {
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let length = dx.hypot(dy);
        if !length.is_finite() || length <= 0. {
            return;
        }
        edges[i] = [a[0], a[1], -dy * sign / length, dx * sign / length];
    }
    let min = |axis: usize| points.iter().map(|p| p[axis]).fold(f32::INFINITY, f32::min);
    let max = |axis: usize| {
        points
            .iter()
            .map(|p| p[axis])
            .fold(f32::NEG_INFINITY, f32::max)
    };
    let x0 = (min(0).floor() as i32).clamp(0, width);
    let x1 = (max(0).ceil() as i32).clamp(x0, width);
    let y0 = (min(1).floor() as i32).clamp(0, height);
    let y1 = (max(1).ceil() as i32).clamp(y0, height);
    for y in y0..y1 {
        for x in x0..x1 {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let distance = edges
                .iter()
                .map(|e| (px - e[0]) * e[2] + (py - e[1]) * e[3])
                .fold(f32::INFINITY, f32::min);
            let alpha = ((distance + 0.5).clamp(0., 1.) * 255.).round() as i32;
            if alpha != 0 {
                let index = y as usize * width as usize + x as usize;
                pixels[index] = mix(pixels[index], color, alpha, 255);
            }
        }
    }
}

/// Coverage at a physical pixel centre of a clipped, rounded content image.
/// The caller composites the original premultiplied image over its backing.
pub fn rounded_coverage(x: f32, y: f32, width: f32, height: f32, radius: f32) -> u8 {
    if ![x, y, width, height, radius]
        .into_iter()
        .all(f32::is_finite)
        || width <= 0.
        || height <= 0.
        || radius < 0.
    {
        return 0;
    }
    let radius = radius.min(width.min(height) * 0.5);
    let dx = (x - width * 0.5).abs() - (width * 0.5 - radius);
    let dy = (y - height * 0.5).abs() - (height * 0.5 - radius);
    let distance = dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - radius;
    ((0.5 - distance).clamp(0., 1.) * 255.).round() as u8
}

/// Blend a bounded, fading halo over the actual destination pixels.
/// Unlike an opaque SURFACE-colored rectangle this preserves gradients
/// and adjacent controls even when the indicator sits on a bright button.
pub fn rounded_halo(
    pixels: &mut [u32],
    (width, height): (i32, i32),
    [left, top, right, bottom]: [f32; 4],
    radius: f32,
    spread: f32,
    color: u32,
    opacity: u8,
) {
    if !valid_target(pixels, width, height)
        || ![left, top, right, bottom, radius, spread]
            .into_iter()
            .all(f32::is_finite)
        || right <= left
        || bottom <= top
        || radius < 0.
        || spread <= 0.
        || opacity == 0
    {
        return;
    }
    let radius = radius.min(0.5 * (right - left).min(bottom - top));
    let cx = (left + right) * 0.5;
    let cy = (top + bottom) * 0.5;
    let half_w = (right - left) * 0.5 - radius;
    let half_h = (bottom - top) * 0.5 - radius;
    let x0 = ((left - spread).floor() as i32).clamp(0, width);
    let x1 = ((right + spread).ceil() as i32).clamp(x0, width);
    let y0 = ((top - spread).floor() as i32).clamp(0, height);
    let y1 = ((bottom + spread).ceil() as i32).clamp(y0, height);
    for y in y0..y1 {
        let dy = (y as f32 + 0.5 - cy).abs() - half_h;
        for x in x0..x1 {
            let dx = (x as f32 + 0.5 - cx).abs() - half_w;
            let distance = if dx > 0. && dy > 0. {
                (dx * dx + dy * dy).sqrt()
            } else {
                dx.max(dy)
            } - radius;
            let falloff = (1. - distance.max(0.) / spread).clamp(0., 1.);
            let alpha = (f32::from(opacity) * falloff * falloff).round() as i32;
            if alpha > 0 {
                let pixel = &mut pixels[(y * width + x) as usize];
                *pixel = mix(*pixel, color, alpha, 255);
            }
        }
    }
}

/// Round-capped polyline, for small native check marks. Geometry is supplied
/// in physical pixels; the caller owns the already drawn opaque backing.
pub fn stroke(
    pixels: &mut [u32],
    (width, height): (i32, i32),
    points: &[[f32; 2]],
    radius: f32,
    color: u32,
) {
    if !valid_target(pixels, width, height)
        || !(2..=32).contains(&points.len())
        || !points.iter().flatten().copied().all(f32::is_finite)
        || !radius.is_finite()
        || radius <= 0.
    {
        return;
    }
    let min = |axis: usize| points.iter().map(|p| p[axis]).fold(f32::INFINITY, f32::min);
    let max = |axis: usize| {
        points
            .iter()
            .map(|p| p[axis])
            .fold(f32::NEG_INFINITY, f32::max)
    };
    let pad = radius + 0.5;
    let x0 = ((min(0) - pad).floor() as i32).clamp(0, width);
    let x1 = ((max(0) + pad).ceil() as i32).clamp(x0, width);
    let y0 = ((min(1) - pad).floor() as i32).clamp(0, height);
    let y1 = ((max(1) + pad).ceil() as i32).clamp(y0, height);
    for y in y0..y1 {
        for x in x0..x1 {
            let p = [x as f32 + 0.5, y as f32 + 0.5];
            let distance = points
                .windows(2)
                .map(|edge| {
                    let a = edge[0];
                    let b = edge[1];
                    let v = [b[0] - a[0], b[1] - a[1]];
                    let d = [p[0] - a[0], p[1] - a[1]];
                    let length = v[0] * v[0] + v[1] * v[1];
                    let t = if length > 0. {
                        ((d[0] * v[0] + d[1] * v[1]) / length).clamp(0., 1.)
                    } else {
                        0.
                    };
                    (d[0] - t * v[0]).hypot(d[1] - t * v[1])
                })
                .fold(f32::INFINITY, f32::min);
            let alpha = ((radius + 0.5 - distance).clamp(0., 1.) * 255.).round() as i32;
            if alpha != 0 {
                let index = y as usize * width as usize + x as usize;
                pixels[index] = mix(pixels[index], color, alpha, 255);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BG: u32 = 0x080914;
    const INK: u32 = 0x44ffdf;

    // Exact source of the preceding raster; preserve its f32 order and
    // full-alpha edge behavior rather than comparing an approximate image.
    fn previous_rounded_gradient(
        pixels: &mut [u32],
        (width, height): (i32, i32),
        [left, top, right, bottom]: [f32; 4],
        radius: f32,
        (from, to): (u32, u32),
    ) {
        if !valid_target(pixels, width, height)
            || ![left, top, right, bottom, radius]
                .into_iter()
                .all(f32::is_finite)
            || right <= left
            || bottom <= top
            || radius < 0.
        {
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

    #[test]
    fn optimized_rounding_matches_previous_pixels_including_fractional_and_clipped_shapes() {
        let mut seed = 0x19f3_aabb_u32;
        let mut random = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed
        };
        let (width, height) = (97, 83);
        for scale in [0.75_f32, 1., 1.25, 1.5, 1.75, 2., 3., 4.] {
            for case in 0..160 {
                let pos = [(random() % 120) as f32 - 20., (random() % 108) as f32 - 15.];
                let extent = [(random() % 83 + 1) as f32, (random() % 71 + 1) as f32];
                let mut bounds =
                    [pos[0], pos[1], pos[0] + extent[0], pos[1] + extent[1]].map(|v| v * scale);
                if case % 2 == 0 {
                    bounds = bounds.map(f32::round);
                }
                let radius = (random() % 50) as f32 * 0.5 * scale;
                let from = if case % 7 == 0 {
                    random()
                } else {
                    random() & 0xffffff
                };
                let to = if case % 3 == 0 {
                    from
                } else {
                    random() & 0xffffff
                };
                let background: Vec<_> = (0..width * height).map(|_| random()).collect();
                let mut old = background.clone();
                let mut new = background;
                previous_rounded_gradient(&mut old, (width, height), bounds, radius, (from, to));
                rounded_gradient(&mut new, (width, height), bounds, radius, (from, to));
                assert_eq!(
                    new, old,
                    "scale {scale}, case {case}, bounds {bounds:?}, radius {radius}"
                );
            }
        }
    }

    #[test]
    #[ignore = "explicit paired exact raster comparison"]
    fn measured_exact_rounding_component() {
        use std::{hint::black_box, time::Instant};

        type Draw = fn(&mut [u32], (i32, i32), [f32; 4], f32, (u32, u32));
        for scale in [1.0_f32, 1.5, 2.0] {
            let (width, height) = ((880. * scale) as i32, (520. * scale) as i32);
            let size = (width, height);
            let mut shapes = Vec::new();
            shapes.push((
                [12., 65., 868., 485.].map(|v| v * scale),
                14. * scale,
                (0x2b304b, 0x14162b),
            ));
            for y in 0..10 {
                for x in 0..6 {
                    let (left, top) = (24. + x as f32 * 140., 74. + y as f32 * 39.);
                    let bounds = [left, top, left + 128., top + 33.].map(|v| (v * scale).round());
                    shapes.push((bounds, 7. * scale, (0x374061, 0x374061)));
                    let inner = [left + 1., top + 1., left + 127., top + 32.].map(|v| v * scale);
                    shapes.push((inner, 6. * scale, (0x232942, 0x171c32)));
                }
            }
            let render = |draw: Draw, pixels: &mut [u32]| {
                pixels.fill(BG);
                for &(bounds, radius, colors) in &shapes {
                    draw(pixels, size, bounds, radius, colors);
                }
            };
            let mut old = vec![0; (width * height) as usize];
            let mut new = old.clone();
            render(previous_rounded_gradient, &mut old);
            render(rounded_gradient, &mut new);
            assert_eq!(old, new);
            for pair in 0..7 {
                let run = |draw: Draw, pixels: &mut [u32]| {
                    let start = Instant::now();
                    for _ in 0..40 {
                        render(draw, pixels);
                        black_box(&*pixels);
                    }
                    start.elapsed().as_nanos()
                };
                let (a, b) = if pair % 2 == 0 {
                    (
                        run(previous_rounded_gradient, &mut old),
                        run(rounded_gradient, &mut new),
                    )
                } else {
                    let b = run(rounded_gradient, &mut new);
                    (run(previous_rounded_gradient, &mut old), b)
                };
                assert_eq!(old, new);
                eprintln!(
                    "PN_EXACT_ROUND_PAIR width={width} height={height} pair={pair} iterations=40 old_ns={a} new_ns={b} exact=true"
                );
            }
        }
    }

    #[test]
    fn common_shapes_preserve_backing_and_have_partial_coverage_at_fractional_scales() {
        for scale in [0.75, 1., 1.25, 1.5, 1.75, 2., 3., 4.] {
            let n = (64_f32 * scale).ceil() as i32;
            let s = |x: f32| x * scale;
            for shape in [
                Shape::Rounded {
                    bounds: [s(8.), s(7.), s(54.), s(55.)],
                    radius: s(11.),
                    colors: (INK, INK),
                },
                Shape::Rounded {
                    bounds: [s(16.), s(16.), s(48.), s(48.)],
                    radius: s(16.),
                    colors: (INK, INK),
                },
                Shape::Triangle {
                    points: [[s(20.), s(12.)], [s(50.), s(31.)], [s(20.), s(50.)]],
                    color: INK,
                },
            ] {
                let mut pixels = vec![BG; (n * n) as usize];
                paint(&mut pixels, (n, n), shape);
                assert_eq!(pixels[0], BG);
                assert_eq!(pixels[(n / 2 * n + n / 2) as usize], INK);
                assert!(pixels.iter().any(|&p| p != BG && p != INK));
                assert_eq!(pixels[(n * n - 1) as usize], BG);
            }
        }
    }

    #[test]
    fn halo_composites_instead_of_replacing_the_destination() {
        let base = 0x68ffdf;
        let mut pixels = [base; 32 * 16];
        rounded_halo(&mut pixels, (32, 16), [8., 6., 24., 10.], 2., 3., INK, 64);
        assert_eq!(pixels[0], base);
        assert_eq!(pixels[15 * 32 + 31], base);
        assert_eq!(pixels[8 * 32 + 16], mix(base, INK, 64, 255));
        assert_ne!(pixels[4 * 32 + 16], base);
        assert!(pixels.iter().all(|pixel| {
            (*pixel & 0xff00) == (base & 0xff00)
                && (*pixel & 0xff) == (base & 0xff)
                && (*pixel >> 16) >= (INK >> 16)
        }));
        let before = pixels;
        rounded_halo(
            &mut pixels,
            (32, 16),
            [0., 0., 5., 5.],
            2.,
            f32::NAN,
            BG,
            64,
        );
        assert_eq!(pixels, before);
    }

    #[test]
    fn native_check_stroke_uses_a_solid_core_and_smooth_caps() {
        let mut pixels = [BG; 24 * 24];
        stroke(
            &mut pixels,
            (24, 24),
            &[[5., 12.], [10., 17.], [19., 6.]],
            1.6,
            INK,
        );
        assert_eq!(pixels[0], BG);
        assert!(pixels.contains(&INK));
        assert!(pixels.iter().any(|&p| p != BG && p != INK));
        assert_eq!(pixels[24 * 24 - 1], BG);
    }

    #[test]
    fn rounded_image_mask_is_symmetric_and_retains_the_opaque_centre() {
        for size in [16, 31, 39, 62, 194, 388] {
            let size = size as f32;
            let radius = size / 4.;
            assert_eq!(
                rounded_coverage(size / 2., size / 2., size, size, radius),
                255
            );
            assert_eq!(rounded_coverage(0.5, 0.5, size, size, radius), 0);
            let mut partial = 0;
            for x in 0..size as i32 {
                let x = x as f32 + 0.5;
                let a = rounded_coverage(x, 0.5, size, size, radius);
                assert_eq!(a, rounded_coverage(size - x, 0.5, size, size, radius));
                partial += usize::from(a != 0 && a != 255);
            }
            assert!(partial > 0);
        }
    }

    #[test]
    fn clipped_degenerate_and_invalid_shapes_never_write_outside_the_target() {
        let mut pixels = [BG; 16];
        let original = pixels;
        paint(
            &mut pixels,
            (5, 4),
            Shape::Rounded {
                bounds: [0., 0., 4., 4.],
                radius: 1.,
                colors: (INK, INK),
            },
        );
        assert_eq!(pixels, original);
        paint(
            &mut pixels,
            (4, 4),
            Shape::Triangle {
                points: [[1., 1.], [1., 1.], [1., 1.]],
                color: INK,
            },
        );
        assert_eq!(pixels, original);
        paint(
            &mut pixels,
            (4, 4),
            Shape::Rounded {
                bounds: [1., f32::NAN, 4., 4.],
                radius: 1.,
                colors: (INK, INK),
            },
        );
        assert_eq!(pixels, original);
        rounded_gradient(&mut pixels, (4, 4), [-6., -2., 5., 3.], 2., (INK, INK));
        assert_eq!(pixels[4], INK);
        assert_eq!(pixels[15], BG);
    }
}
