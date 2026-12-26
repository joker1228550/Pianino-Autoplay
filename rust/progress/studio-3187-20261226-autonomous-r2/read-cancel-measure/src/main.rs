#![allow(dead_code)]

#[path = "../../../../crates/neon/src/session/attempt_review.rs"]
mod attempt_review;

use attempt_review::{Context, Detail, Store};
use pianino_preview::practice::{
    Grade, Level, MAX_REVIEW_EVENTS, MAX_REVIEW_NOTES, ReviewEvent, ReviewMode, ReviewOutcome,
    ReviewPhrase, ReviewPlan, ReviewSnapshot, ReviewTarget, ReviewWindow, Score,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

fn detail() -> Detail {
    let count = MAX_REVIEW_NOTES;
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
    let mut events: Vec<_> = targets
        .iter()
        .filter(|n| n.human)
        .map(|n| ReviewEvent {
            id: n.id + 1,
            grade: Grade::Perfect,
            attack_id: Some(n.id),
            expected_frame: Some(n.start),
            actual_frame: Some(n.start),
            expected_pitch: Some(n.pitch),
            actual_pitch: Some(n.pitch),
            error_ms: Some(0.),
        })
        .collect();
    while events.len() < MAX_REVIEW_EVENTS {
        events.push(ReviewEvent {
            id: events.len() as u64 + 1,
            grade: Grade::Wrong,
            attack_id: None,
            expected_frame: None,
            actual_frame: Some(duration),
            expected_pitch: None,
            actual_pitch: Some(60),
            error_ms: None,
        });
    }
    let mut score = Score::default();
    for e in &events {
        score.apply(e.grade).unwrap();
    }
    Detail {
        id: 123,
        created_ms: 1,
        title: "Original bounded synthetic review cancellation fixture".into(),
        context: Context {
            source_digest: [1; 32],
            project_digest: [2; 32],
            input_digest: [3; 32],
        },
        snapshot: ReviewSnapshot {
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
                    .step_by(4000)
                    .map(|start| ReviewWindow {
                        start,
                        end: (start + 4000).min(duration),
                        bar: None,
                    })
                    .collect(),
                phrases: vec![ReviewPhrase {
                    start: 0,
                    end: count as u32,
                    level: Level::Expert,
                }],
            },
            events,
            score,
            outcome: ReviewOutcome::Completed,
            reached_frame: duration,
        },
    }
}

fn main() {
    let cancel_after_ms = std::env::args()
        .nth(1)
        .map(|n| n.parse::<u64>().unwrap())
        .unwrap_or(40);
    let fixture = detail();
    fixture.validate().unwrap();
    let root = std::env::temp_dir().join(format!("pianino-review-cancel-{}", std::process::id()));
    let store = Store::open(root.clone()).unwrap();
    let receipt = store.save(&fixture).unwrap();
    println!(
        "{{\"notes\":{},\"events\":{},\"bytes\":{},\"profile\":\"release\"}}",
        MAX_REVIEW_NOTES, MAX_REVIEW_EVENTS, receipt.bytes
    );
    let started = Instant::now();
    assert_eq!(store.load(&receipt).unwrap(), fixture);
    println!(
        "{{\"case\":\"uncancelled_load\",\"elapsed_ms\":{:.3}}}",
        started.elapsed().as_secs_f64() * 1000.
    );
    let started = Instant::now();
    assert_eq!(store.list().unwrap().len(), 1);
    println!(
        "{{\"case\":\"uncancelled_list\",\"elapsed_ms\":{:.3}}}",
        started.elapsed().as_secs_f64() * 1000.
    );
    let started = Instant::now();
    let problems = fixture.snapshot.problems().unwrap();
    println!(
        "{{\"case\":\"uncancelled_problems\",\"elapsed_ms\":{:.3},\"problems\":{}}}",
        started.elapsed().as_secs_f64() * 1000.,
        problems.len()
    );
    drop(problems);
    for kind in ["load", "list"] {
        for iteration in 0..3 {
            let stop = Arc::new(AtomicBool::new(false));
            let worker_stop = stop.clone();
            let worker_store = Store::open(root.clone()).unwrap();
            let worker_receipt = receipt.clone();
            let (sender, receiver) = mpsc::sync_channel(1);
            let worker = std::thread::spawn(move || {
                sender.send(()).unwrap();
                match kind {
                    "load" => worker_store
                        .load_cancellable(&worker_receipt, &worker_stop)
                        .map(|_| ()),
                    _ => worker_store.list_cancellable(&worker_stop).map(|_| ()),
                }
            });
            receiver.recv().unwrap();
            std::thread::sleep(Duration::from_millis(cancel_after_ms));
            let cancelled = Instant::now();
            stop.store(true, Ordering::Release);
            let result = worker.join().unwrap();
            let ms = cancelled.elapsed().as_secs_f64() * 1000.;
            println!(
                "{{\"case\":\"cancel_{kind}\",\"iteration\":{iteration},\"cancel_after_ms\":{cancel_after_ms},\"join_ms\":{ms:.3},\"cancelled\":{},\"within_100ms\":{}}}",
                result == Err("Чтение подробностей отменено."),
                ms < 100.
            );
            assert!(result.is_ok() || result == Err("Чтение подробностей отменено."));
        }
    }
    assert_eq!(store.load(&receipt).unwrap(), fixture);
    std::fs::remove_dir_all(root).unwrap();
}
