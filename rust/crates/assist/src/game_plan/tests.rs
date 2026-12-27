use super::*;
use crate::{Fingering, PartProfile};

fn note(id: u64, pitch: u8, start_us: u64, duration_us: u64) -> PartNote {
    PartNote {
        id,
        pitch,
        start_us,
        end_us: start_us + duration_us,
        input: Some(Fingering {
            key: pitch,
            shift: false,
        }),
        melody: true,
        piano_supported: true,
    }
}

fn layout(entries: &[(u8, u8, bool)]) -> Layout {
    let mut result = [None; 128];
    for &(pitch, code, shift) in entries {
        result[usize::from(pitch)] = Some(Key { code, shift });
    }
    result
}

fn virtual_mapping() -> Layout {
    // Same physical positions as the application's piano61-v1 mapping.
    std::array::from_fn(|pitch| {
        Skill::virtual_fingering(pitch as u8).map(|input| Key {
            code: VIRTUAL_SCANS[usize::from(input.key)],
            shift: input.shift,
        })
    })
}

fn part(
    notes: &[PartNote],
    owners: &[Owner],
    mapping: &Layout,
    offset: f64,
    both: bool,
) -> Result<GamePhrasePlan, GamePlanError> {
    prepare_part(
        notes,
        owners,
        mapping,
        offset,
        0..notes.len(),
        both,
        &AtomicBool::new(false),
    )
}

fn profile() -> PartProfile {
    PartProfile {
        notes_per_second: 30.0,
        held_keys: 10,
        repeat_ms: 15.0,
        lowest: 0,
        highest: 127,
        travel_us: 0,
        shift_us: 0,
        chords: vec![u128::MAX],
    }
}

fn raw_local(notes: &[PartNote], selected: Level) -> LocalPlan {
    LocalPlan::prepare(notes, &profile(), 100, Some(selected)).unwrap()
}

fn measured(offset: f64) -> Skill {
    Skill::decode(
        format!(
            r#"{{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm",
        "TestedUtc":"2026-12-27T00:00:00.0000000Z","NotesPerSecond":3,"RepeatGapMs":200,
        "MaxTravel":8,"ChordKeys":1,"TimingOffsetMs":{offset},"TimingSpreadMs":10,
        "Correct":72,"Total":72,"Wrong":0,"VerifiedChords":[]}}"#
        )
        .as_bytes(),
    )
    .unwrap()
}

fn phrases(count: u64) -> Vec<PartNote> {
    (0..count)
        .flat_map(|phrase| {
            (0..8).flat_map(move |beat| {
                let at = 1_000_000 + phrase * 10_000_000 + beat * 500_000;
                let id = phrase * 16 + beat * 2;
                let mut bass = note(id, 48, at, 100_000);
                bass.melody = false;
                [bass, note(id + 1, 60, at, 100_000)]
            })
        })
        .collect()
}

fn exact_virtual_notes() -> Vec<PartNote> {
    [
        (41, 36, 0, 100_000),
        (43, 60, 500_000, 20_000),
        (47, 36, 2_000_000, 100_000),
    ]
    .into_iter()
    .map(|(id, pitch, start, duration)| PartNote {
        input: Skill::virtual_fingering(pitch),
        ..note(id, pitch, start, duration)
    })
    .collect()
}

#[test]
fn exact_virtual_assignment_keeps_owners_ids_times_and_baseline_identity() {
    let notes = exact_virtual_notes();
    let owners = [Owner::Human, Owner::Piano, Owner::Human];
    for level in Level::ALL {
        let game = GameFixedPlan::from_virtual_assignment(
            &notes,
            &owners,
            level,
            &virtual_mapping(),
            None,
            GameVirtualTiming {
                speed_percent: 85,
                offset_ms: -12.345,
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(game.source().notes(), notes);
        assert_eq!(game.part().owners(), owners);
        assert_eq!(game.level(), level);
        assert_eq!(game.source().speed_percent(), Some(85));
        assert_eq!(game.source().offset_ms().to_bits(), (-12.345f64).to_bits());
        assert!(game.source().skill_identity().is_none());
        assert!(
            game.part()
                .edges()
                .iter()
                .all(|edge| edge.note_id == Some(43))
        );
        assert_eq!(game.part().edges()[0].at_us, 500_000);
        assert_eq!(game.part().edges()[1].at_us, 520_000);
    }
}

#[test]
fn exact_virtual_assignment_validates_capacity_without_substituting_an_easier_mask() {
    let mut notes = exact_virtual_notes();
    notes[1].start_us = 0;
    notes[1].end_us = 100_000;
    let owners = [Owner::Human, Owner::Human, Owner::Piano];
    let before = notes.clone();
    let result = GameFixedPlan::from_virtual_assignment(
        &notes,
        &owners,
        Level::Expert,
        &virtual_mapping(),
        None,
        GameVirtualTiming {
            speed_percent: 100,
            offset_ms: 0.,
        },
        &AtomicBool::new(false),
    );
    assert!(matches!(result.unwrap_err().issue, GameIssue::Local(_)));
    assert_eq!(notes, before);
    assert_eq!(owners, [Owner::Human, Owner::Human, Owner::Piano]);
}

#[test]
fn exact_virtual_assignment_measured_offset_and_profile_are_not_quantized() {
    let notes = exact_virtual_notes();
    let owners = [Owner::Human, Owner::Piano, Owner::Human];
    let skill = measured(1.234567890123);
    let timing = GameVirtualTiming {
        speed_percent: 70,
        offset_ms: skill.offset_ms(),
    };
    let game = GameFixedPlan::from_virtual_assignment(
        &notes,
        &owners,
        Level::Easy,
        &virtual_mapping(),
        Some(&skill),
        timing,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(game.source().notes(), notes);
    assert_eq!(
        game.source().skill_identity(),
        Some(skill.identity_bytes().as_slice())
    );
    assert_eq!(game.source().speed_percent(), Some(70));
    assert_eq!(
        game.source().offset_ms().to_bits(),
        timing.offset_ms.to_bits()
    );
    assert_eq!(
        GameFixedPlan::from_virtual_assignment(
            &notes,
            &owners,
            Level::Easy,
            &virtual_mapping(),
            Some(&skill),
            GameVirtualTiming {
                offset_ms: 1.235,
                ..timing
            },
            &AtomicBool::new(false),
        )
        .unwrap_err()
        .issue,
        GameIssue::InvalidOffset
    );
}

#[test]
fn exact_virtual_assignment_refuses_stale_layout_bad_mask_short_hold_and_cancel() {
    let notes = exact_virtual_notes();
    let owners = [Owner::Human, Owner::Piano, Owner::Human];
    let timing = GameVirtualTiming {
        speed_percent: 100,
        offset_ms: 0.,
    };
    assert_eq!(
        GameFixedPlan::from_virtual_assignment(
            &notes,
            &owners[..2],
            Level::Medium,
            &virtual_mapping(),
            None,
            timing,
            &AtomicBool::new(false),
        )
        .unwrap_err()
        .issue,
        GameIssue::InvalidAssignment
    );
    let mut mapping = virtual_mapping();
    mapping[60].as_mut().unwrap().code = 21;
    assert_eq!(
        GameFixedPlan::from_virtual_assignment(
            &notes,
            &owners,
            Level::Medium,
            &mapping,
            None,
            timing,
            &AtomicBool::new(false),
        )
        .unwrap_err()
        .issue,
        GameIssue::SkillMapping
    );
    let mut short = notes.clone();
    short[1].end_us = short[1].start_us + 14_999;
    assert_eq!(
        GameFixedPlan::from_virtual_assignment(
            &short,
            &owners,
            Level::Medium,
            &virtual_mapping(),
            None,
            timing,
            &AtomicBool::new(false),
        )
        .unwrap_err()
        .issue,
        GameIssue::KeyboardConflict
    );
    assert_eq!(
        GameFixedPlan::from_virtual_assignment(
            &notes,
            &owners,
            Level::Medium,
            &virtual_mapping(),
            None,
            timing,
            &AtomicBool::new(true),
        )
        .unwrap_err()
        .issue,
        GameIssue::Cancelled
    );
    let mut wrong = notes.clone();
    wrong[0].input.as_mut().unwrap().key = 7;
    assert_eq!(
        GameFixedPlan::from_virtual_assignment(
            &wrong,
            &owners,
            Level::Medium,
            &virtual_mapping(),
            None,
            timing,
            &AtomicBool::new(false),
        )
        .unwrap_err()
        .issue,
        GameIssue::InconsistentMapping
    );
}

#[test]
fn original_legacy_fixture_keeps_program_edges_and_exact_merged_shift() {
    // Release3187/Tests/Performance3187Tests.cs, original IDs 20001..20004.
    // Its executed outcomes are retained in reference/performance3187.txt.
    let notes = [
        note(20001, 65, 1_000_000, 100_000),
        note(20002, 66, 1_000_000, 150_000),
        note(20003, 67, 2_000_000, 100_000),
        note(20004, 68, 2_040_000, 160_000),
    ];
    let owners = [Owner::Human, Owner::Piano, Owner::Piano, Owner::Piano];
    let keys = layout(&[
        (65, 30, false),
        (66, 48, false),
        (67, 46, true),
        (68, 32, true),
    ]);
    let prepared = part(&notes, &owners, &keys, 0.0, true).unwrap();
    assert_eq!((prepared.report.human, prepared.report.program), (1, 3));
    let expected = [
        (1_000_000, 48, true, Some(20002)),
        (1_150_000, 48, false, Some(20002)),
        (1_992_000, SHIFT, true, None),
        (2_000_000, 46, true, Some(20003)),
        (2_040_000, 32, true, Some(20004)),
        (2_100_000, 46, false, Some(20003)),
        (2_200_000, 32, false, Some(20004)),
        (2_208_000, SHIFT, false, None),
    ];
    assert_eq!(
        prepared
            .edges
            .iter()
            .map(|e| (e.at_us, e.code, e.down, e.note_id))
            .collect::<Vec<_>>(),
        expected
    );
    let reverse = part(
        &notes.into_iter().rev().collect::<Vec<_>>(),
        &owners.into_iter().rev().collect::<Vec<_>>(),
        &keys,
        0.,
        true,
    )
    .unwrap();
    assert_eq!(reverse.edges, prepared.edges);
    assert!(!prepared.edges.iter().any(|e| e.note_id == Some(20001)));
    let reference = include_str!("../../../../reference/performance3187.txt");
    for outcome in [
        "game plan keeps distinct simultaneous natural keys and merges only automatic Shift",
        "no physical-user key is emitted in automatic schedule",
        "automatic Shift leads and follows overlapping black attacks",
        "game schedule is deterministic",
    ] {
        assert!(
            reference
                .lines()
                .any(|line| line == format!("PASS {outcome}"))
        );
    }
}

#[test]
fn legacy_same_key_shift_short_hold_and_unmapped_refusals_have_no_schedule() {
    let human = note(20001, 65, 1_000_000, 100_000);
    let keys = layout(&[(65, 30, false), (66, 48, false), (67, 46, true)]);
    let repeated = part(
        &[human, note(20005, 65, 1_250_000, 100_000)],
        &[Owner::Human, Owner::Piano],
        &keys,
        0.,
        true,
    )
    .unwrap_err();
    assert_eq!(repeated.report.key_conflicts, 1);
    let shifted = part(
        &[human, note(20006, 67, 1_000_000, 80_000)],
        &[Owner::Human, Owner::Piano],
        &keys,
        0.,
        true,
    )
    .unwrap_err();
    assert_eq!(shifted.report.shift_conflicts, 1);
    let mut black = keys;
    black[65].as_mut().unwrap().shift = true;
    assert_eq!(
        part(
            &[human, note(20008, 67, 1_000_000, 80_000)],
            &[Owner::Human, Owner::Piano],
            &black,
            0.,
            true
        )
        .unwrap_err()
        .report
        .shift_conflicts,
        1
    );
    let short = part(
        &[human, note(20011, 66, 1_000_000, 2_000)],
        &[Owner::Human, Owner::Piano],
        &keys,
        0.,
        true,
    )
    .unwrap_err();
    assert_eq!(short.report.short_holds, 1);
    assert_eq!(
        part(
            &[human, note(20012, 64, 1_000_000, 100_000)],
            &[Owner::Human, Owner::Piano],
            &keys,
            0.,
            true
        )
        .unwrap_err()
        .report
        .unsupported,
        1
    );
    assert_eq!(
        part(
            &[human, human, note(2, 66, 2_000_000, 100_000)],
            &[Owner::Human, Owner::Human, Owner::Piano],
            &keys,
            0.,
            true
        )
        .unwrap_err()
        .report
        .unsupported,
        1
    );
}

#[test]
fn exact_reservation_boundaries_and_fractional_offsets_never_round_early() {
    let keys = layout(&[(60, 2, false)]);
    for offset in [-250., -0.125, 0., 0.125, 250.] {
        let human_end = (1100.0_f64 + offset + 130.).max(1100.) + 20.;
        let next = ((human_end + 12.) * 1000.).round() as u64;
        for early in [0, 1] {
            let notes = [
                note(1, 60, 1_000_000, 100_000),
                note(2, 60, next - early, 15_000),
            ];
            let result = part(&notes, &[Owner::Human, Owner::Piano], &keys, offset, true);
            assert_eq!(result.is_ok(), early == 0, "offset={offset}, early={early}");
        }
    }
    // A negative correction extends the reservation before the nominal onset.
    assert!(
        part(
            &[
                note(1, 60, 573_000, 15_000),
                note(2, 60, 1_000_000, 100_000)
            ],
            &[Owner::Piano, Owner::Human],
            &keys,
            -250.,
            true
        )
        .is_ok()
    );
    assert!(
        part(
            &[
                note(1, 60, 573_001, 15_000),
                note(2, 60, 1_000_000, 100_000)
            ],
            &[Owner::Piano, Owner::Human],
            &keys,
            -250.,
            true
        )
        .is_err()
    );
    for next in [38_999, 39_000] {
        let result = part(
            &[note(1, 60, 0, 15_000), note(2, 60, next, 15_000)],
            &[Owner::Piano; 2],
            &keys,
            0.,
            false,
        );
        assert_eq!(result.is_ok(), next == 39_000);
    }
}

#[test]
fn every_cross_owner_shift_combination_is_checked_without_changing_notes() {
    for human_shift in [false, true] {
        for program_shift in [false, true] {
            let keys = layout(&[(60, 2, human_shift), (62, 3, program_shift)]);
            let notes = [
                note(1, 60, 1_000_000, 100_000),
                note(2, 62, 1_000_000, 100_000),
            ];
            let result = part(&notes, &[Owner::Human, Owner::Piano], &keys, 0., true);
            assert_eq!(result.is_ok(), !human_shift && !program_shift);
            if let Err(error) = result {
                assert_eq!(error.report.shift_conflicts, 1);
            }
        }
    }
}

#[test]
fn signed_lead_exact_hold_and_legacy_virtual_key_tie_order_are_retained() {
    let keys = layout(&[(60, 2, true), (62, 11, true), (64, 30, false)]);
    let notes = [
        note(1, 60, 0, 15_000),
        note(2, 62, 0, 15_000),
        note(3, 64, 1_000_000, 100_000),
    ];
    let ready = part(
        &notes,
        &[Owner::Piano, Owner::Piano, Owner::Human],
        &keys,
        0.,
        true,
    )
    .unwrap();
    assert_eq!(ready.required_lead_us(), 8000);
    assert_eq!(
        ready.edges[0],
        GameKeyEdge {
            at_us: -8000,
            code: SHIFT,
            down: true,
            note_id: None
        }
    );
    // Legacy VK '0' < '1', whereas their scan codes are 11 > 2.
    assert_eq!((ready.edges[1].code, ready.edges[2].code), (11, 2));
    assert_eq!((ready.edges[3].code, ready.edges[4].code), (11, 2));
    assert_eq!(ready.edges.last().unwrap().at_us, 23_000);
    let mut short = notes;
    short[0].end_us = 14_999;
    assert_eq!(
        part(
            &short,
            &[Owner::Piano, Owner::Piano, Owner::Human],
            &keys,
            0.,
            true
        )
        .unwrap_err()
        .report
        .short_holds,
        1
    );
}

#[test]
fn invalid_source_offsets_owners_duration_and_reserved_scans_are_refused() {
    let keys = layout(&[(60, 2, false), (62, 3, false)]);
    let notes = [note(1, 60, 0, 100_000), note(2, 62, 0, 100_000)];
    for offset in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        250.0001,
        -250.0001,
    ] {
        assert_eq!(
            part(&notes, &[Owner::Human, Owner::Piano], &keys, offset, true)
                .unwrap_err()
                .issue,
            GameIssue::InvalidOffset
        );
    }
    assert_eq!(
        part(&notes, &[Owner::Human, Owner::Unavailable], &keys, 0., true)
            .unwrap_err()
            .report
            .unsupported,
        1
    );
    assert_eq!(
        part(&notes, &[Owner::Human], &keys, 0., true)
            .unwrap_err()
            .issue,
        GameIssue::InvalidAssignment
    );
    for code in [0, 1, 12, SHIFT, 0x36, 0x3b, 0xff] {
        let mut invalid = keys;
        invalid[62] = Some(Key { code, shift: false });
        assert_eq!(
            part(&notes, &[Owner::Human, Owner::Piano], &invalid, 0., true)
                .unwrap_err()
                .report
                .unsupported,
            1
        );
    }
    // A tiny human duration uses the legacy 1ms reservation, without editing
    // the stored note. It must not escape the four-hour cap near the end.
    let late = [note(1, 60, MAX_US - 500, 1), note(2, 62, 0, 100_000)];
    assert_eq!(
        part(&late, &[Owner::Human, Owner::Piano], &keys, 0., true)
            .unwrap_err()
            .report
            .unsupported,
        1
    );
}

#[test]
fn measured_adapters_preserve_source_tempo_skill_and_physical_mapping() {
    let notes = phrases(1);
    let original = notes.clone();
    let skill = measured(0.125);
    let identity = skill.identity_bytes();
    let mapping = virtual_mapping();
    for speed in [50, 70, 85, 100] {
        let local = LocalPlan::prepare_with_virtual_skill(&notes, &skill, speed, Some(Level::Easy))
            .unwrap();
        let plan = GameFixedPlan::with_virtual_skill(&notes, &skill, speed, Level::Easy, &mapping)
            .unwrap();
        assert_eq!(plan.source().notes(), local.notes());
        assert_eq!(plan.part().owners(), local.fixed(Level::Easy));
        assert_eq!(plan.source().mapping(), &mapping);
        assert_eq!(plan.source().offset_ms().to_bits(), 0.125_f64.to_bits());
        assert_eq!(plan.source().speed_percent(), Some(speed));
        assert_eq!(plan.source().skill_identity(), Some(identity.as_slice()));
        for edge in plan
            .part()
            .edges()
            .iter()
            .filter(|edge| edge.note_id.is_some())
        {
            let index = local
                .notes()
                .iter()
                .position(|note| Some(note.id) == edge.note_id)
                .unwrap();
            let note = &local.notes()[index];
            assert_eq!(local.fixed(Level::Easy)[index], Owner::Piano);
            assert_eq!(
                edge.at_us,
                if edge.down {
                    note.start_us
                } else {
                    note.end_us
                } as i64
            );
        }
    }
    assert_eq!(notes, original);
    assert_eq!(skill.identity_bytes(), identity);
    for pitch in [36, 60, 96] {
        let mut wrong = mapping;
        wrong[pitch].as_mut().unwrap().shift ^= true;
        assert_eq!(
            GameFixedPlan::with_virtual_skill(&notes, &skill, 100, Level::Easy, &wrong)
                .unwrap_err()
                .issue,
            GameIssue::SkillMapping
        );
    }
}

#[test]
fn adaptive_checks_every_level_in_every_phrase_before_exposing_any_edges() {
    let source = phrases(5);
    let original = source.clone();
    let skill = measured(0.0);
    let keys = virtual_mapping();
    let local =
        LocalPlan::prepare_with_virtual_skill(&source, &skill, 100, Some(Level::Beginner)).unwrap();
    let plan =
        GameAdaptivePlan::with_virtual_skill(&source, &skill, 100, Level::Beginner, &keys, 8250)
            .unwrap();
    assert_eq!((plan.phrase_count(), plan.checked_variants()), (5, 25));
    assert_eq!(plan.commit_ahead_ms(), 8500);
    assert_eq!(plan.selected(), Level::Beginner);
    let (mut human, mut program) = (0, 0);
    for (phrase, range) in local.parts().iter().enumerate() {
        let mut reports = Vec::new();
        for level in Level::ALL {
            let part = plan.phrase(phrase, level).unwrap();
            assert_eq!(part.range(), *range);
            assert_eq!(part.owners(), &local.fixed(level)[range.clone()]);
            reports.push(part.report());
        }
        human += reports.iter().map(|r| r.human).min().unwrap();
        program += reports.iter().map(|r| r.program).min().unwrap();
    }
    assert_eq!(plan.minimum_owners(), (human, program));
    assert!(human > 0 && program > 0);
    assert!(plan.phrase(5, Level::Expert).is_none());
    assert_eq!(source, original);
    // Human melodic attacks are 500ms apart. Beginner gives only some of
    // them to the human; every higher variant must still be validated.
    let mut unavailable = keys;
    unavailable[48] = None;
    let error = GameAdaptivePlan::from_local(&local, &unavailable, 0., 0).unwrap_err();
    assert_eq!(
        (error.phrase, error.level, error.checked_variants),
        (Some(0), Some(Level::Beginner), 1)
    );
    assert!(error.report.unsupported > 0);
    assert_eq!(
        GameAdaptivePlan::from_local(&local, &keys, 0., 8251)
            .unwrap_err()
            .issue,
        GameIssue::InvalidLookahead
    );
}

#[test]
fn an_unused_higher_variant_can_refuse_an_otherwise_valid_selected_plan() {
    // Beginner's only human attack consumes its density budget, so both
    // black notes stay with the program. A higher tier admits one black
    // note to the human, making the remaining synthetic Shift incompatible.
    let source = [
        note(1, 36, 0, 100_000),
        note(2, 37, 1_000_000, 100_000),
        note(3, 39, 1_000_000, 100_000),
    ];
    let skill = measured(0.0);
    let mapping = virtual_mapping();
    let local =
        LocalPlan::prepare_with_virtual_skill(&source, &skill, 100, Some(Level::Beginner)).unwrap();
    assert_eq!(
        local.fixed(Level::Beginner),
        [Owner::Human, Owner::Piano, Owner::Piano]
    );
    assert!(GameFixedPlan::from_local(&local, Level::Beginner, &mapping, 0.).is_ok());
    let error = GameAdaptivePlan::from_local(&local, &mapping, 0., 0).unwrap_err();
    assert_eq!(
        (error.phrase, error.level, error.checked_variants),
        (Some(0), Some(Level::Medium), 3)
    );
    assert_eq!(error.issue, GameIssue::KeyboardConflict);
    assert!(error.report.shift_conflicts > 0);
    assert_eq!(local.owners(), [Owner::Human, Owner::Piano, Owner::Piano]);
}

#[test]
fn fixed_production_adapter_retains_signed_preroll_and_unmeasured_provenance() {
    let mut source = [note(1, 37, 0, 100_000), note(2, 60, 1_000_000, 100_000)];
    source[0].input = None;
    let local = raw_local(&source, Level::Expert);
    let mapping = layout(&[(37, 2, true), (60, 3, false)]);
    let ready = GameFixedPlan::from_local(&local, Level::Expert, &mapping, 0.).unwrap();
    assert_eq!(ready.required_lead_us(), 8000);
    assert_eq!(ready.part().edges()[0].at_us, -8000);
    assert_eq!(ready.source().notes(), local.notes());
    assert_eq!(ready.source().mapping(), &mapping);
    assert!(ready.source().skill_identity().is_none());
    assert!(ready.source().speed_percent().is_none());
}

#[test]
fn generic_physical_mapping_cannot_override_the_human_fingering_contract() {
    let mut notes = [
        note(1, 60, 0, 100_000),
        note(2, 62, 0, 100_000),
        note(3, 64, 2_000_000, 100_000),
    ];
    notes[0].input = Some(Fingering {
        key: 0,
        shift: false,
    });
    notes[1].input = Some(Fingering {
        key: 1,
        shift: false,
    });
    notes[2].input = None;
    let local = raw_local(&notes, Level::Expert);
    assert_eq!(
        local.fixed(Level::Expert),
        [Owner::Human, Owner::Human, Owner::Piano]
    );
    let valid = layout(&[(60, 2, false), (62, 3, false), (64, 4, false)]);
    assert!(GameFixedPlan::from_local(&local, Level::Expert, &valid, 0.).is_ok());
    let wrong_shift = layout(&[(60, 2, false), (62, 2, true), (64, 4, false)]);
    assert_eq!(
        GameFixedPlan::from_local(&local, Level::Expert, &wrong_shift, 0.)
            .unwrap_err()
            .issue,
        GameIssue::InconsistentMapping
    );
    let alias = layout(&[(60, 2, false), (62, 2, false), (64, 4, false)]);
    assert_eq!(
        GameFixedPlan::from_local(&local, Level::Expert, &alias, 0.)
            .unwrap_err()
            .issue,
        GameIssue::InconsistentMapping
    );
    assert_eq!(
        GameAdaptivePlan::from_local(&local, &wrong_shift, 0., 0)
            .unwrap_err()
            .issue,
        GameIssue::InconsistentMapping
    );
}

#[test]
fn adaptive_rejects_global_alias_across_phrases_and_never_uses_piano_support_as_mapping() {
    let mut source = phrases(2);
    for note in &mut source {
        if note.pitch == 48 {
            note.input = None;
            note.pitch = if note.start_us < 10_000_000 { 48 } else { 50 };
        }
    }
    let local = raw_local(&source, Level::Medium);
    assert_eq!(local.parts().len(), 2);
    let mapping = layout(&[(48, 2, false), (50, 2, false), (60, 3, false)]);
    assert_eq!(
        GameAdaptivePlan::from_local(&local, &mapping, 0., 0)
            .unwrap_err()
            .issue,
        GameIssue::InconsistentMapping
    );
    assert_eq!(
        GameFixedPlan::from_local(&local, Level::Medium, &mapping, 0.)
            .unwrap_err()
            .issue,
        GameIssue::InconsistentMapping
    );
    let mut source = [note(1, 60, 0, 100_000), note(2, 62, 0, 100_000)];
    source[0].piano_supported = false;
    source[1].input = None;
    let local = raw_local(&source, Level::Expert);
    // A software-bank flag does not prohibit a physical human note.
    assert!(
        GameFixedPlan::from_local(
            &local,
            Level::Expert,
            &layout(&[(60, 2, false), (62, 3, false)]),
            0.
        )
        .is_ok()
    );
}

#[test]
fn single_owner_phrase_is_legal_but_a_whole_or_variant_chain_needs_both() {
    let human_note = note(1, 60, 0, 100_000);
    let mapping = layout(&[(60, 2, false)]);
    assert!(
        part(&[human_note], &[Owner::Human], &mapping, 0., false)
            .unwrap()
            .edges()
            .is_empty()
    );
    assert_eq!(
        part(&[human_note], &[Owner::Human], &mapping, 0., true)
            .unwrap_err()
            .issue,
        GameIssue::MissingPart
    );
    let source: Vec<_> = (0..8)
        .map(|id| {
            let mut item = note(id, 60, id * 2_000_000, 100_000);
            item.input = None;
            item
        })
        .collect();
    let local = raw_local(&source, Level::Expert);
    assert_eq!(
        GameAdaptivePlan::from_local(&local, &mapping, 0., 0)
            .unwrap_err()
            .issue,
        GameIssue::MissingPart
    );
    let source: Vec<_> = (0..16)
        .map(|id| {
            let program = id >= 8;
            let mut item = note(
                id,
                if program { 62 } else { 60 },
                id * 2_000_000 + if program { 4_000_000 } else { 0 },
                100_000,
            );
            if program {
                item.input = None;
            }
            item
        })
        .collect();
    let local = raw_local(&source, Level::Expert);
    let mapping = layout(&[(60, 2, false), (62, 3, false)]);
    let ready = GameAdaptivePlan::from_local(&local, &mapping, 0., 0).unwrap();
    assert_eq!(ready.phrase_count(), 2);
    assert_eq!(ready.minimum_owners(), (8, 8));
    for level in Level::ALL {
        assert_eq!(ready.phrase(0, level).unwrap().report().program, 0);
        assert_eq!(ready.phrase(1, level).unwrap().report().human, 0);
    }
}

#[test]
fn an_accepted_local_piano_assignment_is_not_a_keyboard_admission() {
    let mut source = [note(1, 60, 0, 100_000), note(2, 62, 0, 100_000)];
    source[1].input = None;
    let local = raw_local(&source, Level::Expert);
    assert!(
        local.counts().playable(),
        "the original local-only gate accepts this arrangement"
    );
    assert_eq!(local.fixed(Level::Expert), [Owner::Human, Owner::Piano]);
    let mapping = layout(&[(60, 2, false), (62, 3, true)]);
    let error = GameFixedPlan::from_local(&local, Level::Expert, &mapping, 0.).unwrap_err();
    assert_eq!(error.issue, GameIssue::KeyboardConflict);
    assert_eq!(error.report.shift_conflicts, 1);
    assert_eq!(local.owners(), [Owner::Human, Owner::Piano]);
}

#[test]
fn caps_and_cancellation_are_admission_failures_without_partial_plans() {
    let skill = measured(0.0);
    let mapping = virtual_mapping();
    let oversized = vec![note(1, 60, 0, 100_000); MAX_FIXED_NOTES + 1];
    let fixed = GameFixedPlan::with_virtual_skill(&oversized, &skill, 100, Level::Medium, &mapping)
        .unwrap_err();
    assert_eq!(fixed.issue, GameIssue::TooManyNotes);
    assert!(fixed.report.too_large);
    let adaptive = GameAdaptivePlan::with_virtual_skill(
        &oversized[..MAX_ADAPTIVE_NOTES + 1],
        &skill,
        100,
        Level::Medium,
        &mapping,
        0,
    )
    .unwrap_err();
    assert_eq!(adaptive.issue, GameIssue::TooManyNotes);
    assert_eq!(adaptive.checked_variants, 0);
    let local =
        LocalPlan::prepare_with_virtual_skill(&phrases(1), &skill, 100, Some(Level::Medium))
            .unwrap();
    let stop = AtomicBool::new(true);
    assert_eq!(
        GameFixedPlan::from_local_cancellable(&local, Level::Medium, &mapping, 0., &stop)
            .unwrap_err()
            .issue,
        GameIssue::Cancelled
    );
    assert_eq!(
        GameAdaptivePlan::from_local_cancellable(&local, &mapping, 0., 0, &stop)
            .unwrap_err()
            .issue,
        GameIssue::Cancelled
    );
}
