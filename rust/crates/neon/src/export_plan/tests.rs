use super::*;
use std::{fs, sync::atomic::AtomicU64};

mod selected_stream;
mod source_material;

// One isolated quarter-note; no protected composition is a test dependency.
const NOTE: &[u8] =
    b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x64\x60\x80\x3c\0\0\xff\x2f\0";
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let path = std::env::temp_dir().join(format!(
            "pianino-export-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn request(&self, format: Format) -> Request {
        Request {
            format,
            version: format.default_version(),
            path: self
                .0
                .join(format!("copy-{}.{}", format.id(), format.extension())),
            replace: false,
        }
    }
    fn book(&self) -> Book {
        let path = self.0.join("original.mid");
        fs::write(&path, NOTE).unwrap();
        Book::read(&path, NOTE).unwrap()
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn bank() -> Arc<Bank> {
    let mut bytes = b"PNPIANO1".to_vec();
    bytes.extend(44_100_i32.to_le_bytes());
    bytes.extend(66_i32.to_le_bytes());
    bytes.extend(0.6_f64.to_le_bytes());
    for (low, high) in [(1, 80), (81, 127)] {
        for region in 0..33_i32 {
            let first = 21 + region * 88 / 33;
            let last = 20 + (region + 1) * 88 / 33;
            for value in [first, last, first, low, high, -1, -1, 2] {
                bytes.extend(value.to_le_bytes());
            }
            bytes.extend(0_f64.to_le_bytes());
            bytes.extend(1_f64.to_le_bytes());
            bytes.extend(100_i16.to_le_bytes());
            bytes.extend((-100_i16).to_le_bytes());
        }
    }
    Arc::new(Bank::decode(&bytes).unwrap())
}
fn capture(book: &Book, bank: &Arc<Bank>) -> Capture {
    Capture::new(
        book,
        bank.clone(),
        Tone::Classic,
        BankSelection::Requested,
        None,
    )
    .unwrap()
}
fn prepare(book: &Book, bank: &Arc<Bank>, request: Request) -> Prepared {
    capture(book, bank)
        .prepare(request, &AtomicBool::new(false))
        .unwrap()
}

#[test]
fn project_export_keeps_pending_edits_source_and_document_save_identity() {
    let dir = Directory::new();
    let mut book = dir.book();
    let bank = bank();
    book.begin();
    book.adjust(0x56);
    let expected = book.recovery_bytes().unwrap();
    let identity = book.project.snapshot();
    let path = book.document_path().to_owned();
    let dirty = book.dirty();
    let ready = prepare(&book, &bank, dir.request(Format::Project));
    assert!(!ready.limited);
    assert!(
        ready
            .stamp
            .matches(&book, &bank, Tone::Classic, BankSelection::Requested, None)
    );
    let output = ready.publish(&AtomicBool::new(false)).unwrap().path;
    assert_eq!(fs::read(&output).unwrap(), expected);
    assert_eq!(fs::read(dir.0.join("original.mid")).unwrap(), NOTE);
    assert!(!path.exists());
    assert_eq!(book.document_path(), path);
    assert_eq!(book.dirty(), dirty);
    assert!(identity.matches(&book.project));
    assert!(Book::recover_copy(&output, &expected).is_ok());
}

#[test]
fn original_midi_is_exact_even_when_applied_working_notes_are_changed() {
    let dir = Directory::new();
    let mut book = dir.book();
    let bank = bank();
    book.begin();
    book.adjust(0x56);
    let update = book.prepare_update(13).unwrap().unwrap();
    book.publish(update);
    book.finish_draft();
    assert_ne!(book.project.song(), book.project.original());
    let ready = prepare(&book, &bank, dir.request(Format::OriginalMidi));
    assert!(ready.limited);
    let output = ready.publish(&AtomicBool::new(false)).unwrap().path;
    assert_eq!(fs::read(output).unwrap(), NOTE);
    assert_eq!(fs::read(dir.0.join("original.mid")).unwrap(), NOTE);
}

#[test]
fn text_export_names_its_projection_and_carries_only_the_reviewed_notation() {
    let dir = Directory::new();
    let book = dir.book();
    let bank = bank();
    let ready = prepare(&book, &bank, dir.request(Format::Text));
    assert!(ready.limited);
    assert!(
        ready
            .lines
            .iter()
            .any(|line| line.contains("не полный MIDI"))
    );
    let output = ready.publish(&AtomicBool::new(false)).unwrap().path;
    let text = fs::read_to_string(output).unwrap();
    assert_eq!(
        text,
        pianino_midi::notation::project_text(&book.project).unwrap()
    );
    let decoded = pianino_midi::notation::compile(&text).unwrap();
    assert_eq!(decoded.song().notes.len(), 1);
    assert_eq!(decoded.song().notes[0].pitch, 60);
}

#[test]
fn raw_text_draft_is_not_silently_replaced_by_the_last_applied_score() {
    let dir = Directory::new();
    let mut book = dir.book();
    let bank = bank();
    book.open_text().unwrap();
    let editor = book.text.as_mut().unwrap();
    editor.pad.select_all();
    editor.pad.replace("[unfinished").unwrap();
    editor.edited();
    let ready = prepare(&book, &bank, dir.request(Format::Text));
    assert!(
        ready
            .lines
            .iter()
            .any(|line| line.contains("незавершённый"))
    );
    let output = ready.publish(&AtomicBool::new(false)).unwrap().path;
    assert_eq!(fs::read(output).unwrap(), b"[unfinished");
}

#[test]
fn raw_draft_preview_does_not_claim_unperformed_rounding_or_inserted_warnings() {
    let dir = Directory::new();
    let mut book = dir.book();
    let bank = bank();
    book.open_text().unwrap();
    let editor = book.text.as_mut().unwrap();
    editor.pad.select_all();
    editor.pad.replace("[unfinished").unwrap();
    editor.edited();
    let ready = prepare(&book, &bank, dir.request(Format::Text));
    assert!(
        !ready
            .lines
            .iter()
            .any(|line| line.contains("округляются")
                || line.contains("ограничения записаны в тексте"))
    );
}

#[test]
fn changed_document_path_text_revision_and_reopened_same_bytes_reject_the_stamp() {
    let dir = Directory::new();
    let mut book = dir.book();
    let bank = bank();
    let ready = prepare(&book, &bank, dir.request(Format::Project));
    let reopened = Book::read(book.document_path(), NOTE).unwrap();
    assert!(!ready.stamp.matches(
        &reopened,
        &bank,
        Tone::Classic,
        BankSelection::Requested,
        None
    ));
    book.open_text().unwrap();
    assert!(
        !ready
            .stamp
            .matches(&book, &bank, Tone::Classic, BankSelection::Requested, None)
    );
    let fresh = prepare(&book, &bank, dir.request(Format::Project));
    let editor = book.text.as_mut().unwrap();
    editor.pad.replace(" ").unwrap();
    editor.edited();
    assert!(
        !fresh
            .stamp
            .matches(&book, &bank, Tone::Classic, BankSelection::Requested, None)
    );
    book.close_text();
    let fresh = prepare(&book, &bank, dir.request(Format::Project));
    book.save_as(&dir.0.join("renamed.pianino")).unwrap();
    assert!(
        !fresh
            .stamp
            .matches(&book, &bank, Tone::Classic, BankSelection::Requested, None)
    );
}

#[test]
fn tone_bank_and_explicit_bank_selection_are_part_of_preview_identity() {
    let dir = Directory::new();
    let book = dir.book();
    let bank = bank();
    let ready = prepare(&book, &bank, dir.request(Format::Wav));
    assert!(!ready.stamp.matches(
        &book,
        &bank,
        Tone::Expressive,
        BankSelection::Requested,
        None
    ));
    assert!(
        !ready
            .stamp
            .matches(&book, &bank, Tone::Classic, BankSelection::Builtin, None)
    );
    let replacement = self::bank();
    assert!(!ready.stamp.matches(
        &book,
        &replacement,
        Tone::Classic,
        BankSelection::Requested,
        None
    ));
}

#[test]
fn raced_existing_destination_is_never_replaced_by_any_publication_writer() {
    let dir = Directory::new();
    let book = dir.book();
    let bank = bank();
    for format in [
        Format::Project,
        Format::OriginalMidi,
        Format::EditedMidi,
        Format::Text,
        Format::Wav,
    ] {
        let request = dir.request(format);
        let ready = prepare(&book, &bank, request.clone());
        fs::write(&request.path, b"retain existing file").unwrap();
        assert!(matches!(
            ready.publish(&AtomicBool::new(false)),
            Err(Failure::Fault(_))
        ));
        assert_eq!(fs::read(&request.path).unwrap(), b"retain existing file");
    }
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 6);
}

#[test]
fn cancellation_before_preview_or_publication_creates_no_destination() {
    let dir = Directory::new();
    let book = dir.book();
    let bank = bank();
    let request = dir.request(Format::Project);
    assert!(matches!(
        capture(&book, &bank).prepare(request.clone(), &AtomicBool::new(true)),
        Err(Failure::Cancelled)
    ));
    let ready = prepare(&book, &bank, request.clone());
    assert_eq!(
        ready.publish(&AtomicBool::new(true)),
        Err(Failure::Cancelled)
    );
    assert!(!request.path.exists());
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn wav_exports_full_selected_score_as_stereo_pcm_with_no_device_or_source_mutation() {
    let dir = Directory::new();
    let book = dir.book();
    let bank = bank();
    let ready = prepare(&book, &bank, dir.request(Format::Wav));
    let Payload::Wav { levels, .. } = &ready.payload else {
        panic!()
    };
    let expected = 44 + levels.frames[0] * 4;
    let output = ready.publish(&AtomicBool::new(false)).unwrap().path;
    let bytes = fs::read(output).unwrap();
    assert_eq!(bytes.len() as u64, expected);
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(u16::from_le_bytes(bytes[22..24].try_into().unwrap()), 2);
    assert_eq!(
        u32::from_le_bytes(bytes[24..28].try_into().unwrap()),
        44_100
    );
    assert_eq!(book.project.bytes(), NOTE);
    assert_eq!(fs::read(dir.0.join("original.mid")).unwrap(), NOTE);
}

#[test]
fn adapted_exports_require_a_previously_accepted_playable_plan() {
    let dir = Directory::new();
    let book = dir.book();
    let bank = bank();
    for format in [Format::GameMidi, Format::Text, Format::Wav] {
        let mut request = dir.request(format);
        request.version = Version::Adapted;
        assert!(matches!(
            capture(&book, &bank).prepare(request.clone(), &AtomicBool::new(false)),
            Err(Failure::Fault(_))
        ));
        assert!(!request.path.exists());
    }
}

#[test]
fn version_extension_and_existing_source_are_checked_before_preparation() {
    let dir = Directory::new();
    let book = dir.book();
    let bank = bank();
    let mut invalid = dir.request(Format::OriginalMidi);
    invalid.version = Version::Working;
    assert!(invalid.validate().is_err());
    invalid.version = Version::Original;
    invalid.path.set_extension("wav");
    assert!(invalid.validate().is_err());
    invalid.path = dir.0.join("original.mid");
    assert_eq!(invalid.validate().unwrap_err(), EXISTS);
    assert!(matches!(
        capture(&book, &bank).prepare(invalid, &AtomicBool::new(false)),
        Err(Failure::Fault(_))
    ));
}

#[test]
fn oversized_wave_is_refused_before_measuring_or_publishing_hours_of_audio() {
    let dir = Directory::new();
    let bank = bank();
    let project = pianino_midi::notation::compile("a<28000000>").unwrap();
    let book = Book::read(&dir.0.join("long-isolated-note.mid"), project.bytes()).unwrap();
    let request = dir.request(Format::Wav);
    let result = capture(&book, &bank).prepare(request.clone(), &AtomicBool::new(false));
    assert!(matches!(result, Err(Failure::Fault(message)) if message.contains("слишком длинна")));
    assert!(!request.path.exists());
}

#[test]
fn edited_midi_preview_publishes_the_exact_checked_applied_projection() {
    let dir = Directory::new();
    let mut book = dir.book();
    let bank = bank();
    book.begin();
    book.adjust(0x56);
    let update = book.prepare_update(13).unwrap().unwrap();
    book.publish(update);
    book.finish_draft();
    let expected = book.project.export_midi().unwrap();
    let snapshot = book.project.snapshot();
    let source = book.project.bytes().to_vec();
    let ready = prepare(&book, &bank, dir.request(Format::EditedMidi));
    assert!(ready.limited);
    assert!(
        ready
            .lines
            .iter()
            .any(|line| line.contains("SysEx сохранены"))
    );
    let output = ready.publish(&AtomicBool::new(false)).unwrap().path;
    let bytes = fs::read(output).unwrap();
    assert_eq!(bytes, expected);
    let decoded = pianino_midi::parse(&bytes).unwrap();
    assert_eq!(
        decoded.notes[0].velocity,
        book.project.song().notes[0].velocity
    );
    assert!(snapshot.matches(&book.project));
    assert_eq!(book.project.bytes(), source);
    assert_eq!(fs::read(dir.0.join("original.mid")).unwrap(), NOTE);
}

#[test]
fn accepted_game_review_exports_its_exact_midi_without_repreparing_or_replacing_source() {
    let dir = Directory::new();
    let book = dir.book();
    let bank = bank();
    let review = Arc::new(
        pianino_assist::majestic::prepare(
            &book.project,
            &crate::keys::Mapping::Virtual.preparation(),
            pianino_assist::majestic::Tempo::Keep,
        )
        .unwrap(),
    );
    let expected = review.midi().unwrap().to_vec();
    let source = book.project.snapshot();
    let ready = Capture::new(
        &book,
        bank,
        Tone::Classic,
        BankSelection::Requested,
        Some(review),
    )
    .unwrap()
    .prepare(dir.request(Format::GameMidi), &AtomicBool::new(false))
    .unwrap();
    assert!(ready.limited);
    let output = ready.publish(&AtomicBool::new(false)).unwrap().path;
    assert_eq!(fs::read(output).unwrap(), expected);
    assert!(source.matches(&book.project));
}

#[test]
fn independent_draft_cannot_export_its_previous_composition_as_a_musical_version() {
    let dir = Directory::new();
    let mut book = dir.book();
    let bank = bank();
    book.begin_composition(crate::notes::writing::Editor::blank())
        .unwrap();
    book.text.as_mut().unwrap().pad.replace("[draft").unwrap();
    book.text.as_mut().unwrap().edited();
    for format in Format::ALL {
        for version in Version::ALL {
            let request = Request {
                format,
                version,
                path: dir.0.join(format!(
                    "{}-{}.{}",
                    format.id(),
                    version.id(),
                    format.extension()
                )),
                replace: false,
            };
            if version == Version::Working && matches!(format, Format::Project | Format::Text) {
                let ready = prepare(&book, &bank, request);
                let output = ready.publish(&AtomicBool::new(false)).unwrap().path;
                let bytes = fs::read(&output).unwrap();
                if format == Format::Project {
                    assert!(matches!(
                        Book::recover_copy(&output, &bytes).unwrap(),
                        crate::notes::writing::Input::Draft(_)
                    ));
                } else {
                    assert_eq!(bytes, b"[draft");
                }
            } else {
                assert!(matches!(
                    capture(&book, &bank).prepare(request.clone(), &AtomicBool::new(false)),
                    Err(Failure::Fault(_))
                ));
                assert!(!request.path.exists());
            }
        }
    }
    assert_eq!(fs::read(dir.0.join("original.mid")).unwrap(), NOTE);
}

#[test]
fn replacement_mode_requires_existing_preview_and_never_promotes_ordinary_save() {
    let dir = Directory::new();
    let book = dir.book();
    let bank = bank();
    let mut request = dir.request(Format::Project);
    request.replace = true;
    assert!(request.validate().is_err());
    assert!(!request.path.exists());
    fs::write(&request.path, b"keep this old file").unwrap();
    let ready = prepare(&book, &bank, request.clone());
    assert!(ready.will_replace());
    assert!(
        ready
            .lines
            .iter()
            .any(|line| line.contains(&request.path.display().to_string()))
    );
    assert_eq!(
        ready.publish(&AtomicBool::new(false)),
        Err(Failure::Fault(EXISTS.into()))
    );
    assert_eq!(fs::read(&request.path).unwrap(), b"keep this old file");
    request.replace = false;
    assert!(request.validate().is_err());
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
}

#[test]
fn original_input_active_document_and_saved_as_origin_are_protected_from_replacement() {
    let dir = Directory::new();
    let mut book = dir.book();
    let bank = bank();
    let original = dir.0.join("original.mid");
    let copy = dir.0.join("active-copy.pianino");
    book.save_as(&copy).unwrap();
    for (path, format) in [
        (original.clone(), Format::OriginalMidi),
        (copy.clone(), Format::Project),
    ] {
        let before = fs::read(&path).unwrap();
        let mut request = dir.request(format);
        request.path = path.clone();
        request.replace = true;
        assert!(
            matches!(capture(&book, &bank).prepare(request, &AtomicBool::new(false)), Err(Failure::Fault(why)) if why.contains("исходник") || why.contains("текущий документ"))
        );
        assert_eq!(fs::read(&path).unwrap(), before);
    }
    book.open_text().unwrap();
    let editor = book.text.as_mut().unwrap();
    editor.pad.select_all();
    editor.pad.replace("t").unwrap();
    editor.edited();
    let project = editor.check().unwrap();
    book.apply_text(&project).unwrap();
    assert!(
        book.export_protected_files()
            .iter()
            .any(|(path, _)| path == &original)
    );
    book.return_source();
    assert!(
        book.export_protected_files()
            .iter()
            .any(|(path, _)| path == &original)
    );
}

#[test]
fn loaded_backup_keeps_original_file_identity_after_return_source_and_external_rename() {
    let dir = Directory::new();
    let mut book = dir.book();
    book.open_text().unwrap();
    let editor = book.text.as_mut().unwrap();
    editor.pad.select_all();
    editor.pad.replace("t").unwrap();
    editor.edited();
    let project = editor.check().unwrap();
    book.apply_text(&project).unwrap();
    let input = dir.0.join("loaded-writing.pianino");
    fs::write(&input, book.recovery_bytes().unwrap()).unwrap();
    let loaded = crate::notes::loading::read_typed(&input, false, &AtomicBool::new(false)).unwrap();
    let crate::notes::writing::Input::Score(mut book) = loaded.input else {
        panic!()
    };
    assert!(book.backup.is_some());
    let id = pianino_neon::file_identity::object_id(&fs::File::open(&input).unwrap()).unwrap();
    let moved = dir.0.join("renamed-original.pianino");
    fs::rename(&input, &moved).unwrap();
    book.return_source();
    assert!(
        book.export_protected_files()
            .iter()
            .any(|(_, known)| *known == Some(id))
    );
    let mut request = dir.request(Format::Project);
    request.path = moved.clone();
    request.replace = true;
    let before = fs::read(&moved).unwrap();
    assert!(
        matches!(capture(&book, &bank()).prepare(request, &AtomicBool::new(false)), Err(Failure::Fault(why)) if why.contains("исходник"))
    );
    assert_eq!(fs::read(moved).unwrap(), before);
}

#[test]
fn new_text_score_has_no_synthetic_midi_origin_and_imported_text_keeps_real_origin() {
    let dir = Directory::new();
    for imported in [false, true] {
        let input = dir.0.join("import.txt");
        let mut editor = if imported {
            fs::write(&input, b"t").unwrap();
            let crate::notes::writing::Input::Draft(editor) =
                crate::notes::writing::Input::read(&input, b"t").unwrap()
            else {
                panic!()
            };
            *editor
        } else {
            let mut editor = crate::notes::writing::Editor::blank();
            editor.pad.replace("t").unwrap();
            editor.edited();
            editor
        };
        let project = editor.check().unwrap();
        let path = dir.0.join(if imported {
            "imported.pianino"
        } else {
            "new.pianino"
        });
        let score = editor.create_score(&path, &project).unwrap();
        let protected = score.export_protected_files();
        assert!(
            !protected
                .iter()
                .any(|(candidate, _)| candidate == &path.with_extension("mid"))
        );
        assert_eq!(
            protected.iter().any(|(candidate, _)| candidate == &input),
            imported
        );
    }
}

#[test]
fn closed_text_script_does_not_replace_later_applied_note_edits_in_working_text() {
    let dir = Directory::new();
    let mut book = dir.book();
    let bank = bank();
    book.open_text().unwrap();
    let editor = book.text.as_mut().unwrap();
    editor.pad.select_all();
    editor.pad.replace("a").unwrap();
    editor.edited();
    let score = editor.check().unwrap();
    book.apply_text(&score).unwrap();
    book.begin();
    book.adjust(0x56);
    let update = book.prepare_update(13).unwrap().unwrap();
    book.publish(update);
    book.finish_draft();
    assert!(book.text.is_none());
    let expected = pianino_midi::notation::project_text(&book.project).unwrap();
    assert_ne!(expected, "a");
    let ready = prepare(&book, &bank, dir.request(Format::Text));
    assert!(ready.lines.iter().any(|line| line.contains("проекция")));
    let output = ready.publish(&AtomicBool::new(false)).unwrap().path;
    assert_eq!(fs::read_to_string(output).unwrap(), expected);
}

#[test]
fn applied_legacy_edits_export_as_reviewed_working_text_with_projection_limits() {
    let dir = Directory::new();
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/e07-archived-streams.autoplay"
    ));
    let original = dir.0.join("original.autoplay");
    fs::write(&original, bytes).unwrap();
    let mut book = Book::read(&original, bytes).unwrap();
    book.project
        .set(&[(
            book.project.ids()[0],
            pianino_midi::Edit {
                transpose: 12,
                ..Default::default()
            },
        )])
        .unwrap();
    assert_eq!(book.project.song().notes[0].pitch, 72);
    let before = book.recovery_bytes().unwrap();
    let bank = bank();
    let ready = prepare(&book, &bank, dir.request(Format::Text));
    assert_eq!(ready.request.version, Version::Working);
    assert!(ready.limited);
    assert!(
        ready
            .lines
            .iter()
            .any(|line| line.contains("Фортепианная текстовая проекция"))
    );
    assert!(
        ready
            .lines
            .iter()
            .any(|line| line.contains("Это не полный MIDI"))
    );
    assert!(
        ready
            .lines
            .iter()
            .any(|line| line.contains("округляются до 0,02 мс"))
    );
    let path = ready.publish(&AtomicBool::new(false)).unwrap().path;
    let text = fs::read_to_string(path).unwrap();
    let projected = pianino_midi::notation::compile(&text).unwrap();
    let expected = &book.project.song().notes[0];
    let actual = &projected.song().notes[0];
    assert_eq!(
        (
            actual.pitch,
            actual.start_us,
            actual.end_us,
            actual.velocity
        ),
        (
            expected.pitch,
            expected.start_us,
            expected.end_us,
            expected.velocity
        )
    );
    assert_eq!(book.recovery_bytes().unwrap(), before);
    assert_eq!(fs::read(original).unwrap(), bytes);
}
