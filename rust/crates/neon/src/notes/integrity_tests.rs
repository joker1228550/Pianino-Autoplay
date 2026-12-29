//! Editing can intentionally silence a projection without erasing its source.
//! These isolated numeric fixtures exercise the same Book/Project operations
//! as the source card, avoiding endpoint access or a musical corpus.
use super::{Book, Edit, FIELD, project_file, selection, writing::Input};
use std::path::Path;

fn source() -> Vec<u8> {
    // Two simultaneous, independent numeric note pairs at PPQ 480.
    let events = [
        0, 0x90, 60, 80, 0, 0x91, 61, 90, 120, 0x80, 60, 20, 0, 0x81, 61, 30, 0, 0xff, 0x2f, 0,
    ];
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
    bytes.extend_from_slice(&(events.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&events);
    bytes
}

fn excluded_book() -> Book {
    let mut book = Book::read(Path::new("source.mid"), &source()).unwrap();
    book.open = true;
    book.pick();
    book.select(selection::ALL).unwrap();
    book.select(selection::APPLY).unwrap();
    book.adjust(FIELD + 12); // Included = No for the entire selection.
    let update = book.prepare_update(13).unwrap().unwrap();
    book.publish(update);
    book.finish_draft();
    assert!(book.project.song().notes.is_empty());
    assert_eq!(book.project.original().notes.len(), 2);
    book
}

#[test]
fn excluded_projection_reopens_with_original_ids_and_reversible_note_edits() {
    let book = excluded_book();
    let before = book.project.clone();
    let bytes = project_file::encode_layers(book.root(), book.extras(), 0, &book.name).unwrap();
    eprintln!("PN_EDITOR_REOPEN_BOUNDARY");
    let mut reopened = Book::read(Path::new("muted.pianino"), &bytes)
        .expect("an excluded projection must retain access to its archived notes");
    assert!(reopened.project.song().notes.is_empty());
    assert_eq!(reopened.project.bytes(), source());
    assert_eq!(reopened.project.ids(), before.ids());
    assert_eq!(reopened.project.edits(), before.edits());
    assert!(!reopened.is_home());
    assert!(reopened.saved && !reopened.dirty());

    // The source card remains addressable even though the playable view is empty.
    reopened.open = true;
    reopened.cursor = 1;
    let selected = reopened.id();
    reopened.begin();
    reopened.adjust(FIELD + 13); // Include this original note again.
    let update = reopened.prepare_update(13).unwrap().unwrap();
    reopened.publish(update);
    reopened.finish_draft();
    assert_eq!(reopened.project.song().notes.len(), 1);
    assert_eq!(reopened.project.id_at(0), Some(selected));
    let restored_note = reopened.project.song().notes[0].clone();
    let update = reopened.prepare_update(0x5a).unwrap().unwrap();
    reopened.publish(update);
    assert!(reopened.project.song().notes.is_empty());
    let update = reopened.prepare_update(0x59).unwrap().unwrap();
    reopened.publish(update);
    assert_eq!(reopened.project.song().notes, [restored_note]);
    assert_eq!(reopened.project.bytes(), before.bytes());
    eprintln!("PN_EDITOR_REOPEN_AFTER");
}

#[test]
fn pending_reinclusion_over_silent_applied_base_roundtrips_without_applying_it() {
    let mut book = excluded_book();
    book.cursor = 1;
    book.begin();
    book.adjust(FIELD + 13);
    let expected = book.pending_snapshot().unwrap();
    eprintln!("PN_EDITOR_PENDING_BOUNDARY");
    let bytes = book
        .recovery_bytes()
        .expect("pending reinclusion must retain the silent applied source");
    let Input::Score(mut resumed) = Input::read(Path::new("pending.pianino"), &bytes)
        .expect("a pending note edit over a silent base must be recoverable")
    else {
        panic!("a retained source must remain a source document");
    };
    assert!(resumed.project.song().notes.is_empty());
    assert_eq!(resumed.pending_snapshot().unwrap(), expected);
    assert_eq!(resumed.project.bytes(), source());
    let update = resumed.prepare_update(13).unwrap().unwrap();
    resumed.publish(update);
    resumed.finish_draft();
    assert_eq!(resumed.project.song().notes.len(), 1);
    eprintln!("PN_EDITOR_PENDING_AFTER");
}

#[test]
fn excluded_projection_reset_restores_every_original_without_extra_undo_steps() {
    let book = excluded_book();
    let bytes = project_file::encode_layers(book.root(), book.extras(), 0, &book.name).unwrap();
    eprintln!("PN_EDITOR_RESET_BOUNDARY");
    let mut reopened = Book::read(Path::new("reset.pianino"), &bytes)
        .expect("Return MIDI must be reachable after saving an excluded projection");
    let update = reopened.prepare_update(0x52).unwrap().unwrap();
    reopened.publish(update);
    assert_eq!(reopened.project.song(), reopened.project.original());
    assert!(reopened.project.edits().is_empty());
    assert!(reopened.can_undo());
    let update = reopened.prepare_update(0x5a).unwrap().unwrap();
    reopened.publish(update);
    assert!(reopened.project.song().notes.is_empty());
    assert!(!reopened.can_undo());
    assert_eq!(reopened.project.bytes(), source());
    eprintln!("PN_EDITOR_RESET_AFTER");
}

#[test]
fn genuinely_empty_external_sources_stay_rejected_but_repaired_notes_stay_readable() {
    eprintln!("PN_EDITOR_CONTROL_BOUNDARY");
    let empty = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk\0\0\0\x04\0\xff\x2f\0";
    assert!(Book::read(Path::new("empty.mid"), empty).is_err());
    let project = pianino_midi::Project::new(empty).unwrap();
    let bytes = project_file::encode_layers(&project, [None, None], 0, "empty").unwrap();
    assert!(Book::read(Path::new("empty.pianino"), &bytes).is_err());

    let zero =
        b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk\0\0\0\x0c\0\x90\x3c\x50\0\x80\x3c\0\0\xff\x2f\0";
    assert!(Book::read(Path::new("zero.mid"), zero).is_err());
    let mut repaired = pianino_midi::Project::new(zero).unwrap();
    let id = repaired.ids()[0];
    repaired
        .set(&[(
            id,
            Edit {
                length: Some(120),
                ..Edit::default()
            },
        )])
        .unwrap();
    let bytes = project_file::encode_layers(&repaired, [None, None], 0, "repaired").unwrap();
    assert_eq!(
        Book::read(Path::new("repaired.pianino"), &bytes)
            .unwrap()
            .project
            .song(),
        repaired.song()
    );
    eprintln!("PN_EDITOR_CONTROL_AFTER");
}
