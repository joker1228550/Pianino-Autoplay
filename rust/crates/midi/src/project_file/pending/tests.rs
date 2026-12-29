use super::*;
use crate::{legacy::timing::Rules, mix::Mix, project_file::encode_layers};

const MIDI: &[u8] = include_bytes!("../../../../../fixtures/neon-etude.mid");
const ARCHIVE: &[u8] = include_bytes!("../../../../../fixtures/t05-streams.autoplay");

fn sample() -> (Project, Vec<u8>, State) {
    let project = Project::new(MIDI).unwrap();
    let base = encode_layers(&project, [None, None], 0, "Этюд.mid").unwrap();
    let state = State {
        active_layer: 0,
        cursor: project.ids()[0],
        operation: Operation::Note {
            edit: Edit {
                offset: -1,
                ..Edit::default()
            },
            field: 4,
            linked: false,
        },
    };
    (project, base, state)
}

fn rehash(bytes: &mut [u8]) {
    let last = bytes.len() - 32;
    let digest = sha256(&bytes[..last]);
    bytes[last..].copy_from_slice(&digest);
}

#[test]
fn each_typed_operation_has_one_canonical_image_without_applying_it() {
    let (project, base, note) = sample();
    let mut selected = vec![project.ids()[0], project.ids()[2]];
    selected.sort_unstable();
    let batch = State {
        operation: Operation::Batch {
            edit: BatchEdit {
                velocity: -127,
                length: -1,
                offset: -1,
                transpose: 73,
                included: Some(false),
                free: Some(true),
                ..BatchEdit::default()
            },
            field: 5,
            selected,
            anchor: project.ids()[3],
            marks: true,
            slot: 15,
        },
        ..note.clone()
    };
    let voices: BTreeSet<_> = project
        .catalog()
        .unwrap()
        .voices
        .iter()
        .filter(|v| !v.drums)
        .map(|v| v.id)
        .collect();
    let tracks = State {
        operation: Operation::Tracks {
            layer: 0,
            plan: Box::new(Mixer {
                current: Mix {
                    muted: voices.clone(),
                    ..Mix::default()
                },
                ..Mixer::default()
            }),
            voice: voices.first().copied(),
            slot: 15,
        },
        ..note.clone()
    };
    for state in [note, batch, tracks] {
        let bytes = encode(&base, &state).unwrap();
        let doc = open(&bytes).unwrap().unwrap();
        assert_eq!(doc.base, base);
        assert_eq!(doc.state, state);
        assert_eq!(encode(doc.base, &doc.state).unwrap(), bytes);
        assert_eq!(&bytes[28..60], &base[28..60]);
        assert_eq!(doc.revision, sha256(&bytes[..bytes.len() - 32]));
    }
    assert_eq!(project.bytes(), MIDI);
    assert!(project.edits().is_empty() && !project.can_undo());
}

#[test]
fn rehashed_wrong_identity_flags_versions_lengths_and_trailing_data_are_refused() {
    let (_, base, state) = sample();
    let good = encode(&base, &state).unwrap();
    let start = PREFIX + base.len();
    for (offset, replacement) in [
        (8, b'X'),
        (12, 2),
        (16, 0xff),
        (24, 1),
        (28, 0xff),
        (60, 0xff),
        (start, 4),
        (start + 1, 1),
        (start + 2, 1),
        (start + 4, 0xff),
        (start + 10, 8),
        (start + 11, 2),
        (start + 16, 101),
        (start + 17, 128),
        (start + 34, 37),
        (start + 35, 4),
    ] {
        let mut bad = good.clone();
        bad[offset] = replacement;
        rehash(&mut bad);
        assert!(open(&bad).is_err(), "accepted offset {offset}");
    }
    let mut extra = good.clone();
    extra.insert(extra.len() - 32, 0);
    rehash(&mut extra);
    assert!(open(&extra).is_err());
    for n in [0, 8, 60, 91, good.len() - 1] {
        assert!(open(&good[..n]).is_err() || n < 8);
    }
    let mut unknown = base.clone();
    unknown[7] = b'X';
    rehash(&mut unknown);
    assert!(encode(&unknown, &state).is_err());
    assert!(encode(&good, &state).is_err());
}

#[test]
fn stable_selection_and_mix_ids_are_checked_against_the_applied_layer() {
    let (project, base, mut state) = sample();
    let mut silent = project.clone();
    let excluded: Vec<_> = silent
        .ids()
        .iter()
        .map(|&id| {
            (
                id,
                Edit {
                    excluded: true,
                    ..Edit::default()
                },
            )
        })
        .collect();
    silent.set(&excluded).unwrap();
    let silent_base = encode_layers(&silent, [None, None], 0, "Этюд.mid").unwrap();
    let retained = encode(&silent_base, &state).unwrap();
    let reopened = open(&retained).unwrap().unwrap();
    assert_eq!(reopened.base, silent_base);
    assert_eq!(reopened.state, state);
    for selected in [
        vec![],
        vec![state.cursor, state.cursor],
        vec![NoteId {
            track: u16::MAX,
            ordinal: 0,
        }],
    ] {
        state.operation = Operation::Batch {
            edit: BatchEdit::default(),
            field: 0,
            selected,
            anchor: state.cursor,
            marks: false,
            slot: 0,
        };
        assert!(encode(&base, &state).is_err());
    }
    let voice = project
        .catalog()
        .unwrap()
        .voices
        .iter()
        .find(|v| !v.drums)
        .unwrap()
        .id;
    for (layer, id, slot) in [(3, voice, 0), (1, voice, 0), (0, 9999, 0), (0, voice, 16)] {
        state.operation = Operation::Tracks {
            layer,
            plan: Box::default(),
            voice: Some(id),
            slot,
        };
        assert!(encode(&base, &state).is_err());
    }
    let mut plan = Mixer::default();
    plan.current.muted.insert(9999);
    state.operation = Operation::Tracks {
        layer: 0,
        plan: Box::new(plan),
        voice: Some(voice),
        slot: 0,
    };
    assert!(encode(&base, &state).is_err());
    state.operation = Operation::Batch {
        edit: BatchEdit::default(),
        field: 0,
        selected: vec![state.cursor],
        anchor: state.cursor,
        marks: false,
        slot: 0,
    };
    let mut bytes = encode(&base, &state).unwrap();
    bytes[PREFIX + base.len() + 20..PREFIX + base.len() + 24]
        .copy_from_slice(&u32::MAX.to_le_bytes());
    rehash(&mut bytes);
    assert!(open(&bytes).is_err());
}

#[test]
fn old_01_through_08_remain_exact_and_only_applied_bases_can_be_nested() {
    let (mut p, first, state) = sample();
    p.set_mix(Mixer {
        current: Mix {
            light: true,
            ..Mix::default()
        },
        ..Mixer::default()
    })
    .unwrap();
    let second = encode_layers(&p, [None, None], 0, "Этюд.mid").unwrap();
    let root = Project::open(ARCHIVE).unwrap();
    let layer = Project::new(
        &legacy_stream::encode_tracks(&root, legacy_stream::Stream::MidiEvents).unwrap(),
    )
    .unwrap();
    let third = encode_layers(&root, [Some(&layer), None], 1, "Слои.autoplay").unwrap();
    p.set_bookmark(0, Some(&[0usize, 2].into_iter().collect()))
        .unwrap();
    let fourth = encode_layers(&p, [None, None], 0, "Этюд.mid").unwrap();
    let mut draft = writing::Draft {
        text: "[tu] i".into(),
        dialect: writing::Dialect::StudioV1,
        anchor: 2,
        caret: 1,
        top: 0,
        resume: false,
    };
    let fifth = writing::encode(&first, None, &draft).unwrap();
    let sixth = writing::encode_loose(&draft).unwrap();
    draft.dialect = writing::Dialect::LegacyTextV1(Rules {
        normal_ms: 200,
        fast_ms: 100,
        hold_ms: 80,
        delays: vec![],
        mappings: vec![],
    });
    let seventh = writing::encode(&first, None, &draft).unwrap();
    let eighth = writing::encode_loose(&draft).unwrap();
    draft.resume = true;
    assert!(encode(&writing::encode(&first, None, &draft).unwrap(), &state).is_err());
    for (i, bytes) in [first, second, third, fourth, fifth, sixth, seventh, eighth]
        .into_iter()
        .enumerate()
    {
        assert_eq!(&bytes[..8], format!("PNPROJ{:02}", i + 1).as_bytes());
        assert!(open(&bytes).unwrap().is_none());
        let rebuilt = if let Some((d, _)) = writing::open_loose(&bytes).unwrap() {
            assert!(encode(&bytes, &state).is_err());
            writing::encode_loose(&d).unwrap()
        } else if let Some(doc) = writing::open(&bytes).unwrap() {
            assert_eq!(
                open(&encode(&bytes, &state).unwrap())
                    .unwrap()
                    .unwrap()
                    .base,
                bytes
            );
            writing::encode(doc.source, doc.active, &doc.draft).unwrap()
        } else {
            let (root, extra, active) = decode_layers(&bytes).unwrap();
            let cursor = if active == 0 {
                root.project.ids()[0]
            } else {
                extra[active - 1].as_ref().unwrap().ids()[0]
            };
            let operation = State {
                active_layer: active as u8,
                cursor,
                ..state.clone()
            };
            assert_eq!(
                open(&encode(&bytes, &operation).unwrap())
                    .unwrap()
                    .unwrap()
                    .base,
                bytes
            );
            encode_layers(
                &root.project,
                [extra[0].as_ref(), extra[1].as_ref()],
                active,
                &root.name,
            )
            .unwrap()
        };
        assert_eq!(rebuilt, bytes);
    }
}
