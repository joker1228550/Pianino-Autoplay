//! Track arrangements must remain independent of the source and note edits.
use pianino_midi::{
    Edit, NoteId, Project,
    mix::{Mix, Mixer},
};

// Tick 0 has a long C4, a louder C5, F#4 and a drum on the first track.
// The next two melodic attacks are only a tick apart. Track 3 is drums only.
fn score() -> Project {
    let tracks: &[&[u8]] = &[
        &[
            0, 0x90, 60, 55, 0, 0x99, 112, 127, 5, 0x89, 112, 10, 91, 0x80, 60, 30,
        ],
        &[
            0, 0x91, 72, 100, 16, 0x81, 72, 31, 8, 0x91, 67, 90, 30, 0x81, 67, 32,
        ],
        &[
            0, 0x92, 66, 90, 12, 0x82, 66, 33, 13, 0x92, 69, 85, 26, 0x82, 69, 34,
        ],
        &[24, 0x99, 118, 100, 6, 0x89, 118, 35],
    ];
    let mut bytes = b"MThd\0\0\0\x06\0\x01\0\x04\0\x60".to_vec();
    for track in tracks {
        bytes.extend(b"MTrk");
        bytes.extend((track.len() as u32 + 4).to_be_bytes());
        bytes.extend(*track);
        bytes.extend([0, 0xff, 0x2f, 0]);
    }
    Project::new(&bytes).unwrap()
}

fn playing(p: &Project) -> Vec<NoteId> {
    (0..p.song().notes.len())
        .map(|i| p.id_at(i).unwrap())
        .collect()
}

fn unchanged(p: &Project, before: &Project) {
    assert_eq!(p.revision(), before.revision());
    assert_eq!(p.mix(), before.mix());
    assert_eq!(p.edits(), before.edits());
    assert_eq!(p.song(), before.song());
    assert_eq!(p.can_undo(), before.can_undo());
    assert_eq!(p.can_redo(), before.can_redo());
}

#[test]
fn choose_after_both_pitch_layers_and_group_only_equal_edited_ticks() {
    let mut p = score();
    let [long, drum, loud, lower, first, beat, second] = *p.ids() else {
        unreachable!()
    };
    let original = p.original().clone();
    let release = p.info(long).unwrap().release;
    let edit = Edit {
        transpose: 1,
        ..Edit::default()
    };
    p.set(&[(long, edit)]).unwrap();
    let mut mix = Mixer::default();
    mix.current.set_octave(0, 1).unwrap();
    mix.current.light = true;
    p.set_mix(mix).unwrap();
    assert_eq!(playing(&p), [long, drum, first, beat, second]);
    let note = &p.song().notes[0];
    assert_eq!(
        (
            note.pitch,
            note.velocity,
            note.end_tick,
            note.release_velocity
        ),
        (73, 55, 96, 30)
    );
    assert_eq!(p.info(long).unwrap().release, release);
    assert_eq!(p.edit(long), edit);
    for id in [loud, lower] {
        let info = p.info(id).unwrap();
        assert_eq!(info.index, None);
        assert!(info.reason.unwrap().contains("аккорд"));
    }
    for id in [drum, beat] {
        let info = p.info(id).unwrap();
        assert_eq!(info.edited, original.notes[info.original]);
        assert!(p.sources(info.index.unwrap()).is_empty());
    }
    let earlier = Edit {
        offset: -1,
        ..Edit::default()
    };
    p.set(&[(second, earlier)]).unwrap();
    // After the move, track 2 precedes the drum on track 3 at tick 24.
    assert_eq!(playing(&p), [long, drum, second, beat]);
    assert_eq!(p.info(second).unwrap().edited.start_tick, 24);
    assert_eq!(p.original(), &original);
}

#[test]
fn exact_unisons_prefer_velocity_then_source_order_and_rebuild_links() {
    let mut p = score();
    let (a, b) = (p.ids()[0], p.ids()[2]);
    let mut mix = Mixer::default();
    mix.current.set_octave(0, 1).unwrap();
    p.set_mix(mix.clone()).unwrap();
    assert_eq!(p.sources(0), [a, b]);
    mix.current.light = true;
    p.set_mix(mix).unwrap();
    assert_eq!(p.info(a).unwrap().index, None);
    assert_eq!(p.sources(p.info(b).unwrap().index.unwrap()), [b]);
    p.set(&[(
        a,
        Edit {
            velocity: Some(100),
            ..Edit::default()
        },
    )])
    .unwrap();
    assert_eq!(p.sources(0), [a]);
    assert_eq!(p.info(b).unwrap().index, None);
    p.undo().unwrap();
    p.undo().unwrap();
    assert_eq!(p.sources(0), [a, b]);
}

#[test]
fn discarded_lower_voice_does_not_extend_playback_or_cut_a_held_note() {
    let mut p = score();
    let lower = p.ids()[3];
    let extend = Edit {
        length: Some(10_000),
        ..Edit::default()
    };
    p.set(&[(lower, extend)]).unwrap();
    assert_eq!(p.song().duration_ticks, 10_000);
    let mut mix = Mixer::default();
    mix.current.light = true;
    p.set_mix(mix).unwrap();
    assert_eq!(p.info(lower).unwrap().index, None);
    assert_eq!(p.song().duration_ticks, 96);
    assert_eq!(p.song().duration_us, 500_000);
    p.undo().unwrap();
    assert_eq!(p.song().duration_ticks, 10_000);
}

#[test]
fn invalid_tracks_slots_and_combined_pitch_leave_history_and_audio_unchanged() {
    let mut p = score();
    let (high, low) = (p.ids()[0], p.ids()[3]);
    p.set(&[
        (
            high,
            Edit {
                transpose: 36,
                ..Edit::default()
            },
        ),
        (
            low,
            Edit {
                transpose: -36,
                ..Edit::default()
            },
        ),
    ])
    .unwrap();
    let mut good = Mixer::default();
    good.current.muted.insert(1);
    p.set_mix(good.clone()).unwrap();
    p.undo().unwrap();
    let before = p.clone();
    for (id, value) in [(0, 3), (2, -3), (1, 4), (1, 0), (3, 1), (98, 2)] {
        let mut bad = good.clone();
        bad.current.octaves.insert(id, value);
        assert!(p.set_mix(bad).is_err());
        unchanged(&p, &before);
    }
    let mut bad = good.clone();
    bad.current.muted.extend([0, 2]);
    assert!(p.set_mix(bad).is_err());
    let mut slot = Mix::default();
    slot.muted.insert(99);
    bad = good.clone();
    bad.slots[15] = Some(slot);
    assert!(p.set_mix(bad).is_err());
    unchanged(&p, &before);
    assert!(p.redo().unwrap());
    assert_eq!(p.mix(), &good);
    assert!(!p.set_mix(good).unwrap());
}

#[test]
fn note_batch_under_a_mix_cannot_partially_overflow_or_leave_only_drums() {
    let mut p = score();
    let mut mix = Mixer::default();
    mix.current.muted.extend([1, 2]);
    mix.current.set_octave(0, 3).unwrap();
    p.set_mix(mix).unwrap();
    let before = p.clone();
    let other = (
        p.ids()[2],
        Edit {
            velocity: Some(61),
            ..Edit::default()
        },
    );
    for edit in [
        Edit {
            transpose: 36,
            ..Edit::default()
        },
        Edit {
            excluded: true,
            ..Edit::default()
        },
    ] {
        assert!(p.set(&[other, (p.ids()[0], edit)]).is_err());
        unchanged(&p, &before);
    }
}

#[test]
fn reset_is_one_step_and_preserves_slots_and_the_archive() {
    let mut p = score();
    let original = p.clone();
    let note = p.ids()[2];
    let mut mixer = Mixer::default();
    mixer.current.muted.insert(1);
    mixer.current.set_octave(0, -3).unwrap();
    mixer.slots[15] = Some(mixer.current.clone());
    p.set_mix(mixer.clone()).unwrap();
    let edit = Edit {
        velocity: Some(42),
        ..Edit::default()
    };
    p.set(&[(note, edit)]).unwrap();
    assert_eq!(p.info(note).unwrap().index, None);
    assert_eq!(p.info(note).unwrap().edited.velocity, 42);
    let applied = p.song().clone();
    assert!(p.reset().unwrap());
    assert_eq!(p.song(), original.song());
    assert_eq!(p.mix().slots, mixer.slots);
    assert!(!p.mix().current.active());
    assert!(p.edits().is_empty());
    assert!(!p.reset().unwrap());
    assert!(p.undo().unwrap());
    assert_eq!(p.mix(), &mixer);
    assert_eq!(p.song(), &applied);
    assert_eq!(p.edit(note), edit);
    assert!(p.redo().unwrap());
    assert_eq!(p.song(), original.song());
    assert_eq!(p.mix().slots, mixer.slots);
    assert_eq!(p.bytes(), original.bytes());
}

#[test]
fn workspace_requires_matching_voices_and_preserves_the_percussion_policy() {
    use pianino_midi::legacy::WorkspaceTrack;
    let p = score();
    let c = p.catalog().unwrap();
    let row = |id, enabled, octave_offset| WorkspaceTrack {
        id,
        enabled,
        octave_offset,
        ..Default::default()
    };
    let a = [
        row(2, false, -2),
        row(0, true, 1),
        row(1, false, 0),
        row(3, false, 3),
    ];
    let mix = Mix::from_workspace(c, &a).unwrap();
    assert_eq!(mix, Mix::from_workspace(c, &a[..3]).unwrap());
    assert_eq!(mix.muted, [1, 2].into_iter().collect());
    assert_eq!(mix.octaves, [(2, -2), (0, 1)].into_iter().collect());
    assert!(Mix::from_workspace(c, &a[..2]).is_err());
    for row in [row(0, true, 0), row(99, true, 0), row(1, true, -4)] {
        let mut bad = a.clone();
        bad[2] = row;
        assert!(Mix::from_workspace(c, &bad).is_err());
    }
    let mut silent = a;
    silent[1].enabled = false;
    silent[3].enabled = true;
    assert!(Mix::from_workspace(c, &silent).is_err());
}
