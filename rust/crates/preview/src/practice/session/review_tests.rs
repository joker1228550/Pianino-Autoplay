use super::{tests::song, *};
use pianino_assist::Results;
use std::fmt::Write;

fn frame(ms: u64) -> u64 {
    ms * u64::from(RATE) / 1000
}

fn four_bars() -> Song {
    let mut s = song((0..8u64).flat_map(|i| {
        let ms = 500 + 1000 * i;
        [(ms, 36), (ms, 60 + i as u8)]
    }));
    // A real FF 58 event: four quarter notes per bar, PPQN 500.
    s.tempo_map = pianino_midi::parse(
        b"MThd\0\0\0\x06\0\0\0\x01\x01\xf4MTrk\0\0\0\x0c\0\xff\x58\x04\x04\x02\x18\x08\0\xff\x2f\0",
    )
    .unwrap()
    .tempo_map;
    s.duration_ticks = 8000;
    s.duration_us = 8_000_000;
    assert_eq!(
        s.bar_boundaries(RATE).unwrap(),
        [0, frame(2000), frame(4000), frame(6000), frame(8000)]
    );
    s
}

fn play(t: &mut Session, at: u64, pitch: u8) {
    t.advance(at, at + 2048).unwrap();
    t.press(pitch, at).unwrap().unwrap();
}

fn close(t: &mut Session) {
    let end = scaled_frame(frame(8000), t.speed()) + crate::RELEASE;
    t.advance(end, end).unwrap();
    t.finish().unwrap();
}

#[test]
fn t27_review() {
    let s = four_bars();
    let mut t = Session::new(&s, "easy", 100).unwrap();
    assert_eq!(t.total(), 8);
    play(&mut t, frame(440), 60);
    t.set_paused(true);
    assert!(!t.advance(frame(8500), frame(8800)).unwrap());
    assert_eq!(t.press(61, frame(8500)).unwrap(), None);
    assert_eq!(t.events().len(), 1);
    t.set_paused(false);
    assert_eq!(t.press(36, frame(440)).unwrap(), None);
    for (ms, pitch) in [
        (1500, 61),
        (2600, 62),
        (4500, 64),
        (4900, 69),
        (5500, 65),
        (6500, 66),
        (7500, 67),
    ] {
        play(&mut t, frame(ms), pitch);
    }
    assert!(t.review(&s).is_empty());
    close(&mut t);
    assert_eq!(t.score().results, Results::new(5, 1, 1, 1, 1));
    let events = t.events();
    assert_eq!(events.len(), 9);
    for (i, e) in events.iter().enumerate() {
        assert_eq!(e.id, i as u64 + 1);
        assert_ne!(e.actual_pitch, Some(36));
        assert_ne!(e.expected_pitch, Some(36));
    }
    assert_eq!(events[0].error_ms, Some(-60.0));
    assert_eq!(events[2].error_ms, Some(100.0));
    assert_eq!(
        events[3],
        ReviewEvent {
            id: 4,
            attack_id: Some(7),
            expected_frame: Some(frame(3500)),
            actual_frame: None,
            expected_pitch: Some(63),
            actual_pitch: None,
            grade: Grade::Miss,
            error_ms: None
        }
    );
    assert_eq!(
        events[5],
        ReviewEvent {
            id: 6,
            attack_id: None,
            expected_frame: None,
            actual_frame: Some(frame(4900)),
            expected_pitch: None,
            actual_pitch: Some(69),
            grade: Grade::Wrong,
            error_ms: None
        }
    );
    let report = t.review(&s);
    assert_eq!(
        report.iter().map(|p| p.bar.unwrap()).collect::<Vec<_>>(),
        [2, 3, 1]
    );
    assert_eq!(report[0].results, Results::new(0, 0, 1, 1, 0));
    assert_eq!(report[1].results, Results::new(2, 0, 0, 0, 1));
    assert_eq!(report[2].results, Results::new(1, 1, 0, 0, 0));
    assert_eq!((report[0].start, report[0].end), (frame(2000), frame(4000)));

    let mut other = s.clone();
    other.notes[1].pitch += 1;
    assert!(t.review(&other).is_empty());
    let clip = report[0].start..report[0].end;
    let mut retry = Session::exercise(&s, t.assigned(), clip, Level::Easy, 70).unwrap();
    assert_eq!(retry.total(), 2);
    play(&mut retry, scaled_frame(frame(500), 70), 62);
    play(&mut retry, scaled_frame(frame(1500), 70), 63);
    retry
        .advance(scaled_frame(frame(2000), 70), u64::MAX)
        .unwrap();
    retry.finish().unwrap();
    assert_eq!(retry.score().results.perfect, 2);
    assert_eq!(retry.events()[0].attack_id, Some(5));
    assert!(retry.review(&s).is_empty());
    for _ in 0..50 {
        assert_eq!(t.review(&s), report);
    }

    if let Some(path) = std::env::var_os("PIANINO_REVIEW_REPORT") {
        let mut data = String::from(
            "id,attack_id,meter_bar,review_rank,expected_pitch,actual_pitch,expected_frame_44100,actual_frame_44100,delta_ms,grade,bar_miss,bar_wrong,bar_expected,bar_great_good\n",
        );
        for e in events {
            let pos = e.expected_frame.or(e.actual_frame).unwrap();
            let bar = s.bar_at_frame(pos, RATE, 100).unwrap().number as usize;
            let rank = report
                .iter()
                .position(|p| p.bar == Some(bar))
                .map(|i| i + 1);
            let mut score = Score::default();
            for other in events {
                let f = other.expected_frame.or(other.actual_frame).unwrap();
                if s.bar_at_frame(f, RATE, 100).unwrap().number as usize == bar {
                    score.apply(other.grade).unwrap();
                }
            }
            let r = score.results;
            if let Some(i) = rank {
                assert_eq!(r, report[i - 1].results);
            }
            writeln!(
                data,
                "{},{},{},{},{},{},{},{},{},{:?},{},{},{},{}",
                e.id,
                e.attack_id.map(|v| v.to_string()).unwrap_or_default(),
                bar,
                rank.map(|v| v.to_string()).unwrap_or_default(),
                e.expected_pitch.map(|v| v.to_string()).unwrap_or_default(),
                e.actual_pitch.map(|v| v.to_string()).unwrap_or_default(),
                e.expected_frame.map(|v| v.to_string()).unwrap_or_default(),
                e.actual_frame.map(|v| v.to_string()).unwrap_or_default(),
                e.error_ms.map(|v| format!("{v:+.3}")).unwrap_or_default(),
                e.grade,
                r.miss,
                r.wrong,
                r.expected(),
                r.great + r.good
            )
            .unwrap();
        }
        std::fs::write(path, data).unwrap();
    }
}

#[test]
fn t27_ties_omit_silent_and_perfect_bars_and_preserve_score_order() {
    let s = four_bars();
    let mut t = Session::new(&s, "easy", 85).unwrap();
    for i in 0..4 {
        let onset = scaled_frame(frame(500 + 2000 * i), 85);
        play(
            &mut t,
            onset + frame(if i % 2 == 0 { 0 } else { 50 }),
            60 + 2 * i as u8,
        );
    }
    close(&mut t);
    let report = t.review(&s);
    // All four bars contain 1 Miss in 2. Bars 2 and 4 each have one
    // additional imperfect hit; all remaining ties use the original order.
    assert_eq!(
        report.iter().map(|p| p.bar.unwrap()).collect::<Vec<_>>(),
        [2, 4, 1]
    );
    t.restart(100).unwrap();
    assert!(t.events().is_empty());
    for i in 0..8 {
        play(&mut t, frame(500 + 1000 * i), 60 + i as u8);
    }
    close(&mut t);
    assert!(t.review(&s).is_empty());
    t.restart(100).unwrap();
    play(&mut t, frame(440), 60);
    t.cancel();
    assert!(t.events().is_empty() && t.review(&s).is_empty());
}

#[test]
fn cooperative_top_three_matches_complete_window_ranking_and_event_order() {
    let boundaries: Vec<_> = (0..=17).map(|i| i * 1000).collect();
    let position = |event: &ReviewEvent| event.expected_frame.or(event.actual_frame).unwrap();
    for speed in [50, 70, 85, 100] {
        let mut events = Vec::new();
        // Repeated ratios, imperfect-hit ties, a perfect-only window, an
        // empty window and a release-tail extra all use the complete result.
        for window in 0..16 {
            for index in 0..12 {
                let grade = if window == 15 {
                    Grade::Perfect
                } else {
                    [
                        Grade::Perfect,
                        Grade::Great,
                        Grade::Good,
                        Grade::Miss,
                        Grade::Wrong,
                    ][(index + window % 3) % 5]
                };
                let at = scaled_frame(window as u64 * 1000 + (11 - index) as u64 * 50, speed);
                let wrong = grade == Grade::Wrong;
                let miss = grade == Grade::Miss;
                let id = events.len() as u64 + 1;
                events.push(ReviewEvent {
                    id,
                    attack_id: (!wrong).then_some(id),
                    expected_frame: (!wrong).then_some(at),
                    actual_frame: (!miss).then_some(at),
                    expected_pitch: (!wrong).then_some(60),
                    actual_pitch: (!miss).then_some(60),
                    error_ms: (!wrong && !miss).then_some(0.),
                    grade,
                });
            }
        }
        events.push(ReviewEvent {
            id: events.len() as u64 + 1,
            attack_id: None,
            expected_frame: None,
            actual_frame: Some(scaled_frame(18_000, speed)),
            expected_pitch: None,
            actual_pitch: Some(72),
            error_ms: None,
            grade: Grade::Wrong,
        });
        for metered in [false, true] {
            let mut expected = Vec::new();
            for (index, pair) in boundaries.windows(2).enumerate() {
                let mut selected: Vec<_> = events
                    .iter()
                    .filter(|event| {
                        let bucket = boundaries
                            .windows(2)
                            .position(|window| position(event) < scaled_frame(window[1], speed))
                            .unwrap_or(boundaries.len() - 2);
                        bucket == index
                    })
                    .copied()
                    .collect();
                let mut score = Score::default();
                for event in &selected {
                    score.apply(event.grade).unwrap();
                }
                let results = score.results;
                if results.miss + results.wrong + results.great + results.good == 0 {
                    continue;
                }
                selected.sort_unstable_by_key(|event| (position(event), event.id));
                expected.push(Problem {
                    bar: metered.then_some(index + 1),
                    start: pair[0],
                    end: pair[1],
                    results,
                    events: selected,
                });
            }
            let errors = |r: Results| u128::from(r.miss) + u128::from(r.wrong);
            let total = |r: Results| u128::from(r.expected()) + u128::from(r.wrong);
            let timing = |r: Results| u64::from(r.great) + u64::from(r.good);
            expected.sort_unstable_by(|a, b| {
                (errors(b.results) * total(a.results))
                    .cmp(&(errors(a.results) * total(b.results)))
                    .then_with(|| timing(b.results).cmp(&timing(a.results)))
                    .then_with(|| a.start.cmp(&b.start))
            });
            expected.truncate(3);
            assert_eq!(
                review::ranked_cancellable(&events, speed, &boundaries, metered, &|| false)
                    .unwrap(),
                expected,
            );
        }
    }
}

#[test]
fn t27_crossing_a_measure_line_and_unmetered_time_windows() {
    let mut s = four_bars();
    // Move the second measure's first attack exactly onto the bar line.
    for n in &mut s.notes[4..6] {
        n.start_tick = 2000;
        n.start_us = 2_000_000;
    }
    for speed in [50, 70, 85, 100] {
        let mut t = Session::new(&s, "expert", speed).unwrap();
        let start = scaled_frame(frame(2000), speed);
        play(&mut t, start - frame(70), 62);
        play(&mut t, start, 72);
        // Play the last measure accurately so the second remains in the top three.
        play(&mut t, scaled_frame(frame(6500), speed), 66);
        play(&mut t, scaled_frame(frame(7500), speed), 67);
        close(&mut t);
        let report = t.review(&s);
        let part = report.iter().find(|p| p.bar == Some(2)).unwrap();
        assert_eq!(part.start, frame(2000));
        assert_eq!(part.results, Results::new(0, 1, 0, 1, 1));
    }
    let s = song([(0, 36), (100, 60), (5100, 62)]);
    let mut t = Session::new(&s, "easy", 100).unwrap();
    play(&mut t, frame(100), 60);
    close(&mut t);
    let p = t.review(&s);
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].bar, None);
    assert_eq!((p[0].start, p[0].end), (frame(4000), frame(5200)));
}

#[test]
fn t26_fixed_clip_is_half_open_and_finishes_without_a_tail() {
    let mut s = song([(1700, 57), (2000, 60), (3000, 65), (3980, 62), (4000, 60)]);
    s.notes[0].end_tick = 2200;
    s.notes[0].end_us = 2_200_000;
    let mut t =
        Session::exercise(&s, &[true; 5], frame(2000)..frame(4000), Level::Easy, 50).unwrap();
    assert_eq!(t.assigned(), [false, true, true, true, false]);
    assert_eq!(t.total(), 3);
    for i in 0..20 {
        let speed = [50, 70, 85, 100][i / 5];
        t.restart(speed).unwrap();
        assert_eq!(t.assigned(), [false, true, true, true, false]);
        play(&mut t, 0, 60);
        t.set_paused(true);
        assert!(t.finish().is_err());
        t.set_paused(false);
        play(&mut t, scaled_frame(frame(1000), speed), 65);
        if i != 19 {
            play(&mut t, scaled_frame(frame(1980), speed), 62);
        }
        let end = scaled_frame(frame(2000), speed);
        assert!(!t.advance(end, end).unwrap());
        assert_eq!(t.press(60, end).unwrap(), None);
        t.finish().unwrap();
        assert_eq!(t.events().len(), 3);
        assert_eq!(t.events()[0].expected_frame, Some(0));
        assert_eq!(
            t.events()[2].expected_frame,
            Some(scaled_frame(frame(1980), speed))
        );
        assert_eq!(t.score().results.miss, u32::from(i == 19));
        assert_eq!(t.offer(), None);
    }
}

#[test]
fn t26_fixed_mask_preflight_checks_actual_capacity_and_unisons() {
    let ok = |notes: &[(u64, u8)], speed| {
        let s = song(notes.iter().copied());
        Session::exercise(
            &s,
            &vec![true; notes.len()],
            0..frame(s.duration_ticks),
            Level::Beginner,
            speed,
        )
        .is_ok()
    };
    assert!(ok(&[(0, 60), (140, 60)], 100));
    assert!(!ok(&[(0, 60), (139, 60)], 100));
    assert!(!ok(&[(0, 47)], 100));
    assert!(!ok(&[(0, 85)], 100));
    assert!(!ok(&[(0, 60), (50, 62)], 50));
    assert!(!ok(&[(0, 48), (110, 84)], 100));
    assert!(ok(&[(0, 48), (110, 84)], 70));
    let dense = [
        (0, 60),
        (190, 62),
        (380, 64),
        (570, 65),
        (760, 68),
        (950, 70),
    ];
    assert!(!ok(&dense, 100));
    assert!(ok(&dense, 85));
    let s = song([(0, 60), (0, 60)]);
    let mut t = Session::exercise(&s, &[false, true], 0..frame(100), Level::Easy, 100).unwrap();
    assert_eq!(t.assigned(), [true, true]);
    assert_eq!(t.total(), 1);
    play(&mut t, 0, 60);
    t.advance(frame(100), frame(100)).unwrap();
    t.finish().unwrap();
    assert_eq!(t.score().results.perfect, 1);
}

#[test]
fn t26_original_etude_mask_is_playable_at_the_same_speed() {
    let s = pianino_midi::parse(include_bytes!("../../../../../fixtures/neon-etude.mid")).unwrap();
    for level in ["beginner", "easy", "medium", "hard", "expert"] {
        for speed in [50, 70, 85, 100] {
            let t = Session::new(&s, level, speed).unwrap();
            let end = s.tempo_map.tick_to_frame(s.duration_ticks, RATE).unwrap();
            let f = Session::exercise(&s, t.assigned(), 0..end, t.level(), speed).unwrap();
            assert_eq!(t.total(), f.total());
            assert_eq!(t.assigned(), f.assigned());
        }
    }
}

#[test]
fn t26_exact_density_boundary_survives_partial_frame_rounding() {
    // 1,012 ms = 44,629.2 frames. Dropping that fractional frame in the
    // renderer must not make an already accepted score look too fast.
    let s = song([
        (0, 36),
        (0, 60),
        (190, 61),
        (380, 62),
        (570, 63),
        (760, 64),
        (1012, 65),
    ]);
    let full = Session::new(&s, "expert", 100).unwrap();
    assert_eq!(full.total(), 6);
    let clip = Session::exercise(
        &s,
        full.assigned(),
        0..frame(s.duration_ticks),
        full.ceiling(),
        100,
    )
    .unwrap();
    assert_eq!(clip.total(), 6);
}

#[test]
fn bounded_review_refuses_incomplete_archive_but_preserves_score_and_latest_hit() {
    let song = four_bars();
    let mut limited = Session::new(&song, "easy", 100).unwrap();
    let mut reference = Session::new(&song, "easy", 100).unwrap();
    limited.take.journal = Journal::with_limit(2, 2);
    for session in [&mut limited, &mut reference] {
        play(session, 0, 69);
        play(session, 0, 69);
    }
    assert_eq!(limited.events(), reference.events());
    assert_eq!(limited.events().len(), 2);
    assert!(limited.take.journal.complete());
    for session in [&mut limited, &mut reference] {
        play(session, frame(500), 60);
    }
    assert!(!limited.take.journal.complete());
    assert!(limited.events().is_empty());
    assert_eq!(limited.last_review_event(), reference.last_review_event());
    assert_eq!(limited.score(), reference.score());
    assert_eq!(limited.last_review_event().unwrap().grade, Grade::Perfect);
    assert!(
        limited
            .review_snapshot(&song, ReviewOutcome::Interrupted)
            .is_err()
    );
    close(&mut limited);
    close(&mut reference);
    assert_eq!(limited.score(), reference.score());
    assert_eq!(limited.last_review_event(), reference.last_review_event());
    assert!(limited.review(&song).is_empty());
    assert!(
        limited
            .review_snapshot(&song, ReviewOutcome::Completed)
            .is_err()
    );
    assert!(
        reference
            .review_snapshot(&song, ReviewOutcome::Completed)
            .is_ok()
    );
    limited.restart(100).unwrap();
    assert!(limited.take.journal.complete());
    assert!(limited.events().is_empty());
    assert!(limited.last_review_event().is_none());
    assert_eq!(limited.score(), Score::default());
    play(&mut limited, frame(500), 60);
    assert_eq!(limited.events()[0].id, 1);
}
