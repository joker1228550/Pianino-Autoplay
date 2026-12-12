//! Preserve only the original, independently verified 3.17.9 ownership.
//! Never infer new ownership from the edited score, even if an edited voice
//! has exactly the same pitch, velocity and timing as a removed one.
use super::{Attack, Project, Reader, Source};
use crate::legacy::{
    Sustain, SustainSpan,
    json::sustain::{hash, mapping_hash, projection_hash},
};
use std::collections::BTreeMap;
use std::fmt::Write;

pub(super) const UNSAFE: &str =
    "Нельзя подтвердить происхождение повторов MajesticSustain. Сохраните проект .pianino";

// An unmarked replay is safe only when every claimed segment still points
// to the same untouched source. Equal velocity overrides count as edits.
pub(super) fn untouched(project: &Project, plan: &Sustain) -> bool {
    project.sheet().and_then(|s| s.sustain.as_ref()) == Some(plan)
        && plan.spans.iter().all(|span| {
            std::iter::once(&span.first).chain(&span.repeats).all(|&i| {
                let id = project.ids()[i];
                !project.edits().contains_key(&id)
                    && project.info(id).is_some_and(|n| n.index == Some(i))
            })
        })
}

fn digest(bytes: [u8; 32]) -> String {
    let mut hex = String::with_capacity(64);
    for b in bytes {
        write!(hex, "{b:02x}").unwrap();
    }
    hex
}

// Explicitly mark the exported projection as manual. Hash the actual
// serialized notes before mappings and speed scaling, as in 3.17.9.
pub(super) fn protect(output: &mut String) -> Result<Sustain, &'static str> {
    let src = Source::read(output)?;
    let notes: Vec<_> = src.notes.into_iter().map(|(_, n)| n).collect();
    let mappings: Vec<_> = src.mappings.into_iter().collect();
    let value = format!(
        r#"{{"Version":1,"ProjectionSha256":"{}","MappingsSha256":"{}","NormalDelayMs":{},"TimingReferenceNormalMs":{},"Spans":[]}}"#,
        digest(projection_hash(&notes)),
        digest(mapping_hash(&mappings)),
        src.normal,
        src.reference,
    );
    if let Some(span) = src.null_marker {
        output.replace_range(span, &value);
    } else {
        // A validated SongDocument always has a nonempty root object.
        let start = output.find('{').ok_or(UNSAFE)? + 1;
        output.insert_str(start, &format!(r#""MajesticSustain":{value},"#));
    }
    Ok(Sustain {
        unmarked: false,
        spans: Vec::new(),
    })
}

fn physical(c: char) -> char {
    if c == 'ſ' { 's' } else { c }
}

fn keep(
    project: &Project,
    src: &Source<'_>,
    notes: &[Attack],
    index: &[Option<usize>],
    original: &Sustain,
) -> Vec<bool> {
    // A different voice might have moved onto the very same key. Once it
    // starts inside a span, joining the segments could mask a manual attack.
    let edited = |i: usize| project.edits().contains_key(&project.ids()[i]);
    let mut moved = BTreeMap::<char, Vec<f64>>::new();
    for (i, pos) in index.iter().enumerate() {
        if let Some(j) = *pos {
            let n = &notes[j];
            if edited(i)
                && (n.character != src.notes[i].1.character
                    || n.start_ms != src.notes[i].1.start_ms)
            {
                moved
                    .entry(physical(src.resolve(n.character)))
                    .or_default()
                    .push(n.start_ms);
            }
        }
    }
    for times in moved.values_mut() {
        times.sort_by(f64::total_cmp);
    }
    original
        .spans
        .iter()
        .map(|s| {
            if edited(s.first) || s.repeats.iter().any(|&i| edited(i)) {
                return false;
            }
            let first = &src.notes[s.first].1;
            let Some(times) = moved.get(&physical(src.resolve(first.character))) else {
                return true;
            };
            let last = &src.notes[*s.repeats.last().unwrap()].1;
            let i = times.partition_point(|&at| at < first.start_ms);
            i == times.len() || times[i] >= last.start_ms + last.duration_ms
        })
        .collect()
}

pub(super) fn rewrite(
    raw: &str,
    project: &Project,
    src: &Source<'_>,
    notes: &[Attack],
    index: &[Option<usize>],
) -> Result<(String, Sustain), &'static str> {
    let original = project
        .sheet()
        .and_then(|s| s.sustain.as_ref())
        .filter(|p| !p.unmarked)
        .ok_or(UNSAFE)?;
    let keep = keep(project, src, notes, index, original);
    let mut expected = Sustain {
        unmarked: false,
        spans: Vec::new(),
    };
    let mut cursor = 0;
    let mut out = String::new();
    let mut r = Reader::new(raw);
    let (mut normal, mut reference) = (0u64, 0u64);
    let mappings: Vec<_> = src.mappings.iter().map(|(&k, &v)| (k, v)).collect();
    r.object(&[], |r, key| {
        let start = raw.len() - r.remaining();
        match key {
            "ProjectionSha256" => {
                // The initial parse has checked this hash, all span boundaries
                // and uniqueness against the unedited, sorted source.
                hash(r)?;
                out.push_str(&raw[cursor..start]);
                out.push('"');
                out.push_str(&digest(projection_hash(notes)));
                out.push('"');
                cursor = raw.len() - r.remaining();
            }
            "MappingsSha256" => {
                if hash(r)? != mapping_hash(&mappings) {
                    return Err(UNSAFE);
                }
            }
            "NormalDelayMs" => normal = r.int(1, 3_600_000)? as u64,
            "TimingReferenceNormalMs" => reference = r.int(1, 3_600_000)? as u64,
            "Spans" => {
                out.push_str(&raw[cursor..start]);
                out.push('[');
                spans(r, raw, original, &keep, index, &mut out, &mut expected)?;
                // Keep an explicit empty map. Omitting it would allow a 3.17.8
                // reconstruction to claim manually edited segments again.
                out.push(']');
                cursor = raw.len() - r.remaining();
            }
            _ => r.skip(2)?,
        }
        Ok(())
    })?;
    if normal * src.reference as u64 != reference * src.normal as u64 {
        return Err(UNSAFE);
    }
    out.push_str(&raw[cursor..]);
    Ok((out, expected))
}

const EXTRA: &str =
    "У изменённой группы повторов есть дополнительные поля. Сохраните проект .pianino";

fn spans(
    r: &mut Reader<'_>,
    raw: &str,
    original: &Sustain,
    keep: &[bool],
    index: &[Option<usize>],
    out: &mut String,
    expected: &mut Sustain,
) -> Result<(), &'static str> {
    let mut slot = 0;
    r.array(|r| {
        let from = raw.len() - r.remaining();
        let retain = *keep.get(slot).ok_or(UNSAFE)?;
        let old = &original.spans[slot];
        slot += 1;
        if retain {
            r.skip(3)?;
            if !expected.spans.is_empty() {
                out.push(',');
            }
            out.push_str(&raw[from..raw.len() - r.remaining()]);
            expected.spans.push(SustainSpan {
                first: index[old.first].ok_or(UNSAFE)?,
                repeats: old
                    .repeats
                    .iter()
                    .map(|&i| index[i].ok_or(UNSAFE))
                    .collect::<Result<_, _>>()?,
            });
        } else {
            r.object(&[], |r, k| {
                if !matches!(k, "Pitch" | "StartMs" | "EndMs" | "RepeatsMs") {
                    return Err(EXTRA);
                }
                r.skip(4)
            })?;
        }
        Ok(())
    })?;
    if slot != keep.len() {
        return Err(UNSAFE);
    }

    Ok(())
}
