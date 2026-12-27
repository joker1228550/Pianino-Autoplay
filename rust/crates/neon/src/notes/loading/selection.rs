//! Owned document requests keep a selected library and displayed session
//! identity through background reading. Publication rechecks that same index,
//! without reopening the score or consulting a newer global selection.
use super::{Loaded, OperationError, check_typed as check, read_typed as read};
use crate::{
    library::{Library, Song},
    notes::writing::Input,
    session::Choice,
};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

const CHANGED: &str = "Запись библиотеки изменилась. Откройте композицию ещё раз.";
const CONTENT: &str = "Сохранённый проект изменён. Текущая партия осталась в студии.";
const DRAFT: &str = "Сначала примените текст и создайте партию.";

// Only one owned request crosses the worker boundary. Keep the captured
// Library value in the API rather than add an allocation to every Saved call.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Request {
    File {
        path: PathBuf,
        library: bool,
    },
    VerifiedFile {
        path: PathBuf,
        digest: [u8; 32],
    },
    /// Immutable bytes from an explicitly checked recovery archive. The
    /// destination is unused; reading this request never publishes a file.
    VerifiedRecovery {
        path: PathBuf,
        bytes: Arc<[u8]>,
        digest: [u8; 32],
    },
    Saved {
        library: Library,
        song: Song,
    },
    Session {
        directory: PathBuf,
        choice: Choice,
    },
}

pub(crate) struct Snapshot {
    pub path: PathBuf,
    pub loaded: Loaded,
    pub library: Option<Library>,
    pub song: Option<Song>,
    pub frame: u64,
}

fn verify_song(library: &Library, song: &Song) -> Result<(), String> {
    library.verify_current()?;
    if !library.songs().iter().any(|current| current == song) {
        return Err(CHANGED.into());
    }
    Ok(())
}

impl Request {
    /// Captured settings belong to this one user-selected local import.
    /// Recognition's exact output, library entries and resumed sessions retain
    /// their existing arrangement, including when the profile is damaged.
    #[cfg(test)]
    pub(crate) fn read_with_import(
        self,
        settings: Result<crate::midi_import_settings::Settings, &'static str>,
        cancel: &AtomicBool,
    ) -> Result<(Snapshot, Option<crate::midi_import_settings::Applied>), String> {
        self.read_with_import_typed(settings, cancel)
            .map_err(super::message)
    }

    pub(crate) fn read_with_import_typed(
        self,
        settings: Result<crate::midi_import_settings::Settings, &'static str>,
        cancel: &AtomicBool,
    ) -> Result<(Snapshot, Option<crate::midi_import_settings::Applied>), OperationError> {
        let import = matches!(&self, Self::File { library: false, .. });
        let mut snapshot = self.read_typed(cancel)?;
        let applied = if import {
            snapshot.loaded.apply_import(settings)?
        } else {
            None
        };
        check(cancel)?;
        Ok((snapshot, applied))
    }

    #[cfg(test)]
    pub(crate) fn read(self, cancel: &AtomicBool) -> Result<Snapshot, String> {
        self.read_typed(cancel).map_err(super::message)
    }

    pub(crate) fn read_typed(self, cancel: &AtomicBool) -> Result<Snapshot, OperationError> {
        check(cancel)?;
        let snapshot = match self {
            Self::File { path, library } => Snapshot {
                loaded: read(&path, library, cancel)?,
                path,
                library: None,
                song: None,
                frame: 0,
            },
            Self::VerifiedFile { path, digest } => {
                // An explicit recognition Open publishes a new exact working
                // MIDI. Read that actual path, retaining ordinary Save/reopen
                // behavior without ever adopting a previous edited project.
                let loaded = read(&path, false, cancel)?;
                if loaded.digest != digest || !matches!(loaded.input, Input::Score(_)) {
                    return Err(CONTENT.into());
                }
                Snapshot {
                    path,
                    loaded,
                    library: None,
                    song: None,
                    frame: 0,
                }
            }
            Self::VerifiedRecovery {
                path,
                bytes,
                digest,
            } => {
                // A dangling link is still an occupied directory entry. Do not
                // treat it as an unused destination by following its target.
                let unused = matches!(
                    std::fs::symlink_metadata(&path),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound
                );
                if bytes.len() > pianino_midi::project_file::writing::MAX_BYTES
                    || pianino_midi::project_file::sha256(&bytes) != digest
                    || !unused
                {
                    return Err(CONTENT.into());
                }
                let input = crate::notes::Book::recover_copy(&path, &bytes)?;
                // V2 exports a checked score with its separate raw editor;
                // it never manufactures a loose text-only composition.
                if !matches!(input, Input::Score(_)) {
                    return Err(CONTENT.into());
                }
                Snapshot {
                    path,
                    loaded: Loaded { input, digest },
                    library: None,
                    song: None,
                    frame: 0,
                }
            }
            Self::Saved { library, song } => {
                verify_song(&library, &song)?;
                check(cancel)?;
                let loaded = read(&song.path, true, cancel)?;
                if loaded.digest != song.digest {
                    return Err(CONTENT.into());
                }
                if !matches!(loaded.input, Input::Score(_)) {
                    return Err(DRAFT.into());
                }
                Snapshot {
                    path: song.path.clone(),
                    loaded,
                    library: Some(library),
                    song: Some(song),
                    frame: 0,
                }
            }
            Self::Session { directory, choice } => {
                let library = Library::open(directory)?;
                check(cancel)?;
                // Choice::prepare owns the existing exact-digest and source
                // frame bounds. It permits an explicitly relinked path, while
                // the displayed ID/digest/frame never become a later session.
                let ready = choice.prepare_with::<OperationError>(&library, |path| {
                    let loaded = read(path, true, cancel)?;
                    match loaded.input {
                        Input::Score(book) => Ok((*book, loaded.digest)),
                        Input::Draft(_) => Err(DRAFT.into()),
                    }
                })?;
                check(cancel)?;
                Snapshot {
                    path: ready.song.path.clone(),
                    loaded: Loaded {
                        input: Input::Score(Box::new(ready.book)),
                        digest: choice.digest,
                    },
                    library: Some(library),
                    song: Some(ready.song),
                    frame: ready.frame,
                }
            }
        };
        check(cancel)?;
        snapshot.verify()?;
        check(cancel)?;
        Ok(snapshot)
    }
}

impl Snapshot {
    /// Recheck only the captured library revision and complete row. The owned
    /// decoded score remains the authority; no source file is reread here.
    pub(crate) fn verify(&self) -> Result<(), String> {
        match (&self.library, &self.song) {
            (Some(library), Some(song)) => {
                if self.path != song.path || self.loaded.digest != song.digest {
                    return Err(CHANGED.into());
                }
                verify_song(library, song)
            }
            (None, None) => Ok(()),
            _ => Err(CHANGED.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Store;
    use pianino_midi::project_file::sha256;
    use std::{
        fs,
        path::Path,
        sync::atomic::{AtomicU64, Ordering},
    };

    const SCORE: &[u8] = include_bytes!("../../../../../fixtures/neon-etude.mid");
    const OTHER: &[u8] = include_bytes!("../../../../../fixtures/p06-dusk.mid");
    const LEGACY_RECOVERY: &[u8] = include_bytes!(
        "../../../../../progress/studio-3187-20261219-j/native/draft-bridge-v2/v2-incomplete/archive/primary.pianino"
    );
    static NEXT: AtomicU64 = AtomicU64::new(0);
    static RUN: AtomicBool = AtomicBool::new(false);

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            loop {
                let path = std::env::temp_dir().join(format!(
                    "pn-loading-selection-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("Cannot create {path:?}: {error}"),
                }
            }
        }

        fn library(&self, name: &str, file: &str, bytes: &[u8]) -> (Library, Song) {
            let directory = self.0.join(name);
            fs::create_dir(&directory).unwrap();
            let path = directory.join(file);
            fs::write(&path, bytes).unwrap();
            let mut library = Library::open(directory).unwrap();
            library.add(vec![(path, sha256(bytes))]).unwrap();
            let song = library.songs()[0].clone();
            (library, song)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn choice(song: &Song, frame: u64) -> Choice {
        Choice {
            id: song.id,
            digest: song.digest,
            frame,
        }
    }

    fn bytes(snapshot: &Snapshot) -> &[u8] {
        let Input::Score(book) = &snapshot.loaded.input else {
            panic!("expected a score")
        };
        book.project.bytes()
    }

    fn error(request: Request) -> String {
        request.read(&RUN).err().expect("request must fail")
    }

    fn recovery(path: PathBuf, bytes: &[u8]) -> Request {
        Request::VerifiedRecovery {
            path,
            bytes: Arc::from(bytes),
            digest: sha256(bytes),
        }
    }

    #[test]
    fn verified_recovery_keeps_raw_last_good_rules_and_manual_pauses_until_explicit_publication() {
        use pianino_midi::project_file::writing::{self, Dialect};
        let fixture = Fixture::new();
        let path = fixture.0.join("Рабочий черновик 🎹.pianino");
        let original = writing::open(LEGACY_RECOVERY).unwrap().unwrap();
        assert!(original.active.is_none());
        assert!(original.draft.resume && original.draft.compile().is_err());
        let expected =
            crate::notes::Book::read(Path::new("source.pianino"), original.source).unwrap();
        let request = recovery(path.clone(), LEGACY_RECOVERY);
        let (mut snapshot, imported) = request
            .read_with_import(Err("повреждены глобальные настройки MIDI"), &RUN)
            .unwrap();
        assert!(imported.is_none());
        assert_eq!(snapshot.path, path);
        assert_eq!(snapshot.loaded.digest, sha256(LEGACY_RECOVERY));
        assert_eq!(snapshot.frame, 0);
        assert!(snapshot.library.is_none() && snapshot.song.is_none());
        snapshot.verify().unwrap();
        let Input::Score(book) = &mut snapshot.loaded.input else {
            panic!("lost score")
        };
        assert_eq!(book.path, path);
        assert_eq!(book.project.bytes(), expected.project.bytes());
        assert_eq!(book.project.song(), expected.project.song());
        assert_eq!(book.recovery_bytes().unwrap(), LEGACY_RECOVERY);
        let editor = book.text.as_ref().unwrap();
        assert_eq!(editor.snapshot(true), original.draft);
        assert!(editor.error.is_some() && !editor.playing);
        let Dialect::LegacyTextV1(rules) = &editor.snapshot(true).dialect else {
            panic!("lost legacy grammar")
        };
        assert_eq!(
            (rules.normal_ms, rules.fast_ms, rules.hold_ms),
            (55, 95, 81)
        );
        assert_eq!(rules.delays.iter().filter(|pause| pause.manual).count(), 1);
        assert!(
            rules
                .delays
                .iter()
                .any(|pause| pause.character == ';' && pause.milliseconds == 55 && pause.manual)
        );
        // Decode and verification are read-only, including the staging path.
        assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 0);
        writing::publish_recovery(&path, LEGACY_RECOVERY).unwrap();
        book.save().unwrap();
        assert_eq!(fs::read(&path).unwrap(), LEGACY_RECOVERY);
        let reopened = Request::File {
            path,
            library: false,
        }
        .read(&RUN)
        .unwrap();
        let Input::Score(reopened) = reopened.loaded.input else {
            panic!("lost reopened score")
        };
        assert_eq!(reopened.recovery_bytes().unwrap(), LEGACY_RECOVERY);
        assert_eq!(
            reopened.text.as_ref().unwrap().snapshot(true),
            original.draft
        );
        assert_eq!(reopened.project.song(), expected.project.song());
    }

    #[test]
    fn verified_recovery_refuses_changed_digest_loose_text_and_occupied_output_without_writes() {
        use pianino_midi::project_file::writing::{self, Dialect, Draft};
        let fixture = Fixture::new();
        let path = fixture.0.join("copy.pianino");
        let mut wrong = sha256(LEGACY_RECOVERY);
        wrong[0] ^= 1;
        assert_eq!(
            error(Request::VerifiedRecovery {
                path: path.clone(),
                bytes: Arc::from(LEGACY_RECOVERY),
                digest: wrong,
            }),
            CONTENT
        );
        let mut damaged = LEGACY_RECOVERY.to_vec();
        let last = damaged.len() - 1;
        damaged[last] ^= 1;
        assert!(recovery(path.clone(), &damaged).read(&RUN).is_err());
        let loose = writing::encode_loose(&Draft {
            text: "q [we".into(),
            anchor: 0,
            caret: 0,
            top: 0,
            resume: true,
            dialect: Dialect::StudioV1,
        })
        .unwrap();
        assert_eq!(error(recovery(path.clone(), &loose)), CONTENT);
        assert!(
            recovery(path.with_extension("txt"), LEGACY_RECOVERY)
                .read(&RUN)
                .is_err()
        );
        assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 0);
        fs::write(&path, b"existing work").unwrap();
        assert_eq!(error(recovery(path.clone(), LEGACY_RECOVERY)), CONTENT);
        assert_eq!(fs::read(&path).unwrap(), b"existing work");
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert_eq!(error(recovery(path.clone(), LEGACY_RECOVERY)), CONTENT);
        assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
        assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 1);
    }

    #[test]
    #[cfg(unix)]
    fn verified_recovery_refuses_even_a_dangling_output_link() {
        let fixture = Fixture::new();
        let path = fixture.0.join("copy.pianino");
        let missing = fixture.0.join("other.pianino");
        std::os::unix::fs::symlink(&missing, &path).unwrap();
        assert_eq!(error(recovery(path.clone(), LEGACY_RECOVERY)), CONTENT);
        assert_eq!(fs::read_link(&path).unwrap(), missing);
        assert!(!missing.exists());
        assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 1);
    }

    #[test]
    fn verified_recovery_keeps_owned_bytes_and_ignores_midi_import_defaults() {
        let fixture = Fixture::new();
        let original = crate::notes::Book::read(Path::new("etude.mid"), SCORE).unwrap();
        let image = original.recovery_bytes().unwrap();
        for settings in [
            Ok(crate::midi_import_settings::Settings {
                automatic: false,
                octave: 3,
            }),
            Err("неподтверждённые настройки импорта MIDI"),
        ] {
            let (snapshot, applied) = recovery(fixture.0.join("copy.pianino"), &image)
                .read_with_import(settings, &RUN)
                .unwrap();
            assert!(applied.is_none());
            let Input::Score(book) = snapshot.loaded.input else {
                panic!("lost MIDI source")
            };
            assert_eq!(book.project.bytes(), SCORE);
            assert_eq!(book.project.song(), original.project.song());
            assert_eq!(book.project.mix(), original.project.mix());
            assert_eq!(book.project.edits(), original.project.edits());
            assert_eq!(book.recovery_bytes().unwrap(), image);
        }
        let source = fixture.0.join("archived.pianino");
        fs::write(&source, LEGACY_RECOVERY).unwrap();
        let owned = recovery(
            fixture.0.join("detached.pianino"),
            &fs::read(&source).unwrap(),
        );
        fs::write(&source, b"changed after capture").unwrap();
        let snapshot = owned.read(&RUN).unwrap();
        let Input::Score(book) = snapshot.loaded.input else {
            panic!("lost captured score")
        };
        assert_eq!(book.recovery_bytes().unwrap(), LEGACY_RECOVERY);
        assert_eq!(fs::read(&source).unwrap(), b"changed after capture");
        assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 1);
    }

    #[test]
    fn verified_recovery_cancellation_before_and_after_decode_never_publishes() {
        use std::{
            sync::mpsc,
            time::{Duration, Instant},
        };
        let fixture = Fixture::new();
        let path = fixture.0.join("copy.pianino");
        assert_eq!(
            recovery(path.clone(), LEGACY_RECOVERY)
                .read(&AtomicBool::new(true))
                .err()
                .unwrap(),
            super::super::CANCELLED
        );
        let (decoded, wait_decode) = mpsc::channel();
        let (release, wait_release) = mpsc::channel();
        let request = recovery(path, LEGACY_RECOVERY);
        let mut task = super::super::Task::spawn(move |cancel| {
            let snapshot = request.read(cancel)?;
            decoded.send(()).unwrap();
            wait_release.recv_timeout(Duration::from_secs(5)).unwrap();
            Ok(snapshot)
        })
        .unwrap();
        wait_decode.recv_timeout(Duration::from_secs(5)).unwrap();
        task.cancel();
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let result = loop {
            if let Some(result) = task.poll() {
                break result;
            }
            assert!(Instant::now() < deadline, "cancelled reader did not finish");
            std::thread::yield_now();
        };
        assert_eq!(result.err().unwrap(), super::super::CANCELLED);
        assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 0);
    }

    #[test]
    fn verified_result_refuses_a_changed_file_and_keeps_the_exact_loaded_image() {
        let fixture = Fixture::new();
        let path = fixture.0.join("transcription.mid");
        fs::write(&path, SCORE).unwrap();
        let request = Request::VerifiedFile {
            path: path.clone(),
            digest: sha256(SCORE),
        };
        fs::write(&path, OTHER).unwrap();
        assert_eq!(error(request), CONTENT);
        fs::write(&path, SCORE).unwrap();
        let mut snapshot = Request::VerifiedFile {
            path: path.clone(),
            digest: sha256(SCORE),
        }
        .read(&RUN)
        .unwrap();
        fs::write(&path, OTHER).unwrap();
        assert_eq!(bytes(&snapshot), SCORE);
        assert_eq!(snapshot.loaded.digest, sha256(SCORE));
        assert!(snapshot.song.is_none() && snapshot.library.is_none());
        snapshot.verify().unwrap();
        let Input::Score(book) = &mut snapshot.loaded.input else {
            unreachable!()
        };
        book.save().unwrap();
        let saved = fs::read(path.with_extension("pianino")).unwrap();
        assert!(!saved.is_empty());
        assert_eq!(fs::read(&path).unwrap(), OTHER);
        assert!(
            Request::VerifiedFile {
                path,
                digest: sha256(OTHER)
            }
            .read(&AtomicBool::new(true))
            .is_err()
        );
    }

    #[test]
    fn independent_result_copies_save_reopen_and_preserve_previous_edits() {
        let fixture = Fixture::new();
        let mut first_save = None;
        for number in 1..=2 {
            let directory = fixture.0.join(format!("open-{number:08}"));
            fs::create_dir(&directory).unwrap();
            let path = directory.join("transcription.mid");
            fs::write(&path, SCORE).unwrap();
            let mut snapshot = Request::VerifiedFile {
                path: path.clone(),
                digest: sha256(SCORE),
            }
            .read(&RUN)
            .unwrap();
            assert_eq!(snapshot.path, path);
            let Input::Score(book) = &mut snapshot.loaded.input else {
                unreachable!()
            };
            book.begin();
            for _ in 0..number {
                book.adjust(0x56);
            }
            book.project = book.candidate(13).unwrap();
            book.draft = None;
            book.changed();
            book.save().unwrap();
            let saved_path = path.with_extension("pianino");
            let saved = fs::read(&saved_path).unwrap();
            let reopened = Request::File {
                path: saved_path.clone(),
                library: false,
            }
            .read(&RUN)
            .unwrap();
            let Input::Score(reopened) = reopened.loaded.input else {
                unreachable!()
            };
            assert_eq!(reopened.project.edits(), book.project.edits());
            assert_eq!(fs::read(&path).unwrap(), SCORE);
            if let Some((first_path, first_bytes)) = &first_save {
                assert_eq!(fs::read(first_path).unwrap(), *first_bytes);
            } else {
                first_save = Some((saved_path, saved));
            }
        }
    }

    #[test]
    fn recognized_project_explicit_library_save_close_and_continue_keeps_edits_and_prior_pin() {
        let fixture = Fixture::new();
        let path = fixture.0.join("transcription.mid");
        fs::write(&path, SCORE).unwrap();
        let mut snapshot = Request::VerifiedFile {
            path: path.clone(),
            digest: sha256(SCORE),
        }
        .read(&RUN)
        .unwrap();
        let Input::Score(book) = &mut snapshot.loaded.input else {
            unreachable!()
        };
        book.begin();
        book.adjust(0x56);
        book.project = book.candidate(13).unwrap();
        book.draft = None;
        book.changed();
        book.save().unwrap();
        assert!(!book.dirty());
        let saved_path = path.with_extension("pianino");
        let saved = fs::read(&saved_path).unwrap();
        let expected_edits = book.project.edits().clone();

        let directory = fixture.0.join("Music");
        let mut library = Library::open(directory.clone()).unwrap();
        assert!(library.songs().is_empty());
        let previous = crate::notes::Book::read(Path::new("previous.mid"), OTHER)
            .unwrap()
            .recovery_bytes()
            .unwrap();
        let pin = crate::session::Pin {
            digest: sha256(&previous),
            link: None,
        };
        let mut session = Store::open(directory.clone()).unwrap();
        session.save(None, Some(pin)).unwrap();
        // SaveStudio uses a complete recovery image only after confirmation;
        // the ordinary file Save above did not mutate the library or session.
        let image = book.recovery_bytes().unwrap();
        assert_eq!(image, saved);
        let id = library
            .save_snapshot(&image, "Распознанная партия", None, None)
            .unwrap();
        let song = library.songs().iter().find(|song| song.id == id).unwrap();
        let choice = choice(song, 0);
        assert_ne!(song.path, path);
        assert_ne!(song.path, saved_path);
        assert_eq!(fs::read(&song.path).unwrap(), saved);
        // A clean Close records the linked Choice without replacing Switch(A).
        session.save(Some(choice), None).unwrap();
        drop((snapshot, session, library));

        let reopened = Store::open(directory.clone()).unwrap();
        assert_eq!(reopened.draft(), Some(pin));
        let resumed = Request::Session {
            directory,
            choice: reopened.opened().unwrap(),
        }
        .read(&RUN)
        .unwrap();
        assert_eq!(resumed.frame, 0);
        assert_eq!(resumed.loaded.digest, sha256(&saved));
        assert_eq!(bytes(&resumed), SCORE);
        let Input::Score(book) = resumed.loaded.input else {
            unreachable!()
        };
        assert_eq!(book.project.edits(), &expected_edits);
        assert!(book.saved && !book.dirty());
        assert_eq!(fs::read(path).unwrap(), SCORE);
        assert_eq!(fs::read(saved_path).unwrap(), saved);
    }

    #[test]
    fn saved_request_keeps_its_library_when_another_folder_has_the_same_numeric_id() {
        let fixture = Fixture::new();
        let (first, song) = fixture.library("Первый 🎹", "song.mid", SCORE);
        let (mut second, other) = fixture.library("Второй 🎹", "song.mid", SCORE);
        assert_eq!((song.id, song.digest), (other.id, other.digest));
        let request = Request::Saved {
            library: first.clone(),
            song: song.clone(),
        };
        second.rename(other.id, "Другая запись").unwrap();
        let snapshot = request.read(&RUN).unwrap();
        assert_eq!(snapshot.path, song.path);
        assert_eq!(snapshot.song.as_ref(), Some(&song));
        assert_eq!(
            snapshot.library.as_ref().unwrap().directory(),
            first.directory()
        );
        assert_eq!(bytes(&snapshot), SCORE);
        assert_eq!(snapshot.loaded.digest, song.digest);
        assert_eq!(snapshot.frame, 0);
        snapshot.verify().unwrap();
        assert_eq!(
            error(Request::Saved {
                library: second,
                song,
            }),
            CHANGED
        );
    }

    #[test]
    fn displayed_choice_follows_its_verified_relocation_and_ignores_a_newer_session() {
        let fixture = Fixture::new();
        let (mut library, song) = fixture.library("Music", "Сначала.mid", SCORE);
        let displayed = choice(&song, 123);
        let directory = library.directory().to_owned();
        let request = Request::Session {
            directory: directory.clone(),
            choice: displayed,
        };
        let moved = directory.join("Новое имя 🎹.mid");
        fs::rename(&song.path, &moved).unwrap();
        library.relink(song.id, moved.clone()).unwrap();
        let other_path = directory.join("Последняя.mid");
        fs::write(&other_path, OTHER).unwrap();
        library.add(vec![(other_path, sha256(OTHER))]).unwrap();
        let latest = choice(&library.songs()[1], 456);
        let mut store = Store::open(directory.clone()).unwrap();
        store.save(Some(latest), None).unwrap();
        let before = fs::read(directory.join("studio.pns")).unwrap();
        let snapshot = request.read(&RUN).unwrap();
        assert_eq!(snapshot.path, moved);
        assert_eq!(snapshot.song.as_ref().unwrap().id, displayed.id);
        assert_eq!(snapshot.loaded.digest, displayed.digest);
        assert_eq!(snapshot.frame, displayed.frame);
        assert_eq!(bytes(&snapshot), SCORE);
        snapshot.verify().unwrap();
        assert_eq!(
            Store::open(directory.clone()).unwrap().opened(),
            Some(latest)
        );
        assert_eq!(fs::read(directory.join("studio.pns")).unwrap(), before);
    }

    #[test]
    fn saved_and_session_requests_refuse_changed_bytes_without_refreshing_the_index() {
        let fixture = Fixture::new();
        let (library, song) = fixture.library("Music", "score.mid", SCORE);
        let directory = library.directory().to_owned();
        let before = fs::read(directory.join("music.pnlib")).unwrap();
        let saved = Request::Saved {
            library,
            song: song.clone(),
        };
        let session = Request::Session {
            directory: directory.clone(),
            choice: choice(&song, 0),
        };
        fs::write(&song.path, OTHER).unwrap();
        assert_eq!(error(saved), CONTENT);
        assert!(error(session).contains("Содержимое композиции изменилось"));
        assert_eq!(fs::read(directory.join("music.pnlib")).unwrap(), before);
        assert_eq!(fs::read(&song.path).unwrap(), OTHER);
    }

    #[test]
    fn stale_index_is_refused_before_read_and_again_before_publication() {
        let fixture = Fixture::new();
        let (mut library, song) = fixture.library("Music", "score.mid", SCORE);
        let stale = Request::Saved {
            library: library.clone(),
            song: song.clone(),
        };
        library.create_set("Новая подборка", &[]).unwrap();
        assert!(error(stale).contains("Библиотека изменилась"));
        let snapshot = Request::Saved {
            library: library.clone(),
            song: song.clone(),
        }
        .read(&RUN)
        .unwrap();
        library.create_set("Ещё одна подборка", &[]).unwrap();
        assert_eq!(library.songs()[0], song);
        assert!(
            snapshot
                .verify()
                .unwrap_err()
                .contains("Библиотека изменилась")
        );
        assert_eq!(bytes(&snapshot), SCORE);
    }

    #[test]
    fn saved_selection_requires_full_metadata_even_with_a_current_index_and_same_digest() {
        let fixture = Fixture::new();
        let (mut library, song) = fixture.library("Music", "score.mid", SCORE);
        library.rename(song.id, "Исправленное название").unwrap();
        assert_eq!(library.songs()[0].digest, song.digest);
        assert_eq!(
            error(Request::Saved {
                library: library.clone(),
                song,
            }),
            CHANGED
        );
        let renamed = library.songs()[0].clone();
        library.favorite(&[renamed.id], true).unwrap();
        assert_eq!(
            error(Request::Saved {
                library,
                song: renamed,
            }),
            CHANGED
        );
    }

    #[test]
    fn session_retains_source_frame_bounds_including_overflow() {
        let fixture = Fixture::new();
        let (library, song) = fixture.library("Music", "score.mid", SCORE);
        let duration = pianino_midi::Project::open(SCORE)
            .unwrap()
            .song()
            .duration_us;
        let end = duration * u64::from(pianino_preview::RATE) / 1_000_000;
        let valid = Request::Session {
            directory: library.directory().to_owned(),
            choice: choice(&song, end),
        }
        .read(&RUN)
        .unwrap();
        assert_eq!(valid.frame, end);
        for frame in [end + 1, u64::MAX] {
            assert!(
                error(Request::Session {
                    directory: library.directory().to_owned(),
                    choice: choice(&song, frame),
                })
                .contains("позиция находится за концом")
            );
        }
    }

    #[test]
    fn saved_and_session_reject_drafts_while_direct_open_keeps_them_editable() {
        let fixture = Fixture::new();
        let (library, song) = fixture.library("Music", "Черновик.txt", b"q [we");
        let direct = Request::File {
            path: song.path.clone(),
            library: false,
        }
        .read(&RUN)
        .unwrap();
        assert!(matches!(direct.loaded.input, Input::Draft(_)));
        assert!(direct.library.is_none() && direct.song.is_none());
        direct.verify().unwrap();
        assert_eq!(
            error(Request::Session {
                directory: library.directory().to_owned(),
                choice: choice(&song, 0),
            }),
            DRAFT
        );
        assert_eq!(error(Request::Saved { library, song }), DRAFT);
    }

    #[test]
    fn cancelled_requests_do_not_touch_a_missing_file_or_a_changed_library() {
        let fixture = Fixture::new();
        let (library, song) = fixture.library("Music", "score.mid", SCORE);
        let directory = library.directory().to_owned();
        fs::write(directory.join("music.pnlib"), b"changed index").unwrap();
        fs::remove_file(&song.path).unwrap();
        let cancel = AtomicBool::new(true);
        for request in [
            Request::File {
                path: fixture.0.join("missing.mid"),
                library: false,
            },
            Request::Session {
                directory: directory.clone(),
                choice: choice(&song, 0),
            },
            Request::Saved { library, song },
        ] {
            assert_eq!(
                request.read(&cancel).err().unwrap(),
                super::super::CANCELLED
            );
        }
        assert_eq!(
            fs::read(directory.join("music.pnlib")).unwrap(),
            b"changed index"
        );
        assert!(!fixture.0.join("missing.mid").exists());
    }

    #[test]
    fn publication_verifies_the_captured_index_without_reopening_the_source_file() {
        let fixture = Fixture::new();
        let (library, song) = fixture.library("Music", "score.mid", SCORE);
        let index = library.directory().join("music.pnlib");
        let before = fs::read(&index).unwrap();
        let snapshot = Request::Saved {
            library,
            song: song.clone(),
        }
        .read(&RUN)
        .unwrap();
        fs::remove_file(&song.path).unwrap();
        snapshot.verify().unwrap();
        assert_eq!(bytes(&snapshot), SCORE);
        assert_eq!(fs::read(index).unwrap(), before);
        assert!(!Path::new(&song.path).exists());
    }

    #[test]
    fn typed_local_library_and_session_reads_keep_real_faults_distinct_from_cancellation() {
        use super::super::observation::{self, Stage};
        for corrupt in [false, true] {
            let fixture = Fixture::new();
            let (library, song) = fixture.library(
                "Music",
                "score.mid",
                if corrupt { b"MThd\0\0\0\x06\0" } else { SCORE },
            );
            let directory = library.directory().to_owned();
            let index = fs::read(directory.join("music.pnlib")).unwrap();
            let bytes = fs::read(&song.path).unwrap();
            let path = song.path.clone();
            for request in [
                Request::File {
                    path: path.clone(),
                    library: false,
                },
                Request::VerifiedFile {
                    path: path.clone(),
                    digest: song.digest,
                },
                Request::Session {
                    directory: directory.clone(),
                    choice: choice(&song, 0),
                },
                Request::Saved {
                    library: library.clone(),
                    song: song.clone(),
                },
            ] {
                let cancel = Arc::new(AtomicBool::new(false));
                let stop = cancel.clone();
                let _observer = observation::watch(&path, move |stage| {
                    if matches!(stage, Stage::Decoding) {
                        // The actual decoder has been admitted. Cancellation
                        // at that boundary must not reclassify its own fault.
                        stop.store(true, Ordering::Release);
                    }
                });
                let error = request.read_typed(&cancel).err().unwrap();
                if corrupt {
                    assert!(
                        matches!(error, OperationError::Fault(ref message) if message.contains("обрывается"))
                    );
                } else {
                    assert_eq!(error, OperationError::Cancelled);
                }
                assert_eq!(fs::read(&path).unwrap(), bytes);
                assert_eq!(fs::read(directory.join("music.pnlib")).unwrap(), index);
            }
        }
    }

    #[test]
    fn midi_import_defaults_are_captured_once_and_saved_arrangement_is_not_rebased() {
        use crate::midi_import_settings::{Settings, Store as SettingsStore};
        let fixture = Fixture::new();
        let path = fixture.0.join("import.mid");
        fs::write(&path, SCORE).unwrap();
        let store = SettingsStore::new(fixture.0.join(crate::midi_import_settings::NAME));
        let start = store.load().unwrap();
        let first = store
            .save(
                Settings {
                    automatic: false,
                    octave: 1,
                },
                &start,
                None,
            )
            .unwrap();
        let captured = store.load().unwrap().settings;
        store
            .save(
                Settings {
                    automatic: false,
                    octave: -1,
                },
                &first,
                None,
            )
            .unwrap();
        let (mut loaded, applied) = Request::File {
            path: path.clone(),
            library: false,
        }
        .read_with_import(Ok(captured), &RUN)
        .unwrap();
        assert_eq!(applied.unwrap().octave, 1);
        assert_eq!(loaded.loaded.digest, sha256(SCORE));
        let Input::Score(book) = &mut loaded.loaded.input else {
            panic!("expected score")
        };
        assert!(book.dirty());
        assert!(book.export_note.as_ref().unwrap().contains("+1 октав"));
        assert_eq!(book.project.bytes(), SCORE);
        assert!(
            book.project
                .song()
                .notes
                .iter()
                .zip(&book.project.original().notes)
                .all(|(a, b)| a.pitch
                    == if b.channel == 9 {
                        b.pitch
                    } else {
                        b.pitch + 12
                    })
        );
        let expected = book.project.song().clone();
        assert!(book.can_undo());
        assert!(!book.can_redo());
        let undo = book.prepare_update(0x5a).unwrap().unwrap();
        book.publish(undo);
        assert!(!book.can_undo());
        assert!(book.can_redo());
        assert!(book.prepare_update(0x5a).unwrap().is_none());
        assert_eq!(book.project.song(), book.project.original());
        assert!(book.project.mix().is_empty());
        assert!(!book.saved && !book.dirty());
        assert_eq!(book.project.bytes(), SCORE);
        let redo = book.prepare_update(0x59).unwrap().unwrap();
        book.publish(redo);
        assert!(book.can_undo());
        assert!(!book.can_redo());
        assert!(book.prepare_update(0x59).unwrap().is_none());
        assert_eq!(book.project.song(), &expected);
        assert!(!book.saved && book.dirty());
        assert_eq!(book.project.bytes(), SCORE);
        book.save().unwrap();
        let saved = fs::read(path.with_extension("pianino")).unwrap();
        let (reopened, applied) = Request::File {
            path: path.with_extension("pianino"),
            library: false,
        }
        .read_with_import(Err("profile damaged"), &RUN)
        .unwrap();
        assert!(applied.is_none());
        let Input::Score(book) = reopened.loaded.input else {
            panic!("expected score")
        };
        assert_eq!(book.project.song(), &expected);
        assert!(book.saved && !book.dirty());
        assert_eq!(book.project.bytes(), SCORE);
        assert_eq!(fs::read(path.with_extension("pianino")).unwrap(), saved);
        let (_, next) = Request::File {
            path: path.clone(),
            library: false,
        }
        .read_with_import(Ok(store.load().unwrap().settings), &RUN)
        .unwrap();
        assert_eq!(next.unwrap().octave, -1);
        assert_eq!(fs::read(path).unwrap(), SCORE);
    }

    #[test]
    fn zero_manual_and_automatic_import_do_not_create_an_undo_step() {
        use crate::midi_import_settings::Settings;
        let fixture = Fixture::new();
        let path = fixture.0.join("center.mid");
        let midi =
            b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x50\x60\x80\x3c\0\0\xff\x2f\0";
        fs::write(&path, midi).unwrap();
        for settings in [
            Settings::default(),
            Settings {
                automatic: true,
                octave: 3,
            },
        ] {
            let (loaded, applied) = Request::File {
                path: path.clone(),
                library: false,
            }
            .read_with_import(Ok(settings), &RUN)
            .unwrap();
            assert_eq!(
                applied.map(|value| value.octave),
                settings.automatic.then_some(0)
            );
            let Input::Score(book) = loaded.loaded.input else {
                panic!("expected score")
            };
            assert_eq!(book.project.song(), book.project.original());
            assert_eq!(book.project.bytes(), midi);
            assert!(book.project.mix().is_empty());
            assert!(!book.can_undo() && !book.can_redo());
            assert!(book.prepare_update(0x5a).unwrap().is_none());
            assert!(book.prepare_update(0x59).unwrap().is_none());
            assert!(!book.saved && !book.dirty());
        }
        assert_eq!(fs::read(path).unwrap(), midi);
    }

    #[test]
    fn recognition_library_and_session_keep_their_exact_notes_despite_import_defaults() {
        use crate::midi_import_settings::Settings;
        let fixture = Fixture::new();
        let (library, song) = fixture.library("Music", "score.mid", SCORE);
        let directory = library.directory().to_owned();
        let input = pianino_midi::Project::new(SCORE).unwrap();
        let defaults = Settings {
            automatic: false,
            octave: 2,
        };
        for request in [
            Request::File {
                path: song.path.clone(),
                library: true,
            },
            Request::VerifiedFile {
                path: song.path.clone(),
                digest: song.digest,
            },
            Request::Session {
                directory,
                choice: choice(&song, 0),
            },
            Request::Saved { library, song },
        ] {
            let (loaded, applied) = request.read_with_import(Ok(defaults), &RUN).unwrap();
            assert!(applied.is_none());
            let Input::Score(book) = loaded.loaded.input else {
                panic!("expected score")
            };
            assert_eq!(book.project.song(), input.song());
            assert!(book.project.mix().is_empty());
            assert!(!book.dirty());
        }
    }

    #[test]
    fn legacy_and_text_open_even_with_bad_import_profile_but_raw_midi_refuses_it() {
        let fixture = Fixture::new();
        for (name, data) in [
            (
                "legacy.autoplay",
                include_bytes!("../../../../../fixtures/t05-dusk.autoplay").as_slice(),
            ),
            ("draft.txt", b"q [we".as_slice()),
        ] {
            let path = fixture.0.join(name);
            fs::write(&path, data).unwrap();
            let (_, applied) = Request::File {
                path: path.clone(),
                library: false,
            }
            .read_with_import(Err("profile damaged"), &RUN)
            .unwrap();
            assert!(applied.is_none());
            assert_eq!(fs::read(path).unwrap(), data);
        }
        let path = fixture.0.join("raw.mid");
        fs::write(&path, SCORE).unwrap();
        let error = Request::File {
            path: path.clone(),
            library: false,
        }
        .read_with_import(Err("profile damaged"), &RUN)
        .err()
        .unwrap();
        assert_eq!(error, "profile damaged");
        assert_eq!(fs::read(path).unwrap(), SCORE);
    }
}
