//! Fresh process for each operation. The profile and ZIP use Neon's own modules.
#![allow(dead_code, unused_imports)]
mod bundle;
mod collection;
mod library;
mod notes;
mod shortcuts;

use bundle::covers::{self, Mode};
use library::Library;
use pianino_midi::project_file::sha256;
use std::{env, fs, path::PathBuf, sync::atomic::AtomicBool};

fn digest(bytes: Option<&[u8]>) -> String {
    match bytes {
        None => "-".into(),
        Some(data) => sha256(data).iter().map(|b| format!("{b:02x}")).collect(),
    }
}

fn main() {
    let mut args = env::args().skip(1);
    let command = args.next().unwrap();
    let folder = PathBuf::from(args.next().unwrap());
    let source = args.next().map(PathBuf::from);
    let mut lib = Library::open(folder.clone()).unwrap();
    let stop = AtomicBool::new(false);
    if command == "reject-import" {
        assert!(lib.songs().is_empty());
        assert!(bundle::import(&lib, source.unwrap(), &stop).is_err());
        return;
    }
    let count = lib.songs().len();
    assert!(matches!(count, 2 | 128));
    if command == "repeat" {
        let result = bundle::import(&lib, source.unwrap(), &stop)
            .unwrap()
            .apply(&mut lib)
            .unwrap();
        assert!(!result.incomplete());
        assert_eq!(
            (result.added, result.existing, result.new_sets),
            (0, count, 0)
        );
        return;
    }
    for (index, song) in lib.songs().iter().enumerate() {
        assert_eq!(song.path.parent().unwrap().parent(), Some(folder.as_path()));
        let save = |mode, png| covers::save_cancelable(&folder, song, mode, png, &stop);
        match command.as_str() {
            "read" => {
                let original = covers::automatic(&folder, song).unwrap();
                let (local, source_label) = covers::load_with_origin(&folder, song).unwrap();
                assert_eq!(source_label, covers::origin(&folder, song).unwrap());
                println!(
                    "{} {:?} {} {} {}",
                    song.path.file_stem().unwrap().to_str().unwrap(),
                    local.mode,
                    digest(original.as_deref()),
                    digest(local.bytes.as_deref()),
                    digest(source_label.as_deref().map(str::as_bytes)),
                );
            }
            "mix" => match index % 4 {
                0 | 2 => {
                    let file = source.as_ref().unwrap().join(format!("{index}.png"));
                    save(Mode::Manual, Some(&fs::read(file).unwrap())).unwrap();
                }
                1 => save(Mode::Hidden, None).unwrap(),
                _ => (),
            },
            "attribute" | "pages" => {
                let label = match (command.as_str(), index % 16) {
                    ("pages", 4) => "Страница · onlinesequencer.net".to_owned(),
                    ("pages", 6) => "Страница · www.virtualpiano.net".to_owned(),
                    ("attribute", 0 | 8) => format!("HTTPS · image-{index}.example.org"),
                    ("attribute", 2 | 10) => format!(
                        "MusicBrainz · Автор · Альбом 🎹 · 11111111-2222-3333-4444-{index:012}"
                    ),
                    _ => continue,
                };
                let bytes = covers::load(&folder, song).unwrap().bytes.unwrap();
                covers::save_with_origin(
                    &folder,
                    song,
                    Mode::Manual,
                    Some(&bytes),
                    Some(&label),
                    &stop,
                )
                .unwrap();
            }
            "reset" => save(Mode::Auto, None).unwrap(),
            "reject-reset" => {
                let old = covers::load(&folder, song).unwrap();
                assert_eq!(old.mode, Mode::Manual);
                assert!(covers::automatic(&folder, song).is_err());
                assert!(save(Mode::Auto, None).is_err());
                assert_eq!(covers::load(&folder, song).unwrap(), old);
                return;
            }
            _ => panic!("unknown command"),
        }
    }
}
