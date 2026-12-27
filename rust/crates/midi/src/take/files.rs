//! Numbered rehearsal takes keep the existing `.take.mid` / `.take-N.mid`
//! format. A missing earlier take does not hide later ones. Saving appends
//! beyond the highest occupied number, so reopening returns the new take.
//! Neither discovery nor a competing writer grants permission to replace a file.
use super::Take;
use crate::MAX_FILE_BYTES;
use std::{
    fs::{self, File},
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};

const LIMIT: u16 = 999;
const ACCESS: &str = "Не удалось прочитать папку дублей. Проверьте доступ к папке";
const EMPTY: &str = "Рядом с композицией нет сохранённого дубля";
const FULL: &str = "Достигнут предел номера дубля (999). Сохраните композицию под другим именем";
const INVALID_FILE: &str = "Сохранённый дубль недоступен или имеет недопустимый размер";
const CHANGED: &str = "Файл дубля изменился во время чтения. Откройте его ещё раз";

fn path_for(base: &Path, number: u16) -> PathBuf {
    if number == 1 {
        base.with_extension("take.mid")
    } else {
        base.with_extension(format!("take-{number}.mid"))
    }
}

/// Probe only the 999 legacy names. Do not enumerate an unbounded directory
/// or interpret user filenames. Symlinks, directories and unreadable paths
/// are never mistaken for free slots. A broken link still owns its name.
fn highest(base: &Path) -> Result<Option<u16>, &'static str> {
    if base.file_name().is_none() {
        return Err(ACCESS);
    }
    let parent = base
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !fs::metadata(parent).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(ACCESS);
    }
    for number in (1..=LIMIT).rev() {
        match fs::symlink_metadata(path_for(base, number)) {
            Ok(_) => return Ok(Some(number)),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => return Err(ACCESS),
        }
    }
    Ok(None)
}

fn next_path(base: &Path) -> Result<PathBuf, &'static str> {
    let previous = highest(base)?.unwrap_or(0);
    if previous == LIMIT {
        return Err(FULL);
    }
    Ok(path_for(base, previous + 1))
}

/// An explicit save publishes one closed take. Discovery is advisory: the
/// existing same-directory staging and no-replace publication in Take::save
/// arbitrate races. A collision remains an error; there is no silent retry
/// under another number or removal of a competing writer's staging file.
pub fn save_next(base: &Path, take: &Take) -> Result<PathBuf, &'static str> {
    if take.recording() {
        return Err("Сначала остановите запись");
    }
    if take.attacks() == 0 {
        return Err("В дубле нет нот");
    }
    let path = next_path(base)?;
    take.save(&path)?;
    Ok(path)
}

/// Return a fully checked take before the caller changes its current result.
/// A wrong-source or damaged latest file produces its real error: falling
/// back to an older file would silently select a different performance.
pub fn load_latest(base: &Path, source_sha: [u8; 32]) -> Result<(PathBuf, Take), &'static str> {
    let number = highest(base)?.ok_or(EMPTY)?;
    let path = path_for(base, number);
    let metadata = fs::symlink_metadata(&path).map_err(|_| INVALID_FILE)?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES as u64 {
        return Err(INVALID_FILE);
    }
    let mut file = File::open(&path).map_err(|_| INVALID_FILE)?;
    let opened = file.metadata().map_err(|_| INVALID_FILE)?;
    if !opened.is_file() || opened.len() > MAX_FILE_BYTES as u64 {
        return Err(INVALID_FILE);
    }
    let mut bytes = Vec::with_capacity(opened.len() as usize);
    (&mut file)
        .take(MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID_FILE)?;
    let after = file.metadata().map_err(|_| INVALID_FILE)?;
    if bytes.len() as u64 != opened.len()
        || after.len() != opened.len()
        || after.modified().ok() != opened.modified().ok()
    {
        return Err(CHANGED);
    }
    let take = Take::decode(&bytes, source_sha)?;
    Ok((path, take))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc, Barrier,
        atomic::{AtomicUsize, Ordering},
    };

    static NEXT: AtomicUsize = AtomicUsize::new(0);
    const SOURCE: [u8; 32] = [7; 32];

    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "pianino-take-files-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn source(&self) -> PathBuf {
            self.0.join("Мои упражнения.pianino")
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    fn take(source: [u8; 32], velocity: u8) -> Take {
        let mut take = Take::start(source, 4, 1).unwrap();
        take.push(4, 100, [0x90, 60, velocity]).unwrap();
        take.push(4, 4_410, [0x80, 60, 0]).unwrap();
        take.finish(4_410, false);
        take
    }

    #[test]
    fn missing_first_and_middle_takes_do_not_hide_later_results() {
        let folder = Folder::new();
        let source = folder.source();
        let first = take(SOURCE, 50);
        let last = take(SOURCE, 95);
        first.save(&path_for(&source, 1)).unwrap();
        last.save(&path_for(&source, 4)).unwrap();
        for remove_first in [false, true] {
            if remove_first {
                fs::remove_file(path_for(&source, 1)).unwrap();
            }
            let (path, restored) = load_latest(&source, SOURCE).unwrap();
            assert_eq!(path, path_for(&source, 4));
            assert_eq!(restored.smf().unwrap(), last.smf().unwrap());
        }
    }

    #[test]
    fn saving_after_a_gap_appends_and_reopens_that_exact_take() {
        let folder = Folder::new();
        let source = folder.source();
        let original = b"source file remains untouched";
        fs::write(&source, original).unwrap();
        let old = take(SOURCE, 40);
        old.save(&path_for(&source, 3)).unwrap();
        let new = take(SOURCE, 100);
        let path = save_next(&source, &new).unwrap();
        assert_eq!(path, path_for(&source, 4));
        assert!(!path_for(&source, 1).exists());
        assert!(!path_for(&source, 2).exists());
        let (opened, restored) = load_latest(&source, SOURCE).unwrap();
        assert_eq!(opened, path);
        assert_eq!(restored.smf().unwrap(), new.smf().unwrap());
        assert_eq!(fs::read(path_for(&source, 3)).unwrap(), old.smf().unwrap());
        assert_eq!(fs::read(source).unwrap(), original);
    }

    #[test]
    fn legacy_first_name_and_999_limit_remain_exact() {
        let folder = Folder::new();
        let source = folder.source();
        assert_eq!(load_latest(&source, SOURCE).err(), Some(EMPTY));
        let performance = take(SOURCE, 80);
        let first = save_next(&source, &performance).unwrap();
        assert_eq!(first, source.with_extension("take.mid"));
        assert_eq!(
            save_next(&source, &performance).unwrap(),
            source.with_extension("take-2.mid")
        );
        performance.save(&path_for(&source, 998)).unwrap();
        let final_path = save_next(&source, &performance).unwrap();
        assert_eq!(final_path, source.with_extension("take-999.mid"));
        assert_eq!(save_next(&source, &performance), Err(FULL));
        assert_eq!(load_latest(&source, SOURCE).unwrap().0, final_path);
        assert!(!source.with_extension("take-1000.mid").exists());
    }

    #[test]
    fn wrong_source_or_corrupt_latest_never_falls_back_to_an_old_take() {
        let folder = Folder::new();
        let source = folder.source();
        let old = take(SOURCE, 40);
        old.save(&path_for(&source, 1)).unwrap();
        let newest = path_for(&source, 7);
        let foreign = take([8; 32], 100);
        foreign.save(&newest).unwrap();
        let error = load_latest(&source, SOURCE).err().unwrap();
        assert_eq!(error, "Этот дубль записан для другой композиции");
        assert_eq!(fs::read(&newest).unwrap(), foreign.smf().unwrap());
        fs::write(&newest, b"damaged take").unwrap();
        assert_eq!(
            load_latest(&source, SOURCE).err(),
            Some(super::super::INVALID)
        );
        assert_eq!(fs::read(path_for(&source, 1)).unwrap(), old.smf().unwrap());
    }

    #[test]
    fn nonregular_names_are_occupied_and_unreadable_source_folders_are_errors() {
        let folder = Folder::new();
        let source = folder.source();
        let directory = path_for(&source, 3);
        fs::create_dir(&directory).unwrap();
        assert_eq!(load_latest(&source, SOURCE).err(), Some(INVALID_FILE));
        assert_eq!(
            save_next(&source, &take(SOURCE, 80)).unwrap(),
            path_for(&source, 4)
        );
        assert!(directory.is_dir());
        let blocker = folder.0.join("not-a-directory");
        fs::write(&blocker, b"keep").unwrap();
        assert_eq!(
            save_next(&blocker.join("source.mid"), &take(SOURCE, 80)),
            Err(ACCESS)
        );
        assert_eq!(fs::read(blocker).unwrap(), b"keep");
    }

    #[test]
    fn an_existing_stage_is_preserved_and_does_not_report_a_save() {
        let folder = Folder::new();
        let source = folder.source();
        let stage = source.with_extension("take.mid.writing");
        fs::write(&stage, b"other unfinished take").unwrap();
        assert!(save_next(&source, &take(SOURCE, 80)).is_err());
        assert_eq!(fs::read(stage).unwrap(), b"other unfinished take");
        assert!(!path_for(&source, 1).exists());
    }

    #[test]
    fn oversized_latest_take_is_rejected_before_reading_its_contents() {
        let folder = Folder::new();
        let source = folder.source();
        let path = path_for(&source, 5);
        File::create(&path)
            .unwrap()
            .set_len(MAX_FILE_BYTES as u64 + 1)
            .unwrap();
        assert_eq!(load_latest(&source, SOURCE).err(), Some(INVALID_FILE));
        assert_eq!(fs::metadata(path).unwrap().len(), MAX_FILE_BYTES as u64 + 1);
    }

    #[test]
    fn two_writers_for_the_same_selected_name_publish_only_one_complete_take() {
        let folder = Folder::new();
        let source = folder.source();
        let barrier = Arc::new(Barrier::new(2));
        let threads: Vec<_> = [30, 110]
            .into_iter()
            .map(|velocity| {
                let source = source.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    let performance = take(SOURCE, velocity);
                    let path = next_path(&source).unwrap();
                    barrier.wait();
                    (performance.save(&path), performance.smf().unwrap())
                })
            })
            .collect();
        let results: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        assert_eq!(results.iter().filter(|(r, _)| r.is_ok()).count(), 1);
        let winning = &results.iter().find(|(r, _)| r.is_ok()).unwrap().1;
        assert_eq!(&fs::read(path_for(&source, 1)).unwrap(), winning);
        assert_eq!(
            &load_latest(&source, SOURCE).unwrap().1.smf().unwrap(),
            winning
        );
        assert!(!path_for(&source, 2).exists());
        assert!(!source.with_extension("take.mid.writing").exists());
    }

    #[test]
    fn open_or_empty_takes_do_not_allocate_a_saved_file() {
        let folder = Folder::new();
        let source = folder.source();
        let mut open = Take::start(SOURCE, 4, 1).unwrap();
        assert_eq!(
            save_next(&source, &open).err(),
            Some("Сначала остановите запись")
        );
        open.finish(0, false);
        assert_eq!(save_next(&source, &open).err(), Some("В дубле нет нот"));
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn a_broken_symbolic_link_keeps_its_number_and_is_not_opened() {
        let folder = Folder::new();
        let source = folder.source();
        let link = path_for(&source, 8);
        std::os::unix::fs::symlink(folder.0.join("missing"), &link).unwrap();
        assert_eq!(load_latest(&source, SOURCE).err(), Some(INVALID_FILE));
        assert_eq!(
            save_next(&source, &take(SOURCE, 80)).unwrap(),
            path_for(&source, 9)
        );
        assert!(fs::symlink_metadata(link).unwrap().is_symlink());
    }
}
