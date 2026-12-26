use super::*;
use std::cell::Cell;

fn bounded_detail(count: usize) -> Detail {
    let mut value = detail();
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
    let mut events: Vec<_> = targets[..count - 1]
        .iter()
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
    while events.len() < 2 * count {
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
    for event in &events {
        score.apply(event.grade).unwrap();
    }
    value.snapshot = ReviewSnapshot {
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
                .step_by(100 * (count / MAX_REVIEW_WINDOWS + 1))
                .map(|start| ReviewWindow {
                    start,
                    end: (start + 100 * (count / MAX_REVIEW_WINDOWS + 1) as u64).min(duration),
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
    };
    value
}

#[test]
fn every_decode_checkpoint_cancels_after_entry_without_partial_detail() {
    let original = bounded_detail(1025);
    let raw = original.encode().unwrap();
    assert!(
        raw.len() > 64 * 1024,
        "multiple digest chunks and all bounded arrays"
    );
    let before = raw.clone();
    let calls = Cell::new(0);
    let invoke = |stop_at| {
        calls.set(0);
        Detail::decode_with(&raw, &|| {
            calls.set(calls.get() + 1);
            calls.get() == stop_at
        })
    };
    assert_eq!(invoke(usize::MAX).unwrap(), original);
    let count = calls.get();
    assert!(
        count > 40,
        "digest, decoding and relationship validation participate"
    );
    for stop_at in 1..=count {
        assert_eq!(invoke(stop_at), Err(CANCELLED));
        assert_eq!(calls.get(), stop_at);
    }
    assert_eq!(raw, before);
    assert_eq!(Detail::decode(&raw).unwrap(), original);
    assert_eq!(
        Detail::decode_cancellable(&raw, &AtomicBool::new(false)).unwrap(),
        original
    );
    assert_eq!(
        Detail::decode_cancellable(&raw, &AtomicBool::new(true)),
        Err(CANCELLED)
    );
}

#[test]
fn cancellable_hash_preserves_receipts_and_never_returns_a_partial_digest() {
    let raw = bounded_detail(1025).encode().unwrap();
    let calls = Cell::new(0);
    let invoke = |stop_at| {
        calls.set(0);
        hash_cancellable(&raw, &|| {
            calls.set(calls.get() + 1);
            calls.get() == stop_at
        })
    };
    assert_eq!(invoke(usize::MAX).unwrap(), sha256(&raw));
    let count = calls.get();
    assert_eq!(count, raw.len().div_ceil(64 * 1024) + 1);
    for stop_at in 1..=count {
        assert_eq!(invoke(stop_at), Err(CANCELLED));
        assert_eq!(calls.get(), stop_at);
    }
}

#[test]
fn cancellable_store_preserves_exact_archive_and_receipt_bytes() {
    let temp = Temp::new();
    let store = temp.store();
    let original = bounded_detail(1025);
    let receipt = store.save(&original).unwrap();
    let before = fs::read(store.path(receipt.id).unwrap()).unwrap();
    let stop = AtomicBool::new(false);
    let rows = store.list_cancellable(&stop).unwrap();
    assert_eq!(rows, store.list().unwrap());
    assert_eq!(rows[0].receipt, receipt);
    assert_eq!(store.load_cancellable(&receipt, &stop).unwrap(), original);
    stop.store(true, Ordering::Release);
    assert_eq!(store.list_cancellable(&stop), Err(CANCELLED));
    assert_eq!(store.load_cancellable(&receipt, &stop), Err(CANCELLED));
    assert_eq!(fs::read(store.path(receipt.id).unwrap()).unwrap(), before);
    stop.store(false, Ordering::Release);
    assert_eq!(store.load_cancellable(&receipt, &stop).unwrap(), original);
}

#[test]
#[ignore = "explicit release boundary measurement; no wall-clock acceptance threshold"]
fn measured_full_bound_review_read_cancellation() {
    use std::{
        sync::{Arc, mpsc},
        time::{Duration, Instant},
    };
    let temp = Temp::new();
    let store = temp.store();
    let original = bounded_detail(MAX_REVIEW_NOTES);
    assert_eq!(original.snapshot.events.len(), MAX_REVIEW_EVENTS);
    let receipt = store.save(&original).unwrap();
    let before = fs::read(store.path(receipt.id).unwrap()).unwrap();
    eprintln!(
        "review_bound notes={} events={} bytes={}",
        MAX_REVIEW_NOTES, MAX_REVIEW_EVENTS, receipt.bytes
    );
    let started = Instant::now();
    assert_eq!(store.load(&receipt).unwrap(), original);
    eprintln!(
        "review_load_ms={:.3}",
        started.elapsed().as_secs_f64() * 1000.
    );
    for kind in ["load", "list"] {
        for delay in [40, 90] {
            for iteration in 0..3 {
                let stop = Arc::new(AtomicBool::new(false));
                let worker_stop = stop.clone();
                let worker_store = temp.store();
                let worker_receipt = receipt.clone();
                let (sender, receiver) = mpsc::sync_channel(1);
                let worker = std::thread::spawn(move || {
                    sender.send(()).unwrap();
                    if kind == "load" {
                        worker_store
                            .load_cancellable(&worker_receipt, &worker_stop)
                            .map(|_| ())
                    } else {
                        worker_store.list_cancellable(&worker_stop).map(|_| ())
                    }
                });
                receiver.recv().unwrap();
                std::thread::sleep(Duration::from_millis(delay));
                let cancelled = Instant::now();
                stop.store(true, Ordering::Release);
                let result = worker.join().unwrap();
                eprintln!(
                    "review_cancel kind={kind} delay_ms={delay} iteration={iteration} join_ms={:.3} result={result:?}",
                    cancelled.elapsed().as_secs_f64() * 1000.
                );
                // A very fast machine may finish before the requested cancel.
                assert!(result.is_ok() || result == Err(CANCELLED));
            }
        }
    }
    assert_eq!(fs::read(store.path(receipt.id).unwrap()).unwrap(), before);
    assert_eq!(store.load(&receipt).unwrap(), original);
}
