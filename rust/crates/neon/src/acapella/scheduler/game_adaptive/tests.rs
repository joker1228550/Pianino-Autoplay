use super::*;
use crate::keys::Mapping;
use pianino_preview::practice::Session;

// Original technical fixture: two groups of repeated bass/treble pairs and
// an optional isolated final Shift note. No song or external MIDI is used.
fn fixture(terminal_shift: bool, trailing_rest_ms: u64) -> pianino_midi::Song {
    let mut song =
        pianino_midi::parse(b"MThd\0\0\0\x06\0\0\0\x01\x01\xf4MTrk\0\0\0\x04\0\xff\x2f\0").unwrap();
    let mut notes: Vec<_> = (0..2u64)
        .flat_map(|phrase| {
            (0..8u64).flat_map(move |beat| {
                let at = 1000 + phrase * 10_000 + beat * 500;
                [(at, 48, 50), (at, 60, 100)]
            })
        })
        .collect();
    if terminal_shift {
        notes.push((15_000, 37, 100));
    }
    for (start, pitch, duration) in notes {
        let index = song.notes.len() as u32;
        song.notes.push(pianino_midi::Note {
            pitch,
            velocity: 80,
            release_velocity: 0,
            attack_order: index,
            attack_event_order: index * 2,
            release_order: index,
            release_event_order: index * 2 + 1,
            channel: 0,
            track: 0,
            port: 0,
            start_tick: start,
            end_tick: start + duration,
            start_us: start * 1000,
            end_us: (start + duration) * 1000,
        });
        song.duration_ticks = song.duration_ticks.max(start + duration);
    }
    song.duration_ticks += trailing_rest_ms;
    song.duration_us = song.duration_ticks * 1000;
    song
}

fn prepare(song: &pianino_midi::Song, ceiling: Level) -> (Session, PreparedGameAdaptive) {
    let session = Session::adaptive_virtual(song, ceiling, None).unwrap();
    let prepared = session
        .prepare_game_adaptive_virtual(
            song,
            &Mapping::Virtual.preparation(),
            (0., 0),
            0,
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!(prepared.plan().phrase_count(), 2);
    (session, prepared)
}

fn expected(prepared: &PreparedGameAdaptive, levels: &[Level], origin_ms: u16) -> Vec<TimedEdge> {
    levels
        .iter()
        .enumerate()
        .flat_map(|(phrase, &level)| prepared.plan().phrase(phrase, level).unwrap().edges())
        .map(|edge| TimedEdge {
            frame: frames_ceil(u64::try_from(edge.at_us + i64::from(origin_ms) * 1000).unwrap())
                .unwrap(),
            code: edge.code,
            down: edge.down,
        })
        .collect()
}

#[test]
fn all_twenty_five_combinations_keep_exact_variants_full_source_end_and_one_clock() {
    let song = fixture(false, 731);
    let (session, prepared) = prepare(&song, Level::Expert);
    let original_notes = prepared.plan().source().notes().to_vec();
    let original_mask = session.assigned().to_vec();
    let original_score = session.score();
    let mut timeline = None;
    let mut counts = Vec::new();
    for first in Level::ALL {
        for second in Level::ALL {
            let levels = [first, second];
            let plan = KeyPlan::prepare_adaptive_game_session(
                &prepared,
                &levels,
                7,
                &AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(plan.events(), expected(&prepared, &levels, 7));
            assert_eq!(plan.timing.hold_ms, 15);
            assert_eq!(plan.timing.key_gap_ms, 12);
            assert_eq!(plan.timing.modifier_lead_ms, 8);
            assert_eq!(plan.timeline().midi_start(), frames_ceil(7000).unwrap());
            assert_eq!(
                plan.timeline().midi_frames(),
                song.tempo_map
                    .tick_to_frame(song.duration_ticks, RATE)
                    .unwrap()
            );
            assert_eq!(plan.timeline().vocal_frames(), 0);
            assert_eq!(
                plan.timeline().duration(),
                plan.timeline().midi_start() + prepared.source_duration_frames()
            );
            if let Some(previous) = timeline {
                assert_eq!(plan.timeline(), previous);
            }
            timeline = Some(plan.timeline());
            counts.push(plan.events().len());
        }
    }
    assert_ne!(
        counts[0], counts[24],
        "fixture must exercise distinct suffixes"
    );
    assert_eq!(prepared.plan().source().notes(), original_notes);
    assert_eq!(session.assigned(), original_mask);
    assert_eq!(session.score(), original_score);
    assert!(session.events().is_empty());
    assert!(session.applied_timing().is_none());
    assert!(prepared.matches(&session, &song, (0., 0)));
}

#[test]
fn union_shift_tail_rounds_after_origin_once_and_survives_future_replacement() {
    let song = fixture(true, 0);
    let (_, prepared) = prepare(&song, Level::Expert);
    let mut levels = [Level::Expert; 2];
    let initial =
        KeyPlan::prepare_adaptive_game_session(&prepared, &levels, 1, &AtomicBool::new(false))
            .unwrap();
    let timeline = initial.timeline();
    let last_us = u64::try_from(prepared.max_program_edge_us()).unwrap();
    assert_eq!(
        timeline.duration(),
        frames_ceil(last_us + 1000).unwrap() + 1
    );
    assert_ne!(
        timeline.duration(),
        frames_ceil(last_us).unwrap() + timeline.midi_start() + 1,
        "adding two separately rounded frame offsets would lengthen the tail"
    );
    let source_end = timeline.midi_start() + prepared.source_duration_frames();
    assert_eq!(timeline.midi_position(source_end), None);
    assert!(timeline.duration() > source_end);
    let mut driver = initial.driver(12).unwrap();
    levels[1] = Level::Beginner;
    let candidate =
        KeyPlan::prepare_adaptive_game_session(&prepared, &levels, 1, &AtomicBool::new(false))
            .unwrap();
    assert_eq!(candidate.timeline(), timeline);
    driver
        .replace_future(candidate, frames_ceil(10_000_000).unwrap())
        .unwrap();
    let events = expected(&prepared, &levels, 1);
    assert_eq!(driver.plan.events(), events);
    let last = events.last().unwrap();
    assert_eq!((last.code, last.down), (SHIFT, false));
    assert_eq!(last.frame + 1, timeline.duration());
    let mut sent = Vec::new();
    for event in &events {
        driver
            .advance(
                event.frame,
                || event.frame * 1000 / u64::from(RATE),
                |key, edge| {
                    sent.push((key.0 as u8, edge == Edge::Down));
                    Ok(())
                },
            )
            .unwrap();
    }
    driver
        .advance(
            timeline.duration(),
            || timeline.duration() * 1000 / u64::from(RATE),
            |_, _| panic!("drain must not replay a human or program attack"),
        )
        .unwrap();
    assert!(driver.finished());
    assert_eq!(
        sent,
        events
            .iter()
            .map(|edge| (edge.code, edge.down))
            .collect::<Vec<_>>()
    );
}

#[test]
fn wrong_phrase_count_above_ceiling_and_cancel_refuse_without_mutating_preparation() {
    let song = fixture(false, 731);
    let (session, prepared) = prepare(&song, Level::Medium);
    let levels = [Level::Medium; 2];
    let before = expected(&prepared, &levels, 7);
    for invalid in [
        vec![],
        vec![Level::Medium],
        vec![Level::Medium; 3],
        vec![Level::Expert; 2],
    ] {
        assert!(
            KeyPlan::prepare_adaptive_game_session(
                &prepared,
                &invalid,
                7,
                &AtomicBool::new(false),
            )
            .is_err()
        );
    }
    assert!(
        KeyPlan::prepare_adaptive_game_session(&prepared, &levels, 7, &AtomicBool::new(true))
            .is_err()
    );
    assert_eq!(expected(&prepared, &levels, 7), before);
    assert!(prepared.matches(&session, &song, (0., 0)));
    assert!(session.events().is_empty());
    assert!(
        KeyPlan::prepare_adaptive_game_session(
            &prepared,
            &[Level::Beginner, Level::Easy],
            7,
            &AtomicBool::new(false),
        )
        .is_ok()
    );
}
