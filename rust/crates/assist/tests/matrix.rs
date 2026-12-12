//! T35 local synthetic corpus. No physical keyboard input, game or history.
use pianino_assist::*;
use std::fmt::Write;

fn note(id: u64, pitch: u8, start_us: u64, duration: u64) -> PartNote {
    PartNote {
        id,
        pitch,
        start_us,
        end_us: start_us + duration,
        input: Some(Fingering {
            key: pitch,
            shift: false,
        }),
        melody: true,
        piano_supported: true,
    }
}

fn profile(sparse: bool) -> PartProfile {
    PartProfile {
        notes_per_second: if sparse { 3.0 } else { 8.0 },
        held_keys: if sparse { 1 } else { 4 },
        repeat_ms: if sparse { 200.0 } else { 90.0 },
        lowest: 48,
        highest: 84,
        travel_us: 4_000,
        shift_us: 75_000,
        chords: vec![(1u128 << 60) | (1u128 << 64) | (1u128 << 67)],
    }
}

fn corpus(texture: &str) -> Vec<PartNote> {
    let mut notes = Vec::new();
    let mut t = 0;
    for _ in 0..6 {
        let count = match texture {
            "chords" => 12,
            "repeats" => 80,
            "tempo" => 36,
            _ => 25,
        };
        for i in 0..count {
            let pitch = [60, 64, 62, 67, 65][i % 5];
            let mut add = |pitch, duration, melody| {
                let mut n = note(notes.len() as u64, pitch, t, duration);
                n.melody = melody;
                notes.push(n);
            };
            t += match texture {
                "chords" => {
                    add(60, 640_000, false);
                    add(64, 640_000, false);
                    add(67, 640_000, true);
                    700_000
                }
                "repeats" => {
                    add(62, 70_000, true);
                    100_000
                }
                "tempo" => {
                    // Eighths, 120 -> 90 -> 150 BPM.
                    let spacing = [250_000, 333_333, 200_000][i / 12];
                    add(pitch, spacing - 30_000, true);
                    spacing
                }
                "legato" => {
                    add(pitch, 380_000, true);
                    250_000
                }
                "single" => {
                    add(pitch, 100_000, true);
                    250_000
                }
                _ => unreachable!(),
            };
        }
        if texture != "legato" {
            t = notes.last().unwrap().end_us + 5_000_000;
        }
    }
    notes
}

// Independent check against the actual scaled attack and release times.
fn check(plan: &LocalPlan, profile: &PartProfile, ceiling: Level) {
    assert!(plan.counts().playable());
    assert_eq!(plan.owners().len(), plan.notes().len());
    for (range, &level) in plan.parts().iter().zip(plan.levels()) {
        assert!(level <= ceiling);
        let cap = level
            .limits(
                profile.notes_per_second,
                profile.held_keys,
                profile.repeat_ms,
            )
            .unwrap();
        let mut assigned: Vec<&PartNote> = Vec::new();
        for i in range.clone() {
            assert_eq!(plan.owners()[i], plan.fixed(level)[i]);
            if plan.owners()[i] != Owner::Human {
                continue;
            }
            assert_eq!(plan.fixed(ceiling)[i], Owner::Human);
            let n = &plan.notes()[i];
            let key = n.input.unwrap();
            assert!((profile.lowest..=profile.highest).contains(&n.pitch));
            let mut held = 1u128 << key.key;
            let mut density = 1;
            for prev in assigned.iter().rev() {
                let k = prev.input.unwrap();
                let gap = n.start_us - prev.start_us;
                if gap < 1_012_000 {
                    density += 1;
                }
                if key.key == k.key {
                    assert!(gap as f64 >= cap.repeat_ms * 1000.0);
                }
                if prev.end_us > n.start_us {
                    assert_ne!(k.key, key.key);
                    assert_eq!(k.shift, key.shift);
                    held |= 1u128 << k.key;
                }
            }
            assert!(density <= cap.density);
            assert!(held.count_ones() <= cap.held_keys);
            assert!(held.count_ones() == 1 || profile.chords.iter().any(|&m| held & m == held));
            assigned.push(n);
        }
    }
}

fn human(plan: &LocalPlan, part: usize) -> u32 {
    plan.owners()[plan.parts()[part].clone()]
        .iter()
        .filter(|&&x| x == Owner::Human)
        .count() as u32
}

fn results(n: u32, weak: bool) -> Results {
    if weak {
        Results::new(0, 0, 0, n, 0)
    } else {
        Results::new(n, 0, 0, 0, 0)
    }
}

fn exercise(source: &[PartNote], speed: u16, ceiling: Level, profile: PartProfile) -> String {
    let mut plan = LocalPlan::prepare(source, &profile, speed, Some(ceiling)).unwrap();
    let legacy = LocalPlan::prepare(source, &profile, speed, None).unwrap();
    assert!(legacy.levels().iter().all(|&l| l == Level::Medium));
    assert_eq!(legacy.owners(), plan.fixed(Level::Medium));
    assert_eq!(plan.fixed(ceiling), plan.owners());
    let first = plan.counts();
    let notes = plan.notes().to_owned();
    let scale = |us| (us * 100u64 + u64::from(speed) / 2) / u64::from(speed);
    for (raw, n) in source.iter().zip(&notes) {
        assert_eq!(raw.id, n.id);
        assert_eq!(raw.pitch, n.pitch);
        assert_eq!(scale(raw.start_us), n.start_us);
        assert_eq!(scale(raw.end_us), n.end_us);
    }
    check(&plan, &profile, ceiling);
    let mut changes = 0;
    for index in 0..plan.parts().len() {
        let end = notes[plan.parts()[index].clone()]
            .iter()
            .map(|n| n.end_us)
            .max()
            .unwrap();
        let now = end + 381_000;
        let n = human(&plan, index);
        let score = results(n, index < 2);
        plan.review(index, score, false, now).unwrap();
        let before = plan.owners().to_owned();
        let action = plan.adapt(now, now);
        let fixed_through = notes.partition_point(|n| n.start_us <= now + 4_250_000);
        assert_eq!(&before[..fixed_through], &plan.owners()[..fixed_through]);
        if action == Transition::Safe {
            changes += 1;
            assert_ne!(before, plan.owners());
        } else {
            assert_eq!(before, plan.owners());
        }
        assert_eq!(plan.notes(), notes);
        check(&plan, &profile, ceiling);
    }
    let final_count = plan.counts();
    let offer = plan.finish(Outcome::Completed);
    if let Some(next) = offer {
        assert_eq!(ceiling.next(), Some(next));
        assert_ne!(plan.fixed(next), plan.fixed(ceiling));
    }
    if plan.parts().len() == 1 || ceiling == Level::Beginner {
        assert_eq!(changes, 0);
    }
    if profile.notes_per_second == 3.0 {
        assert_eq!(plan.fixed(Level::Easy), plan.fixed(Level::Beginner));
    }
    let path = plan
        .levels()
        .iter()
        .map(|&x| char::from(b'0' + x as u8))
        .collect::<String>();
    let offer = offer.map_or_else(|| "-".to_owned(), |level| format!("{level:?}"));
    format!(
        "{},{},{},{},{},{changes},{path},{offer}",
        first.human,
        first.piano,
        final_count.human,
        final_count.peak_density,
        final_count.peak_chord
    )
}

#[test]
fn t35_all_local_assignments() {
    let mut csv = String::from("texture,tempo_percent,ceiling,total_notes");
    for p in ["profile8", "profile3"] {
        write!(csv, ",{p}_fixed_human,{p}_fixed_piano,{p}_adaptive_human,{p}_peak_1012ms,{p}_peak_chord,{p}_changes,{p}_levels,{p}_offer").unwrap();
    }
    csv.push('\n');
    for texture in ["single", "chords", "repeats", "tempo", "legato"] {
        let source = corpus(texture);
        let untouched = source.clone();
        for speed in [50, 70, 85, 100] {
            for level in Level::ALL {
                let normal = exercise(&source, speed, level, profile(false));
                let sparse = exercise(&source, speed, level, profile(true));
                writeln!(
                    csv,
                    "{texture},{speed},{level:?},{},{normal},{sparse}",
                    source.len()
                )
                .unwrap();
                assert_eq!(source, untouched);
            }
        }
    }
    assert_eq!(csv.lines().count(), 101);
    if let Some(path) = std::env::var_os("PIANINO_MATRIX_REPORT") {
        std::fs::write(path, csv).unwrap();
    }
}

#[test]
fn t36_real_plans_ease_recover_and_only_offer_after_the_end() {
    let source = corpus("single");
    let mut p = LocalPlan::prepare(&source, &profile(false), 100, Some(Level::Easy)).unwrap();
    for i in 0..6 {
        let now = p.notes()[p.parts()[i].end - 1].end_us + 381_000;
        let score = results(human(&p, i), i < 2);
        assert!(score.expected() >= 4);
        p.review(i, score, false, now).unwrap();
        p.adapt(now, now);
    }
    use Level::{Beginner, Easy, Medium};
    assert_eq!(p.levels(), [Easy, Easy, Beginner, Beginner, Easy, Easy]);
    assert_eq!(p.finish(Outcome::Completed), Some(Medium));
    let repeated = LocalPlan::prepare(&source, &profile(false), 100, Some(Easy)).unwrap();
    assert_eq!(repeated.levels(), [Easy; 6]);
}

#[test]
fn t37_visible_third_phrase_and_two_second_pause_never_reassign_a_shown_attack() {
    let source: Vec<_> = (0..125u64)
        .map(|i| {
            note(
                i,
                60 + (i % 4) as u8,
                i / 25 * 10_000_000 + i % 25 * 220_000,
                100_000,
            )
        })
        .collect();
    let mut p = LocalPlan::prepare(&source, &profile(false), 100, None).unwrap();
    let first = results(human(&p, 0), true);
    assert_eq!(p.review(0, first, false, 5_760_000), Ok(Review::Waiting));
    p.review(0, first, false, 5_760_001).unwrap();
    p.adapt(14_000_000, 20_000_000);
    let second = results(human(&p, 1), true);
    assert_eq!(p.review(1, second, false, 15_760_000), Ok(Review::Waiting));
    p.set_paused(true);
    assert_eq!(p.review(1, second, false, 17_760_000), Ok(Review::Waiting));
    p.adapt(17_760_000, 35_000_000);
    p.set_paused(false);
    p.review(1, second, false, 15_760_001).unwrap();
    assert_eq!(p.adapt(15_760_001, 15_760_001), Transition::Safe);
    assert_eq!(p.notes(), source);
    assert_eq!(&p.owners()[..75], &p.fixed(Level::Medium)[..75]);
    assert_eq!(&p.owners()[75..], &p.fixed(Level::Easy)[75..]);
    assert_ne!(&p.owners()[75..], &p.fixed(Level::Medium)[75..]);
}

#[test]
fn t39_priority_rollover_range_and_tied_holds() {
    let mut notes = corpus("chords");
    let mut input = profile(false);
    input.chords = vec![(1u128 << 60) | (1u128 << 67)];
    let p = LocalPlan::prepare(&notes, &input, 100, None).unwrap();
    assert_eq!(
        &p.owners()[..3],
        &[Owner::Human, Owner::Piano, Owner::Human]
    );
    notes[0].input.as_mut().unwrap().shift = true;
    notes[2].end_us = notes[36].end_us;
    notes[3].pitch = 32;
    notes[3].piano_supported = false;
    let p = LocalPlan::prepare(&notes, &input, 100, None).unwrap();
    assert_eq!(
        &p.owners()[..4],
        &[Owner::Piano, Owner::Piano, Owner::Human, Owner::Unavailable]
    );
    assert_eq!(p.parts().len(), 5);
    assert!(!p.counts().playable());
}

#[test]
fn t39_invalid_and_unplayable_inputs_are_explicit() {
    let input = profile(false);
    let result = |notes: &[PartNote]| LocalPlan::prepare(notes, &input, 100, None);
    let attack = note(0, 60, 0, 100_000);
    assert!(matches!(result(&[attack, attack]), Err(Error::InvalidNote)));
    assert!(matches!(
        result(&[note(1, 61, 1, 1), attack]),
        Err(Error::InvalidOrder)
    ));
    assert!(matches!(
        result(&[note(0, 60, 0, 0)]),
        Err(Error::InvalidTime)
    ));
    assert!(!result(&[attack]).unwrap().counts().playable());
    let mut many: Vec<_> = (0..100).map(|p| note(p, p as u8, 0, 400_000)).collect();
    for n in &mut many {
        n.input = None;
    }
    let count = result(&many).unwrap().counts();
    assert_eq!(count.peak_piano, 97);
    assert!(!count.playable());
}
