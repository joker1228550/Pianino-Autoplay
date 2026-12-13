mod bundle;
mod collection;
use library::{TagEdit, source_matches};

fn check(lib: &Library) {
    assert_eq!(lib.ordered_ids(None), [2, 1, 3]);
    assert_eq!(lib.ordered_ids(Some(1)), [1, 3, 2]);
    assert_eq!(lib.songs()[1].title, "Свой этюд");
    for row in lib.songs() {
        assert!(row.favorite && lib.checked(row.id));
        assert_eq!(lib.tags(row.id), ["Репетиция"]);
    }
}

fn main() {
    let root = std::env::current_dir().unwrap();
    let music = shortcuts::location().unwrap().with_file_name("Music");
    let stage = std::env::args().nth(1).unwrap();
    let mut lib = Library::open(music.clone()).unwrap();
    let index = music.join("music.pnlib");
    let before = || fs::read(&index).unwrap();
    let external = PathBuf::from(std::env::args_os().nth(2).unwrap());
    let target = root.join("Замена/Соло.mid");
    let bundled = root.join("Сборник.mid");
    let stop = AtomicBool::new(false);
    let export = |lib: &mut Library, file: &str| {
        bundle::export(lib, None, root.join(file), &stop)
            .unwrap()
            .apply(lib)
            .unwrap();
    };

    if stage == "create" {
        let draft = encode_loose(&Draft {
            text: "q [we".into(),
            anchor: 0,
            caret: 0,
            top: 0,
            resume: true,
        })
        .unwrap();
        assert_eq!(
            lib.save_snapshot(&draft, "Вступление", None, None).unwrap(),
            1
        );
        assert_eq!(
            lib.add(scan(vec![external.clone()], None).unwrap())
                .unwrap(),
            1
        );
        let mut from = Library::open(root.join("Источник")).unwrap();
        from.add(scan(vec![bundled.clone()], None).unwrap())
            .unwrap();
        export(&mut from, "from.zip");
        let receipt = bundle::import(&lib, root.join("from.zip"), &stop)
            .unwrap()
            .apply(&mut lib)
            .unwrap();
        assert_eq!(receipt.added, 1);
        assert!(!receipt.incomplete());
        let ids = &[1, 2, 3];
        lib.rename(2, "Свой этюд").unwrap();
        lib.edit_tags(ids, "Репетиция", TagEdit::Add).unwrap();
        lib.favorite(ids, true).unwrap();
        lib.verify(ids, true).unwrap();
        lib.create_set("Концерт", ids).unwrap();
        lib.shift_song(None, 2, false).unwrap();
        lib.shift_song(Some(1), 3, false).unwrap();
        export(&mut lib, "before.zip");
    }

    check(&lib);
    let initial = before();
    let busy = index.with_extension("pnlib.writing");
    let local = source_matches(&lib.songs()[0]);
    let attached = source_matches(&lib.songs()[2]);
    let protected = lib.relink(3, bundled).is_err();
    println!("{stage} local={local} imported={attached} protected={protected}");
    assert!(local && attached && protected);
    assert_eq!(lib.songs()[0].path.parent(), Some(music.as_path()));
    let imported = &lib.songs()[2].path;
    assert_eq!(imported.parent().unwrap().parent(), Some(music.as_path()));
    assert!(imported.with_extension("info").is_file());
    assert_eq!(before(), initial);
    let long = target.to_str().unwrap().encode_utf16().count();
    if stage == "changed" {
        assert_eq!(lib.songs()[1].path, target);
        assert!(!source_matches(&lib.songs()[1]));
        let scanned = scan(vec![target.clone()], None).unwrap();
        assert_ne!(scanned[0].1, lib.songs()[1].digest);
        assert!(lib.relink(2, target).is_err());
        assert!(lib.add(scanned).is_err());
        assert!(bundle::export(&lib, None, root.join("bad.zip"), &stop).is_err());
        assert!(!root.join("bad.zip").exists());
        assert_eq!(initial, before());
        check(&lib);
        return;
    }
    if stage == "move" {
        assert!(long > 260);
        assert_eq!(lib.songs()[1].path, external);
        assert!(!source_matches(&lib.songs()[1]));
        assert!(lib.relink(2, root.join("Подмена/Соло.mid")).is_err());
        fs::write(&busy, b"busy").unwrap();
        assert_eq!(
            lib.relink(2, target.clone()).unwrap_err(),
            library::WRITE_BUSY
        );
        assert_eq!(fs::read(&busy).unwrap(), b"busy");
        assert_eq!(lib.songs()[1].path, external);
        assert_eq!(before(), initial);
        fs::remove_file(&busy).unwrap();
        lib.relink(2, target.clone()).unwrap();
        assert_ne!(before(), initial);
    }
    assert!(lib.songs().iter().all(source_matches));
    if matches!(stage.as_str(), "move" | "reopen") {
        assert_eq!(lib.songs()[1].path, target);
        let fresh = before();
        lib.relink(2, target).unwrap();
        assert_eq!(before(), fresh);
        if stage == "reopen" {
            export(&mut lib, "after.zip");
        }
        println!("external_utf16={long}");
    } else {
        assert_eq!(lib.songs()[1].path, external);
    }
    check(&lib);
    assert!(!busy.exists());
}
