//! Compatibility with PerformanceHistory3187.cs. Only the original fixed
//! scoring rules may use this namespace. Never convert a practice plan ID.
use crate::{Error, Score};
use pianino_midi::project_file::sha256;
use std::collections::HashSet;

mod skill;
mod virtual_piano;
pub use skill::Skill;
pub use virtual_piano::{conservative, with_skill};

/// Round-trip UTC stamp shared by 3.18.7 skill and performance records.
pub fn valid_utc(s: &str) -> bool {
    let pattern = b"0000-00-00T00:00:00.0000000Z";
    if s.len() != pattern.len() {
        return false;
    }
    for (b, &token) in s.bytes().zip(pattern) {
        if b != token && (token != b'0' || !b.is_ascii_digit()) {
            return false;
        }
    }
    let number = |part: &str| part.parse::<u32>().unwrap_or_default();
    let year = number(&s[..4]);
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match number(&s[5..7]) {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    year != 0
        && (1..=days).contains(&number(&s[8..10]))
        && number(&s[11..13]) < 24
        && number(&s[14..16]) < 60
        && number(&s[17..19]) < 60
}

const DOMAIN: &[u8] = b"PianinoStudio.NeonAssist.FixedLocal.v1";
const _: () = assert!(DOMAIN.len() < 128);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Assignment {
    pub id: i64,
    pub pitch: i32,
    pub key: i32,
    pub modifier: i32,
    pub key_position: i32,
    pub start_ms: f64,
    pub duration_ms: f64,
    /// Legacy NoteOwner3187. User = 0, Program = 1.
    pub owner: i32,
    pub auto_supported: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Identity {
    pub hash: String,
    pub level: i32,
    pub user_notes: usize,
    pub program_notes: usize,
    pub expected_attacks: usize,
}

fn number(value: f64) -> [u8; 8] {
    if value == 0.0 {
        [0; 8]
    } else {
        value.to_le_bytes()
    }
}

fn encode(notes: &[Assignment], level: i32, offset: f64) -> Result<(Vec<u8>, usize, usize), Error> {
    if !(0..=4).contains(&level) {
        return Err(Error::InvalidLevel);
    }
    if !(-250.0..=250.0).contains(&offset) {
        return Err(Error::InvalidTime);
    }
    if !(2..=2_000_000).contains(&notes.len()) {
        return Err(Error::InvalidNote);
    }
    let mut ids = HashSet::with_capacity(notes.len());
    let mut users = 0;
    for n in notes {
        if !(0..=127).contains(&n.pitch)
            || n.key < 0
            || n.modifier < 0
            || n.key_position < -1
            || !matches!(n.owner, 0 | 1)
            || n.start_ms < 0.0
            || n.duration_ms < 0.0
            || !(n.start_ms + n.duration_ms).is_finite()
            || !ids.insert(n.id)
        {
            return Err(Error::InvalidNote);
        }
        users += usize::from(n.owner == 0);
    }
    drop(ids);
    if users == 0 || users == notes.len() {
        return Err(Error::InvalidNote);
    }
    let mut sorted: Vec<_> = notes.iter().collect();
    // .NET compares signed zeros equally, then orders by the signed 64-bit ID.
    sorted.sort_unstable_by(|a, b| {
        a.start_ms
            .partial_cmp(&b.start_ms)
            .unwrap()
            .then(a.id.cmp(&b.id))
    });
    let mut bytes = Vec::with_capacity(1 + DOMAIN.len() + 16 + notes.len() * 45);
    // BinaryWriter uses a 7-bit encoded UTF-8 byte length for strings.
    bytes.push(DOMAIN.len() as u8);
    bytes.extend_from_slice(DOMAIN);
    bytes.extend(level.to_le_bytes());
    bytes.extend(number(offset));
    bytes.extend((notes.len() as i32).to_le_bytes());
    let mut last = None;
    let mut pitches = 0u128;
    let mut attacks = 0;
    for n in sorted {
        if last != Some(n.start_ms) {
            last = Some(n.start_ms);
            pitches = 0;
        }
        if n.owner == 0 {
            let bit = 1u128 << n.pitch;
            attacks += usize::from(pitches & bit == 0);
            pitches |= bit;
        }
        bytes.extend(n.id.to_le_bytes());
        for value in [n.pitch, n.key, n.modifier, n.key_position] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend(number(n.start_ms));
        bytes.extend(number(n.duration_ms));
        bytes.extend(n.owner.to_le_bytes());
        bytes.push(u8::from(n.auto_supported));
    }
    Ok((bytes, users, attacks))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(2 * bytes.len());
    for byte in bytes {
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

pub fn identity(notes: &[Assignment], level: i32, offset: f64) -> Result<Identity, Error> {
    let (bytes, users, attacks) = encode(notes, level, offset)?;
    Ok(Identity {
        hash: hex(&sha256(&bytes)),
        level,
        user_notes: users,
        program_notes: notes.len() - users,
        expected_attacks: attacks,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Session {
    CompletedFixedLocal,
    Stopped,
    Adaptive,
    Practice,
    Untimed,
    Assisted,
    Incomplete,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    chart: Identity,
    score: Score,
}

impl Identity {
    /// Check eligibility without modifying a legacy file or awarding practice points.
    pub fn record(&self, session: Session, score: Score) -> Option<Record> {
        let r = score.results;
        if session != Session::CompletedFixedLocal
            || r.expected() == 0
            || r.expected() != self.expected_attacks as u64
            || r.wrong > i32::MAX as u32
            || score.best_combo > r.hits()
            || score.points < 0
            || score.points as u64 > 4 * r.weight()
        {
            return None;
        }
        Some(Record {
            chart: self.clone(),
            score,
        })
    }
}

impl Record {
    /// Never compare different charts. Preserve the previous record on a tie.
    pub fn improves(&self, prior: &Self) -> Result<bool, Error> {
        if self.chart != prior.chart {
            return Err(Error::InvalidProfile);
        }
        let a = self.score;
        let b = prior.score;
        Ok(a.points
            .cmp(&b.points)
            .then_with(|| {
                let x = a.results.accuracy().unwrap();
                let y = b.results.accuracy().unwrap();
                x.total_cmp(&y)
            })
            .then(a.best_combo.cmp(&b.best_combo))
            .is_gt())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Results;

    const VECTORS: &str = include_str!("../tests/fixed3187.txt");

    fn chart(mode: usize) -> [Assignment; 4] {
        let note = |id, pitch, key, start_ms, duration_ms, owner| Assignment {
            id,
            pitch,
            key,
            modifier: 16,
            key_position: -1,
            start_ms,
            duration_ms,
            owner,
            auto_supported: id != 7,
        };
        let mut notes = [
            note(7, 72, 45, 12.625, 33.125, 1),
            note(10, 60, 62, -0.0, -0.0, 0),
            note(-9, 60, 62, 0.0, 1.125, 0),
            note(4_294_967_297, 64, 65, 0.0, 5.75, 0),
        ];
        match mode {
            2 => notes[1].key = 63,
            3 => notes[0].start_ms = 25.25,
            5 => notes[3].owner = 1,
            6 => notes.reverse(),
            _ => {}
        }
        notes
    }

    #[test]
    fn compare_framework_bytes_before_checksum_and_all_counts() {
        assert_eq!(VECTORS.lines().count(), 8);
        for (mode, expected) in VECTORS.lines().take(7).enumerate() {
            let notes = chart(mode);
            let level = if mode == 1 { 4 } else { 2 };
            let offset = if mode == 4 { -4.25 } else { -0.0 };
            let bytes = encode(&notes, level, offset).unwrap().0;
            assert_eq!(hex(&bytes), expected.split_whitespace().last().unwrap());
            let key = identity(&notes, level, offset).unwrap();
            let row = format!(
                "{mode} {} {} {} {} {}",
                key.hash,
                key.user_notes,
                key.program_notes,
                key.expected_attacks,
                hex(&bytes)
            );
            assert_eq!(row, expected);
        }
    }

    #[test]
    fn invalid_or_unavailable_chart_has_no_key() {
        let mut notes = chart(0);
        assert!(identity(&notes, 5, 0.0).is_err());
        assert!(identity(&notes, 2, f64::NAN).is_err());
        assert!(identity(&notes, 2, -250.01).is_err());
        assert!(identity(&notes[1..], 2, 0.0).is_err());
        for bad in [2, -1, 3] {
            notes[0].owner = bad;
            assert!(identity(&notes, 2, 0.0).is_err());
        }
        notes = chart(0);
        notes[0].id = notes[1].id;
        assert!(identity(&notes, 2, 0.0).is_err());
        notes = chart(0);
        notes[0].duration_ms = f64::INFINITY;
        assert!(identity(&notes, 2, 0.0).is_err());
    }

    #[test]
    fn compare_record_order_and_refuse_other_sessions() {
        let mut notes = chart(0).to_vec();
        for pitch in [70, 90, 127] {
            let mut n = notes[1];
            n.pitch = pitch;
            n.id = i64::from(pitch);
            notes.push(n);
        }
        let key = identity(&notes, 2, 0.0).unwrap();
        let score = |points, n, best_combo, wrong| Score {
            points,
            combo: 0,
            best_combo,
            results: Results::new(n, 0, 0, 5 - n, wrong),
        };
        let best = score(300, 3, 2, 0);
        let fixed = Session::CompletedFixedLocal;
        let prior = key.record(fixed, best).unwrap();
        let mut actual = String::from("better ");
        for other in [
            score(301, 2, 1, 0),
            score(299, 5, 5, 0),
            score(300, 4, 1, 0),
            score(300, 3, 3, 0),
            best,
            score(300, 3, 3, 1),
        ] {
            let wins = key.record(fixed, other).unwrap().improves(&prior).unwrap();
            actual.push(if wins { '1' } else { '0' });
        }
        assert_eq!(actual, VECTORS.lines().last().unwrap());
        for mode in [
            Session::Practice,
            Session::Adaptive,
            Session::Stopped,
            Session::Assisted,
            Session::Untimed,
            Session::Incomplete,
        ] {
            assert!(key.record(mode, best).is_none());
        }
        let other = identity(&notes, 2, 10.0).unwrap();
        let changed = other.record(fixed, best).unwrap();
        assert!(changed.improves(&prior).is_err());
        assert!(key.record(fixed, score(1201, 3, 2, 0)).is_none());
        assert!(key.record(fixed, score(300, 3, 4, 0)).is_none());
        assert!(key.record(fixed, Score::default()).is_none());
    }
}
