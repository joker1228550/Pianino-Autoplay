//! Original Virtual Piano allocation for fixed local records.
use super::{Assignment, Skill};
use crate::Error;

/// Preserve the original uncalibrated entry point.
pub fn conservative(notes: &mut [Assignment], level: i32, speed: u8) -> Result<(), Error> {
    with_skill(notes, level, speed, &Skill::default())
}

/// Ordered prepared voices, before scaling. No profile change during a take.
pub fn with_skill(
    notes: &mut [Assignment],
    level: i32,
    speed: u8,
    skill: &Skill,
) -> Result<(), Error> {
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
        w[0].start_ms > w[1].start_ms || (w[0].start_ms == w[1].start_ms && w[0].id >= w[1].id)
    }) {
        return Err(Error::InvalidOrder);
    }

    let cap = (skill.rate * fraction).floor().max(1.0) as usize;
    let chord_cap = (f64::from(skill.chord) * fraction).floor().max(1.0) as usize;
    let repeat = skill.gap / fraction.max(0.5);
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
    let mut held: Vec<usize> = Vec::with_capacity(chord_cap);
    let mut order: Vec<usize> = Vec::new();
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
        held.retain(|&i| notes[i].start_ms + notes[i].duration_ms.max(1.0) > at);
        // .NET evaluates all sort keys before accepting a member of the group.
        // Only the first accepted key must be within travel of the prior group.
        if recent.len() < cap && held.len() < chord_cap {
            let previous = position;
            let distance = |n: &Assignment| previous.map_or(0, |p| (p - n.key_position).abs());
            let priority = |&a: &usize, &b: &usize| {
                weights[b]
                    .total_cmp(&weights[a])
                    .then_with(|| distance(&notes[a]).cmp(&distance(&notes[b])))
                    .then_with(|| notes[a].id.cmp(&notes[b].id))
            };
            order.clear();
            let candidates = (first..end).filter(|&i| {
                let n = &notes[i];
                !conflict[i] && n.start_ms - last[n.key as usize] >= repeat
            });
            if chord_cap == 1 {
                // Keep the common baseline case linear even for very dense files.
                order.extend(
                    candidates
                        .filter(|&i| distance(&notes[i]) <= skill.travel)
                        .min_by(priority),
                );
            } else {
                order.extend(candidates);
                order.sort_unstable_by(priority);
            }
            let mut accepted = false;
            for &i in &order {
                let n = &notes[i];
                if (!accepted && distance(n) > skill.travel)
                    || n.start_ms - last[n.key as usize] < repeat
                    || !skill.covers(n, notes, &held)
                {
                    continue;
                }
                last[n.key as usize] = n.start_ms;
                position = Some(n.key_position);
                notes[i].owner = 0;
                held.push(i);
                recent.push_back(at);
                accepted = true;
                if recent.len() >= cap || held.len() >= chord_cap {
                    break;
                }
            }
        }
        first = end;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: i64, start_ms: f64) -> Assignment {
        Assignment {
            id,
            pitch: 60,
            start_ms,
            duration_ms: 100.0,
            key: 84,
            key_position: 14,
            modifier: 0,
            owner: 1,
            auto_supported: true,
        }
    }

    #[test]
    fn rolling_window_and_repeat_are_inclusive_at_the_boundary() {
        for (level, edge) in [(1, 1012.0), (4, 200.0)] {
            for (delta, expected) in [(-0.001, 1), (0.0, 0), (0.001, 0)] {
                let mut notes = [note(1, 0.0), note(2, edge + delta)];
                conservative(&mut notes, level, 100).unwrap();
                assert_eq!((notes[0].owner, notes[1].owner), (0, expected));
            }
        }
    }

    #[test]
    fn conflict_excludes_both_attacks_and_preserves_an_unrelated_key() {
        for shift in [false, true] {
            let mut notes = [note(1, 0.0), note(2, 99.9), note(3, 1100.0)];
            if shift {
                notes[1].pitch = 63;
                notes[1].key = 89;
                notes[1].modifier = 1;
                notes[1].key_position = 15;
            }
            conservative(&mut notes, 4, 100).unwrap();
            assert_eq!(notes.map(|n| n.owner), [1, 1, 0]);
        }
    }

    #[test]
    fn invalid_plan_leaves_input_unchanged() {
        let mut notes = [note(1, 1000.0), note(2, 0.0)];
        let original = notes;
        assert_eq!(conservative(&mut notes, 0, 85), Err(Error::InvalidOrder));
        assert_eq!(conservative(&mut notes, 5, 85), Err(Error::InvalidLevel));
        assert_eq!(conservative(&mut notes, 2, 0), Err(Error::InvalidTime));
        assert_eq!(notes, original);
    }
}
