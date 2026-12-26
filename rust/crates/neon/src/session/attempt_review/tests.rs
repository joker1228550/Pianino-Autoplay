use super::*;

#[path = "cancellation.rs"]
mod cancellation;

fn frame(ms: u64) -> u64 {
    ms * u64::from(RATE) / 1000
}

/// Eight musical notes, five resolved events and a fractional legacy offset.
/// No raw keyboard or performance-sized allocations enter these regressions.
fn detail() -> Detail {
    let offset_ms = 0.123_456_7;
    let targets: Vec<_> = [60, 62, 64, 65]
        .into_iter()
        .enumerate()
        .flat_map(|(i, pitch)| {
            let start = frame(500 + i as u64 * 500);
            [
                ReviewTarget {
                    id: (2 * i) as u64,
                    pitch: 36,
                    start,
                    end: start + frame(100),
                    human: false,
                },
                ReviewTarget {
                    id: (2 * i + 1) as u64,
                    pitch,
                    start,
                    end: start + frame(100),
                    human: true,
                },
            ]
        })
        .collect();
    let hit = |id, attack_id, ms, actual_ms, pitch, grade| ReviewEvent {
        id,
        attack_id: Some(attack_id),
        expected_frame: Some(frame(ms)),
        actual_frame: Some(frame(actual_ms)),
        expected_pitch: Some(pitch),
        actual_pitch: Some(pitch),
        error_ms: Some(actual_ms as f64 - offset_ms - ms as f64),
        grade,
    };
    let events = vec![
        hit(1, 1, 500, 440, 60, Grade::Great),
        hit(2, 3, 1000, 1100, 62, Grade::Good),
        ReviewEvent {
            id: 3,
            attack_id: Some(5),
            expected_frame: Some(frame(1500)),
            actual_frame: None,
            expected_pitch: Some(64),
            actual_pitch: None,
            error_ms: None,
            grade: Grade::Miss,
        },
        ReviewEvent {
            id: 4,
            attack_id: None,
            expected_frame: None,
            actual_frame: Some(frame(1800)),
            expected_pitch: None,
            actual_pitch: Some(67),
            error_ms: None,
            grade: Grade::Wrong,
        },
        hit(5, 7, 2000, 2000, 65, Grade::Perfect),
    ];
    let mut score = Score::default();
    for event in &events {
        score.apply(event.grade).unwrap();
    }
    let value = Detail {
        id: 0x1234,
        created_ms: 1_800_000_000_000,
        title: "Этюд — сохранённая попытка".into(),
        context: Context {
            source_digest: sha256(b"source"),
            project_digest: sha256(b"project v1"),
            input_digest: sha256(b"keys+fractional offset"),
        },
        snapshot: ReviewSnapshot {
            plan: ReviewPlan {
                source_duration: frame(2100),
                range: 0..frame(2100),
                speed: 100,
                ceiling: Level::Easy,
                level: Level::Easy,
                mode: ReviewMode::Fixed,
                virtual_keys: false,
                hints: false,
                offset_ms,
                timing_identity: 55,
                targets,
                mapping: (0..8).collect(),
                windows: vec![
                    ReviewWindow {
                        start: 0,
                        end: frame(1000),
                        bar: Some(1),
                    },
                    ReviewWindow {
                        start: frame(1000),
                        end: frame(2100),
                        bar: Some(2),
                    },
                ],
                phrases: vec![ReviewPhrase {
                    start: 0,
                    end: 8,
                    level: Level::Easy,
                }],
            },
            events,
            score,
            outcome: ReviewOutcome::Completed,
            reached_frame: frame(2700),
        },
    };
    value.validate().unwrap();
    value
}

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("pianino-review-{}", nonce()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn store(&self) -> Store {
        Store::open(self.0.join("AttemptReviews")).unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn repaired(mut payload: Vec<u8>) -> Vec<u8> {
    payload.extend(sha256(&payload));
    payload
}
fn change(raw: &[u8], at: usize, replacement: &[u8]) -> Vec<u8> {
    let mut payload = raw[..raw.len() - 32].to_vec();
    payload[at..at + replacement.len()].copy_from_slice(replacement);
    repaired(payload)
}

#[test]
fn game_review_v2_persists_exact_origin_and_rejects_local_or_interrupted_relabeling() {
    let store = Temp::new();
    for fixed in [false, true] {
        let mut value = detail();
        value.id += u128::from(fixed);
        let origin_frame = frame(3000);
        value.snapshot.plan.mode = if fixed {
            ReviewMode::GameFixed { origin_frame }
        } else {
            ReviewMode::GameAdaptive { origin_frame }
        };
        value.snapshot.plan.offset_ms = 0.0;
        for event in &mut value.snapshot.events {
            event.expected_frame = event.expected_frame.map(|frame| frame + origin_frame);
            event.actual_frame = event.actual_frame.map(|frame| frame + origin_frame);
            if let Some((actual, expected)) = event.actual_frame.zip(event.expected_frame) {
                event.error_ms = Some((actual as f64 - expected as f64) * 1000.0 / f64::from(RATE));
            }
        }
        value.snapshot.reached_frame += origin_frame;
        value.validate().unwrap();
        let raw = value.encode().unwrap();
        assert_eq!(&raw[..9], b"PNREVIEW2");
        let decoded = Detail::decode(&raw).unwrap();
        assert_eq!(decoded, value);
        assert_eq!(decoded.encode().unwrap(), raw);
        let problems = decoded.snapshot.problems().unwrap();
        assert!(
            problems
                .iter()
                .all(|part| part.end <= value.snapshot.plan.source_duration)
        );
        assert!(problems.iter().any(|part| part.start == 0));
        assert!(Detail::decode(&change(&raw, 0, b"PNREVIEW1")).is_err());
        let mut local = value.clone();
        local.snapshot.plan.mode = ReviewMode::Fixed;
        assert!(local.encode().is_err());
        let mut interrupted = value.clone();
        interrupted.snapshot.outcome = ReviewOutcome::Interrupted;
        assert!(interrupted.encode().is_err());
        let mut invalid_clock = value.clone();
        invalid_clock.snapshot.plan.mode = ReviewMode::GameAdaptive {
            origin_frame: frame(6000),
        };
        assert!(invalid_clock.encode().is_err());
        let receipt = store.store().save(&value).unwrap();
        assert_eq!(store.store().load(&receipt).unwrap(), value);
        assert_eq!(
            store
                .store()
                .list()
                .unwrap()
                .iter()
                .find(|row| row.receipt == receipt)
                .unwrap()
                .score,
            value.snapshot.score
        );
    }
    assert_eq!(store.store().list().unwrap().len(), 2);
}
fn plan_offsets(value: &Detail) -> (usize, usize, usize, usize, usize) {
    let start = MAGIC.len() + 16 + 8 + 2 + value.title.len() + 96 + 4;
    let targets = start + 57;
    let mapping = targets + 4 + 26 * value.snapshot.plan.targets.len();
    let windows = mapping + 4 + 4 * value.snapshot.plan.mapping.len();
    let phrases = windows + 4 + 20 * value.snapshot.plan.windows.len();
    (start, targets, mapping, windows, phrases)
}

#[test]
fn versioned_roundtrip_retains_exact_plan_context_events_calibration_and_ranking() {
    let value = detail();
    let before = value.snapshot.problems().unwrap();
    let raw = value.encode().unwrap();
    assert!(raw.len() < 4096);
    assert_eq!(&raw[..9], b"PNREVIEW1");
    let decoded = Detail::decode(&raw).unwrap();
    assert_eq!(decoded, value);
    assert_eq!(decoded.encode().unwrap(), raw);
    assert_eq!(decoded.plan_bytes().unwrap(), value.plan_bytes().unwrap());
    assert_eq!(
        decoded.plan_digest().unwrap(),
        sha256(&value.plan_bytes().unwrap())
    );
    assert_eq!(decoded.snapshot.problems().unwrap(), before);
    assert_eq!(
        decoded.snapshot.plan.assigned(),
        [false, true, false, true, false, true, false, true]
    );
    assert_eq!(
        decoded.snapshot.plan.offset_ms.to_bits(),
        value.snapshot.plan.offset_ms.to_bits()
    );
    assert!(
        decoded.snapshot.events[0]
            .error_ms
            .unwrap()
            .is_sign_negative()
    );
    assert!(decoded.snapshot.events[1].error_ms.unwrap() > 0.0);
    assert!(decoded.context.matches(&value.context));
    for which in 0..3 {
        let mut other = value.context.clone();
        match which {
            0 => other.source_digest[0] ^= 1,
            1 => other.project_digest[0] ^= 1,
            _ => other.input_digest[0] ^= 1,
        }
        assert!(!decoded.context.matches(&other));
    }
}

#[test]
fn bounds_are_checked_from_short_headers_before_allocating_any_declared_arrays() {
    let value = detail();
    let raw = value.encode().unwrap();
    let (start, targets, mapping, windows, phrases) = plan_offsets(&value);
    let plan_end = start + value.plan_bytes().unwrap().len();
    // 250,000 notes, 500,000 events and 65,536 windows are limits, not test fixtures.
    for (offset, max) in [
        (targets, MAX_REVIEW_NOTES),
        (mapping, MAX_REVIEW_NOTES),
        (windows, MAX_REVIEW_WINDOWS),
        (phrases, MAX_REVIEW_NOTES),
        (plan_end + 53, MAX_REVIEW_EVENTS),
    ] {
        for count in [max as u32 + 1, u32::MAX] {
            let candidate = change(&raw, offset, &count.to_le_bytes());
            assert!(
                Detail::decode(&candidate).is_err(),
                "unbounded count at {offset}"
            );
        }
    }
    assert!(Detail::decode(&change(&raw, start - 4, &u32::MAX.to_le_bytes())).is_err());
    assert!(Detail::decode(&change(&raw, 33, &u16::MAX.to_le_bytes())).is_err());
    for offset in [start + 12, start + 20, start + 28] {
        assert!(Detail::decode(&change(&raw, offset, &u64::MAX.to_le_bytes())).is_err());
    }
}

#[test]
fn unknown_versions_bad_types_trailing_bytes_and_impossible_bar_numbers_fail_closed() {
    let value = detail();
    let raw = value.encode().unwrap();
    let (start, _, _, windows, _) = plan_offsets(&value);
    let event_count = start + value.plan_bytes().unwrap().len() + 53;
    for (offset, byte) in [
        (8, b'2'),
        (start + 7, b'2'),
        (start + 36, 0),
        (start + 37, 5),
        (start + 38, 5),
        (start + 39, 4),
        (start + 40, 0x80),
        (event_count + 4 + 8, 9),
        (event_count + 4 + 9, 0x80),
        (35, 0xff),
    ] {
        assert!(
            Detail::decode(&change(&raw, offset, &[byte])).is_err(),
            "invalid type at {offset}"
        );
    }
    for number in [f64::NAN, f64::INFINITY, 250.001] {
        assert!(
            Detail::decode(&change(&raw, start + 41, &number.to_bits().to_le_bytes())).is_err()
        );
    }
    let context = 35 + value.title.len();
    for offset in [context, context + 32, context + 64] {
        assert!(Detail::decode(&change(&raw, offset, &[0; 32])).is_err());
    }
    let mut payload = raw[..raw.len() - 32].to_vec();
    payload.push(0);
    assert!(Detail::decode(&repaired(payload)).is_err());
    let mut bad = change(&raw, windows + 4 + 16, &u32::MAX.to_le_bytes());
    bad = change(&bad, windows + 4 + 20 + 16, &1u32.to_le_bytes());
    assert!(
        std::panic::catch_unwind(|| Detail::decode(&bad))
            .unwrap()
            .is_err()
    );
    // A forged final score cannot be made credible by a fresh outer checksum.
    let score_offset = event_count - 44;
    assert!(Detail::decode(&change(&raw, score_offset, &9999i64.to_le_bytes())).is_err());
    for cut in [
        0,
        8,
        9,
        25,
        33,
        35,
        start - 1,
        start + 57,
        event_count,
        event_count + 5,
        raw.len() - 33,
    ] {
        assert!(
            Detail::decode(&repaired(raw[..cut].to_vec())).is_err(),
            "truncation {cut}"
        );
    }
    let mut corrupted = raw;
    corrupted[35] ^= 1;
    assert!(Detail::decode(&corrupted).is_err());
}

#[test]
fn interrupted_events_and_fragment_origin_are_retained_without_fabricated_misses() {
    let mut value = detail();
    value.snapshot.events.truncate(1);
    value.snapshot.outcome = ReviewOutcome::Interrupted;
    value.snapshot.reached_frame = frame(440);
    value.snapshot.score = Score::default();
    value.snapshot.score.apply(Grade::Great).unwrap();
    let decoded = Detail::decode(&value.encode().unwrap()).unwrap();
    assert_eq!(decoded.snapshot.events.len(), 1);
    assert_eq!(decoded.snapshot.score.results.miss, 0);
    // An interruption cannot add a miss whose matching window is still open.
    let mut invented = value.clone();
    let mut missed = detail().snapshot.events[2];
    missed.id = 2;
    invented.snapshot.events.push(missed);
    invented.snapshot.score.apply(Grade::Miss).unwrap();
    assert!(invented.encode().is_err());

    let mut value = detail();
    let p = &mut value.snapshot.plan;
    p.mode = ReviewMode::Fragment;
    p.speed = 70;
    p.range = frame(1000)..frame(1600);
    p.windows = vec![ReviewWindow {
        start: frame(1000),
        end: frame(1600),
        bar: Some(2),
    }];
    for n in &mut p.targets {
        n.human = matches!(n.id, 3 | 5);
    }
    let offset = p.offset_ms;
    value.snapshot.events = [
        (3, 62, 0),
        (5, 64, pianino_preview::scaled_frame(frame(500), 70)),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (attack_id, pitch, at))| ReviewEvent {
        id: i as u64 + 1,
        attack_id: Some(attack_id),
        expected_frame: Some(at),
        actual_frame: Some(at),
        expected_pitch: Some(pitch),
        actual_pitch: Some(pitch),
        error_ms: Some(
            (at as f64 * 1000.0 / RATE as f64) - offset - (at as f64 * 1000.0 / RATE as f64),
        ),
        grade: Grade::Perfect,
    })
    .collect();
    // Use the scorer's binary-fraction clock for fractional positions.
    for event in &mut value.snapshot.events {
        let at = event.expected_frame.unwrap();
        let ms = (at as f64 * (1000.0 * (1u64 << 20) as f64) / RATE as f64).round()
            / (1u64 << 20) as f64;
        event.error_ms = Some(ms - offset - ms);
    }
    value.snapshot.score = Score::default();
    for event in &value.snapshot.events {
        value.snapshot.score.apply(event.grade).unwrap();
    }
    value.snapshot.reached_frame = value.snapshot.plan.duration();
    let back = Detail::decode(&value.encode().unwrap()).unwrap();
    assert_eq!(back, value);
    assert_eq!(back.snapshot.plan.range, frame(1000)..frame(1600));
    assert_eq!(
        back.snapshot.plan.assigned(),
        [false, false, false, true, false, true, false, false]
    );
}

#[test]
fn save_reopen_select_and_delete_details_preserve_summary_ranking_and_other_attempts() {
    let temp = Temp::new();
    let store = temp.store();
    let summary = temp.0.join("attempts.pnlearn");
    let ranking = temp.0.join("PerformanceHistory3187.json");
    fs::write(&summary, b"existing independent summary").unwrap();
    fs::write(&ranking, b"existing fixed-local ranking").unwrap();
    assert!(store.list().unwrap().is_empty());
    assert!(!store.root.exists());
    let first = detail();
    let receipt = store.save(&first).unwrap();
    assert_eq!(store.save(&first).unwrap(), receipt);
    let mut second = first.clone();
    second.id += 1;
    second.created_ms += 1;
    second.title = "Следующая попытка".into();
    let second_receipt = store.save(&second).unwrap();
    let restarted = Store::open(store.root.clone()).unwrap();
    let rows = restarted.list().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].receipt, second_receipt);
    assert_eq!(rows[1].receipt, receipt);
    assert_eq!(rows[1].score, first.snapshot.score);
    assert_eq!(rows[1].context, first.context);
    assert_eq!(restarted.load(&receipt).unwrap(), first);
    let saved = fs::read(store.path(first.id).unwrap()).unwrap();
    let mut collision = first.clone();
    collision.title = "Не заменять существующую".into();
    assert_eq!(restarted.save(&collision), Err(CHANGED));
    assert_eq!(fs::read(store.path(first.id).unwrap()).unwrap(), saved);
    restarted.delete(&receipt).unwrap();
    assert!(!store.path(first.id).unwrap().exists());
    assert_eq!(restarted.list().unwrap().len(), 1);
    assert_eq!(restarted.load(&second_receipt).unwrap(), second);
    assert_eq!(fs::read(summary).unwrap(), b"existing independent summary");
    assert_eq!(fs::read(ranking).unwrap(), b"existing fixed-local ranking");
}

#[test]
fn displayed_receipt_cannot_read_or_delete_a_replaced_or_corrupted_attempt() {
    let temp = Temp::new();
    let store = temp.store();
    let original = detail();
    let old = store.save(&original).unwrap();
    let path = store.path(old.id).unwrap();
    let mut changed = original.clone();
    changed.title = "Изменённые подробности".into();
    let raw = changed.encode().unwrap();
    fs::write(&path, &raw).unwrap();
    assert_eq!(store.load(&old), Err(CHANGED));
    assert_eq!(store.delete(&old), Err(CHANGED));
    assert_eq!(fs::read(&path).unwrap(), raw);
    let refreshed = store.list().unwrap().pop().unwrap().receipt;
    assert_ne!(old, refreshed);
    assert_eq!(store.load(&refreshed).unwrap(), changed);
    fs::write(&path, b"partial interrupted write").unwrap();
    assert!(store.list().is_err());
    assert!(store.load(&refreshed).is_err());
    assert!(store.delete(&refreshed).is_err());
    assert!(store.save(&original).is_err());
    assert_eq!(fs::read(path).unwrap(), b"partial interrupted write");
}

#[test]
fn invalid_candidate_and_writer_lease_leave_existing_files_and_partial_stages_untouched() {
    let temp = Temp::new();
    let store = temp.store();
    let mut invalid = detail();
    invalid.context.source_digest = [0; 32];
    assert!(store.save(&invalid).is_err());
    assert!(!store.root.exists());
    fs::create_dir(&store.root).unwrap();
    let stage = store.root.join(".writing-interrupted");
    fs::write(&stage, b"recoverable partial bytes").unwrap();
    let lease = Lease::acquire(&store.root).unwrap();
    assert_eq!(store.save(&detail()), Err(BUSY));
    drop(lease);
    let receipt = store.save(&detail()).unwrap();
    assert_eq!(store.list().unwrap().len(), 1);
    store.delete(&receipt).unwrap();
    assert!(store.list().unwrap().is_empty());
    assert_eq!(fs::read(stage).unwrap(), b"recoverable partial bytes");
}

#[cfg(unix)]
#[test]
fn symlink_roots_ancestors_files_and_stages_are_refused_without_touching_the_target() {
    use std::os::unix::fs::symlink;
    let temp = Temp::new();
    let outside = temp.0.join("outside");
    fs::create_dir(&outside).unwrap();
    let link = temp.0.join("redirect");
    symlink(&outside, &link).unwrap();
    assert!(Store::open(link.clone()).is_err());
    assert!(Store::open(link.join("missing")).is_err());
    assert!(!outside.join("missing").exists());
    let value = detail();
    let raw = value.encode().unwrap();
    let keep = outside.join("keep");
    fs::write(&keep, &raw).unwrap();
    let store = temp.store();
    fs::create_dir(&store.root).unwrap();
    let path = store.path(value.id).unwrap();
    symlink(&keep, &path).unwrap();
    let receipt = value.receipt(&raw);
    assert!(store.list().is_err());
    assert!(store.load(&receipt).is_err());
    assert!(store.save(&value).is_err());
    assert!(store.delete(&receipt).is_err());
    assert_eq!(fs::read(&keep).unwrap(), raw);
    fs::remove_file(path).unwrap();
    symlink(&keep, store.root.join(".writing-external")).unwrap();
    assert!(store.list().is_err());
    assert!(store.save(&value).is_err());
    assert_eq!(fs::read(keep).unwrap(), raw);
}

#[test]
fn cancelled_read_and_actual_byte_budget_leave_all_review_archives_unchanged() {
    let temp = Temp::new();
    let store = temp.store();
    let first = detail();
    let a = store.save(&first).unwrap();
    let mut second = first.clone();
    second.id += 1;
    let b = store.save(&second).unwrap();
    let first_path = store.path(a.id).unwrap();
    let second_path = store.path(b.id).unwrap();
    let before = fs::read(&first_path).unwrap();
    let after = fs::read(&second_path).unwrap();
    let stop = AtomicBool::new(true);
    assert_eq!(store.list_cancellable(&stop), Err(CANCELLED));
    assert_eq!(store.load_cancellable(&a, &stop), Err(CANCELLED));
    assert_eq!(read_file_cancellable(&first_path, &stop), Err(CANCELLED));
    stop.store(false, Ordering::Release);
    let total = a.bytes + b.bytes;
    assert_eq!(store.list_with_budget(&stop, total - 1), Err(LIMIT));
    assert_eq!(store.list_with_budget(&stop, total).unwrap().len(), 2);
    assert_eq!(store.load_cancellable(&a, &stop).unwrap(), first);
    assert_eq!(store.load_cancellable(&b, &stop).unwrap(), second);
    assert_eq!(fs::read(first_path).unwrap(), before);
    assert_eq!(fs::read(second_path).unwrap(), after);
}
