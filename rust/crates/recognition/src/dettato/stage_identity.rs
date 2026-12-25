//! Opt-in receipts for the isolated tracklet experiment. These observers
//! consume actual stage outputs; they never change a label, event or model.
//! No note rows, timestamps, MIDI or audio are included in their output.
use super::{INVALID, Stitched, Track, check, grouper::Row};
use std::{fmt::Write, sync::atomic::AtomicBool};

const LIMIT: usize = 200_000;
const IDENTITY: u8 = 0b01_1111;
const ROUTED: u8 = 0b11_1111;
const ATTACKS: u8 = 0b01_1101;
const RELEASES: u8 = 0b00_1110;
const FIELDS: [&str; 5] = ["on", "off", "pitch", "drum", "velocity"];
type Key = [u64; 6];

pub fn enabled() -> bool {
    std::env::var("PIANINO_DETTATO_STAGE_IDENTITY").as_deref() == Ok("1")
        && std::env::var("PIANINO_DETTATO_TRACKLET_HEAD_REPLAY").as_deref() == Ok("1")
        && std::env::var("PIANINO_DETTATO_PARTITION_REPLAY").as_deref() == Ok("1")
}

#[derive(Default)]
pub(super) struct Snapshot {
    // IEEE f64 seconds; the first five fields are precisely the existing
    // reader's identity. Program is kept separately for routing evidence.
    rows: Vec<Key>,
}

pub(super) struct LocalStages {
    pub before_render: Snapshot,
    pub after_render: Snapshot,
}

#[derive(Clone, Copy)]
enum Clock {
    Ieee,
    Ticks,
}

impl Clock {
    fn name(self) -> &'static str {
        match self {
            Self::Ieee => "ieee_f64_seconds",
            Self::Ticks => "ticks9600",
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        write!(text, "{b:02x}").unwrap();
    }
    text
}

impl Snapshot {
    pub(super) fn append(
        &mut self,
        program: u8,
        drum: bool,
        notes: &[[f64; 4]],
        stop: &AtomicBool,
    ) -> Result<(), String> {
        if program > 127 || self.rows.len().saturating_add(notes.len()) > LIMIT {
            return Err(INVALID.into());
        }
        self.rows.try_reserve(notes.len()).map_err(|_| INVALID)?;
        for &[on, off, pitch, velocity] in notes {
            check(stop)?;
            if !on.is_finite()
                || !off.is_finite()
                || on < 0.
                || off <= on
                || off > 1800.
                || !(0.0..=127.).contains(&pitch)
                || pitch.fract() != 0.
                || !(1.0..=127.).contains(&velocity)
                || velocity.fract() != 0.
            {
                return Err(INVALID.into());
            }
            // Python numeric equality treats -0.0 and +0.0 as identical.
            self.rows.push([
                (if on == 0. { 0.0 } else { on }).to_bits(),
                off.to_bits(),
                pitch as u64,
                u64::from(drum),
                velocity as u64,
                u64::from(if drum { 0 } else { program }),
            ]);
        }
        Ok(())
    }

    pub(super) fn tracks(tracks: &[Track], stop: &AtomicBool) -> Result<Self, String> {
        let mut out = Self::default();
        for t in tracks {
            out.append(t.program, t.drum, &t.notes, stop)?;
        }
        Ok(out)
    }

    fn song(song: &Stitched, stop: &AtomicBool) -> Result<Self, String> {
        let mut out = Self::default();
        for n in &song.notes {
            out.append(
                n.program,
                n.drum,
                &[[
                    n.note.start,
                    n.note.end,
                    f64::from(n.note.pitch),
                    f64::from(n.note.velocity),
                ]],
                stop,
            )?;
        }
        Ok(out)
    }

    fn keys(&self, clock: Clock, stop: &AtomicBool) -> Result<Vec<Key>, String> {
        let mut keys = Vec::new();
        keys.try_reserve_exact(self.rows.len())
            .map_err(|_| INVALID)?;
        for &row in &self.rows {
            check(stop)?;
            let mut key = row;
            if matches!(clock, Clock::Ticks) {
                key[0] = (f64::from_bits(row[0]) * 9600.).round_ties_even() as u64;
                key[1] = (f64::from_bits(row[1]) * 9600.).round_ties_even() as u64;
            }
            keys.push(key);
        }
        Ok(keys)
    }
}

fn projected(keys: &[Key], mask: u8) -> Vec<Key> {
    let mut rows = keys.to_vec();
    for row in &mut rows {
        for (i, value) in row.iter_mut().enumerate() {
            if mask & (1 << i) == 0 {
                *value = 0;
            }
        }
    }
    rows.sort_unstable();
    rows
}

fn shared(a: &[Key], b: &[Key], mask: u8, stop: &AtomicBool) -> Result<usize, String> {
    let (a, b) = (projected(a, mask), projected(b, mask));
    let (mut i, mut j, mut count) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        check(stop)?;
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                i += 1;
                j += 1;
                count += 1;
            }
        }
    }
    Ok(count)
}

fn digest(keys: &[Key], clock: Clock, mask: u8, stop: &AtomicBool) -> Result<String, String> {
    check(stop)?;
    let mut bytes = b"pianino-stage-identity-v1\0".to_vec();
    bytes.extend(clock.name().as_bytes());
    bytes.extend([0, mask]);
    bytes.extend((keys.len() as u64).to_le_bytes());
    for row in projected(keys, mask) {
        check(stop)?;
        for (i, value) in row.iter().enumerate() {
            if mask & (1 << i) != 0 {
                bytes.extend(value.to_le_bytes());
            }
        }
    }
    let value = hex(&pianino_midi::project_file::sha256(&bytes));
    check(stop)?;
    Ok(value)
}

fn summary(keys: &[Key], clock: Clock, stop: &AtomicBool) -> Result<String, String> {
    Ok(format!(
        r#"{{"notes":{},"identity_sha256":"{}","routed_sha256":"{}","attacks_sha256":"{}","releases_sha256":"{}"}}"#,
        keys.len(),
        digest(keys, clock, IDENTITY, stop)?,
        digest(keys, clock, ROUTED, stop)?,
        digest(keys, clock, ATTACKS, stop)?,
        digest(keys, clock, RELEASES, stop)?
    ))
}

fn compare(a: &Snapshot, b: &Snapshot, clock: Clock, stop: &AtomicBool) -> Result<String, String> {
    let (a, b) = (a.keys(clock, stop)?, b.keys(clock, stop)?);
    let common = shared(&a, &b, IDENTITY, stop)?;
    let mut fields = Vec::new();
    for (i, name) in FIELDS.iter().enumerate() {
        // Multiset projection evidence, not a guessed one-to-one pairing.
        // Counts can overlap when several fields change together.
        let extra = shared(&a, &b, IDENTITY ^ (1 << i), stop)? - common;
        fields.push(format!(r#""{name}":{extra}"#));
    }
    Ok(format!(
        r#"{{"baseline":{},"candidate":{},"identity_exact":{},"shared":{common},"removed":{},"added":{},"program_only_changes":{},"additional_matches_ignoring_field":{{{}}}}}"#,
        summary(&a, clock, stop)?,
        summary(&b, clock, stop)?,
        common == a.len() && common == b.len(),
        a.len() - common,
        b.len() - common,
        common - shared(&a, &b, ROUTED, stop)?,
        fields.join(",")
    ))
}

fn pair(a: &Snapshot, b: &Snapshot, stop: &AtomicBool) -> Result<String, String> {
    Ok(format!(
        r#"{{"ticks9600":{},"ieee_f64_seconds":{}}}"#,
        compare(a, b, Clock::Ticks, stop)?,
        compare(a, b, Clock::Ieee, stop)?
    ))
}

pub(super) fn local_pair(
    rows: &[Row],
    ratio: f64,
    baseline: &LocalStages,
    candidate: &LocalStages,
    stop: &AtomicBool,
) -> Result<String, String> {
    check(stop)?;
    let mut bytes = ratio.to_le_bytes().to_vec();
    for row in rows {
        check(stop)?;
        for value in row.meta {
            bytes.extend(value.to_le_bytes());
        }
    }
    let source = hex(&pianino_midi::project_file::sha256(&bytes));
    Ok(format!(
        r#"{{"tracklet_stage_identity":"v1","scope":"local","input_rows":{},"input_sha256":"{source}","before_render":{},"after_render":{}}}"#,
        rows.len(),
        pair(&baseline.before_render, &candidate.before_render, stop)?,
        pair(&baseline.after_render, &candidate.after_render, stop)?
    ))
}

pub fn emit_stitched_pair(
    baseline: &Stitched,
    candidate: &Stitched,
    stop: &AtomicBool,
) -> Result<(), String> {
    if !enabled() {
        return Ok(());
    }
    eprintln!("{}", stitched_pair(baseline, candidate, stop)?);
    Ok(())
}

fn stitched_pair(
    baseline: &Stitched,
    candidate: &Stitched,
    stop: &AtomicBool,
) -> Result<String, String> {
    if baseline.duration.to_bits() != candidate.duration.to_bits() {
        return Err(INVALID.into());
    }
    Ok(format!(
        r#"{{"tracklet_stage_identity":"v1","scope":"song","after_stitch":{}}}"#,
        pair(
            &Snapshot::song(baseline, stop)?,
            &Snapshot::song(candidate, stop)?,
            stop
        )?
    ))
}

fn smf_receipt(policy: &str, midi: &[u8], stop: &AtomicBool) -> Result<String, String> {
    check(stop)?;
    if !matches!(policy, "baseline" | "candidate")
        || !(14..=16 * 1024 * 1024).contains(&midi.len())
        || midi.get(..4) != Some(b"MThd")
    {
        return Err(INVALID.into());
    }
    let sha = hex(&pianino_midi::project_file::sha256(midi));
    check(stop)?;
    Ok(format!(
        r#"{{"tracklet_stage_identity":"v1","scope":"smf","policy":"{policy}","bytes":{},"sha256":"{sha}"}}"#,
        midi.len()
    ))
}

pub fn emit_smf(policy: &str, midi: &[u8], stop: &AtomicBool) -> Result<(), String> {
    if enabled() {
        eprintln!("{}", smf_receipt(policy, midi, stop)?);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
