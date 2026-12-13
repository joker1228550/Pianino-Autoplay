use super::*;
use pianino_midi::project_file::writing::{Draft, encode_loose};
const MIDI: &[u8] = include_bytes!("../../../../fixtures/neon-etude.mid");
static GO: AtomicBool = AtomicBool::new(false);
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
    assert_eq!(fs::read_dir(target.directory()).unwrap().count(), 2);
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
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    assert_eq!(fs::read(&writing).unwrap(), b"in progress");
    fs::remove_file(writing).unwrap();
    let plan = import(&lib, f.zip(), &GO).unwrap();
    let mut second = f.target();
    second.create_set("Другой процесс", &[]).unwrap();
    assert!(plan.apply(&mut lib).is_err());
    assert!(lib.songs().is_empty());
    assert_eq!(f.target().sets()[0].title, "Другой процесс");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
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
