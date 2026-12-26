//! Place the complete native frame on the owner's monitor, including when
//! Studio itself extends beyond that monitor's work area.
pub(crate) fn centered(owner: [i32; 4], size: [i32; 2], work: Option<[i32; 4]>) -> [i32; 2] {
    std::array::from_fn(|axis| {
        let position = i64::from(owner[axis])
            + (i64::from(owner[axis + 2]) - i64::from(owner[axis]) - i64::from(size[axis])) / 2;
        let position = work.map_or(position, |work| {
            let minimum = i64::from(work[axis]);
            let maximum = (i64::from(work[axis + 2]) - i64::from(size[axis])).max(minimum);
            position.clamp(minimum, maximum)
        });
        position.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_1024_monitor_contains_the_frame_of_an_oversized_studio_owner() {
        // Native run 51915422929: client began at x=308 and ended at 1028,
        // four pixels beyond the 1024px desktop. Include the native border.
        assert_eq!(
            centered([20, 20, 1316, 779], [736, 549], Some([0, 0, 1024, 728])),
            [288, 125]
        );
    }

    #[test]
    fn every_edge_is_clamped_without_moving_an_already_fitting_dialog() {
        let work = Some([0, 0, 1024, 728]);
        assert_eq!(centered([-600, -400, 200, 300], [736, 549], work), [0, 0]);
        assert_eq!(
            centered([800, 650, 1600, 1200], [736, 549], work),
            [288, 179]
        );
        assert_eq!(
            centered([20, 20, 1316, 779], [736, 549], Some([0, 0, 1600, 860])),
            [300, 125]
        );
    }

    #[test]
    fn negative_monitor_coordinates_and_missing_monitor_keep_the_owner_relation() {
        let work = Some([-1920, 0, 0, 1080]);
        assert_eq!(
            centered([-600, 700, 200, 1300], [736, 549], work),
            [-736, 531]
        );
        assert_eq!(
            centered([-1000, 200, -200, 900], [736, 549], work),
            [-968, 275]
        );
        assert_eq!(
            centered([-1000, 200, -200, 900], [736, 549], None),
            [-968, 275]
        );
    }

    #[test]
    fn undersized_or_transient_work_area_never_inverts_clamp_bounds() {
        assert_eq!(
            centered([0, 0, 100, 100], [736, 549], Some([0, 0, 320, 200])),
            [0, 0]
        );
        assert_eq!(
            centered([0, 0, 100, 100], [736, 549], Some([50, 60, 50, 60])),
            [50, 60]
        );
        assert_eq!(
            centered([i32::MIN, i32::MIN, i32::MAX, i32::MAX], [736, 549], None),
            [-369, -275]
        );
    }
}
