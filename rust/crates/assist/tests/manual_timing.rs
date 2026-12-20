//! Literal 3.18.7 manual settings remain distinct from execution-profile minima.
use pianino_assist::majestic::{self, Key, Layout, ManualTiming, Profile, Tempo, TimingChoice};
use pianino_midi::{Note, Project, legacy::ExecutionProfile};

fn layout() -> Layout {
    let mut out = [None; 128];
    for (pitch, code, shift) in [
        (60, 16, false),
        (61, 16, true),
        (62, 17, false),
        (64, 18, false),
    ] {
        out[pitch] = Some(Key { code, shift });
    }
    out
}
fn note(start: u64, pitch: u8) -> Note {
    Note {
        start_tick: start,
        end_tick: start + 10,
        start_us: start * 1000,
        end_us: (start + 10) * 1000,
        pitch,
        velocity: 80,
        release_velocity: 0,
        attack_order: 0,
        attack_event_order: 0,
        release_event_order: 1,
        release_order: 0,
        channel: 0,
        track: 0,
        port: 0,
    }
}
fn manual(
    hold_ms: u16,
    modifier_lead_ms: u16,
    max_notes_per_burst: u16,
    burst_gap_ms: u16,
) -> ManualTiming {
    ManualTiming {
        hold_ms,
        modifier_lead_ms,
        max_notes_per_burst,
        burst_gap_ms,
    }
}
fn project(notes: &str) -> Project {
    Project::open(format!(r#"Version: 3.2
{{"Format":"3.2","Notes":"{notes}","NormalDelayMs":200,"FastDelayMs":100,"SingleKeyHoldMs":25,"ChordInternalDelayMs":8,"MaxNotesPerBurst":5,"BurstGapMs":15,"Delays":[],"Mappings":[],"TimedNotes":[],"MidiEvents":[],"DurationMs":0,"TimingReferenceNormalMs":200}}"#).as_bytes()).unwrap()
}
fn sheet_layout() -> Layout {
    let mut out = [None; 128];
    out[36] = Some(Key {
        code: 2,
        shift: false,
    });
    out[37] = Some(Key {
        code: 2,
        shift: true,
    });
    out
}

#[test]
fn literal_manual_values_and_zero_intervals_match_3187_initialization() {
    for (input, mode, expected) in [
        (
            ManualTiming::default(),
            Profile::Preparation,
            [25, 8, 8, 5, 15],
        ),
        (
            ManualTiming::default(),
            Profile::Reliable,
            [25, 20, 8, 5, 15],
        ),
        (
            manual(1, 0, 128, 0),
            Profile::Preparation,
            [1, 2, 0, 128, 0],
        ),
        (manual(1, 0, 128, 0), Profile::Reliable, [20, 20, 2, 128, 4]),
        (
            manual(10000, 10000, 1, 10000),
            Profile::Preparation,
            [10000, 10, 10000, 1, 10000],
        ),
    ] {
        let t = majestic::analyze_with_timing(
            &[note(0, 60)],
            &layout(),
            100,
            mode,
            None,
            TimingChoice::Manual(input),
        )
        .unwrap();
        assert_eq!(
            [
                t.hold_ms,
                t.key_gap_ms,
                t.modifier_lead_ms,
                t.max_notes_per_burst,
                t.burst_gap_ms
            ],
            expected
        );
        assert_eq!((t.headroom_ms(), t.jitter_ms), (0, 2));
        assert!(t.dispatch_checked && t.fits());
    }
}

#[test]
fn manual_values_obey_every_saved_profile_minimum_and_chord_limit() {
    let profile = ExecutionProfile {
        minimum_hold_ms: 40,
        minimum_key_gap_ms: 21,
        minimum_modifier_lead_ms: 9,
        maximum_chord_keys: 3,
        minimum_burst_gap_ms: 22,
        measured_timer_p99_ms: 3.1,
        measured_timer_max_ms: 42.,
        ..ExecutionProfile::default()
    };
    for mode in [Profile::Preparation, Profile::Reliable] {
        let t = majestic::analyze_with_timing(
            &[note(0, 60)],
            &layout(),
            100,
            mode,
            Some(&profile),
            TimingChoice::Manual(manual(25, 6, 5, 15)),
        )
        .unwrap();
        assert_eq!(
            [
                t.hold_ms,
                t.key_gap_ms,
                t.modifier_lead_ms,
                t.max_notes_per_burst,
                t.burst_gap_ms
            ],
            [40, 21, 9, 3, 22]
        );
        assert_eq!((t.headroom_ms(), t.jitter_ms), (0, 4));
        assert!(t.dispatch_checked && t.fits());
    }
    let broken = ExecutionProfile {
        minimum_hold_ms: 201,
        ..profile
    };
    assert!(
        majestic::analyze_with_timing(
            &[note(0, 60)],
            &layout(),
            100,
            Profile::Preparation,
            Some(&broken),
            TimingChoice::Manual(ManualTiming::default())
        )
        .is_err()
    );
}

#[test]
fn invalid_manual_boundaries_are_refused_even_on_empty_input() {
    for input in [
        manual(0, 0, 1, 0),
        manual(10001, 0, 1, 0),
        manual(1, 10001, 1, 0),
        manual(1, 0, 0, 0),
        manual(1, 0, 129, 0),
        manual(1, 0, 1, 10001),
    ] {
        assert!(
            majestic::analyze_with_timing(
                &[],
                &layout(),
                100,
                Profile::Preparation,
                None,
                TimingChoice::Manual(input)
            )
            .is_err()
        );
    }
}

#[test]
fn automatic_entry_remains_exact_and_manual_never_changes_the_source() {
    let p = project("1!11!");
    let original = p.bytes().to_vec();
    let before =
        majestic::prepare_with_tails(&p, &sheet_layout(), Tempo::Keep, Profile::Preparation, None)
            .unwrap();
    let explicit = majestic::prepare_with_timing(
        &p,
        &sheet_layout(),
        Tempo::Keep,
        Profile::Preparation,
        None,
        TimingChoice::Automatic,
    )
    .unwrap();
    assert_eq!(before.report.before, explicit.report.before);
    assert_eq!(before.report.after, explicit.report.after);
    assert_eq!(before.midi().unwrap(), explicit.midi().unwrap());
    let reviewed = majestic::prepare_with_timing(
        &p,
        &sheet_layout(),
        Tempo::AllowSlower,
        Profile::Preparation,
        None,
        TimingChoice::Manual(manual(35, 6, 4, 12)),
    )
    .unwrap();
    assert_eq!(reviewed.report.speed, 100);
    assert_eq!(reviewed.report.after.hold_ms, 35);
    assert_eq!(
        reviewed.report.after.choice,
        TimingChoice::Manual(manual(35, 6, 4, 12))
    );
    assert!(reviewed.report.playable());
    assert_eq!(p.bytes(), original);
    assert_eq!(before.report.after.hold_ms, 20);
    assert_eq!(before.midi().unwrap(), explicit.midi().unwrap());
    let edges = reviewed.key_deadlines(&sheet_layout()).unwrap();
    assert!(edges.windows(2).all(|pair| pair[0].at_us <= pair[1].at_us));
    let press = edges
        .iter()
        .find(|edge| edge.code == 2 && edge.down)
        .unwrap();
    let release = edges
        .iter()
        .find(|edge| edge.code == 2 && !edge.down)
        .unwrap();
    assert_eq!(release.at_us - press.at_us, 35_000);
    assert_eq!(edges.last().unwrap().code, 0x2a);
    assert!(!edges.last().unwrap().down);
}

#[test]
fn overloaded_manual_has_no_implicit_slowdown_or_physical_plan() {
    let p = project("[1!][1!]");
    let source = p.bytes().to_vec();
    for mode in [Profile::Preparation, Profile::Reliable] {
        let review = majestic::prepare_with_timing(
            &p,
            &sheet_layout(),
            Tempo::AllowSlower,
            mode,
            None,
            TimingChoice::Manual(manual(1000, 0, 1, 0)),
        )
        .unwrap();
        assert_eq!(review.report.speed, 100);
        assert!(!review.report.playable());
        assert!(review.midi().is_err());
        assert!(review.key_deadlines(&sheet_layout()).is_err());
        assert_eq!(p.bytes(), source);
    }
}

#[test]
fn literal_burst_limits_change_actual_plan_and_dispatch_is_always_checked() {
    let notes = [note(0, 60), note(0, 62), note(0, 64)];
    let analyze = |size| {
        majestic::analyze_with_timing(
            &notes,
            &layout(),
            100,
            Profile::Preparation,
            None,
            TimingChoice::Manual(manual(25, 0, size, 15)),
        )
        .unwrap()
    };
    let one = analyze(1);
    let all = analyze(3);
    assert_eq!((one.late_us, all.late_us), (30_000, 0));
    assert!(one.dispatch_checked && all.dispatch_checked);
    assert!(one.fits() && all.fits());
}

#[test]
fn manual_minimum_has_real_deadlines_without_relaxing_automatic_guards() {
    let p = project("1");
    let manual = majestic::prepare_with_timing(
        &p,
        &sheet_layout(),
        Tempo::Keep,
        Profile::Preparation,
        None,
        TimingChoice::Manual(manual(1, 0, 1, 0)),
    )
    .unwrap();
    let edges = manual.key_deadlines(&sheet_layout()).unwrap();
    assert_eq!(edges.len(), 2);
    assert_eq!(edges[1].at_us - edges[0].at_us, 1000);
    assert!(edges[0].down && !edges[1].down);
    let mut automatic = majestic::prepare(&p, &sheet_layout(), Tempo::Keep).unwrap();
    automatic.report.after.hold_ms = 1;
    assert!(automatic.key_deadlines(&sheet_layout()).is_err());
}
