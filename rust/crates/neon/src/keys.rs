//! Physical positions on the local keyboard (US legends, set 1). The letter
//! printed by the current Windows layout is deliberately not used for pitch.
//! H, P, V, M and N are reserved for the studio. No global input hooks.
use pianino_preview::RATE;

const LOW: u8 = 48;
const SCAN: [u8; 37] = [
    30, 31, 32, 33, 34, 36, 37, 38, 39, 40, 51, 52, 16, 17, 18, 19, 20, 21, 22, 23, 24, 26, 27, 43,
    41, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13,
];
const LABEL: &[u8; 37] = b"ASDFGJKL;',.QWERTYUIO[]\\`1234567890-=";

pub fn label(pitch: u8) -> Option<&'static str> {
    let i = usize::from(pitch.checked_sub(LOW)?);
    std::str::from_utf8(LABEL.get(i..=i)?).ok()
}

pub fn pitch(data: isize) -> Option<u8> {
    // Ignore extended keys. For example the keypad's slash isn't a letter.
    if data & (1 << 24) != 0 {
        return None;
    }
    let scan = ((data >> 16) & 255) as u8;
    SCAN.iter().position(|&k| k == scan).map(|i| LOW + i as u8)
}

#[derive(Default)]
pub struct Held(u64);
impl Held {
    pub fn contains(&self, pitch: u8) -> bool {
        (LOW..=84).contains(&pitch) && self.0 & (1 << (pitch - LOW)) != 0
    }
    // Keep key-down identity separate from attack matching. A held wrong key
    // cannot turn into a valid attack by waiting for the playhead to catch up.
    pub fn edge(&mut self, note: u8, down: bool, repeated: bool) -> bool {
        if !(LOW..=84).contains(&note) || (down && repeated) || down == self.contains(note) {
            return false;
        }
        self.0 ^= 1 << (note - LOW);
        true
    }
    pub fn clear(&mut self) {
        self.0 = 0;
    }
}

const SECOND: u64 = RATE as u64;
pub const VIDEO: u64 = SECOND * 5;
pub const HUD: u64 = SECOND * 3;

// Use the very same interval for painting and committing future ownership.
// At the beginning ten seconds are on screen, not just eight.
pub fn studio_window(frame: u64, duration: u64) -> (u64, u64) {
    let width = 10 * SECOND;
    let start = frame
        .saturating_sub(2 * SECOND)
        .min(duration.saturating_sub(width));
    (start, start + width)
}
pub fn horizon(frame: u64, duration: u64, video: bool, queued_through: u64) -> u64 {
    let view = if video {
        frame + VIDEO
    } else {
        studio_window(frame, duration).1
    };
    view.max(frame + HUD).min(duration).max(queued_through)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keyboard_is_bijective_across_all_three_octaves_and_skips_controls() {
        let mut seen = std::collections::BTreeSet::new();
        for midi in 48..=84 {
            let legend = label(midi).unwrap();
            assert!(seen.insert(legend));
            assert!(!"HPMVN".contains(legend));
            let data = isize::from(SCAN[usize::from(midi - 48)]) << 16;
            assert_eq!(pitch(data), Some(midi));
            assert_eq!(pitch(data | 1 << 24), None);
        }
        assert_eq!((pitch(0), label(36), label(85)), (None, None, None));
        assert_eq!(label(78), Some("6"));
        assert_eq!(label(76), Some("4"));
    }
    #[test]
    fn hold_duplicate_release_pause_and_resume_require_a_new_down() {
        let mut held = Held::default();
        for _ in 0..50 {
            assert!(held.edge(78, true, false));
            assert!(!held.edge(78, true, true));
            assert!(!held.edge(78, true, false));
            assert!(held.edge(72, true, false));
            assert!(held.edge(72, false, true));
            assert!(!held.edge(72, false, false));
            assert!(held.contains(78));
            held.clear();
            assert!(!held.edge(78, true, true));
            assert!(!held.edge(78, false, true));
            assert!(!held.contains(78));
        }
    }
    #[test]
    fn never_move_an_attack_in_any_view_or_in_the_device_queue() {
        let s = SECOND;
        assert_eq!(horizon(0, 20 * s, false, 0), 10 * s);
        assert_eq!(horizon(7 * s, 20 * s, false, 8 * s), 15 * s);
        assert_eq!(horizon(7 * s, 20 * s, true, 8 * s), 12 * s);
        assert_eq!(horizon(7 * s, 20 * s, true, 14 * s), 14 * s);
        assert_eq!(horizon(19 * s, 20 * s, false, 20 * s), 20 * s);
        assert_eq!(horizon(0, s, false, 0), s);
    }
}
