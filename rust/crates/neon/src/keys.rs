//! Physical positions on the local keyboard (US legends, set 1). The letter
//! printed by the current Windows layout is deliberately not used for pitch.
//! During Virtual Piano play, letter shortcuts yield to notes. No global hooks.
use pianino_preview::RATE;

pub(crate) mod score;

const LOW: u8 = 48;
const SCAN: [u8; 37] = [
    30, 31, 32, 33, 34, 36, 37, 38, 39, 40, 51, 52, 16, 17, 18, 19, 20, 21, 22, 23, 24, 26, 27, 43,
    41, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13,
];
const LABEL: &[u8; 37] = b"ASDFGJKL;',.QWERTYUIO[]\\`1234567890-=";

// White keys from C2 to C7. Lowercase and uppercase are different pitches.
// Derive the input from the same symbols displayed by the HUD, independently
// of character translation, Caps Lock and the current Windows language.
const VIRTUAL: &[u8; 61] = b"1!2@34$5%6^78*9(0qQwWeErtTyYuiIoOpPasSdDfgGhHjJklLzZxcCvVbBnm";
const DIGITS: &[u8; 10] = b"!@#$%^&*()";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mapping {
    Virtual,
    Studio,
}

impl Mapping {
    #[cfg(any(windows, test))]
    pub fn preparation(self) -> pianino_assist::majestic::Layout {
        let mut keys = [None; 128];
        for code in 1..=53u8 {
            for shift in [false, true] {
                if let Some(pitch) = self.pitch(isize::from(code) << 16, shift) {
                    keys[pitch as usize] = Some(pianino_assist::majestic::Key { code, shift });
                }
            }
        }
        keys
    }
    // FixedLocal.v1 uses the upper-case base character and the white-key
    // ordinal. A Windows scan code belongs to the input path only.
    pub fn record_keys(self) -> [Option<(i32, i32, i32)>; 128] {
        let mut records = [None; 128];
        let mut position = -1;
        let mut base = 0;
        for (pitch, key) in self.preparation().into_iter().enumerate() {
            let Some(key) = key else { continue };
            if self == Self::Studio {
                records[pitch] = Some((i32::from(key.code), 0, pitch as i32 - 48));
            } else {
                if !key.shift {
                    position += 1;
                    base = i32::from(VIRTUAL[pitch - 36].to_ascii_uppercase());
                }
                records[pitch] = Some((base, i32::from(key.shift), position));
            }
        }
        records
    }

    pub fn label(self, pitch: u8) -> Option<&'static str> {
        let (low, legends): (u8, &[u8]) = match self {
            Self::Studio => (LOW, LABEL),
            Self::Virtual => (36, VIRTUAL),
        };
        let i = usize::from(pitch.checked_sub(low)?);
        std::str::from_utf8(legends.get(i..=i)?).ok()
    }

    pub fn pitch(self, data: isize, shifted: bool) -> Option<u8> {
        if data & (1 << 24) != 0 {
            return None;
        }
        let scan = ((data >> 16) & 255) as u8;
        if self == Self::Studio {
            if shifted {
                return None;
            }
            return SCAN.iter().position(|&k| k == scan).map(|i| LOW + i as u8);
        }
        let key = match scan {
            2..=11 if shifted => DIGITS[usize::from(scan - 2)],
            2..=11 => b"1234567890"[usize::from(scan - 2)],
            16..=25 => b"qwertyuiop"[usize::from(scan - 16)],
            30..=38 => b"asdfghjkl"[usize::from(scan - 30)],
            44..=50 => b"zxcvbnm"[usize::from(scan - 44)],
            _ => return None,
        };
        let symbol = if shifted {
            key.to_ascii_uppercase()
        } else {
            key
        };
        VIRTUAL
            .iter()
            .position(|&k| k == symbol)
            .map(|i| 36 + i as u8)
    }

    // A key-up remains paired with the original key-down even if Shift was
    // released first. Never re-trigger the other pitch of the same key.
    pub fn held(self, data: isize, held: &Held) -> Option<u8> {
        [false, true]
            .into_iter()
            .filter_map(|shift| self.pitch(data, shift))
            .find(|&p| held.contains(p))
    }
}

#[derive(Default)]
pub struct Held(u64);
impl Held {
    pub fn contains(&self, pitch: u8) -> bool {
        (36..=96).contains(&pitch) && self.0 & (1 << (pitch - 36)) != 0
    }
    // Keep key-down identity separate from attack matching. A held wrong key
    // cannot turn into a valid attack by waiting for the playhead to catch up.
    pub fn edge(&mut self, note: u8, down: bool, repeated: bool) -> bool {
        if !(36..=96).contains(&note) || (down && repeated) || down == self.contains(note) {
            return false;
        }
        self.0 ^= 1 << (note - 36);
        true
    }
    pub fn clear(&mut self) {
        self.0 = 0;
    }
}

const SECOND: u64 = RATE as u64;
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
pub fn horizon(frame: u64, duration: u64, queued_through: u64) -> u64 {
    let view = studio_window(frame, duration).1;
    view.max(frame + HUD).min(duration).max(queued_through)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn record_keys_follow_white_positions_and_share_the_black_key_base() {
        let keys = Mapping::Virtual.record_keys();
        let mut pitch = 36;
        for (position, &key) in b"1234567890QWERTYUIOPASDFGHJKLZXCVBNM".iter().enumerate() {
            let white = (i32::from(key), 0, position as i32);
            assert_eq!(keys[pitch], Some(white));
            pitch += 1;
            if pitch <= 96 && matches!(pitch % 12, 1 | 3 | 6 | 8 | 10) {
                assert_eq!(keys[pitch], Some((white.0, 1, white.2)));
                pitch += 1;
            }
        }
        assert_eq!(pitch, 97);
        assert_eq!(keys.iter().flatten().count(), 61);
        assert_eq!(Mapping::Studio.record_keys()[60], Some((16, 0, 12)));
    }

    #[test]
    fn virtual_piano_uses_36_white_and_25_shifted_keys() {
        let m = Mapping::Virtual;
        let mut all = std::collections::BTreeSet::new();
        let mut n = [0, 0];
        for scan in 0..=255 {
            let key = scan << 16;
            for shift in [false, true] {
                assert_eq!(m.pitch(key | (1 << 24), shift), None);
                if let Some(p) = m.pitch(key, shift) {
                    assert_eq!(shift, matches!(p % 12, 1 | 3 | 6 | 8 | 10));
                    assert!(all.insert(p));
                    assert_eq!(m.label(p).unwrap().len(), 1);
                    n[shift as usize] += 1;
                    let mut held = Held::default();
                    assert!(held.edge(p, true, false));
                    assert_eq!(m.held(key, &held), Some(p));
                    assert!(held.edge(p, false, false));
                    assert_eq!(m.held(key, &held), None);
                }
            }
        }
        assert_eq!(n, [36, 25]);
        assert_eq!(all, (36..=96).collect());
        assert_eq!(m.label(60), Some("t"));
        assert_eq!(m.label(78), Some("G"));
        assert_eq!(m.pitch(34 << 16, true), Some(78));
        assert_eq!(m.pitch(34 << 16, false), Some(77));
        assert_eq!(m.pitch(4 << 16, true), None);
        assert_eq!((m.label(35), m.label(97)), (None, None));
    }
    #[test]
    fn v_and_shift_v_are_distinct_virtual_keys_even_if_shift_is_released_first() {
        let key = 47 << 16;
        let m = Mapping::Virtual;
        assert_eq!(m.pitch(key, false), Some(91));
        assert_eq!(m.pitch(key, true), Some(92));
        assert_eq!((m.label(91), m.label(92)), (Some("v"), Some("V")));
        let mut held = Held::default();
        assert!(held.edge(92, true, false));
        assert_eq!(m.held(key, &held), Some(92));
        assert!(held.edge(92, false, false));
        assert_eq!(m.held(key, &held), None);
    }
    #[test]
    fn keyboard_is_bijective_across_all_three_octaves_and_skips_controls() {
        let label = |p| Mapping::Studio.label(p);
        let pitch = |d| Mapping::Studio.pitch(d, false);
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
    fn protect_the_full_studio_window_and_every_frame_already_queued() {
        let s = SECOND;
        assert_eq!(horizon(0, 20 * s, 0), 10 * s);
        assert_eq!(horizon(2 * s, 20 * s, 0), 10 * s);
        assert_eq!(horizon(2 * s + 1, 20 * s, 0), 10 * s + 1);
        assert_eq!(horizon(7 * s, 20 * s, 8 * s), 15 * s);
        assert_eq!(horizon(7 * s, 20 * s, 16 * s), 16 * s);
        assert_eq!(horizon(19 * s, 20 * s, 20 * s), 20 * s);
        assert_eq!(horizon(0, s, 0), s);
    }
}

#[cfg(test)]
mod preparation_tests {
    use super::*;
    use pianino_assist::majestic::{Profile, Tempo, analyze, prepare};
    use pianino_midi::Project;
    #[test]
    fn legacy_dense_fixture_keeps_every_attack_and_requires_explicit_tempo_choice() {
        let project = Project::new(include_bytes!("../../../fixtures/t08-dense.mid")).unwrap();
        let layout = Mapping::Virtual.preparation();
        let full = prepare(&project, &layout, Tempo::Keep).unwrap();
        assert_eq!(full.report.after.late_us, 386200);
        assert_eq!(full.report.speed, 100);
        assert!(full.midi().is_err());
        let slow = prepare(&project, &layout, Tempo::AllowSlower).unwrap();
        assert!(slow.report.playable());
        assert_eq!(slow.report.speed, 46);
        assert_eq!(slow.song.notes.len(), 21);
        assert_eq!(project.song().notes[1].start_us, 112690);
        assert_eq!(
            analyze(&project.song().notes, &layout, 100, Profile::Reliable)
                .unwrap()
                .late_us,
            626200
        );
    }
    #[test]
    fn same_physical_key_rechecked_against_layout_and_shift() {
        let mut notes = pianino_midi::parse(include_bytes!("../../../fixtures/t08-majestic.mid"))
            .unwrap()
            .notes;
        notes.truncate(2);
        notes[0].pitch = 60;
        notes[1].pitch = 61;
        notes[1].start_us = notes[0].start_us;
        let a = analyze(
            &notes,
            &Mapping::Virtual.preparation(),
            100,
            Profile::Preparation,
        )
        .unwrap();
        assert_eq!((a.conflicts, a.shifts, a.late_us), (1, 1, 32_000));
        let b = analyze(
            &notes,
            &Mapping::Studio.preparation(),
            100,
            Profile::Preparation,
        )
        .unwrap();
        assert_eq!((b.conflicts, b.shifts, b.late_us), (0, 0, 0));
    }
    #[test]
    fn game_copy_from_midi_and_recognition_does_not_slow_a_playable_score() {
        for (file, bytes) in [
            (
                "majestic",
                include_bytes!("../../../fixtures/t08-majestic.mid").as_slice(),
            ),
            (
                "recognized",
                include_bytes!("../../../fixtures/p06-transcribed.mid").as_slice(),
            ),
            (
                "dettato",
                include_bytes!("../../../fixtures/dettato.mid").as_slice(),
            ),
        ] {
            let project = Project::new(bytes).unwrap();
            let layout = Mapping::Virtual.preparation();
            let first = prepare(&project, &layout, Tempo::AllowSlower).unwrap();
            println!("{file} {:?} count={}", first.report, first.song.notes.len());
            assert_eq!(first.report.speed, 100);
            assert!(first.report.playable());
            assert!(
                first
                    .song
                    .notes
                    .iter()
                    .all(|n| (36..=96).contains(&n.pitch) && n.channel != 9)
            );
            if file == "majestic" {
                // A melodic attack snaps the second group to 4.006 s. A
                // further group at 6 s would leave less than the 2 s minimum.
                let times: Vec<_> = first
                    .song
                    .notes
                    .iter()
                    .zip(&first.generated)
                    .filter(|(_, b)| **b)
                    .map(|(n, _)| n.start_us)
                    .collect();
                assert_eq!(
                    times,
                    [
                        2_000_000, 2_000_000, 2_000_000, 4_006_000, 4_006_000, 4_006_000
                    ]
                );
                assert_eq!(
                    (
                        first.report.folded,
                        first.report.drums,
                        first.report.merged,
                        first.report.added
                    ),
                    (2, 2, 1, 6)
                );
            }
            let saved = first.midi().unwrap();
            let second = prepare(&Project::new(saved).unwrap(), &layout, Tempo::Keep).unwrap();
            assert_eq!(second.midi().unwrap(), saved);
            assert_eq!(bytes, project.bytes());
            if let Some(folder) = std::env::var_os("PIANINO_T08_OUTPUT") {
                first
                    .save(&std::path::PathBuf::from(folder).join(format!("{file}.majestic.mid")))
                    .unwrap()
            }
        }
    }
}
