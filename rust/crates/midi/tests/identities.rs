//! A pending preparation must never attach to a replaced or sibling-edited
//! document, nor accept a changed in-memory score under an unchanged file.
use pianino_midi::{Edit, Project, SongIdentity};
use std::collections::BTreeSet;

// One isolated synthetic note, shared with existing source-plan controls.
const MIDI: &[u8] = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\x80MTrk\x00\x00\x00\x0d\x00\x90\x3c\x40\x83\x00\x80\x3c\x00\x00\xff\x2f\x00";

#[test]
fn project_snapshot_keeps_the_same_owner_and_rejects_reopened_identical_bytes() {
    let project = Project::new(MIDI).unwrap();
    let snapshot = project.snapshot();
    let cloned = project.clone();
    assert!(snapshot.matches(&project));
    assert!(snapshot.matches(&cloned));
    let reopened = Project::new(MIDI).unwrap();
    assert_eq!(reopened.bytes(), project.bytes());
    assert_eq!(reopened.song(), project.song());
    assert_eq!(reopened.revision(), project.revision());
    assert!(!snapshot.matches(&reopened));
    drop(project);
    assert!(snapshot.matches(&cloned));
}

#[test]
fn equal_revision_sibling_edits_and_undo_do_not_reuse_a_prepared_snapshot() {
    let original = Project::new(MIDI).unwrap();
    let mut left = original.clone();
    let mut right = original.clone();
    for (project, velocity) in [(&mut left, 61), (&mut right, 62)] {
        project
            .set(&[(
                project.ids()[0],
                Edit {
                    velocity: Some(velocity),
                    ..Edit::default()
                },
            )])
            .unwrap();
    }
    assert_eq!(left.revision(), right.revision());
    assert_eq!(left.bytes(), right.bytes());
    let snapshot = left.snapshot();
    assert!(snapshot.matches(&left));
    assert!(!snapshot.matches(&right));
    assert!(!snapshot.matches(&original));
    left.undo().unwrap();
    assert_eq!(left.song(), original.song());
    assert!(!snapshot.matches(&left));
    left.redo().unwrap();
    assert!(!snapshot.matches(&left));
}

#[test]
fn bookmark_and_mixer_changes_also_invalidate_the_document_snapshot() {
    let original = Project::new(MIDI).unwrap();
    let snapshot = original.snapshot();
    let mut marked = original.clone();
    marked.set_bookmark(0, Some(&BTreeSet::from([0]))).unwrap();
    assert_eq!(marked.song(), original.song());
    assert!(!snapshot.matches(&marked));
    let mut mixed = original.clone();
    let mut mixer = mixed.mix().clone();
    mixer.current.light = true;
    mixed.set_mix(mixer).unwrap();
    assert!(!snapshot.matches(&mixed));
    assert!(snapshot.matches(&original));
}

#[test]
fn musical_identity_covers_every_event_field_and_source_extent() {
    let song = Project::new(MIDI).unwrap().song().clone();
    let identity = SongIdentity::new(&song).unwrap();
    assert!(identity.matches(&song.clone()));
    let changes: &[fn(&mut pianino_midi::Song)] = &[
        |s| s.format ^= 1,
        |s| s.track_count += 1,
        |s| s.ppq += 1,
        |s| s.duration_ticks += 1,
        |s| s.duration_us += 1,
        |s| s.notes[0].pitch += 1,
        |s| s.notes[0].velocity += 1,
        |s| s.notes[0].release_velocity += 1,
        |s| s.notes[0].channel += 1,
        |s| s.notes[0].port += 1,
        |s| s.notes[0].track += 1,
        |s| s.notes[0].attack_order += 1,
        |s| s.notes[0].attack_event_order += 1,
        |s| s.notes[0].release_order += 1,
        |s| s.notes[0].release_event_order += 1,
        |s| s.notes[0].start_tick += 1,
        |s| s.notes[0].end_tick += 1,
        |s| s.notes[0].start_us += 1,
        |s| s.notes[0].end_us += 1,
        |s| s.notes.push(s.notes[0].clone()),
    ];
    for (index, change) in changes.iter().enumerate() {
        let mut changed = song.clone();
        change(&mut changed);
        assert!(!identity.matches(&changed), "changed field {index}");
    }
}

#[test]
fn changed_clock_is_rejected_even_when_the_copied_notes_are_unchanged() {
    let song = Project::new(MIDI).unwrap().song().clone();
    let identity = SongIdentity::new(&song).unwrap();
    let mut raw = MIDI.to_vec();
    raw[13] = 0x81; // distinct PPQ in the other source's tempo map
    let other = Project::new(&raw).unwrap();
    let mut changed = song.clone();
    changed.tempo_map = other.song().tempo_map.clone();
    assert_eq!(changed.notes, song.notes);
    assert!(!identity.matches(&changed));
}
