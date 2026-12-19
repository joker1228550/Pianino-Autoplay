use super::*;
use crate::notes::writing::{Editor, Input};
use pianino_midi::legacy::timing::{Direction, Pause};
use pianino_neon::catalog_virtual;
use std::{fs, path::Path};

const DIGEST: [u8; 32] = [17; 32];
const SOURCE: &[u8] = br#"Version: 3.2
{"Format":"3.2", "Notes":"q;w,r:s", "NormalDelayMs":55, "FastDelayMs":95,
 "SingleKeyHoldMs":25, "ChordInternalDelayMs":0, "MaxNotesPerBurst":5,
 "BurstGapMs":15, "TimedNotes":[], "MidiEvents":[], "DurationMs":0,
 "TimingReferenceNormalMs":55, "Delays":[
 {"Character":" ","Milliseconds":20},
 {"Character":",","Milliseconds":100},
 {"Character":":","Milliseconds":0},
 {"Character":";","Milliseconds":55},
 {"Character":"@","Milliseconds":77}],
 "Mappings":[{"From":"q","To":"w"}]}
"#;

fn book() -> Book {
    let mut book = Book::read(Path::new("transfer.autoplay"), SOURCE).unwrap();
    book.open_legacy_text().unwrap();
    book
}

fn reviewed() -> Book {
    let mut book = book();
    let e = book.text.as_mut().unwrap();
    let mut rules = e.legacy_rules().unwrap().clone();
    rules.set_pause(';', 55).unwrap();
    assert!(rules.remove_pause(','));
    e.apply_legacy_rules(e.semantic_revision(), rules).unwrap();
    book
}

fn card(tempo: Option<u32>) -> Converted {
    catalog_virtual::convert("a|b| c ||d", None, None, tempo, &AtomicBool::new(false)).unwrap()
}

fn preview(book: &Book, converted: &Converted, mode: CatalogMode) -> CatalogTransfer {
    book.capture_catalog_transfer()
        .unwrap()
        .preview(DIGEST, converted, mode, &AtomicBool::new(false))
        .unwrap()
}

fn pause(rules: &Rules, character: char) -> Option<Pause> {
    rules
        .delays
        .iter()
        .find(|p| p.character == character)
        .cloned()
}

fn directory() -> std::path::PathBuf {
    for attempt in 0..128 {
        let path = std::env::temp_dir().join(format!(
            "pianino-catalog-transfer-{}-{attempt}",
            std::process::id()
        ));
        match fs::create_dir(&path) {
            Ok(()) => return path,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("Cannot reserve transfer fixture: {error}"),
        }
    }
    panic!("No free transfer fixture directory");
}

#[test]
fn manual_and_automatic_recommendations_form_one_chronological_text_rules_undo() {
    let mut b = reviewed();
    let active = b.project.song().clone();
    let active_bytes = b.project.bytes().to_vec();
    let baseline = b.text.as_ref().unwrap().snapshot(true);
    let converted = card(Some(120));
    assert_eq!(converted.notation, "a;b:c,d\n");
    let proposal = preview(&b, &converted, CatalogMode::Replace);
    assert_eq!(proposal.mode(), CatalogMode::Replace);
    assert_eq!(proposal.source_digest(), DIGEST);
    assert!(proposal.has_previous());
    assert_eq!(
        proposal.before_rules(),
        b.text.as_ref().unwrap().legacy_rules().unwrap()
    );
    let rules = proposal.rules().clone();
    assert_eq!(
        (rules.normal_ms, rules.fast_ms, rules.hold_ms),
        (500, 250, 25)
    );
    assert_eq!(rules.mappings, [('q', 'w')]);
    for (character, milliseconds, manual) in [
        (';', 55, true),
        (':', 875, false),
        (',', 1500, false),
        (' ', 20, false),
        ('@', 77, false),
    ] {
        assert_eq!(
            pause(&rules, character),
            Some(Pause {
                character,
                milliseconds,
                manual
            })
        );
    }
    // Preparing or abandoning a detached preview changes no editor/source state.
    drop(proposal.clone());
    assert_eq!(b.text.as_ref().unwrap().snapshot(true), baseline);
    assert!(b.can_apply_catalog_transfer(&proposal, DIGEST).is_ok());
    assert!(b.apply_catalog_transfer(proposal, DIGEST).unwrap());
    assert_eq!(b.project.song(), &active);
    assert_eq!(b.project.bytes(), active_bytes);
    assert_eq!(b.original_book().root().bytes(), SOURCE);
    let e = b.text.as_mut().unwrap();
    let transferred = e.snapshot(true);
    assert_eq!(e.pad.text(), converted.notation);
    assert_eq!(e.legacy_rules(), Some(&rules));
    e.pad.replace("q").unwrap();
    e.edited();
    let typed = e.snapshot(true);
    let mut nudged = rules.clone();
    nudged.nudge(Direction::Slower, true).unwrap();
    e.apply_legacy_rules(e.semantic_revision(), nudged).unwrap();
    let final_draft = e.snapshot(true);
    assert!(e.undo());
    assert_eq!(e.snapshot(true), typed);
    assert!(e.undo());
    assert_eq!(e.snapshot(true), transferred);
    assert!(e.undo());
    assert_eq!(e.snapshot(true), baseline);
    assert!(e.redo());
    assert_eq!(e.snapshot(true), transferred);
    assert!(e.redo() && e.redo());
    assert_eq!(e.snapshot(true), final_draft);
    assert!(!e.redo());
}

#[test]
fn append_preserves_rules_when_active_music_exists_even_if_raw_draft_is_empty() {
    for clear_draft in [false, true] {
        let mut b = reviewed();
        // Replace has already restored the deleted comma recommendation.
        let replaced = preview(&b, &card(Some(120)), CatalogMode::Replace);
        b.apply_catalog_transfer(replaced, DIGEST).unwrap();
        if clear_draft {
            let e = b.text.as_mut().unwrap();
            e.pad.select_all();
            e.pad.replace("").unwrap();
            e.edited();
        }
        let before = b.text.as_ref().unwrap().snapshot(true);
        let rules = b.text.as_ref().unwrap().legacy_rules().unwrap().clone();
        let converted = card(Some(240));
        let proposal = preview(&b, &converted, CatalogMode::Append);
        assert!(proposal.has_previous());
        assert_eq!(proposal.rules(), &rules);
        assert_eq!(
            proposal.text(),
            format!("{}{}", before.text, converted.notation)
        );
        assert!(b.apply_catalog_transfer(proposal, DIGEST).unwrap());
        let e = b.text.as_mut().unwrap();
        assert_eq!(e.legacy_rules(), Some(&rules));
        assert!(e.undo());
        assert_eq!(e.snapshot(true), before);
    }
}

#[test]
fn executable_defaults_without_timing_metadata_never_recreate_or_change_rules() {
    let mut b = reviewed();
    let rules = b.text.as_ref().unwrap().legacy_rules().unwrap().clone();
    let converted =
        catalog_virtual::convert("a|b| c", None, None, None, &AtomicBool::new(false)).unwrap();
    assert!(!converted.speed_suggestion_applied);
    assert_eq!((converted.normal_ms, converted.fast_ms), (200, 100));
    let proposal = preview(&b, &converted, CatalogMode::Replace);
    assert_eq!(proposal.rules(), &rules);
    assert_eq!(pause(proposal.rules(), ','), None);
    assert!(b.apply_catalog_transfer(proposal, DIGEST).unwrap());
    assert_eq!(b.text.as_ref().unwrap().legacy_rules(), Some(&rules));
    // Repeating exactly the same import adds no undo, dirty transition or revision.
    let e = b.text.as_mut().unwrap();
    e.status = "retained".into();
    let revision = e.semantic_revision();
    let expected = e.snapshot(true);
    let proposal = preview(&b, &converted, CatalogMode::Replace);
    assert!(!b.apply_catalog_transfer(proposal, DIGEST).unwrap());
    let e = b.text.as_ref().unwrap();
    assert_eq!(e.snapshot(true), expected);
    assert_eq!(e.semantic_revision(), revision);
    assert_eq!(e.status, "retained");
}

#[test]
fn rules_only_change_and_undo_invalidate_captured_transfer_even_at_identical_values() {
    let mut b = reviewed();
    let proposal = preview(&b, &card(Some(120)), CatalogMode::Replace);
    let original = b.text.as_ref().unwrap().snapshot(true);
    let e = b.text.as_mut().unwrap();
    let mut rules = e.legacy_rules().unwrap().clone();
    rules.set_pause(':', 0).unwrap(); // Manual bit only; same executable timing.
    e.apply_legacy_rules(e.semantic_revision(), rules).unwrap();
    let edited = b.text.as_ref().unwrap().snapshot(true);
    assert!(b.apply_catalog_transfer(proposal.clone(), DIGEST).is_err());
    assert_eq!(b.text.as_ref().unwrap().snapshot(true), edited);
    assert!(b.text.as_mut().unwrap().undo());
    assert_eq!(b.text.as_ref().unwrap().snapshot(true), original);
    assert!(b.can_apply_catalog_transfer(&proposal, DIGEST).is_err());
    assert!(b.apply_catalog_transfer(proposal, DIGEST).is_err());
    assert_eq!(b.text.as_ref().unwrap().snapshot(true), original);
}

#[test]
fn changed_material_source_or_editor_identity_cannot_receive_a_valid_candidate() {
    let mut b = reviewed();
    let proposal = preview(&b, &card(Some(120)), CatalogMode::Replace);
    let before = b.text.as_ref().unwrap().snapshot(true);
    assert!(b.can_apply_catalog_transfer(&proposal, [18; 32]).is_err());
    assert!(
        b.apply_catalog_transfer(proposal.clone(), [18; 32])
            .is_err()
    );
    assert_eq!(b.text.as_ref().unwrap().snapshot(true), before);
    // An active source can change independently of the draft's raw/rules revision.
    let other = Book::read(Path::new("other.autoplay"), SOURCE).unwrap();
    let old_project = std::mem::replace(&mut b.project, other.project);
    assert!(b.apply_catalog_transfer(proposal.clone(), DIGEST).is_err());
    b.project = old_project;
    assert!(b.can_apply_catalog_transfer(&proposal, DIGEST).is_ok());
    b.text = Some(Editor::new(before.clone(), true));
    assert!(b.apply_catalog_transfer(proposal, DIGEST).is_err());
    assert_eq!(b.text.as_ref().unwrap().snapshot(true), before);
}

#[test]
fn cancel_invalid_size_or_invalid_combined_text_preserve_draft_and_last_good() {
    let b = reviewed();
    let target = b.capture_catalog_transfer().unwrap();
    let before = b.text.as_ref().unwrap().snapshot(true);
    let active = b.project.song().clone();
    let cancelled = AtomicBool::new(true);
    assert!(
        target
            .preview(DIGEST, &card(Some(120)), CatalogMode::Replace, &cancelled)
            .is_err()
    );
    let mut invalid = card(Some(120));
    invalid.notation = "[".into();
    for mode in [CatalogMode::Replace, CatalogMode::Append] {
        assert!(
            target
                .preview(DIGEST, &invalid, mode, &AtomicBool::new(false))
                .is_err()
        );
    }
    // One byte over the bounded editor input; rejected before compile/layout.
    invalid.notation = "q".repeat(MAX_BYTES + 1);
    assert!(
        target
            .preview(
                DIGEST,
                &invalid,
                CatalogMode::Replace,
                &AtomicBool::new(false)
            )
            .is_err()
    );
    assert_eq!(b.text.as_ref().unwrap().snapshot(true), before);
    assert_eq!(b.project.song(), &active);
    assert_eq!(b.project.bytes(), SOURCE);
}

#[test]
fn replace_can_repair_a_broken_draft_and_one_undo_restores_its_exact_raw_text() {
    let mut b = reviewed();
    let e = b.text.as_mut().unwrap();
    e.pad.select_all();
    e.pad.replace("q[\r\n").unwrap();
    e.edited();
    assert!(e.check().is_none());
    let broken = e.snapshot(true);
    let target = b.capture_catalog_transfer().unwrap();
    let converted = card(Some(120));
    assert!(
        target
            .preview(
                DIGEST,
                &converted,
                CatalogMode::Append,
                &AtomicBool::new(false)
            )
            .is_err()
    );
    let proposal = target
        .preview(
            DIGEST,
            &converted,
            CatalogMode::Replace,
            &AtomicBool::new(false),
        )
        .unwrap();
    assert!(b.apply_catalog_transfer(proposal, DIGEST).unwrap());
    let e = b.text.as_mut().unwrap();
    assert!(e.error.is_none());
    assert!(e.compile().is_ok());
    assert!(e.undo());
    assert_eq!(e.snapshot(true), broken);
    assert!(e.compile().is_err());
    assert_eq!(b.project.bytes(), SOURCE);
}

#[test]
fn transfer_save_restart_and_recovery_preserve_last_good_until_explicit_text_apply() {
    let dir = directory();
    let saved = dir.join("transferred.pianino");
    let restored = dir.join("recovered.pianino");
    let mut b = book();
    let e = b.text.as_mut().unwrap();
    let mut rules = e.legacy_rules().unwrap().clone();
    rules.set_pause(';', 55).unwrap();
    e.apply_legacy_rules(e.semantic_revision(), rules).unwrap();
    let good = b.text.as_mut().unwrap().check().unwrap();
    b.apply_text(&good).unwrap();
    b.open_text().unwrap();
    let proposal = preview(&b, &card(Some(120)), CatalogMode::Replace);
    b.apply_catalog_transfer(proposal, DIGEST).unwrap();
    let expected = b.text.as_ref().unwrap().snapshot(true);
    b.save_as(&saved).unwrap();
    let bytes = fs::read(&saved).unwrap();
    assert!(bytes.starts_with(b"PNPROJ07"));
    let mut reopened = Book::read(&saved, &bytes).unwrap();
    assert_eq!(reopened.project.song(), good.song());
    assert_eq!(reopened.original_book().root().bytes(), SOURCE);
    let e = reopened.text.as_ref().unwrap();
    assert!(e.is_legacy() && e.saved && !e.playing && e.error.is_none());
    assert_eq!(e.snapshot(true), expected);
    assert!(!e.pad.can_undo());
    let recovery = reopened.recovery_bytes().unwrap();
    let Input::Score(copy) = Book::recover_copy(&restored, &recovery).unwrap() else {
        panic!("source-backed transfer");
    };
    assert_eq!(copy.project.song(), good.song());
    assert_eq!(copy.text.as_ref().unwrap().snapshot(true), expected);
    let applied = reopened.text.as_mut().unwrap().check().unwrap();
    reopened.apply_text(&applied).unwrap();
    assert_eq!(reopened.project.song(), applied.song());
    assert_ne!(reopened.project.song(), good.song());
    assert_eq!(reopened.original_book().root().bytes(), SOURCE);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn only_legacy_editor_accepts_capture_and_its_toolbar_has_a_round_trip_catalog_stop() {
    let mut b = book();
    let e = b.text.as_mut().unwrap();
    e.focused = super::super::PLAY;
    e.tab(false);
    assert_eq!(e.focused, super::super::TIMING);
    e.tab(false);
    assert_eq!(e.focused, super::super::CATALOG);
    e.tab(false);
    assert_eq!(e.focused, super::super::SAVE_AS);
    e.tab(true);
    assert_eq!(e.focused, super::super::CATALOG);
    e.tab(true);
    assert_eq!(e.focused, super::super::TIMING);
    b.text = Some(Editor::blank());
    assert!(b.capture_catalog_transfer().is_err());
    b.text = None;
    assert!(b.capture_catalog_transfer().is_err());
}
