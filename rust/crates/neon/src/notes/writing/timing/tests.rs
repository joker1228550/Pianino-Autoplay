use super::*;
use pianino_midi::{legacy::timing::Direction, project_file::writing};
use std::{fs, path::Path};

const SOURCE: &[u8] = br#"Version: 3.2
{"Format":"3.2", "Notes":"q;{we}:r", "NormalDelayMs":55, "FastDelayMs":15,
 "SingleKeyHoldMs":43, "ChordInternalDelayMs":0, "MaxNotesPerBurst":5,
 "BurstGapMs":15, "TimedNotes":[], "MidiEvents":[], "DurationMs":0,
 "TimingReferenceNormalMs":55, "Delays":[
 {"Character":";","Milliseconds":55},
 {"Character":":","Milliseconds":0}],
 "Mappings":[{"From":"q","To":"w"}]}
"#;

fn book() -> Book {
    Book::read(Path::new("old.autoplay"), SOURCE).unwrap()
}
fn edit() -> Editor {
    let mut book = book();
    book.open_legacy_text().unwrap();
    book.text.take().unwrap()
}
fn directory(name: &str) -> std::path::PathBuf {
    // A previous interrupted run can retain its evidence while a new process
    // namespace reuses the same PID. Reserve a fresh owned directory instead
    // of deleting the old fixture or silently sharing it with another run.
    for attempt in 0..128 {
        let path = std::env::temp_dir().join(format!(
            "pianino-legacy-editor-{}-{name}-{attempt}",
            std::process::id()
        ));
        match fs::create_dir(&path) {
            Ok(()) => return path,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("Cannot reserve timing fixture: {error}"),
        }
    }
    panic!("No free timing fixture directory");
}

#[test]
fn text_and_timing_share_one_chronological_history_and_view_changes_are_not_edits() {
    let mut e = edit();
    let original = e.snapshot(true);
    let initial = e.semantic_revision();
    e.pad.layout(4, 2);
    e.pad.select(2, 2);
    assert_eq!(e.semantic_revision(), initial);
    assert!(e.saved);

    let mut slower = e.legacy_rules().unwrap().clone();
    slower.nudge(Direction::Slower, true).unwrap();
    e.apply_legacy_rules(initial, slower.clone()).unwrap();
    assert!(!e.saved);
    let after_rules = e.semantic_revision();
    e.pad.replace("t").unwrap();
    e.edited();
    let text = e.pad.text().to_owned();
    let mut custom = slower.clone();
    custom.set_pause('!', 27).unwrap();
    e.apply_legacy_rules(e.semantic_revision(), custom.clone())
        .unwrap();
    assert_ne!(e.semantic_revision(), after_rules);

    assert!(e.undo());
    assert_eq!(e.legacy_rules(), Some(&slower));
    assert_eq!(e.pad.text(), text);
    assert!(e.undo());
    assert_eq!(e.pad.text(), original.text);
    assert_eq!(e.legacy_rules(), Some(&slower));
    assert!(e.undo());
    assert_eq!(e.pad.dialect(), &original.dialect);
    assert!(e.saved);
    assert_eq!((e.pad.anchor(), e.pad.caret()), (2, 2));
    assert!(!e.undo());
    assert!(e.redo() && e.redo() && e.redo());
    assert_eq!(e.legacy_rules(), Some(&custom));
    assert_eq!(e.pad.text(), text);
    assert!(!e.saved && !e.redo());
    assert!(e.undo());
    e.pad.replace("y").unwrap();
    e.edited();
    assert!(!e.redo());
}

#[test]
fn manual_only_change_is_dirty_and_stale_candidates_cannot_rebind_after_undo_or_reopen() {
    let mut e = edit();
    let before = e.snapshot(true);
    let captured = e.semantic_revision();
    let mut same_time = e.legacy_rules().unwrap().clone();
    same_time.set_pause(':', 0).unwrap();
    assert!(e.can_apply_legacy_rules(captured, &same_time).is_ok());
    assert!(e.apply_legacy_rules(captured, same_time.clone()).unwrap());
    assert!(!e.saved);
    assert_eq!(e.pad.text(), before.text);
    assert_eq!(
        e.compile().unwrap().song(),
        before.compile().unwrap().song()
    );
    assert_ne!(e.snapshot(true), before);
    assert!(e.undo());
    assert!(e.saved);
    // Returning to identical content does not resurrect a captured panel.
    assert!(e.apply_legacy_rules(captured, same_time.clone()).is_err());
    let other = edit();
    assert!(
        e.apply_legacy_rules(other.semantic_revision(), same_time)
            .is_err()
    );
    let now = e.semantic_revision();
    let mut invalid = e.legacy_rules().unwrap().clone();
    invalid.normal_ms = 0;
    assert!(e.apply_legacy_rules(now, invalid).is_err());
    assert_eq!(e.semantic_revision(), now);
    assert_eq!(e.snapshot(true).dialect, before.dialect);
    assert!(e.redo());
    let now = e.semantic_revision();
    assert!(
        !e.apply_legacy_rules(now, e.legacy_rules().unwrap().clone())
            .unwrap()
    );
    assert_eq!(e.semantic_revision(), now);
}

#[test]
fn timing_and_undo_preserve_a_scrolled_view_without_revealing_the_caret() {
    let mut e = edit();
    e.pad.layout(2, 1);
    let end = e.pad.text().len();
    e.pad.select(end, end);
    e.pad.scroll(-100);
    e.restored_top = None;
    let before = e.snapshot(true);
    assert_eq!(before.top, 0);
    let mut rules = e.legacy_rules().unwrap().clone();
    rules.nudge(Direction::Slower, true).unwrap();
    e.apply_legacy_rules(e.semantic_revision(), rules).unwrap();
    let after = e.snapshot(true);
    assert_eq!(
        (after.anchor, after.caret, after.top),
        (before.anchor, before.caret, before.top)
    );
    assert!(e.undo());
    assert_eq!(e.snapshot(true), before);
    assert!(e.redo());
    assert_eq!(e.snapshot(true), after);
}

#[test]
fn explicit_dialect_keeps_source_semantics_and_rejects_timed_or_existing_studio_draft() {
    let mut legacy = book();
    assert!(legacy.can_open_legacy_text());
    let old_song = legacy.project.song().clone();
    legacy.open_legacy_text().unwrap();
    let e = legacy.text.as_ref().unwrap();
    assert!(e.is_legacy());
    let r = e.legacy_rules().unwrap();
    assert_eq!((r.normal_ms, r.fast_ms, r.hold_ms), (55, 15, 43));
    assert_eq!(r.mappings, [('q', 'w')]);
    let compiled = e.compile().unwrap();
    // The text compiler makes the source's implicit 120 BPM explicit in SMF.
    // That one Tempo event precedes all notes in the new stream; its musical
    // clock and every other note field must still match the source exactly.
    let mut expected = old_song.clone();
    for note in &mut expected.notes {
        note.attack_event_order += 1;
        note.release_event_order += 1;
    }
    assert!(
        compiled
            .bytes()
            .windows(7)
            .any(|b| b == b"\0\xff\x51\x03\x07\xa1\x20")
    );
    assert_eq!(compiled.song(), &expected);
    assert_eq!(legacy.original_book().root().bytes(), SOURCE);
    assert!(!legacy.can_open_legacy_text());

    let mut studio = Editor::blank();
    studio.pad.replace("q; silent\nw").unwrap();
    studio.edited();
    assert!(!studio.is_legacy());
    assert_eq!(studio.compile().unwrap().song().notes.len(), 2);
    let mut timed = Book::read(
        Path::new("timed.autoplay"),
        include_bytes!("../../../../../../fixtures/t05-streams.autoplay"),
    )
    .unwrap();
    assert!(!timed.can_open_legacy_text());
    assert!(timed.open_legacy_text().is_err());
    assert!(timed.text.is_none());
    let mut legacy = book();
    legacy.script = Some(studio.snapshot(false));
    assert!(!legacy.can_open_legacy_text());
    assert!(legacy.open_legacy_text().is_err());
    assert_eq!(legacy.script.unwrap().text, "q; silent\nw");
}

#[test]
fn save_reopen_and_recovery_keep_rules_broken_draft_last_good_and_exact_original() {
    let dir = directory("roundtrip");
    let source = dir.join("original.autoplay");
    let saved = dir.join("original.pianino");
    let copy = dir.join("restored.pianino");
    fs::write(&source, SOURCE).unwrap();
    let mut b = Book::read(&source, SOURCE).unwrap();
    b.open_legacy_text().unwrap();
    let e = b.text.as_mut().unwrap();
    let mut rules = e.legacy_rules().unwrap().clone();
    rules.nudge(Direction::Slower, true).unwrap();
    rules.set_pause(' ', 33).unwrap();
    e.apply_legacy_rules(e.semantic_revision(), rules.clone())
        .unwrap();
    let good = e.check().unwrap();
    b.apply_text(&good).unwrap();
    b.save().unwrap();
    assert!(fs::read(&saved).unwrap().starts_with(b"PNPROJ07"));
    b.open_text().unwrap();
    let e = b.text.as_mut().unwrap();
    e.pad.select_all();
    e.pad.replace("[q").unwrap();
    e.edited();
    assert!(e.check().is_none());
    rules.set_pause(':', 0).unwrap();
    e.apply_legacy_rules(e.semantic_revision(), rules.clone())
        .unwrap();
    let expected = e.snapshot(true);
    b.save().unwrap();
    assert!(!b.dirty());
    let disk = fs::read(&saved).unwrap();
    let mut reopened = Book::read(&saved, &disk).unwrap();
    assert_eq!(reopened.project.song(), good.song());
    assert_eq!(reopened.original_book().root().bytes(), SOURCE);
    let e = reopened.text.as_ref().unwrap();
    assert!(e.error.is_some() && e.saved);
    assert_eq!(e.snapshot(true), expected);
    assert_eq!(e.legacy_rules(), Some(&rules));
    assert!(!e.pad.can_undo());
    let recovery = reopened.recovery_bytes().unwrap();
    let shown = crate::recovery::preview::Preview::read(&recovery)
        .unwrap()
        .unwrap();
    assert_eq!(shown.legacy_pauses, Some(3));
    assert!(shown.summary().contains("старая запись"));
    let super::super::Input::Score(restored) = Book::recover_copy(&copy, &recovery).unwrap() else {
        panic!("source-backed legacy draft");
    };
    assert_eq!(restored.recovery_bytes().unwrap(), recovery);
    assert_eq!(restored.project.song(), good.song());
    writing::publish_recovery(&copy, &recovery).unwrap();
    let e = reopened.text.as_mut().unwrap();
    let mut changed = rules.clone();
    changed.normal_ms += 1;
    e.apply_legacy_rules(e.semantic_revision(), changed)
        .unwrap();
    fs::write(&saved, b"external change").unwrap();
    assert!(reopened.save().is_err());
    assert!(reopened.dirty());
    assert_eq!(
        reopened.text.as_ref().unwrap().baseline_dialect,
        expected.dialect
    );
    assert_eq!(fs::read(&source).unwrap(), SOURCE);
    assert_eq!(fs::read(&copy).unwrap(), recovery);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn legacy_rules_are_preserved_when_a_loose_draft_promotes_to_a_new_score() {
    let dir = directory("loose");
    let path = dir.join("new.pianino");
    let mut e = edit();
    e.origin = super::super::composition::Origin::New;
    e.pad.select_all();
    e.pad.replace("[q").unwrap();
    e.edited();
    e.save_draft(&path).unwrap();
    assert!(fs::read(&path).unwrap().starts_with(b"PNPROJ08"));
    let super::super::Input::Draft(mut e) =
        super::super::Input::read(&path, &fs::read(&path).unwrap()).unwrap()
    else {
        panic!("independent legacy draft");
    };
    assert!(e.error.is_some() && e.is_legacy());
    e.pad.select(2, 2);
    e.pad.replace("]").unwrap();
    e.edited();
    let good = e.check().unwrap();
    let created = e.create_score(&path, &good).unwrap();
    assert_eq!(created.project.song(), good.song());
    assert!(fs::read(&path).unwrap().starts_with(b"PNPROJ07"));
    let saved = Book::read(&path, &fs::read(&path).unwrap()).unwrap();
    assert!(saved.can_open_legacy_text());
    assert_eq!(saved.script.unwrap().dialect, e.snapshot(false).dialect);
    fs::remove_dir_all(dir).unwrap();
}
