//! Command 38. The numbers refer to the import repair checks in 3.18.7.
use super::*;
use crate::library::TagEdit;
use std::time::{Duration, SystemTime};

static GO: AtomicBool = AtomicBool::new(false);
const SONGS: [(&str, &[u8]); 3] = [
    ("Утро", b"q [qw"),
    ("Полдень", b"e [er"),
    ("Вечер", b"t [ty"),
];

// Check names and timestamps too. Recreating an identical music file would
// otherwise pass the digest and duplicate-count checks.
type FilesOnDisk = BTreeMap<PathBuf, (SystemTime, [u8; 32])>;
fn inventory(dir: &Path) -> FilesOnDisk {
    let mut files = FilesOnDisk::new();
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            files.extend(inventory(&path));
        } else {
            let modified = entry.metadata().unwrap().modified().unwrap();
            files.insert(path.clone(), (modified, sha256(&fs::read(path).unwrap())));
        }
    }
    files
}

struct Case {
    root: PathBuf,
    report: Summary,
    missing: PathBuf,
    expected: Vec<u8>,
}

impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Case {
    fn partial(groups: bool) -> Self {
        let root = std::env::temp_dir().join(format!("pn-retry-{}", token()));
        fs::create_dir(&root).unwrap();
        let mut sender = Library::open(root.join("Отправка")).unwrap();
        sender
            .add(
                SONGS
                    .into_iter()
                    .map(|(title, bytes)| {
                        let path = root.join(format!("{title}.txt"));
                        fs::write(&path, bytes).unwrap();
                        (path, sha256(bytes))
                    })
                    .collect(),
            )
            .unwrap();
        if groups {
            let first = sender.create_set("Сцена", &[1, 2]).unwrap();
            sender.shift_song(Some(first), 2, false).unwrap();
            // This set does not depend on the failed sidecar. It must still
            // be deferred with the other set, never committed separately.
            sender.create_set("Финал", &[3]).unwrap();
        }
        let zip = root.join("Музыка.zip");
        export(&sender, None, zip.clone(), &GO)
            .unwrap()
            .apply(&mut sender)
            .unwrap();
        let name = format!("{}.info", hex(&sha256(SONGS[1].1)));
        let case = Self::fail_file(root, zip, &name);
        assert_eq!(
            case.missing,
            case.open().songs()[1].path.with_extension("info")
        );
        case
    }

    fn fail_file(root: PathBuf, zip: PathBuf, name: &str) -> Self {
        let mut lib = Library::open(root.join("Приём")).unwrap();
        let mut failed = None;
        let report = import(&lib, zip, &GO)
            .unwrap()
            .apply_with(&mut lib, |path, bytes| {
                if path.file_name() == Some(name.as_ref()) {
                    assert!(failed.is_none());
                    failed = Some((path.to_owned(), bytes.to_vec()));
                    Err(IO.into())
                } else {
                    create(path, bytes)
                }
            })
            .unwrap();
        let (missing, expected) = failed.unwrap();
        assert!(report.incomplete() && !missing.exists());
        for path in inventory(lib.directory()).keys() {
            // Keep a large gap even on file systems with coarse time units.
            File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000))
                .unwrap();
        }
        Self {
            root,
            report,
            missing,
            expected,
        }
    }

    fn open(&self) -> Library {
        Library::open(self.root.join("Приём")).unwrap()
    }

    fn retry(&self) -> Summary {
        self.report.retry(&mut self.open(), &GO).unwrap()
    }
}

#[test]
fn pass_620_report_distinguishes_song_and_group_outcomes() {
    let case = Case::partial(true);
    let first = &case.report;
    assert_eq!(
        (first.count, first.added, first.sets, first.new_sets),
        (3, 3, 2, 0)
    );
    let done = case.retry();
    assert!(!done.incomplete());
    let path = case.root.join("Импорт.txt");
    first.save_report(&path).unwrap();
    let text = fs::read_to_string(path).unwrap();
    for title in ["Утро", "Полдень", "Вечер", "Сцена", "Финал"] {
        assert!(text.contains(title));
        let row = first.rows.iter().find(|s| s.contains(title)).unwrap();
        if matches!(title, "Полдень" | "Сцена" | "Финал") {
            let updated = done.rows.iter().find(|s| s.contains(title)).unwrap();
            assert_ne!(row, updated);
        }
    }
}

#[test]
fn pass_621_every_song_installed_once_and_all_groups_deferred() {
    let case = Case::partial(true);
    let lib = case.open();
    assert!(lib.sets().is_empty());
    assert_eq!(lib.songs().len(), 3);
    let files = inventory(lib.directory());
    for (song, (title, bytes)) in lib.songs().iter().zip(SONGS) {
        assert_eq!(song.title, title);
        assert_eq!(fs::read(&song.path).unwrap(), bytes);
        let digest = sha256(bytes);
        assert_eq!(
            files.values().filter(|(_, hash)| hash == &digest).count(),
            1
        );
        assert_eq!(song.path.with_extension("info").exists(), song.id != 2);
    }
}

#[test]
fn pass_622_retry_repairs_only_missing_sidecar_and_preserves_first_report() {
    let case = Case::partial(true);
    let rows = case.report.rows.clone();
    let dir = case.open().directory().to_owned();
    let mut before = inventory(&dir);
    let done = case.retry();
    assert!(!done.incomplete());
    assert!(case.report.incomplete());
    assert_eq!(case.report.rows, rows);
    assert_ne!(done.rows, rows);
    assert_eq!(fs::read(&case.missing).unwrap(), case.expected);
    let mut after = inventory(&dir);
    after.remove(&case.missing).unwrap();
    // Neon stores set membership in the same index as the songs.
    let index = dir.join("music.pnlib");
    assert_ne!(
        before.remove(&index).unwrap().1,
        after.remove(&index).unwrap().1
    );
    assert_eq!(before, after);
}

#[test]
fn pass_623_sidecar_only_retry_does_not_rewrite_index_or_music() {
    let case = Case::partial(false);
    let lib = case.open();
    let before = inventory(lib.directory());
    let done = case.retry();
    assert!(!done.incomplete());
    assert_eq!(case.open().songs(), lib.songs());
    let mut after = inventory(lib.directory());
    assert_eq!(
        after.remove(&case.missing).unwrap().1,
        sha256(&case.expected)
    );
    assert_eq!(after, before);
}

#[test]
fn pass_624_retry_keeps_manual_edits_and_commits_ordered_groups_together() {
    let case = Case::partial(true);
    let mut lib = case.open();
    lib.rename(2, "Моя партия").unwrap();
    lib.edit_tags(&[2], "Репетиция", TagEdit::Replace).unwrap();
    lib.favorite(&[2], true).unwrap();
    lib.verify(&[2], true).unwrap();
    let busy = lib.directory().join("music.pnlib.writing");
    let index = lib.directory().join("music.pnlib");
    let original = fs::read(&index).unwrap();
    fs::write(&busy, b"other writer").unwrap();
    let pending = case.retry();
    assert!(pending.incomplete());
    for i in pending.count..pending.rows.len() {
        assert!(
            pending
                .display_row(i)
                .ends_with("запись индекса не завершена.")
        );
        assert!(!pending.display_row(i).contains(".writing"));
    }
    let txt = case.root.join("Занято.txt");
    pending.save_report(&txt).unwrap();
    assert_eq!(
        fs::read_to_string(txt)
            .unwrap()
            .matches("music.pnlib.writing")
            .count(),
        2
    );
    assert_eq!(fs::read(&busy).unwrap(), b"other writer");
    assert_eq!(fs::read(index).unwrap(), original);
    assert!(case.open().sets().is_empty());
    assert_eq!(fs::read(&case.missing).unwrap(), case.expected);
    fs::remove_file(busy).unwrap();
    let done = pending.retry(&mut case.open(), &GO).unwrap();
    assert!(!done.incomplete());
    let reopened = case.open();
    assert_eq!(reopened.songs(), lib.songs());
    assert_eq!(reopened.tags(2), ["Репетиция"]);
    assert!(reopened.checked(2));
    assert_eq!(reopened.sets().len(), 2);
    for (title, ids) in [("Сцена", &[2, 1][..]), ("Финал", &[3][..])] {
        let group = reopened.sets().iter().find(|s| s.title == title).unwrap();
        assert_eq!(reopened.ordered_ids(Some(group.id)), ids);
    }
}

#[test]
fn pass_625_finished_report_needs_no_archive_and_changes_nothing() {
    let case = Case::partial(true);
    let done = case.retry();
    assert!(!done.incomplete());
    fs::rename(&done.path, case.root.join("Перемещено.zip")).unwrap();
    let before = inventory(&case.root);
    let again = done.retry(&mut case.open(), &GO).unwrap();
    assert!(!again.incomplete());
    assert_eq!(inventory(&case.root), before);
}

#[test]
fn pass_626_cancelled_retry_leaves_all_files_untouched() {
    let case = Case::partial(true);
    let before = inventory(&case.root);
    let mut lib = case.open();
    assert!(case.report.retry(&mut lib, &AtomicBool::new(true)).is_err());
    assert!(lib.sets().is_empty());
    assert_eq!(inventory(&case.root), before);
}

#[test]
fn pass_627_missing_zip_or_changed_manifest_with_identical_music_is_rejected() {
    let case = Case::partial(true);
    let mut lib = case.open();
    let path = &case.report.path;
    let mut files = zip::read(&fs::read(path).unwrap()).unwrap();
    fs::rename(path, case.root.join("Исходный.zip")).unwrap();
    let before = inventory(lib.directory());
    assert!(case.report.retry(&mut lib, &GO).is_err());
    assert_eq!(inventory(lib.directory()), before);
    let mut doc = manifest::parse(&files["library.json"]).unwrap();
    doc.tracks[1].title = "Подмена".into();
    files.insert("library.json".into(), manifest::encode(&doc).unwrap());
    fs::write(path, zip::write(&files).unwrap()).unwrap();
    assert!(import(&lib, path.clone(), &GO).is_ok());
    assert!(case.report.retry(&mut lib, &GO).is_err());
    assert_eq!(inventory(lib.directory()), before);
    assert!(lib.sets().is_empty());
}

#[test]
fn pass_628_edited_song_receives_no_stale_metadata_or_replacement() {
    let case = Case::partial(true);
    let lib = case.open();
    let edited = &lib.songs()[1].path;
    fs::write(edited, b"q q [wer]").unwrap();
    let before = inventory(lib.directory());
    let pending = case.retry();
    assert!(pending.incomplete());
    assert_eq!(inventory(lib.directory()), before);
    assert_eq!(fs::read(edited).unwrap(), b"q q [wer]");
    assert!(!case.missing.exists());
    let reopened = case.open();
    assert_eq!(reopened.songs(), lib.songs());
    assert!(reopened.sets().is_empty());
}

#[test]
fn pass_629_removed_song_is_not_reinstated_and_groups_stay_pending() {
    let case = Case::partial(true);
    let mut lib = case.open();
    lib.remove(&[2]).unwrap();
    let before = inventory(lib.directory());
    assert!(case.retry().incomplete());
    assert_eq!(inventory(lib.directory()), before);
    let reopened = case.open();
    assert_eq!(reopened.songs(), lib.songs());
    assert!(reopened.sets().is_empty());
    assert!(!case.missing.exists());
}

#[test]
fn occupied_info_survives_until_the_owner_moves_it_aside() {
    let case = Case::partial(true);
    let foreign = b"unrelated local information";
    fs::write(&case.missing, foreign).unwrap();
    let before = inventory(&case.root);
    let pending = case.retry();
    assert!(pending.incomplete());
    assert_eq!(inventory(&case.root), before);
    assert!(case.open().sets().is_empty());
    let held = case.root.join("Правки.info");
    fs::rename(&case.missing, &held).unwrap();
    let done = pending.retry(&mut case.open(), &GO).unwrap();
    assert!(!done.incomplete());
    assert_eq!(fs::read(&held).unwrap(), foreign);
    assert_eq!(fs::read(&case.missing).unwrap(), case.expected);
    assert_eq!(case.open().sets().len(), 2);
}

#[test]
fn stale_library_revision_stops_retry_before_any_sidecar_is_written() {
    let case = Case::partial(true);
    let mut stale = case.open();
    case.open().rename(2, "Правка в другом окне").unwrap();
    let before = inventory(&case.root);
    assert!(case.report.retry(&mut stale, &GO).is_err());
    assert_eq!(inventory(&case.root), before);
    assert!(!case.retry().incomplete());
    assert_eq!(case.open().songs()[1].title, "Правка в другом окне");
}

#[test]
fn retry_restores_missing_cover_or_midi_from_verified_zip_without_rewriting_music() {
    use super::attachments::{ORIGINAL, PNG, assets};
    let mut files = assets(PNG, ORIGINAL, true, false);
    let mut doc = manifest::parse(&files["library.json"]).unwrap();
    let song = &doc.tracks[0];
    doc.groups.push(Group {
        id: "1".repeat(32),
        name: "Дуэты".into(),
        members: vec![song.id.clone()],
    });
    files.insert("library.json".into(), manifest::encode(&doc).unwrap());
    for (name, bytes) in [
        (format!("{}.image", hex(&song.digest)), PNG),
        (format!("original-{}.mid", hex(&sha256(ORIGINAL))), ORIGINAL),
    ] {
        let root = std::env::temp_dir().join(format!("pn-retry-{}", token()));
        fs::create_dir(&root).unwrap();
        let path = root.join("Дуэт.zip");
        fs::write(&path, zip::write(&files).unwrap()).unwrap();
        let case = Case::fail_file(root, path, &name);
        let lib = case.open();
        assert_eq!(lib.songs().len(), 1);
        assert!(lib.sets().is_empty());
        assert_eq!(case.expected, bytes);
        assert_eq!(
            fs::read(&lib.songs()[0].path).unwrap(),
            files[&song_key(song)]
        );
        let mut before = inventory(lib.directory());
        let done = case.retry();
        assert!(!done.incomplete());
        let mut restored = case.open();
        assert_eq!(restored.songs(), lib.songs());
        assert_eq!(restored.sets()[0].title, "Дуэты");
        assert_eq!(fs::read(&case.missing).unwrap(), bytes);
        let mut after = inventory(restored.directory());
        let index = restored.directory().join("music.pnlib");
        before.remove(&index).unwrap();
        after.remove(&index).unwrap();
        after.remove(&case.missing).unwrap();
        assert_eq!(before, after);

        // Once complete, a fresh export must contain both original assets,
        // even when the source ZIP is no longer available.
        fs::remove_file(&done.path).unwrap();
        let copy = case.root.join("Копия.zip");
        export(&restored, None, copy.clone(), &GO)
            .unwrap()
            .apply(&mut restored)
            .unwrap();
        let saved = zip::read(&fs::read(copy).unwrap()).unwrap();
        let track = &manifest::parse(&saved["library.json"]).unwrap().tracks[0];
        assert_eq!(saved[&cover_key(track)], PNG);
        assert_eq!(saved[&original_key(&sha256(ORIGINAL))], ORIGINAL);
        assert_eq!(saved[&song_key(track)], files[&song_key(song)]);
    }
}

#[test]
fn restored_info_is_checked_again_before_publishing_delayed_groups() {
    let case = Case::partial(true);
    let lib = case.open();
    let busy = lib.directory().join("music.pnlib.writing");
    fs::write(&busy, b"other writer").unwrap();
    let pending = case.retry();
    assert!(pending.incomplete());
    assert_eq!(fs::read(&case.missing).unwrap(), case.expected);
    fs::remove_file(busy).unwrap();
    fs::write(&case.missing, b"unrelated local changes").unwrap();
    let before = inventory(lib.directory());
    let conflict = pending.retry(&mut case.open(), &GO).unwrap();
    assert!(conflict.incomplete());
    assert!(case.open().sets().is_empty());
    assert_eq!(inventory(lib.directory()), before);
    fs::rename(&case.missing, case.root.join("Local.info")).unwrap();
    let done = conflict.retry(&mut case.open(), &GO).unwrap();
    assert!(!done.incomplete());
    assert_eq!(case.open().sets().len(), 2);
    assert_eq!(fs::read(&case.missing).unwrap(), case.expected);
    assert!(export(&case.open(), None, case.root.join("Music.zip"), &GO).is_ok());
}

#[test]
fn shared_original_is_recoverable_after_removing_only_the_first_arrangement() {
    use super::attachments::{ORIGINAL, PNG, assets};
    let mut files = assets(PNG, ORIGINAL, true, false);
    let mut doc = manifest::parse(&files["library.json"]).unwrap();
    let mut second = doc.tracks[0].clone();
    let mut score = files[&song_key(&second)].clone();
    // A different valid document, with the same original MIDI in its workspace.
    score.extend_from_slice(b"\n");
    second.id = "2".repeat(32);
    second.digest = sha256(&score);
    second.title = "Второй вариант".into();
    files.insert(song_key(&second), score.clone());
    files.insert(cover_key(&second), PNG.to_vec());
    doc.groups.push(Group {
        id: "3".repeat(32),
        name: "Варианты".into(),
        members: vec![second.id.clone()],
    });
    doc.tracks.push(second);
    files.insert("library.json".into(), manifest::encode(&doc).unwrap());
    let root = std::env::temp_dir().join(format!("pn-retry-{}", token()));
    fs::create_dir(&root).unwrap();
    let path = root.join("Варианты.zip");
    fs::write(&path, zip::write(&files).unwrap()).unwrap();
    let name = format!("original-{}.mid", hex(&sha256(ORIGINAL)));
    let case = Case::fail_file(root, path, &name);
    let mut lib = case.open();
    assert_eq!(lib.songs().len(), 2);
    lib.remove(&[1]).unwrap();
    let done = case.retry();
    assert!(!done.incomplete());
    let reopened = case.open();
    assert_eq!(reopened.songs(), lib.songs());
    assert_eq!(reopened.ordered_ids(Some(reopened.sets()[0].id)), [2]);
    assert_eq!(fs::read(&case.missing).unwrap(), ORIGINAL);
    assert_eq!(fs::read(&reopened.songs()[0].path).unwrap(), score);
    assert!(export(&reopened, None, case.root.join("Music.zip"), &GO).is_ok());
}
