//! TryRestoreLegacySustain3178. A 3.17.8 file has no saved repeat map.
//! Only an exact replay from its independent selected MIDI can establish one.
use super::{Attack, Document, EPS, MAX_NOTES, Sustain, build, scale};
use std::collections::{HashMap, VecDeque};

pub(super) fn reproduce(doc: &Document<'_>) -> Option<Sustain> {
    if !doc.adapted
        || doc.events.is_empty()
        || doc.notes.len() < 2
        || doc
            .workspace
            .as_ref()
            .is_some_and(|w| !w.original_midi_sha256.is_empty())
    {
        // The beat grid may depend on a separate archived SMF. Do not
        // substitute the fallback grid or look up any stored paths.
        return None;
    }
    let grouped = group(adapt(doc)?, scale(doc));
    if let Some(result) = matches(doc, &grouped) {
        return Some(result);
    }
    let merged = coalesce(&grouped, scale(doc));
    if merged.len() == grouped.len() {
        return None;
    }
    matches(doc, &merged)
}

fn matches(doc: &Document<'_>, originals: &[Attack]) -> Option<Sustain> {
    if originals.is_empty() || originals.len() >= doc.notes.len() {
        return None;
    }
    let (expected, links) = build::unmarked(doc, originals.to_vec())?;
    if links.spans.is_empty() || expected.len() != doc.notes.len() {
        return None;
    }
    expected
        .iter()
        .zip(&doc.notes)
        .all(|(a, b)| {
            a.pitch == b.pitch
                && a.character == b.character
                && a.velocity == b.velocity
                && (a.start_ms - b.start_ms).abs() <= EPS
                && (a.duration_ms - b.duration_ms).abs() <= EPS
        })
        .then_some(links)
}

fn adapt(doc: &Document<'_>) -> Option<Vec<Attack>> {
    // KeyboardMidiAdapter pairs FIFO by channel and pitch, across tracks.
    // Track-specific octave moves use the attack's track or channel fallback.
    let mut pending = HashMap::<_, VecDeque<_>>::new();
    let mut notes = Vec::new();
    let mut octaves = HashMap::new();
    if let Some(w) = &doc.workspace {
        for t in &w.tracks {
            octaves.insert(i32::from(t.id), t.octave_offset);
        }
    }
    let symbols: Vec<_> = "1!2\"34¤5%6&78(9)0qQwWeErtTyYuiIoOpPasSdDfgGhHjJklLzZxcCvVbBnm"
        .chars()
        .collect();
    let mut attacks = 0;
    for event in &doc.events {
        let channel = event.status & 15;
        let key = (channel, event.data1);
        match event.status >> 4 {
            9 if event.data2 != 0 => {
                attacks += 1;
                if attacks > MAX_NOTES {
                    return None;
                }
                pending.entry(key).or_default().push_back(event);
                continue;
            }
            8 | 9 => (),
            _ => continue,
        }
        let onset = pending.get_mut(&key)?.pop_front()?;
        let track = if onset.track_index < 0 {
            10_000 + i32::from(channel)
        } else {
            onset.track_index
        };
        let offset = doc.octave + octaves.get(&track).copied().unwrap_or(0);
        let mut pitch = i32::from(onset.data1) + 12 * i32::from(offset);
        while pitch < 36 {
            pitch += 12;
        }
        while pitch > 96 {
            pitch -= 12;
        }
        let n = Attack {
            start_ms: onset.time_ms,
            duration_ms: (event.time_ms - onset.time_ms).max(1.),
            velocity: onset.data2,
            pitch: pitch as u8,
            character: symbols[pitch as usize - 36],
        };
        if n.start_ms + n.duration_ms > doc.duration + 0.001 {
            return None;
        }
        notes.push(n);
    }
    if attacks != notes.len() {
        return None;
    }
    notes.sort_by(|a, b| {
        a.start_ms
            .partial_cmp(&b.start_ms)
            .unwrap()
            .then(a.pitch.cmp(&b.pitch))
    });
    let mut unique = Vec::new();
    for group in notes.chunk_by(|a, b| a.start_ms == b.start_ms && a.pitch == b.pitch) {
        let mut n = group[0].clone();
        for other in &group[1..] {
            n.duration_ms = n.duration_ms.max(other.duration_ms);
            n.velocity = n.velocity.max(other.velocity);
        }
        unique.push(n);
    }
    Some(unique)
}

// KeyboardArrangement3175.Prepare uses a fixed anchor, never a sliding
// chord window. Grouped durations still end at the original release.
fn group(notes: Vec<Attack>, scale: f64) -> Vec<Attack> {
    let mut out = Vec::with_capacity(notes.len());
    let mut chord = std::collections::BTreeMap::<u8, Attack>::new();
    let mut anchor = f64::NEG_INFINITY;
    for mut n in notes {
        if n.start_ms - anchor > 10. / scale {
            out.extend(std::mem::take(&mut chord).into_values());
            anchor = n.start_ms;
        }
        let end = n.start_ms + n.duration_ms;
        if let Some(old) = chord.get_mut(&n.pitch) {
            old.duration_ms = (anchor + old.duration_ms).max(end) - anchor;
            old.velocity = old.velocity.max(n.velocity);
        } else {
            if n.start_ms > anchor {
                n.start_ms = anchor;
                n.duration_ms = end - anchor;
            }
            chord.insert(n.pitch, n);
        }
    }
    out.extend(chord.into_values());
    out
}

fn coalesce(notes: &[Attack], scale: f64) -> Vec<Attack> {
    let mut out = Vec::<Attack>::new();
    let mut last = [None::<usize>; 128];
    for n in notes {
        let previous = &mut last[n.pitch as usize];
        if let Some(i) = *previous {
            let p = &mut out[i];
            let shorter = p.duration_ms.min(n.duration_ms);
            let a = p.start_ms + p.duration_ms;
            let b = n.start_ms + n.duration_ms;
            if (n.start_ms - p.start_ms) * scale <= 60.
                && shorter * scale >= 250.
                && a.min(b) - n.start_ms >= shorter * 0.8
            {
                p.duration_ms = a.max(b) - p.start_ms;
                p.velocity = p.velocity.max(n.velocity);
                continue;
            }
        }
        *previous = Some(out.len());
        out.push(n.clone());
    }
    out
}
