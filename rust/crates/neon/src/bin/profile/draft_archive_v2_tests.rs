//! Small synthetic regression cases. These exercise real readers and editor
//! operations in process; they do not claim a native window or game run.
use super::*;
use crate::notes::writing::CatalogMode;
use pianino_midi::legacy::timing::Rules;
use pianino_neon::catalog_virtual;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

const DOCUMENT: &str = r#"{"Format":"3.2","Notes":"q;w r:s","NormalDelayMs":55,"FastDelayMs":95,
"SingleKeyHoldMs":81,"ChordInternalDelayMs":0,"MaxNotesPerBurst":5,"BurstGapMs":15,
"Delays":[{"Character":";","Milliseconds":55},{"Character":":","Milliseconds":0},{"Character":" ","Milliseconds":20}],
"Mappings":[{"From":"q","To":"w"}],"TimedNotes":[],"MidiEvents":[],"DurationMs":0,"TimingReferenceNormalMs":55}"#;
const RAW: &str = "q;w\r\nЧерновик 🎹 [";

fn quote(value: &str) -> String {
    let mut text = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => text.push_str("\\\""),
            '\\' => text.push_str("\\\\"),
            '\r' => text.push_str("\\r"),
            '\n' => text.push_str("\\n"),
            '\t' => text.push_str("\\t"),
            c if c.is_control() => write!(text, "\\u{:04x}", c as u32).unwrap(),
            c => text.push(c),
        }
    }
    text.push('"');
    text
}

fn seal(snapshot: &str) -> Vec<u8> {
    format!(
        "{{\"Snapshot\":{},\"Sha256\":\"{}\",\"Version\":1}}",
        quote(snapshot),
        hex(&sha256(snapshot.as_bytes()))
    )
    .into_bytes()
}

fn envelope(
    document: &str,
    raw: &str,
    has_raw: bool,
    markers_json: Option<&str>,
    midi: Option<&str>,
) -> Vec<u8> {
    let markers = markers_json.map_or(String::new(), |value| {
        format!(",\"CustomizedPauses\":{value}")
    });
    seal(&format!(
        "{{\"Document\":{document},\"RawNotation\":{},\"HasRawDraft\":{has_raw}{markers},\"ManualMidiBackup\":{},\"Source\":\"C:/PRIVATE-NOT-OPENED/source.mid\"}}",
        quote(raw),
        midi.unwrap_or("null")
    ))
}

fn timed() -> &'static str {
    include_str!("../../../../../fixtures/t08-tail.autoplay")
        .split_once('\n')
        .unwrap()
        .1
        .trim()
}

fn archive(primary: Vec<u8>, backup: Option<Vec<u8>>) -> Archive {
    Archive::build(Format::V2, &Origin::Previous, Some(primary), backup, None).unwrap()
}

fn field<'a>(archive: &'a Archive, name: &str) -> &'a str {
    let prefix = format!("{name}=");
    text(&archive.manifest)
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .unwrap()
}

fn rules(draft: &writing::Draft) -> &Rules {
    let writing::Dialect::LegacyTextV1(rules) = &draft.dialect else {
        panic!("legacy source must identify its own rules")
    };
    rules
}

fn manual(rules: &Rules, character: char) -> bool {
    rules
        .delays
        .iter()
        .find(|pause| pause.character == character)
        .unwrap()
        .manual
}

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        for _ in 0..128 {
            let path = std::env::temp_dir().join(format!(
                "pianino-draft-v2-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("Cannot reserve temporary draft archive: {error}"),
            }
        }
        panic!("No free temporary draft archive");
    }

    fn store(&self, archive: &Archive) {
        for (name, data) in &archive.files {
            fs::write(self.0.join(name), data).unwrap();
        }
        fs::write(self.0.join(MARKER), &archive.manifest).unwrap();
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn raw_and_closed_documents_keep_independent_manual_rules_and_exact_sources() {
    let primary = envelope(DOCUMENT, RAW, true, Some("\";\""), Some(timed()));
    let backup = envelope(DOCUMENT, "ignored raw", false, Some("\":\""), None);
    let archive = archive(primary.clone(), Some(backup.clone()));
    assert_eq!(archive.files["primary.json"], primary);
    assert_eq!(archive.files["backup.json"], backup);
    assert_eq!(field(&archive, "primary"), "converted-separate-midi");
    assert_eq!(field(&archive, "backup"), "converted");
    assert_eq!(field(&archive, "policy"), "notation-only-legacy-text-v1");
    let primary = writing::open(&archive.files["primary.pianino"])
        .unwrap()
        .unwrap();
    let backup = writing::open(&archive.files["backup.pianino"])
        .unwrap()
        .unwrap();
    assert_eq!(primary.draft.text, RAW);
    assert_eq!(backup.draft.text, "q;w r:s");
    assert!(primary.draft.resume && !backup.draft.resume);
    assert!(primary.active.is_none() && backup.active.is_none());
    assert!(primary.draft.compile().is_err());
    for (draft, marked) in [(&primary.draft, ';'), (&backup.draft, ':')] {
        let rules = rules(draft);
        assert_eq!(
            (rules.normal_ms, rules.fast_ms, rules.hold_ms),
            (55, 95, 81)
        );
        assert_eq!(rules.mappings, [('q', 'w')]);
        assert_eq!(
            rules
                .delays
                .iter()
                .map(|p| (p.character, p.milliseconds, p.manual))
                .collect::<Vec<_>>(),
            [
                (' ', 20, false),
                (':', 0, marked == ':'),
                (';', 55, marked == ';')
            ]
        );
    }
    let expected = format!("Version: 3.2\n{DOCUMENT}\n");
    let mut restored = Book::read(
        Path::new("closed.pianino"),
        &archive.files["backup.pianino"],
    )
    .unwrap();
    assert!(restored.text.is_none());
    assert_eq!(restored.project.bytes(), expected.as_bytes());
    restored.open_text().unwrap();
    assert_eq!(
        restored.text.as_ref().unwrap().snapshot(false),
        backup.draft
    );
    assert!(!restored.text.as_ref().unwrap().pad.can_undo());
    assert!(!restored.text.as_ref().unwrap().playing);
    let midi = Book::read(
        Path::new("midi.pianino"),
        &archive.files["primary-midi.pianino"],
    )
    .unwrap();
    assert_eq!(
        midi.project.bytes(),
        format!("Version: 3.2\n{}\n", timed()).as_bytes()
    );
    assert!(
        writing::open(&archive.files["primary-midi.pianino"])
            .unwrap()
            .is_none()
    );
    assert!(
        !text(&archive.manifest)
            .unwrap()
            .contains("PRIVATE-NOT-OPENED")
    );
    assert!(!text(&archive.manifest).unwrap().contains("Черновик"));
}

#[test]
fn optional_and_duplicate_markers_are_deterministic_without_global_inheritance() {
    for markers in [None, Some("null"), Some("\"\"")] {
        let archive = archive(envelope(DOCUMENT, RAW, true, markers, None), None);
        let decoded = writing::open(&archive.files["primary.pianino"])
            .unwrap()
            .unwrap();
        assert!(rules(&decoded.draft).delays.iter().all(|p| !p.manual));
        assert_eq!(field(&archive, "primary.markers"), "absent");
        assert_eq!(field(&archive, "primary.manual-count"), "0");
    }
    let single = archive(envelope(DOCUMENT, RAW, true, Some("\";\""), None), None);
    let duplicate = archive(envelope(DOCUMENT, RAW, true, Some("\";;;\""), None), None);
    assert_eq!(
        single.files["primary.pianino"],
        duplicate.files["primary.pianino"]
    );
    assert_ne!(
        single.files["primary.json"],
        duplicate.files["primary.json"]
    );
    assert_eq!(field(&duplicate, "primary.manual-count"), "1");
    let rebuilt = archive(duplicate.files["primary.json"].clone(), None);
    assert_eq!(rebuilt.manifest, duplicate.manifest);
    assert_eq!(rebuilt.files, duplicate.files);
}

#[test]
fn marker_review_never_drops_manual_intent_or_creates_missing_pauses() {
    for (markers, status, unmatched) in [
        (";?".to_owned(), "unmatched", "1"),
        ("q".to_owned(), "unmatched", "1"),
        ("🦀".to_owned(), "unsupported", "0"),
        (";".repeat(65_537), "too-long", "0"),
    ] {
        let primary = envelope(DOCUMENT, RAW, true, Some(&quote(&markers)), None);
        let archive = archive(primary.clone(), None);
        assert_eq!(field(&archive, "primary"), "review-markers");
        assert_eq!(field(&archive, "primary.editor"), "none");
        assert_eq!(field(&archive, "primary.markers"), status);
        assert_eq!(field(&archive, "primary.manual-count"), "0");
        assert_eq!(field(&archive, "primary.unmatched-count"), unmatched);
        assert_eq!(archive.files["primary.json"], primary);
        assert!(archive.files.contains_key("primary-score.pianino"));
        assert!(!archive.files.contains_key("primary.pianino"));
        assert!(!archive.files.contains_key("primary-text.pianino"));
        assert!((archive.manifest.len() as u64) < MANIFEST_LIMIT);
    }
    // The input-unit bound is inclusive, before duplicate normalization.
    let markers = quote(&";".repeat(65_536));
    let archive = archive(envelope(DOCUMENT, RAW, true, Some(&markers), None), None);
    assert_eq!(field(&archive, "primary"), "converted");
    assert_eq!(field(&archive, "primary.manual-count"), "1");
}

#[test]
fn timed_or_invalid_documents_never_infer_a_dialect_from_raw_notation() {
    for document in [timed(), "{}"] {
        let archive = archive(envelope(document, "q;w", true, Some("\";\""), None), None);
        assert_eq!(field(&archive, "primary"), "review-document");
        assert_eq!(field(&archive, "primary.editor"), "none");
        assert_eq!(field(&archive, "primary.markers"), "unavailable");
        assert!(!archive.files.contains_key("primary.pianino"));
        assert!(!archive.files.contains_key("primary-text.pianino"));
        assert_eq!(
            archive.files.contains_key("primary-score.pianino"),
            document == timed()
        );
    }
    let archive = archive(envelope(DOCUMENT, "q\0w", true, Some("\";\""), None), None);
    assert_eq!(field(&archive, "primary"), "review-document");
    assert!(archive.files.contains_key("primary-score.pianino"));
    assert!(!archive.files.contains_key("primary.pianino"));
}

#[test]
fn invalid_marker_unicode_and_changed_snapshot_remain_exact_review_envelopes() {
    let invalid = envelope(DOCUMENT, RAW, true, Some(r#""\ud800""#), None);
    let good = envelope(DOCUMENT, RAW, true, Some("\";\""), None);
    let altered = String::from_utf8(good.clone())
        .unwrap()
        .replace("q;w", "q:w")
        .into_bytes();
    let duplicate = seal(&format!(
        "{{\"Document\":{DOCUMENT},\"RawNotation\":\"q\",\"HasRawDraft\":true,\"CustomizedPauses\":\";\",\"CustomizedPauses\":\":\"}}"
    ));
    for data in [invalid, altered, duplicate] {
        let archive = archive(data.clone(), None);
        assert_eq!(field(&archive, "primary"), "review-envelope");
        assert_eq!(archive.files["primary.json"], data);
        assert_eq!(archive.files.len(), 1);
    }
}

#[test]
fn both_versions_rebuild_by_their_own_header_without_changing_v1_semantics() {
    let data = envelope(DOCUMENT, RAW, true, Some("\";\""), Some(timed()));
    let old = Archive::build(
        Format::V1,
        &Origin::Previous,
        Some(data.clone()),
        None,
        None,
    )
    .unwrap();
    let new = archive(data, None);
    assert!(old.files["primary.pianino"].starts_with(b"PNPROJ05"));
    assert!(new.files["primary.pianino"].starts_with(b"PNPROJ07"));
    assert_eq!(old.files["primary.json"], new.files["primary.json"]);
    assert_eq!(
        old.files["primary-midi.pianino"],
        new.files["primary-midi.pianino"]
    );
    assert!(matches!(
        writing::open(&old.files["primary.pianino"])
            .unwrap()
            .unwrap()
            .draft
            .dialect,
        writing::Dialect::StudioV1
    ));
    for archive in [&old, &new] {
        let temp = Temp::new();
        temp.store(archive);
        let rebuilt = load_checked(&temp.0, &hex(&sha256(&archive.manifest))).unwrap();
        assert_eq!(rebuilt.manifest, archive.manifest);
        assert_eq!(rebuilt.files, archive.files);
    }
    let temp = Temp::new();
    temp.store(&new);
    for header in [HEADER, "PIANINO-LEGACY-DRAFT-3"] {
        let altered = text(&new.manifest).unwrap().replacen(HEADER_V2, header, 1);
        fs::write(temp.0.join(MARKER), &altered).unwrap();
        assert!(load_checked(&temp.0, &hex(&sha256(altered.as_bytes()))).is_err());
    }
    // V2's marker restrictions must never alter the old converter's output.
    let data = envelope(DOCUMENT, RAW, true, Some(&quote("🦀")), None);
    let old = Archive::build(
        Format::V1,
        &Origin::Previous,
        Some(data.clone()),
        None,
        None,
    )
    .unwrap();
    assert_eq!(field(&old, "primary"), "converted");
    assert_eq!(field(&archive(data, None), "primary"), "review-markers");
}

#[test]
fn resealed_project_and_inventory_cannot_override_the_original_marker_snapshot() {
    let archive = archive(envelope(DOCUMENT, RAW, true, Some("\";\""), None), None);
    let temp = Temp::new();
    temp.store(&archive);
    let old = &archive.files["primary.pianino"];
    let envelope = writing::open(old).unwrap().unwrap();
    let mut altered = envelope.draft;
    let writing::Dialect::LegacyTextV1(rules) = &mut altered.dialect else {
        panic!()
    };
    rules
        .delays
        .iter_mut()
        .find(|p| p.character == ';')
        .unwrap()
        .manual = false;
    let new = writing::encode(envelope.source, None, &altered).unwrap();
    assert_eq!(old.len(), new.len());
    fs::write(temp.0.join("primary.pianino"), &new).unwrap();
    let forged = text(&archive.manifest)
        .unwrap()
        .replace(&hex(&sha256(old)), &hex(&sha256(&new)));
    fs::write(temp.0.join(MARKER), &forged).unwrap();
    assert!(load_checked(&temp.0, &hex(&sha256(forged.as_bytes()))).is_err());
    assert_eq!(
        fs::read(temp.0.join("primary.json")).unwrap(),
        archive.files["primary.json"]
    );
}

#[test]
fn imported_manual_pause_survives_catalog_replace_one_undo_and_saved_reopen() {
    let archive = archive(envelope(DOCUMENT, RAW, true, Some("\";\""), None), None);
    let mut book = Book::read(
        Path::new("migrated.pianino"),
        &archive.files["primary.pianino"],
    )
    .unwrap();
    let source = book.project.bytes().to_vec();
    let last_good = book.project.song().clone();
    let before = book.text.as_ref().unwrap().snapshot(true);
    assert!(book.text.as_ref().unwrap().error.is_some());
    assert!(!book.text.as_ref().unwrap().pad.can_undo());
    let cancel = AtomicBool::new(false);
    let converted = catalog_virtual::convert("a|b| c ||d", None, None, Some(120), &cancel).unwrap();
    let digest = sha256(b"synthetic-source-bound-catalog-material");
    let proposal = book
        .capture_catalog_transfer()
        .unwrap()
        .preview(digest, &converted, CatalogMode::Replace, &cancel)
        .unwrap();
    assert!(manual(proposal.rules(), ';'));
    assert_eq!(
        proposal
            .rules()
            .delays
            .iter()
            .find(|p| p.character == ';')
            .unwrap()
            .milliseconds,
        55
    );
    assert!(!manual(proposal.rules(), ':'));
    assert_eq!(
        proposal
            .rules()
            .delays
            .iter()
            .find(|p| p.character == ':')
            .unwrap()
            .milliseconds,
        875
    );
    assert_eq!(book.text.as_ref().unwrap().snapshot(true), before);
    assert!(book.apply_catalog_transfer(proposal, digest).unwrap());
    let editor = book.text.as_mut().unwrap();
    let after = editor.snapshot(true);
    assert_eq!(after.text, converted.notation);
    assert!(editor.undo());
    assert_eq!(editor.snapshot(true), before);
    assert!(!editor.undo());
    assert!(editor.redo());
    assert_eq!(editor.snapshot(true), after);
    assert!(!editor.redo());
    assert!(!editor.playing);
    assert_eq!(book.project.bytes(), source);
    assert_eq!(book.project.song(), &last_good);
    let temp = Temp::new();
    let path = temp.0.join("saved.pianino");
    book.save_as(&path).unwrap();
    let bytes = fs::read(&path).unwrap();
    let saved = writing::open(&bytes).unwrap().unwrap();
    assert!(saved.active.is_none());
    assert_eq!(saved.draft, after);
    let reopened = Book::read(&path, &bytes).unwrap();
    assert_eq!(reopened.text.as_ref().unwrap().snapshot(true), after);
    assert_eq!(reopened.project.bytes(), source);
    assert_eq!(reopened.project.song(), &last_good);
    assert!(!reopened.text.as_ref().unwrap().playing);
}
