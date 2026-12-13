//! Materialize only the explicitly indexed library, into a new detached
//! directory. Never edit the legacy source, active index or launcher settings.
use super::{comparable, destination, directory_identity, hex, probe, revision_check};
use crate::{
    State, bundle, checked_path,
    library::{Library, migration::Snapshot},
    profile_manifest as manifest, profile_zip as zip,
    shortcut_bindings::Bindings,
    state, verify,
};
use pianino_midi::project_file::sha256;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

const BAD: &str = "Нативная ревизия неполна или изменилась.";
const LIMIT: u64 = 160 * 1024 * 1024;

fn read(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    Ok(verify::read_stable_limited(
        &probe(path.to_owned(), "native-file"),
        limit,
    )?)
}

fn name_ok(name: &str) -> bool {
    let Some((stem, ext)) = name.split_once('.') else {
        return false;
    };
    if let Some(hash) = stem.strip_prefix("original-") {
        return ext == "mid" && revision_check::hash(hash).is_ok();
    }
    matches!(ext, "autoplay" | "info" | "image") && revision_check::hash(stem).is_ok()
}

fn folder_ok(name: &str) -> bool {
    let Some(tail) = name.strip_prefix("pn-import-") else {
        return false;
    };
    let parts: Vec<_> = tail.split('-').collect();
    parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && part.len() <= 32
                && part
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

struct Inspection {
    bytes: Vec<u8>,
    lib: Library,
}

fn inspect(path: &Path, source: &str, deferred: usize, marker: bool) -> Result<Inspection, String> {
    revision_check::hash(source)?;
    if deferred > 10_000 {
        return Err(BAD.into());
    }
    let root = destination::Directory::acquire(path)?;
    let music = path.join("Music");
    let music_guard = destination::Directory::acquire(&music)?;
    let keys = read(&path.join("shortcuts.v1"), 4096)?;
    if Bindings::decode(&keys).is_none() {
        return Err(BAD.into());
    }
    let mut root_files = destination::Files::default();
    root_files.record("shortcuts.v1", &keys)?;
    root_files.confirm_with(&root, Some("Music"), marker.then_some("native.manifest"))?;
    let index = read(&music.join("music.pnlib"), 32 * 1024 * 1024)?;
    if !index.starts_with(b"PNMUSIC5") {
        return Err(BAD.into());
    }
    let snapshot = Snapshot::decode(&music, &index)?;
    let lib = Library::open(music.clone())?;
    lib.verify_current()?;
    if !snapshot.removed().is_empty()
        || snapshot.active() != lib.songs()
        || snapshot.sets() != lib.sets()
        || lib.songs().is_empty()
        || lib.songs().len() > 10_000
    {
        return Err(BAD.into());
    }
    let mut expected = HashSet::new();
    let mut folder: Option<String> = None;
    for song in lib.songs() {
        let dir = song.path.parent().ok_or(BAD)?;
        let name = dir.file_name().and_then(|n| n.to_str()).ok_or(BAD)?;
        if dir.parent() != Some(music.as_path())
            || !folder_ok(name)
            || folder.as_deref().is_some_and(|old| old != name)
        {
            return Err(BAD.into());
        }
        folder = Some(name.into());
        let hash = hex(&song.digest);
        let score = format!("{hash}.autoplay");
        if song.path != dir.join(&score) || !expected.insert(score) {
            return Err(BAD.into());
        }
        expected.insert(format!("{hash}.info"));
    }
    let folder = folder.ok_or(BAD)?;
    let dir = music.join(&folder);
    let guard = destination::Directory::acquire(&dir)?;
    // Derive attachment membership from every validated sidecar. An extra
    // plausible-looking image or MIDI is not part of this native revision.
    let mut checks = std::collections::HashMap::new();
    for song in lib.songs() {
        let hash = hex(&song.digest);
        let info = read(&dir.join(format!("{hash}.info")), 16 * 1024 * 1024)?;
        let sidecar = manifest::parse(&info)?;
        if sidecar.tracks.len() != 1 || !sidecar.groups.is_empty() {
            return Err(BAD.into());
        }
        let track = &sidecar.tracks[0];
        if track.digest != song.digest
            || track.ext != "autoplay"
            || track.title != song.title
            || track.favorite != song.favorite
            || track.checked != lib.checked(song.id)
            || track.tags != lib.tags(song.id)
        {
            return Err(BAD.into());
        }
        checks.insert(format!("{hash}.info"), sha256(&info));
        if let Some(cover) = track.cover {
            let name = format!("{hash}.image");
            expected.insert(name.clone());
            checks.insert(name, cover);
        }
        if let Some(original) = track.original {
            let name = format!("original-{}.mid", hex(&original));
            expected.insert(name.clone());
            checks.insert(name, original);
        }
    }
    let mut music_files = destination::Files::default();
    music_files.record("music.pnlib", &index)?;
    music_files.confirm_with(&music_guard, Some(&folder), None)?;
    let mut assets = destination::Files::default();
    let mut budget = LIMIT
        .checked_sub((keys.len() + index.len()) as u64)
        .ok_or(BAD)?;
    let mut actual = HashSet::new();
    for entry in fs::read_dir(&dir).map_err(|_| BAD)? {
        let entry = entry.map_err(|_| BAD)?;
        let name = entry.file_name();
        let name = name.to_str().ok_or(BAD)?;
        if actual.len() >= 30_000 || !name_ok(name) || !actual.insert(name.to_owned()) {
            return Err(BAD.into());
        }
        let limit = if name.ends_with(".image") {
            2 * 1024 * 1024
        } else {
            16 * 1024 * 1024
        };
        let data = read(&entry.path(), limit.min(budget))?;
        budget = budget.checked_sub(data.len() as u64).ok_or(BAD)?;
        if name.ends_with(".autoplay") || name.starts_with("original-") {
            let stem = name
                .split_once('.')
                .ok_or(BAD)?
                .0
                .trim_start_matches("original-");
            if sha256(&data) != revision_check::hash(stem)? {
                return Err(BAD.into());
            }
        }
        if !expected.contains(name)
            || checks
                .get(name)
                .is_some_and(|digest| sha256(&data) != *digest)
        {
            return Err(BAD.into());
        }
        assets.record(name, &data)?;
    }
    if expected != actual {
        return Err(BAD.into());
    }
    assets.confirm_with(&guard, None, None)?;
    music_files.confirm_with(&music_guard, Some(&folder), None)?;
    root_files.confirm_with(&root, Some("Music"), marker.then_some("native.manifest"))?;
    lib.verify_current()?;
    let bytes = format!(
        "PIANINO-NATIVE-LIBRARY-1\nsource={source}\ntracks={}\ncollections={}\ndeferred={deferred}\nfolder={folder}\nroot.sha256={}\nindex.sha256={}\nassets.sha256={}\n",
        lib.songs().len(),
        lib.sets().len(),
        root_files.fingerprint(),
        music_files.fingerprint(),
        assets.fingerprint()
    )
    .into_bytes();
    Ok(Inspection { bytes, lib })
}

pub(super) fn check(path: &Path, expected: &str) -> Result<(), String> {
    checked_path(path)?;
    let expected = revision_check::hash(expected)?;
    let bytes = read(&path.join("native.manifest"), 4096)?;
    if sha256(&bytes) != expected {
        return Err(BAD.into());
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| BAD)?;
    let mut lines = text.lines();
    if lines.next() != Some("PIANINO-NATIVE-LIBRARY-1") {
        return Err(BAD.into());
    }
    let source = lines
        .next()
        .and_then(|s| s.strip_prefix("source="))
        .ok_or(BAD)?;
    let deferred: usize = lines
        .nth(2)
        .and_then(|s| s.strip_prefix("deferred="))
        .and_then(|s| s.parse().ok())
        .ok_or(BAD)?;
    let result = inspect(path, source, deferred, true)?;
    if result.bytes != bytes || read(&path.join("native.manifest"), 4096)? != bytes {
        return Err(BAD.into());
    }
    println!(
        "Нативная библиотека проверена: tracks={}; collections={}; deferred={deferred}. Без активации.",
        result.lib.songs().len(),
        result.lib.sets().len()
    );
    Ok(())
}

pub(super) fn materialize(path: &Path, expected: &str, output: &Path) -> Result<(), String> {
    checked_path(path)?;
    checked_path(output)?;
    let source_guard = destination::Directory::acquire(path)?;
    let verified = revision_check::load(path, expected)?;
    let (size, digest) = verified
        .library
        .ok_or("Нет подтверждённого структурированного архива.")?;
    let archive = path.join("library.pianino.zip");
    let data = read(&archive, size)?;
    if data.len() as u64 != size || sha256(&data) != digest {
        return Err(BAD.into());
    }
    let files = zip::read(&data)?;
    let doc = manifest::parse(files.get("library.json").ok_or(BAD)?)?;
    let indexed: HashSet<_> = doc.tracks.iter().map(|row| row.digest).collect();
    if indexed.len() != doc.tracks.len()
        || !indexed.is_subset(&verified.digests)
        || doc.tracks.iter().any(|row| row.ext != "autoplay")
    {
        return Err(BAD.into());
    }
    let deferred = verified.digests.len() - indexed.len();
    drop(files);
    let source = comparable(directory_identity(path)?);
    let dest = comparable(directory_identity(output)?);
    if source.starts_with(&dest)
        || dest.starts_with(&source)
        || output
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("NeonPreview"))
        || state(output) != State::Missing
    {
        return Err("Нужен новый отдельный каталог, не рабочий NeonPreview.".into());
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let active = PathBuf::from(local).join("PianinoStudio/NeonPreview");
        if active.is_absolute() {
            let active = comparable(directory_identity(&active)?);
            if active.starts_with(&dest) || dest.starts_with(&active) {
                return Err("Нативная ревизия пересекается с рабочим профилем.".into());
            }
        }
    }
    let parent = output.parent().ok_or(BAD)?;
    let parent_guard = destination::Directory::acquire(parent)?;
    fs::create_dir(output).map_err(|_| BAD)?;
    let output_guard = destination::Directory::acquire(output)?;
    let music = output.join("Music");
    fs::create_dir(&music).map_err(|_| BAD)?;
    let music_guard = destination::Directory::acquire(&music)?;
    bundle::create(&output.join("shortcuts.v1"), &verified.shortcuts)?;
    let mut lib = Library::open(music.clone())?;
    let stop = AtomicBool::new(false);
    let plan = bundle::import_verified(&lib, archive, &stop, Some(digest))?;
    if plan.summary.added != doc.tracks.len()
        || plan.summary.new_sets != doc.groups.len()
        || plan.summary.existing != 0
        || plan.summary.conflicts != 0
    {
        return Err(BAD.into());
    }
    let mut owned: Option<(PathBuf, destination::Directory)> = None;
    let summary = plan.apply_with(&mut lib, |file, bytes| {
        parent_guard.check()?;
        output_guard.check()?;
        music_guard.check()?;
        let dir = file.parent().ok_or(BAD)?;
        let name = dir.file_name().and_then(|n| n.to_str()).ok_or(BAD)?;
        let file_name = file.file_name().and_then(|n| n.to_str()).ok_or(BAD)?;
        if dir.parent() != Some(music.as_path()) || !folder_ok(name) || !name_ok(file_name) {
            return Err(BAD.into());
        }
        if owned.is_none() {
            owned = Some((dir.to_owned(), destination::Directory::acquire(dir)?));
        }
        let (path, guard) = owned.as_ref().ok_or(BAD)?;
        if path != dir {
            return Err(BAD.into());
        }
        guard.check()?;
        bundle::create(file, bytes)
    })?;
    if summary.incomplete() {
        return Err("Вложения не завершены. Ревизия не готова.".into());
    }
    drop(lib);
    let result = inspect(output, expected, deferred, false)?;
    bundle::verify_migrated(&result.lib, &data, &stop)?;
    let after = inspect(output, expected, deferred, false)?;
    if result.bytes != after.bytes
        || read(&output.join("shortcuts.v1"), 4096)? != verified.shortcuts
    {
        return Err(BAD.into());
    }
    revision_check::load(path, expected)?;
    source_guard.check()?;
    parent_guard.check()?;
    output_guard.check()?;
    music_guard.check()?;
    if let Some((_, guard)) = owned {
        guard.check()?;
    }
    bundle::create(&output.join("native.manifest"), &result.bytes)?;
    let hash = hex(&sha256(&result.bytes));
    check(output, &hash)?;
    println!("Нативная ревизия SHA-256: {hash}");
    println!("Вне индекса сохранено в исходной ревизии: {deferred}. Активация не выполнялась.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Inventory, Overrides, Roots};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "pn-native-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            fs::create_dir_all(path.join("App/UserData/playlist")).unwrap();
            fs::create_dir(path.join("Local")).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn structured_index_materializes_and_moves_without_resurrecting_unindexed_song() {
        const ID: &str = "00000000000000000000000000000001";
        const SCORE: &[u8] = include_bytes!("../../../../../fixtures/t08-tail.autoplay");
        const LOOSE: &[u8] = include_bytes!("../../../../../fixtures/t10-chords.mid");
        let fixture = Fixture::new();
        let dir = &fixture.0;
        let roots = Roots::new(dir.join("App"), dir.join("Local"), Overrides::default()).unwrap();
        fs::write(
            roots.settings.join("settings.json"),
            br#"{"Format":1,"Application":"Tower_Unite_Instrument_Autoplayer.Properties.Settings","Release":"3.18.7","Values":{}}"#,
        )
        .unwrap();
        let filename = format!("{ID}.autoplay");
        fs::write(roots.playlist.join(&filename), SCORE).unwrap();
        fs::write(roots.playlist.join("old-removed.mid"), LOOSE).unwrap();
        fs::write(
            roots.playlist.join("library.json"),
            format!(
                r#"{{"Version":1,"Entries":[{{"Id":"{ID}","FileName":"{filename}","Title":"Этюд","ContentHash":"{}","Tags":["сцена"],"IsFavourite":true}}],"LegacyImported":true,"Repeat":"None","Shuffle":false}}"#,
                hex(&sha256(SCORE))
            ),
        )
        .unwrap();
        fs::write(
            roots.playlist.join("workspace.json"),
            br#"{"Version":1,"Collections":[{"Id":"00000000000000000000000000000002","Name":"Empty","EntryIds":[]}]}"#,
        )
        .unwrap();
        let active = dir.join("Active");
        let stage = dir.join("Candidate");
        let plan =
            super::super::build_candidate(&roots, &Inventory::discover(&roots), &active, false)
                .unwrap();
        assert!(!plan.blocked);
        let hash = hex(&plan.fingerprint());
        super::super::stage(&roots, &active, false, plan, &stage, &hash).unwrap();
        let marker = fs::read(stage.join("candidate.manifest")).unwrap();
        let receipt = hex(&sha256(&marker));
        let out = dir.join("Native");
        assert!(materialize(&stage, &"0".repeat(64), &out).is_err());
        assert!(!out.exists());
        materialize(&stage, &receipt, &out).unwrap();
        assert!(materialize(&stage, &receipt, &out).is_err());
        assert!(!active.exists());
        assert_eq!(fs::read(stage.join("candidate.manifest")).unwrap(), marker);
        assert_eq!(fs::read(roots.playlist.join(&filename)).unwrap(), SCORE);
        let lib = Library::open(out.join("Music")).unwrap();
        assert_eq!(lib.songs().len(), 1);
        let song = &lib.songs()[0];
        assert_eq!(song.title, "Этюд");
        assert!(song.favorite);
        assert_eq!(lib.tags(song.id), ["сцена"]);
        assert_eq!(lib.sets().len(), 1);
        assert!(lib.sets()[0].members.is_empty());
        assert_eq!(fs::read(&song.path).unwrap(), SCORE);
        let native = fs::read(out.join("native.manifest")).unwrap();
        assert!(
            std::str::from_utf8(&native)
                .unwrap()
                .contains("deferred=1\n")
        );
        let receipt = hex(&sha256(&native));
        drop(lib);
        fs::rename(&stage, dir.join("Unavailable")).unwrap();
        let moved = dir.join("Moved");
        fs::rename(&out, &moved).unwrap();
        check(&moved, &receipt).unwrap();
        let lib = Library::open(moved.join("Music")).unwrap();
        let path = lib.songs()[0].path.with_extension("info");
        let original = fs::read(&path).unwrap();
        let mut damaged = original.clone();
        damaged[0] ^= 1;
        fs::write(&path, damaged).unwrap();
        assert!(check(&moved, &receipt).is_err());
        fs::write(&path, original).unwrap();
        check(&moved, &receipt).unwrap();
    }
}
