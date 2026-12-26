use super::*;
use std::cell::Cell;

fn snapshot() -> ReviewSnapshot {
    let count = 1025;
    let duration = count as u64 * 100;
    let targets: Vec<_> = (0..count)
        .map(|i| ReviewTarget {
            id: i as u64,
            pitch: (36 + i % 61) as u8,
            start: i as u64 * 100,
            end: i as u64 * 100 + 99,
            human: i + 1 < count,
        })
        .collect();
    // Misses retain musical positions rather than acquisition time. Their
    // legal reverse order exercises ordering independently of event IDs.
    let events: Vec<_> = targets[..count - 1]
        .iter()
        .rev()
        .enumerate()
        .map(|(i, n)| ReviewEvent {
            id: i as u64 + 1,
            grade: Grade::Miss,
            attack_id: Some(n.id),
            expected_frame: Some(n.start),
            actual_frame: None,
            expected_pitch: Some(n.pitch),
            actual_pitch: None,
            error_ms: None,
        })
        .collect();
    let mut score = Score::default();
    for event in &events {
        score.apply(event.grade).unwrap();
    }
    ReviewSnapshot {
        plan: ReviewPlan {
            source_duration: duration,
            range: 0..duration,
            speed: 100,
            ceiling: Level::Expert,
            level: Level::Expert,
            mode: ReviewMode::GameFixed { origin_frame: 0 },
            virtual_keys: false,
            hints: true,
            offset_ms: 0.,
            timing_identity: 0,
            targets,
            mapping: (0..count as u32).collect(),
            windows: (0..duration)
                .step_by(100)
                .map(|start| ReviewWindow {
                    start,
                    end: start + 100,
                    bar: None,
                })
                .collect(),
            phrases: (0..count as u32)
                .map(|start| ReviewPhrase {
                    start,
                    end: start + 1,
                    level: Level::Expert,
                })
                .collect(),
        },
        events,
        score,
        outcome: ReviewOutcome::Completed,
        reached_frame: duration,
    }
}

#[test]
fn every_validation_and_problem_checkpoint_cancels_without_mutating_source() {
    let original = snapshot();
    original.validate().unwrap();
    let before = original.clone();
    for problems in [false, true] {
        let calls = Cell::new(0);
        let invoke = |stop_at| {
            calls.set(0);
            let cancelled = || {
                calls.set(calls.get() + 1);
                calls.get() == stop_at
            };
            if problems {
                original.problems_cancellable(&cancelled).map(|_| ())
            } else {
                original.validate_cancellable(&cancelled)
            }
        };
        invoke(usize::MAX).unwrap();
        let count = calls.get();
        assert!(count > 24, "all bounded passes participate");
        for stop_at in 1..=count {
            assert_eq!(invoke(stop_at), Err(CANCELLED));
            assert_eq!(calls.get(), stop_at, "no work after observed cancellation");
        }
        assert_eq!(original, before);
    }
}

#[test]
fn noncancelled_validation_preserves_modes_and_strict_relationship_failures() {
    let original = snapshot();
    for mode in [
        ReviewMode::Adaptive,
        ReviewMode::Fixed,
        ReviewMode::Fragment,
        ReviewMode::GameAdaptive { origin_frame: 0 },
        ReviewMode::GameFixed { origin_frame: 0 },
    ] {
        let mut value = original.clone();
        value.plan.mode = mode;
        value.plan.phrases = vec![ReviewPhrase {
            start: 0,
            end: value.plan.targets.len() as u32,
            level: value.plan.level,
        }];
        assert_eq!(value.validate_cancellable(&|| false), value.validate());
        assert!(value.validate().is_ok());
        assert_eq!(value.problems_cancellable(&|| false), value.problems());
    }
    let mutations: &[fn(&mut ReviewSnapshot)] = &[
        |s| s.plan.mapping[0] = u32::MAX,
        |s| s.plan.targets[0].end = u64::MAX,
        |s| s.plan.targets[1].id = 0,
        |s| s.plan.windows[1].start += 1,
        |s| s.plan.phrases[1].start += 1,
        |s| s.plan.offset_ms = f64::NAN,
        |s| s.events[0].id = 0,
        |s| s.events[0].expected_frame = Some(u64::MAX),
        |s| s.score.points += 1,
        |s| s.reached_frame = 0,
    ];
    for mutate in mutations {
        let mut value = original.clone();
        mutate(&mut value);
        let error = value.validate().unwrap_err();
        assert_eq!(value.validate_cancellable(&|| false), Err(error));
        assert_eq!(value.problems_cancellable(&|| false), Err(error));
    }
}
