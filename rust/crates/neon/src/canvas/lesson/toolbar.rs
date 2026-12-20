//! Shared horizontal slots for the lesson action and the adjacent toolbar.
pub(crate) struct Slots {
    pub shortcut_left: i32,
    pub shortcut_width: i32,
    pub hud_left: i32,
    pub controls_left: i32,
    pub file_left: i32,
}

impl Slots {
    pub fn new(width: i32, saved: bool) -> Self {
        let shortcut_width = if saved { 244 } else { 194 };
        let shortcut_left = width - 36 - shortcut_width;
        let hud_left = shortcut_left - 13 - 68;
        let controls_left = hud_left - 8 - 128;
        Self {
            shortcut_left,
            shortcut_width,
            hud_left,
            controls_left,
            file_left: controls_left - 8 - 94,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_saved_return_reserves_room_for_each_adjacent_action() {
        for width in [850, 864, 880, 1024, 1280, 1920] {
            for saved in [false, true] {
                let slots = Slots::new(width, saved);
                let actions = [
                    (slots.file_left, 94),
                    (slots.controls_left, 128),
                    (slots.hud_left, 68),
                    (slots.shortcut_left, slots.shortcut_width),
                ];
                for &(left, size) in &actions {
                    assert!(left >= 111 && size > 0 && left + size <= width - 36);
                }
                for pair in actions.windows(2) {
                    assert!(pair[0].0 + pair[0].1 + 8 <= pair[1].0);
                }
                assert_eq!(slots.shortcut_left + slots.shortcut_width, width - 36);
                if !saved {
                    assert_eq!(slots.hud_left, width - 311);
                    assert_eq!(slots.controls_left, width - 447);
                    assert_eq!(slots.file_left, width - 549);
                }
            }
        }
        // The retained 880px native failure had Return at 600 and HUD at
        // 569..637. Its long caption now reserves the full slot before HUD.
        let saved = Slots::new(880, true);
        assert_eq!((saved.shortcut_left, saved.shortcut_width), (600, 244));
        assert_eq!((saved.hud_left, saved.controls_left), (519, 383));
    }
}
