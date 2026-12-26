//! Portable libraries. Preview the exact bytes before any writes. Archive
//! paths are keys in memory only. Local paths are generated from digests.
#[cfg(test)]
#[path = "bundle/attachments.rs"]
mod attachments;
#[cfg(test)]
#[path = "bundle/cancellation_tests.rs"]
mod cancellation_tests;
#[path = "bundle/manifest.rs"]
pub(crate) mod manifest;
// This module is also compiled by the profile binary. Reuse the exact
// retained-file identity ABI used by the library's durable writers.
#[path = "file_identity.rs"]
#[allow(dead_code)]
mod file_identity;
#[path = "bundle/retry.rs"]
mod retry;
#[cfg(test)]
#[path = "bundle/retry_tests.rs"]
mod retry_tests;
use retry::{Install, Pending};
#[cfg(test)]
#[path = "bundle/tests.rs"]
mod tests;
#[path = "bundle/zip.rs"]
pub(crate) mod zip;
use crate::{
    library::{Id, Incoming, Library, Membership, Merge},
    notes::writing::Input,
};
use manifest::{Group, Manifest, Track};
use pianino_midi::project_file::{Sha256, sha256};
use pianino_neon::acapella::binding::{Binding, Portable, SongIdentity, Store as VocalStore};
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
pub(crate) const CANCELLED: &str = "Проверка отменена.";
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
    pub vocals: usize,
    pub rows: Vec<String>,
    pub importing: bool,
    pub native: bool,
    /// A request observed after the mandatory song/index commit. Keep the
    /// actual saved rows and any retryable remainder, never claim rollback.
    pub cancelled: bool,
    pending: Option<std::sync::Arc<Pending>>,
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
        if let Some(p) = &self.pending {
            return p.details();
        }
        if self.importing {
            format!(
                "Новых  {}     Уже есть  {}     Расхождений  {}     Новых подборок  {}",
                self.added, self.existing, self.conflicts, self.new_sets
            )
        } else if self.vocals != 0 {
            format!(
                "Формат Neon 3. Привязок акапеллы: {}. После импорта выберите соответствующие аудиофайлы.",
                self.vocals
            )
        } else if self.native {
            "Формат Neon 2. Для восстановления понадобится новая версия Pianino Studio.".into()
        } else {
            "Формат библиотеки 1. Музыкальные документы сохранятся без изменений.".into()
        }
    }
    #[cfg(test)]
    pub fn save_report(&self, path: &Path) -> Result<(), String> {
        self.save_report_cancellable(path, &AtomicBool::new(false))
    }
    pub fn save_report_cancellable(&self, path: &Path, stop: &AtomicBool) -> Result<(), String> {
        check(stop)?;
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
        publish_with_cancellable(path, stop, |file| {
            write_cancellable(file, body.as_bytes(), stop)
        })
    }
}
pub struct Plan {
    pub summary: Summary,
    work: Work,
}
enum Work {
    Export(zip::PreparedStore),
    Import(Box<Install>),
}
fn check(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Relaxed) {
        Err(CANCELLED.into())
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
/// Read and hash the same bounded ordinary file in one cancellable pass.
/// Keep the existing size and non-symlink admission; never publish a
/// prefix digest or return partly read bytes on failure.
pub(crate) fn read_with_digest(
    path: &Path,
    limit: usize,
    stop: &AtomicBool,
) -> Result<(Vec<u8>, [u8; 32]), String> {
    check(stop)?;
    let meta = fs::symlink_metadata(path).map_err(|_| IO)?;
    if !meta.is_file() {
        return Err("Нужен обычный файл без перенаправления.".into());
    }
    if meta.len() > limit as u64 {
        return Err(SIZE.into());
    }
    read_archive_from(
        File::open(path).map_err(|_| IO)?,
        meta.len() as usize,
        limit,
        stop,
    )
}

/// Open the same bounded ordinary file for preview and final authority
/// checks. A growing file still has to pass the actual read limit.
fn open_archive(path: &Path, stop: &AtomicBool) -> Result<(File, usize), String> {
    check(stop)?;
    let meta = fs::symlink_metadata(path).map_err(|_| IO)?;
    if !meta.is_file() {
        return Err("Нужен обычный файл без перенаправления.".into());
    }
    if meta.len() > zip::MAX_ARCHIVE as u64 {
        return Err(SIZE.into());
    }
    Ok((File::open(path).map_err(|_| IO)?, meta.len() as usize))
}

fn read_archive(path: &Path, stop: &AtomicBool) -> Result<(Vec<u8>, [u8; 32]), String> {
    let (file, capacity) = open_archive(path, stop)?;
    read_archive_from(file, capacity, zip::MAX_ARCHIVE, stop)
}

/// Confirm exactly the archive reviewed by the user, without retaining
/// another complete copy when no payload needs to be decoded.
fn hash_archive(path: &Path, stop: &AtomicBool) -> Result<[u8; 32], String> {
    let (file, _) = open_archive(path, stop)?;
    bounded_archive_hash(file, zip::MAX_ARCHIVE, stop, |_| Ok(()))
}

fn read_archive_from(
    input: impl Read,
    capacity: usize,
    limit: usize,
    stop: &AtomicBool,
) -> Result<(Vec<u8>, [u8; 32]), String> {
    check(stop)?;
    if capacity > limit {
        return Err(SIZE.into());
    }
    let mut data = Vec::new();
    data.try_reserve_exact(capacity).map_err(|_| SIZE)?;
    let hash = bounded_archive_hash(input, limit, stop, |chunk| {
        data.try_reserve(chunk.len()).map_err(|_| SIZE)?;
        data.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok((data, hash))
}

/// Hash exactly the chunks delivered to the consumer. A cancellation,
/// read failure or growth beyond the limit never returns a prefix hash.
fn bounded_archive_hash(
    mut input: impl Read,
    limit: usize,
    stop: &AtomicBool,
    mut accept: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<[u8; 32], String> {
    check(stop)?;
    let mut hash = Sha256::new();
    let mut chunk = [0u8; 64 * 1024];
    let mut total = 0usize;
    loop {
        check(stop)?;
        let wanted = chunk.len().min((limit - total).saturating_add(1));
        let n = match input.read(&mut chunk[..wanted]) {
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(IO.into()),
        };
        check(stop)?;
        if n == 0 {
            return Ok(hash.finish());
        }
        if n > wanted || n > limit - total {
            return Err(SIZE.into());
        }
        hash.update(&chunk[..n]).map_err(|_| SIZE)?;
        accept(&chunk[..n])?;
        total += n;
    }
}

pub(crate) fn create(path: &Path, bytes: &[u8]) -> Result<(), String> {
    create_with(path, |file| file.write_all(bytes).map_err(|_| IO.into()))
}

fn write_cancellable(mut file: impl Write, bytes: &[u8], stop: &AtomicBool) -> Result<(), String> {
    for chunk in bytes.chunks(64 * 1024) {
        check(stop)?;
        file.write_all(chunk).map_err(|_| IO)?;
    }
    check(stop)
}

fn create_cancellable(path: &Path, bytes: &[u8], stop: &AtomicBool) -> Result<File, String> {
    check(stop)?;
    create_owned(path, |file| write_cancellable(file, bytes, stop))
}

pub(crate) fn create_with(
    path: &Path,
    write: impl FnOnce(&mut File) -> Result<(), String>,
) -> Result<(), String> {
    let file = create_owned(path, write)?;
    if !owns_path(&file, path) {
        return Err(CHANGED.into());
    }
    Ok(())
}

fn create_owned(
    path: &Path,
    write: impl FnOnce(&mut File) -> Result<(), String>,
) -> Result<File, String> {
    let mut opts = OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Readers and a renamed/replaced directory entry are allowed. An
        // external writer cannot change the owned object's contents while
        // this write/cleanup handle is retained.
        opts.share_mode(1 | 4);
    }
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
    let result = write(&mut f).and_then(|()| f.sync_all().map_err(|_| IO.into()));
    if let Err(error) = result {
        let _ = remove_owned(&f, path);
        return Err(error);
    }
    Ok(f)
}

fn owns_path(file: &File, path: &Path) -> bool {
    let Ok(expected) = file_identity::identity(file) else {
        return false;
    };
    if expected[1] == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && [m.dev(), m.ino()] == expected)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        OpenOptions::new()
            .access_mode(0x80) // FILE_READ_ATTRIBUTES
            .share_mode(7)
            .custom_flags(0x00200000) // FILE_FLAG_OPEN_REPARSE_POINT
            .open(path)
            .is_ok_and(|current| {
                current
                    .metadata()
                    .is_ok_and(|m| m.is_file() && m.file_attributes() & 0x400 == 0)
                    && file_identity::identity(&current).ok() == Some(expected)
            })
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        false
    }
}

/// Cleanup owns a filesystem object, never just a spelling. Retain the
/// original handle so its identity cannot be recycled for a replacement.
fn remove_owned(file: &File, path: &Path) -> bool {
    #[cfg(unix)]
    {
        owns_path(file, path) && fs::remove_file(path).is_ok()
    }
    #[cfg(windows)]
    {
        use std::os::windows::{
            fs::{MetadataExt, OpenOptionsExt},
            io::AsRawHandle,
        };
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetFileInformationByHandle(
                handle: *mut std::ffi::c_void,
                class: i32,
                information: *const std::ffi::c_void,
                bytes: u32,
            ) -> i32;
        }
        // DELETE | FILE_READ_ATTRIBUTES, with no DELETE sharing: the
        // checked directory entry cannot be renamed between comparison and
        // deletion. Existing owned write access remains share-compatible.
        let Ok(current) = OpenOptions::new()
            .access_mode(0x10080)
            .share_mode(3)
            .custom_flags(0x00200000)
            .open(path)
        else {
            return false;
        };
        let Ok(expected) = file_identity::identity(file) else {
            return false;
        };
        if expected[1] == 0
            || !current
                .metadata()
                .is_ok_and(|m| m.is_file() && m.file_attributes() & 0x400 == 0)
            || file_identity::identity(&current).ok() != Some(expected)
        {
            return false;
        }
        let delete: u8 = 1;
        // SAFETY: live handle with DELETE access and exact SDK
        // FILE_DISPOSITION_INFO { BOOLEAN DeleteFile; }, class 4.
        (unsafe {
            SetFileInformationByHandle(current.as_raw_handle(), 4, (&delete as *const u8).cast(), 1)
        }) != 0
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (file, path);
        false
    }
}
fn publish(path: &Path, bytes: &[u8]) -> Result<(), String> {
    publish_with(path, |file| file.write_all(bytes).map_err(|_| IO.into()))
}

fn publish_with(
    path: &Path,
    write: impl FnOnce(&mut File) -> Result<(), String>,
) -> Result<(), String> {
    publish_with_cancellable(path, &AtomicBool::new(false), write)
}

fn publish_with_cancellable(
    path: &Path,
    stop: &AtomicBool,
    write: impl FnOnce(&mut File) -> Result<(), String>,
) -> Result<(), String> {
    check(stop)?;
    if !path.is_absolute() {
        return Err(IO.into());
    }
    let stage = path.with_file_name(format!("pn-{}.writing", token()));
    let file = create_owned(&stage, write)?;
    // Publication is one hard link. A request before it leaves no final
    // archive; a request after it must report the actual saved archive.
    if let Err(error) = check(stop) {
        let _ = remove_owned(&file, &stage);
        return Err(error);
    }
    if !owns_path(&file, &stage) {
        return Err(CHANGED.into());
    }
    let result = fs::hard_link(&stage, path);
    let _ = remove_owned(&file, &stage);
    result.map_err(|err| {
        if err.kind() == std::io::ErrorKind::AlreadyExists {
            EXISTS.into()
        } else {
            IO.into()
        }
    })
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
fn memory_digest(bytes: &[u8], stop: &AtomicBool) -> Result<[u8; 32], String> {
    bounded_archive_hash(bytes, bytes.len(), stop, |_| Ok(()))
}

fn validate_track(
    path: &Path,
    data: &[u8],
    t: &mut Track,
    stop: &AtomicBool,
) -> Result<(), String> {
    let actual = memory_digest(data, stop)?;
    validate_track_digest(path, data, actual, t, stop)
}

// Export already hashes the exact bytes while reading them. Reuse that
// receipt instead of hashing a large file a second time on the same worker.
fn validate_track_digest(
    path: &Path,
    data: &[u8],
    actual: [u8; 32],
    t: &mut Track,
    stop: &AtomicBool,
) -> Result<(), String> {
    check(stop)?;
    if actual != t.digest {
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
    check(stop)
}
fn check_blob(bytes: &[u8], digest: [u8; 32], midi: bool, stop: &AtomicBool) -> Result<(), String> {
    let actual = memory_digest(bytes, stop)?;
    check_blob_digest(bytes, actual, digest, midi, stop)
}

fn check_blob_digest(
    bytes: &[u8],
    actual: [u8; 32],
    digest: [u8; 32],
    midi: bool,
    stop: &AtomicBool,
) -> Result<(), String> {
    check(stop)?;
    if actual != digest {
        return Err("Контрольная сумма вложения не совпала.".into());
    }
    if midi {
        if bytes.len() > 128 * MIB || !bytes.starts_with(b"MThd") {
            return Err("Повреждён оригинал MIDI.".into());
        }
        if bytes.len() <= pianino_midi::MAX_FILE_BYTES {
            // This is the retained source attachment. Playable score notes
            // are separately validated by Input::read above.
            pianino_midi::validate_source_smf(bytes)
                .map_err(|_| "Не удалось прочитать оригинал MIDI.")?;
        }
    } else if bytes.len() > 2 * MIB || !image::valid(bytes) {
        return Err("Повреждена обложка или превышен допустимый размер изображения.".into());
    }
    check(stop)
}
#[path = "bundle/image.rs"]
pub(crate) mod image;

#[path = "bundle/covers.rs"]
pub(crate) mod covers;

fn attached_track(root: &Path, song: &crate::library::Song) -> Result<Track, String> {
    attached_track_cancellable(root, song, &AtomicBool::new(false))
}

fn attached_track_cancellable(
    root: &Path,
    song: &crate::library::Song,
    stop: &AtomicBool,
) -> Result<Track, String> {
    check(stop)?;
    let Some(dir) = song.path.parent().filter(|d| {
        d.parent() == Some(root)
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
    covers::require_dir(dir)?;
    let (data, _) = read_with_digest(&dir.join(format!("{base}.info")), 16 * MIB, stop)?;
    let mut single = manifest::parse(&data)?;
    check(stop)?;
    if single.tracks.len() != 1 || !single.groups.is_empty() {
        return Err(BAD.into());
    }
    let track = single.tracks.pop().unwrap();
    if track.digest != song.digest {
        return Err(BAD.into());
    }
    Ok(track)
}

fn attached_cover(
    song: &crate::library::Song,
    hash: [u8; 32],
    limit: usize,
) -> Result<Vec<u8>, String> {
    attached_cover_cancellable(song, hash, limit, &AtomicBool::new(false))
}

fn attached_cover_cancellable(
    song: &crate::library::Song,
    hash: [u8; 32],
    limit: usize,
    stop: &AtomicBool,
) -> Result<Vec<u8>, String> {
    let (bytes, actual) =
        read_with_digest(&song.path.with_extension("image"), limit.min(2 * MIB), stop)?;
    check_blob_digest(&bytes, actual, hash, false, stop)?;
    Ok(bytes)
}

fn sidecar(
    lib: &Library,
    song: &crate::library::Song,
    files: &mut Files,
    remaining: &mut usize,
    stop: &AtomicBool,
) -> Result<Track, String> {
    let mut track = attached_track_cancellable(lib.directory(), song, stop)?;
    // Local P09 records are authoritative, including explicit removal. Never
    // resurrect an old attachment from the imported .info file. Reading a
    // binding is metadata-only and does not open a possibly missing audio file.
    track.vocal = VocalStore::new(&lib.directory().join("P09"))
        .load(SongIdentity {
            id: song.id,
            digest: song.digest,
        })?
        .map(|binding| binding.portable())
        .transpose()?;
    track.id = hex(&song.digest[..16]);
    // Always authenticate the original attachment, even while hidden.
    let mut image = track
        .cover
        .map(|hash| attached_cover_cancellable(song, hash, *remaining, stop))
        .transpose()?;
    if let Some(local) = covers::override_for(lib.directory(), song)? {
        image = local.bytes;
        track.set_cover_override(
            image
                .as_deref()
                .map(|bytes| memory_digest(bytes, stop))
                .transpose()?,
        );
    }
    if let Some(bytes) = image {
        *remaining = remaining.checked_sub(bytes.len()).ok_or(SIZE)?;
        files.insert(cover_key(&track), bytes);
    }
    if let Some(hash) = track.original
        && !files.contains_key(&original_key(&hash))
    {
        let dir = song.path.parent().ok_or(BAD)?;
        let (bytes, actual) = read_with_digest(
            &dir.join(format!("original-{}.mid", hex(&hash))),
            (*remaining).min(128 * MIB),
            stop,
        )?;
        *remaining -= bytes.len();
        check_blob_digest(&bytes, actual, hash, true, stop)?;
        files.insert(original_key(&hash), bytes);
    }
    check(stop)?;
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
        let (data, actual) = read_with_digest(&s.path, remaining.min(32 * MIB), stop)
            .map_err(|why| format!("{} — {why}", s.title))?;
        remaining -= data.len();
        let mut t = sidecar(lib, s, &mut files, &mut remaining, stop)?;
        t.set_library_title(&s.title);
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
        validate_track_digest(&s.path, &data, actual, &mut t, stop)
            .map_err(|e| format!("{} — {e}", s.title))?;
        if files.insert(song_key(&t), data).is_some() || lookup.insert(s.id, t.id.clone()).is_some()
        {
            return Err(BAD.into());
        }
        rows.push(format!(
            "{}   ·   {}   ·   тегов  {}{}",
            s.title,
            t.ext,
            t.tags.len(),
            if t.vocal.is_some() {
                "   ·   акапелла: параметры и идентичность аудио"
            } else {
                ""
            }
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
    let data = zip::PreparedStore::new(files, stop)?;
    check(stop)?;
    Ok(Plan {
        summary: Summary {
            path,
            count: doc.tracks.len(),
            sets: doc.groups.len(),
            bytes: data.len(),
            native,
            vocals: doc
                .tracks
                .iter()
                .filter(|track| track.vocal.is_some())
                .count(),
            rows,
            ..Summary::default()
        },
        work: Work::Export(data),
    })
}

pub fn import(lib: &Library, path: PathBuf, stop: &AtomicBool) -> Result<Plan, String> {
    import_verified(lib, path, stop, None)
}

pub(crate) fn import_verified(
    lib: &Library,
    path: PathBuf,
    stop: &AtomicBool,
    expected: Option<[u8; 32]>,
) -> Result<Plan, String> {
    path_ok(&path)?;
    check(stop)?;
    let (data, hash) = read_archive(&path, stop)?;
    let bytes = data.len();
    if expected.is_some_and(|value| value != hash) {
        return Err(CHANGED.into());
    }
    let mut archive = zip::read_cancellable(&data, stop)?;
    drop(data);
    check(stop)?;
    let mut doc = manifest::parse(&archive.remove("library.json").ok_or(BAD)?)?;
    let dir = lib.directory().join(format!("pn-import-{}", token()));
    let mut incoming = Vec::with_capacity(doc.tracks.len());
    let mut keys = HashMap::new();
    let mut songs = Vec::new();
    let mut covers = Vec::new();
    let mut originals = HashMap::new();
    let mut vocal_identity = HashMap::new();
    for (index, t) in doc.tracks.iter_mut().enumerate() {
        check(stop)?;
        if let Some(previous) = vocal_identity.insert(t.digest, t.vocal.clone())
            && previous != t.vocal
        {
            return Err("Повтор композиции содержит разные привязки акапеллы.".into());
        }
        let data = archive.remove(&song_key(t)).ok_or(BAD)?;
        let base = hex(&t.digest);
        let name = format!("{base}.{}", t.ext);
        validate_track(Path::new(&name), &data, t, stop)
            .map_err(|e| format!("{} — {e}", t.title))?;
        let cover = if let Some(d) = t.cover {
            let bytes = archive.remove(&cover_key(t)).ok_or(BAD)?;
            check_blob(&bytes, d, false, stop)?;
            Some(bytes)
        } else {
            None
        };
        if let Some(d) = t.original
            && let std::collections::hash_map::Entry::Vacant(slot) = originals.entry(d)
        {
            let bytes = archive.remove(&original_key(&d)).ok_or(BAD)?;
            check_blob(&bytes, d, true, stop)?;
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
    let merge = lib.plan_merge_cancellable(&incoming, &groups, stop)?;
    let mut files = Files::new();
    let mut parts = BTreeMap::new();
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
    let mut vocals = Vec::new();
    let vocal_store = VocalStore::new(&lib.directory().join("P09"));
    let known = lib.known_songs(doc.tracks.iter().filter(|t| t.vocal.is_some()).count());
    for (i, ((t, (file, data)), cover)) in doc.tracks.into_iter().zip(songs).zip(covers).enumerate()
    {
        check(stop)?;
        let base = hex(&t.digest);
        let first = seen.insert(t.digest);
        let status = if !first {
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
        let vocal_status = if let Some(portable) = &t.vocal {
            summary.vocals += 1;
            if first {
                let existing = known
                    .get(t.digest)
                    .map(|id| {
                        vocal_store.load(SongIdentity {
                            id,
                            digest: t.digest,
                        })
                    })
                    .transpose()?
                    .flatten();
                if existing.is_some() {
                    "   ·   акапелла: оставлены местные параметры"
                } else {
                    vocals.push((i, portable.clone()));
                    "   ·   акапелла: после переноса выберите файл"
                }
            } else {
                "   ·   акапелла: повтор"
            }
        } else {
            ""
        };
        rows.push(format!(
            "{}   ·   {status}{assets}{kept}{vocal_status}",
            t.title
        ));
        if merge.install[i] {
            files.insert(file, data);
            if let Some(cover) = cover {
                let name = format!("{base}.image");
                parts.insert(name.clone(), (vec![i], Some(cover_key(&t))));
                files.insert(name, cover);
            }
            if let Some(d) = t.original {
                // Arrangements can share one archived MIDI. Only installed
                // rows own this copy, never a pre-existing local song.
                let name = format!("original-{}.mid", hex(&d));
                parts
                    .entry(name.clone())
                    .or_insert_with(|| (Vec::new(), Some(original_key(&d))))
                    .0
                    .push(i);
                if let Some(raw) = originals.remove(&d) {
                    files.insert(name, raw);
                }
            }
            let info = manifest::encode(&Manifest {
                tracks: vec![t],
                groups: vec![],
            })?;
            let name = format!("{base}.info");
            parts.insert(name.clone(), (vec![i], None));
            files.insert(name, info);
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
        work: Work::Import(Box::new(Install {
            dir,
            files,
            parts,
            merge,
            hash,
            groups,
            digests: incoming.iter().map(|entry| entry.digest).collect(),
            vocals,
        })),
    })
}

// Compare the full, validated re-export with the source archive after
// canonical ID remapping. No local report, export or index is written here.
#[allow(dead_code)]
pub(crate) fn verify_migrated(lib: &Library, data: &[u8], stop: &AtomicBool) -> Result<(), String> {
    verify_imported(lib, data, stop, false)
}

// Current collections can originate in old portable libraries whose cached
// duration/note counters were absent. The importer recomputes only these
// derived values from the exact score; this verifier uses that same rule.
// Source bytes and every musical/appearance/group field remain compared.
#[allow(dead_code)]
pub(crate) fn verify_initial(lib: &Library, data: &[u8], stop: &AtomicBool) -> Result<(), String> {
    verify_imported(lib, data, stop, true)
}

fn verify_imported(
    lib: &Library,
    data: &[u8],
    stop: &AtomicBool,
    derived: bool,
) -> Result<(), String> {
    check(stop)?;
    let mut source = zip::read_cancellable(data, stop)?;
    let mut doc = manifest::parse(&source.remove("library.json").ok_or(BAD)?)?;
    let mut remapped = Files::new();
    let mut ids = HashMap::new();
    for track in &mut doc.tracks {
        check(stop)?;
        let song = source.remove(&song_key(track)).ok_or(BAD)?;
        if derived {
            validate_track(Path::new(&song_key(track)), &song, track, stop)?;
        }
        let cover = if track.cover.is_some() {
            Some(source.remove(&cover_key(track)).ok_or(BAD)?)
        } else {
            None
        };
        let id = hex(&track.digest[..16]);
        ids.insert(std::mem::replace(&mut track.id, id), track.id.clone());
        if remapped.insert(song_key(track), song).is_some() {
            return Err(BAD.into());
        }
        if let Some(cover) = cover {
            remapped.insert(cover_key(track), cover);
        }
    }
    for group in &mut doc.groups {
        check(stop)?;
        group.id = hex(&sha256(group.name.as_bytes())[..16]);
        for id in &mut group.members {
            *id = ids.get(id).ok_or(BAD)?.clone();
        }
    }
    remapped.extend(source);
    remapped.insert("library.json".into(), manifest::encode(&doc)?);
    let target = lib.directory().join("migration-verify.pianino.zip");
    let Work::Export(bytes) = export(lib, None, target, stop)?.work else {
        return Err(BAD.into());
    };
    // Keep the original independent wire-format readback for migration.
    let bytes = bytes.into_bytes(stop)?;
    if zip::read_cancellable(&bytes, stop)? != remapped {
        return Err("Повторный экспорт нативной библиотеки отличается от кандидата.".into());
    }
    Ok(())
}
