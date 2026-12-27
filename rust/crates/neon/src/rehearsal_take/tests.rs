use super::*;
use pianino_midi::project_file::sha256;
use std::sync::atomic::{AtomicUsize, Ordering};

const SOURCE: &[u8] = include_bytes!("../../../../fixtures/neon-etude.mid");
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "pianino-take-choice-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn take(pitch: u8, interrupted: bool) -> Take {
    let mut take = Take::start(sha256(SOURCE), 17, 1 << 2).unwrap();
    take.push(17, 4410, [0x92, pitch, 83]).unwrap();
    take.push(17, 8820, [0xb2, 64, 127]).unwrap();
    take.push(17, 11025, [0x82, pitch, 29]).unwrap();
    take.push(17, 13230, [0x92, pitch, 97]).unwrap();
    take.finish(17640, interrupted);
    take
}

#[test]
fn explicit_old_and_later_takes_survive_a_gap_in_the_numbered_files() {
    let dir = Directory::new();
    let source = dir.file("Этюд.mid");
    fs::write(&source, SOURCE).unwrap();
    let old = take(60, false);
    let later = take(64, true);
    let old_path = source.with_extension("take.mid");
    let later_path = source.with_extension("take-3.mid");
    old.save(&old_path).unwrap();
    later.save(&later_path).unwrap();

    assert_eq!(
        read(&old_path, sha256(SOURCE)).unwrap().smf().unwrap(),
        old.smf().unwrap()
    );
    assert_eq!(
        read(&later_path, sha256(SOURCE)).unwrap().smf().unwrap(),
        later.smf().unwrap()
    );
    fs::remove_file(&old_path).unwrap();
    let selected = read(&later_path, sha256(SOURCE)).unwrap();
    assert!(selected.interrupted());
    assert_eq!(selected.events(), later.events());
    assert_eq!(selected.smf().unwrap(), later.smf().unwrap());
    assert_eq!(fs::read(source).unwrap(), SOURCE);
}

#[test]
fn renamed_and_moved_take_keeps_source_identity_and_every_recorded_event() {
    let dir = Directory::new();
    let archive = dir.file("Отдельная папка");
    fs::create_dir(&archive).unwrap();
    let old_path = dir.file("Этюд.take-9.mid");
    let moved = archive.join("Вчерашняя репетиция.midi");
    let original = take(67, true);
    original.save(&old_path).unwrap();
    fs::rename(old_path, &moved).unwrap();
    let bytes = fs::read(&moved).unwrap();

    let selected = read(&moved, sha256(SOURCE)).unwrap();
    assert_eq!(selected.events(), original.events());
    assert_eq!(selected.duration_frames(), original.duration_frames());
    assert_eq!(selected.attacks(), original.attacks());
    assert_eq!(selected.smf().unwrap(), bytes);
    assert_eq!(fs::read(moved).unwrap(), bytes);
}

#[test]
fn foreign_source_truncated_take_and_plain_midi_are_refused_without_writes() {
    let dir = Directory::new();
    let path = dir.file("Выбранный дубль.mid");
    let original = take(60, false).smf().unwrap();
    fs::write(&path, &original).unwrap();
    assert!(read(&path, [9; 32]).is_err());
    assert_eq!(fs::read(&path).unwrap(), original);

    for bytes in [&original[..original.len() - 1], SOURCE, b"damaged take"] {
        fs::write(&path, bytes).unwrap();
        assert!(read(&path, sha256(SOURCE)).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn separate_save_reuses_only_a_free_slot_and_never_overwrites_a_later_take() {
    let dir = Directory::new();
    let source = dir.file("Этюд.mid");
    fs::write(&source, SOURCE).unwrap();
    let first = source.with_extension("take.mid");
    let later = source.with_extension("take-3.mid");
    fs::write(&first, b"retained first file").unwrap();
    let bytes = take(64, false).smf().unwrap();
    fs::write(&later, &bytes).unwrap();
    let free = next_path(&source).unwrap();
    assert_eq!(free, source.with_extension("take-2.mid"));
    take(60, true).save(&free).unwrap();
    assert_eq!(
        next_path(&source).unwrap(),
        source.with_extension("take-4.mid")
    );
    assert!(take(62, false).save(&free).is_err());
    assert_eq!(fs::read(later).unwrap(), bytes);
    assert_eq!(fs::read(first).unwrap(), b"retained first file");
    assert_eq!(fs::read(source).unwrap(), SOURCE);
}

#[test]
fn a_directory_or_oversized_input_cannot_become_a_take() {
    let dir = Directory::new();
    assert!(read(&dir.0, sha256(SOURCE)).is_err());
    let path = dir.file("Слишком большой.mid");
    File::create(&path)
        .unwrap()
        .set_len(MAX_FILE_BYTES as u64 + 1)
        .unwrap();
    assert!(read(&path, sha256(SOURCE)).is_err());
    assert_eq!(fs::metadata(path).unwrap().len(), MAX_FILE_BYTES as u64 + 1);
}

#[cfg(unix)]
#[test]
fn a_dangling_link_is_not_a_free_recording_name() {
    let dir = Directory::new();
    let source = dir.file("Этюд.mid");
    let target = dir.file("Missing.mid");
    let link = source.with_extension("take.mid");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert_eq!(
        next_path(&source).unwrap(),
        source.with_extension("take-2.mid")
    );
    assert_eq!(fs::read_link(link).unwrap(), target);
}
