use super::*;
use pianino_assist::fixed::Skill;

fn skill(rate: u8, repeat: u16, chords: &[&str]) -> Skill {
    let largest = chords
        .iter()
        .map(|s| s.split(',').count())
        .max()
        .unwrap_or(1);
    let chords = chords
        .iter()
        .map(|s| format!("\"{s}\""))
        .collect::<Vec<_>>()
        .join(",");
    Skill::decode(
        format!(
            r#"{{
        "Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm",
        "TestedUtc":"2026-12-27T00:00:00.0000000Z","NotesPerSecond":{rate},
        "RepeatGapMs":{repeat},"MaxTravel":60,"ChordKeys":{largest},
        "TimingOffsetMs":0,"TimingSpreadMs":10,"Correct":72,"Total":72,"Wrong":0,
        "VerifiedChords":[{chords}]
    }}"#
        )
        .as_bytes(),
    )
    .unwrap()
}

fn at(ms: u64) -> u64 {
    ms * u64::from(RATE) / 1000
}

pub(super) fn unmeasured_virtual_c2() -> (Song, Session) {
    // The native Learning fixture: one held C2 and eight short C4 attacks.
    // The fixed Virtual planner assigns C2 to the musician; the default
    // Studio exercise range must not replace that keyboard on Repeat.
    let mut song = tests::song(
        [(0, 36)]
            .into_iter()
            .chain((0..8).map(|i| (500 + 600 * i, 60))),
    );
    song.notes[0].end_tick = 4800;
    song.notes[0].end_us = 4_800_000;
    let mut rows = song
        .notes
        .iter()
        .enumerate()
        .map(|(i, note)| pianino_assist::fixed::Assignment {
            id: i as i64 + 1,
            pitch: i32::from(note.pitch),
            key: if note.pitch == 36 { 49 } else { 84 },
            modifier: 0,
            key_position: if note.pitch == 36 { 0 } else { 14 },
            start_ms: note.start_us as f64 / 1000.0,
            duration_ms: (note.end_us - note.start_us) as f64 / 1000.0,
            owner: 1,
            auto_supported: true,
        })
        .collect::<Vec<_>>();
    pianino_assist::fixed::conservative(&mut rows, Level::Medium as i32, 100).unwrap();
    let mut session = Session::new(&song, "medium", 100).unwrap();
    session.restart_virtual(100, &rows).unwrap();
    assert!(session.assigned()[0]);
    assert_eq!(session.total(), 1);
    (song, session)
}

#[test]
fn unmeasured_virtual_fixed_exercise_retains_keyboard_without_claiming_measured_profile() {
    let (song, mut original) = unmeasured_virtual_c2();
    original.stage_timing(-12_345, 9).unwrap();
    original.advance(at(4800), at(4800)).unwrap();
    original.finish().unwrap();
    let saved = original
        .review_snapshot(&song, ReviewOutcome::Completed)
        .unwrap();
    assert_eq!(original.score().results.miss, 1);
    assert_eq!(saved.plan.targets[0].pitch, 36);
    assert!(saved.plan.virtual_keys);
    for speed in [50, 70, 85, 100] {
        let mut clip = original
            .exercise_like(
                &song,
                original.assigned(),
                0..at(4000),
                Level::Medium,
                speed,
            )
            .unwrap();
        assert_eq!(clip.assigned(), original.assigned());
        assert_eq!(clip.score(), Score::default());
        assert!(clip.events().is_empty());
        assert!(clip.virtual_skill().is_none());
        assert!(clip.virtual_skill_identity().is_none());
        clip.advance(0, 0).unwrap();
        assert_eq!(clip.applied_timing(), Some((-12.345, 9)));
        assert_eq!(clip.press(36, 0).unwrap().unwrap().grade, Grade::Perfect);
        assert_eq!(clip.score().results.hits(), 1);
        // Starting another exercise keeps the actual Virtual capacity,
        // while its previous one-note result is not imported.
        let next = clip
            .exercise_like(&song, clip.assigned(), 0..at(4000), Level::Medium, speed)
            .unwrap();
        assert_eq!(next.score(), Score::default());
        assert!(next.virtual_skill_identity().is_none());
    }
    assert_eq!(
        original
            .review_snapshot(&song, ReviewOutcome::Completed)
            .unwrap(),
        saved
    );
}

#[test]
fn unmeasured_virtual_saved_plan_requires_explicit_keyboard_and_keeps_capacity_limits() {
    let (song, mut original) = unmeasured_virtual_c2();
    original.stage_timing(12_345, 17).unwrap();
    original.advance(at(4800), at(4800)).unwrap();
    original.finish().unwrap();
    let saved = original
        .review_snapshot(&song, ReviewOutcome::Completed)
        .unwrap();
    let range = 0..at(4000);
    assert!(saved.plan.exercise(&song, range.clone()).is_err());
    let mut restored = saved.plan.exercise_virtual(&song, range.clone()).unwrap();
    assert_eq!(restored.assigned(), original.assigned());
    assert!(restored.virtual_skill_identity().is_none());
    restored.restart(70).unwrap();
    restored.advance(0, 0).unwrap();
    assert_eq!(restored.applied_timing(), Some((12.345, 17)));
    assert_eq!(restored.score(), Score::default());
    let mut foreign = song.clone();
    foreign.notes[0].pitch = 37;
    assert!(saved.plan.exercise_virtual(&foreign, range).is_err());

    for (case, events) in [
        vec![(0, 35)],
        vec![(0, 97)],
        vec![(0, 36), (0, 38)],
        vec![(0, 60), (120, 60)],
        vec![(0, 36), (500, 60)],
    ]
    .into_iter()
    .enumerate()
    {
        let blocked = tests::song(events);
        assert!(
            Session::exercise_virtual(
                &blocked,
                &vec![true; blocked.notes.len()],
                0..at(blocked.duration_ticks),
                Level::Expert,
                100,
            )
            .is_err(),
            "baseline Virtual capacity must not grant a range, chord, repeat or travel privilege: case {case}"
        );
    }
    let rested = tests::song([(0, 36), (2000, 60)]);
    assert!(
        Session::exercise_virtual(
            &rested,
            &[true, true],
            0..at(rested.duration_ticks),
            Level::Expert,
            100,
        )
        .is_ok(),
        "an existing safe rest still permits a new hand position"
    );
    assert_eq!(
        original
            .review_snapshot(&song, ReviewOutcome::Completed)
            .unwrap(),
        saved
    );
}

#[test]
fn personalized_restart_retains_profile_and_rejected_admission_retains_the_take() {
    let song = tests::song((0..12).map(|i| (i * 125, 60 + (i % 3) as u8 * 2)));
    let slower = skill(3, 200, &[]);
    let faster = skill(12, 70, &[]);
    let mut session = Session::with_virtual_skill(&song, "expert", 100, &slower).unwrap();
    let stronger = Session::with_virtual_skill(&song, "expert", 100, &faster).unwrap();
    assert!(session.total() < stronger.total());
    let identity = slower.identity_bytes();
    assert_eq!(session.virtual_skill_identity(), Some(identity.clone()));
    let mask = session.assigned().to_vec();
    session.stage_skill(-12.3456789).unwrap();
    session.advance(0, 0).unwrap();
    let first = session
        .source
        .frames
        .iter()
        .enumerate()
        .find(|(i, _)| mask[*i])
        .unwrap()
        .0;
    let frame = session.source.frames[first];
    session.advance(frame, frame).unwrap();
    session.press(song.notes[first].pitch, frame).unwrap();
    let score = session.score();
    let events = session.events().to_vec();
    let timing = session.applied_timing();
    assert_eq!(
        session.restart_with(50, |_| Err("output unavailable")),
        Err("output unavailable")
    );
    assert_eq!(session.score(), score);
    assert_eq!(session.events(), events);
    assert_eq!(session.applied_timing(), timing);
    assert_eq!(session.assigned(), mask);
    session.restart(50).unwrap();
    assert_eq!(session.virtual_skill_identity(), Some(identity));
    assert_eq!(session.score(), Score::default());
    assert!(session.events().is_empty());
    session.advance(0, 0).unwrap();
    assert_eq!(session.applied_offset_ms(), Some(-12.3456789));
}

#[test]
fn measured_accompaniment_never_creates_human_hits_or_plays_back_a_miss() {
    let song = tests::song([(0, 60), (0, 62), (1200, 60), (1200, 62)]);
    let mut session =
        Session::with_virtual_skill(&song, "expert", 100, &skill(12, 70, &[])).unwrap();
    let mask = session.assigned().to_vec();
    assert!(mask.iter().any(|&n| n) && mask.iter().any(|&n| !n));
    for (i, note) in song.notes.iter().enumerate() {
        let frame = at(note.start_tick);
        session.advance(frame, frame).unwrap();
        if !mask[i] {
            let input = session.press(note.pitch, frame).unwrap();
            assert!(input.is_none_or(|hit| hit.grade == Grade::Wrong));
        }
    }
    session
        .advance(at(song.duration_ticks + 600), at(song.duration_ticks + 600))
        .unwrap();
    session.finish().unwrap();
    assert_eq!(session.score().results.hits(), 0);
    assert_eq!(session.score().results.miss as usize, session.total());
    assert_eq!(
        session.assigned(),
        mask,
        "a missed human attack must never move into the piano part"
    );
    assert!(
        !session.fixed_song(),
        "personal adaptive scores cannot enter FixedLocal ranking"
    );
}

#[test]
fn measured_chord_exercise_and_saved_review_keep_exact_profile_and_timing() {
    let song = tests::song([
        (0, 24),
        (0, 36),
        (0, 38),
        (2000, 24),
        (2000, 36),
        (2000, 38),
    ]);
    let measured = skill(12, 70, &["0:49,50"]);
    let mut session = Session::with_virtual_skill(&song, "expert", 100, &measured).unwrap();
    assert_eq!(session.assigned(), &[false, true, true, false, true, true]);
    for (i, note) in song.notes.iter().enumerate() {
        let frame = at(note.start_tick);
        session.advance(frame, frame).unwrap();
        if session.assigned()[i] {
            assert_eq!(
                session.press(note.pitch, frame).unwrap().unwrap().grade,
                Grade::Perfect
            );
        }
    }
    session.advance(at(2700), at(2700)).unwrap();
    session.finish().unwrap();
    let saved = session
        .review_snapshot(&song, ReviewOutcome::Completed)
        .unwrap();
    let original_score = session.score();
    let range = 0..at(2100);
    assert!(
        Session::exercise(&song, session.assigned(), range.clone(), Level::Expert, 100).is_err()
    );
    let clip = session
        .exercise_like(&song, session.assigned(), range.clone(), Level::Expert, 100)
        .unwrap();
    assert_eq!(clip.assigned(), session.assigned());
    assert_eq!(
        clip.virtual_skill_identity(),
        Some(measured.identity_bytes())
    );
    assert_eq!(clip.score(), Score::default());
    let mut restored = saved
        .plan
        .exercise_with_virtual_skill(&song, range, &measured)
        .unwrap();
    assert_eq!(restored.assigned(), clip.assigned());
    assert_eq!(
        restored.virtual_skill_identity(),
        clip.virtual_skill_identity()
    );
    restored.restart(70).unwrap();
    assert_eq!(
        restored.virtual_skill_identity(),
        Some(measured.identity_bytes())
    );
    assert_eq!(session.score(), original_score);
    assert_eq!(
        session
            .review_snapshot(&song, ReviewOutcome::Completed)
            .unwrap(),
        saved
    );
}

#[test]
fn measured_exercise_refuses_faster_repeat_without_replacing_its_original_mask() {
    let song = tests::song([(0, 24), (0, 60), (120, 60), (500, 24)]);
    let measured = skill(12, 200, &[]);
    let session = Session::with_virtual_skill(&song, "expert", 50, &measured).unwrap();
    assert_eq!(session.assigned(), &[false, true, true, false]);
    let mut clip = session
        .exercise_like(&song, session.assigned(), 0..at(600), Level::Expert, 50)
        .unwrap();
    let mask = clip.assigned().to_vec();
    assert!(clip.restart(100).is_err());
    assert_eq!(clip.assigned(), mask);
    assert_eq!(clip.speed(), 50);
    assert_eq!(
        clip.virtual_skill_identity(),
        Some(measured.identity_bytes())
    );
}

#[test]
fn measured_late_fragment_uses_its_own_duration_without_moving_source_or_score_clock() {
    // A short exercise may be near the end of a long, otherwise valid source.
    // Slowing the selected range must not time-limit the preceding three hours.
    let start_ms = 3 * 3600 * 1000 + 17;
    let song = tests::song([
        (0, 24),
        (0, 60),
        (start_ms, 24),
        (start_ms, 60),
        (start_ms + 1000, 24),
        (start_ms + 1000, 62),
        (start_ms + 2000, 24),
    ]);
    let original = song.clone();
    let measured = skill(3, 200, &[]);
    let session = Session::with_virtual_skill(&song, "expert", 100, &measured).unwrap();
    let initial_mask = session.assigned().to_vec();
    let range = at(start_ms)..at(start_ms + 1100);
    for speed in [50, 70, 85, 100] {
        let mut clip = session
            .exercise_like(&song, &initial_mask, range.clone(), Level::Expert, speed)
            .expect("a 1.1-second selection fits at every supported tempo");
        assert_eq!(
            clip.assigned(),
            &[false, false, false, true, false, true, false]
        );
        assert_eq!(
            clip.virtual_skill_identity(),
            Some(measured.identity_bytes())
        );
        for (pitch, absolute_frame) in [(60, at(start_ms)), (62, at(start_ms + 1000))] {
            let frame = scaled_frame(absolute_frame - range.start, speed);
            clip.advance(frame, frame).unwrap();
            assert_eq!(
                clip.press(pitch, frame).unwrap().unwrap().grade,
                Grade::Perfect
            );
        }
        let end = scaled_frame(range.end - range.start, speed);
        clip.advance(end, end).unwrap();
        clip.finish().unwrap();
        assert_eq!(clip.score().results.hits(), 2);
        assert_eq!(clip.score().results.miss, 0);
        let snapshot = clip
            .review_snapshot(&song, ReviewOutcome::Completed)
            .unwrap();
        assert_eq!(snapshot.plan.mode, ReviewMode::Fragment);
        assert_eq!(song, original);
        assert_eq!(session.assigned(), initial_mask);
        assert_eq!(session.score(), Score::default());
    }
}

#[test]
fn actual_measured_session_scores_only_played_human_attacks_across_adaptation() {
    let song = tests::song(
        (0..8).flat_map(|j| (0..16).map(move |i| (10_000 * j + i * 100, 60 + (i % 3) as u8 * 2))),
    );
    let mut session =
        Session::with_virtual_skill(&song, "medium", 100, &skill(12, 70, &[])).unwrap();
    let identity = session.virtual_skill_identity();
    let mut inputs = 0;
    let mut changed = false;
    for phrase in 0..8 {
        let range = session.take.plan.as_ref().unwrap().parts()[phrase].clone();
        for i in range {
            let frame = session.source.frames[i];
            session.advance(frame, frame).unwrap();
            if phrase >= 2 && session.assigned()[i] {
                let pitch = song.notes[i].pitch;
                assert_eq!(
                    session.press(pitch, frame).unwrap().unwrap().grade,
                    Grade::Perfect
                );
                inputs += 1;
            }
        }
        let before = session.assigned().to_vec();
        let frame = ((session.take.section.due_us + 1) * u64::from(RATE)).div_ceil(1_000_000);
        changed |= session.advance(frame, frame).unwrap();
        let horizon = session.take.frozen_us;
        for (i, note) in song
            .notes
            .iter()
            .enumerate()
            .filter(|(_, note)| note.start_us <= horizon)
        {
            assert_eq!(
                before[i],
                session.assigned()[i],
                "already visible note {} changed",
                note.start_us
            );
        }
        assert!(session.level() <= Level::Medium);
    }
    session.finish().unwrap();
    assert!(changed);
    assert_eq!(session.score().results.hits(), inputs);
    assert_eq!(session.score().results.expected(), session.total() as u64);
    assert_eq!(session.virtual_skill_identity(), identity);
    let snapshot = session
        .review_snapshot(&song, ReviewOutcome::Completed)
        .unwrap();
    assert_eq!(snapshot.plan.mode, ReviewMode::Adaptive);
    assert!(
        snapshot
            .plan
            .phrases
            .iter()
            .all(|phrase| phrase.level <= Level::Medium)
    );
}

#[test]
fn personal_profile_and_comparable_series_survive_repeat_and_explicit_level_offer() {
    let song = tests::song((0..16).map(|i| (i * 100, 60 + (i % 3) as u8 * 2)));
    let measured = skill(12, 70, &[]);
    let mut session = Session::with_virtual_skill(&song, "medium", 100, &measured).unwrap();
    for take in 0..2 {
        for (i, note) in song.notes.iter().enumerate() {
            let frame = at(note.start_tick);
            session.advance(frame, frame).unwrap();
            if session.assigned()[i] {
                assert_eq!(
                    session.press(note.pitch, frame).unwrap().unwrap().grade,
                    Grade::Perfect
                );
            }
        }
        session.advance(at(2200), at(2200)).unwrap();
        session.finish().unwrap();
        if take == 0 {
            assert_eq!(session.offer(), None);
            session.restart(100).unwrap();
        }
    }
    assert_eq!(session.offer(), Some(Level::Hard));
    assert_eq!(
        session.ceiling(),
        Level::Medium,
        "an offer alone must not raise the cap"
    );
    session.accept_offer().unwrap();
    assert_eq!(session.ceiling(), Level::Hard);
    assert_eq!(
        session.virtual_skill_identity(),
        Some(measured.identity_bytes())
    );
    assert_eq!(session.score(), Score::default());
}
