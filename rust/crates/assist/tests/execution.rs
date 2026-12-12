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
        .map(|&(start, length, pitch)| Note {
            start_tick: start,
            end_tick: start + length,
            start_us: start * 1000,
            end_us: (start + length) * 1000,
            pitch,
            velocity: 80,
            release_order: 0,
            release_velocity: 0,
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
