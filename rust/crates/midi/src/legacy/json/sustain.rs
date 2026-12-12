//! Provenance for saved Majestic keyboard projections. The historical digest
//! detects edits, not authorship. Verify every claimed boundary before using
//! any of them. A stale claim must never trigger the unmarked-file migration.
use super::{Document, Read, Reader, time};
use crate::{
    MAX_NOTES,
    legacy::{Attack, Sustain, SustainSpan},
    project_file::sha256,
};
use std::collections::HashMap;

mod build;
mod legacy;
#[cfg(test)]
mod tests;

const EPS: f64 = 0.00001;

#[derive(Default)]
pub(super) struct Plan {
    projection: [u8; 32],
    mappings: [u8; 32],
    normal: u32,
    reference: u32,
    spans: Vec<Span>,
}
#[derive(Default)]
struct Span {
    pitch: u8,
    start: f64,
    end: f64,
    repeats: Vec<f64>,
}

#[derive(Default)]
pub(super) struct Provenance {
    pub verified: Option<Sustain>,
    pub invalid: bool,
    pub removed: usize,
}

pub(crate) fn hash(r: &mut Reader<'_>) -> Read<[u8; 32]> {
    let s = r.string()?;
    const INVALID: &str = "Некорректная контрольная сумма MajesticSustain";
    if s.len() != 64 || !s.bytes().all(|c| matches!(c,b'0'..=b'9'|b'a'..=b'f')) {
        return Err(INVALID);
    }
    let mut out = [0; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|_| INVALID)?;
    }
    Ok(out)
}

fn span(r: &mut Reader<'_>, total: &mut usize) -> Read<Span> {
    let mut s = Span::default();
    r.object(&["Pitch", "StartMs", "EndMs", "RepeatsMs"], |r, key| {
        match key {
            "Pitch" => s.pitch = r.int(36, 96)? as u8,
            "StartMs" => s.start = time(r)?,
            "EndMs" => s.end = time(r)?,
            "RepeatsMs" => r.array(|r| {
                if *total >= MAX_NOTES {
                    return Err("Слишком много повторных атак");
                }
                s.repeats.push(time(r)?);
                *total += 1;
                Ok(())
            })?,
            _ => r.skip(4)?,
        }
        Ok(())
    })?;
    if s.repeats.is_empty()
        || s.repeats[0] <= s.start
        || s.repeats[s.repeats.len() - 1] >= s.end
        || s.repeats.windows(2).any(|w| w[0] >= w[1])
    {
        return Err("Время повторов должно строго возрастать внутри исходной ноты");
    }
    Ok(s)
}

pub(super) fn read(r: &mut Reader<'_>) -> Read<Plan> {
    let mut plan = Plan::default();
    let mut total = 0;
    r.object(
        &[
            "Version",
            "ProjectionSha256",
            "MappingsSha256",
            "NormalDelayMs",
            "TimingReferenceNormalMs",
            "Spans",
        ],
        |r, key| {
            match key {
                "Version" => {
                    r.int(1, 1)?;
                }
                "ProjectionSha256" => plan.projection = hash(r)?,
                "MappingsSha256" => plan.mappings = hash(r)?,
                "NormalDelayMs" => plan.normal = r.int(1, 3_600_000)? as u32,
                "TimingReferenceNormalMs" => plan.reference = r.int(1, 3_600_000)? as u32,
                "Spans" => r.array(|r| {
                    plan.spans.push(span(r, &mut total)?);
                    Ok(())
                })?,
                _ => r.skip(2)?,
            }
            Ok(())
        },
    )?;
    Ok(plan)
}

// BinaryWriter writes little-endian Int32 and IEEE-754 doubles. Keep
// Math.Round(x, 5) as a double for hashing (including the sign of zero).
fn rounded(value: f64) -> f64 {
    (value * 100_000.).round_ties_even() / 100_000.
}
fn key(value: f64) -> u64 {
    (value * 100_000.).round_ties_even() as u64
}
pub(crate) fn projection_hash(notes: &[Attack]) -> [u8; 32] {
    let mut bytes = Vec::with_capacity(4 + 28 * notes.len());
    bytes.extend((notes.len() as i32).to_le_bytes());
    for n in notes {
        bytes.extend(rounded(n.start_ms).to_le_bytes());
        bytes.extend(rounded(n.duration_ms).to_le_bytes());
        bytes.extend(i32::from(n.pitch).to_le_bytes());
        bytes.extend(i32::from(n.velocity).to_le_bytes());
        bytes.extend((n.character as i32).to_le_bytes());
    }
    sha256(&bytes)
}
pub(crate) fn mapping_hash(mappings: &[(char, char)]) -> [u8; 32] {
    let mut ordered = mappings.to_vec();
    ordered.sort_unstable_by_key(|v| v.0);
    let mut bytes = Vec::with_capacity(4 + 8 * ordered.len());
    bytes.extend((ordered.len() as i32).to_le_bytes());
    for (from, to) in ordered {
        bytes.extend((from as i32).to_le_bytes());
        bytes.extend((to as i32).to_le_bytes());
    }
    sha256(&bytes)
}

impl Plan {
    fn verify(&self, notes: &[Attack]) -> Option<Sustain> {
        if self.projection != projection_hash(notes) {
            return None;
        }
        let mut by_key = HashMap::with_capacity(notes.len());
        for (i, n) in notes.iter().enumerate() {
            if by_key.insert((n.pitch, key(n.start_ms)), i).is_some() {
                return None;
            }
        }
        let mut spans = Vec::with_capacity(self.spans.len());
        for s in &self.spans {
            // Removing each lookup key also prevents conflicting owners,
            // duplicate claims and a segment claiming itself after rounding.
            let first = by_key.remove(&(s.pitch, key(s.start)))?;
            let mut previous = first;
            let mut repeats = Vec::with_capacity(s.repeats.len());
            for &at in &s.repeats {
                let next = by_key.remove(&(s.pitch, key(at)))?;
                if next <= previous
                    || (notes[previous].start_ms + notes[previous].duration_ms - at).abs() > EPS
                    || notes[next].velocity != notes[first].velocity
                    || notes[next].character != notes[first].character
                {
                    return None;
                }
                repeats.push(next);
                previous = next;
            }
            if (notes[previous].start_ms + notes[previous].duration_ms - s.end).abs() > EPS {
                return None;
            }
            spans.push(SustainSpan { first, repeats });
        }
        Some(Sustain {
            unmarked: false,
            spans,
        })
    }

    fn changed(&self, doc: &Document<'_>) -> bool {
        u64::from(self.normal) * u64::from(doc.reference)
            != u64::from(doc.normal) * u64::from(self.reference)
            || self.mappings != mapping_hash(&doc.mappings)
    }
}

pub(super) fn check(doc: &mut Document<'_>) -> Result<Provenance, String> {
    let Some(plan) = doc.plan.take() else {
        return Ok(Provenance {
            verified: legacy::reproduce(doc),
            ..Provenance::default()
        });
    };
    let Some(verified) = plan.verify(&doc.notes) else {
        return Ok(Provenance {
            invalid: true,
            ..Provenance::default()
        });
    };
    if !plan.changed(doc) || verified.spans.is_empty() {
        return Ok(Provenance {
            verified: Some(verified),
            ..Provenance::default()
        });
    }
    // A changed mapping or speed does not invalidate the projection
    // fingerprint. Re-evaluate only the exact, previously reviewed slots.
    let before = doc.notes.len();
    let (notes, kept) = build::protect(doc, plan, verified)
        .ok_or("Не удалось перепроверить план MajesticSustain")?;
    let removed = before
        .checked_sub(notes.len())
        .ok_or("Число повторов возросло при проверке плана")?;
    doc.notes = notes;
    Ok(Provenance {
        verified: (!kept.spans.is_empty()).then_some(kept),
        invalid: false,
        removed,
    })
}

fn scale(doc: &Document<'_>) -> f64 {
    f64::from(doc.normal) / f64::from(doc.reference)
}
