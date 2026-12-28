use super::*;

fn legacy_bytes() -> Vec<u8> {
    let hex: String = include_str!("../fixtures/learning_e041e3f_v1.hex")
        .split_whitespace()
        .collect();
    hex.as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn early() -> Detail {
    let mut value = Detail::decode(&legacy_bytes()).unwrap();
    assert!(value.snapshot.plan.virtual_keys);
    assert_eq!(value.snapshot.plan.mode, ReviewMode::Fixed);
    assert_eq!(value.snapshot.events.len(), 1);
    let event = &mut value.snapshot.events[0];
    assert_eq!(event.expected_frame, Some(0));
    assert_eq!(event.expected_pitch, Some(36));
    event.grade = Grade::Perfect;
    event.actual_frame = None;
    event.actual_before_source = Some(frame(40));
    event.actual_pitch = Some(36);
    event.error_ms = Some(-40.0);
    value.snapshot.plan.offset_ms = 0.0;
    value.snapshot.score = Score::default();
    value.snapshot.score.apply(Grade::Perfect).unwrap();
    value.snapshot.outcome = ReviewOutcome::Interrupted;
    value.snapshot.reached_frame = 0;
    value.snapshot.reached_before_source = Some(frame(40));
    value.validate().unwrap();
    value
}

#[test]
fn exact_old_native_archive_and_positive_event_recipe_keep_version_one_bytes() {
    let raw = legacy_bytes();
    assert_eq!(raw.len(), 670);
    assert_eq!(
        sha256(&raw)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "a7b7cd2633459a64f9bf7f43fb9706e17c21225c915a98858fc173ed9f7022c5"
    );
    let value = Detail::decode(&raw).unwrap();
    assert_eq!(value.encode().unwrap(), raw);
    assert!(value.snapshot.reached_before_source.is_none());
    assert!(
        value
            .snapshot
            .events
            .iter()
            .all(|e| e.actual_before_source.is_none())
    );
    let positive = detail();
    let bytes = positive.encode().unwrap();
    assert_eq!(&bytes[..9], MAGIC);
    assert_eq!(Detail::decode(&bytes).unwrap(), positive);
}

#[test]
fn version_two_retains_negative_hit_reached_time_profile_and_context() {
    let value = early();
    let raw = value.encode().unwrap();
    assert_eq!(&raw[..9], SIGNED_MAGIC);
    let decoded = Detail::decode(&raw).unwrap();
    assert_eq!(decoded, value);
    assert_eq!(decoded.encode().unwrap(), raw);
    assert_eq!(
        decoded.snapshot.events[0].actual_source_frame(),
        Some(-1764)
    );
    assert_eq!(decoded.snapshot.reached_source_frame(), Some(-1764));
    assert_eq!(decoded.snapshot.events[0].error_ms, Some(-40.0));
    assert_eq!(decoded.context, value.context);
    assert_eq!(decoded.plan_bytes().unwrap(), value.plan_bytes().unwrap());
}

#[test]
fn adaptive_game_archive_preserves_an_interrupted_negative_source_observation() {
    let mut value = early();
    value.snapshot.plan.mode = ReviewMode::GameAdaptive;
    let bytes = value.encode().unwrap();
    assert_eq!(&bytes[..9], ADAPTIVE_GAME_MAGIC);
    let decoded = Detail::decode(&bytes).unwrap();
    assert_eq!(decoded, value);
    assert_eq!(decoded.snapshot.reached_source_frame(), Some(-1764));
    assert_eq!(
        decoded.snapshot.events[0].actual_source_frame(),
        Some(-1764)
    );
    assert_eq!(decoded.snapshot.outcome, ReviewOutcome::Interrupted);
    assert!(Detail::decode(&change(&bytes, 0, GAME_MAGIC)).is_err());
    value.snapshot.outcome = ReviewOutcome::Completed;
    assert!(value.encode().is_err());
}

#[test]
fn completed_review_can_mix_pre_roll_and_later_positive_input_without_retiming() {
    let mut value = early();
    value.snapshot.outcome = ReviewOutcome::Completed;
    value.snapshot.reached_frame = value.snapshot.plan.duration() + pianino_preview::RELEASE;
    value.snapshot.reached_before_source = None;
    value.snapshot.events.push(ReviewEvent {
        id: 2,
        attack_id: None,
        expected_frame: None,
        actual_frame: Some(frame(100)),
        actual_before_source: None,
        expected_pitch: None,
        actual_pitch: Some(60),
        error_ms: None,
        grade: Grade::Wrong,
    });
    value.snapshot.score.apply(Grade::Wrong).unwrap();
    let raw = value.encode().unwrap();
    assert_eq!(&raw[..9], SIGNED_MAGIC);
    assert_eq!(Detail::decode(&raw).unwrap(), value);
    assert_eq!(value.snapshot.events[0].expected_frame, Some(0));
}

#[test]
fn negative_reached_miss_without_an_actual_input_still_requires_version_two() {
    let mut value = Detail::decode(&legacy_bytes()).unwrap();
    value.snapshot.plan.offset_ms = -250.0;
    value.snapshot.outcome = ReviewOutcome::Interrupted;
    value.snapshot.reached_frame = 0;
    value.snapshot.reached_before_source = Some(frame(100));
    assert!(value.snapshot.events[0].actual_source_frame().is_none());
    let raw = value.encode().unwrap();
    assert_eq!(&raw[..9], SIGNED_MAGIC);
    assert_eq!(Detail::decode(&raw).unwrap(), value);
    value.snapshot.reached_before_source = Some(frame(200));
    assert!(
        value.encode().is_err(),
        "interrupted Miss must use signed reached time"
    );
}

#[test]
fn signed_wrong_keeps_its_timestamp_when_ranked_into_the_first_window() {
    let mut value = early();
    let event = &mut value.snapshot.events[0];
    event.grade = Grade::Wrong;
    event.attack_id = None;
    event.expected_frame = None;
    event.expected_pitch = None;
    event.actual_pitch = Some(60);
    event.error_ms = None;
    value.snapshot.score = Score::default();
    value.snapshot.score.apply(Grade::Wrong).unwrap();
    let raw = value.encode().unwrap();
    let decoded = Detail::decode(&raw).unwrap();
    let windows = decoded.snapshot.problems().unwrap();
    assert_eq!(windows[0].start, 0);
    assert_eq!(windows[0].events[0].actual_source_frame(), Some(-1764));
    assert_eq!(decoded, value);
}

#[test]
fn decoder_refuses_downgrade_reserved_flags_zero_magnitude_and_unneeded_version_two() {
    let value = early();
    let raw = value.encode().unwrap();
    let plan_end = plan_offsets(&value).0 + value.plan_bytes().unwrap().len();
    for magic in [b"PNREVIEW1", b"PNREVIEW3"] {
        assert!(Detail::decode(&change(&raw, 0, magic)).is_err());
    }
    let flags = plan_end + 8 + 57 + 9;
    assert_ne!(raw[flags] & 64, 0);
    assert!(Detail::decode(&change(&raw, flags, &[raw[flags] | 128])).is_err());
    let magnitude = flags + 1 + 16;
    assert_eq!(
        u64::from_le_bytes(raw[magnitude..magnitude + 8].try_into().unwrap()),
        1764
    );
    assert!(Detail::decode(&change(&raw, magnitude, &0u64.to_le_bytes())).is_err());
    let positive = detail();
    let original = positive.encode().unwrap();
    let positive_end = plan_offsets(&positive).0 + positive.plan_bytes().unwrap().len();
    let mut payload = original[..original.len() - 32].to_vec();
    payload[..9].copy_from_slice(SIGNED_MAGIC);
    payload.splice(positive_end + 9..positive_end + 9, [0u8; 8]);
    assert!(Detail::decode(&repaired(payload)).is_err());
}

#[test]
fn invalid_signed_scope_and_dual_positions_are_refused_before_writing() {
    let value = early();
    for mutate in [
        (|v: &mut Detail| v.snapshot.events[0].actual_frame = Some(0)) as fn(&mut Detail),
        |v| v.snapshot.events[0].actual_before_source = Some(0),
        |v| v.snapshot.reached_before_source = Some(0),
        |v| v.snapshot.plan.virtual_keys = false,
        |v| v.snapshot.reached_frame = 1,
    ] {
        let mut bad = value.clone();
        mutate(&mut bad);
        assert!(bad.encode().is_err());
    }
}
