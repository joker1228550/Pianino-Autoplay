use super::*;
use crate::{
    Fingering, PartProfile,
    majestic::{Key, ManualTiming, TimingChoice},
};
use std::cell::Cell;

fn note(id: u64, pitch: u8, start_us: u64, end_us: u64) -> PartNote {
    PartNote {
        id,
        pitch,
        start_us,
        end_us,
        input: Some(Fingering {
            key: (pitch - 60) / 2,
            shift: pitch % 2 == 1,
        }),
        melody: true,
        piano_supported: true,
    }
}

fn layout() -> Layout {
    let mut layout = [None; 128];
    for (pitch, code, shift) in [
        (60, 2, false),
        (61, 2, true),
        (62, 3, false),
        (63, 3, true),
        (64, 4, false),
        (65, 4, true),
        (66, 5, false),
    ] {
        layout[pitch] = Some(Key { code, shift });
    }
    layout
}

fn settings(choice: Choice) -> Settings {
    Settings {
        choice,
        offset_us: 0,
        lookahead_ms: 3000,
        timing: Timing {
            hold_ms: 20,
            key_gap_ms: 8,
            modifier_lead_ms: 2,
            max_notes_per_burst: 128,
            burst_gap_ms: 2,
            jitter_ms: 2,
            ..Timing::default()
        },
    }
}

fn run(
    notes: &[PartNote],
    owners: &[Owner],
    settings: Settings,
) -> Result<GameAssistPlan, Rejection> {
    let part = 0..notes.len();
    let parts = std::slice::from_ref(&part);
    prepare(
        Source {
            notes,
            fixed: [owners; 5],
            phrases: parts,
            speed: 100,
        },
        &layout(),
        settings,
        &mut || false,
    )
}

fn fixed(notes: &[PartNote], owners: &[Owner]) -> Result<GameAssistPlan, Rejection> {
    run(notes, owners, settings(Choice::Fixed(Level::Medium)))
}

fn two_phrases() -> (Vec<PartNote>, Vec<Range<usize>>) {
    let notes = (0..16)
        .map(|i| {
            let start = (i / 8) * 5_000_000 + (i % 8) * 500_000;
            note(
                i + 1,
                if i % 8 == 0 { 64 } else { 60 },
                start,
                start + 50_000,
            )
        })
        .collect();
    (notes, vec![0..8, 8..16])
}

fn adaptive(
    notes: &[PartNote],
    owners: &[Vec<Owner>; 5],
    phrases: &[Range<usize>],
    settings: Settings,
) -> Result<GameAssistPlan, Rejection> {
    prepare(
        Source {
            notes,
            fixed: std::array::from_fn(|i| owners[i].as_slice()),
            phrases,
            speed: 100,
        },
        &layout(),
        settings,
        &mut || false,
    )
}

#[test]
fn fixed_keeps_musical_ids_times_and_only_schedules_program_attacks() {
    let mut notes = [note(900, 61, 0, 100_000), note(7, 62, 1_000_000, 1_050_000)];
    notes[0].input = Some(Fingering {
        key: 1,
        shift: false,
    });
    let owners = [Owner::Piano, Owner::Human];
    let plan = fixed(&notes, &owners).unwrap();
    assert_eq!(plan.notes(), notes);
    assert_eq!(plan.initial_owners(), owners);
    assert_eq!(plan.initial_counts().human, 1);
    assert_eq!(plan.minimum_parts(), (1, 1));
    assert_eq!(plan.checked_variants(), 1);
    assert_eq!(
        plan.fixed().unwrap().edges(),
        [
            KeyEdge {
                at_us: -8000,
                code: SHIFT,
                down: true,
                note_id: None
            },
            KeyEdge {
                at_us: 0,
                code: 2,
                down: true,
                note_id: Some(900)
            },
            KeyEdge {
                at_us: 100_000,
                code: 2,
                down: false,
                note_id: Some(900)
            },
            KeyEdge {
                at_us: 108_000,
                code: SHIFT,
                down: false,
                note_id: None
            },
        ]
    );
    // The musical ordinal (1, unshifted) is not the physical (2, shifted).
    assert_eq!(
        notes[0].input.unwrap(),
        Fingering {
            key: 1,
            shift: false
        }
    );
    assert!(plan.phrase(0, Level::Medium).is_none());
}

#[test]
fn shared_key_reserves_the_entire_human_window_and_fractional_offset() {
    let owners = [Owner::Human, Owner::Piano];
    let mut config = settings(Choice::Fixed(Level::Medium));
    config.offset_us = 100_125;
    // Human release reserve ends at 1_300_125; automatic starts 12ms early.
    let mut notes = [
        note(1, 60, 1_000_000, 1_050_000),
        note(2, 60, 1_312_124, 1_350_000),
    ];
    assert_eq!(
        run(&notes, &owners, config).unwrap_err().reason,
        Reason::KeyConflict
    );
    notes[1].start_us += 1;
    let plan = run(&notes, &owners, config).unwrap();
    assert_eq!(plan.fixed().unwrap().edges()[0].at_us, 1_312_125);
    assert_eq!(plan.notes(), notes);
    // Negative offsets reserve the early edge as well.
    config.offset_us = -100_125;
    let notes = [
        note(1, 60, 500_000, 600_000),
        note(2, 60, 1_000_000, 1_050_000),
    ];
    let owners = [Owner::Piano, Owner::Human];
    run(&notes, &owners, config).unwrap();
    let notes = [note(1, 60, 500_000, 737_876), notes[1]];
    assert_eq!(
        run(&notes, &owners, config).unwrap_err().reason,
        Reason::KeyConflict
    );
}

#[test]
fn shift_cannot_be_shared_with_the_human_even_for_two_black_keys() {
    for (human, program) in [(60, 63), (61, 62), (61, 63)] {
        let notes = [
            note(1, human, 1_000_000, 1_050_000),
            note(2, program, 1_000_000, 1_050_000),
        ];
        assert_eq!(
            fixed(&notes, &[Owner::Human, Owner::Piano])
                .unwrap_err()
                .reason,
            Reason::ShiftConflict
        );
    }
    let notes = [
        note(1, 60, 1_000_000, 1_050_000),
        note(2, 62, 1_000_000, 1_050_000),
    ];
    fixed(&notes, &[Owner::Human, Owner::Piano]).unwrap();
}

#[test]
fn human_nominal_holds_cannot_share_a_key_or_require_opposite_shift() {
    let mut notes = [
        note(1, 60, 0, 100_000),
        note(2, 61, 50_000, 150_000),
        note(3, 64, 1_000_000, 1_050_000),
    ];
    let owners = [Owner::Human, Owner::Human, Owner::Piano];
    assert_eq!(
        fixed(&notes, &owners).unwrap_err().reason,
        Reason::KeyConflict
    );
    notes[1] = note(2, 63, 50_000, 150_000);
    assert_eq!(
        fixed(&notes, &owners).unwrap_err().reason,
        Reason::ShiftConflict
    );
    notes[1] = note(2, 62, 50_000, 150_000);
    fixed(&notes, &owners).unwrap();
}

#[test]
fn local_ordinal_checks_do_not_authorize_an_incompatible_physical_human_map() {
    let mut notes = [
        note(1, 60, 0, 50_000),
        note(2, 61, 1_000_000, 1_050_000),
        note(3, 64, 2_000_000, 2_050_000),
    ];
    let owners = [Owner::Human, Owner::Human, Owner::Piano];
    fixed(&notes, &owners).unwrap();
    // A different ordinal would bypass the allocator's same-key repeat
    // check, although these two pitches share the same physical key.
    notes[1].input.as_mut().unwrap().key = 17;
    assert_eq!(
        fixed(&notes, &owners).unwrap_err().reason,
        Reason::HumanLayout
    );
    notes[1].input = Some(Fingering {
        key: 0,
        shift: false,
    });
    assert_eq!(
        fixed(&notes, &owners).unwrap_err().reason,
        Reason::HumanLayout
    );
    notes[1].input = None;
    assert_eq!(
        fixed(&notes, &owners).unwrap_err().reason,
        Reason::HumanLayout
    );
}

#[test]
fn physical_aliases_invalid_notes_and_unavailable_owners_fail_closed() {
    let mut notes = [note(1, 60, 0, 50_000), note(2, 62, 1_000_000, 1_050_000)];
    let owners = [Owner::Human, Owner::Piano];
    let mut physical = layout();
    physical[62] = physical[60];
    let part = 0..2;
    let source = || Source {
        notes: &notes,
        fixed: [&owners; 5],
        phrases: std::slice::from_ref(&part),
        speed: 100,
    };
    assert_eq!(
        prepare(
            source(),
            &physical,
            settings(Choice::Fixed(Level::Easy)),
            &mut || false
        )
        .unwrap_err()
        .reason,
        Reason::InvalidLayout
    );
    notes[1].id = 1;
    assert_eq!(
        fixed(&notes, &owners).unwrap_err().reason,
        Reason::DuplicateId
    );
    notes[1].id = 2;
    notes[1].piano_supported = false;
    assert_eq!(
        fixed(&notes, &owners).unwrap_err().reason,
        Reason::Unavailable
    );
    notes[1].piano_supported = true;
    assert_eq!(
        fixed(&notes, &[Owner::Human, Owner::Unavailable])
            .unwrap_err()
            .reason,
        Reason::Unavailable
    );
    notes.swap(0, 1);
    assert_eq!(
        fixed(&notes, &owners).unwrap_err().reason,
        Reason::InvalidOrder
    );
}

#[test]
fn exact_accepted_timing_is_checked_without_lengthening_or_delaying_notes() {
    let mut notes = [
        note(1, 64, 0, 50_000),
        note(2, 60, 1_000_000, 1_100_000),
        note(3, 60, 1_201_999, 1_250_000),
    ];
    let owners = [Owner::Human, Owner::Piano, Owner::Piano];
    let mut config = settings(Choice::Fixed(Level::Easy));
    config.timing.key_gap_ms = 100;
    assert_eq!(
        run(&notes, &owners, config).unwrap_err().reason,
        Reason::KeyGap
    );
    notes[2].start_us += 1;
    let plan = run(&notes, &owners, config).unwrap();
    assert_eq!(plan.settings(), config);
    assert_eq!(plan.notes(), notes);
    notes[2].end_us = notes[2].start_us + 21_999;
    assert_eq!(
        run(&notes, &owners, config).unwrap_err().reason,
        Reason::ShortHold
    );
    notes[2].end_us += 1;
    run(&notes, &owners, config).unwrap();
}

#[test]
fn modifier_release_lead_and_burst_cap_are_not_replaced_by_defaults() {
    let mut notes = [
        note(1, 64, 0, 50_000),
        note(2, 61, 1_000_000, 1_100_000),
        note(3, 62, 1_139_999, 1_200_000),
    ];
    let owners = [Owner::Human, Owner::Piano, Owner::Piano];
    let mut config = settings(Choice::Fixed(Level::Easy));
    config.timing.modifier_lead_ms = 30;
    assert_eq!(
        run(&notes, &owners, config).unwrap_err().reason,
        Reason::ModifierLead
    );
    notes[2].start_us += 1;
    let plan = run(&notes, &owners, config).unwrap();
    assert_eq!(plan.fixed().unwrap().edges()[0].at_us, 968_000);
    notes[1].pitch = 60;
    notes[2].start_us = 1_000_000;
    config.timing.max_notes_per_burst = 1;
    assert_eq!(
        run(&notes, &owners, config).unwrap_err().reason,
        Reason::Burst
    );
    config.timing.max_notes_per_burst = 2;
    run(&notes, &owners, config).unwrap();
}

#[test]
fn reliable_burst_gap_and_invalid_timing_cannot_silently_pass() {
    let mut notes = [
        note(1, 64, 0, 50_000),
        note(2, 60, 1_000_000, 1_025_000),
        note(3, 62, 1_051_999, 1_100_000),
    ];
    let owners = [Owner::Human, Owner::Piano, Owner::Piano];
    let mut config = settings(Choice::Fixed(Level::Easy));
    config.timing.mode = Profile::Reliable;
    config.timing.burst_gap_ms = 50;
    assert_eq!(
        run(&notes, &owners, config).unwrap_err().reason,
        Reason::Burst
    );
    notes[2].start_us += 1;
    run(&notes, &owners, config).unwrap();
    config.timing.hold_ms = 0;
    assert_eq!(
        run(&notes, &owners, config).unwrap_err().reason,
        Reason::InvalidTiming
    );
}

#[test]
fn game_horizon_uses_the_bounded_exact_setting() {
    let notes = [note(1, 60, 0, 50_000), note(2, 62, 1_000_000, 1_050_000)];
    for (lookahead, horizon) in [(0, 4250), (4000, 4250), (8000, 8250), (8250, 8500)] {
        let mut config = settings(Choice::Fixed(Level::Easy));
        config.lookahead_ms = lookahead;
        let plan = run(&notes, &[Owner::Human, Owner::Piano], config).unwrap();
        assert_eq!(plan.commit_horizon_ms(), horizon);
    }
    for lookahead in [8251, u32::MAX] {
        let mut config = settings(Choice::Fixed(Level::Easy));
        config.lookahead_ms = lookahead;
        assert_eq!(
            run(&notes, &[Owner::Human, Owner::Piano], config)
                .unwrap_err()
                .reason,
            Reason::Horizon
        );
    }
}

#[test]
fn unstarted_real_local_plan_is_read_without_changing_its_assignment() {
    let (notes, _) = two_phrases();
    let profile = PartProfile {
        notes_per_second: 3.,
        held_keys: 1,
        repeat_ms: 100.,
        lowest: 60,
        highest: 66,
        travel_us: 0,
        shift_us: 0,
        chords: vec![],
    };
    let source = LocalPlan::prepare(&notes, &profile, 100, Some(Level::Easy)).unwrap();
    let old = source.owners().to_vec();
    assert_eq!(
        GameAssistPlan::prepare(
            &source,
            &layout(),
            settings(Choice::Adaptive {
                ceiling: Level::Easy
            }),
            &AtomicBool::new(true),
        )
        .unwrap_err()
        .reason,
        Reason::Cancelled
    );
    assert_eq!(source.owners(), old);
    let plan = GameAssistPlan::prepare(
        &source,
        &layout(),
        settings(Choice::Adaptive {
            ceiling: Level::Easy,
        }),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(source.owners(), old);
    assert_eq!(plan.notes(), source.notes());
    assert_eq!(plan.initial_owners(), source.fixed(Level::Easy));
    assert_eq!(plan.phrases(), source.parts());
    assert_eq!(plan.checked_variants(), 10);
    assert!(plan.fixed().is_none());
    assert!(plan.phrase(0, Level::Easy).is_some());
    assert!(plan.phrase(0, Level::Medium).is_none());
    assert!(plan.phrase(2, Level::Beginner).is_none());
    let slowed = LocalPlan::prepare(&notes, &profile, 50, Some(Level::Easy)).unwrap();
    assert_eq!(
        GameAssistPlan::prepare(
            &slowed,
            &layout(),
            settings(Choice::Fixed(Level::Easy)),
            &AtomicBool::new(false)
        )
        .unwrap_err()
        .reason,
        Reason::PracticeTempo
    );
}

#[test]
fn every_phrase_checks_all_five_levels_even_above_the_selected_ceiling() {
    let (notes, phrases) = two_phrases();
    let mut owners = std::array::from_fn(|_| {
        (0..16)
            .map(|i| {
                if i % 8 == 0 {
                    Owner::Human
                } else {
                    Owner::Piano
                }
            })
            .collect::<Vec<_>>()
    });
    owners[Level::Expert as usize][15] = Owner::Unavailable;
    let rejected = adaptive(
        &notes,
        &owners,
        &phrases,
        settings(Choice::Adaptive {
            ceiling: Level::Beginner,
        }),
    )
    .unwrap_err();
    assert_eq!(rejected.reason, Reason::Unavailable);
    assert_eq!(
        (rejected.phrase, rejected.level),
        (Some(1), Some(Level::Expert))
    );
}

#[test]
fn single_owner_phrases_are_valid_when_every_sequence_retains_the_duet() {
    let (notes, phrases) = two_phrases();
    let owners = std::array::from_fn(|_| {
        (0..16)
            .map(|i| if i < 8 { Owner::Human } else { Owner::Piano })
            .collect::<Vec<_>>()
    });
    let plan = adaptive(
        &notes,
        &owners,
        &phrases,
        settings(Choice::Adaptive {
            ceiling: Level::Expert,
        }),
    )
    .unwrap();
    assert_eq!(plan.minimum_parts(), (8, 8));
    assert!(plan.phrase(0, Level::Expert).unwrap().edges().is_empty());
    assert_eq!(plan.phrase(1, Level::Expert).unwrap().counts().human, 0);
}

#[test]
fn five_playable_whole_songs_can_still_have_a_single_owner_mixed_sequence() {
    let (notes, phrases) = two_phrases();
    for (default, rare, expected) in [
        (Owner::Human, Owner::Piano, Reason::MissingProgram),
        (Owner::Piano, Owner::Human, Reason::MissingHuman),
    ] {
        let owners = std::array::from_fn(|level| {
            let mut mask = vec![default; 16];
            mask[if level == 0 { 8 } else { 0 }] = rare;
            mask
        });
        for mask in &owners {
            let counts = crate::plan::count(&notes, mask);
            assert!(counts.human > 0 && counts.piano > 0);
        }
        let error = adaptive(
            &notes,
            &owners,
            &phrases,
            settings(Choice::Adaptive {
                ceiling: Level::Expert,
            }),
        )
        .unwrap_err();
        assert_eq!(error.reason, expected);
    }
}

#[test]
fn whole_song_minimum_uses_permitted_levels_without_unlocking_higher_ones() {
    let (notes, phrases) = two_phrases();
    let owners = std::array::from_fn(|level| {
        let mut mask = vec![Owner::Human; 16];
        mask[if level == 0 { 8 } else { 0 }] = Owner::Piano;
        mask
    });
    let plan = adaptive(
        &notes,
        &owners,
        &phrases,
        settings(Choice::Adaptive {
            ceiling: Level::Beginner,
        }),
    )
    .unwrap();
    assert_eq!(plan.minimum_parts(), (15, 1));
    assert_eq!(plan.checked_variants(), 10);
    assert!(plan.phrase(0, Level::Easy).is_none());
}

#[test]
fn held_tail_and_noncontiguous_or_too_short_phrase_boundaries_are_refused() {
    let (mut notes, phrases) = two_phrases();
    let owners = std::array::from_fn(|_| {
        (0..16)
            .map(|i| {
                if i % 8 == 0 {
                    Owner::Human
                } else {
                    Owner::Piano
                }
            })
            .collect::<Vec<_>>()
    });
    let config = settings(Choice::Adaptive {
        ceiling: Level::Medium,
    });
    notes[0].end_us = 4_000_001;
    assert_eq!(
        adaptive(&notes, &owners, &phrases, config)
            .unwrap_err()
            .reason,
        Reason::InvalidPhrase
    );
    notes[0].end_us = 50_000;
    for parts in [vec![0..8, 9..16], vec![0..7, 7..16], vec![0..8, 8..15]] {
        assert_eq!(
            adaptive(&notes, &owners, &parts, config)
                .unwrap_err()
                .reason,
            Reason::InvalidPhrase
        );
    }
}

#[test]
fn long_manual_shift_lead_cannot_cross_another_checked_phrase() {
    let mut notes: Vec<_> = (0..8)
        .map(|i| {
            note(
                i + 1,
                if i == 0 { 64 } else { 60 },
                i * 100_000,
                i * 100_000 + 50_000,
            )
        })
        .collect();
    notes.push(note(9, 63, 2_000_000, 2_050_000));
    notes.extend((9..16).map(|i| {
        let start = 2_600_000 + (i - 9) * 500_000;
        note(i + 1, 60, start, start + 50_000)
    }));
    let mask: Vec<_> = (0..16)
        .map(|i| {
            if i == 0 || i > 8 {
                Owner::Human
            } else {
                Owner::Piano
            }
        })
        .collect();
    let mut config = settings(Choice::Adaptive {
        ceiling: Level::Easy,
    });
    let manual = ManualTiming {
        hold_ms: 20,
        modifier_lead_ms: 1500,
        max_notes_per_burst: 128,
        burst_gap_ms: 2,
    };
    config.timing.choice = TimingChoice::Manual(manual);
    config.timing.modifier_lead_ms = 1500;
    config.timing.dispatch_checked = true;
    keyboard(&notes[..8], &mask[..8], &layout(), config, &mut || false).unwrap();
    keyboard(&notes[8..], &mask[8..], &layout(), config, &mut || false).unwrap();
    let owners = std::array::from_fn(|_| mask.clone());
    let error = adaptive(&notes, &owners, &[0..8, 8..16], config).unwrap_err();
    assert_eq!(error.reason, Reason::UnsafeBoundary);
    assert_eq!(error.phrase, Some(1));
    config.timing.modifier_lead_ms = 9000;
    assert_eq!(
        adaptive(&notes, &owners, &[0..8, 8..16], config)
            .unwrap_err()
            .reason,
        Reason::TimingBeyondHorizon
    );
}

fn large_source(count: usize) -> (Vec<PartNote>, Vec<Owner>) {
    let notes = (0..count)
        .map(|i| {
            let start = if i == 0 {
                0
            } else {
                1_000_000 + i as u64 * 50_000
            };
            note(
                i as u64,
                if i == 0 { 64 } else { 60 },
                start,
                start + 25_000,
            )
        })
        .collect();
    let owners = (0..count)
        .map(|i| if i == 0 { Owner::Human } else { Owner::Piano })
        .collect();
    (notes, owners)
}

#[test]
fn reliable_timing_survives_a_whole_human_only_phrase_in_the_public_plan() {
    // Both accompaniment attacks are outside the human profile. Thus every
    // level has the same intervening eight-note human-only phrase. A large
    // explicit burst gap remains in force while no program edges are sent.
    let mut notes = vec![note(1, 67, 0, 50_000)];
    for i in 1..8 {
        let start = 150_000 + i * 100_000;
        notes.push(note(i + 1, 60, start, start + 50_000));
    }
    for i in 0..8 {
        let start = 2_100_000 + i * 100_000;
        notes.push(note(i + 9, 60, start, start + 50_000));
    }
    notes.push(note(17, 67, 4_050_000, 4_100_000));
    let profile = PartProfile {
        notes_per_second: 30.,
        held_keys: 1,
        repeat_ms: 15.,
        lowest: 60,
        highest: 60,
        travel_us: 0,
        shift_us: 0,
        chords: vec![],
    };
    let mut physical = [None; 128];
    physical[60] = Some(Key {
        code: 2,
        shift: false,
    });
    physical[67] = Some(Key {
        code: 3,
        shift: false,
    });
    let mut config = settings(Choice::Adaptive {
        ceiling: Level::Easy,
    });
    config.timing.mode = Profile::Reliable;
    config.timing.choice = TimingChoice::Manual(ManualTiming {
        hold_ms: 20,
        modifier_lead_ms: 2,
        max_notes_per_burst: 128,
        burst_gap_ms: 10_000,
    });
    config.timing.burst_gap_ms = 10_000;
    config.timing.dispatch_checked = true;
    let source = LocalPlan::prepare(&notes, &profile, 100, Some(Level::Easy)).unwrap();
    assert_eq!(source.parts(), [0..8, 8..16, 16..17]);
    for level in Level::ALL {
        assert!(
            source.fixed(level)[8..16]
                .iter()
                .all(|owner| *owner == Owner::Human)
        );
    }
    let error =
        GameAssistPlan::prepare(&source, &physical, config, &AtomicBool::new(false)).unwrap_err();
    assert_eq!(error.reason, Reason::UnsafeBoundary);
    assert_eq!(error.phrase, Some(2));
    assert_eq!(source.notes(), notes);
    // Retain the established conservative release-to-next-event interval,
    // including its exact boundary, without retiming any accepted attack.
    for (start, allowed) in [(10_049_999, false), (10_050_000, true)] {
        notes[16].start_us = start;
        notes[16].end_us = start + 50_000;
        let source = LocalPlan::prepare(&notes, &profile, 100, Some(Level::Easy)).unwrap();
        let result = GameAssistPlan::prepare(&source, &physical, config, &AtomicBool::new(false));
        if allowed {
            let plan = result.unwrap();
            assert_eq!(plan.checked_variants(), 15);
            assert_eq!(
                plan.phrase(2, Level::Easy).unwrap().edges()[0].at_us,
                start as i64
            );
            assert_eq!(plan.notes(), notes);
        } else {
            assert_eq!(result.unwrap_err().reason, Reason::UnsafeBoundary);
        }
    }
}

#[test]
fn exact_adaptive_limit_is_checked_in_all_five_variants_and_one_more_is_rejected() {
    let (mut notes, mut owners) = large_source(MAX_ADAPTIVE_NOTES);
    let config = settings(Choice::Adaptive {
        ceiling: Level::Beginner,
    });
    let plan = run(&notes, &owners, config).unwrap();
    assert_eq!(plan.checked_variants(), 5);
    assert_eq!(plan.notes().len(), MAX_ADAPTIVE_NOTES);
    assert_eq!(
        plan.phrase(0, Level::Beginner).unwrap().edges().len(),
        2 * (MAX_ADAPTIVE_NOTES - 1)
    );
    drop(plan);
    let start = notes.last().unwrap().end_us + 100_000;
    notes.push(note(MAX_ADAPTIVE_NOTES as u64, 60, start, start + 25_000));
    owners.push(Owner::Piano);
    assert_eq!(
        run(&notes, &owners, config).unwrap_err().reason,
        Reason::AdaptiveTooLarge
    );
    // A failed adaptive request does not silently choose this valid fixed one.
    let fixed = run(&notes, &owners, settings(Choice::Fixed(Level::Beginner))).unwrap();
    assert_eq!(fixed.checked_variants(), 1);
}

#[test]
fn fixed_limit_and_256_phrase_limit_are_enforced_before_publication() {
    let (notes, owners) = large_source(MAX_FIXED_NOTES + 1);
    assert_eq!(fixed(&notes, &owners).unwrap_err().reason, Reason::TooLarge);
    let mut notes = Vec::new();
    let mut parts = Vec::new();
    for phrase in 0..=MAX_PHRASES {
        let first = notes.len();
        for index in 0..8 {
            let start = phrase as u64 * 5_000_000 + index * 500_000;
            notes.push(note(
                notes.len() as u64,
                if index == 0 { 64 } else { 60 },
                start,
                start + 50_000,
            ));
        }
        parts.push(first..notes.len());
    }
    let owners = std::array::from_fn(|_| {
        (0..notes.len())
            .map(|i| {
                if i % 8 == 0 {
                    Owner::Human
                } else {
                    Owner::Piano
                }
            })
            .collect::<Vec<_>>()
    });
    let config = settings(Choice::Adaptive {
        ceiling: Level::Medium,
    });
    assert_eq!(
        adaptive(&notes, &owners, &parts, config)
            .unwrap_err()
            .reason,
        Reason::InvalidPhrase
    );
    notes.truncate(MAX_PHRASES * 8);
    let owners = owners.map(|mut owner| {
        owner.truncate(notes.len());
        owner
    });
    parts.truncate(MAX_PHRASES);
    let plan = adaptive(&notes, &owners, &parts, config).unwrap();
    assert_eq!(plan.phrases().len(), MAX_PHRASES);
    assert_eq!(plan.checked_variants(), MAX_PHRASES * 5);
}

#[test]
fn cancellation_during_work_and_at_final_publication_returns_no_plan() {
    let (notes, owners) = large_source(1024);
    let original = notes.clone();
    let part = 0..notes.len();
    let parts = std::slice::from_ref(&part);
    let source = || Source {
        notes: &notes,
        fixed: [&owners; 5],
        phrases: parts,
        speed: 100,
    };
    let config = settings(Choice::Adaptive {
        ceiling: Level::Easy,
    });
    let count = Cell::new(0);
    prepare(source(), &layout(), config, &mut || {
        count.set(count.get() + 1);
        false
    })
    .unwrap();
    let final_checkpoint = count.get();
    assert!(final_checkpoint > 40);
    for cancel_at in [1, final_checkpoint / 2, final_checkpoint] {
        let calls = Cell::new(0);
        let stop = AtomicBool::new(false);
        let error = prepare(source(), &layout(), config, &mut || {
            calls.set(calls.get() + 1);
            if calls.get() == cancel_at {
                stop.store(true, Ordering::Release);
            }
            stop.load(Ordering::Acquire)
        })
        .unwrap_err();
        assert_eq!(error.reason, Reason::Cancelled);
        assert_eq!(calls.get(), cancel_at);
        assert_eq!(notes, original);
    }
}
