//! Original Virtual Piano fixed allocation with the uncalibrated 3.18.7
//! profile. The adaptive planner and physical keyboard output are separate.
use super::Assignment;
use crate::Error;

/// Input is ordered by prepared onset and ID, before tempo scaling.
/// Apply the selected speed once and assign one owner per original voice.
pub fn conservative(notes: &mut [Assignment], level: i32, speed: u8) -> Result<(), Error> {
    let fraction: f64 = match level {
        0 => 0.30,
        1 => 0.50,
        2 => 0.72,
        3 => 0.90,
        4 => 1.0,
        _ => return Err(Error::InvalidLevel),
    };
    if !matches!(speed, 50 | 70 | 85 | 100) {
        return Err(Error::InvalidTime);
    }
    let multiplier = 100.0 / f64::from(speed);
    if notes.len() > pianino_midi::MAX_NOTES
        || notes.iter().any(|n| {
            !(36..=96).contains(&n.pitch)
                || !(1..128).contains(&n.key)
                || !(0..=1).contains(&n.modifier)
                || !(0..36).contains(&n.key_position)
                || !n.auto_supported
                || n.start_ms < 0.0
                || n.duration_ms <= 0.0
                || !((n.start_ms + n.duration_ms) * multiplier).is_finite()
        })
    {
        return Err(Error::InvalidNote);
    }
    if notes.windows(2).any(|w| {
        w[0].start_ms > w[1].start_ms
            || (w[0].start_ms == w[1].start_ms && w[0].id >= w[1].id)
    }) {
        return Err(Error::InvalidOrder);
    }

    let cap = (3.0 * fraction).floor().max(1.0) as usize;
    let repeat = 200.0 / fraction.max(0.5);
    let mut weights = Vec::with_capacity(notes.len());
    let mut conflict = vec![false; notes.len()];
    let mut released = [0.0_f64; 128];
    let mut modifiers = [0.0_f64; 2];
    for (i, n) in notes.iter_mut().enumerate() {
        weights.push((f64::from(n.pitch) / 127.0 + n.duration_ms / 1000.0).min(10.0));
        n.start_ms *= multiplier;
        n.duration_ms *= multiplier;
        n.owner = 1;
        let key = n.key as usize;
        let modifier = n.modifier as usize;
        let end = n.start_ms + n.duration_ms.max(1.0);
        conflict[i] = released[key] > n.start_ms || modifiers[1 - modifier] > n.start_ms;
        released[key] = released[key].max(end);
        modifiers[modifier] = modifiers[modifier].max(end);
    }
    // Both ends of a conflicting overlap remain in the accompaniment.
    let mut next = [f64::INFINITY; 128];
    let mut change = [f64::INFINITY; 2];
    for (i, n) in notes.iter().enumerate().rev() {
        let key = n.key as usize;
        let modifier = n.modifier as usize;
        let end = n.start_ms + n.duration_ms.max(1.0);
        conflict[i] |= next[key] < end || change[1 - modifier] < end;
        next[key] = n.start_ms;
        change[modifier] = n.start_ms;
    }

    let mut recent = std::collections::VecDeque::with_capacity(cap);
    let mut last = [f64::NEG_INFINITY; 128];
    let mut position: Option<i32> = None;
    let mut held_until = 0.0;
    let mut first = 0;
    while first < notes.len() {
        let at = notes[first].start_ms;
        let mut end = first + 1;
        while end < notes.len() && notes[end].start_ms - at <= 12.0 {
            end += 1;
        }
        while recent.front().is_some_and(|&t| t <= at - 1012.0) {
            recent.pop_front();
        }
        // The profile allows at most one held key. A linear maximum is
        // equivalent to sorting the candidates and taking the first valid one.
        if recent.len() < cap && held_until <= at {
            let distance = |i: usize| position.map_or(0, |p| (p - notes[i].key_position).abs());
            let best = (first..end)
                .filter(|&i| {
                    let n = &notes[i];
                    !conflict[i] && distance(i) <= 8 && n.start_ms - last[n.key as usize] >= repeat
                })
                .min_by(|&a, &b| {
                    weights[b]
                        .total_cmp(&weights[a])
                        .then_with(|| distance(a).cmp(&distance(b)))
                        .then_with(|| notes[a].id.cmp(&notes[b].id))
                });
            if let Some(i) = best {
                let n = &mut notes[i];
                n.owner = 0;
                last[n.key as usize] = n.start_ms;
                position = Some(n.key_position);
                held_until = n.start_ms + n.duration_ms.max(1.0);
                recent.push_back(at);
            }
        }
        first = end;
    }
    Ok(())
}
