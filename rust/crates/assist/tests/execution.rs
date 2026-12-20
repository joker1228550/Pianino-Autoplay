//! 3.18.7 reference values were read via KeyboardPlaybackPlan.CreateForPreparation
//! in the verified assembly, without running playback or dispatching any inputs.
use pianino_assist::majestic::{self, Key, Layout, Profile, Tempo, Timing};
use pianino_midi::{Note, Project, legacy::ExecutionProfile};

fn layout() -> Layout {
    std::array::from_fn(|pitch| {
        if !(36..=96).contains(&pitch) {
            return None;
        }
        let shift = matches!(pitch % 12, 1 | 3 | 6 | 8 | 10);
        Some(Key {
            code: pitch as u8 - u8::from(shift),
            shift,
        })
    })
}

fn profile() -> ExecutionProfile {
    ExecutionProfile {
        minimum_hold_ms: 26,
        minimum_key_gap_ms: 21,
        minimum_modifier_lead_ms: 3,
        maximum_chord_keys: 2,
        minimum_burst_gap_ms: 7,
        measured_timer_p99_ms: 3.1,
        measured_timer_max_ms: 42.,
        ..ExecutionProfile::default()
    }
}

fn score(rows: &[(u64, u64, u8)]) -> Vec<Note> {
    rows.iter()
        .enumerate()
        .map(|(index, &(start, length, pitch))| Note {
            start_tick: start,
            end_tick: start + length,
            start_us: start * 1000,
            end_us: (start + length) * 1000,
            pitch,
            velocity: 80,
            release_order: 0,
            release_velocity: 0,
            attack_order: index as u32,
            attack_event_order: 2 * index as u32,
            release_event_order: 2 * index as u32 + 1,
            channel: 0,
            track: 0,
            port: 0,
        })
        .collect()
}

fn metrics(notes: &[Note], mode: Profile, p: &ExecutionProfile) -> Timing {
    majestic::analyze_with_profile(notes, &layout(), 100, mode, Some(p)).unwrap()
}

#[test]
fn dispatch_witness_follows_shift_order_and_timer_budget() {
    // 3.18.7 BuildAutomaticCandidate + Verify at 100%. The first chord
    // leaves Shift down, so the second chord plays 44 before 43.
    let notes = score(&[(125, 48, 36), (125, 45, 37), (560, 95, 43), (560, 63, 44)]);
    let mut p = ExecutionProfile {
        minimum_hold_ms: 40,
        minimum_key_gap_ms: 20,
        minimum_modifier_lead_ms: 14,
        maximum_chord_keys: 7,
        minimum_burst_gap_ms: 3,
        ..profile()
    };
    for mode in [Profile::Preparation, Profile::Reliable] {
        for (p99, ideal, dispatch, fits) in
            [(9., 78_000, 87_850, true), (9.01, 80_000, 90_750, false)]
        {
            p.measured_timer_p99_ms = p99;
            let t = metrics(&notes, mode, &p);
            assert_eq!((t.conflicts, t.shifts), (2, 2));
            assert_eq!(
                (t.late_us, t.dispatch_us, t.fits()),
                (ideal, dispatch, fits)
            );
            assert!(t.dispatch_checked);
            // The first ideal peak at 125 ms would send the editor
            // to the wrong place. The dispatch peak belongs to G at 560 ms.
            assert_eq!(t.peak_index, 2);
        }
    }
}

#[test]
fn first_dispatch_failure_can_precede_the_ideal_peak() {
    let notes = score(&[(0, 52, 40), (0, 143, 49), (184, 295, 41), (184, 159, 49)]);
    let p = ExecutionProfile {
        minimum_hold_ms: 60,
        minimum_key_gap_ms: 23,
        minimum_modifier_lead_ms: 2,
        maximum_chord_keys: 3,
        minimum_burst_gap_ms: 3,
        measured_timer_p99_ms: 9.01,
        ..profile()
    };
    for mode in [Profile::Preparation, Profile::Reliable] {
        let t = metrics(&notes, mode, &p);
        assert_eq!((t.late_us, t.dispatch_us), (83_000, 92_300));
        assert!(!t.fits());
        assert_eq!(t.peak_index, 1);
    }
}

#[test]
fn burst_cap_reports_the_late_key_even_without_dispatch() {
    let notes = score(&[(0, 48, 36), (0, 45, 38), (0, 95, 40)]);
    let p = ExecutionProfile {
        minimum_hold_ms: 40,
        minimum_key_gap_ms: 20,
        minimum_modifier_lead_ms: 14,
        maximum_chord_keys: 1,
        minimum_burst_gap_ms: 44,
        measured_timer_p99_ms: 9.01,
        ..profile()
    };
    let ordinary = metrics(&notes, Profile::Preparation, &p);
    assert_eq!((ordinary.late_us, ordinary.dispatch_us), (88_000, 90_450));
    assert!(ordinary.dispatch_checked);
    let reliable = metrics(&notes, Profile::Reliable, &p);
    assert_eq!(reliable.late_us, 108_000);
    assert!(!reliable.dispatch_checked);
    for t in [ordinary, reliable] {
        assert!(!t.fits());
        assert_eq!(t.peak_index, 2);
    }
}

#[test]
fn grouped_chord_shift_repeats_jitter_and_fallback_match_reference() {
    let notes = score(&[
        (0, 120, 36),
        (0, 100, 37),
        (0, 30, 38),
        (0, 40, 40),
        (0, 60, 41),
        (0, 100, 43),
        (60, 100, 38),
        (180, 50, 36),
        (200, 30, 37),
    ]);
    for (mode, cap, timer, planned, estimated) in [
        (Profile::Preparation, 2, 3.1, 55_000, 60_000),
        (Profile::Reliable, 2, 3.1, 59_000, 64_750),
        (Profile::Preparation, 4, 9.1, 67_000, 71_150),
        (Profile::Reliable, 4, 9.1, 67_000, 77_800),
    ] {
        let p = ExecutionProfile {
            maximum_chord_keys: cap,
            measured_timer_p99_ms: timer,
            ..profile()
        };
        let t = metrics(&notes, mode, &p);
        assert_eq!(t.mode, mode);
        assert_eq!(t.jitter_ms, timer.ceil() as u16);
        assert_eq!(
            (
                t.hold_ms,
                t.key_gap_ms,
                t.modifier_lead_ms,
                t.burst_gap_ms,
                t.max_notes_per_burst
            ),
            (26, 21, 3, 7, cap)
        );
        assert_eq!(
            (t.conflicts, t.late_us, t.dispatch_us),
            (2, planned, estimated)
        );
        assert!(t.dispatch_checked && t.fits());
    }
}

#[test]
fn obsolete_releases_wake_timer_and_sparse_hold_is_mode_specific() {
    for mode in [Profile::Preparation, Profile::Reliable] {
        let overlap = metrics(
            &score(&[(0, 300, 36), (25, 75, 36), (50, 100, 36)]),
            mode,
            &profile(),
        );
        assert_eq!((overlap.late_us, overlap.dispatch_us), (60_000, 64_600));
        let sparse = metrics(
            &score(&[(0, 100, 36), (250, 120, 36), (600, 50, 38)]),
            mode,
            &profile(),
        );
        assert_eq!((sparse.late_us, sparse.dispatch_us), (0, 4500));
        assert_eq!(
            sparse.hold_ms,
            if mode == Profile::Reliable { 26 } else { 30 }
        );
    }
}

#[test]
fn real_document_profile_survives_preparation_and_midi_recheck() {
    let bytes = include_bytes!("../../../fixtures/t05-profile.autoplay");
    let p = Project::open(bytes).unwrap();
    let sheet = p.sheet().unwrap();
    let saved = sheet.profile.as_ref().unwrap().clone();
    for mode in [Profile::Preparation, Profile::Reliable] {
        let t = metrics(&p.song().notes, mode, &saved);
        assert_eq!((t.late_us, t.dispatch_us), (35_000, 39_200));
        let r = majestic::prepare_with_profile(&p, &layout(), Tempo::AllowSlower, mode).unwrap();
        assert!(r.report.playable());
        assert_eq!(r.report.speed, 100);
        let reopened = Project::new(r.midi().unwrap()).unwrap();
        assert_eq!(
            r.report.after,
            metrics(&reopened.song().notes, mode, &saved)
        );
    }
    let r = majestic::prepare(&p, &layout(), Tempo::Keep).unwrap();
    assert_eq!(r.report.after.mode, Profile::Preparation);
    assert_eq!(r.report.after.max_notes_per_burst, 8);
    assert!(r.report.after.dispatch_checked);
    assert_eq!(p.bytes(), bytes);
    assert_eq!(p.sheet().unwrap().profile.as_ref(), Some(&saved));
    assert!(p.edits().is_empty());
}

#[test]
fn jitter_can_block_an_ideal_pass_and_slowing_requires_opt_in() {
    let text = r#"Version: 3.2
{"Format":"3.2","Notes":"1111","NormalDelayMs":200,"FastDelayMs":100,"SingleKeyHoldMs":25,
"ChordInternalDelayMs":8,"MaxNotesPerBurst":5,"BurstGapMs":15,"Delays":[],"Mappings":[],
"TimedNotes":[{"StartMs":0,"DurationMs":10,"MidiNoteNumber":36,"Velocity":80,"Character":"1"},
{"StartMs":26,"DurationMs":10,"MidiNoteNumber":36,"Velocity":80,"Character":"1"},
{"StartMs":52,"DurationMs":10,"MidiNoteNumber":36,"Velocity":80,"Character":"1"},
{"StartMs":78,"DurationMs":10,"MidiNoteNumber":36,"Velocity":80,"Character":"1"}],
"MidiEvents":[],"DurationMs":120,"TimingReferenceNormalMs":200,
"ExecutionProfile":{"Id":"reference","Name":"Test","MinimumHoldMs":26,"MinimumKeyGapMs":21,"MinimumModifierLeadMs":3,"MaximumChordKeys":2,"MinimumBurstGapMs":7,"MeasuredTimerP99Ms":3.1,"MeasuredTimerMaxMs":42}}"#;
    let p = Project::open(text.as_bytes()).unwrap();
    for mode in [Profile::Preparation, Profile::Reliable] {
        let r = majestic::prepare_with_profile(&p, &layout(), Tempo::Keep, mode).unwrap();
        assert_eq!(r.report.speed, 100);
        assert_eq!(
            (r.report.after.late_us, r.report.after.dispatch_us),
            (87_000, 90_900)
        );
        assert!(!r.report.playable() && r.midi().is_err());
        let slow = majestic::prepare_with_profile(&p, &layout(), Tempo::AllowSlower, mode).unwrap();
        assert!(slow.report.speed < 100);
        assert!(slow.report.playable());
        assert_eq!(slow.song.notes.len(), 4);
        assert!(slow.report.after.worst_us() <= 90_000);
    }
    assert_eq!(p.bytes(), text.as_bytes());
}

#[test]
fn profile_floors_and_invalid_numbers_never_reach_the_simulator() {
    let notes = score(&[(0, 10, 36), (26, 10, 36)]);
    for mode in [Profile::Preparation, Profile::Reliable] {
        let mut p = ExecutionProfile::default();
        let t = metrics(&notes, mode, &p);
        let expected = if mode == Profile::Preparation {
            (20, 8, 2, 2, 2)
        } else {
            (20, 20, 2, 4, 2)
        };
        assert_eq!(
            (
                t.hold_ms,
                t.key_gap_ms,
                t.modifier_lead_ms,
                t.burst_gap_ms,
                t.jitter_ms
            ),
            expected
        );
        let old = majestic::analyze(&notes, &layout(), 100, mode).unwrap();
        assert_eq!(old.late_us, t.late_us);
        assert!(!old.dispatch_checked);
        p.maximum_chord_keys = 0;
        assert!(majestic::analyze_with_profile(&notes, &layout(), 100, mode, Some(&p)).is_err());
        p.maximum_chord_keys = 1;
        p.measured_timer_p99_ms = f64::NAN;
        assert!(majestic::analyze_with_profile(&notes, &layout(), 100, mode, Some(&p)).is_err());
    }
}

#[test]
fn tempo_search_keeps_the_fastest_verified_shift_pair_or_the_blocked_original() {
    for (a, b, jitter, nominal, expected) in [
        // The old descending probes missed 62% and chose 34%.
        (164, 267, 6, 62, Some(62)),
        // Only 11% passes. Even the slowest nominal speed fails.
        (81, 120, 7, 11, Some(11)),
        // At a long offset the SMF clock invalidates 17%. Retry 16%.
        (479_409, 479_441, 6, 17, Some(16)),
        // Only 2% passes in memory, but 25_000_000 exceeds 24 bits.
        (166, 183, 7, 2, None),
    ] {
        let text = format!(
            r#"Version: 3.2
{{"Format":"3.2","Notes":"[1!][1!]","NormalDelayMs":200,"FastDelayMs":100,"SingleKeyHoldMs":25,
"ChordInternalDelayMs":8,"MaxNotesPerBurst":5,"BurstGapMs":15,"Delays":[],"Mappings":[],
"TimedNotes":[{{"StartMs":{a},"DurationMs":3,"MidiNoteNumber":36,"Velocity":80,"Character":"1"}},
{{"StartMs":{a},"DurationMs":9,"MidiNoteNumber":37,"Velocity":80,"Character":"!"}},
{{"StartMs":{b},"DurationMs":4,"MidiNoteNumber":36,"Velocity":80,"Character":"1"}},
{{"StartMs":{b},"DurationMs":6,"MidiNoteNumber":37,"Velocity":80,"Character":"!"}}],
"MidiEvents":[],"DurationMs":500000,"TimingReferenceNormalMs":200,
"ExecutionProfile":{{"Id":"reference","Name":"Test","MinimumHoldMs":51,"MinimumKeyGapMs":20,"MinimumModifierLeadMs":10,"MaximumChordKeys":1,"MinimumBurstGapMs":15,"MeasuredTimerP99Ms":{jitter},"MeasuredTimerMaxMs":42}}}}"#
        );
        let p = Project::open(text.as_bytes()).unwrap();
        let saved = p.sheet().unwrap().profile.as_ref().unwrap();
        for mode in [Profile::Preparation, Profile::Reliable] {
            let passing: Vec<_> = (2..=100)
                .filter(|&speed| {
                    majestic::analyze_with_profile(
                        &p.song().notes,
                        &layout(),
                        speed,
                        mode,
                        Some(saved),
                    )
                    .unwrap()
                    .fits()
                })
                .collect();
            assert_eq!(passing.last(), Some(&nominal));
            if jitter == 7 {
                assert_eq!(passing, [nominal]);
            }
            let keep = majestic::prepare_with_profile(&p, &layout(), Tempo::Keep, mode).unwrap();
            assert_eq!(keep.report.speed, 100);
            assert!(keep.midi().is_err());
            let r =
                majestic::prepare_with_profile(&p, &layout(), Tempo::AllowSlower, mode).unwrap();
            assert_eq!(r.report.speed, expected.unwrap_or(100));
            assert_eq!(r.report.playable(), expected.is_some());
            if expected.is_some() {
                let reopened = Project::new(r.midi().unwrap()).unwrap();
                assert_eq!(r.report.after, metrics(&reopened.song().notes, mode, saved));
            } else {
                assert!(r.midi().is_err());
                assert_eq!(r.report.after, keep.report.after);
            }
        }
        assert_eq!(p.bytes(), text.as_bytes());
    }
}
