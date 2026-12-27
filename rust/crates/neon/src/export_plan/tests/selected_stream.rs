use super::*;
use pianino_midi::{Edit, legacy_stream};

const ARCHIVE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/e07-archived-streams.autoplay"
));

fn book(dir: &Directory, bytes: &[u8]) -> Book {
    let path = dir.0.join("original.autoplay");
    fs::write(&path, bytes).unwrap();
    let mut book = Book::read(&path, bytes).unwrap();
    book.open = true;
    book.streams = true;
    book
}

#[test]
fn selected_archived_stream_preserves_messages_and_ignores_keyboard_edits() {
    let dir = Directory::new();
    let mut book = book(&dir, ARCHIVE);
    let bank = bank();
    book.project
        .set(&[(
            book.project.ids()[0],
            Edit {
                excluded: true,
                transpose: 12,
                ..Default::default()
            },
        )])
        .unwrap();
    assert!(book.project.song().notes.is_empty());
    let before = book.recovery_bytes().unwrap();
    let document = book.document_path().to_owned();
    let dirty = book.dirty();
    for (index, stream, pitch, channel, end) in [
        (0, Stream::MidiEvents, 60, 0, 240_000),
        (1, Stream::SourceData, 56, 3, 210_000),
    ] {
        book.archive.select(index);
        let expected = legacy_stream::encode(book.root(), stream).unwrap();
        let ready = prepare(&book, &bank, dir.request(Format::Stream(stream)));
        assert!(ready.limited);
        assert!(ready.lines.iter().any(|line| line.contains("20 мкс")));
        assert!(
            ready
                .lines
                .iter()
                .any(|line| line.contains("не восстанавливаются"))
        );
        assert!(
            ready
                .lines
                .iter()
                .any(|line| line.contains("MIDI-сообщений: 5"))
        );
        let mapped = expected.windows(6).any(|bytes| bytes == b"PNTR01");
        assert_eq!(mapped, stream == Stream::SourceData);
        assert_eq!(
            ready
                .lines
                .iter()
                .any(|line| line.contains("переносятся в метаданные")),
            mapped
        );
        assert_eq!(
            ready
                .lines
                .iter()
                .any(|line| line.contains("Идентификаторы исходных дорожек в потоке не сохранены")),
            !mapped
        );
        assert!(
            ready
                .stamp
                .matches(&book, &bank, Tone::Classic, BankSelection::Requested, None)
        );
        let path = ready.publish(&AtomicBool::new(false)).unwrap().path;
        let output = fs::read(path).unwrap();
        assert_eq!(output, expected);
        let decoded = Project::new(&output).unwrap();
        let song = decoded.original();
        assert_eq!(
            (
                song.notes.len(),
                song.notes[0].pitch,
                song.notes[0].channel,
                song.duration_us
            ),
            (1, pitch, channel, end)
        );
        if stream == Stream::MidiEvents {
            assert_eq!(song.notes[0].release_velocity, 17);
            assert_eq!(
                &output[29..44],
                &[0, 0xc0, 2, 0, 0xb0, 7, 108, 0, 0x90, 60, 70, 0, 0xe0, 1, 64]
            );
        } else {
            assert!(legacy_stream::uses_archive_clock(&decoded));
            assert_eq!(
                &output[29..50],
                b"\0\xff\x7f\x11\x7dPNTR01\0\x01\0\x01\0\x06\0\x06\0\0"
            );
        }
    }
    assert_eq!(book.recovery_bytes().unwrap(), before);
    assert_eq!(book.document_path(), document);
    assert_eq!(book.dirty(), dirty);
    assert_eq!(fs::read(dir.0.join("original.autoplay")).unwrap(), ARCHIVE);
    assert!(!dir.0.join("must-never-be-opened.mid").exists());
}

#[test]
fn absent_or_unselected_stream_has_no_keyboard_or_other_stream_fallback() {
    let dir = Directory::new();
    let text = std::str::from_utf8(ARCHIVE).unwrap();
    let without_workspace = format!("{}}}", text.split_once(",\n\"MusicWorkspace\"").unwrap().0);
    let mut book = book(&dir, without_workspace.as_bytes());
    let bank = bank();
    assert_eq!(legacy_stream::count(book.root(), Stream::MidiEvents), 5);
    assert_eq!(legacy_stream::count(book.root(), Stream::SourceData), 0);
    book.archive.select(1);
    let request = dir.request(Format::Stream(Stream::SourceData));
    let path = request.path.clone();
    assert!(
        matches!(capture(&book, &bank).prepare(request, &AtomicBool::new(false)), Err(Failure::Fault(why)) if why.contains("нет MIDI-событий"))
    );
    assert!(!path.exists());
    assert!(
        matches!(capture(&book, &bank).prepare(dir.request(Format::Stream(Stream::MidiEvents)), &AtomicBool::new(false)), Err(Failure::Fault(why)) if why == STALE)
    );
    book.archive.select(0);
    book.streams = false;
    assert!(
        matches!(capture(&book, &bank).prepare(dir.request(Format::Stream(Stream::MidiEvents)), &AtomicBool::new(false)), Err(Failure::Fault(why)) if why == STALE)
    );
    let mut midi = dir.book();
    midi.open = true;
    midi.streams = true;
    assert!(
        matches!(capture(&midi, &bank).prepare(dir.request(Format::Stream(Stream::MidiEvents)), &AtomicBool::new(false)), Err(Failure::Fault(why)) if why.contains("нет MIDI-событий"))
    );
}

#[test]
fn stream_preview_binds_selection_generation_view_and_original_identity() {
    let dir = Directory::new();
    let mut book = book(&dir, ARCHIVE);
    let bank = bank();
    let ready = prepare(
        &book,
        &bank,
        dir.request(Format::Stream(Stream::MidiEvents)),
    );
    let current = |book: &Book| {
        ready
            .stamp
            .quick_matches(book, &bank, Tone::Classic, BankSelection::Requested, None)
    };
    assert!(current(&book));
    book.open = false;
    assert!(!current(&book));
    book.open = true;
    book.streams = false;
    assert!(!current(&book));
    book.streams = true;
    assert!(current(&book));
    book.archive.select(1);
    assert!(!current(&book));
    book.archive.select(0);
    assert!(!current(&book));
    let ready = prepare(
        &book,
        &bank,
        dir.request(Format::Stream(Stream::MidiEvents)),
    );
    book.archive.step(true);
    assert!(!ready.stamp.quick_matches(
        &book,
        &bank,
        Tone::Classic,
        BankSelection::Requested,
        None
    ));
    let ready = prepare(
        &book,
        &bank,
        dir.request(Format::Stream(Stream::MidiEvents)),
    );
    let mut reopened = Book::read(book.document_path(), ARCHIVE).unwrap();
    reopened.open = true;
    reopened.streams = true;
    assert!(!ready.stamp.quick_matches(
        &reopened,
        &bank,
        Tone::Classic,
        BankSelection::Requested,
        None
    ));
}

#[test]
fn selected_stream_cancel_and_destination_collision_never_publish_or_replace() {
    let dir = Directory::new();
    let book = book(&dir, ARCHIVE);
    let bank = bank();
    let request = dir.request(Format::Stream(Stream::MidiEvents));
    let path = request.path.clone();
    assert!(matches!(
        capture(&book, &bank).prepare(request.clone(), &AtomicBool::new(true)),
        Err(Failure::Cancelled)
    ));
    assert!(!path.exists());
    let ready = prepare(&book, &bank, request.clone());
    assert_eq!(
        ready.publish(&AtomicBool::new(true)),
        Err(Failure::Cancelled)
    );
    assert!(!path.exists());
    let ready = prepare(&book, &bank, request);
    fs::write(&path, b"another writer won the name").unwrap();
    assert!(matches!(
        ready.publish(&AtomicBool::new(false)),
        Err(Failure::Fault(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), b"another writer won the name");
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
    assert_eq!(fs::read(dir.0.join("original.autoplay")).unwrap(), ARCHIVE);
}

#[test]
fn selected_stream_is_contextual_original_only_and_never_replacement() {
    let dir = Directory::new();
    let book = book(&dir, ARCHIVE);
    let bank = bank();
    for stream in [Stream::MidiEvents, Stream::SourceData] {
        let format = Format::Stream(stream);
        assert!(!Format::ALL.contains(&format));
        assert_eq!(format.default_version(), Version::Original);
        assert!(format.accepts(Version::Original));
        assert!(!format.accepts(Version::Working));
        assert!(!format.accepts(Version::Adapted));
        let mut request = dir.request(format);
        request.replace = true;
        assert!(
            capture(&book, &bank)
                .prepare(request, &AtomicBool::new(false))
                .is_err()
        );
        let mut request = dir.request(format);
        request.version = Version::Working;
        assert!(
            capture(&book, &bank)
                .prepare(request, &AtomicBool::new(false))
                .is_err()
        );
    }
}
