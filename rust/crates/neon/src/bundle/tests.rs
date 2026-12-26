use super::*;
use pianino_midi::project_file::writing::{Draft, encode_loose};
const MIDI: &[u8] = include_bytes!("../../../../fixtures/neon-etude.mid");
static GO: AtomicBool = AtomicBool::new(false);

fn vocal_for(lib: &Library, path: &Path) -> Binding {
    let song = &lib.songs()[0];
    Binding::attach(
        SongIdentity {
            id: song.id,
            digest: song.digest,
        },
        path.to_owned(),
        pianino_neon::acapella::binding::Settings {
            enabled: true,
            volume: 43,
            offset_ms: -1327,
            normalize: true,
        },
        &GO,
    )
    .unwrap()
}

#[test]
fn vocal_library_transfer_preserves_metadata_remaps_ids_and_requires_exact_relink() {
    let f = Temp::new();
    let mut src = f.source();
    let audio = f.0.join("Исходный вокал.wav");
    fs::write(&audio, b"bounded original audio identity").unwrap();
    let binding = vocal_for(&src, &audio);
    let original = binding.portable().unwrap();
    let source_store = VocalStore::new(&src.directory().join("P09"));
    source_store.save(&binding, None).unwrap();
    fs::write(
        src.directory().join("P09/PRIVATE-DEVICE-PROFILE"),
        b"private-endpoint-and-voice-key",
    )
    .unwrap();
    // Missing external audio does not erase previously verified metadata.
    fs::remove_file(&audio).unwrap();
    let plan = export(&src, None, f.zip(), &GO).unwrap();
    assert_eq!(plan.summary.vocals, 1);
    assert!(plan.summary.details().contains("Neon 3"));
    plan.apply(&mut src).unwrap();
    let archive = zip::read(&fs::read(f.zip()).unwrap()).unwrap();
    let manifest = manifest::parse(&archive["library.json"]).unwrap();
    assert_eq!(manifest.tracks[0].vocal.as_ref(), Some(&original));
    for data in archive.values() {
        assert!(
            !data
                .windows(audio.to_str().unwrap().len())
                .any(|w| w == audio.to_str().unwrap().as_bytes())
        );
        assert!(
            !data
                .windows(b"private-endpoint-and-voice-key".len())
                .any(|w| w == b"private-endpoint-and-voice-key")
        );
        assert!(data != b"bounded original audio identity");
    }
    let mut target = f.target();
    let unrelated = f.0.join("Ранее добавлено.txt");
    fs::write(&unrelated, b"q e t").unwrap();
    target.add(vec![(unrelated, sha256(b"q e t"))]).unwrap();
    let result = import(&target, f.zip(), &GO)
        .unwrap()
        .apply(&mut target)
        .unwrap();
    assert!(!result.incomplete());
    let song = target
        .songs()
        .iter()
        .find(|song| song.digest == binding.song().digest)
        .unwrap();
    let identity = SongIdentity {
        id: song.id,
        digest: song.digest,
    };
    assert_ne!(identity.id, binding.song().id);
    let store = VocalStore::new(&target.directory().join("P09"));
    let pending = store.load(identity).unwrap().unwrap();
    assert!(pending.needs_relink() && pending.verify(&GO).is_err());
    assert_eq!(pending.portable().unwrap(), original);
    assert_eq!(pending.path(), Path::new("Исходный вокал.wav"));
    let again = f.0.join("До выбора файла.zip");
    export(&target, None, again.clone(), &GO)
        .unwrap()
        .apply(&mut target)
        .unwrap();
    let second = zip::read(&fs::read(again).unwrap()).unwrap();
    assert_eq!(
        manifest::parse(&second["library.json"])
            .unwrap()
            .tracks
            .iter()
            .find(|track| track.digest == identity.digest)
            .unwrap()
            .vocal
            .as_ref(),
        Some(&original)
    );
    let chosen = f.0.join("Вокал с другого компьютера.wav");
    fs::write(&chosen, b"different audio with same display purpose").unwrap();
    let mut linked = pending.clone();
    assert!(linked.relocate(chosen.clone(), &GO).is_err());
    assert_eq!(linked, pending);
    fs::write(&chosen, b"bounded original audio identity").unwrap();
    linked.relocate(chosen, &GO).unwrap();
    assert!(!linked.needs_relink());
    assert_eq!(linked.settings, original.settings);
    store.save(&linked, Some(&pending)).unwrap();
    // Reimport never detaches a local path or replaces local preferences.
    let repeated = import(&target, f.zip(), &GO).unwrap();
    assert!(
        repeated
            .summary
            .rows
            .iter()
            .any(|row| row.contains("местные параметры"))
    );
    repeated.apply(&mut target).unwrap();
    assert_eq!(store.load(identity).unwrap(), Some(linked.clone()));
    // A removed attachment must not return from the archived .info descriptor.
    store.remove(&linked).unwrap();
    let removed = f.0.join("После удаления.zip");
    export(&target, None, removed.clone(), &GO)
        .unwrap()
        .apply(&mut target)
        .unwrap();
    let removed = zip::read(&fs::read(removed).unwrap()).unwrap();
    assert!(
        manifest::parse(&removed["library.json"])
            .unwrap()
            .tracks
            .iter()
            .all(|track| track.vocal.is_none())
    );
}

#[test]
fn vocal_transfer_into_existing_song_reports_write_failure_and_retries_without_replacing_audio() {
    let f = Temp::new();
    let mut src = f.source();
    let audio = f.0.join("voice.ogg");
    fs::write(&audio, b"known-small-audio").unwrap();
    let binding = vocal_for(&src, &audio);
    VocalStore::new(&src.directory().join("P09"))
        .save(&binding, None)
        .unwrap();
    let selected = src.songs()[0].clone();
    export(&src, Some(&[selected.id]), f.zip(), &GO)
        .unwrap()
        .apply(&mut src)
        .unwrap();
    let mut target = f.target();
    target
        .add(vec![(selected.path.clone(), selected.digest)])
        .unwrap();
    let blocked = target.directory().join("P09");
    // The parent is deliberately unwritable as a directory. Preview must
    // report read errors rather than silently omit a malformed local store.
    fs::write(&blocked, b"keep me").unwrap();
    assert!(import(&target, f.zip(), &GO).is_err());
    fs::remove_file(&blocked).unwrap();
    let plan = import(&target, f.zip(), &GO).unwrap();
    fs::write(&blocked, b"created after review").unwrap();
    // A readable absent P09 at review became inaccessible: fail before commit.
    assert!(plan.apply(&mut target).is_err());
    fs::remove_file(&blocked).unwrap();
    let plan = import(&target, f.zip(), &GO).unwrap();
    // A competing writer's stage blocks publication without being removed.
    let song = &target.songs()[0];
    let identity = SongIdentity {
        id: song.id,
        digest: song.digest,
    };
    let store = VocalStore::new(&target.directory().join("P09"));
    let dir = target.directory().join("P09/vocals.v1");
    fs::create_dir_all(&dir).unwrap();
    let stage = dir.join(format!(
        "{:016x}-{}.writing",
        identity.id,
        hex(&identity.digest)
    ));
    fs::write(&stage, b"another writer").unwrap();
    let before_zip = fs::read(f.zip()).unwrap();
    let report = plan.apply(&mut target).unwrap();
    assert!(report.incomplete());
    assert!(
        report
            .rows
            .iter()
            .any(|row| row.contains("Сбой (акапелла)"))
    );
    assert!(target.sets().is_empty());
    assert_eq!(fs::read(&stage).unwrap(), b"another writer");
    assert_eq!(store.load(identity).unwrap(), None);
    fs::remove_file(stage).unwrap();
    let done = report.retry(&mut target, &GO).unwrap();
    assert!(!done.incomplete());
    assert_eq!(target.songs().len(), 1);
    assert_eq!(target.sets().len(), 1);
    assert_eq!(
        store.load(identity).unwrap().unwrap().portable().unwrap(),
        binding.portable().unwrap()
    );
    assert_eq!(fs::read(f.zip()).unwrap(), before_zip);
    assert_eq!(fs::read(audio).unwrap(), b"known-small-audio");
}

#[test]
fn vocal_plan_does_not_overwrite_attachment_created_after_preview() {
    let f = Temp::new();
    let mut src = f.source();
    let audio = f.0.join("voice.mp3");
    fs::write(&audio, b"voice identity").unwrap();
    let binding = vocal_for(&src, &audio);
    VocalStore::new(&src.directory().join("P09"))
        .save(&binding, None)
        .unwrap();
    let selected = src.songs()[0].clone();
    export(&src, Some(&[selected.id]), f.zip(), &GO)
        .unwrap()
        .apply(&mut src)
        .unwrap();
    let mut target = f.target();
    target.add(vec![(selected.path, selected.digest)]).unwrap();
    let plan = import(&target, f.zip(), &GO).unwrap();
    let mut local = vocal_for(&target, &audio);
    local.settings.volume = 76;
    let store = VocalStore::new(&target.directory().join("P09"));
    store.save(&local, None).unwrap();
    assert!(plan.apply(&mut target).unwrap_err().contains("изменилась"));
    assert_eq!(store.load(local.song()).unwrap(), Some(local.clone()));
    assert!(target.sets().is_empty());
    import(&target, f.zip(), &GO)
        .unwrap()
        .apply(&mut target)
        .unwrap();
    assert_eq!(store.load(local.song()).unwrap(), Some(local));
}

#[test]
fn restored_removed_song_keeps_its_local_vocal_and_completes_collections() {
    let f = Temp::new();
    let mut src = f.source();
    let audio = f.0.join("voice.mp3");
    fs::write(&audio, b"voice identity").unwrap();
    let binding = vocal_for(&src, &audio);
    VocalStore::new(&src.directory().join("P09"))
        .save(&binding, None)
        .unwrap();
    let selected = src.songs()[0].clone();
    export(&src, Some(&[selected.id]), f.zip(), &GO)
        .unwrap()
        .apply(&mut src)
        .unwrap();
    let mut target = f.target();
    target.add(vec![(selected.path, selected.digest)]).unwrap();
    let mut local = vocal_for(&target, &audio);
    local.settings.volume = 27;
    let store = VocalStore::new(&target.directory().join("P09"));
    store.save(&local, None).unwrap();
    target.remove(&[local.song().id]).unwrap();
    let plan = import(&target, f.zip(), &GO).unwrap();
    assert!(plan.summary.rows[0].contains("местные параметры"));
    let result = plan.apply(&mut target).unwrap();
    assert!(!result.incomplete());
    assert_eq!(target.songs()[0].id, local.song().id);
    assert_eq!(target.sets().len(), 1);
    assert_eq!(store.load(local.song()).unwrap(), Some(local));
}
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Temp {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("pn-zip-{}", token()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn target(&self) -> Library {
        Library::open(self.0.join("Приём")).unwrap()
    }
    fn zip(&self) -> PathBuf {
        self.0.join("Все.pianino.zip")
    }
    fn source(&self) -> Library {
        let mut lib = Library::open(self.0.join("Отправка")).unwrap();
        let draft = encode_loose(&Draft {
            dialect: pianino_midi::project_file::writing::Dialect::StudioV1,
            text: "[ad".into(),
            anchor: 3,
            caret: 1,
            top: 0,
            resume: true,
        })
        .unwrap();
        let data = [
            ("Один.mid", MIDI),
            ("Набросок.txt", &b"q [qw"[..]),
            ("Правки.pianino", &draft),
        ];
        lib.add(
            data.into_iter()
                .map(|(name, bytes)| {
                    let path = self.0.join(name);
                    fs::write(&path, bytes).unwrap();
                    (path, sha256(bytes))
                })
                .collect(),
        )
        .unwrap();
        let ids = lib.songs().iter().map(|s| s.id).collect::<Vec<_>>();
        lib.create_set("Сцена", &ids).unwrap();
        lib.create_set("Ещё пусто", &[]).unwrap();
        lib.favorite(&ids[..2], true).unwrap();
        lib.verify(&ids[2..], true).unwrap();
        lib
    }
    fn ready(&self) -> Library {
        let mut src = self.source();
        let plan = export(&src, None, self.zip(), &GO).unwrap();
        assert!(plan.summary.native && !self.zip().exists());
        plan.apply(&mut src).unwrap();
        self.target()
    }
}
#[test]
fn mixed_archive_preserves_unfinished_text_selected_draft_and_local_metadata() {
    let f = Temp::new();
    let mut target = f.ready();
    let plan = import(&target, f.zip(), &GO).unwrap();
    assert!(!target.directory().exists());
    let result = plan.apply(&mut target).unwrap();
    assert_eq!(
        (result.count, result.sets, result.added, result.new_sets),
        (3, 2, 3, 2)
    );
    assert!(
        result.heading().ends_with(&format!("{} Б", result.bytes))
            && result.details().contains("Новых")
    );
    let mut target = f.target();
    assert_eq!(target.songs().len(), 3);
    for s in target.songs() {
        assert!(s.path.starts_with(target.directory()));
        let name = format!(
            "{}.{}",
            s.title,
            s.path.extension().unwrap().to_str().unwrap()
        );
        assert_eq!(
            fs::read(&s.path).unwrap(),
            fs::read(f.0.join(name)).unwrap()
        );
    }
    let copy = f.0.join("Обратно.zip");
    export(&target, None, copy.clone(), &GO)
        .unwrap()
        .apply(&mut target)
        .unwrap();
    assert_eq!(fs::read(copy).unwrap(), fs::read(f.zip()).unwrap());
    let id = target.songs()[1].id;
    target.rename(id, "Моя версия").unwrap();
    let index = target.directory().join("music.pnlib");
    let before = fs::read(&index).unwrap();
    let report = import(&target, f.zip(), &GO)
        .unwrap()
        .apply(&mut target)
        .unwrap();
    assert_eq!((report.added, report.existing, report.conflicts), (0, 3, 1));
    assert_eq!(before, fs::read(&index).unwrap());
    assert_eq!(target.songs()[1].title, "Моя версия");
    assert_eq!(fs::read_dir(target.directory()).unwrap().count(), 3);
    assert_eq!(
        fs::read(target.directory().join("music.pnlib.lease")).unwrap(),
        b""
    );
    let text = f.0.join("Результат.txt");
    assert!(report.save_report(&f.zip()).is_err());
    report.save_report(&text).unwrap();
    assert!(report.save_report(&text).is_err());
    assert!(
        fs::read_to_string(text)
            .unwrap()
            .contains("приоритет местных правок")
    );
}
#[test]
fn projection_includes_only_present_members_in_view_order() {
    let f = Temp::new();
    let mut lib = f.source();
    let ids = [lib.songs()[2].id, lib.songs()[0].id];
    let plan = export(&lib, Some(&ids), f.zip(), &GO).unwrap();
    assert_eq!((plan.summary.count, plan.summary.sets), (2, 1));
    assert!(plan.summary.rows[0].contains("Правки"));
    assert!(plan.summary.rows[1].contains("Один"));
    assert!(export(&lib, Some(&[]), f.zip(), &GO).is_err());
    plan.apply(&mut lib).unwrap();
    let mut dest = f.target();
    import(&dest, f.zip(), &GO)
        .unwrap()
        .apply(&mut dest)
        .unwrap();
    assert_eq!(dest.sets()[0].members.len(), 2);
    assert!(dest.checked(dest.songs()[0].id));
    assert!(dest.songs()[1].favorite);
}
#[test]
fn cancelled_checks_stale_sources_and_occupied_destination_leave_user_files_alone() {
    let f = Temp::new();
    let mut lib = f.source();
    let stop = AtomicBool::new(true);
    assert!(export(&lib, None, f.zip(), &stop).is_err());
    let plan = export(&lib, None, f.zip(), &GO).unwrap();
    fs::write(f.zip(), b"Other work").unwrap();
    assert!(plan.apply(&mut lib).is_err());
    assert_eq!(fs::read(f.zip()).unwrap(), b"Other work");
    fs::remove_file(f.zip()).unwrap();
    let path = &lib.songs()[2].path;
    fs::write(path, b"later").unwrap();
    assert!(export(&lib, None, f.zip(), &GO).is_err());
    fs::remove_file(path).unwrap();
    assert!(export(&lib, None, f.zip(), &GO).is_err());
    assert!(!f.zip().exists());
}
#[test]
fn replaced_archive_and_correct_crc_with_wrong_digest_both_rejected() {
    let f = Temp::new();
    let mut lib = f.ready();
    assert!(import(&lib, f.zip(), &AtomicBool::new(true)).is_err());
    let plan = import(&lib, f.zip(), &GO).unwrap();
    let mut files = zip::read(&fs::read(f.zip()).unwrap()).unwrap();
    *files
        .iter_mut()
        .find(|(k, _)| k.ends_with(".txt"))
        .unwrap()
        .1 = b"q [qs".to_vec();
    fs::write(f.zip(), zip::write(&files).unwrap()).unwrap();
    assert!(plan.apply(&mut lib).is_err());
    assert!(import(&lib, f.zip(), &GO).is_err());
    assert!(!lib.directory().exists() && lib.songs().is_empty());
}
#[test]
fn interrupted_index_write_and_concurrent_edit_remove_only_staged_music() {
    let f = Temp::new();
    let mut lib = f.ready();
    let dir = lib.directory().to_owned();
    fs::create_dir(&dir).unwrap();
    let writing = dir.join("music.pnlib.writing");
    let plan = import(&lib, f.zip(), &GO).unwrap();
    fs::write(&writing, b"in progress").unwrap();
    assert!(plan.apply(&mut lib).is_err());
    // The ordinary persistent lease also protects destructive rollback.
    // No imported song or sidecar may survive this unclaimed failed attempt.
    assert_eq!(
        fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<std::collections::BTreeSet<_>>(),
        std::collections::BTreeSet::from([writing.clone(), dir.join("music.pnlib.lease")])
    );
    assert_eq!(fs::read(dir.join("music.pnlib.lease")).unwrap(), b"");
    assert_eq!(fs::read(&writing).unwrap(), b"in progress");
    fs::remove_file(writing).unwrap();
    let plan = import(&lib, f.zip(), &GO).unwrap();
    let mut second = f.target();
    second.create_set("Другой процесс", &[]).unwrap();
    assert!(plan.apply(&mut lib).is_err());
    assert!(lib.songs().is_empty());
    assert_eq!(f.target().sets()[0].title, "Другой процесс");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    assert_eq!(fs::read(dir.join("music.pnlib.lease")).unwrap(), b"");
}

#[test]
fn independent_library_and_collection_orders_survive_export_and_local_reordering() {
    let f = Temp::new();
    let mut lib = f.source();
    let id = lib.songs()[1].id;
    let set = Some(lib.sets()[0].id);
    lib.shift_song(None, id, false).unwrap();
    lib.shift_song(set, id, true).unwrap();
    let titles = |lib: &Library, set: Option<Id>| {
        lib.ordered_ids(set)
            .into_iter()
            .map(|id| {
                lib.songs()
                    .iter()
                    .find(|s| s.id == id)
                    .unwrap()
                    .title
                    .clone()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(titles(&lib, None), ["Набросок", "Один", "Правки"]);
    assert_eq!(titles(&lib, set), ["Один", "Правки", "Набросок"]);
    export(&lib, None, f.zip(), &GO)
        .unwrap()
        .apply(&mut lib)
        .unwrap();
    let mut dest = f.target();
    import(&dest, f.zip(), &GO)
        .unwrap()
        .apply(&mut dest)
        .unwrap();
    let mut dest = f.target();
    let group = Some(dest.sets()[0].id);
    assert_eq!(titles(&dest, None), titles(&lib, None));
    assert_eq!(titles(&dest, group), titles(&lib, set));
    let path = f.0.join("Копия.zip");
    export(&dest, None, path.clone(), &GO)
        .unwrap()
        .apply(&mut dest)
        .unwrap();
    assert_eq!(fs::read(path).unwrap(), fs::read(f.zip()).unwrap());
    let first = dest.ordered_ids(group)[0];
    dest.shift_song(group, first, true).unwrap();
    let before = fs::read(dest.directory().join("music.pnlib")).unwrap();
    import(&dest, f.zip(), &GO)
        .unwrap()
        .apply(&mut dest)
        .unwrap();
    assert_eq!(titles(&dest, group), ["Правки", "Один", "Набросок"]);
    assert_eq!(
        before,
        fs::read(dest.directory().join("music.pnlib")).unwrap()
    );
}

#[test]
fn preview_sizes_do_not_round_small_archives_to_zero() {
    for (bytes, size) in [
        (1, "1 Б"),
        (3872, "3872 Б"),
        (MIB - 1, "1048575 Б"),
        (MIB, "1,00 МиБ"),
        (MIB + MIB / 4, "1,25 МиБ"),
    ] {
        let s = Summary {
            bytes,
            ..Summary::default()
        };
        assert!(s.heading().ends_with(size));
    }
}

#[test]
fn archive_read_hashes_exact_bytes_and_stops_before_returning_a_prefix() {
    let bytes = vec![0x31u8; 200_000];
    let stop = AtomicBool::new(false);
    let (read, hash) = read_archive_from(&bytes[..], 0, bytes.len(), &stop).unwrap();
    assert_eq!(read, bytes);
    assert_eq!(hash, sha256(&bytes));
    assert_eq!(
        read_archive_from(&bytes[..], 0, bytes.len() - 1, &stop).unwrap_err(),
        SIZE
    );

    struct CancelReader<'a> {
        bytes: &'a [u8],
        stop: &'a AtomicBool,
        reads: usize,
    }

    impl Read for CancelReader<'_> {
        fn read(&mut self, dst: &mut [u8]) -> std::io::Result<usize> {
            let n = self.bytes.read(dst)?;
            self.reads += 1;
            if self.reads == 2 {
                self.stop.store(true, Ordering::Release);
            }
            Ok(n)
        }
    }

    let reader = CancelReader {
        bytes: &bytes,
        stop: &stop,
        reads: 0,
    };
    assert_eq!(
        read_archive_from(reader, bytes.len(), bytes.len(), &stop).unwrap_err(),
        "Проверка отменена."
    );
}

#[test]
fn cancelled_migration_returns_before_reading_archive_and_never_writes() {
    let f = Temp::new();
    let lib = f.target();
    let stop = AtomicBool::new(true);
    let unparsed = b"this source must never be decoded after cancellation";
    assert_eq!(
        verify_migrated(&lib, unparsed, &stop).unwrap_err(),
        "Проверка отменена."
    );
    assert_eq!(
        verify_initial(&lib, unparsed, &stop).unwrap_err(),
        "Проверка отменена."
    );
    assert!(!lib.directory().exists());
    assert!(!f.zip().exists());
    assert_ne!(
        verify_initial(&lib, unparsed, &GO).unwrap_err(),
        "Проверка отменена."
    );
}

#[test]
fn source_read_error_is_not_relabelled_when_stop_arrives_during_read() {
    struct FailedRead<'a>(&'a AtomicBool);
    impl Read for FailedRead<'_> {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            self.0.store(true, Ordering::Release);
            Err(std::io::ErrorKind::PermissionDenied.into())
        }
    }
    let stop = AtomicBool::new(false);
    assert_eq!(
        read_archive_from(FailedRead(&stop), 0, 4096, &stop).unwrap_err(),
        IO
    );
    assert!(stop.load(Ordering::Acquire));
}

#[test]
fn streamed_publication_preserves_existing_destination_and_cleans_owned_stage() {
    let f = Temp::new();
    let target = f.0.join("stream.zip");
    let before: std::collections::BTreeSet<_> = fs::read_dir(&f.0)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert!(
        publish_with(&target, |file| {
            file.write_all(b"partial").unwrap();
            Err("fixture write refusal".into())
        })
        .is_err()
    );
    assert!(!target.exists());
    let after: std::collections::BTreeSet<_> = fs::read_dir(&f.0)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(before, after);
    fs::write(&target, b"protected").unwrap();
    assert!(
        publish_with(&target, |file| {
            file.write_all(b"complete candidate").map_err(|_| IO.into())
        })
        .is_err()
    );
    assert_eq!(fs::read(&target).unwrap(), b"protected");
    assert_eq!(fs::read_dir(&f.0).unwrap().count(), before.len() + 1);
}

#[test]
fn hash_only_confirmation_uses_the_same_bound_and_no_prefix_authority() {
    let f = Temp::new();
    let path = f.0.join("authority.zip");
    let bytes = vec![0x71u8; 300_000];
    fs::write(&path, &bytes).unwrap();
    let stop = AtomicBool::new(false);
    assert_eq!(hash_archive(&path, &stop).unwrap(), sha256(&bytes));
    assert_eq!(
        bounded_archive_hash(&bytes[..], bytes.len() - 1, &stop, |_| Ok(())).unwrap_err(),
        SIZE
    );
    let mut changed = bytes.clone();
    changed[200_000] ^= 1;
    fs::write(&path, &changed).unwrap();
    assert_ne!(hash_archive(&path, &stop).unwrap(), sha256(&bytes));
    assert!(hash_archive(&f.0, &stop).is_err());
    stop.store(true, Ordering::Release);
    assert_eq!(
        hash_archive(&path, &stop).unwrap_err(),
        "Проверка отменена."
    );
}

#[test]
fn archive_commit_refuses_changed_reused_sources_without_partial_groups() {
    let f = Temp::new();
    let mut target = f.ready();
    let source = f.0.join("Один.mid");
    let digest = sha256(&fs::read(&source).unwrap());
    target.add(vec![(source.clone(), digest)]).unwrap();
    target.rename(1, "Местное имя").unwrap();
    let plan = import(&target, f.zip(), &GO).unwrap();
    let index = target.directory().join("music.pnlib");
    let before = fs::read(&index).unwrap();
    fs::write(&source, b"changed after preview").unwrap();
    assert!(plan.apply(&mut target).is_err());
    assert_eq!(fs::read(&index).unwrap(), before);
    assert_eq!(target.songs().len(), 1);
    assert!(target.sets().is_empty());
    assert_eq!(target.songs()[0].title, "Местное имя");
    assert_eq!(fs::read(&source).unwrap(), b"changed after preview");
    assert_eq!(fs::read_dir(target.directory()).unwrap().count(), 2);
    assert_eq!(
        fs::read(target.directory().join("music.pnlib.lease")).unwrap(),
        b""
    );
    fs::write(&source, MIDI).unwrap();
    import(&target, f.zip(), &GO)
        .unwrap()
        .apply(&mut target)
        .unwrap();
    assert_eq!(target.songs().len(), 3);
    assert_eq!(target.sets().len(), 2);
    assert_eq!(target.songs()[0].title, "Местное имя");
}

#[test]
fn archive_rollback_retains_replaced_output_and_refuses_false_writer_success() {
    let f = Temp::new();
    let mut target = f.ready();
    let mut replaced = None;
    let result = import(&target, f.zip(), &GO)
        .unwrap()
        .apply_with(&mut target, |path, bytes| {
            create(path, bytes)?;
            if replaced.is_none() {
                fs::write(path, b"external replacement").unwrap();
                replaced = Some(path.to_owned());
            }
            Ok(())
        });
    let error = result.unwrap_err();
    assert!(error.contains("Часть подготовленных файлов сохранена"));
    assert!(target.songs().is_empty());
    assert!(target.sets().is_empty());
    assert!(!target.directory().join("music.pnlib").exists());
    let path = replaced.unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"external replacement");
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    // A distinct explicit import can succeed; the protected replacement
    // in the earlier stage is never mistaken for its new song.
    import(&target, f.zip(), &GO)
        .unwrap()
        .apply(&mut target)
        .unwrap();
    assert_eq!(target.songs().len(), 3);
    assert_eq!(fs::read(path).unwrap(), b"external replacement");
}

#[test]
fn archive_rollback_keeps_files_adopted_by_another_published_library() {
    for removed in [false, true] {
        let f = Temp::new();
        let mut target = f.ready();
        let mut adopted = None;
        let mut index = None;
        let mut installed = Vec::new();
        let result =
            import(&target, f.zip(), &GO)
                .unwrap()
                .apply_with(&mut target, |path, bytes| {
                    create(path, bytes)?;
                    installed.push((path.to_owned(), bytes.to_vec()));
                    if adopted.is_none() && ext(path, "mid") {
                        let mut other = f.target();
                        other.add(vec![(path.to_owned(), sha256(bytes))]).unwrap();
                        other.rename(1, "Принято другим окном").unwrap();
                        if removed {
                            other.remove(&[1]).unwrap();
                        }
                        index = Some(fs::read(other.directory().join("music.pnlib")).unwrap());
                        adopted = Some((path.to_owned(), bytes.to_vec()));
                    }
                    Ok(())
                });
        assert!(result.is_err());
        let (path, bytes) = adopted.unwrap();
        assert_eq!(
            fs::read(&path).unwrap(),
            bytes,
            "rollback must retain a file adopted by an active or removed row"
        );
        // All the imported sidecars share the retained song's directory.
        // Keeping just its main bytes would still detach metadata/assets.
        for (path, bytes) in installed {
            assert_eq!(fs::read(path).unwrap(), bytes);
        }
        assert_eq!(
            fs::read(target.directory().join("music.pnlib")).unwrap(),
            index.unwrap()
        );
        let mut reopened = f.target();
        if removed {
            reopened.undo().unwrap();
        }
        assert_eq!(reopened.songs()[0].title, "Принято другим окном");
        assert_eq!(reopened.songs()[0].path, path);
        assert_eq!(fs::read(&reopened.songs()[0].path).unwrap(), bytes);
    }
}
