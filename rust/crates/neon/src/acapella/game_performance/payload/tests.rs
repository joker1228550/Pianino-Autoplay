use super::*;
use pianino_midi::Edit;
use pianino_preview::{RATE, practice::ReviewOutcome};
use std::io::{Cursor, Read};

fn fixture_project(percussion: bool, unison: bool) -> Project {
    // Original technical exercise: one long bass hold and eight isolated
    // repetitions, with an optional folded unison and percussion lane.
    let mut track = vec![0, 0xc0, 7, 0, 255, 81, 3, 7, 161, 33, 0, 144, 36, 70];
    if unison {
        track.extend([0, 0x91, 36, 75]);
    }
    if percussion {
        track.extend([0, 0x99, 42, 70, 10, 0x89, 42, 0]);
    }
    for _ in 0..8 {
        track.extend([100, 144, 60, 80, 20, 128, 60, 0]);
    }
    track.extend([0, 128, 36, 0]);
    if unison {
        track.extend([0, 0x81, 36, 0]);
    }
    track.extend([100, 255, 47, 0]);
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x64MTrk".to_vec();
    bytes.extend((track.len() as u32).to_be_bytes());
    bytes.extend(track);
    Project::new(&bytes).unwrap()
}

fn settings() -> Settings {
    Settings {
        document: 77,
        timing: (-12.345_678_901, 88),
        source_lead_ms: 400,
        max_late_ms: 40,
    }
}

#[test]
fn adaptive_payload_binds_all_allowed_variants_and_checks_actual_final_plan() {
    let project = Project::new(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/p09/assist-adaptive-exercise.mid"
    )))
    .unwrap();
    let layout = keys::Mapping::Virtual.preparation();
    let original = Session::new_virtual_adaptive(project.song(), "medium", 100, None).unwrap();
    let payload = Payload::capture(
        &project,
        &original,
        &layout,
        Settings {
            timing: (0., 0),
            ..settings()
        },
        true,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(&payload.bytes()[..4], b"G9P2");
    let summary = payload.summary();
    assert!(summary.adaptive);
    assert_eq!(summary.phrase_count, 6);
    assert!(summary.maximum_expected_attacks >= summary.expected_attacks);
    assert!(summary.maximum_program_edges >= summary.program_edges);
    let decoded = Payload::decode(payload.bytes(), &AtomicBool::new(false)).unwrap();
    assert_eq!(decoded.summary(), summary);
    let contract = decoded.review_contract();
    for plan in contract.fixture_allowed_plans() {
        contract.validate_review_plan(&plan).unwrap();
    }
    assert_eq!(contract.fixture_program_edges().unwrap().len(), 6);
    let mut prepared = decoded.into_prepared();
    prepared
        .session
        .stage_prepared_game_timing(&prepared.fixed, &prepared.song, (0., 0))
        .unwrap();
    for ms in (0..prepared.song.duration_us / 1000).step_by(10) {
        let frame = ms * u64::from(RATE) / 1000;
        prepared.session.advance(frame, frame).unwrap();
    }
    let snapshot = prepared
        .session
        .review_snapshot(&prepared.song, ReviewOutcome::Interrupted)
        .unwrap();
    assert_eq!(
        snapshot.plan.mode,
        pianino_preview::practice::ReviewMode::GameAdaptive
    );
    assert!(
        snapshot
            .plan
            .phrases
            .iter()
            .any(|part| part.level < snapshot.plan.ceiling)
    );
    contract.validate_review_plan(&snapshot.plan).unwrap();
    assert!(contract.expected_attacks(&snapshot.plan).unwrap() <= summary.maximum_expected_attacks);
    assert!(contract.program_edges(&snapshot.plan).unwrap() <= summary.maximum_program_edges);
    assert_ne!(
        crate::review_archive::plan_identity(&snapshot.plan).unwrap(),
        summary.review_plan_digest
    );
    let mut forged = snapshot.plan.clone();
    forged.targets[0].human ^= true;
    assert!(contract.validate_review_plan(&forged).is_err());
    let mut forged = snapshot.plan.clone();
    forged.offset_ms = 1.;
    assert!(contract.validate_review_plan(&forged).is_err());
    let mut forged = snapshot.plan.clone();
    forged.phrases[0].level = Level::Beginner;
    assert!(contract.validate_review_plan(&forged).is_err());
    // A fresh adaptive transfer can never be reinterpreted as the fixed
    // format even after recomputing its ordinary integrity checksum.
    let mut downgrade = payload.bytes().to_vec();
    downgrade[..4].copy_from_slice(MAGIC);
    let end = downgrade.len() - DIGEST;
    let digest = project_file::sha256(&downgrade[..end]);
    downgrade[end..].copy_from_slice(&digest);
    assert!(Payload::decode(&downgrade, &AtomicBool::new(false)).is_err());
}

#[test]
fn historical_binding_survives_a_new_attempt_but_changes_with_real_conditions() {
    let mut project = fixture_project(false, false);
    let original = session(&project, 100, None);
    let first = capture(&project, &original, settings()).summary();
    let next = capture(
        &project,
        &original,
        Settings {
            document: 78,
            ..settings()
        },
    )
    .summary();
    assert_ne!(first.digest, next.digest);
    assert_eq!(first.source_digest, next.source_digest);
    assert_eq!(first.project_digest, next.project_digest);
    assert_eq!(first.input_digest, next.input_digest);
    assert_eq!(first.review_plan_digest, next.review_plan_digest);
    let changed = capture(
        &project,
        &original,
        Settings {
            timing: (-10.5, 89),
            ..settings()
        },
    )
    .summary();
    assert_eq!(first.source_digest, changed.source_digest);
    assert_eq!(first.project_digest, changed.project_digest);
    assert_ne!(first.input_digest, changed.input_digest);
    assert_ne!(first.review_plan_digest, changed.review_plan_digest);
    // An edit that does not alter pitch/scoring time still changes the
    // canonical project context, so comparison cannot hide that edit.
    let id = project.id_at(1).unwrap();
    project
        .set(&[(
            id,
            Edit {
                velocity: Some(89),
                ..Edit::default()
            },
        )])
        .unwrap();
    let changed_session = session(&project, 100, None);
    let edited = capture(&project, &changed_session, settings()).summary();
    assert_eq!(first.source_digest, edited.source_digest);
    assert_ne!(first.project_digest, edited.project_digest);
    assert_eq!(first.input_digest, edited.input_digest);
    assert_eq!(first.review_plan_digest, edited.review_plan_digest);
}

fn skill() -> Skill {
    Skill::decode(
        br#"{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm",
        "TestedUtc":"2026-12-27T09:00:00.0000000Z","NotesPerSecond":4.25,
        "RepeatGapMs":177.123456789,"MaxTravel":8,"ChordKeys":2,
        "TimingOffsetMs":-12.345678901,"TimingSpreadMs":14,"Correct":20,
        "Total":24,"Wrong":2,"VerifiedChords":["0:49,50","1:65,83"]}"#,
    )
    .unwrap()
}

fn session(project: &Project, speed: u8, profile: Option<&Skill>) -> Session {
    let song = melodic(project);
    let mut mask = vec![0; song.notes.len().div_ceil(8)];
    for (index, note) in song.notes.iter().enumerate() {
        if note.pitch == 36 {
            mask[index / 8] |= 1 << (index % 8);
        }
    }
    let mut session = restore_session(
        &song,
        Level::Medium,
        speed,
        profile,
        false,
        &mask,
        &AtomicBool::new(false),
    )
    .unwrap();
    if profile.is_none() {
        // A pending UI preference is not yet applied timing. The next
        // explicit owner confirms the independent effective setting.
        session.stage_timing(99_000, 7).unwrap();
    }
    session
}

fn capture(project: &Project, session: &Session, settings: Settings) -> Payload {
    Payload::capture(
        project,
        session,
        &keys::Mapping::Virtual.preparation(),
        settings,
        false,
        &AtomicBool::new(false),
    )
    .unwrap()
}

fn check_snapshot(mut prepared: Prepared, timing: (f64, u64)) {
    assert!(prepared.session.applied_timing().is_none());
    prepared
        .session
        .stage_prepared_game_timing(&prepared.fixed, &prepared.song, timing)
        .unwrap();
    prepared.session.advance_game_pre_roll(-1000).unwrap();
    prepared.session.press_game_pre_roll(36, -1000).unwrap();
    let review = prepared
        .session
        .review_snapshot(&prepared.song, ReviewOutcome::Interrupted)
        .unwrap();
    assert_eq!(review.plan.offset_ms.to_bits(), timing.0.to_bits());
    assert_eq!(review.plan.timing_identity, timing.1);
    assert!(!review.plan.hints);
}

#[test]
fn payload_restores_exact_fixed_assignment_clock_and_pending_timing_at_every_speed() {
    let project = fixture_project(false, false);
    for speed in [50, 70, 85, 100] {
        let original = session(&project, speed, None);
        let before = original.assigned().to_vec();
        let score = original.score();
        let payload = capture(&project, &original, settings());
        let summary = payload.summary();
        assert_eq!(summary.document, 77);
        assert_eq!(summary.speed, speed);
        assert_eq!(summary.original_notes, 9);
        assert_eq!(summary.human_notes, 1);
        assert_eq!(summary.accompaniment_notes, 8);
        assert_eq!(summary.expected_attacks, 1);
        assert_eq!(summary.program_edges, 16);
        let decoded = Payload::decode(payload.bytes(), &AtomicBool::new(false)).unwrap();
        assert_eq!(decoded.summary(), summary);
        assert_eq!(decoded.bytes(), payload.bytes());
        assert_eq!(
            decoded.settings().timing.0.to_bits(),
            settings().timing.0.to_bits()
        );
        let prepared = decoded.into_prepared();
        assert_eq!(*prepared.song, *project.song());
        assert_eq!(prepared.session.assigned(), before);
        assert_eq!(prepared.session.virtual_skill_identity(), None);
        assert_eq!(prepared.fixed.timing(), settings().timing);
        assert_eq!(
            prepared.fixed.source_duration_frames(),
            pianino_preview::scaled_frame(
                project
                    .song()
                    .tempo_map
                    .tick_to_frame(project.song().duration_ticks, RATE)
                    .unwrap(),
                speed,
            )
        );
        let piano = keys::Mapping::Virtual.preparation()[60].unwrap().code;
        assert!(prepared.events.iter().all(|edge| edge.code == piano));
        check_snapshot(prepared, settings().timing);
        assert_eq!(original.assigned(), before);
        assert_eq!(original.score(), score);
        assert!(original.events().is_empty() && original.applied_timing().is_none());
    }
}

#[test]
fn payload_preserves_measured_profile_without_inventing_calibration_or_replanning() {
    let project = fixture_project(false, false);
    let profile = skill();
    let session = session(&project, 85, Some(&profile));
    let settings = Settings {
        timing: (profile.offset_ms(), 0),
        ..settings()
    };
    let payload = capture(&project, &session, settings);
    let restored = Payload::decode(payload.bytes(), &AtomicBool::new(false))
        .unwrap()
        .into_prepared();
    assert_eq!(
        restored.session.virtual_skill_identity(),
        Some(profile.identity_bytes())
    );
    assert_eq!(restored.session.assigned(), session.assigned());
    assert_eq!(
        restored.settings.timing.0.to_bits(),
        profile.offset_ms().to_bits()
    );
    assert_eq!(restored.settings.timing.1, 0);
    check_snapshot(restored, settings.timing);

    let mut wrong = settings;
    wrong.timing.1 = 123;
    assert!(
        Payload::capture(
            &project,
            &session,
            &keys::Mapping::Virtual.preparation(),
            wrong,
            false,
            &AtomicBool::new(false)
        )
        .is_err()
    );
}

#[test]
fn payload_keeps_applied_project_edits_controls_unisons_and_percussion_projection() {
    let mut project = fixture_project(true, true);
    let id = project.id_at(3).unwrap();
    project
        .set(&[(
            id,
            Edit {
                velocity: Some(91),
                free: true,
                ..Edit::default()
            },
        )])
        .unwrap();
    let original = session(&project, 100, None);
    let payload = capture(&project, &original, settings());
    assert_eq!(payload.summary().original_notes, 10);
    assert_eq!(payload.summary().human_notes, 2);
    assert_eq!(payload.summary().expected_attacks, 1);
    assert_eq!(payload.summary().program_edges, 16);
    let prepared = payload.into_prepared();
    assert_eq!(*prepared.song, melodic(&project));
    assert_eq!(prepared.song.controls(), project.song().controls());
    assert_eq!(prepared.song.duration_ticks, project.song().duration_ticks);
    assert_eq!(prepared.session.assigned(), original.assigned());
    assert!(prepared.song.notes.iter().all(|note| note.channel != 9));
    assert!(prepared.song.notes.iter().any(|note| note.velocity == 91));
}

#[test]
fn payload_binds_document_timing_display_and_source_without_mutating_the_retained_take() {
    let mut project = fixture_project(false, false);
    let original = session(&project, 100, None);
    let initial = capture(&project, &original, settings()).summary().digest;
    for changed in [
        Settings {
            document: 78,
            ..settings()
        },
        Settings {
            timing: (settings().timing.0, 89),
            ..settings()
        },
        Settings {
            source_lead_ms: 401,
            ..settings()
        },
        Settings {
            max_late_ms: 41,
            ..settings()
        },
    ] {
        assert_ne!(
            capture(&project, &original, changed).summary().digest,
            initial
        );
    }
    assert_ne!(
        Payload::capture(
            &project,
            &original,
            &keys::Mapping::Virtual.preparation(),
            settings(),
            true,
            &AtomicBool::new(false)
        )
        .unwrap()
        .summary()
        .digest,
        initial
    );
    let before = original.assigned().to_vec();
    let id = project.id_at(1).unwrap();
    project
        .set(&[(
            id,
            Edit {
                velocity: Some(89),
                ..Edit::default()
            },
        )])
        .unwrap();
    assert!(
        Payload::capture(
            &project,
            &original,
            &keys::Mapping::Virtual.preparation(),
            settings(),
            false,
            &AtomicBool::new(false)
        )
        .is_err()
    );
    assert_eq!(original.assigned(), before);
    assert!(original.events().is_empty() && original.applied_timing().is_none());
}

fn resign(bytes: &mut [u8]) {
    let (body, digest) = bytes.split_at_mut(bytes.len() - DIGEST);
    digest.copy_from_slice(&project_file::sha256(body));
}

#[test]
fn decoded_payload_rejects_changed_source_mapping_ownership_and_settings_even_with_a_new_digest() {
    let project = fixture_project(false, false);
    let original = session(&project, 100, None);
    let bytes = capture(&project, &original, settings()).bytes().to_vec();
    for mutate in [
        (|bytes: &mut Vec<u8>| bytes[PREFIX..PREFIX + 8].fill(0)) as fn(&mut Vec<u8>),
        |bytes| bytes[PREFIX + 8..PREFIX + 16].copy_from_slice(&f64::NAN.to_bits().to_le_bytes()),
        |bytes| bytes[PREFIX + 28] = 5,
        |bytes| bytes[PREFIX + 29] = 99,
        |bytes| bytes[PREFIX + 30] = 2,
        |bytes| bytes[PREFIX + 31] = 1,
        |bytes| bytes[PREFIX + 32..PREFIX + 36].copy_from_slice(&u32::MAX.to_le_bytes()),
        |bytes| bytes[PREFIX + 40..PREFIX + 44].copy_from_slice(&8u32.to_le_bytes()),
        |bytes| bytes[PREFIX + 44 + 36 * 2 + 1] = 2,
        |bytes| bytes[PREFIX + HEADER] = 0,
        |bytes| {
            let end = bytes.len() - DIGEST;
            bytes[end - 1] = 0x80;
        },
        |bytes| {
            let end = bytes.len() - DIGEST;
            bytes[end - 2..end].fill(0);
        },
    ] {
        let mut bad = bytes.clone();
        mutate(&mut bad);
        resign(&mut bad);
        assert!(Payload::decode(&bad, &AtomicBool::new(false)).is_err());
    }
    let project = fixture_project(true, true);
    let original = session(&project, 100, None);
    let mut conflicting = capture(&project, &original, settings()).bytes().to_vec();
    let end = conflicting.len() - DIGEST;
    // Only one member of an originally folded Human unison changes owner.
    conflicting[end - 2] &= !2;
    resign(&mut conflicting);
    assert!(Payload::decode(&conflicting, &AtomicBool::new(false)).is_err());
}

#[test]
fn bounded_reader_consumes_one_payload_and_refuses_truncation_or_oversized_admission() {
    let project = fixture_project(false, false);
    let session = session(&project, 100, None);
    let payload = capture(&project, &session, settings());
    let bytes = payload.bytes();
    let mut stream = bytes.to_vec();
    stream.extend(b"ARM follows");
    let mut reader = Cursor::new(stream);
    let decoded = Payload::read(&mut reader, &AtomicBool::new(false)).unwrap();
    assert_eq!(decoded.summary(), payload.summary());
    assert_eq!(reader.position() as usize, bytes.len());
    let mut rest = String::new();
    reader.read_to_string(&mut rest).unwrap();
    assert_eq!(rest, "ARM follows");
    assert!(Payload::decode(reader.get_ref(), &AtomicBool::new(false)).is_err());
    for end in [0, 1, 7, 8, PREFIX + HEADER - 1, bytes.len() - 1] {
        assert!(Payload::read(&mut Cursor::new(&bytes[..end]), &AtomicBool::new(false)).is_err());
        assert!(Payload::decode(&bytes[..end], &AtomicBool::new(false)).is_err());
    }
    let mut header = MAGIC.to_vec();
    header.extend(u32::MAX.to_le_bytes());
    let mut reader = Cursor::new(header);
    assert!(Payload::read(&mut reader, &AtomicBool::new(false)).is_err());
    assert_eq!(reader.position(), PREFIX as u64);
    let mut corrupt = bytes.to_vec();
    corrupt[PREFIX + 16] ^= 1;
    assert!(Payload::decode(&corrupt, &AtomicBool::new(false)).is_err());
}

#[test]
fn capture_rejects_adaptive_used_or_cancelled_takes_before_a_replacement_can_be_admitted() {
    let project = fixture_project(false, false);
    let layout = keys::Mapping::Virtual.preparation();
    let adaptive = Session::new(project.song(), "medium", 100).unwrap();
    assert!(
        Payload::capture(
            &project,
            &adaptive,
            &layout,
            settings(),
            false,
            &AtomicBool::new(false)
        )
        .is_err()
    );
    let mut used = session(&project, 100, None);
    used.advance(0, 0).unwrap();
    let score = used.score();
    assert!(
        Payload::capture(
            &project,
            &used,
            &layout,
            settings(),
            false,
            &AtomicBool::new(false)
        )
        .is_err()
    );
    assert_eq!(used.score(), score);
    let original = session(&project, 100, None);
    let payload = capture(&project, &original, settings());
    assert!(
        Payload::capture(
            &project,
            &original,
            &layout,
            settings(),
            false,
            &AtomicBool::new(true)
        )
        .is_err()
    );
    assert!(Payload::decode(payload.bytes(), &AtomicBool::new(true)).is_err());
    assert!(original.applied_timing().is_none() && original.events().is_empty());
}
