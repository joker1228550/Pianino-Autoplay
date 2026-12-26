fn measured_fixture() -> Skill {
    Skill::decode(br#"{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-26T01:00:00.0000000Z","NotesPerSecond":3,"RepeatGapMs":200,"MaxTravel":8,"ChordKeys":1,"TimingOffsetMs":0,"TimingSpreadMs":1,"Correct":12,"Total":12,"Wrong":0,"VerifiedChords":[]}"#).unwrap()
}

use super::*;
use crate::{Fingering, PartProfile, fixed::Skill};
use std::{cell::Cell, collections::HashMap};

const LETTERS: &[u8; 36] = b"1234567890QWERTYUIOPASDFGHJKLZXCVBNM";

fn projection() -> Projection {
    let mut keys = [None; 128];
    for (index, &vk) in LETTERS.iter().enumerate() {
        keys[index] = PianoKey::from_legacy_vk(vk);
    }
    Projection::new(keys).unwrap()
}

fn legacy_projection() -> Projection {
    let mut keys = [None; 128];
    for &vk in LETTERS {
        keys[usize::from(vk)] = PianoKey::from_legacy_vk(vk);
    }
    Projection::new(keys).unwrap()
}

fn measured_projection() -> Projection {
    projection()
}

fn note(id: u64, key: u8, shift: bool, start_us: u64, duration_us: u64) -> PartNote {
    PartNote {
        id,
        pitch: 60,
        start_us,
        end_us: start_us + duration_us,
        input: Some(Fingering { key, shift }),
        melody: true,
        piano_supported: true,
    }
}

fn profile() -> PartProfile {
    PartProfile {
        notes_per_second: 30.0,
        held_keys: 1,
        repeat_ms: 15.0,
        lowest: 36,
        highest: 96,
        travel_us: 0,
        shift_us: 0,
        chords: Vec::new(),
    }
}

fn song(count: usize) -> Vec<PartNote> {
    (0..count)
        .map(|index| {
            let key = (index % 36) as u8;
            PartNote {
                pitch: 36 + key,
                ..note(index as u64, key, false, index as u64 * 100_000, 15_000)
            }
        })
        .collect()
}

fn local(notes: &[PartNote]) -> LocalPlan {
    LocalPlan::prepare(notes, &profile(), 100, Some(Level::Beginner)).unwrap()
}

fn static_plan(notes: &[PartNote], owners: &[Owner], offset_ms: f64) -> Result<Variant, Failure> {
    validate_notes(notes, Scope::default(), &|| false)?;
    keyboard(
        notes,
        owners,
        &projection(),
        offset_ms,
        Scope::default(),
        &|| false,
    )
}

fn assert_key_conflict(result: Result<Variant, Failure>, expected: u64, previous: u64) {
    assert!(matches!(result, Err(Failure {
        issue: Issue::Conflict { id, conflict: Conflict::Key { previous_note, .. } }, ..
    }) if id == expected && previous_note == previous));
}

#[test]
fn physical_identity_is_canonical_across_explicit_input_formats() {
    let scan = PianoKey::from_scan_code(0x1e).unwrap();
    let legacy = PianoKey::from_legacy_vk(b'A').unwrap();
    assert_eq!(scan, legacy);
    assert_eq!(legacy.scan_code().code(), 0x1e);
    assert_eq!(PhysicalKey::LeftShift.scan_code().code(), 0x2a);
    assert_eq!(PianoKey::from_scan_code(b'A'), None);
    assert_eq!(PianoKey::from_legacy_vk(0x1e), None);
    assert_eq!(PianoKey::from_scan_code(0x2a), None);
    assert_eq!(PianoKey::from_legacy_vk(b';'), None);
    let mut keys = [None; 128];
    keys[7] = Some(scan);
    keys[84] = Some(legacy);
    assert_eq!(
        Projection::new(keys),
        Err(ProjectionError::AliasedPhysicalKey {
            first: 7,
            second: 84,
            key: legacy,
        })
    );
    keys[84] = None;
    let accepted = Projection::new(keys).unwrap();
    assert_eq!(accepted.key(7), Some(legacy));
    assert_eq!(accepted.key(84), None);
    assert_eq!(accepted.key(255), None);
}

#[test]
fn a_local_plan_never_implies_a_physical_or_measured_mapping() {
    let source = local(&song(16));
    let error =
        Prepared::prepare(&source, &Projection::new([None; 128]).unwrap(), 0.0, 0).unwrap_err();
    assert_eq!(error.phrase, Some(0));
    assert_eq!(error.tier, Some(Level::Beginner));
    assert_eq!(error.checked_variants, 1);
    assert!(matches!(
        error.issue,
        Issue::UnmappedInput {
            id: 0,
            calibration_key: Some(0)
        }
    ));

    let mut notes = vec![
        note(0, 0, false, 0, 50_000),
        note(1, 0, false, 2_000_000, 50_000),
    ];
    for n in &mut notes {
        n.input = Skill::fingering(n.pitch);
    }
    let source = LocalPlan::prepare_measured_skill(&notes, &measured_fixture(), 100, None).unwrap();
    assert!(matches!(
        Prepared::prepare(&source, &legacy_projection(), 0.0, 0),
        Err(Failure {
            issue: Issue::UnmappedInput {
                calibration_key: Some(14),
                ..
            },
            ..
        })
    ));
    let ready = Prepared::prepare(&source, &measured_projection(), 0.0, 0).unwrap();
    assert_eq!(ready.checked_variants(), 5);
}

#[test]
fn immutable_preparation_keeps_every_tier_and_already_scaled_note() {
    let mut raw = song(24);
    let source = LocalPlan::prepare(&raw, &profile(), 50, Some(Level::Beginner)).unwrap();
    let prepared = Prepared::prepare(&source, &projection(), 21.125, 8000).unwrap();
    assert_eq!(prepared.notes(), source.notes());
    assert_eq!(prepared.notes()[1].start_us, 200_000);
    assert_eq!(prepared.notes()[1].end_us, 230_000);
    assert_eq!(prepared.offset_ms(), 21.125);
    assert_eq!(prepared.commit_horizon_ms(), 8250);
    assert_eq!(prepared.checked_variants(), 5);
    assert!(prepared.variant(1, Level::Expert).is_none());
    for tier in Level::ALL {
        assert_eq!(
            prepared.variant(0, tier).unwrap().owners(),
            source.fixed(tier)
        );
        assert_eq!(
            prepared.variant(0, tier).unwrap().counts().human
                + prepared.variant(0, tier).unwrap().counts().automatic,
            24
        );
    }
    raw[1].end_us = raw[1].start_us + 1;
    drop(source);
    assert_eq!(prepared.notes()[1].end_us, 230_000);
}

#[test]
fn offset_and_game_horizon_are_validated_before_variant_work() {
    let source = local(&song(16));
    for offset in [
        -250.001,
        250.001,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        let error = Prepared::prepare(&source, &projection(), offset, 0).unwrap_err();
        assert_eq!(error.issue, Issue::InvalidOffset);
        assert_eq!(error.checked_variants, 0);
    }
    for offset in [-250.0, 0.0, 250.0] {
        for (ahead, horizon) in [(0, 4250), (4000, 4250), (8000, 8250), (8250, 8500)] {
            assert_eq!(
                Prepared::prepare(&source, &projection(), offset, ahead)
                    .unwrap()
                    .commit_horizon_ms(),
                horizon
            );
        }
    }
    let error = Prepared::prepare(&source, &projection(), 0.0, 8251).unwrap_err();
    assert_eq!(error.issue, Issue::InvalidHorizon { lookahead_ms: 8251 });
    assert_eq!(error.checked_variants, 0);
}

#[test]
fn full_human_window_and_release_reserve_are_preserved_at_offset_bounds() {
    for (offset, boundary) in [(0.0, 1_262_000), (250.0, 1_512_000), (21.125, 1_283_125)] {
        let human = note(11, 0, false, 1_000_000, 100_000);
        let automatic = note(12, 0, false, boundary, 15_000);
        assert!(static_plan(&[human, automatic], &[Owner::Human, Owner::Piano], offset).is_ok());
        let early = PartNote {
            start_us: automatic.start_us - 1,
            end_us: automatic.end_us - 1,
            ..automatic
        };
        assert_key_conflict(
            static_plan(&[human, early], &[Owner::Human, Owner::Piano], offset),
            12,
            11,
        );
    }
    let automatic = note(11, 0, false, 573_000, 15_000);
    let human = note(12, 0, false, 1_000_000, 100_000);
    assert!(static_plan(&[automatic, human], &[Owner::Piano, Owner::Human], -250.0).is_ok());
    assert_key_conflict(
        static_plan(
            &[
                PartNote {
                    end_us: 588_001,
                    ..automatic
                },
                human,
            ],
            &[Owner::Piano, Owner::Human],
            -250.0,
        ),
        12,
        11,
    );
}

#[test]
fn automatic_guards_touch_at_twenty_four_ms_but_never_overlap() {
    let first = note(1, 0, false, 0, 15_000);
    let second = note(2, 0, false, 39_000, 15_000);
    assert!(static_plan(&[first, second], &[Owner::Piano; 2], 0.0).is_ok());
    assert_key_conflict(
        static_plan(
            &[
                first,
                PartNote {
                    start_us: 38_999,
                    ..second
                },
            ],
            &[Owner::Piano; 2],
            0.0,
        ),
        2,
        1,
    );
}

#[test]
fn shift_is_exclusive_between_owners_even_for_two_shifted_notes() {
    for left_owner in [Owner::Human, Owner::Piano] {
        for right_owner in [Owner::Human, Owner::Piano] {
            for left_shift in [false, true] {
                for right_shift in [false, true] {
                    let source = [
                        note(0, 0, left_shift, 1_000_000, 50_000),
                        note(1, 1, right_shift, 1_000_000, 50_000),
                    ];
                    let result = static_plan(&source, &[left_owner, right_owner], 0.0);
                    let conflict = match (left_owner, right_owner) {
                        (Owner::Human, Owner::Human) => false,
                        (Owner::Piano, Owner::Piano) => left_shift != right_shift,
                        _ => left_shift || right_shift,
                    };
                    assert_eq!(
                        result.is_err(),
                        conflict,
                        "{left_owner:?}/{right_owner:?} shifts {left_shift}/{right_shift}"
                    );
                    if let Err(error) = result {
                        assert!(matches!(
                            error.issue,
                            Issue::Conflict {
                                conflict: Conflict::Shift { .. },
                                ..
                            }
                        ));
                    }
                }
            }
        }
    }
}

#[test]
fn same_key_conflicts_cannot_be_avoided_by_changing_the_owner() {
    let source = [
        note(0, 0, false, 1_000_000, 50_000),
        note(1, 0, false, 1_010_000, 50_000),
    ];
    for owners in [
        [Owner::Human, Owner::Piano],
        [Owner::Piano, Owner::Human],
        [Owner::Piano; 2],
    ] {
        let error = static_plan(&source, &owners, 0.0).unwrap_err();
        assert!(matches!(
            error.issue,
            Issue::Conflict {
                conflict: Conflict::Key { .. },
                ..
            }
        ));
    }
    // Pure user feasibility is supplied by LocalPlan; the physical gate adds
    // only restrictions introduced by automatic ownership.
    assert!(static_plan(&source, &[Owner::Human; 2], 0.0).is_ok());
}

#[test]
fn the_shift_sweep_retains_the_longest_held_voice() {
    let source = [
        note(10, 0, true, 0, 2_000_000),
        note(11, 1, true, 500_000, 15_000),
        note(12, 2, false, 1_000_000, 15_000),
    ];
    let error = static_plan(&source, &[Owner::Human, Owner::Human, Owner::Piano], 0.0).unwrap_err();
    assert_eq!(
        error.issue,
        Issue::Conflict {
            id: 12,
            conflict: Conflict::Shift { previous_note: 10 },
        }
    );
}

#[test]
fn synthetic_shift_preserves_negative_lead_and_merges_only_modifier_intervals() {
    let source = [
        note(0, 0, true, 0, 15_000),
        note(7, 1, true, 31_000, 15_000),
        note(9, 2, false, 2_000_000, 50_000),
    ];
    let variant = static_plan(&source, &[Owner::Piano, Owner::Piano, Owner::Human], 0.0).unwrap();
    let shifts: Vec<_> = variant
        .edges()
        .iter()
        .filter(|edge| edge.key() == PhysicalKey::LeftShift)
        .map(|edge| (edge.at_us(), edge.action(), edge.note_id()))
        .collect();
    assert_eq!(
        shifts,
        [(-8000, Action::Down, None), (54000, Action::Up, None)]
    );
    let attacks: Vec<_> = variant
        .edges()
        .iter()
        .filter(|edge| edge.note_id().is_some())
        .map(|edge| (edge.at_us(), edge.action(), edge.note_id()))
        .collect();
    assert_eq!(
        attacks,
        [
            (0, Action::Down, Some(0)),
            (15000, Action::Up, Some(0)),
            (31000, Action::Down, Some(7)),
            (46000, Action::Up, Some(7))
        ]
    );
    assert_eq!(
        variant.counts(),
        Counts {
            human: 1,
            automatic: 2
        }
    );
    let separated = [
        source[0],
        PartNote {
            start_us: 31_001,
            end_us: 46_001,
            ..source[1]
        },
    ];
    assert_eq!(
        static_plan(&separated, &[Owner::Piano; 2], 0.0)
            .unwrap()
            .edges()
            .iter()
            .filter(|edge| edge.key() == PhysicalKey::LeftShift)
            .count(),
        4
    );
}

#[test]
fn releases_and_equal_deadlines_follow_the_legacy_total_order() {
    let key = PhysicalKey::Piano(PianoKey::from_legacy_vk(b'A').unwrap());
    let mut tie = [
        Edge {
            at_us: 10,
            key,
            action: Action::Down,
            note_id: Some(2),
        },
        Edge {
            at_us: 10,
            key: PhysicalKey::LeftShift,
            action: Action::Down,
            note_id: None,
        },
        Edge {
            at_us: 10,
            key,
            action: Action::Up,
            note_id: Some(2),
        },
        Edge {
            at_us: 10,
            key: PhysicalKey::LeftShift,
            action: Action::Up,
            note_id: None,
        },
    ];
    tie.sort_unstable_by_key(|edge| edge.order());
    assert_eq!(
        tie.map(|edge| (edge.key(), edge.action())),
        [
            (key, Action::Up),
            (PhysicalKey::LeftShift, Action::Up),
            (PhysicalKey::LeftShift, Action::Down),
            (key, Action::Down)
        ]
    );
    let mut keys = [None; 128];
    keys[0] = PianoKey::from_legacy_vk(b'Q');
    keys[1] = PianoKey::from_scan_code(0x1e);
    let projection = Projection::new(keys).unwrap();
    let source = [note(12, 0, false, 0, 50_000), note(7, 1, false, 0, 50_000)];
    let variant = keyboard(
        &source,
        &[Owner::Piano; 2],
        &projection,
        0.0,
        Scope::default(),
        &|| false,
    )
    .unwrap();
    assert_eq!(
        variant
            .edges()
            .iter()
            .map(|edge| edge.note_id())
            .collect::<Vec<_>>(),
        [Some(7), Some(12), Some(7), Some(12)]
    );
    let reversed = [source[1], source[0]];
    assert_eq!(
        variant.edges(),
        keyboard(
            &reversed,
            &[Owner::Piano; 2],
            &projection,
            0.0,
            Scope::default(),
            &|| false
        )
        .unwrap()
        .edges()
    );
}

#[test]
fn every_automatic_identity_has_one_exact_attack_and_release() {
    let source = local(&song(80));
    let prepared = Prepared::prepare(&source, &projection(), -247.125, 0).unwrap();
    for phrase in prepared.phrases() {
        for tier in Level::ALL {
            let variant = phrase.variant(tier).unwrap();
            let mut by_id = HashMap::<u64, Vec<(i64, Action)>>::new();
            for edge in variant.edges() {
                if let Some(id) = edge.note_id() {
                    by_id
                        .entry(id)
                        .or_default()
                        .push((edge.at_us(), edge.action()));
                }
            }
            for (note, owner) in prepared.notes()[phrase.note_range()]
                .iter()
                .zip(variant.owners())
            {
                if *owner == Owner::Piano {
                    assert_eq!(
                        by_id.remove(&note.id).unwrap(),
                        [
                            (note.start_us as i64, Action::Down),
                            (note.end_us as i64, Action::Up)
                        ]
                    );
                } else {
                    assert!(!by_id.contains_key(&note.id));
                }
            }
            assert!(by_id.is_empty());
            assert!(
                variant
                    .edges()
                    .windows(2)
                    .all(|edges| edges[0].order() < edges[1].order())
            );
        }
    }
}

#[test]
fn hidden_lower_tier_is_checked_even_when_the_selected_expert_is_safe() {
    let notes: Vec<_> = [0, 200_000, 2_000_000]
        .into_iter()
        .enumerate()
        .map(|(id, start)| PartNote {
            input: Skill::fingering(60),
            ..note(id as u64, 0, false, start, 50_000)
        })
        .collect();
    let source =
        LocalPlan::prepare_measured_skill(&notes, &measured_fixture(), 100, Some(Level::Expert))
            .unwrap();
    assert_eq!(
        source.fixed(Level::Expert),
        [Owner::Human, Owner::Human, Owner::Piano]
    );
    let projected = measured_projection();
    assert!(
        keyboard(
            source.notes(),
            source.fixed(Level::Expert),
            &projected,
            0.0,
            Scope::default(),
            &|| false
        )
        .is_ok()
    );
    let error = Prepared::prepare(&source, &projected, 0.0, 0).unwrap_err();
    assert_eq!(error.phrase, Some(0));
    assert_eq!(error.tier, Some(Level::Beginner));
    assert_eq!(error.checked_variants, 1);
    assert!(matches!(
        error.issue,
        Issue::Conflict {
            id: 1,
            conflict: Conflict::Key {
                previous_note: 0,
                ..
            }
        }
    ));
}

#[test]
fn hidden_tier_above_the_selected_ceiling_is_also_checked() {
    let notes = [
        PartNote {
            melody: false,
            ..note(0, 0, false, 0, 50_000)
        },
        PartNote {
            pitch: 62,
            ..note(1, 1, false, 0, 50_000)
        },
        note(2, 0, false, 200_000, 50_000),
        PartNote {
            pitch: 64,
            ..note(3, 2, false, 2_000_000, 50_000)
        },
    ];
    let mut profile = profile();
    profile.notes_per_second = 3.0;
    profile.held_keys = 3;
    profile.repeat_ms = 400.0;
    profile.chords = vec![3];
    let source = LocalPlan::prepare(&notes, &profile, 100, Some(Level::Beginner)).unwrap();
    assert_eq!(
        source.fixed(Level::Beginner),
        [Owner::Piano, Owner::Human, Owner::Piano, Owner::Human]
    );
    assert!(static_plan(source.notes(), source.fixed(Level::Beginner), 0.0).is_ok());
    let error = Prepared::prepare(&source, &projection(), 0.0, 0).unwrap_err();
    assert_eq!(error.tier, Some(Level::Medium));
    assert_eq!(error.checked_variants, 3);
    assert!(matches!(
        error.issue,
        Issue::Conflict {
            id: 2,
            conflict: Conflict::Key {
                previous_note: 0,
                ..
            }
        }
    ));
}

#[test]
fn single_owner_phrases_are_allowed_but_both_owners_survive_every_sequence() {
    let mut notes = song(24);
    for note in &mut notes[8..16] {
        note.start_us += 2_000_000;
        note.end_us += 2_000_000;
    }
    for note in &mut notes[16..] {
        note.start_us += 4_000_000;
        note.end_us += 4_000_000;
    }
    let source = local(&notes);
    assert_eq!(source.parts(), [0..8, 8..16, 16..24]);
    let prepared = Prepared::prepare(&source, &projection(), 250.0, 0).unwrap();
    assert_eq!(prepared.checked_variants(), 15);
    assert_eq!(
        prepared.phrases()[0]
            .variant(Level::Expert)
            .unwrap()
            .counts()
            .automatic,
        0
    );
    assert_eq!(
        prepared.phrases()[2]
            .variant(Level::Expert)
            .unwrap()
            .counts()
            .automatic,
        1
    );
    for a in Level::ALL {
        for b in Level::ALL {
            for c in Level::ALL {
                let selected = [a, b, c];
                let counts = prepared.phrases().iter().zip(selected).fold(
                    Counts::default(),
                    |mut total, (phrase, tier)| {
                        let count = phrase.variant(tier).unwrap().counts();
                        total.human += count.human;
                        total.automatic += count.automatic;
                        total
                    },
                );
                assert!(
                    counts.human >= prepared.minimum_owners().human
                        && counts.automatic >= prepared.minimum_owners().automatic
                );
                assert!(counts.human > 0 && counts.automatic > 0);
            }
        }
    }
    assert_eq!(
        prepared.minimum_owners().human,
        source
            .fixed(Level::Beginner)
            .iter()
            .filter(|&&owner| owner == Owner::Human)
            .count()
    );
    assert_eq!(
        prepared.minimum_owners().automatic,
        source
            .fixed(Level::Expert)
            .iter()
            .filter(|&&owner| owner == Owner::Piano)
            .count()
    );
    for adjacent in prepared.phrases().windows(2) {
        assert!(adjacent[1].start_us() - adjacent[0].end_us() >= MINIMUM_REST_US);
        for first in Level::ALL {
            for second in Level::ALL {
                assert!(
                    adjacent[0].variant(first).unwrap().reserve.end_ms
                        <= adjacent[1].variant(second).unwrap().reserve.begin_ms
                );
            }
        }
    }
}

#[test]
fn arbitrary_tier_sequences_require_the_sum_of_phrase_minima() {
    // Counts only: not a fabricated LocalPlan. This protects aggregation if
    // a future allocator supports variants that are no longer nested.
    let a = [
        Counts {
            human: 0,
            automatic: 3,
        },
        Counts {
            human: 3,
            automatic: 0,
        },
        Counts {
            human: 1,
            automatic: 2,
        },
        Counts {
            human: 1,
            automatic: 2,
        },
        Counts {
            human: 1,
            automatic: 2,
        },
    ];
    let b = [
        Counts {
            human: 3,
            automatic: 0,
        },
        Counts {
            human: 0,
            automatic: 3,
        },
        Counts {
            human: 2,
            automatic: 1,
        },
        Counts {
            human: 2,
            automatic: 1,
        },
        Counts {
            human: 2,
            automatic: 1,
        },
    ];
    for tier in 0..5 {
        assert!(a[tier].human + b[tier].human > 0 && a[tier].automatic + b[tier].automatic > 0);
    }
    let mut minimum = Counts::default();
    add_minimum(&mut minimum, a);
    add_minimum(&mut minimum, b);
    assert_eq!(minimum, Counts::default());
    let source = local(&song(1));
    assert_eq!(
        Prepared::prepare(&source, &projection(), 0.0, 0)
            .unwrap_err()
            .issue,
        Issue::MissingOwners {
            minimum: Counts {
                human: 1,
                automatic: 0
            }
        }
    );
    let mut outside = song(1);
    outside[0].pitch = 35;
    let source = local(&outside);
    assert_eq!(
        Prepared::prepare(&source, &projection(), 0.0, 0)
            .unwrap_err()
            .issue,
        Issue::MissingOwners {
            minimum: Counts {
                human: 0,
                automatic: 1
            }
        }
    );
}

#[test]
fn phrase_end_uses_the_last_release_across_all_voices() {
    let mut notes = song(16);
    notes[0].end_us = 4_000_000;
    for note in &mut notes[8..] {
        note.start_us += 2_000_000;
        note.end_us += 2_000_000;
    }
    let source = local(&notes);
    assert_eq!(source.parts().len(), 1);
    assert_eq!(source.parts()[0], 0..16);
    let prepared = Prepared::prepare(&source, &projection(), 0.0, 0).unwrap();
    assert_eq!(prepared.phrases()[0].end_us(), 4_000_000);
    assert!(prepared.phrases()[0].end_us() > prepared.notes().last().unwrap().end_us);
}

#[test]
fn automatic_holds_are_never_lengthened_to_pass_preflight() {
    for duration in [1, 14_999] {
        let error =
            static_plan(&[note(7, 0, false, 0, duration)], &[Owner::Piano], 0.0).unwrap_err();
        assert_eq!(
            error.issue,
            Issue::ShortAutomaticHold {
                id: 7,
                duration_us: duration
            }
        );
        assert!(static_plan(&[note(7, 0, false, 0, duration)], &[Owner::Human], 0.0).is_ok());
    }
    let variant = static_plan(&[note(7, 0, false, 0, 15_000)], &[Owner::Piano], 0.0).unwrap();
    assert_eq!(variant.edges()[1].at_us(), 15_000);
    let source = local(
        &song(16)
            .into_iter()
            .map(|note| PartNote {
                end_us: note.start_us + 14_999,
                ..note
            })
            .collect::<Vec<_>>(),
    );
    assert!(matches!(
        Prepared::prepare(&source, &projection(), 0.0, 0),
        Err(Failure {
            issue: Issue::ShortAutomaticHold { .. },
            ..
        })
    ));
}

#[test]
fn malformed_notes_and_unsupported_assignments_never_publish_edges() {
    let valid = note(1, 0, false, 0, 15_000);
    for (bad, issue) in [
        (PartNote { end_us: 0, ..valid }, NoteIssue::Time),
        (
            PartNote {
                end_us: MAX_TIME_US + 1,
                ..valid
            },
            NoteIssue::Time,
        ),
        (
            PartNote {
                pitch: 128,
                ..valid
            },
            NoteIssue::Pitch,
        ),
        (
            PartNote {
                input: Some(Fingering {
                    key: 128,
                    shift: false,
                }),
                ..valid
            },
            NoteIssue::Input,
        ),
    ] {
        assert_eq!(
            validate_notes(&[bad], Scope::default(), &|| false)
                .unwrap_err()
                .issue,
            Issue::InvalidNote { id: 1, issue }
        );
    }
    assert_eq!(
        validate_notes(&[valid, valid], Scope::default(), &|| false)
            .unwrap_err()
            .issue,
        Issue::InvalidNote {
            id: 1,
            issue: NoteIssue::DuplicateId
        }
    );
    assert_eq!(
        validate_notes(
            &[note(2, 0, false, 1, 15_000), valid],
            Scope::default(),
            &|| false
        )
        .unwrap_err()
        .issue,
        Issue::InvalidNote {
            id: 1,
            issue: NoteIssue::Order
        }
    );
    assert_eq!(
        static_plan(&[valid], &[Owner::Unavailable], 0.0)
            .unwrap_err()
            .issue,
        Issue::UnavailableOwner { id: 1 }
    );
    assert_eq!(
        static_plan(
            &[PartNote {
                piano_supported: false,
                ..valid
            }],
            &[Owner::Piano],
            0.0
        )
        .unwrap_err()
        .issue,
        Issue::UnsupportedAutomatic { id: 1 }
    );
    assert_eq!(
        static_plan(
            &[PartNote {
                input: None,
                ..valid
            }],
            &[Owner::Human],
            0.0
        )
        .unwrap_err()
        .issue,
        Issue::UnmappedInput {
            id: 1,
            calibration_key: None
        }
    );
    assert_eq!(
        static_plan(&[], &[], 0.0).unwrap_err().issue,
        Issue::InvalidPhrases
    );
}

#[test]
fn cancellation_is_scoped_and_never_leaks_a_partial_variant() {
    let source = local(&song(32));
    let projection = projection();
    let calls = Cell::new(0);
    prepare(&source, &projection, 0.0, 0, &|| {
        calls.set(calls.get() + 1);
        false
    })
    .unwrap();
    let checkpoints = calls.get();
    assert!(checkpoints > 50);
    for stop_at in 1..=checkpoints {
        let calls = Cell::new(0);
        let error = prepare(&source, &projection, 0.0, 0, &|| {
            calls.set(calls.get() + 1);
            calls.get() == stop_at
        })
        .unwrap_err();
        assert_eq!(error.issue, Issue::Cancelled);
    }
    let stop = AtomicBool::new(true);
    assert_eq!(
        Prepared::prepare_cancellable(&source, &projection, 0.0, 0, &stop)
            .unwrap_err()
            .issue,
        Issue::Cancelled
    );
    stop.store(false, Ordering::Release);
    assert_eq!(
        Prepared::prepare_cancellable(&source, &projection, 0.0, 0, &stop)
            .unwrap()
            .checked_variants(),
        5
    );
}

#[test]
fn adaptive_game_limit_accepts_one_hundred_thousand_and_rejects_the_next() {
    let mut notes = song(MAX_NOTES + 1);
    let too_large = local(&notes);
    let error = Prepared::prepare(&too_large, &projection(), 0.0, 0).unwrap_err();
    assert_eq!(
        error.issue,
        Issue::TooManyNotes {
            actual: 100_001,
            maximum: 100_000
        }
    );
    assert_eq!(error.checked_variants, 0);
    drop(too_large);
    notes.pop();
    let source = local(&notes);
    let prepared = Prepared::prepare(&source, &projection(), 0.0, 0).unwrap();
    assert_eq!(prepared.notes().len(), 100_000);
    assert_eq!(prepared.checked_variants(), 5);
    assert!(prepared.minimum_owners().human > 0);
    assert_eq!(prepared.minimum_owners().automatic, 1);
}

#[test]
fn fixed_proof_publishes_only_the_selected_immutable_variant() {
    let source = local(&song(32));
    let original = source.notes().to_vec();
    for selected in Level::ALL {
        let proof = Prepared::prepare_fixed_cancellable(
            &source,
            &projection(),
            21.125,
            8250,
            selected,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(proof.fixed_level(), Some(selected));
        assert_eq!(proof.checked_variants(), source.parts().len());
        assert_eq!(proof.notes(), original);
        assert_eq!(proof.offset_ms(), 21.125);
        assert_eq!(proof.commit_horizon_ms(), 8500);
        for (index, phrase) in proof.phrases().iter().enumerate() {
            assert_eq!(
                phrase
                    .variants()
                    .map(|(level, _)| level)
                    .collect::<Vec<_>>(),
                [selected]
            );
            assert_eq!(
                phrase.variant(selected).unwrap().owners(),
                &source.fixed(selected)[phrase.note_range()]
            );
            for other in Level::ALL.into_iter().filter(|&level| level != selected) {
                assert!(phrase.variant(other).is_none());
                assert!(proof.variant(index, other).is_none());
            }
        }
    }
    assert_eq!(source.notes(), original);
    assert_eq!(
        Prepared::prepare(&source, &projection(), 0.0, 0)
            .unwrap()
            .fixed_level(),
        None
    );
}

#[test]
fn fixed_proof_accepts_source_maximum_but_never_expands_the_source_bound() {
    let notes = (0..=MAX_FIXED_NOTES)
        .map(|index| {
            let key = (index % 36) as u8;
            PartNote {
                pitch: 36 + key,
                ..note(index as u64, key, false, index as u64 * 50_000, 15_000)
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(
        LocalPlan::prepare(&notes, &profile(), 100, Some(Level::Medium)).err(),
        Some(crate::Error::InvalidNote)
    );
    let source = local(&notes[..MAX_FIXED_NOTES]);
    assert!(matches!(
        Prepared::prepare(&source, &projection(), 0.0, 0),
        Err(Failure {
            issue: Issue::TooManyNotes {
                actual: MAX_FIXED_NOTES,
                maximum: MAX_NOTES
            },
            ..
        })
    ));
    for selected in Level::ALL {
        let proof = Prepared::prepare_fixed_cancellable(
            &source,
            &projection(),
            0.0,
            0,
            selected,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(proof.notes().len(), MAX_FIXED_NOTES);
        assert_eq!(proof.checked_variants(), 1);
        assert_eq!(
            proof.minimum_owners().human + proof.minimum_owners().automatic,
            MAX_FIXED_NOTES
        );
        let variant = proof.variant(0, selected).unwrap();
        assert_eq!(variant.owners(), source.fixed(selected));
        assert_eq!(variant.edges().len(), variant.counts().automatic * 2);
    }
}

#[test]
fn fixed_proof_retains_all_physical_and_timing_refusals() {
    let source = local(&song(32));
    for offset in [f64::NAN, f64::INFINITY, -250.001, 250.001] {
        assert_eq!(
            Prepared::prepare_fixed_cancellable(
                &source,
                &projection(),
                offset,
                0,
                Level::Medium,
                &AtomicBool::new(false),
            )
            .unwrap_err()
            .issue,
            Issue::InvalidOffset
        );
    }
    assert_eq!(
        Prepared::prepare_fixed_cancellable(
            &source,
            &projection(),
            0.0,
            8251,
            Level::Medium,
            &AtomicBool::new(false),
        )
        .unwrap_err()
        .issue,
        Issue::InvalidHorizon { lookahead_ms: 8251 }
    );
    assert!(matches!(
        Prepared::prepare_fixed_cancellable(
            &source,
            &Projection::new([None; 128]).unwrap(),
            0.0,
            0,
            Level::Medium,
            &AtomicBool::new(false),
        ),
        Err(Failure {
            tier: Some(Level::Medium),
            issue: Issue::UnmappedInput { .. },
            ..
        })
    ));
    let short = local(
        &song(32)
            .into_iter()
            .map(|note| PartNote {
                end_us: note.start_us + 14_999,
                ..note
            })
            .collect::<Vec<_>>(),
    );
    assert!(matches!(
        Prepared::prepare_fixed_cancellable(
            &short,
            &projection(),
            0.0,
            0,
            Level::Expert,
            &AtomicBool::new(false),
        ),
        Err(Failure {
            tier: Some(Level::Expert),
            issue: Issue::ShortAutomaticHold { .. },
            ..
        })
    ));
    let one = local(&song(1));
    assert!(matches!(
        Prepared::prepare_fixed_cancellable(
            &one,
            &projection(),
            0.0,
            0,
            Level::Expert,
            &AtomicBool::new(false),
        ),
        Err(Failure {
            issue: Issue::MissingOwners { .. },
            ..
        })
    ));
}

#[test]
fn fixed_proof_cancellation_never_publishes_a_prefix_or_unchecked_tier() {
    let source = local(&song(32));
    let projected = projection();
    let calls = Cell::new(0);
    prepare_mode(&source, &projected, 0.0, 0, Some(Level::Medium), &|| {
        calls.set(calls.get() + 1);
        false
    })
    .unwrap();
    let checkpoints = calls.get();
    assert!(checkpoints > 10);
    for stop_at in 1..=checkpoints {
        let calls = Cell::new(0);
        assert_eq!(
            prepare_mode(&source, &projected, 0.0, 0, Some(Level::Medium), &|| {
                calls.set(calls.get() + 1);
                calls.get() == stop_at
            })
            .unwrap_err()
            .issue,
            Issue::Cancelled
        );
    }
    assert_eq!(
        Prepared::prepare_fixed_cancellable(
            &source,
            &projected,
            0.0,
            0,
            Level::Medium,
            &AtomicBool::new(true),
        )
        .unwrap_err()
        .issue,
        Issue::Cancelled
    );
}
