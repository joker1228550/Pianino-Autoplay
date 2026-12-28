use super::*;
use crate::practice::session::{tests::song, virtual_skill_tests::unmeasured_virtual_c2};
use pianino_assist::{Level, fixed::Assignment, majestic::Key};

fn mapping() -> Layout {
    let scans = [
        2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 30, 31, 32, 33, 34,
        35, 36, 37, 38, 44, 45, 46, 47, 48, 49, 50,
    ];
    std::array::from_fn(|pitch| {
        Skill::virtual_fingering(pitch as u8).map(|key| Key {
            code: scans[usize::from(key.key)],
            shift: key.shift,
        })
    })
}

fn adaptive_source() -> Song {
    song((0..6).flat_map(|phrase| {
        (0..12).flat_map(move |beat| {
            let at = 1000 + phrase * 10_000 + beat * 300;
            [(at, 48), (at, 60)]
        })
    }))
}

#[test]
fn adaptive_game_preflight_freezes_all_frame_exact_variants_without_scoring() {
    let source = adaptive_source();
    for speed in [50, 70, 85, 100] {
        let session = Session::new_virtual_adaptive(&source, "medium", speed, None).unwrap();
        let owners = session.assigned().to_vec();
        let prepared = session
            .prepare_game_adaptive_virtual(
                &source,
                &mapping(),
                (-12.345, 31),
                &AtomicBool::new(false),
            )
            .unwrap();
        let adaptive = prepared.adaptive_plan().unwrap();
        assert_eq!(adaptive.phrase_count(), 6);
        assert_eq!(adaptive.checked_variants(), 30);
        assert!(prepared.matches(&session, &source, (-12.345, 31)));
        assert_eq!(prepared.assigned(), owners);
        assert!(session.events().is_empty());
        assert_eq!(session.committed_source_frame(), None);
        assert!(session.virtual_skill_identity().is_none());
        for (index, note) in adaptive.source().notes().iter().enumerate() {
            assert_eq!(
                ceil_frame(note.start_us),
                scaled_frame(session.source.frames[index], speed)
            );
            assert_eq!(
                ceil_frame(note.end_us),
                scaled_frame(session.source.ends[index], speed)
            );
        }
        for phrase in 0..6 {
            for level in Level::ALL {
                let part = adaptive.phrase(phrase, level).unwrap();
                assert_eq!(
                    part.owners(),
                    &session.take.plan.as_ref().unwrap().fixed(level)[part.range()]
                );
            }
        }
        assert!(
            session
                .prepare_game_fixed_virtual(&source, &mapping(), (0., 0), &AtomicBool::new(false))
                .is_err()
        );
        assert!(
            session
                .prepare_game_adaptive_virtual(&source, &mapping(), (0., 0), &AtomicBool::new(true))
                .is_err()
        );
    }
}

#[test]
fn adaptive_game_misses_change_only_unshown_future_phrases_and_preserve_the_ceiling() {
    let source = adaptive_source();
    let mut session = Session::new_virtual_adaptive(&source, "medium", 100, None).unwrap();
    let prepared = session
        .prepare_game_adaptive_virtual(&source, &mapping(), (0., 0), &AtomicBool::new(false))
        .unwrap();
    session
        .stage_prepared_game_timing(&prepared, &source, (0., 0))
        .unwrap();
    session.advance_game_pre_roll(-4410).unwrap();
    session.press_game_pre_roll(60, -4410).unwrap();
    let mut replacements = 0;
    for ms in (0..source.duration_us / 1000).step_by(10) {
        let before = session.assigned().to_vec();
        let frame = ms * u64::from(RATE) / 1000;
        if session.advance(frame, frame).unwrap() {
            replacements += 1;
            let frozen = session.game_frozen_until_frame();
            for (index, (old, new)) in before.iter().zip(session.assigned()).enumerate() {
                if old != new {
                    let original = session.source.mapping[index];
                    assert!(session.source.frames[original] > frozen);
                }
            }
        }
        assert!(
            session
                .game_phrase_levels()
                .unwrap()
                .iter()
                .all(|level| *level <= Level::Medium)
        );
    }
    assert!(
        replacements > 0,
        "the exercise must actually change future ownership"
    );
    assert_eq!(session.ceiling(), Level::Medium);
    assert!(session.score().results.miss > 0);
    assert!(
        !prepared.matches(&session, &source, (0., 0)),
        "a played take cannot be rearmed"
    );
}

#[test]
fn committed_clock_is_read_only_signed_and_retained_after_cancellation() {
    let (song, mut session) = unmeasured_virtual_c2();
    assert_eq!(session.committed_source_frame(), None);
    session.advance_game_pre_roll(-2_000).unwrap();
    assert_eq!(session.committed_source_frame(), Some(-2_000));
    assert_eq!(session.committed_source_frame(), Some(-2_000));
    assert!(session.events().is_empty());
    session.advance(0, 0).unwrap();
    assert_eq!(session.committed_source_frame(), Some(0));
    session.advance(100, 100).unwrap();
    assert_eq!(session.committed_source_frame(), Some(100));
    session.cancel();
    assert_eq!(session.committed_source_frame(), Some(100));
    session.restart_virtual(100, &rows(&song)).unwrap();
    assert_eq!(session.committed_source_frame(), None);
}

fn rows(song: &Song) -> Vec<Assignment> {
    song.notes
        .iter()
        .enumerate()
        .map(|(index, note)| Assignment {
            id: index as i64 + 1,
            pitch: i32::from(note.pitch),
            key: if note.pitch == 36 { 49 } else { 84 },
            modifier: 0,
            key_position: if note.pitch == 36 { 0 } else { 14 },
            start_ms: note.start_us as f64 / 1000.,
            duration_ms: (note.end_us - note.start_us) as f64 / 1000.,
            owner: i32::from(note.pitch != 36),
            auto_supported: true,
        })
        .collect()
}

fn ceil_frame(us: u64) -> u64 {
    (u128::from(us) * u128::from(RATE)).div_ceil(1_000_000) as u64
}

fn native_clock_fixture(program: u8) -> Song {
    let mut track = vec![0, 0xc0, program, 0, 255, 81, 3, 7, 161, 33, 0, 144, 36, 70];
    for _ in 0..8 {
        track.extend([100, 144, 60, 80, 20, 128, 60, 0]);
    }
    track.extend([0, 128, 36, 0, 100, 255, 47, 0]);
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x64MTrk".to_vec();
    bytes.extend((track.len() as u32).to_be_bytes());
    bytes.extend(track);
    pianino_midi::parse(&bytes).unwrap()
}

#[test]
fn adaptive_completion_frame_matches_the_exact_session_grace_at_every_speed() {
    for speed in [50, 70, 85, 100] {
        for offset in [-250., -12.345, 0., 250.] {
            for trailing_rest in [false, true] {
                let mut song = native_clock_fixture(0);
                if !trailing_rest {
                    song.duration_ticks =
                        song.notes.iter().map(|note| note.end_tick).max().unwrap();
                    song.duration_us = song.tempo_map.tick_to_us(song.duration_ticks).unwrap();
                }
                let mut session =
                    Session::new_virtual_adaptive(&song, "expert", speed, None).unwrap();
                let local = session.take.plan.as_ref().unwrap();
                let last = local.parts().last().unwrap().clone();
                let due = local.notes()[last]
                    .iter()
                    .map(|note| note.end_us)
                    .max()
                    .unwrap()
                    + 380_000;
                let prepared = session
                    .prepare_game_adaptive_virtual(
                        &song,
                        &mapping(),
                        (offset, 0),
                        &AtomicBool::new(false),
                    )
                    .unwrap();
                let source = prepared.source_duration_frames();
                let frame = prepared.completion_source_frame();
                assert_eq!(
                    source,
                    scaled_frame(
                        song.tempo_map
                            .tick_to_frame(song.duration_ticks, RATE)
                            .unwrap(),
                        speed
                    )
                );
                assert!(frame <= source + u64::from(RATE));
                assert!(micros(frame) > due);
                if trailing_rest {
                    assert_eq!(frame, source);
                } else {
                    // This is an actual finish boundary check, including
                    // fractional tempo and the two distinct rounding paths.
                    assert!(frame > source);
                    assert!(micros(frame - 1) <= due);
                }
                session
                    .stage_prepared_game_timing(&prepared, &song, (offset, 0))
                    .unwrap();
                if !trailing_rest {
                    session.advance(frame - 1, frame - 1).unwrap();
                    assert!(session.finish().is_err());
                }
                session.advance(frame, frame).unwrap();
                session.finish().unwrap();
                assert_eq!(session.score().results.expected(), session.total() as u64);
                assert_eq!(session.score().results.hits(), 0);
                assert_eq!(session.score().results.wrong, 0);
                let snapshot = session
                    .review_snapshot(&song, super::super::ReviewOutcome::Completed)
                    .unwrap();
                assert_eq!(snapshot.plan.duration(), source);
                assert_eq!(snapshot.plan.offset_ms.to_bits(), offset.to_bits());
                assert_eq!(snapshot.plan.timing_identity, 0);
                snapshot.plan.validate_song(&song).unwrap();
                snapshot.validate().unwrap();
            }
        }
    }
}

#[test]
fn prepared_context_binds_channel_controls_even_when_notes_and_owners_match() {
    let original = native_clock_fixture(0);
    let changed = native_clock_fixture(1);
    let mut first = Session::new(&original, "medium", 85).unwrap();
    first.restart_virtual(85, &rows(&original)).unwrap();
    let mut second = Session::new(&changed, "medium", 85).unwrap();
    second.restart_virtual(85, &rows(&changed)).unwrap();
    assert_eq!(first.source.identity, second.source.identity);
    assert_eq!(first.assigned(), second.assigned());
    assert_ne!(first.source.tempo, second.source.tempo);
    let prepared = first
        .prepare_game_fixed_virtual(&original, &mapping(), (0., 0), &AtomicBool::new(false))
        .unwrap();
    assert!(prepared.matches(&first, &original, (0., 0)));
    assert!(!prepared.matches(&second, &changed, (0., 0)));
}

#[test]
fn fixed_c2_assignment_is_exported_without_replanning_or_scoring() {
    let (song, original) = unmeasured_virtual_c2();
    let before_mask = original.assigned().to_vec();
    let before_score = original.score();
    let before_events = original.events().to_vec();
    // Replanning this existing Virtual take as a fresh local Studio plan
    // loses its bass owner. The bridge must never take that route.
    let replanned = original.source.plan(Level::Medium, 100).unwrap();
    assert_ne!(replanned.owners()[0], Owner::Human);
    let prepared = original
        .prepare_game_fixed_virtual(&song, &mapping(), (-12.345, 9), &AtomicBool::new(false))
        .unwrap();
    assert_eq!(prepared.plan().part().owners()[0], Owner::Human);
    assert_eq!(prepared.plan().part().report().human, 1);
    assert_eq!(prepared.plan().part().report().program, 8);
    assert!(
        prepared
            .plan()
            .part()
            .edges()
            .iter()
            .all(|e| e.note_id != Some(0))
    );
    assert_eq!(prepared.assigned(), before_mask);
    assert_eq!(prepared.timing(), (-12.345, 9));
    assert_eq!(prepared.plan().source().speed_percent(), Some(100));
    assert!(prepared.plan().source().skill_identity().is_none());
    assert!(prepared.matches(&original, &song, (-12.345, 9)));
    assert!(!prepared.matches(&original, &song, (-12.345, 10)));
    assert_eq!(original.assigned(), before_mask);
    assert_eq!(original.score(), before_score);
    assert_eq!(original.events(), before_events);
    assert!(original.applied_timing().is_none());
}

#[test]
fn fractional_tempo_all_speeds_keep_exact_note_frames_and_full_rest_tail() {
    // PPQ=100, tempo=500001: tick conversion has a fractional microsecond
    // boundary. Nine original technical notes include a trailing end marker.
    let song = native_clock_fixture(0);
    for speed in [50, 70, 85, 100] {
        let mut session = Session::new(&song, "medium", speed).unwrap();
        session.restart_virtual(speed, &rows(&song)).unwrap();
        let prepared = session
            .prepare_game_fixed_virtual(&song, &mapping(), (0., 0), &AtomicBool::new(false))
            .unwrap();
        let source = prepared.plan().source();
        assert_eq!(source.speed_percent(), Some(u16::from(speed)));
        for (index, note) in source.notes().iter().enumerate() {
            assert_eq!(
                ceil_frame(note.start_us),
                scaled_frame(session.source.frames[index], speed)
            );
            assert_eq!(
                ceil_frame(note.end_us),
                scaled_frame(session.source.ends[index], speed)
            );
            assert_eq!(note.id, session.source.attacks[index].id);
        }
        let whole = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, RATE)
            .unwrap();
        assert_eq!(
            prepared.source_duration_frames(),
            scaled_frame(whole, speed)
        );
        assert_eq!(
            prepared.completion_source_frame(),
            prepared.source_duration_frames()
        );
        assert!(
            prepared.source_duration_frames() > ceil_frame(source.notes().last().unwrap().end_us)
        );
        assert!(session.applied_timing().is_none());
    }
}

#[test]
fn folded_unisons_keep_the_longest_representative_and_original_mask() {
    let mut song = song(
        [(0, 36), (0, 36)]
            .into_iter()
            .chain((0..8).map(|i| (500 + i * 600, 60))),
    );
    song.notes[1].end_tick = 4800;
    song.notes[1].end_us = 4_800_000;
    let mut session = Session::new(&song, "medium", 100).unwrap();
    session.restart_virtual(100, &rows(&song)).unwrap();
    let prepared = session
        .prepare_game_fixed_virtual(&song, &mapping(), (0., 0), &AtomicBool::new(false))
        .unwrap();
    assert_eq!(prepared.assigned().len(), 10);
    assert_eq!(prepared.plan().source().notes().len(), 9);
    assert_eq!(prepared.plan().source().notes()[0].id, 1);
    assert_eq!(prepared.plan().source().notes()[0].end_us, 4_800_000);
    assert_eq!(&prepared.assigned()[..2], &[true, true]);
    assert!(
        prepared
            .plan()
            .part()
            .edges()
            .iter()
            .all(|edge| edge.note_id != Some(0) && edge.note_id != Some(1))
    );
    session.take.assigned[0] = false;
    assert!(!prepared.matches(&session, &song, (0., 0)));
    assert!(
        session
            .prepare_game_fixed_virtual(&song, &mapping(), (0., 0), &AtomicBool::new(false))
            .is_err()
    );
}

#[test]
fn measured_identity_and_fractional_offset_come_from_the_owned_session() {
    let (song, _) = unmeasured_virtual_c2();
    let offset = 1.234567890123;
    let profile = Skill::decode(format!(r#"{{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-27T00:00:00.0000000Z","NotesPerSecond":3,"RepeatGapMs":200,"MaxTravel":8,"ChordKeys":1,"TimingOffsetMs":{offset},"TimingSpreadMs":10,"Correct":72,"Total":72,"Wrong":0,"VerifiedChords":[]}}"#).as_bytes()).unwrap();
    let mut session = Session::with_virtual_skill(&song, "medium", 85, &profile).unwrap();
    session.restart_virtual(85, &rows(&song)).unwrap();
    let prepared = session
        .prepare_game_fixed_virtual(&song, &mapping(), (offset, 0), &AtomicBool::new(false))
        .unwrap();
    assert_eq!(prepared.timing().0.to_bits(), offset.to_bits());
    assert_eq!(
        prepared.plan().source().skill_identity(),
        Some(profile.identity_bytes().as_slice())
    );
    assert_eq!(prepared.plan().source().speed_percent(), Some(85));
    for bad in [(1.235, 0), (offset, 1), (f64::NAN, 0), (251., 0)] {
        assert!(
            session
                .prepare_game_fixed_virtual(&song, &mapping(), bad, &AtomicBool::new(false))
                .is_err()
        );
    }
    assert!(prepared.matches(&session, &song, (offset, 0)));
    session.stage_timing(12, 8).unwrap();
    assert!(!prepared.matches(&session, &song, (offset, 0)));
}

#[test]
fn stale_song_started_take_other_modes_and_cancel_refuse_without_mutation() {
    let (song, mut session) = unmeasured_virtual_c2();
    let prepared = session
        .prepare_game_fixed_virtual(&song, &mapping(), (0., 0), &AtomicBool::new(false))
        .unwrap();
    let mask = session.assigned().to_vec();
    let mut wrong_song = song.clone();
    wrong_song.notes[1].velocity ^= 1;
    assert!(!prepared.matches(&session, &wrong_song, (0., 0)));
    assert!(
        session
            .prepare_game_fixed_virtual(&wrong_song, &mapping(), (0., 0), &AtomicBool::new(false))
            .is_err()
    );
    assert!(
        session
            .prepare_game_fixed_virtual(&song, &mapping(), (0., 0), &AtomicBool::new(true))
            .is_err()
    );
    let mut wrong_mapping = mapping();
    wrong_mapping[36].as_mut().unwrap().code = 3;
    assert!(
        session
            .prepare_game_fixed_virtual(&song, &wrong_mapping, (0., 0), &AtomicBool::new(false))
            .is_err()
    );
    let adaptive = Session::new(&song, "medium", 100).unwrap();
    assert!(
        adaptive
            .prepare_game_fixed_virtual(&song, &mapping(), (0., 0), &AtomicBool::new(false))
            .is_err()
    );
    let mut studio = Session::new(&song, "medium", 100).unwrap();
    studio.restart_fixed(100).unwrap();
    assert!(
        studio
            .prepare_game_fixed_virtual(&song, &mapping(), (0., 0), &AtomicBool::new(false))
            .is_err()
    );
    let clip = session
        .exercise_like(&song, &mask, 0..4 * u64::from(RATE), Level::Medium, 100)
        .unwrap();
    assert!(
        clip.prepare_game_fixed_virtual(&song, &mapping(), (0., 0), &AtomicBool::new(false))
            .is_err()
    );
    assert_eq!(session.assigned(), mask);
    assert_eq!(session.score(), Default::default());
    assert!(session.events().is_empty());
    session.advance(0, 0).unwrap();
    assert!(!prepared.matches(&session, &song, (0., 0)));
    assert!(
        session
            .prepare_game_fixed_virtual(&song, &mapping(), (0., 0), &AtomicBool::new(false))
            .is_err()
    );
    session.cancel();
    assert!(
        session
            .prepare_game_fixed_virtual(&song, &mapping(), (0., 0), &AtomicBool::new(false))
            .is_err()
    );
}
