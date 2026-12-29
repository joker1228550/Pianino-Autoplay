use super::*;
use pianino_midi::Note;
use std::fmt::Write;

// 500 ticks per quarter at 120 BPM: each tick is exactly a millisecond.
pub(super) fn song(events: impl IntoIterator<Item = (u64, u8)>) -> Song {
    let mut song =
        pianino_midi::parse(b"MThd\0\0\0\x06\0\0\0\x01\x01\xf4MTrk\0\0\0\x04\0\xff\x2f\0").unwrap();
    for (ms, pitch) in events {
        song.notes.push(Note {
            pitch,
            velocity: 80,
            release_velocity: 0,
            attack_order: song.notes.len() as u32,
            attack_event_order: 2 * song.notes.len() as u32,
            release_order: 0,
            release_event_order: 2 * song.notes.len() as u32 + 1,
            channel: 0,
            track: 0,
            port: 0,
            start_tick: ms,
            end_tick: ms + 100,
            start_us: ms * 1000,
            end_us: (ms + 100) * 1000,
        });
        song.duration_ticks = ms + 100;
        song.duration_us = (ms + 100) * 1000;
    }
    song
}
fn phrases(count: u64) -> Song {
    song((0..count).flat_map(|j| (0..16).map(move |i| (10_000 * j + i * 300, 60 + (i % 5) as u8))))
}

fn at(ms: u64) -> u64 {
    ms * u64::from(RATE) / 1000
}

// Send exactly the requested number of individual human edges, without
// supplying any grades. Neither the detector nor the score sees the mask.
fn play(t: &mut Session, quotas: &[usize]) -> String {
    let mut rows = String::new();
    assert_eq!(t.take.plan.as_ref().unwrap().parts().len(), quotas.len());
    for (index, &quota) in quotas.iter().enumerate() {
        let range = t.take.plan.as_ref().unwrap().parts()[index].clone();
        assert_eq!(t.take.section.index, index);
        let start_level = t.level();
        let mut inputs = Vec::new();
        let mut backing = Vec::new();
        let mut expected = Vec::new();
        for i in range {
            let note = t.take.plan.as_ref().unwrap().notes()[i];
            if t.take.plan.as_ref().unwrap().owners()[i] == Owner::Piano {
                backing.push(note.id.to_string());
                continue;
            }
            expected.push(note.id.to_string());
            if inputs.len() < quota {
                let frame = scaled_frame(t.source.frames[i], t.speed());
                assert!(!t.advance(frame, frame + 2048).unwrap());
                let hit = t.press(note.pitch, frame).unwrap().unwrap();
                assert_eq!(hit.attack_id, Some(note.id));
                assert_eq!(hit.grade, Grade::Perfect);
                inputs.push(format!("{}@{}", note.pitch, frame));
            }
        }
        // Last frame whose *whole microseconds* still fall on or before
        // the deadline. A fractional frame may map to the same microsecond.
        let near = ((t.take.section.due_us + 1) * u64::from(RATE)).div_ceil(1_000_000) - 1;
        assert!(!t.advance(near, near + 2048).unwrap());
        assert_eq!(t.take.section.index, index);
        let results = t.take.section.rhythm.snapshot().results;
        assert_eq!(results.hits(), inputs.len() as u64);
        assert_eq!(results.expected(), expected.len() as u64);
        let frame = near + 1;
        let changed = t.advance(frame, frame + 2048).unwrap();
        if index + 1 == quotas.len() {
            t.finish().unwrap();
        }
        let decision = if changed {
            format!("new owners from {}", t.changed_from())
        } else {
            "keep".into()
        };
        writeln!(
            rows,
            "{},{},{:?},{:?},{},{},{},{},{},{:?},{},{},{:?},{}",
            index + 1,
            t.speed(),
            t.ceiling(),
            start_level,
            inputs.join(" "),
            expected.join(" "),
            backing.join(" "),
            results.hits(),
            results.expected(),
            results.strength(),
            frame,
            decision,
            t.offer(),
            t.message().unwrap_or("")
        )
        .unwrap();
    }
    assert_eq!(t.score().results.expected(), t.total() as u64);
    rows
}

#[test]
fn feedback_opt_out_keeps_real_adaptive_transitions_and_accepts_the_same_offer() {
    let song = phrases(6);
    let mut visible = Session::new(&song, "easy", 100).unwrap();
    let mut hidden = Session::new(&song, "easy", 100).unwrap();
    hidden.set_hints(false);
    for session in [&mut visible, &mut hidden] {
        play(session, &[0, 0, 4, 4, 8, 8]);
        assert_eq!(
            session.take.plan.as_ref().unwrap().levels(),
            [
                Level::Easy,
                Level::Easy,
                Level::Beginner,
                Level::Beginner,
                Level::Easy,
                Level::Easy
            ]
        );
        assert_eq!(session.offer(), Some(Level::Medium));
        assert_eq!(session.offer_total(), Some(72));
        assert_eq!(session.score().points, 3900);
    }
    assert_eq!(hidden.assigned(), visible.assigned());
    assert_eq!(hidden.score(), visible.score());
    assert_eq!(hidden.events(), visible.events());
    assert_eq!(hidden.message(), None);
    assert_eq!(visible.message(), Some("Облегчённая фраза — все 4 из 4"));
    hidden.accept_offer().unwrap();
    visible.accept_offer().unwrap();
    assert_eq!(hidden.level(), Level::Medium);
    assert_eq!(hidden.assigned(), visible.assigned());
    assert_eq!(hidden.score(), visible.score());
    assert!(!hidden.hints);
}

#[test]
fn level_offer_admission_retains_completed_take_and_comparable_series_on_refusal() {
    let song = phrases(6);
    let mut session = Session::new(&song, "easy", 100).unwrap();
    play(&mut session, &[8; 6]);
    let before = session
        .review_snapshot(&song, ReviewOutcome::Completed)
        .unwrap();
    let offered = session.offer().unwrap();
    let offered_total = session.offer_total();
    let previous = session.series.previous.as_ref().unwrap();
    let previous_owners = previous.owners.clone();
    let previous_levels = previous.levels.clone();
    let previous_sections = previous.sections.clone();
    assert_eq!(
        session.accept_offer_with(|assigned| {
            assert_ne!(assigned, before.plan.assigned());
            Err("playback refused")
        }),
        Err("playback refused")
    );
    assert_eq!(
        session
            .review_snapshot(&song, ReviewOutcome::Completed)
            .unwrap(),
        before
    );
    assert_eq!(session.offer(), Some(offered));
    assert_eq!(session.offer_total(), offered_total);
    let previous = session.series.previous.as_ref().unwrap();
    assert_eq!(previous.owners, previous_owners);
    assert_eq!(previous.levels, previous_levels);
    assert_eq!(previous.sections, previous_sections);
    session
        .accept_offer_with(|assigned| {
            assert_eq!(
                assigned.iter().filter(|&&human| human).count(),
                offered_total.unwrap()
            );
            Ok(())
        })
        .unwrap();
    assert_eq!(session.ceiling(), offered);
    assert!(session.series.previous.is_none());
    assert!(session.events().is_empty());
    assert_eq!(session.applied_timing(), None);
}

#[test]
fn live_scenarios() {
    let mut data = String::from(
        "scenario,phrase,speed_percent,ceiling,level,simulated_key_down_pitch_at_frame,human_note_ids,piano_note_ids,hits,expected,strength,review_frame,assignment,offer,feedback\n",
    );
    let mut record = |name: &str, t: &mut Session, quotas: &[usize]| {
        for line in play(t, quotas).lines() {
            writeln!(data, "{name},{line}").unwrap();
        }
    };
    let mut t = Session::new(&phrases(6), "easy", 100).unwrap();
    let original = t.assigned().to_vec();
    record("T36-T38", &mut t, &[0, 0, 4, 4, 8, 8]);
    use Level::{Beginner, Easy, Medium};
    assert_eq!(
        t.take.plan.as_ref().unwrap().levels(),
        [Easy, Easy, Beginner, Beginner, Easy, Easy]
    );
    assert_eq!(t.offer(), Some(Medium));
    assert_eq!(t.offer_total(), Some(72));
    assert_eq!(t.score().best_combo, 24);
    assert_eq!(t.score().points, 3900);
    assert_eq!(t.message(), Some("Облегчённая фраза — все 4 из 4"));
    t.restart(100).unwrap();
    assert_eq!(t.assigned(), original);
    assert!(t.accept_offer().is_err());
    record("T36-replay", &mut t, &[8; 6]);
    assert_eq!(t.offer(), Some(Medium));
    t.accept_offer().unwrap();
    assert_eq!(t.level(), Medium);
    assert_eq!(t.score(), Score::default());
    assert_eq!(t.offer(), None);
    assert!(t.total() > 48);

    let exercise = song(
        [(0, 36)]
            .into_iter()
            .chain((0..8).map(|i| (i * 600, 60 + i as u8))),
    );
    let mut t = Session::new(&exercise, "easy", 70).unwrap();
    record("T40-first", &mut t, &[6]);
    assert_eq!(t.message(), Some("Сыграно 6 из 8"));
    t.restart(70).unwrap();
    record("T40-gain", &mut t, &[7]);
    assert_eq!(t.message(), Some("На одну ноту больше. Уже 7 из 8"));
    t.restart(70).unwrap();
    t.set_hints(false);
    record("T41-hidden", &mut t, &[8]);
    assert_eq!(t.message(), None);
    t.set_hints(true);
    t.restart(85).unwrap();
    t.restart(85).unwrap();
    record("T41-same-part", &mut t, &[8]);
    assert_eq!(t.message(), Some("Те же 8 из 8 уже на скорости 85%"));

    // Same number of hits at both speeds but a different final attack.
    let changed = song([(0, 36), (0, 60), (580, 62), (800, 64), (1180, 66)]);
    let mut t = Session::new(&changed, "easy", 70).unwrap();
    record("T41-base", &mut t, &[3]);
    let original = t.assigned().to_vec();
    t.restart(85).unwrap();
    record("T41-changed-part", &mut t, &[3]);
    assert_ne!(original, t.assigned());
    assert_eq!(t.message(), Some("Сыграно 3 из 3"));

    // Explicit virtual rollover mask for this test only. The uncalibrated
    // keyboard preset never assumes three simultaneous keys are reliable.
    let mut profile = preset();
    profile.held_keys = 3;
    profile.chords = vec![(1u128 << 60) | (1u128 << 64) | (1u128 << 67)];
    let chord = song([(0, 36), (0, 60), (0, 64), (0, 67)]);
    let mut t =
        Session::prepare(Source::read(&chord, profile).unwrap(), Level::Expert, 100).unwrap();
    record("T40-chord", &mut t, &[2]);
    assert_eq!(t.message(), Some("Аккорд — сыграно 2 из 3"));
    if let Some(path) = std::env::var_os("PIANINO_SESSION_REPORT") {
        std::fs::write(path, data).unwrap();
    }
}

#[test]
fn pause_cancel_restart_unison_and_backing() {
    let song = song([(0, 36), (100, 60), (100, 60), (800, 64)]);
    let mut t = Session::new(&song, "easy", 100).unwrap();
    assert_eq!(t.total(), 2);
    assert_eq!(t.assigned(), [false, true, true, true]);
    t.advance(0, 0).unwrap();
    t.set_paused(true);
    assert!(!t.advance(at(5000), at(5000)).unwrap());
    assert_eq!(t.press(60, at(5000)).unwrap(), None);
    assert_eq!(t.score(), Score::default());
    assert!(t.finish().is_err());
    t.set_paused(false);
    assert_eq!(t.press(36, 0).unwrap(), None);
    assert_eq!(t.press(50, 0).unwrap().unwrap().grade, Grade::Wrong);
    t.advance(at(100), at(1200)).unwrap();
    assert_eq!(t.press(60, at(100)).unwrap().unwrap().grade, Grade::Perfect);
    assert_eq!(t.press(60, at(100)).unwrap().unwrap().grade, Grade::Wrong);
    assert_eq!(t.score().results.hits(), 1);
    assert!(t.advance(0, 0).is_err());
    t.cancel();
    t.finish().unwrap();
    assert_eq!(t.message(), None);
    assert_eq!(t.offer(), None);
    assert_eq!(t.score().results.miss, 0);
    assert_eq!(t.press(64, at(800)).unwrap(), None);
    t.restart(100).unwrap();
    assert_eq!(t.score(), Score::default());
    play(&mut t, &[0]);
    assert_eq!(t.score().points, 0);
    assert_eq!(t.score().results.miss, 2);
    assert_eq!(t.message(), Some(Fact::Practice.message().as_str()));
    t.finish().unwrap();
    assert_eq!(t.score().results.miss, 2);
    t.restart(100).unwrap();
    play(&mut t, &[1]);
    assert_eq!(t.offer(), None);
}

#[test]
fn horizon_survives_shrinking_hud_and_a_long_pause() {
    let mut t = Session::new(&phrases(5), "easy", 100).unwrap();
    let before = t.assigned().to_vec();
    t.advance(at(4980) + 1, at(5200)).unwrap();
    t.advance(at(14000), at(20000)).unwrap();
    t.set_paused(true);
    t.advance(at(16000), at(50000)).unwrap();
    t.set_paused(false);
    assert!(!t.advance(at(14980), at(15100)).unwrap());
    assert_eq!(before, t.assigned());
    assert!(t.advance(at(14980) + 1, at(15100)).unwrap());
    assert_eq!(t.changed_from(), 49);
    assert_eq!(&t.assigned()[..48], &before[..48]);
    assert_ne!(&t.assigned()[48..], &before[48..]);
}

#[test]
fn full_etude_and_early_late_frames_on_the_scaled_clock() {
    let etude =
        pianino_midi::parse(include_bytes!("../../../../../fixtures/neon-etude.mid")).unwrap();
    for speed in [50, 70, 85, 100] {
        let mut t = Session::new(&etude, "easy", speed).unwrap();
        if speed == 100 {
            assert_eq!(t.total(), 23);
        }
        let parts = t.take.plan.as_ref().unwrap().parts().len();
        play(&mut t, &vec![usize::MAX; parts]);
        assert_eq!(t.score().results.hits(), t.total() as u64);
        assert_eq!(t.score().results.wrong, 0);
        for (delay, grade) in [
            (1764, Grade::Perfect),
            (1765, Grade::Great),
            (3748, Grade::Great),
            (3749, Grade::Good),
            (5733, Grade::Good),
            (5734, Grade::Wrong),
        ] {
            let score = song([(0, 36), (2413, 63)]);
            let mut t = Session::new(&score, "easy", speed).unwrap();
            let frame = scaled_frame(at(2413), speed) + delay;
            t.advance(frame, frame).unwrap();
            let observed = t.press(63, frame).unwrap().unwrap();
            assert_eq!(observed.grade, grade);
            if grade != Grade::Wrong {
                assert!(observed.error_ms.unwrap() > 0.0);
            }
            t.restart(speed).unwrap();
            let early = frame - 2 * delay;
            t.advance(early, early).unwrap();
            let observed = t.press(63, early).unwrap().unwrap();
            assert_eq!(observed.grade, grade);
            if grade != Grade::Wrong {
                assert!(observed.error_ms.unwrap() < 0.0);
            }
        }
    }
}

#[test]
fn short_piece_only_offers_after_two_strong_comparable_finishes() {
    let mut t = Session::new(&phrases(1), "easy", 100).unwrap();
    play(&mut t, &[8]);
    assert_eq!(t.offer(), None);
    t.restart(100).unwrap();
    play(&mut t, &[8]);
    assert_eq!(t.offer(), Some(Level::Medium));
    t.restart(100).unwrap();
    t.cancel();
    t.restart(100).unwrap();
    play(&mut t, &[8]);
    assert_eq!(t.offer(), None);
}

#[test]
fn local_bounds_and_rejected_reconfiguration_are_atomic() {
    let mut t = Session::new(&phrases(257), "easy", 100).unwrap();
    assert_eq!(t.take.plan.as_ref().unwrap().parts().len(), 256);
    let before = t.assigned().to_vec();
    assert!(t.restart(99).is_err());
    assert_eq!(t.speed(), 100);
    assert_eq!(t.assigned(), before);
    let mut dense = song((0..250_000).map(|i| (i * 40, 60 + (i % 5) as u8)));
    dense.duration_us = 14_400_000_000;
    dense.duration_ticks = 14_400_000;
    let mut t = Session::new(&dense, "easy", 100).unwrap();
    assert_eq!(t.assigned().len(), 250_000);
    assert!(t.restart(85).is_err());
    dense.duration_us += 1000;
    assert!(Session::new(&dense, "easy", 100).is_err());
    dense.duration_us -= 1000;
    dense.notes.push(dense.notes.last().unwrap().clone());
    assert!(Session::new(&dense, "easy", 100).is_err());
}

#[test]
fn studio_commit_matches_rebuilt_pcm_and_never_scores_the_backing() {
    use crate::{Preview, bank::test_bank, live};
    let source = phrases(4);
    let bank = test_bank();
    let mut t = Session::new(&source, "easy", 100).unwrap();
    let initial = t.assigned().to_vec();
    let (mut input, receiver) = live::channel(&initial);
    let mut mix = Preview::prepare_at(&source, &bank, 100, Some(receiver)).unwrap();
    let duration = mix.status().duration;
    let mut actual = vec![0; duration as usize];
    mix.play();
    let mut cursor = 0;
    let mut changes = Vec::new();
    for pcm in actual.chunks_mut(512) {
        // A fake device consumes the previous block while the UI exposes
        // its actual ten-second window with two seconds of past notes.
        let frame = cursor;
        cursor += mix.render(pcm) as u64;
        let visible = frame.saturating_sub(at(2000)) + at(10_000);
        if t.advance(frame, visible.max(input.committed())).unwrap() {
            let first = t.changed_from();
            assert!(at(source.notes[first].start_tick) > visible);
            assert!(input.reassign(first, &t.assigned()[first..]));
            changes.push(first);
        }
    }
    t.advance(duration, duration).unwrap();
    t.finish().unwrap();
    // Phrase three is already on screen when two weak results arrive.
    assert_eq!(changes, [49]);
    assert_eq!(t.score().points, 0);
    assert_eq!(t.score().results.miss, 28);
    assert_eq!(t.offer(), None);
    let static_pcm = |mask: &[bool]| {
        let mut backing = source.clone();
        backing.notes = source
            .notes
            .iter()
            .zip(mask)
            .filter(|(_, human)| !**human)
            .map(|(n, _)| n.clone())
            .collect();
        let mut check = Preview::prepare(&backing, &bank).unwrap();
        check.pad_to(duration).unwrap();
        check.play();
        let mut samples = vec![0; actual.len()];
        for chunk in samples.chunks_mut(997) {
            check.render(chunk);
        }
        samples
    };
    assert!(actual == static_pcm(t.assigned()));
    assert!(actual != static_pcm(&initial));
}

#[test]
fn t28_frames_stay_raw_and_each_signed_correction_is_applied_once() {
    let piece = song([(0, 36), (500, 60), (1_100, 62), (1_700, 64)]);
    let mut s = Session::new(&piece, "easy", 100).unwrap();
    for delay in [48_i64, -48, 220, -220, 0] {
        s.restart(100).unwrap();
        assert_eq!(s.applied_offset_us(), None);
        assert_eq!(s.applied_timing(), None);
        s.stage_timing(delay * 1000, 3).unwrap();
        s.advance(0, 0).unwrap();
        s.stage_timing(13_000, 4).unwrap();
        assert!(s.stage_timing(i64::MIN, 4).is_err());
        assert_eq!(s.applied_offset_us(), Some(delay * 1000));
        assert_eq!(s.applied_timing(), Some((delay as f64, 3)));
        s.set_paused(true);
        s.advance(at(1200), 0).unwrap();
        s.set_paused(false);
        for (ms, pitch) in [(500_i64, 60), (1100, 62), (1700, 64)] {
            let now = at((ms + delay) as u64);
            s.advance(now, now).unwrap();
            let hit = s.press(pitch, now).unwrap().unwrap();
            assert_eq!(hit.grade, Grade::Perfect);
            assert!(hit.error_ms.unwrap().abs() < 0.024);
            let entry = s.events().last().unwrap();
            assert_eq!(entry.actual_frame, Some(now));
            assert_eq!(entry.expected_frame, Some(at(ms as u64)));
            assert_eq!(entry.error_ms, hit.error_ms);
        }
        s.advance(at(2500), at(2500)).unwrap();
        s.finish().unwrap();
        assert_eq!(s.score().points, 300);
        let before = s.events().to_vec();
        s.stage_timing(-240_000, 5).unwrap();
        assert_eq!(s.events(), before);
        assert_eq!(s.applied_offset_us(), Some(delay * 1000));
        assert_eq!(s.applied_timing(), Some((delay as f64, 3)));
    }
}

#[test]
fn t28_identity_breaks_comparison_and_training_speed_does_not_scale_offset() {
    let exercise = song(
        [(0, 36)]
            .into_iter()
            .chain((0..8).map(|i| (i * 600, 60 + i as u8))),
    );
    let mut s = Session::new(&exercise, "easy", 70).unwrap();
    s.stage_timing(0, 7).unwrap();
    play(&mut s, &[6]);
    s.restart(70).unwrap();
    s.stage_timing(0, 8).unwrap();
    play(&mut s, &[7]);
    assert_eq!(s.message(), Some("Сыграно 7 из 8"));
    let mut clip =
        Session::exercise(&exercise, s.assigned(), 0..at(3500), Level::Easy, 50).unwrap();
    clip.stage_timing(160_000, 9).unwrap();
    for (i, pitch) in [60, 61, 62].into_iter().enumerate() {
        let f = at(i as u64 * 1200 + 160);
        clip.advance(f, f).unwrap();
        assert_eq!(clip.press(pitch, f).unwrap().unwrap().grade, Grade::Perfect);
    }
    assert_eq!(clip.score().points, 300);
}

#[test]
fn fixed_song_keeps_all_owners_after_misses_and_rejects_early_finish() {
    let song = phrases(5);
    for speed in [50, 70, 85, 100] {
        let mut t = Session::new(&song, "easy", speed).unwrap();
        let initial = t.assigned().to_vec();
        assert!(!t.fixed_song());
        t.restart_fixed(speed).unwrap();
        assert!(t.fixed_song());
        t.advance(0, 0).unwrap();
        assert!(t.finish().is_err());
        for ms in (0..96000).step_by(1000) {
            assert!(!t.advance(at(ms), 0).unwrap());
            assert_eq!(t.assigned(), initial);
        }
        t.set_paused(true);
        assert!(t.finish().is_err());
        t.set_paused(false);
        t.finish().unwrap();
        assert_eq!(t.score().results.miss as usize, t.total());
        assert_eq!(t.level(), Level::Easy);
        assert!(t.offer().is_none());
        t.restart(speed).unwrap();
        assert!(!t.fixed_song());
    }
}
