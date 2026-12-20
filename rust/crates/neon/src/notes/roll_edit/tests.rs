use super::*;
use crate::notes::{selection, writing::Input};
use std::path::Path;

fn book() -> Book {
    let events = [
        0x83, 0x7e, 0x90, 60, 90, 120, 0x91, 64, 80, 0x83, 0x60, 0x80, 60, 0, 0, 0x81, 64, 0, 0,
        0xff, 0x2f, 0,
    ];
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
    bytes.extend_from_slice(&(events.len() as u32).to_be_bytes());
    bytes.extend(events);
    let mut b = Book::read(Path::new("Roll.mid"), &bytes).unwrap();
    b.open = true;
    b.begin();
    b
}

#[test]
fn release_is_pending_recovery_roundtrips_and_apply_is_one_undo() {
    let mut b = book();
    let base = b.project.clone();
    let mut s = Session::new(&b).unwrap();
    let g = s
        .gesture(
            Kind::Move,
            Grid {
                ticks: 120,
                strength: 50,
            },
        )
        .unwrap();
    let p = g.preview(0, 2).unwrap();
    s.pending(&mut b, &g, &p).unwrap();
    assert!(base.shares_snapshot(&b.project));
    assert!(!b.can_undo());
    assert_eq!(b.selected_ids(), s.ids());
    let bytes = b.recovery_bytes().unwrap();
    assert!(bytes.starts_with(b"PNPROJ09"));
    let mut recovered = match Book::recover_copy(Path::new("Copy.pianino"), &bytes).unwrap() {
        Input::Score(book) => *book,
        Input::Draft(_) => panic!("roll draft must retain its applied base"),
    };
    assert_eq!(recovered.project.edits(), base.edits());
    let next = recovered.prepare_update(13).unwrap().unwrap();
    recovered.publish(next);
    recovered.finish_draft();
    let note = &recovered.project.info(s.anchor()).unwrap().edited;
    assert_eq!((note.start_tick, note.pitch), (495, 62));
    assert!(recovered.can_undo());
    let undo = recovered.prepare_update(0x5a).unwrap().unwrap();
    recovered.publish(undo);
    assert_eq!(recovered.project.edits(), base.edits());
    assert!(!recovered.can_undo() && recovered.can_redo());
}

#[test]
fn repeated_release_uses_immutable_origin_and_cancel_restores_source_view() {
    let mut b = book();
    b.discard_draft();
    b.pick();
    b.select(selection::ALL).unwrap();
    b.select(selection::APPLY).unwrap();
    b.field = 6;
    b.selection.as_mut().unwrap().focus = 4;
    b.selection.as_mut().unwrap().confirm = 42;
    b.viewport = Some((0, 3, 0));
    b.message = Some("Исходная карточка");
    let saved = b.pending_snapshot().unwrap();
    let base = b.project.clone();
    let mut s = Session::new(&b).unwrap();
    let g = s.gesture(Kind::Move, s.initial_grid).unwrap();
    s.pending(&mut b, &g, &g.preview(60, 1).unwrap()).unwrap();
    s.pending(&mut b, &g, &g.preview(120, 2).unwrap()).unwrap();
    let candidate = b.candidate(13).unwrap();
    for id in s.ids() {
        let before = &base.info(*id).unwrap().edited;
        let after = &candidate.info(*id).unwrap().edited;
        assert_eq!(
            (after.start_tick, after.pitch),
            (before.start_tick + 120, before.pitch + 2)
        );
    }
    s.cancel(&mut b).unwrap();
    assert_eq!(b.pending_snapshot().unwrap(), saved);
    assert_eq!(
        (b.field, b.viewport, b.message),
        (6, Some((0, 3, 0)), Some("Исходная карточка"))
    );
    let selection = b.selection.as_ref().unwrap();
    assert_eq!((selection.focus, selection.confirm), (4, 42));
    assert!(base.shares_snapshot(&b.project) && !b.can_undo());
}

#[test]
fn dirty_entry_and_changed_owner_or_pending_are_refused_without_overwrite() {
    let mut b = book();
    b.draft.as_mut().unwrap().velocity = Some(99);
    assert_eq!(available(&b), Err(PENDING));
    b.draft = Some(b.project.edit(b.id()));
    let s = Session::new(&b).unwrap();
    b.field = 3;
    assert_eq!(s.cancel(&mut b), Err(STALE));
    assert_eq!(b.field, 3);
    b.field = 0;
    let id = b.id();
    let mut edit = b.project.edit(id);
    edit.transpose = 1;
    b.project.set(&[(id, edit)]).unwrap();
    assert!(!s.current(&b));
    assert_eq!(s.cancel(&mut b), Err(STALE));
    assert_eq!(b.project.edit(id).transpose, 1);
}

#[test]
fn prior_reordering_or_exclusion_keeps_original_cursor_and_selected_ids() {
    for excluded in [false, true] {
        let mut b = book();
        let original_ids = b.project.ids().to_vec();
        let mut prior = b.project.edit(original_ids[0]);
        if excluded {
            prior.excluded = true;
            b.cursor = 1;
        } else {
            prior.offset = 360;
            b.cursor = 0;
        }
        b.project.set(&[(original_ids[0], prior)]).unwrap();
        b.begin();
        let cursor = b.cursor;
        let expected = original_ids[cursor];
        let before = b.pending_snapshot().unwrap();
        let base = b.project.clone();
        let mut session = Session::new(&b).unwrap();
        assert_eq!(session.ids(), &[expected]);
        let gesture = session.gesture(Kind::Move, session.initial_grid).unwrap();
        session
            .pending(&mut b, &gesture, &gesture.preview(120, 1).unwrap())
            .unwrap();
        let pending = b.pending_snapshot().unwrap().unwrap();
        assert_eq!(pending.cursor, expected);
        let Operation::Batch {
            selected, anchor, ..
        } = pending.operation
        else {
            panic!("batch required");
        };
        assert_eq!(selected, vec![expected]);
        assert_eq!(anchor, expected);
        assert_eq!(b.cursor, cursor);
        assert!(base.shares_snapshot(&b.project));
        let candidate = b.candidate(13).unwrap();
        let old = &base.info(expected).unwrap().edited;
        let new = &candidate.info(expected).unwrap().edited;
        assert_eq!(
            (new.start_tick, new.pitch),
            (old.start_tick + 120, old.pitch + 1)
        );
        session.cancel(&mut b).unwrap();
        assert_eq!(b.pending_snapshot().unwrap(), before);
        assert_eq!(b.cursor, cursor);
    }
}
