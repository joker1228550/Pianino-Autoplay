// Both writers run against disposable profiles, without patching either library.
mod prior;

fn create(dir: PathBuf, external: PathBuf, schema: u8) {
    let mut old = prior::Library::open(dir).unwrap();
    for (id, text) in [(1, "q"), (2, "we")] {
        let score = encode_loose(&Draft {
            text: text.into(),
            anchor: 0,
            caret: 0,
            top: 0,
            resume: false,
        })
        .unwrap();
        assert_eq!(old.save_snapshot(&score, "Запись", None, None).unwrap(), id);
    }
    old.add(scan(vec![external], None).unwrap()).unwrap();
    old.rename(2, "Своё название").unwrap();
    if schema >= 2 {
        old.edit_tags(&[1, 2], "Соло", prior::TagEdit::Add).unwrap();
        old.verify(&[2], true).unwrap();
    }
    if schema >= 3 {
        old.create_set("Мой порядок", &[1, 2, 3]).unwrap();
    }
    if schema == 4 {
        old.shift_song(None, 1, true).unwrap();
        old.shift_song(Some(1), 3, false).unwrap();
    }
}

fn main() {
    let phase = std::env::args().nth(1).unwrap();
    let schema = std::env::args().nth(2).unwrap().parse::<u8>().unwrap();
    let root = std::env::current_dir().unwrap();
    let moved = phase == "verify";
    let dir = root.join(if moved {
        "Перенос 🎹"
    } else {
        "Музыка"
    });
    let external = root.join("Внешняя партия.mid");
    if phase == "create" {
        return create(dir, external, schema);
    }
    let mut lib = Library::open(dir.clone()).unwrap();
    let ids = if schema == 4 { [2, 1, 3] } else { [1, 2, 3] };
    assert_eq!(lib.ordered_ids(None), ids);
    assert_eq!(lib.songs()[1].title, "Своё название");
    assert_eq!(lib.songs()[1].favorite, moved);
    assert_eq!(lib.checked(2), schema >= 2);
    if schema >= 2 {
        assert_eq!(lib.tags(1), ["Соло"]);
        assert_eq!(lib.tags(2), ["Соло"]);
    }
    if schema >= 3 {
        assert_eq!(lib.sets()[0].title, "Мой порядок");
        let set_order = if schema == 4 { [1, 3, 2] } else { [1, 2, 3] };
        assert_eq!(lib.ordered_ids(Some(1)), set_order);
    }
    for song in &lib.songs()[..2] {
        assert_eq!(song.path.parent(), Some(dir.as_path()));
    }
    assert_eq!(lib.songs()[2].path, external);
    assert!(lib.songs().iter().all(library::source_matches));
    match phase.as_str() {
        "nochange" => {
            lib.favorite(&[2], false).unwrap();
            let busy = dir.join("music.pnlib.writing");
            fs::write(&busy, b"occupied").unwrap();
            assert_eq!(lib.favorite(&[2], true).unwrap_err(), library::WRITE_BUSY);
            assert!(!lib.songs()[1].favorite);
            assert_eq!(fs::read(&busy).unwrap(), b"occupied");
            fs::remove_file(busy).unwrap();
            assert!(prior::Library::open(dir).is_ok());
        }
        "upgrade" => lib.favorite(&[2], true).unwrap(),
        "verify" => {
            assert!(prior::Library::open(dir).is_err());
            lib.favorite(&[2], true).unwrap();
        }
        _ => panic!("unexpected stage"),
    }
}
