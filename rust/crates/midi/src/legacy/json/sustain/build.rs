//! Replay the historical subdivision rules in unscaled milliseconds. This
//! module never invents a beat map and never supplies general preparation.
use super::{Attack, Document, EPS, Plan, Sustain, SustainSpan, key, scale};
use std::collections::HashMap;

pub(super) fn protect(
    doc: &Document<'_>,
    plan: Plan,
    verified: Sustain,
) -> Option<(Vec<Attack>, Sustain)> {
    let mut reviewed = vec![Vec::new(); doc.notes.len()];
    let mut is_repeat = vec![false; doc.notes.len()];
    let mut positions = Vec::new();
    let mut all = doc.notes.clone();
    for (span, links) in plan.spans.into_iter().zip(verified.spans) {
        for i in links.repeats {
            is_repeat[i] = true;
        }
        let first = &mut all[links.first];
        first.duration_ms = span.end - first.start_ms;
        positions.extend_from_slice(&span.repeats);
        reviewed[links.first] = span.repeats;
    }
    positions.sort_by(f64::total_cmp);
    let mut originals = Vec::new();
    let mut checked = Vec::new();
    let mut keys = Vec::new();
    let mappings: HashMap<_, _> = doc.mappings.iter().copied().collect();
    for (i, n) in all.into_iter().enumerate() {
        if !is_repeat[i] {
            let c = mappings.get(&n.character).copied().unwrap_or(n.character);
            // Character identity after normalization distinguishes Shift.
            // Long s and ordinary s share the same physical unshifted key.
            keys.push(if c == 'ſ' { 's' } else { c } as usize);
            checked.push(std::mem::take(&mut reviewed[i]));
            originals.push(n);
        }
    }
    replay(doc, originals, keys, positions, Some(checked))
}

pub(super) fn unmarked(
    doc: &Document<'_>,
    originals: Vec<Attack>,
) -> Option<(Vec<Attack>, Sustain)> {
    let step = 1000. / scale(doc);
    let mut at = step;
    let mut grid = Vec::new();
    while at < doc.duration && grid.len() < 100_000 {
        grid.push(snap(&originals, at, 10. / scale(doc)));
        at += step;
    }
    let keys = originals.iter().map(|n| usize::from(n.pitch)).collect();
    replay(doc, originals, keys, grid, None)
}

fn snap(notes: &[Attack], at: f64, window: f64) -> f64 {
    let next = notes.partition_point(|n| n.start_ms < at);
    let mut pos = at;
    let mut distance = window + 1.;
    if next > 0 {
        pos = notes[next - 1].start_ms;
        distance = at - pos;
    }
    if next < notes.len() && (notes[next].start_ms - at).abs() < distance {
        pos = notes[next].start_ms;
        distance = (at - pos).abs();
    }
    if distance <= window { pos } else { at }
}

fn replay(
    doc: &Document<'_>,
    originals: Vec<Attack>,
    keys: Vec<usize>,
    grid: Vec<f64>,
    reviewed: Option<Vec<Vec<f64>>>,
) -> Option<(Vec<Attack>, Sustain)> {
    if originals.len() > doc.notes.len() {
        return None;
    }
    let scale = scale(doc);
    let count = originals.len();
    let mut upcoming = HashMap::new();
    let mut next = vec![f64::INFINITY; count];
    let mut ends = vec![0.; count];
    for i in (0..count).rev() {
        let n = &originals[i];
        ends[i] = n.start_ms + n.duration_ms;
        if let Some(time) = upcoming.insert(keys[i], n.start_ms) {
            next[i] = time;
        }
    }
    let mut parts: Vec<_> = originals
        .into_iter()
        .enumerate()
        .map(|(i, n)| (n, i))
        .collect();
    let mut segment: Vec<_> = (0..count).collect();
    let mut previous = f64::NEG_INFINITY;
    let (mut cursor, mut near_start, mut near_end) = (0, 0, 0);
    let mut active = Vec::<usize>::new();
    let mut candidates = Vec::new();
    for at in grid {
        let too_close = if reviewed.is_some() {
            at <= previous + EPS
        } else {
            (at - previous) * scale < 900.
        };
        if too_close {
            continue;
        }
        previous = at;
        // Keep one voice per physical key in onset order. At most 72 keys
        // can be active, even when the file contains overlapping attacks.
        while cursor < count && parts[cursor].0.start_ms <= at {
            active.retain(|&i| keys[i] != keys[cursor]);
            active.push(cursor);
            cursor += 1;
        }
        active.retain(|&i| ends[i] > at);
        while near_start < count && parts[near_start].0.start_ms < at - 120. / scale {
            near_start += 1;
        }
        while near_end < count && parts[near_end].0.start_ms <= at + 120. / scale {
            near_end += 1;
        }
        if near_end - near_start >= 6 {
            continue;
        }
        candidates.clear();
        if let Some(reviewed) = &reviewed {
            // ProtectChangedPlayback (3.17.9). Test the entire remaining
            // chord, including voices that were never marked as generated.
            for chord in active.chunk_by(|&a, &b| parts[a].0.start_ms == parts[b].0.start_ms) {
                if chord.len() <= 6
                    && chord.iter().all(|&i| {
                        (at - parts[segment[i]].0.start_ms) * scale + EPS >= 2000.
                            && (ends[i].min(next[i]) - at) * scale + EPS >= 2250.
                            && reviewed[i]
                                .binary_search_by_key(&key(at), |&v| key(v))
                                .is_ok()
                    })
                {
                    candidates.extend_from_slice(chord);
                }
            }
        } else {
            // 3.17.8 did not group voices by origin and had shorter limits.
            candidates.extend(active.iter().copied().filter(|&i| {
                (at - parts[segment[i]].0.start_ms) * scale >= 900.
                    && (ends[i] - at) * scale >= 450.
                    && (next[i] - at) * scale >= 900.
            }));
        }
        if candidates.len() + near_end - near_start > 6 {
            continue;
        }
        if parts.len() + candidates.len() > doc.notes.len() {
            return None;
        }
        for &i in &candidates {
            let n = &mut parts[segment[i]].0;
            let repeat = Attack {
                start_ms: at,
                duration_ms: ends[i] - at,
                ..n.clone()
            };
            n.duration_ms = at - n.start_ms;
            segment[i] = parts.len();
            parts.push((repeat, i));
        }
    }
    parts.sort_by(|(a, _), (b, _)| {
        a.start_ms
            .partial_cmp(&b.start_ms)
            .unwrap()
            .then(a.pitch.cmp(&b.pitch))
    });
    let mut spans = vec![
        SustainSpan {
            first: usize::MAX,
            repeats: Vec::new()
        };
        count
    ];
    let mut notes = Vec::with_capacity(parts.len());
    for (i, (n, owner)) in parts.into_iter().enumerate() {
        let span = &mut spans[owner];
        if span.first == usize::MAX {
            span.first = i;
        } else {
            span.repeats.push(i);
        }
        notes.push(n);
    }
    spans.retain(|v| !v.repeats.is_empty());
    Some((
        notes,
        Sustain {
            unmarked: reviewed.is_none(),
            spans,
        },
    ))
}
