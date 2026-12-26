//! Read only the local 3.18.7 Virtual Piano skill record.
//! Nothing here can grant a combination that was not tested together.
use super::{Assignment, valid_utc};
use pianino_midi::legacy::JsonReader;

const BAD: &str = "Повреждён профиль навыков 3.18.7";
const LAYOUT: &str = "piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm";
const FIELDS: &[&str] = &[
    "Schema",
    "Layout",
    "TestedUtc",
    "NotesPerSecond",
    "RepeatGapMs",
    "MaxTravel",
    "ChordKeys",
    "TimingOffsetMs",
    "TimingSpreadMs",
    "Correct",
    "Total",
    "Wrong",
    "VerifiedChords",
];

#[derive(Clone, Debug)]
pub struct Skill {
    pub(super) rate: f64,
    pub(super) gap: f64,
    pub(super) travel: i32,
    pub(super) chord: u32,
    offset: f64,
    verified: Vec<(i32, u128)>,
    tested_utc: Option<String>,
}

impl Default for Skill {
    fn default() -> Self {
        Self {
            rate: 3.0,
            gap: 200.0,
            travel: 8,
            chord: 1,
            offset: 0.0,
            verified: Vec::new(),
            tested_utc: None,
        }
    }
}

fn signature(s: &str) -> Result<(i32, u128), &'static str> {
    let (mode, keys) = s.split_once(':').ok_or(BAD)?;
    if s.len() > 64 || !matches!(mode, "0" | "1") {
        return Err(BAD);
    }
    let mut mask = 0u128;
    let mut last = 0;
    for token in keys.split(',') {
        let key = token.parse::<u8>().map_err(|_| BAD)?;
        if !(key.is_ascii_digit() || key.is_ascii_uppercase()) || key <= last || token.len() != 2 {
            return Err(BAD);
        }
        last = key;
        mask |= 1u128 << key;
    }
    if !(2..=5).contains(&mask.count_ones()) {
        return Err(BAD);
    }
    Ok((i32::from(mode == "1"), mask))
}

fn count(r: &mut JsonReader<'_>) -> Result<u32, &'static str> {
    r.number()?.parse().map_err(|_| BAD)
}

impl Skill {
    pub const LIMIT: usize = 128 * 1024;

    /// Versioned semantic identity for a saved musical review. This is data
    /// encoding, independent from Debug formatting and the profile JSON order.
    pub fn identity_bytes(&self) -> Vec<u8> {
        let mut bytes = b"Pianino.SkillIdentity.v1\0".to_vec();
        for value in [self.rate, self.gap, self.offset] {
            bytes.extend(
                (if value == 0. { 0f64 } else { value })
                    .to_bits()
                    .to_le_bytes(),
            );
        }
        bytes.extend(self.travel.to_le_bytes());
        bytes.extend(self.chord.to_le_bytes());
        let mut verified = self.verified.clone();
        verified.sort_unstable();
        verified.dedup();
        bytes.extend((verified.len() as u32).to_le_bytes());
        for (mode, keys) in verified {
            bytes.extend(mode.to_le_bytes());
            bytes.extend(keys.to_le_bytes());
        }
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > Self::LIMIT {
            return Err(BAD);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| BAD)?;
        let mut r = JsonReader::new(text.strip_prefix('\u{feff}').unwrap_or(text));
        let mut profile = Self::default();
        let (mut correct, mut total) = (0, 0);
        r.object(FIELDS, |r, field| {
            match field {
                "Schema" if count(r)? == 1 => {}
                "Layout" => {
                    if r.string()? != LAYOUT {
                        return Err("Профиль навыков от другой раскладки");
                    }
                }
                "TestedUtc" => {
                    let utc = r.string()?;
                    if !valid_utc(&utc) {
                        return Err(BAD);
                    }
                    profile.tested_utc = Some(utc.into_owned());
                }
                "NotesPerSecond" => profile.rate = r.real()?,
                "RepeatGapMs" => profile.gap = r.real()?,
                "MaxTravel" => profile.travel = r.number()?.parse().map_err(|_| BAD)?,
                "ChordKeys" => profile.chord = count(r)?,
                "TimingOffsetMs" => profile.offset = r.real()?,
                "TimingSpreadMs" if (0.0..=100.0).contains(&r.real()?) => {}
                "Correct" => correct = count(r)?,
                "Total" => total = count(r)?,
                "Wrong" if count(r)? <= 10000 => {}
                "VerifiedChords" => r.array(|r| {
                    if profile.verified.len() == 256 {
                        return Err(BAD);
                    }
                    profile.verified.push(signature(&r.string()?)?);
                    Ok(())
                })?,
                _ => return Err(BAD),
            }
            Ok(())
        })?;
        r.finish()?;
        let largest = profile
            .verified
            .iter()
            .map(|(_, k)| k.count_ones())
            .max()
            .unwrap_or(1);
        if !(1.0..=12.0).contains(&profile.rate)
            || !(70.0..=1000.0).contains(&profile.gap)
            || !(1..=60).contains(&profile.travel)
            || !(-250.0..=250.0).contains(&profile.offset)
            || !(12..=total).contains(&correct)
            || total > 256
            || profile.chord != largest
        {
            return Err(BAD);
        }
        Ok(profile)
    }

    pub fn limits(&self) -> (f64, u32, usize) {
        (self.rate, self.chord, self.verified.len())
    }

    pub fn offset_ms(&self) -> f64 {
        self.offset
    }

    /// A conservative default is not a measured profile. Provenance is kept
    /// separately from the historical, scoring-only semantic identity.
    pub fn tested_utc(&self) -> Option<&str> {
        self.tested_utc.as_deref()
    }

    /// Physical white-key ordinal and modifier for this profile's exact
    /// piano61-v1 layout. It must never be applied to a different keyboard.
    pub fn local_fingering(pitch: u8) -> Option<crate::Fingering> {
        const KEYS: &[u8] = b"1!2@34$5%6^78*9(0qQwWeErtTyYuiIoOpPasSdDfgGhHjJklLzZxcCvVbBnm";
        const BASE: &[u8] = b"1234567890qwertyuiopasdfghjklzxcvbnm";
        let symbol = *KEYS.get(usize::from(pitch.checked_sub(36)?))?;
        let (base, shift) = if let Some(index) = b"!@#$%^&*()".iter().position(|&k| k == symbol) {
            (b"1234567890"[index], true)
        } else {
            (symbol.to_ascii_lowercase(), symbol.is_ascii_uppercase())
        };
        Some(crate::Fingering {
            key: BASE.iter().position(|&k| k == base)? as u8,
            shift,
        })
    }

    pub fn local_profile(&self) -> Result<crate::PartProfile, crate::Error> {
        if self.tested_utc.is_none() {
            return Err(crate::Error::InvalidProfile);
        }
        const BASE: &[u8] = b"1234567890QWERTYUIOPASDFGHJKLZXCVBNM";
        let chords = self
            .verified
            .iter()
            .map(|&(_, mask)| {
                BASE.iter().enumerate().fold(0, |out, (index, &key)| {
                    out | (u128::from(mask & (1u128 << key) != 0) << index)
                })
            })
            .collect();
        Ok(crate::PartProfile {
            notes_per_second: self.rate,
            held_keys: self.chord,
            repeat_ms: self.gap,
            lowest: 36,
            highest: 96,
            // The exercise measured a maximum distance, not a travel speed.
            // The planner checks that distance directly instead of inventing
            // a per-key delay from it.
            travel_us: 0,
            shift_us: 0,
            chords,
        })
    }

    pub(crate) fn local_travel(&self) -> u8 {
        self.travel as u8
    }

    pub(crate) fn local_chord(&self, shift: bool, positions: u128) -> bool {
        const BASE: &[u8] = b"1234567890QWERTYUIOPASDFGHJKLZXCVBNM";
        if positions >> BASE.len() != 0 {
            return false;
        }
        let keys = BASE.iter().enumerate().fold(0, |out, (index, &key)| {
            out | (u128::from(positions & (1u128 << index) != 0) << key)
        });
        self.verified
            .iter()
            .any(|&(mode, verified)| mode == i32::from(shift) && verified & keys == keys)
    }

    pub(super) fn covers(&self, n: &Assignment, notes: &[Assignment], held: &[usize]) -> bool {
        if held.is_empty() {
            return true;
        }
        let mut mask = 1u128 << n.key;
        for &i in held {
            let other = &notes[i];
            let bit = 1u128 << other.key;
            if other.modifier != n.modifier || mask & bit != 0 {
                return false;
            }
            mask |= bit;
        }
        self.verified
            .iter()
            .any(|&(mode, keys)| mode == n.modifier && keys & mask == mask)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixed::with_skill;

    const EXAMPLE: &str = r#"{
        "Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm",
        "TestedUtc":"2026-12-16T01:00:00.1234567Z","NotesPerSecond":8,
        "RepeatGapMs":120,"MaxTravel":1,"ChordKeys":3,
        "TimingOffsetMs":-12.3456789,"TimingSpreadMs":14,"Correct":37,
        "Total":45,"Wrong":2,"VerifiedChords":["0:56,84,89","0:57,84"]
    }"#;

    #[test]
    fn review_identity_has_a_pinned_encoding_and_normalizes_equivalent_profiles() {
        assert_eq!(
            pianino_midi::project_file::sha256(&Skill::default().identity_bytes()),
            [
                235, 217, 190, 142, 136, 191, 166, 45, 121, 247, 42, 56, 168, 195, 73, 208, 24,
                204, 222, 216, 178, 117, 27, 221, 110, 171, 185, 44, 17, 24, 91, 86
            ]
        );
        let mut skill = Skill::decode(EXAMPLE.as_bytes()).unwrap();
        skill.offset = 0.;
        let identity = skill.identity_bytes();
        skill.offset = -0.;
        skill.verified.reverse();
        skill.verified.push(skill.verified[0]);
        assert_eq!(skill.identity_bytes(), identity);
    }

    #[test]
    fn every_scoring_limit_and_verified_combination_changes_review_identity() {
        let before = Skill::decode(EXAMPLE.as_bytes()).unwrap().identity_bytes();
        for change in [
            |s: &mut Skill| s.rate += 0.25,
            |s: &mut Skill| s.gap += 1.,
            |s: &mut Skill| s.travel += 1,
            |s: &mut Skill| s.chord += 1,
            |s: &mut Skill| s.offset += 0.0000001,
            |s: &mut Skill| s.verified[0].0 ^= 1,
            |s: &mut Skill| s.verified[0].1 ^= 1u128 << 57,
        ] {
            let mut skill = Skill::decode(EXAMPLE.as_bytes()).unwrap();
            change(&mut skill);
            assert_ne!(skill.identity_bytes(), before);
        }
    }

    #[test]
    fn reject_bad_identity_limits_and_ambiguous_documents() {
        let skill = Skill::decode(EXAMPLE.as_bytes()).unwrap();
        assert_eq!(skill.offset_ms(), -12.3456789);
        for (before, after) in [
            ("piano61-v1", "studio"),
            ("2026-12-16", "2026-02-29"),
            ("01:00:00", "24:00:00"),
            ("\"Schema\":1", "\"Schema\":2"),
            ("\"Correct\":37", "\"Correct\":11"),
            ("\"Correct\":37", "\"Correct\":46"),
            ("\"Total\":45", "\"Total\":257"),
            ("\"Wrong\":2", "\"Wrong\":-1"),
            ("\"Wrong\":2", "\"Wrong\":2,\"Wrong\":2"),
            ("\"ChordKeys\":3", "\"ChordKeys\":2"),
            ("-12.3456789", "250.0001"),
            ("\"MaxTravel\":1", "\"MaxTravel\":0"),
            ("\"TimingSpreadMs\":14", "\"TimingSpreadMs\":101"),
            ("\"NotesPerSecond\":8", "\"NotesPerSecond\":13"),
            ("\"RepeatGapMs\":120", "\"RepeatGapMs\":69"),
            ("0:56,84,89", "0:56,84,84"),
            ("0:56,84,89", "0:84,56,89"),
            ("0:56,84,89", "0:56,60,89"),
            ("0:56,84,89", "0:56,084,89"),
            ("0:56,84,89", "2:56,84,89"),
        ] {
            let bad = EXAMPLE.replace(before, after);
            assert_ne!(bad, EXAMPLE);
            assert!(Skill::decode(bad.as_bytes()).is_err(), "{before}");
        }
        let mut full = EXAMPLE.as_bytes().to_vec();
        full.resize(Skill::LIMIT, b' ');
        assert!(Skill::decode(&full).is_ok());
        full.push(b' ');
        assert!(Skill::decode(&full).is_err());
        let excess = EXAMPLE.replace("0:57,84", &vec!["0:57,84"; 256].join("\",\""));
        assert!(Skill::decode(excess.as_bytes()).is_err());
    }

    fn note(id: i64, pitch: i32, key: i32, key_position: i32, start_ms: f64) -> Assignment {
        Assignment {
            id,
            pitch,
            key,
            key_position,
            start_ms,
            duration_ms: 100.0,
            owner: 1,
            auto_supported: true,
            modifier: 0,
        }
    }

    #[test]
    fn require_a_single_tested_superset_and_enforce_modifier() {
        let skill = Skill::decode(EXAMPLE.as_bytes()).unwrap();
        let pair = [note(1, 48, 56, 7, 0.0), note(2, 60, 84, 14, 0.0)];
        let mut notes = pair;
        with_skill(&mut notes, 4, 100, &skill).unwrap();
        assert_eq!(notes.map(|n| n.owner), [0, 0]);
        let mut black = pair;
        for n in &mut black {
            n.modifier = 1;
            n.pitch += 1;
        }
        with_skill(&mut black, 4, 100, &skill).unwrap();
        assert_eq!(black.map(|n| n.owner), [1, 0]);
        let mut mixed = [pair[0], pair[1], note(3, 50, 57, 8, 0.0)];
        with_skill(&mut mixed, 4, 100, &skill).unwrap();
        assert_eq!(mixed.map(|n| n.owner), [1, 0, 0]);
    }

    #[test]
    fn travel_does_not_reconsider_an_earlier_rejected_candidate() {
        let skill = Skill::decode(EXAMPLE.as_bytes()).unwrap();
        let mut notes = [
            note(1, 48, 56, 7, 0.0),
            note(2, 48, 56, 7, 1100.0),
            note(3, 60, 84, 14, 1100.0),
        ];
        with_skill(&mut notes, 4, 100, &skill).unwrap();
        assert_eq!(notes.map(|n| n.owner), [0, 0, 1]);
    }
}
