//! Completed fixed-mask exercises use actual Rhythm input, never supplied grades.
use super::*;

fn end(song: &Song) -> u64 {
    song.tempo_map
        .tick_to_frame(song.duration_ticks, RATE)
        .unwrap()
}

fn eight() -> (Song, Session) {
    let song = tests::song(
        [(0, 36)]
            .into_iter()
            .chain((0..8).map(|i| (i * 600, 60 + i as u8))),
    );
    let parent = Session::new(&song, "easy", 70).unwrap();
    let clip = parent
        .exercise_like(
            &song,
            parent.assigned(),
            0..end(&song),
            parent.ceiling(),
            70,
        )
        .unwrap();
    assert_eq!(clip.total(), 8);
    (song, clip)
}

fn play(session: &mut Session, song: &Song, hits: usize) {
    let clip = session.source.fixed.as_ref().unwrap();
    let origin = clip.range.start;
    let terminal = clip.duration(session.speed());
    let notes = song
        .notes
        .iter()
        .zip(session.assigned())
        .filter(|(_, human)| **human)
        .take(hits)
        .map(|(note, _)| {
            let original = song.tempo_map.tick_to_frame(note.start_tick, RATE).unwrap();
            (note.pitch, scaled_frame(original - origin, session.speed()))
        })
        .collect::<Vec<_>>();
    assert_eq!(notes.len(), hits);
    for (pitch, frame) in notes {
        session.advance(frame, frame + 2048).unwrap();
        let observed = session.press(pitch, frame).unwrap().unwrap();
        assert_eq!(observed.grade, Grade::Perfect);
        assert!(observed.attack_id.is_some());
    }
    session.advance(terminal, terminal + 2048).unwrap();
    session.finish().unwrap();
    assert_eq!(session.score().results.hits(), hits as u64);
    assert_eq!(session.score().results.expected(), session.total() as u64);
    assert_eq!(session.score().results.wrong, 0);
    assert_eq!(session.events().len(), session.total());
    assert!(session.offer().is_none());
    assert!(session.offer_total().is_none());
}

#[test]
fn identical_fragment_reports_one_more_hit_and_the_same_hits_at_a_faster_speed() {
    let (song, mut clip) = eight();
    let mask = clip.assigned().to_vec();
    play(&mut clip, &song, 6);
    clip.restart(70).unwrap();
    play(&mut clip, &song, 7);
    assert_eq!(clip.message(), Some("На одну ноту больше. Уже 7 из 8"));

    let score = clip.score();
    let events = clip.events().to_vec();
    clip.finish().unwrap();
    assert_eq!(clip.score(), score);
    assert_eq!(clip.events(), events);
    assert_eq!(clip.message(), Some("На одну ноту больше. Уже 7 из 8"));
    assert!(clip.restart_with(85, |_| Err("output refused")).is_err());
    assert_eq!(clip.score(), score);
    assert_eq!(clip.events(), events);
    assert_eq!(clip.message(), Some("На одну ноту больше. Уже 7 из 8"));

    clip.restart(70).unwrap();
    play(&mut clip, &song, 8);
    let full_score = clip.score();
    // Preflight and repeated setup changes cannot consume a completed result.
    clip.restart(100).unwrap();
    clip.restart(85).unwrap();
    play(&mut clip, &song, 8);
    assert_eq!(clip.message(), Some("Те же 8 из 8 уже на скорости 85%"));
    assert_eq!(clip.assigned(), mask);
    assert_eq!(clip.score(), full_score);
}

#[test]
fn fragment_recognizes_the_actual_repeated_pair_and_verified_partial_chord() {
    let song = tests::song([(0, 60), (600, 60)]);
    let mut clip = Session::exercise(&song, &[true, true], 0..end(&song), Level::Easy, 70).unwrap();
    play(&mut clip, &song, 1);
    clip.restart(70).unwrap();
    play(&mut clip, &song, 1);
    clip.restart(70).unwrap();
    play(&mut clip, &song, 2);
    assert_eq!(clip.message(), Some("Оба повтора получились"));

    let mut clip = Session::exercise(&song, &[true, true], 0..end(&song), Level::Easy, 70).unwrap();
    for _ in 0..2 {
        play(&mut clip, &song, 0);
        assert_eq!(
            clip.message(),
            None,
            "no-hit exercises never invent a success"
        );
        clip.restart(70).unwrap();
    }
    play(&mut clip, &song, 2);
    assert_eq!(clip.message(), Some("Оба повтора получились"));

    let skill = pianino_assist::fixed::Skill::decode(
        br#"{
        "Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm",
        "TestedUtc":"2026-12-27T00:00:00.0000000Z","NotesPerSecond":12,
        "RepeatGapMs":70,"MaxTravel":60,"ChordKeys":2,
        "TimingOffsetMs":0,"TimingSpreadMs":10,"Correct":72,"Total":72,"Wrong":0,
        "VerifiedChords":["0:49,50"]
    }"#,
    )
    .unwrap();
    let song = tests::song([(0, 36), (0, 38)]);
    let mut clip = Session::exercise_with_virtual_skill(
        &song,
        &[true, true],
        0..end(&song),
        Level::Expert,
        70,
        &skill,
    )
    .unwrap();
    play(&mut clip, &song, 1);
    assert_eq!(clip.message(), Some("Аккорд — сыграно 1 из 2"));
}

#[test]
fn fragment_feedback_respects_quiet_mode_and_breaks_comparison_after_timing_change_or_stop() {
    let (song, mut clip) = eight();
    play(&mut clip, &song, 6);
    clip.restart(70).unwrap();
    clip.set_hints(false);
    play(&mut clip, &song, 7);
    assert_eq!(clip.message(), None);
    clip.set_hints(true);
    assert_eq!(clip.message(), Some("На одну ноту больше. Уже 7 из 8"));

    clip.stage_exercise_timing(0.0, 17).unwrap();
    clip.restart(70).unwrap();
    play(&mut clip, &song, 8);
    assert_eq!(clip.applied_timing(), Some((0.0, 17)));
    assert_eq!(
        clip.message(),
        None,
        "another calibration starts a new comparison"
    );
    clip.restart(85).unwrap();
    clip.advance(0, 2048).unwrap();
    clip.press(60, 0).unwrap();
    clip.cancel();
    assert_eq!(clip.message(), None);
    clip.restart(85).unwrap();
    play(&mut clip, &song, 8);
    assert_eq!(
        clip.message(),
        None,
        "Stop cannot become a comparable completion"
    );
}

#[test]
fn new_hand_or_range_starts_a_fresh_fragment_series_even_with_the_same_hit_count() {
    let song = tests::song((0..16).map(|i| (i * 600, 60 + (i % 5) as u8)));
    let even = (0..16).map(|i| i % 2 == 0).collect::<Vec<_>>();
    let odd = (0..16).map(|i| i % 2 == 1).collect::<Vec<_>>();
    let mut first = Session::exercise(&song, &even, 0..end(&song), Level::Easy, 70).unwrap();
    play(&mut first, &song, 6);
    let mut changed = first
        .exercise_like(&song, &odd, 0..end(&song), Level::Easy, 70)
        .unwrap();
    play(&mut changed, &song, 7);
    assert_eq!(
        changed.message(),
        None,
        "a different hand cannot claim one more hit"
    );

    let all = vec![true; 16];
    let boundary = song.tempo_map.tick_to_frame(4800, RATE).unwrap();
    let mut first = Session::exercise(&song, &all, 0..boundary, Level::Easy, 70).unwrap();
    play(&mut first, &song, 8);
    let mut changed = first
        .exercise_like(&song, &all, boundary..end(&song), Level::Easy, 85)
        .unwrap();
    play(&mut changed, &song, 8);
    assert_eq!(
        changed.message(),
        None,
        "a different range cannot claim the same part faster"
    );
}
