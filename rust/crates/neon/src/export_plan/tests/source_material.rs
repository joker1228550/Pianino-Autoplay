//! Original exercises and local retained bytes; no provider requests.
use super::*;

const LEGACY: &str = "Version: 3.0\r\nDELAYS\r\n0\r\nCUSTOM NOTES\r\n0\r\nSPEEDS\r\n120\r\n60\r\nNOTES\r\n1\r\nt\r\n";
const URL: &str = "https://virtualpiano.net/music-sheet/local-one-note/";
const HTML: &[u8] = b"<!doctype html>\r\n<html><body><h1>Local one-note exercise</h1><div id=\"sheet-content\"><p>t</p></div></body></html>\r\n";

fn exact(dir: &Directory, book: &Book, kind: SourceKind, bytes: &[u8]) {
    let bank = bank();
    let before = book.recovery_bytes().unwrap();
    let path = book.document_path().to_owned();
    let saved = book.saved;
    let request = dir.request(Format::Source(kind));
    let target = request.path.clone();
    let prepared = prepare(book, &bank, request);
    assert!(!target.exists());
    assert!(prepared.limited);
    assert!(
        prepared
            .lines
            .iter()
            .any(|line| line.contains("Точные байты"))
    );
    prepared.publish(&AtomicBool::new(false)).unwrap();
    assert_eq!(fs::read(&target).unwrap(), bytes);
    assert_eq!(book.recovery_bytes().unwrap(), before);
    assert_eq!(book.document_path(), path);
    assert_eq!(book.saved, saved);
    let previous = fs::read(&target).unwrap();
    let request = dir.request(Format::Source(kind));
    assert!(
        capture(book, &bank)
            .prepare(request, &AtomicBool::new(false))
            .is_err()
    );
    assert_eq!(fs::read(target).unwrap(), previous);
}

fn virtual_book(dir: &Directory, bytes: &[u8]) -> Book {
    let material = pianino_neon::catalog_virtual::Material {
        requested_url: URL.into(),
        url: URL.into(),
        title: Some("Local one-note exercise".into()),
        artist: None,
        difficulty: None,
        recommended_time_ms: None,
        sheet_tempo: Some(120),
        raw_notation: "t".into(),
        bytes: Arc::from(bytes),
    };
    let ready =
        crate::catalog_project::prepare_virtual_piano(&material, &AtomicBool::new(false)).unwrap();
    Book::read(&dir.0.join("retained.pianino"), &ready.snapshot).unwrap()
}

#[test]
fn exact_notation_retains_filename_format_bom_crlf_and_original_before_edits() {
    for (name, kind) in [
        ("one.autoplay", SourceKind::Autoplay),
        ("one.txt", SourceKind::Text),
    ] {
        let dir = Directory::new();
        let mut bytes = vec![0xff, 0xfe];
        bytes.extend(LEGACY.encode_utf16().flat_map(u16::to_le_bytes));
        let mut book = Book::read(&dir.0.join(name), &bytes).unwrap();
        assert_eq!(book.original_book().archive.source_copy, Some(kind));
        book.project
            .set(&[(
                book.id(),
                pianino_midi::Edit {
                    velocity: Some(51),
                    ..Default::default()
                },
            )])
            .unwrap();
        exact(&dir, &book, kind, &bytes);
        let other = if kind == SourceKind::Text {
            SourceKind::Autoplay
        } else {
            SourceKind::Text
        };
        assert!(
            capture(&book, &bank())
                .prepare(dir.request(Format::Source(other)), &AtomicBool::new(false))
                .is_err()
        );
    }
}

#[test]
fn exact_sequence_retains_original_protobuf_after_project_round_trip() {
    let dir = Directory::new();
    let mut bytes = vec![0x0a, 2, 8, 120, 0x12, 19, 8, 60, 0x15];
    bytes.extend(0_f32.to_le_bytes());
    bytes.push(0x1d);
    bytes.extend(1_f32.to_le_bytes());
    bytes.extend([0x20, 0, 0x2d]);
    bytes.extend(1_f32.to_le_bytes());
    let cancel = AtomicBool::new(false);
    let material = pianino_neon::catalog_sequence::decode(bytes.clone().into(), &cancel).unwrap();
    let ready =
        crate::catalog_project::prepare(&material, "https://onlinesequencer.net/318701", &cancel)
            .unwrap();
    let book = Book::read(&dir.0.join("retained.pianino"), &ready.snapshot).unwrap();
    assert_eq!(book.archive.source_copy, Some(SourceKind::Sequence));
    exact(&dir, &book, SourceKind::Sequence, &bytes);
    assert!(SourceKind::Html.bytes(book.root(), &cancel).is_err());
}

#[test]
fn exact_html_retains_page_without_replacing_it_with_keyboard_projection() {
    let dir = Directory::new();
    let book = virtual_book(&dir, HTML);
    assert_eq!(book.archive.source_copy, Some(SourceKind::Html));
    assert_eq!(book.archive.count(), 0);
    assert!(
        book.archive
            .detail(book.root())
            .iter()
            .all(|line| !line.is_empty())
    );
    exact(&dir, &book, SourceKind::Html, HTML);
    assert!(
        SourceKind::Sequence
            .bytes(book.root(), &AtomicBool::new(false))
            .is_err()
    );
}

#[test]
fn verified_attachment_digest_does_not_substitute_for_valid_source_format() {
    let dir = Directory::new();
    let book = virtual_book(&dir, b"This is not a score page.");
    assert!(
        crate::catalog_project::original(book.root())
            .unwrap()
            .is_some()
    );
    let request = dir.request(Format::Source(SourceKind::Html));
    let target = request.path.clone();
    assert!(matches!(
        capture(&book, &bank()).prepare(request, &AtomicBool::new(false)),
        Err(Failure::Fault(_))
    ));
    assert!(!target.exists());
}

#[test]
fn damaged_attachment_disables_exact_source_instead_of_exporting_its_projection() {
    let dir = Directory::new();
    let good = virtual_book(&dir, HTML);
    let original = crate::catalog_project::original(good.root())
        .unwrap()
        .unwrap();
    let digest = original
        .sha256
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let text = std::str::from_utf8(good.root().bytes())
        .unwrap()
        .replace(&digest, &"0".repeat(64));
    let book = Book::read(&dir.0.join("damaged.autoplay"), text.as_bytes()).unwrap();
    assert!(book.archive.material.contains("повреждён"));
    assert_eq!(book.archive.source_copy, None);
    assert!(
        !book
            .archive
            .enabled(crate::notes::archive::EXACT_SOURCE, &book)
    );
    let request = dir.request(Format::Source(SourceKind::Html));
    let target = request.path.clone();
    assert!(
        capture(&book, &bank())
            .prepare(request, &AtomicBool::new(false))
            .is_err()
    );
    assert!(!target.exists());
}

#[test]
fn source_copy_cancellation_and_destination_race_leave_existing_bytes_intact() {
    let dir = Directory::new();
    let book = Book::read(&dir.0.join("one.txt"), LEGACY.as_bytes()).unwrap();
    let bank = bank();
    let request = dir.request(Format::Source(SourceKind::Text));
    assert!(matches!(
        capture(&book, &bank).prepare(request.clone(), &AtomicBool::new(true)),
        Err(Failure::Cancelled)
    ));
    let ready = prepare(&book, &bank, request.clone());
    assert!(matches!(
        ready.publish(&AtomicBool::new(true)),
        Err(Failure::Cancelled)
    ));
    assert!(!request.path.exists());
    let ready = prepare(&book, &bank, request.clone());
    fs::write(&request.path, b"another file created after preview").unwrap();
    assert!(ready.publish(&AtomicBool::new(false)).is_err());
    assert_eq!(
        fs::read(&request.path).unwrap(),
        b"another file created after preview"
    );
    let mut replace = request;
    replace.replace = true;
    assert!(replace.validate().is_err());
}
