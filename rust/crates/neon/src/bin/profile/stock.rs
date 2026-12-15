//! Copy only the immutable 3.18.7 stock scores from the owner's App/playlist.
//! Never start a legacy program, touch its index, or walk personal folders.
use super::{
    State, checked_path,
    destination::{Directory, Files},
    hex, probe, sha256, state, verify,
};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::Write,
    path::Path,
};

const CATALOG: &str = include_str!("stock.tsv");
const SOURCE: &str = "Нужна исходная папка App\\playlist со всеми 128 партиями.";
const TARGET: &str = "Выберите новое имя папки вне источника на локальном диске.";
const WRITE: &str = "Копирование не завершено. Проверьте свободное место и права записи.";

fn entry(line: &str) -> Result<(&str, u64, &str), &'static str> {
    let (hash, rest) = line.split_once('\t').ok_or(SOURCE)?;
    let (size, name) = rest.split_once('\t').ok_or(SOURCE)?;
    let size = size.parse().map_err(|_| SOURCE)?;
    let local = !name.contains(['/', '\\', ':']) && name.ends_with(".txt");
    if !(1..=16 << 20).contains(&size) || !local {
        return Err(SOURCE);
    }
    Ok((hash, size, name))
}

fn read(source: &Path, line: &str) -> Result<Vec<u8>, &'static str> {
    let (hash, size, name) = entry(line)?;
    let item = probe(source.join(name), "stock");
    if item.state != State::File(size) {
        return Err(SOURCE);
    }
    let bytes = verify::read_stable_limited(&item, size)?;
    if hex(&sha256(&bytes)) != hash {
        return Err(SOURCE);
    }
    Ok(bytes)
}

pub(super) fn import(args: &[OsString]) -> Result<(), &'static str> {
    let [from, to] = args else {
        return Err("--import-stock <App\\playlist> <новая папка>");
    };
    let source = checked_path(Path::new(from))?;
    let target = checked_path(Path::new(to))?;
    let parent = target.parent().ok_or(TARGET)?;
    let origin = Directory::acquire(&source)?;
    let root = Directory::acquire(parent)?;
    let src = fs::canonicalize(&source).map_err(|_| SOURCE)?;
    let dst = fs::canonicalize(parent).map_err(|_| TARGET)?;
    if state(&target) != State::Missing || dst.starts_with(src) || CATALOG.lines().count() != 128 {
        return Err(TARGET);
    }
    // Check the complete input before creating anything. The second pass
    // verifies the actual bytes written, retaining at most one score.
    for line in CATALOG.lines() {
        read(&source, line)?;
    }
    origin.check()?;
    root.check()?;
    let stage = parent.join(format!(".pianino-stock-{}", std::process::id()));
    fs::create_dir(&stage).map_err(|_| WRITE)?;
    let output = Directory::acquire(&stage)?;
    let mut files = Files::default();
    for (i, line) in CATALOG.lines().enumerate() {
        let (_, _, name) = entry(line)?;
        let title = name.strip_suffix(".txt").ok_or(SOURCE)?;
        let name = format!("{:03} {title}.autoplay", i + 1);
        let bytes = read(&source, line)?;
        output.check()?;
        let mut file = File::create_new(stage.join(&name)).map_err(|_| WRITE)?;
        file.write_all(&bytes).map_err(|_| WRITE)?;
        file.sync_all().map_err(|_| WRITE)?;
        files.record(&name, &bytes)?;
    }
    files.confirm(&output, false, false)?;
    origin.check()?;
    root.check()?;
    drop(output);
    if state(&target) != State::Missing {
        return Err(TARGET);
    }
    fs::rename(stage, target).map_err(|_| WRITE)?;
    println!("Проверены и скопированы все 128 партий. Профиль не изменён.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn fixed_inventory_has_unique_local_names_and_bounded_sizes() {
        let mut names = BTreeSet::new();
        let mut hashes = BTreeSet::new();
        let mut total = 0;
        for line in CATALOG.lines() {
            let (hash, bytes, name) = entry(line).unwrap();
            assert!(names.insert(name.to_lowercase()));
            assert!(hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(hashes.insert(hash));
            total += bytes;
        }
        assert_eq!(names.len(), 128);
        assert!(total <= 64 << 20);
        assert!(entry("abc\t64\t../not-stock.txt").is_err());
    }
}
