//! Portable libraries. Preview the exact bytes before any writes. Archive
//! paths are keys in memory only. Local paths are generated from digests.
#[cfg(test)]
mod attachments;
mod manifest;
#[cfg(test)]
mod tests;
mod zip;
use crate::{
    library::{Id, Incoming, Library, Membership, Merge},
    notes::writing::Input,
};
use manifest::{Group, Manifest, Track};
use pianino_midi::project_file::sha256;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};
type Files = BTreeMap<String, Vec<u8>>;
const MIB: usize = 1024 * 1024;
const SIZE: &str = "Превышен допустимый размер архива или файла.";
const IO: &str = "Проверьте доступ к файлу и свободное место.";
const BAD: &str = "Состав архива не совпадает со списком файлов.";
const CHANGED: &str = "Содержимое изменилось. Выполните проверку заново.";
const EXISTS: &str = "Файл уже существует. Выберите свободное имя.";
static NEXT: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub path: PathBuf,
    pub count: usize,
    pub bytes: usize,
    pub sets: usize,
    pub added: usize,
    pub existing: usize,
    pub conflicts: usize,
    pub new_sets: usize,
    pub rows: Vec<String>,
    pub importing: bool,
    pub native: bool,
}
impl Summary {
    pub fn heading(&self) -> String {
        let size = if self.bytes < MIB {
            format!("{} Б", self.bytes)
        } else {
            format!("{:.2} МиБ", self.bytes as f64 / MIB as f64).replace('.', ",")
        };
        format!(
            "Композиций  {}     Подборок  {}     Размер ZIP  {size}",
            self.count, self.sets
        )
    }
    pub fn details(&self) -> String {
        if self.importing {
            format!(
                "Новых  {}     Уже есть  {}     Расхождений  {}     Новых подборок  {}",
                self.added, self.existing, self.conflicts, self.new_sets
            )
        } else if self.native {
            "Формат Neon 2. Для восстановления понадобится новая версия Pianino Studio.".into()
        } else {
            "Формат библиотеки 1. Музыкальные документы сохранятся без изменений.".into()
        }
    }
    pub fn save_report(&self, path: &Path) -> Result<(), String> {
        if !ext(path, "txt") {
            return Err("Выберите имя с расширением .txt.".into());
        }
        let body = format!(
            "Pianino Studio · Импорт библиотеки\r\n{}\r\n{}\r\n{}\r\n\r\n{}\r\n",
            self.path.file_name().unwrap_or_default().to_string_lossy(),
            self.heading(),
            self.details(),
            self.rows.join("\r\n")
        );
        publish(path, body.as_bytes())
    }
}
pub struct Plan {
    pub summary: Summary,
    work: Work,
}
enum Work {
    Export(Vec<u8>),
    Import {
        dir: PathBuf,
        files: Files,
        merge: Box<Merge>,
        hash: [u8; 32],
    },
}
fn check(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Relaxed) {
        Err("Проверка отменена.".into())
    } else {
        Ok(())
    }
}
fn token() -> String {
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "{time:x}-{:x}-{:x}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}
fn ext(p: &Path, s: &str) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(s))
}
fn hex(d: &[u8]) -> String {
    d.iter().map(|x| format!("{x:02x}")).collect()
}
fn path_ok(path: &Path) -> Result<(), String> {
    if !path.is_absolute() || !ext(path, "zip") {
        return Err("Выберите файл .pianino.zip или .zip.".into());
    }
    Ok(())
}
pub(crate) fn read(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let m = fs::symlink_metadata(path).map_err(|_| IO)?;
    if !m.is_file() {
        return Err("Нужен обычный файл без перенаправления.".into());
    }
    if m.len() > limit as u64 {
        return Err(SIZE.into());
    }
    let mut data = Vec::new();
    data.try_reserve_exact(m.len() as usize).map_err(|_| SIZE)?;
    File::open(path)
        .and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut data))
        .map_err(|_| IO)?;
    if data.len() > limit {
        return Err(SIZE.into());
    }
    Ok(data)
}
fn create(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut opts = OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            EXISTS
        } else {
            IO
        }
    })?;
    let result = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    if result.is_err() {
        let _ = fs::remove_file(path);
        return Err(IO.into());
    }
    Ok(())
}
fn publish(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if !path.is_absolute() {
        return Err(IO.into());
    }
    let stage = path.with_file_name(format!("pn-{}.writing", token()));
    create(&stage, bytes)?;
    let result = fs::hard_link(&stage, path);
    let _ = fs::remove_file(stage);
    result.map_err(|err| {
        if err.kind() == std::io::ErrorKind::AlreadyExists {
            EXISTS.into()
        } else {
            IO.into()
        }
    })
}
impl Plan {
    pub fn apply(self, lib: &mut Library) -> Result<Summary, String> {
        let s = self.summary;
        match self.work {
            Work::Export(data) => publish(&s.path, &data)?,
            Work::Import {
                dir,
                files,
                merge,
                hash,
            } => {
                if sha256(&read(&s.path, zip::MAX_ARCHIVE)?) != hash {
                    return Err(CHANGED.into());
                }
                if files.is_empty() {
                    lib.apply_merge(*merge)?;
                    return Ok(s);
                }
                if dir.parent() != Some(lib.directory()) {
                    return Err(CHANGED.into());
                }
                fs::create_dir_all(lib.directory()).map_err(|_| IO)?;
                // An unpublished, unique directory. No existing file is ever
                // adopted or overwritten. Publish by one index commit.
                fs::create_dir(&dir).map_err(|_| IO)?;
                let mut created = Vec::new();
                let result = (|| {
                    for (name, data) in files {
                        let file = dir.join(name);
                        create(&file, &data)?;
                        created.push(file);
                    }
                    lib.apply_merge(*merge)
                })();
                if let Err(e) = result {
                    for f in created {
                        let _ = fs::remove_file(f);
                    }
                    let _ = fs::remove_dir(dir);
                    return Err(e);
                }
            }
        }
        Ok(s)
    }
}

fn song_key(t: &Track) -> String {
    format!("songs/{}.{}", t.id, t.ext)
}
fn cover_key(t: &Track) -> String {
    format!("covers/{}.image", t.id)
}
fn original_key(hash: &[u8; 32]) -> String {
    format!("originals/{}.mid", hex(hash))
}
fn validate_track(path: &Path, data: &[u8], t: &mut Track) -> Result<(), String> {
    if sha256(data) != t.digest {
        return Err(CHANGED.into());
    }
    match Input::read(path, data)? {
        Input::Draft(_) => {
            if t.original.is_some() || !matches!(t.ext.as_str(), "txt" | "pianino") {
                return Err(BAD.into());
            }
            t.notes = 0;
            t.duration_ms = 0.;
        }
        Input::Score(book) => {
            let project = &book.project;
            if t.ext == "autoplay" && (project.sheet().is_none() || project.bytes() != data) {
                return Err(BAD.into());
            }
            if t.ext == "txt" && project.sheet().is_some() && project.bytes() == data {
                t.ext = "autoplay".into()
            }
            if matches!(t.ext.as_str(), "mid" | "midi") && !data.starts_with(b"MThd") {
                return Err(BAD.into());
            }
            let original = project
                .sheet()
                .and_then(|s| s.workspace.as_ref())
                .map(|ws| ws.original_midi_sha256.as_str())
                .filter(|s| !s.is_empty());
            if (t.original.is_some() && original.is_none())
                || original
                    .zip(t.original_hash())
                    .is_some_and(|(expected, hash)| !expected.eq_ignore_ascii_case(&hex(&hash)))
            {
                return Err("Оригинал MIDI не соответствует документу.".into());
            }
            t.notes = project.song().notes.len();
            t.duration_ms = project.song().duration_us as f64 / 1000.;
        }
    }
    Ok(())
}
fn check_blob(bytes: &[u8], digest: [u8; 32], midi: bool) -> Result<(), String> {
    if sha256(bytes) != digest {
        return Err("Контрольная сумма вложения не совпала.".into());
    }
    if midi {
        if bytes.len() > 128 * MIB || !bytes.starts_with(b"MThd") {
            return Err("Повреждён оригинал MIDI.".into());
        }
        if bytes.len() <= pianino_midi::MAX_FILE_BYTES {
            pianino_midi::parse(bytes).map_err(|_| "Не удалось прочитать оригинал MIDI.")?;
        }
    } else if bytes.len() > 2 * MIB || !image::valid(bytes) {
        return Err("Повреждена обложка или превышен допустимый размер изображения.".into());
    }
    Ok(())
}
mod image;

fn sidecar(
    lib: &Library,
    song: &crate::library::Song,
    files: &mut Files,
    remaining: &mut usize,
) -> Result<Track, String> {
    let Some(dir) = song.path.parent().filter(|d| {
        d.parent() == Some(lib.directory())
            && d.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|s| s.starts_with("pn-import-"))
    }) else {
        return Ok(Track::default());
    };
    let base = hex(&song.digest);
    if song.path.file_stem() != Some(base.as_ref()) {
        return Ok(Track::default());
    }
    let data = read(&dir.join(format!("{base}.info")), 16 * MIB)?;
    let mut single = manifest::parse(&data)?;
    if single.tracks.len() != 1 || !single.groups.is_empty() {
        return Err(BAD.into());
    }
    let mut track = single.tracks.pop().unwrap();
    if track.digest != song.digest {
        return Err(BAD.into());
    }
    track.id = base[..32].into();
    if let Some(hash) = track.cover {
        let bytes = read(
            &dir.join(format!("{base}.image")),
            (*remaining).min(2 * MIB),
        )?;
        *remaining -= bytes.len();
        check_blob(&bytes, hash, false)?;
        files.insert(cover_key(&track), bytes);
    }
    if let Some(hash) = track.original
        && !files.contains_key(&original_key(&hash))
    {
        let bytes = read(
            &dir.join(format!("original-{}.mid", hex(&hash))),
            (*remaining).min(128 * MIB),
        )?;
        *remaining -= bytes.len();
        check_blob(&bytes, hash, true)?;
        files.insert(original_key(&hash), bytes);
    }
    Ok(track)
}

pub fn export(
    lib: &Library,
    shown: Option<&[Id]>,
    path: PathBuf,
    stop: &AtomicBool,
) -> Result<Plan, String> {
    path_ok(&path)?;
    if path.try_exists().map_err(|_| IO)? {
        return Err(EXISTS.into());
    }
    let songs = lib.songs();
    let all;
    let ids = if let Some(ids) = shown {
        ids
    } else {
        all = lib.ordered_ids(None);
        &all
    };
    let ordered: Vec<_> = ids
        .iter()
        .map(|id| {
            songs
                .binary_search_by_key(id, |s| s.id)
                .map(|i| &songs[i])
                .map_err(|_| CHANGED)
        })
        .collect::<Result<_, _>>()?;
    if ordered.is_empty() {
        return Err("Нет композиций для экспорта.".into());
    }
    let mut files = Files::new();
    let mut tracks = Vec::new();
    let mut lookup = HashMap::new();
    let mut rows = vec![];
    let mut remaining = 1024 * MIB;
    for s in ordered {
        check(stop)?;
        let data =
            read(&s.path, remaining.min(32 * MIB)).map_err(|why| format!("{} — {why}", s.title))?;
        remaining -= data.len();
        let mut t = sidecar(lib, s, &mut files, &mut remaining)?;
        t.id = hex(&s.digest[..16]);
        t.title.clone_from(&s.title);
        t.ext = s
            .path
            .extension()
            .and_then(|e| e.to_str())
            .ok_or(BAD)?
            .to_ascii_lowercase();
        t.digest = s.digest;
        t.favorite = s.favorite;
        t.checked = lib.checked(s.id);
        t.tags = lib.tags(s.id).to_vec();
        validate_track(&s.path, &data, &mut t).map_err(|e| format!("{} — {e}", s.title))?;
        if files.insert(song_key(&t), data).is_some() || lookup.insert(s.id, t.id.clone()).is_some()
        {
            return Err(BAD.into());
        }
        rows.push(format!(
            "{}   ·   {}   ·   тегов  {}",
            s.title,
            t.ext,
            t.tags.len()
        ));
        tracks.push(t);
    }
    let mut groups = vec![];
    for set in lib.sets() {
        let members: Vec<_> = lib
            .ordered_ids(Some(set.id))
            .iter()
            .filter_map(|id| lookup.get(id).cloned())
            .collect();
        if !members.is_empty() || shown.is_none() {
            rows.push(format!("Подборка «{}»   ·   {}", set.title, members.len()));
            groups.push(Group {
                id: hex(&sha256(set.title.as_bytes())[..16]),
                name: set.title.clone(),
                members,
            });
        }
    }
    check(stop)?;
    let doc = Manifest { tracks, groups };
    let json = manifest::encode(&doc)?;
    let native = manifest::is_native(&doc);
    files.insert("library.json".into(), json);
    let data = zip::write(&files)?;
    check(stop)?;
    Ok(Plan {
        summary: Summary {
            path,
            count: doc.tracks.len(),
            sets: doc.groups.len(),
            bytes: data.len(),
            native,
            rows,
            ..Summary::default()
        },
        work: Work::Export(data),
    })
}

pub fn import(lib: &Library, path: PathBuf, stop: &AtomicBool) -> Result<Plan, String> {
    path_ok(&path)?;
    check(stop)?;
    let data = read(&path, zip::MAX_ARCHIVE)?;
    let bytes = data.len();
    let hash = sha256(&data);
    let mut archive = zip::read(&data)?;
    drop(data);
    check(stop)?;
    let mut doc = manifest::parse(&archive.remove("library.json").ok_or(BAD)?)?;
    let dir = lib.directory().join(format!("pn-import-{}", token()));
    let mut incoming = Vec::with_capacity(doc.tracks.len());
    let mut keys = HashMap::new();
    let mut songs = Vec::new();
    let mut covers = Vec::new();
    let mut originals = HashMap::new();
    for (index, t) in doc.tracks.iter_mut().enumerate() {
        check(stop)?;
        let data = archive.remove(&song_key(t)).ok_or(BAD)?;
        let base = hex(&t.digest);
        let name = format!("{base}.{}", t.ext);
        validate_track(Path::new(&name), &data, t).map_err(|e| format!("{} — {e}", t.title))?;
        let cover = if let Some(d) = t.cover {
            let bytes = archive.remove(&cover_key(t)).ok_or(BAD)?;
            check_blob(&bytes, d, false)?;
            Some(bytes)
        } else {
            None
        };
        if let Some(d) = t.original
            && let std::collections::hash_map::Entry::Vacant(slot) = originals.entry(d)
        {
            let bytes = archive.remove(&original_key(&d)).ok_or(BAD)?;
            check_blob(&bytes, d, true)?;
            slot.insert(bytes);
        }
        let file = format!("{base}.{}", t.ext);
        incoming.push(Incoming {
            path: dir.join(&file),
            digest: t.digest,
            title: t.title.clone(),
            favorite: t.favorite,
            checked: t.checked,
            tags: t.tags.clone(),
        });
        keys.insert(t.id.clone(), index);
        songs.push((file, data));
        covers.push(cover);
    }
    if !archive.is_empty() {
        return Err(BAD.into());
    }
    let groups: Vec<_> = doc
        .groups
        .iter()
        .map(|g| {
            let rows = g
                .members
                .iter()
                .map(|id| keys.get(id).copied().ok_or(BAD))
                .collect::<Result<Vec<_>, _>>()?;
            Ok::<_, String>(Membership {
                name: g.name.clone(),
                rows,
            })
        })
        .collect::<Result<_, _>>()?;
    check(stop)?;
    let merge = lib.plan_merge(&incoming, &groups)?;
    let mut files = Files::new();
    let mut rows = vec![];
    let mut summary = Summary {
        path,
        bytes,
        count: incoming.len(),
        sets: groups.len(),
        importing: true,
        new_sets: merge.created_sets,
        added: merge.added,
        existing: merge.existing,
        conflicts: merge.conflicts,
        ..Summary::default()
    };
    let local: HashMap<_, _> = lib.songs().iter().map(|s| (s.digest, s)).collect();
    let mut seen = HashSet::new();
    for (i, ((t, (file, data)), cover)) in doc.tracks.into_iter().zip(songs).zip(covers).enumerate()
    {
        check(stop)?;
        let base = hex(&t.digest);
        let status = if !seen.insert(t.digest) {
            "повтор в архиве"
        } else if let Some(s) = local.get(&t.digest) {
            if s.title != t.title
                || s.favorite != t.favorite
                || lib.checked(s.id) != t.checked
                || lib.tags(s.id) != t.tags
            {
                "уже есть, приоритет местных правок"
            } else if merge.install[i] {
                "восстановление источника"
            } else {
                "уже есть"
            }
        } else {
            "добавление"
        };
        let assets = match (t.cover.is_some(), t.original.is_some()) {
            (true, true) => "   ·   обложка и MIDI",
            (true, false) => "   ·   обложка",
            (false, true) => "   ·   оригинал MIDI",
            _ => "",
        };
        let kept = if !merge.install[i] && !assets.is_empty() {
            " (оставлены местные данные)"
        } else {
            ""
        };
        rows.push(format!("{}   ·   {status}{assets}{kept}", t.title));
        if merge.install[i] {
            files.insert(file, data);
            if let Some(cover) = cover {
                files.insert(format!("{base}.image"), cover);
            }
            if let Some(d) = t.original
                && let Some(raw) = originals.remove(&d)
            {
                files.insert(format!("original-{}.mid", hex(&d)), raw);
            }
            let info = manifest::encode(&Manifest {
                tracks: vec![t],
                groups: vec![],
            })?;
            files.insert(format!("{base}.info"), info);
        }
    }
    rows.extend(
        groups
            .iter()
            .map(|g| format!("Подборка «{}»   ·   {}", g.name, g.rows.len())),
    );
    summary.rows = rows;
    Ok(Plan {
        summary,
        work: Work::Import {
            dir,
            files,
            merge: Box::new(merge),
            hash,
        },
    })
}
