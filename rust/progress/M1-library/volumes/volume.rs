//! Call the production ZIP importer/exporter in a fresh process after each copy.
#![allow(dead_code, unused_imports)]
mod bundle;
mod collection;
mod library;
mod notes;
mod shortcuts;

use library::Library;
use std::{env, path::PathBuf, sync::atomic::AtomicBool};

fn main() {
    let mut args = env::args().skip(1);
    let mode = args.next().unwrap();
    let folder = PathBuf::from(args.next().unwrap());
    let archive = PathBuf::from(args.next().unwrap());
    let count: usize = args.next().unwrap().parse().unwrap();
    let sets = if count == 128 { 3 } else { 2 };
    let stop = AtomicBool::new(false);
    let mut lib = Library::open(folder.clone()).unwrap();
    if mode == "import" {
        assert!(lib.songs().is_empty());
        let result = bundle::import(&lib, archive, &stop)
            .unwrap()
            .apply(&mut lib)
            .unwrap();
        assert!(!result.incomplete());
        assert_eq!((result.added, result.new_sets), (count, sets));
        return;
    }
    assert_eq!((lib.songs().len(), lib.sets().len()), (count, sets));
    for song in lib.songs() {
        assert_eq!(song.path.parent().unwrap().parent(), Some(folder.as_path()));
    }
    assert!(!archive.exists());
    let plan = bundle::export(&lib, None, archive.clone(), &stop);
    match mode.as_str() {
        "reject" => {
            assert!(plan.is_err());
            assert!(!archive.exists());
        }
        "export" => {
            let result = plan.unwrap().apply(&mut lib).unwrap();
            assert_eq!((result.count, result.sets), (count, sets));
            assert!(archive.is_file());
        }
        _ => panic!("unknown mode"),
    }
}
