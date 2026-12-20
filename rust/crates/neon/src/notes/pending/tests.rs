use super::*;
use crate::{
    notes::{selection, tracks, writing::Input},
    recovery::preview::Preview,
};
use pianino_midi::project_file::{self, pending, writing};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const MIDI: &[u8] = include_bytes!("../../../../../fixtures/neon-etude.mid");
const ARCHIVE: &[u8] = include_bytes!("../../../../../fixtures/t05-streams.autoplay");
static NEXT: AtomicU64 = AtomicU64::new(0);

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "pianino-pending-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn book(&self, bytes: &[u8], extension: &str) -> Book {
        let p = self.0.join("Исходная").with_extension(extension);
        fs::write(&p, bytes).unwrap();
        Book::read(&p, bytes).unwrap()
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn apply(book: &mut Book, action: usize) {
    let next = book.prepare_update(action).unwrap().unwrap();
    book.publish(next);
    book.finish_draft();
}

fn restore(path: &Path, bytes: &[u8]) -> Book {
    match Book::recover_copy(path, bytes).unwrap() {
        Input::Score(book) => *book,
        Input::Draft(_) => panic!("pending operation requires an applied score"),
    }
}

fn assert_one_undo(book: &mut Book, action: usize, base: &[u8]) {
    assert!(!book.can_undo() && !book.can_redo());
    apply(book, action);
    let applied = book.recovery_bytes().unwrap();
    assert_ne!(applied, base);
    assert!(book.can_undo() && !book.can_redo());
    apply(book, 0x5a);
    assert_eq!(book.recovery_bytes().unwrap(), base);
    assert!(!book.can_undo() && book.can_redo());
    apply(book, 0x59);
    assert_eq!(book.recovery_bytes().unwrap(), applied);
    assert!(book.can_undo() && !book.can_redo());
}

fn reprojected(folder: &Folder, excluded: bool) -> Book {
    let mut book = folder.book(MIDI, "mid");
    book.begin();
    if excluded {
        book.adjust(0x58);
    } else {
        book.draft.as_mut().unwrap().offset = i64::try_from(
            book.project
                .original()
                .notes
                .iter()
                .map(|note| note.end_tick)
                .max()
                .unwrap()
                + u64::from(book.project.original().ppq),
        )
        .unwrap();
    }
    apply(&mut book, 13);
    assert_ne!(book.project.id_at(0), Some(book.project.ids()[0]));
    if excluded {
        assert_eq!(book.project.id_at(book.project.ids().len() - 1), None);
    }
    book.save().unwrap();
    book
}

#[test]
fn note_recovery_keeps_original_cursor_after_applied_reordering_or_exclusion() {
    for excluded in [false, true] {
        for last in [false, true] {
            let folder = Folder::new();
            let mut book = reprojected(&folder, excluded);
            let base = fs::read(&book.path).unwrap();
            let prior = book.project.clone();
            book.cursor = if last {
                book.project.ids().len() - 1
            } else {
                0
            };
            let id = book.id();
            book.begin();
            book.adjust(0x44);
            let bytes = book.recovery_bytes().unwrap();
            let envelope = pending::open(&bytes).unwrap().unwrap();
            assert_eq!(envelope.base, base);
            assert_eq!(envelope.state.cursor, id);
            let copy = folder.0.join("Нота-после-правки.pianino");
            let mut restored = restore(&copy, &bytes);
            assert_eq!((restored.cursor, restored.id()), (book.cursor, id));
            assert_eq!(restored.draft, book.draft);
            assert_eq!(restored.recovery_bytes().unwrap(), bytes);
            restored.finish_draft();
            assert_eq!(restored.recovery_bytes().unwrap(), base);
            assert!(!restored.dirty());

            let mut restored = restore(&copy, &bytes);
            assert_one_undo(&mut restored, 13, &base);
            for &original_id in prior.ids() {
                let mut expected = prior.edit(original_id);
                expected.offset += i64::from(original_id == id);
                assert_eq!(restored.project.edit(original_id), expected);
            }
            assert_eq!(restored.project.bytes(), MIDI);
            assert_eq!(fs::read(&book.path).unwrap(), base);
            assert_eq!(fs::read(folder.0.join("Исходная.mid")).unwrap(), MIDI);
            assert!(!copy.exists());
        }
    }
}

#[test]
fn batch_recovery_keeps_original_rows_anchor_and_cursor_after_projection_changes() {
    for excluded in [false, true] {
        for last in [false, true] {
            let folder = Folder::new();
            let mut book = reprojected(&folder, excluded);
            let base = fs::read(&book.path).unwrap();
            let prior = book.project.clone();
            let last_row = prior.ids().len() - 1;
            let rows = [0, 2, last_row];
            let ids: Vec<_> = rows.iter().map(|&row| prior.ids()[row]).collect();
            book.cursor = 0;
            book.pick();
            book.select(selection::CLEAR).unwrap();
            for row in rows {
                book.select(selection::CHECK + row).unwrap();
            }
            book.select(selection::MARKS).unwrap();
            book.select(selection::NEXT_SLOT).unwrap();
            book.cursor = if last { last_row } else { 0 };
            book.select(selection::APPLY).unwrap();
            book.adjust(0x44);
            let bytes = book.recovery_bytes().unwrap();
            let state = pending::open(&bytes).unwrap().unwrap().state;
            assert_eq!(state.cursor, prior.ids()[book.cursor]);
            let Operation::Batch {
                selected, anchor, ..
            } = state.operation
            else {
                panic!("pending group required");
            };
            let mut canonical = ids.clone();
            canonical.sort_unstable();
            assert_eq!(selected, canonical);
            assert_eq!(anchor, prior.ids()[0]);

            let copy = folder.0.join("Группа-после-правки.pianino");
            let mut restored = restore(&copy, &bytes);
            assert_eq!(restored.cursor, book.cursor);
            assert_eq!(restored.selected_ids(), ids);
            let selection = restored.selection.as_ref().unwrap();
            assert_eq!(selection.rows, rows.into_iter().collect());
            assert_eq!(
                (selection.anchor, selection.marks, selection.slot),
                (0, true, 1)
            );
            assert_eq!(restored.recovery_bytes().unwrap(), bytes);
            restored.discard_draft();
            assert!(restored.selecting());
            assert_eq!(restored.recovery_bytes().unwrap(), base);
            assert!(!restored.dirty());

            let mut restored = restore(&copy, &bytes);
            assert_one_undo(&mut restored, 13, &base);
            for &id in prior.ids() {
                let mut expected = prior.edit(id);
                expected.offset += i64::from(ids.contains(&id));
                assert_eq!(restored.project.edit(id), expected);
            }
            assert_eq!(restored.project.bytes(), MIDI);
            assert_eq!(fs::read(&book.path).unwrap(), base);
            assert_eq!(fs::read(folder.0.join("Исходная.mid")).unwrap(), MIDI);
            assert!(!copy.exists());
        }
    }
}

#[test]
fn tracks_recovery_keeps_original_note_cursor_after_projection_changes() {
    for excluded in [false, true] {
        for last in [false, true] {
            let folder = Folder::new();
            let mut book = reprojected(&folder, excluded);
            let base = fs::read(&book.path).unwrap();
            let prior = book.project.clone();
            book.cursor = if last { prior.ids().len() - 1 } else { 0 };
            book.open_rack().unwrap();
            book.rack_action(tracks::DOWN, 6).unwrap();
            let bytes = book.recovery_bytes().unwrap();
            assert_eq!(
                pending::open(&bytes).unwrap().unwrap().state.cursor,
                prior.ids()[book.cursor]
            );
            let copy = folder.0.join("Дорожки-после-правки.pianino");
            let mut restored = restore(&copy, &bytes);
            assert_eq!(restored.cursor, book.cursor);
            assert_eq!(
                restored.pending_snapshot().unwrap(),
                book.pending_snapshot().unwrap()
            );
            assert_eq!(restored.recovery_bytes().unwrap(), bytes);
            restored.rack_action(27, 6).unwrap();
            assert_eq!(restored.recovery_bytes().unwrap(), base);
            assert!(!restored.dirty());

            let mut restored = restore(&copy, &bytes);
            assert_one_undo(&mut restored, tracks::APPLY, &base);
            assert_eq!(restored.project.edits(), prior.edits());
            assert_eq!(restored.project.mix(), &book.rack.as_ref().unwrap().plan);
            assert_eq!(restored.project.bytes(), MIDI);
            assert_eq!(fs::read(&book.path).unwrap(), base);
            assert_eq!(fs::read(folder.0.join("Исходная.mid")).unwrap(), MIDI);
            assert!(!copy.exists());
        }
    }
}

#[test]
fn note_snapshot_preserves_savepoint_source_history_and_cancel_apply_semantics() {
    let folder = Folder::new();
    let mut book = folder.book(MIDI, "mid");
    book.begin();
    book.adjust(0x56);
    apply(&mut book, 13);
    book.save().unwrap();
    let source = book.path.clone();
    let original = fs::read(&source).unwrap();
    let disk = book.disk;
    let revision = book.project.revision();
    let history = (book.can_undo(), book.can_redo());
    book.cursor = 2;
    book.begin();
    book.adjust(0x44);
    let old = book.draft;
    let bytes = book.recovery_bytes().unwrap();
    assert_eq!(pending::open(&bytes).unwrap().unwrap().base, original);
    assert_eq!(
        (book.disk, book.project.revision(), book.saved),
        (disk, revision, true)
    );
    assert_eq!((book.can_undo(), book.can_redo()), history);
    assert_eq!(book.draft, old);
    assert!(book.dirty());
    assert_eq!(fs::read(&source).unwrap(), original);

    let copy = folder.0.join("Восстановленная 🎹.pianino");
    let mut restored = restore(&copy, &bytes);
    assert!(!copy.exists());
    assert_eq!(restored.pending_kind(), Some(PendingKind::Note));
    assert_eq!(restored.id(), book.id());
    assert_eq!(restored.draft, book.draft);
    assert_eq!(restored.field, book.field);
    assert!(restored.open && restored.dirty());
    assert_eq!(restored.recovery_bytes().unwrap(), bytes);
    restored.finish_draft();
    assert_eq!(restored.recovery_bytes().unwrap(), original);
    assert!(!restored.can_undo() && !restored.dirty());

    let mut restored = restore(&copy, &bytes);
    writing::publish_recovery(&copy, &bytes).unwrap();
    assert_one_undo(&mut restored, 13, &original);
    restored.save().unwrap();
    let reopened = Book::read(&copy, &fs::read(&copy).unwrap()).unwrap();
    assert_eq!(reopened.project.edits(), restored.project.edits());
    assert!(reopened.pending_kind().is_none());
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(fs::read(folder.0.join("Исходная.mid")).unwrap(), MIDI);
}

#[test]
fn noncontiguous_group_keeps_stable_selection_and_relative_parameters() {
    let folder = Folder::new();
    let mut book = folder.book(MIDI, "mid");
    book.save().unwrap();
    let base = book.recovery_bytes().unwrap();
    book.cursor = 6;
    book.pick();
    for key in [
        selection::CLEAR,
        selection::CHECK + 1,
        selection::CHECK + 3,
        selection::CHECK + 6,
        selection::MARKS,
        selection::NEXT_SLOT,
        selection::APPLY,
    ] {
        book.select(key).unwrap();
    }
    book.adjust(0x44);
    let state = book.pending_snapshot().unwrap().unwrap();
    let bytes = book.recovery_bytes().unwrap();
    let copy = folder.0.join("Группа.pianino");
    let mut restored = restore(&copy, &bytes);
    assert_eq!(restored.pending_snapshot().unwrap(), Some(state));
    assert_eq!(restored.selected_ids(), book.selected_ids());
    let s = restored.selection.as_ref().unwrap();
    assert_eq!(s.rows, [1, 3, 6].into_iter().collect());
    assert_eq!((s.anchor, s.marks, s.slot), (6, true, 1));
    restored.discard_draft();
    assert!(restored.selecting());
    assert_eq!(restored.recovery_bytes().unwrap(), base);
    assert!(!restored.dirty());
    let mut restored = restore(&copy, &bytes);
    assert_one_undo(&mut restored, 13, &base);
    for (i, id) in restored.project.ids().iter().enumerate() {
        assert_eq!(
            restored.project.edit(*id).offset,
            i64::from([1, 3, 6].contains(&i))
        );
    }
}

#[test]
fn pending_cross_layer_mix_is_not_materialized_until_one_apply_and_undo() {
    let folder = Folder::new();
    let mut book = folder.book(ARCHIVE, "autoplay");
    book.save().unwrap();
    let original = fs::read(&book.path).unwrap();
    book.open_rack().unwrap();
    for k in [
        tracks::SOURCE + 2,
        tracks::DOWN,
        tracks::NEXT_SLOT,
        tracks::STORE,
    ] {
        book.rack_action(k, 6).unwrap();
    }
    let state = book.pending_snapshot().unwrap().unwrap();
    let bytes = book.recovery_bytes().unwrap();
    assert_eq!(book.layers.active, 0);
    assert!(!book.can_undo());
    assert_eq!(book.root().bytes(), ARCHIVE);
    let copy = folder.0.join("Микс.pianino");
    let mut restored = restore(&copy, &bytes);
    assert_eq!(restored.pending_snapshot().unwrap(), Some(state));
    assert_eq!(restored.layers.active, 0);
    assert_eq!(restored.rack.as_ref().unwrap().layer, 2);
    assert_eq!(restored.rack.as_ref().unwrap().slot, 1);
    assert_eq!(restored.recovery_bytes().unwrap(), bytes);
    restored.rack_action(27, 6).unwrap();
    assert_eq!(restored.recovery_bytes().unwrap(), original);
    let mut restored = restore(&copy, &bytes);
    assert_one_undo(&mut restored, tracks::APPLY, &original);
    assert_eq!(restored.layers.active, 2);
    assert_eq!(restored.project.mix(), &book.rack.as_ref().unwrap().plan);
    assert_eq!(fs::read(&book.path).unwrap(), original);
}

#[test]
fn a_source_only_layer_choice_is_protected_until_cancel_or_one_apply() {
    let folder = Folder::new();
    for layer in [1, 2] {
        let mut book = folder.book(ARCHIVE, "autoplay");
        let base = book.recovery_bytes().unwrap();
        book.open_rack().unwrap();
        book.rack_action(tracks::SOURCE + layer, 6).unwrap();
        assert!(!book.rack.as_ref().unwrap().dirty());
        assert!(book.dirty());
        assert_eq!(book.layers.active, 0);
        let bytes = book.recovery_bytes().unwrap();
        let path = folder.0.join("Выбор-слоя.pianino");
        let mut restored = restore(&path, &bytes);
        assert!(restored.dirty());
        assert_eq!(restored.rack.as_ref().unwrap().layer, layer);
        restored.rack_action(27, 6).unwrap();
        assert!(!restored.dirty());
        assert_eq!(restored.recovery_bytes().unwrap(), base);
        let mut restored = restore(&path, &bytes);
        assert_one_undo(&mut restored, tracks::APPLY, &base);
        assert_eq!(restored.layers.active, layer);
    }
}

#[test]
fn invalid_intermediate_operations_survive_and_apply_still_refuses_without_mutation() {
    let folder = Folder::new();
    for kind in [PendingKind::Note, PendingKind::Batch, PendingKind::Tracks] {
        let mut book = Book::read(Path::new("base.mid"), MIDI).unwrap();
        let base = book.recovery_bytes().unwrap();
        match kind {
            PendingKind::Note => {
                book.begin();
                book.draft.as_mut().unwrap().offset = i64::MIN;
            }
            PendingKind::Batch => {
                book.pick();
                book.select(selection::ALL).unwrap();
                book.select(selection::APPLY).unwrap();
                for _ in 0..127 {
                    book.adjust(super::super::FIELD + 4);
                }
            }
            PendingKind::Tracks => {
                book.open_rack().unwrap();
                let rack = book.rack.as_mut().unwrap();
                rack.plan.current.muted = rack.voices.iter().map(|v| v.id).collect();
            }
        }
        let bytes = book.recovery_bytes().unwrap();
        let mut restored = restore(&folder.0.join("invalid.pianino"), &bytes);
        assert_eq!(restored.pending_kind(), Some(kind));
        assert!(restored.prepare_update(13).is_err());
        assert_eq!(restored.applied_recovery_bytes().unwrap(), base);
        assert_eq!(restored.recovery_bytes().unwrap(), bytes);
        assert!(!restored.can_undo());
        restored.rack = None;
        restored.finish_draft();
        assert_eq!(restored.recovery_bytes().unwrap(), base);
    }
}

#[test]
fn text_performance_base_keeps_original_layers_and_never_reopens_the_text_editor() {
    let folder = Folder::new();
    let mut book = folder.book(ARCHIVE, "autoplay");
    book.open_text().unwrap();
    let text = book.text.as_mut().unwrap();
    text.pad.select_all();
    text.pad.replace("[tu] i o").unwrap();
    text.edited();
    let part = text.check().unwrap();
    book.apply_text(&part).unwrap();
    let base = book.recovery_bytes().unwrap();
    assert!(writing::open(&base).unwrap().unwrap().active.is_some());
    book.begin();
    book.adjust(0x56);
    let bytes = book.recovery_bytes().unwrap();
    let mut restored = restore(&folder.0.join("Текст.pianino"), &bytes);
    assert!(restored.text.is_none() && restored.backup.is_some());
    assert_eq!(restored.original_book().root().bytes(), ARCHIVE);
    assert_eq!(restored.recovery_bytes().unwrap(), bytes);
    assert_one_undo(&mut restored, 13, &base);
}

#[test]
fn saves_preserve_pending_bytes_then_cancel_can_save_the_base_with_same_origin() {
    let folder = Folder::new();
    let mut book = folder.book(MIDI, "mid");
    book.save().unwrap();
    let base = fs::read(&book.path).unwrap();
    book.begin();
    book.adjust(0x44);
    let bytes = book.recovery_bytes().unwrap();
    book.save().unwrap();
    assert_eq!(fs::read(&book.path).unwrap(), bytes);
    let mut reopened = Book::read(&book.path, &bytes).unwrap();
    reopened.save().unwrap();
    assert_eq!(fs::read(&book.path).unwrap(), bytes);
    reopened.finish_draft();
    reopened.save().unwrap();
    assert_eq!(fs::read(&book.path).unwrap(), base);
    assert!(book.save().is_err());
    assert_eq!(fs::read(&book.path).unwrap(), base);
}

#[test]
fn strict_preview_and_publication_refuse_corrupt_or_mixed_state_before_any_write() {
    let folder = Folder::new();
    let mut book = folder.book(MIDI, "mid");
    book.begin();
    book.adjust(0x44);
    let bytes = book.recovery_bytes().unwrap();
    let preview = Preview::read(&bytes).unwrap().unwrap();
    assert_eq!(preview.pending, Some(PendingKind::Note));
    assert!(preview.summary().contains("Неприменённая"));
    assert!(preview.text.chars().count() <= crate::recovery::preview::MAX_CHARS);
    let mut damaged = bytes.clone();
    damaged[60] ^= 1;
    let last = damaged.len() - 32;
    let digest = project_file::sha256(&damaged[..last]);
    damaged[last..].copy_from_slice(&digest);
    let destination = folder.0.join("Отказ.pianino");
    assert!(Preview::read(&damaged).is_err());
    assert!(Book::recover_copy(&destination, &damaged).is_err());
    assert!(writing::publish_recovery(&destination, &damaged).is_err());
    assert!(!destination.exists());
    fs::write(&destination, b"another working file").unwrap();
    assert!(writing::publish_recovery(&destination, &bytes).is_err());
    assert_eq!(fs::read(&destination).unwrap(), b"another working file");
    book.open_rack().unwrap();
    assert!(!book.recovery_supported());
    assert!(book.recovery_bytes().is_err());
    book.finish_draft();
    book.project
        .set(&[(
            book.id(),
            pianino_midi::Edit {
                offset: 1,
                ..Default::default()
            },
        )])
        .unwrap();
    assert!(book.recovery_bytes().is_err());
}
