use super::*;
use crate::notes::Book;
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, atomic::AtomicU64},
};

const ONE: &[u8] =
    include_bytes!("../catalog_virtual_fetch/fixtures/virtual-piano-fixture-vp-one.html");
const TWO: &[u8] =
    include_bytes!("../catalog_virtual_fetch/fixtures/virtual-piano-fixture-vp-two.html");
const URL: &str = "https://virtualpiano.net/music-sheet/fixture-vp-one/";

fn material(bytes: &[u8], url: &str) -> Material {
    let first = bytes == ONE;
    Material {
        requested_url: url.into(),
        url: url.into(),
        title: Some(
            if first {
                "Synthetic VP One & Test"
            } else {
                "Synthetic VP Two"
            }
            .into(),
        ),
        artist: first.then(|| "Fixture Author".into()),
        difficulty: Some(if first { "Intermediate" } else { "Easy" }.into()),
        recommended_time_ms: first.then_some(12_000),
        sheet_tempo: Some(120),
        raw_notation: if first {
            "[asdf] abc |  d\nyou for"
        } else {
            "[a s d] !@# | e"
        }
        .into(),
        bytes: Arc::from(bytes),
    }
}
fn ready(source: &Material) -> Prepared {
    crate::catalog_project::prepare_virtual_piano(source, &AtomicBool::new(false)).unwrap()
}

#[test]
fn virtual_sheet_reopens_as_keyboard_notation_with_exact_html_and_no_midi_stream() {
    let source = material(ONE, URL);
    let prepared = ready(&source);
    let (loaded, layers, active) = project_file::decode_layers(&prepared.snapshot).unwrap();
    assert_eq!(loaded.name, "virtual-piano-fixture-vp-one.autoplay");
    assert_eq!(active, 0);
    assert!(layers.iter().all(Option::is_none));
    let sheet = loaded.project.sheet().unwrap();
    assert_eq!(sheet.notes.len(), 14);
    assert_eq!(sheet.duration_ms, 11994.);
    assert!(sheet.events.is_empty());
    assert!(sheet.workspace.is_none());
    assert!(
        sheet
            .notes
            .iter()
            .all(|n| n.duration_ms == 25. && n.velocity == 100)
    );
    assert_eq!(prepared.native_notes, 14);
    assert_eq!(prepared.keyboard_notes, 14);
    assert_eq!(
        sheet.notes[..4]
            .iter()
            .map(|n| n.start_ms)
            .collect::<Vec<_>>(),
        [0.; 4]
    );
    let source_copy = original(&loaded.project).unwrap().unwrap();
    assert_eq!(source_copy.provider, SourceId::VirtualPiano);
    assert_eq!(source_copy.url, URL);
    assert_eq!(source_copy.bytes.as_ref(), ONE);
    assert_eq!(source_copy.sha256, project_file::sha256(ONE));
    assert_eq!(prepared.snapshot, ready(&source).snapshot);
    let text = std::str::from_utf8(loaded.project.bytes()).unwrap();
    assert!(text.contains("\"Timing\":\"estimated\""));
    assert!(text.contains("\"TimedNotes\":[],\"MidiEvents\":[]"));
    assert!(
        prepared
            .warnings
            .iter()
            .any(|w| w.contains("приблизительн"))
    );
}

#[test]
fn page_tempo_compiles_fast_groups_and_custom_pauses_through_legacy_reader() {
    let source = material(TWO, "https://virtualpiano.net/music-sheet/fixture-vp-two/");
    let prepared = ready(&source);
    let sheet = prepared.project.sheet().unwrap();
    assert_eq!(sheet.notes.len(), 7);
    assert_eq!(sheet.duration_ms, 3500.);
    assert_eq!(
        sheet.notes.iter().map(|n| n.character).collect::<String>(),
        "asd!\"#e"
    );
    // 120 TEMPO => 500/250 ms; [a s d] and !@# are fast runs.
    assert_eq!(
        sheet.notes[..3]
            .iter()
            .map(|n| n.start_ms)
            .collect::<Vec<_>>(),
        [0., 250., 500.]
    );
    let text = std::str::from_utf8(prepared.project.bytes()).unwrap();
    assert!(text.contains("\"NormalDelayMs\":500,\"FastDelayMs\":250"));
    assert!(text.contains("{\"Character\":\";\",\"Milliseconds\":375}"));
    assert!(text.contains("{\"Character\":\":\",\"Milliseconds\":875}"));
    assert!(text.contains("{\"Character\":\",\",\"Milliseconds\":1500}"));
    assert!(sheet.events.is_empty());
}

#[test]
fn missing_timing_is_explicit_and_cancelled_or_invalid_source_never_prepares() {
    let mut source = material(TWO, URL);
    source.difficulty = None;
    source.sheet_tempo = None;
    let prepared = ready(&source);
    assert!(prepared.warnings.iter().any(|w| w.contains("200/100")));
    assert!(prepare(&source, &AtomicBool::new(true)).is_err());
    source.raw_notation = "[a[b]]".into();
    assert!(prepare(&source, &AtomicBool::new(false)).is_err());
    source.raw_notation = "a b".into();
    source.url = "https://other.example/music-sheet/fixture/".into();
    assert!(prepare(&source, &AtomicBool::new(false)).is_err());
}

#[test]
fn virtual_attachment_cannot_be_relabeled_as_online_sequencer_or_replaced() {
    let prepared = ready(&material(ONE, URL));
    let text = std::str::from_utf8(prepared.project.bytes()).unwrap();
    for changed in [
        text.replace(
            "\"Provider\":\"virtual-piano\"",
            "\"Provider\":\"online-sequencer\"",
        ),
        text.replace("\"Data\":\"", "\"Data\":\"!"),
        text.replace("\"Version\":1,\"Provider\"", "\"Version\":2,\"Provider\""),
    ] {
        let score = Project::open(changed.as_bytes()).unwrap();
        assert!(original(&score).is_err());
        assert_eq!(
            score.sheet().unwrap().notes,
            prepared.project.sheet().unwrap().notes
        );
    }
}

struct Temporary(PathBuf);
impl Temporary {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "pianino-vp-source-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn reopened_studio_exports_original_html_without_overwriting_or_mutating_project() {
    let folder = Temporary::new();
    let prepared = ready(&material(TWO, URL));
    let path = folder.0.join("imported.pianino");
    fs::write(&path, &prepared.snapshot).unwrap();
    let mut book = Book::read(&path, &prepared.snapshot).unwrap();
    let before = book.project.bytes().to_vec();
    book.export().unwrap();
    assert_eq!(
        fs::read(folder.0.join("imported.original.html")).unwrap(),
        TWO
    );
    assert!(!folder.0.join("imported.original.sequence").exists());
    assert!(book.export().is_err());
    assert_eq!(book.project.bytes(), before);
    assert!(!book.dirty());
    assert_eq!(fs::read(path).unwrap(), prepared.snapshot);
}
