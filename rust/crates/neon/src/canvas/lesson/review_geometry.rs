//! Saved review accessibility bounds are client pixels. Painting expects
//! logical content coordinates and adds the workspace rail itself.
pub(super) fn logical(bounds: [f64; 4], scale: f32, offset: i32) -> [i32; 4] {
    let mut logical = bounds.map(|value| (value / f64::from(scale)).round() as i32);
    logical[0] -= offset;
    logical
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_review_uses_the_recorded_accessible_rect_instead_of_a_second_rail() {
        // Run 51915422929 painted this event at x=404, although its actual
        // UIA client bounds start at 220 (36px content inset + 184px rail).
        let [x, y, width, height] = logical([220., 263., 1024., 42.], 1., 184);
        assert_eq!([x, y, width, height], [36, 263, 1024, 42]);
        assert_eq!(
            [x + 184, y, x + 184 + width, y + height],
            [220, 263, 1244, 305]
        );
    }

    #[test]
    fn translated_scaled_rows_keep_the_same_visible_bounds_as_accessibility() {
        for scale in [0.75_f32, 1., 1.25, 1.5, 2.] {
            for offset in [0, 184] {
                let pixel = |v: i32| (v as f32 * scale).round() as i32;
                let observed = [
                    pixel(36 + offset),
                    pixel(263),
                    pixel(36 + 1024) - pixel(36),
                    pixel(263 + 42) - pixel(263),
                ];
                let [x, y, width, height] = logical(observed.map(f64::from), scale, offset);
                let painted = [
                    pixel(x + offset),
                    pixel(y),
                    pixel(x + offset + width),
                    pixel(y + height),
                ];
                let expected = [
                    observed[0],
                    observed[1],
                    observed[0] + observed[2],
                    observed[1] + observed[3],
                ];
                for (actual, expected) in painted.into_iter().zip(expected) {
                    assert!(
                        (actual - expected).abs() <= 1,
                        "{scale}/{offset}: {painted:?}"
                    );
                }
            }
        }
    }
}
