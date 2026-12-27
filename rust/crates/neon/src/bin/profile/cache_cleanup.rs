//! Explicit maintenance of the 3.18.7 *portable* installation's own
//! regenerable catalog pages and automatic cover images. No guessed scopes,
//! recursive deletion, unknown files, backups, downloaded songs, models,
//! recognition jobs or user metadata. Real cleanup is Windows only, using
//! the legacy .pianino-cache.lock sharing protocol and file-handle deletion.
use super::{destination, hex, revision_check, storage};
use crate::{State, checked_path, redirected, state, verify};
use pianino_midi::{legacy::JsonReader, project_file::sha256};
use std::{
    fmt::Write as _,
    fs::{self, File, OpenOptions},
    io::Read,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

const BAD: &str = "Кэш изменился, недоступен или занят. Повторите расчёт.";
const LOCK: &str = ".pianino-cache.lock";
const MAX_ENTRIES: usize = 4096;
const MAX_BYTES: u64 = 128 * 1024 * 1024;
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Category {
    Pages,
    Covers,
}

impl Category {
    fn parse(value: &str) -> Result<Vec<Self>> {
        match value {
            "pages" => Ok(vec![Self::Pages]),
            "covers" => Ok(vec![Self::Covers]),
            "pages,covers" => Ok(vec![Self::Pages, Self::Covers]),
            _ => Err("Выберите pages, covers или pages,covers.".into()),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Pages => "pages",
            Self::Covers => "covers",
        }
    }

    fn folder(self) -> &'static str {
        match self {
            Self::Pages => "catalog",
            Self::Covers => "covers",
        }
    }

    fn limit(self) -> u64 {
        match self {
            Self::Pages => 1024 * 1024,
            Self::Covers => 2 * 1024 * 1024,
        }
    }

    fn accepts(self, name: &str) -> bool {
        fn lower_hex(text: &str, length: usize) -> bool {
            text.len() == length
                && text
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }
        match self {
            Self::Pages => name
                .strip_suffix(".page.json")
                .is_some_and(|hash| lower_hex(hash, 64)),
            Self::Covers => name
                .strip_prefix("auto-")
                .and_then(|s| s.strip_suffix(".image"))
                .and_then(|s| s.split_once('-'))
                .is_some_and(|(key, hash)| lower_hex(key, 64) && lower_hex(hash, 16)),
        }
    }
}

// A familiar filename alone is insufficient evidence of a legacy cache.
fn page_matches(name: &str, bytes: &[u8]) -> bool {
    fn decode(name: &str, bytes: &[u8]) -> std::result::Result<(), &'static str> {
        const INVALID: &str = "Некорректная страница.";
        let text = std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
            .map_err(|_| INVALID)?;
        let mut reader = JsonReader::new(text);
        let mut query = String::new();
        let mut page = 0u32;
        reader.object(
            &["Version", "QueryUrl", "SavedUtcTicks", "Page"],
            |r, key| {
                match key {
                    "Version" if r.number()? == "1" => (),
                    "Version" => return Err(INVALID),
                    "QueryUrl" => query = r.string()?.into_owned(),
                    "SavedUtcTicks" => {
                        if r.number()?.parse::<u64>().map_err(|_| INVALID)? > 3155378975999999999 {
                            return Err(INVALID);
                        }
                    }
                    "Page" => r.object(&["Page", "HasMore", "Items"], |r, key| {
                        match key {
                            "Page" => page = r.number()?.parse().map_err(|_| INVALID)?,
                            "HasMore" => {
                                r.boolean()?;
                            }
                            "Items" => {
                                let mut count = 0;
                                r.array(|r| {
                                    count += 1;
                                    if count > 500 {
                                        return Err(INVALID);
                                    }
                                    r.object(
                                        &[
                                            "Id",
                                            "Title",
                                            "Author",
                                            "CoverUrl",
                                            "Duration",
                                            "Notes",
                                            "Plays",
                                            "Downloads",
                                            "HasDuration",
                                            "HasNotes",
                                            "HasPlays",
                                            "HasDownloads",
                                        ],
                                        |r, key| {
                                            match key {
                                                "Id" => {
                                                    if r.number()?
                                                        .parse::<u32>()
                                                        .map_err(|_| INVALID)?
                                                        == 0
                                                    {
                                                        return Err(INVALID);
                                                    }
                                                }
                                                "Notes" | "Plays" | "Downloads" => {
                                                    r.number()?
                                                        .parse::<u32>()
                                                        .map_err(|_| INVALID)?;
                                                }
                                                "Title" | "Author" | "CoverUrl" | "Duration" => {
                                                    if !r.null() {
                                                        r.string()?;
                                                    }
                                                }
                                                "HasDuration" | "HasNotes" | "HasPlays"
                                                | "HasDownloads" => {
                                                    r.boolean()?;
                                                }
                                                _ => return Err(INVALID),
                                            }
                                            Ok(())
                                        },
                                    )
                                })?;
                            }
                            _ => return Err(INVALID),
                        }
                        Ok(())
                    })?,
                    _ => return Err(INVALID),
                }
                Ok(())
            },
        )?;
        reader.finish()?;
        let query_page = query
            .rsplit_once("&page=")
            .and_then(|(_, value)| value.parse::<u32>().ok());
        if query.len() > 4096
            || !query.starts_with("https://onlinesequencer.net/sequences?search=")
            || !(1..=10000).contains(&page)
            || query_page != Some(page)
            || name != format!("{}.page.json", hex(&sha256(query.as_bytes())))
        {
            return Err(INVALID);
        }
        Ok(())
    }
    decode(name, bytes).is_ok()
}

fn content_matches(category: Category, name: &str, bytes: &[u8], digest: &[u8; 32]) -> bool {
    match category {
        Category::Pages => page_matches(name, bytes),
        Category::Covers => {
            let image = bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                || bytes.starts_with(b"\xff\xd8\xff")
                || bytes.starts_with(b"GIF87a")
                || bytes.starts_with(b"GIF89a")
                || bytes.starts_with(b"BM");
            image && name.ends_with(&format!("-{}.image", &hex(digest)[..16]))
        }
    }
}

struct Area {
    category: Category,
    path: PathBuf,
    guard: destination::Directory,
}

struct Cache {
    guards: Vec<destination::Directory>,
    identity: [u8; 32],
    areas: Vec<Area>,
}

impl Cache {
    fn open(app: &Path, categories: &[Category]) -> Result<Self> {
        checked_path(app)?;
        let portable = app.join("UserData");
        let profile = app.join("Cache/profiles").join(storage::portable_scope());
        let mut guards = Vec::new();
        // Existing paths only. The plan may not create a lease or directory.
        for path in [
            app.to_owned(),
            portable.clone(),
            portable.join("playlist"),
            app.join("Cache"),
            app.join("Cache/profiles"),
            profile.clone(),
        ] {
            guards.push(destination::Directory::acquire(&path)?);
        }
        let canonical = fs::canonicalize(app).map_err(|_| BAD)?;
        let mut identity = canonical.to_str().ok_or(BAD)?.as_bytes().to_vec();
        identity.extend_from_slice(storage::portable_scope().as_bytes());
        let mut areas = Vec::new();
        for &category in categories {
            let path = profile.join(category.folder());
            let guard = destination::Directory::acquire(&path)?;
            if !matches!(state(&path.join(LOCK)), State::File(_)) {
                return Err("Нет существующей блокировки выбранного кэша 3.18.7.".into());
            }
            areas.push(Area {
                category,
                path,
                guard,
            });
        }
        let cache = Self {
            guards,
            identity: sha256(&identity),
            areas,
        };
        cache.check()?;
        Ok(cache)
    }

    fn check(&self) -> Result<()> {
        for guard in &self.guards {
            guard.check()?;
        }
        for area in &self.areas {
            area.guard.check()?;
        }
        Ok(())
    }
}

#[cfg(windows)]
fn identity(file: &File) -> Result<(u64, u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandle(file: *mut std::ffi::c_void, info: *mut u32) -> i32;
    }
    // BY_HANDLE_FILE_INFORMATION: volume serial, hardlink count, file index.
    let mut info = [0u32; 13];
    // SAFETY: live borrowed handle and writable 13-DWORD structure.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
        return Err(BAD.into());
    }
    Ok((
        u64::from(info[7]),
        (u64::from(info[11]) << 32) | u64::from(info[12]),
        u64::from(info[10]),
    ))
}

#[cfg(unix)]
fn identity(file: &File) -> Result<(u64, u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata().map_err(|_| BAD)?;
    Ok((meta.dev(), meta.ino(), meta.nlink()))
}

#[cfg(not(any(windows, unix)))]
fn identity(_: &File) -> Result<(u64, u64, u64)> {
    Err(BAD.into())
}

#[derive(Debug, PartialEq, Eq)]
struct Stamp {
    size: u64,
    modified: u128,
    volume: u64,
    file: u64,
    hash: [u8; 32],
}

fn stamp(handle: &File, path: &Path, category: Category) -> Result<Stamp> {
    let limit = category.limit();
    let canonical = fs::canonicalize(path).map_err(|_| BAD)?;
    let meta = handle.metadata().map_err(|_| BAD)?;
    if !meta.is_file()
        || redirected(&meta)
        || meta.permissions().readonly()
        || meta.len() == 0
        || meta.len() > limit
        || state(path) != State::File(meta.len())
        || !verify::same_open_path(handle, &canonical)
    {
        return Err(BAD.into());
    }
    let (volume, file, links) = identity(handle)?;
    if links != 1 || file == 0 {
        return Err(BAD.into());
    }
    let modified = meta.modified().map_err(|_| BAD)?;
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    handle
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| BAD)?;
    let after = handle.metadata().map_err(|_| BAD)?;
    if bytes.len() as u64 != meta.len()
        || after.len() != meta.len()
        || after.modified().map_err(|_| BAD)? != modified
        || identity(handle)? != (volume, file, links)
        || state(path) != State::File(meta.len())
        || !verify::same_open_path(handle, &canonical)
    {
        return Err(BAD.into());
    }
    let hash = sha256(&bytes);
    let name = path.file_name().and_then(|s| s.to_str()).ok_or(BAD)?;
    if !category.accepts(name) || !content_matches(category, name, &bytes, &hash) {
        return Err(BAD.into());
    }
    Ok(Stamp {
        size: meta.len(),
        modified: modified
            .duration_since(UNIX_EPOCH)
            .map_err(|_| BAD)?
            .as_nanos(),
        volume,
        file,
        hash,
    })
}

fn open_candidate(path: &Path) -> Result<File> {
    if !matches!(state(path), State::File(_)) {
        return Err(BAD.into());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1).custom_flags(0x00200000);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(0x20000 | 0x800);
    }
    options.open(path).map_err(|_| BAD.into())
}

struct Candidate {
    area: usize,
    name: String,
    stamp: Stamp,
}

struct Plan {
    digest: [u8; 32],
    candidates: Vec<Candidate>,
    skipped: usize,
    bytes: u64,
}

impl Plan {
    fn build(cache: &Cache) -> Result<Self> {
        Self::scan(cache, || false)?.ok_or_else(|| BAD.into())
    }

    // Never expose a digest for a partial inventory. A stop during the
    // protected re-scan must release the leases without touching any file.
    fn scan(cache: &Cache, mut stop: impl FnMut() -> bool) -> Result<Option<Self>> {
        let mut total = 0u64;
        let mut skipped = 0usize;
        let mut scanned = 0usize;
        let mut candidates = Vec::new();
        let mut frame = b"PIANINO-PORTABLE-CACHE-PLAN-1\n".to_vec();
        frame.extend_from_slice(&cache.identity);
        for (index, area) in cache.areas.iter().enumerate() {
            cache.check()?;
            frame.extend_from_slice(area.category.label().as_bytes());
            frame.push(0);
            let mut names = Vec::new();
            for entry in fs::read_dir(&area.path).map_err(|_| BAD)? {
                if stop() {
                    return Ok(None);
                }
                scanned += 1;
                if scanned > MAX_ENTRIES {
                    return Err("Слишком много файлов; очистка не подготовлена.".into());
                }
                let entry = entry.map_err(|_| BAD)?;
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    skipped += 1;
                    continue;
                };
                if name == LOCK {
                    continue;
                }
                if area.category.accepts(name) {
                    names.push(name.to_owned());
                } else {
                    skipped += 1;
                }
            }
            names.sort_unstable();
            for name in names {
                if stop() {
                    return Ok(None);
                }
                area.guard.check()?;
                let path = area.path.join(&name);
                let item =
                    open_candidate(&path).and_then(|handle| stamp(&handle, &path, area.category));
                let Ok(stamp) = item else {
                    skipped += 1;
                    continue;
                };
                total = total.checked_add(stamp.size).ok_or(BAD)?;
                if total > MAX_BYTES {
                    return Err("Выбор превышает 128 МиБ; выберите одну область.".into());
                }
                frame.extend_from_slice(name.as_bytes());
                frame.push(0);
                frame.extend_from_slice(&stamp.size.to_le_bytes());
                frame.extend_from_slice(&stamp.modified.to_le_bytes());
                frame.extend_from_slice(&stamp.volume.to_le_bytes());
                frame.extend_from_slice(&stamp.file.to_le_bytes());
                frame.extend_from_slice(&stamp.hash);
                candidates.push(Candidate {
                    area: index,
                    name,
                    stamp,
                });
            }
        }
        cache.check()?;
        frame.extend_from_slice(&(skipped as u64).to_le_bytes());
        if stop() {
            return Ok(None);
        }
        Ok(Some(Self {
            digest: sha256(&frame),
            candidates,
            skipped,
            bytes: total,
        }))
    }

    fn text(&self, cache: &Cache) -> String {
        let mut out = String::from("PIANINO-PORTABLE-CACHE-PLAN-1\n");
        for (index, area) in cache.areas.iter().enumerate() {
            let rows = self.candidates.iter().filter(|row| row.area == index);
            let count = rows.clone().count();
            let bytes: u64 = rows.map(|row| row.stamp.size).sum();
            writeln!(
                out,
                "category={};files={count};logical-bytes={bytes}",
                area.category.label()
            )
            .unwrap();
        }
        writeln!(out, "eligible.files={}", self.candidates.len()).unwrap();
        writeln!(out, "eligible.logical-bytes={}", self.bytes).unwrap();
        writeln!(out, "skipped.files-or-entries={}", self.skipped).unwrap();
        writeln!(out, "plan.sha256={}", hex(&self.digest)).unwrap();
        out.push_str(
            "scope=legacy-portable-default\nallocation=not-measured\nwrites=none\noffline-cache-may-need-redownload=true\n",
        );
        out
    }

    fn manifest(&self, cache: &Cache) -> pianino_neon::maintenance::CacheManifest {
        use pianino_neon::maintenance::{CacheCategory, CacheFile, CacheManifest, Digest};
        CacheManifest {
            digest: Digest::parse(&hex(&self.digest)).expect("SHA-256 is lower hex"),
            files: self
                .candidates
                .iter()
                .map(|item| CacheFile {
                    category: match cache.areas[item.area].category {
                        Category::Pages => CacheCategory::Pages,
                        Category::Covers => CacheCategory::Covers,
                    },
                    name: item.name.clone(),
                    logical_bytes: item.stamp.size,
                    content_digest: Digest::parse(&hex(&item.stamp.hash))
                        .expect("SHA-256 is lower hex"),
                })
                .collect(),
        }
    }
}

fn plan_text(app: &Path, selection: &str) -> Result<String> {
    let cache = Cache::open(app, &Category::parse(selection)?)?;
    let result = Plan::build(&cache)?.text(&cache);
    cache.check()?;
    Ok(result)
}

pub(super) fn plan(app: &Path, selection: &str) -> Result<()> {
    print!("{}", plan_text(app, selection)?);
    Ok(())
}

fn review_text(app: &Path, selection: &str) -> Result<String> {
    use pianino_neon::maintenance::{Selection, StorageReview};
    let selection_kind = match selection {
        "pages" => Selection::Pages,
        "covers" => Selection::Covers,
        "pages,covers" => Selection::PagesAndCovers,
        _ => return Err("Выберите pages, covers или pages,covers.".into()),
    };
    // One root guard spans the complete read-only review. The scans keep
    // their own original guards and checks. No cleanup lease or writer.
    checked_path(app)?;
    let root = destination::Directory::acquire(app)?;
    let (usage, plan) = std::thread::scope(|scope| -> Result<(String, String)> {
        let usage = std::thread::Builder::new()
            .name("storage-usage".into())
            .spawn_scoped(scope, || storage::report_text(app, "legacy-app"))
            .map_err(|_| BAD)?;
        let plan = plan_text(app, selection);
        let usage = usage.join().map_err(|_| BAD)?;
        Ok((usage?, plan?))
    })?;
    root.check()?;
    StorageReview::frame(selection_kind, &usage, &plan).map_err(|e| e.to_string())
}

pub(super) fn review(app: &Path, selection: &str) -> Result<()> {
    // No partial usage or plan is printed if either task fails.
    print!("{}", review_text(app, selection)?);
    Ok(())
}

fn review_exact_text(app: &Path, selection: &str) -> Result<String> {
    use pianino_neon::maintenance::{CleanupPlan, Selection, StorageReviewV2};
    let selection_kind = match selection {
        "pages" => Selection::Pages,
        "covers" => Selection::Covers,
        "pages,covers" => Selection::PagesAndCovers,
        _ => return Err("Выберите pages, covers или pages,covers.".into()),
    };
    checked_path(app)?;
    let root = destination::Directory::acquire(app)?;
    let (usage, plan, manifest) = std::thread::scope(|scope| -> Result<_> {
        let usage = std::thread::Builder::new()
            .name("storage-usage".into())
            .spawn_scoped(scope, || storage::report_text(app, "legacy-app"))
            .map_err(|_| BAD)?;
        let exact = (|| -> Result<_> {
            let cache = Cache::open(app, &Category::parse(selection)?)?;
            let snapshot = Plan::build(&cache)?;
            let plan = snapshot.text(&cache);
            let parsed = CleanupPlan::parse(selection_kind, &plan).map_err(|e| e.to_string())?;
            let manifest = snapshot
                .manifest(&cache)
                .text(&parsed)
                .map_err(|e| e.to_string())?;
            cache.check()?;
            Ok((plan, manifest))
        })();
        let usage = usage.join().map_err(|_| BAD)?;
        let (plan, manifest) = exact?;
        Ok((usage?, plan, manifest))
    })?;
    root.check()?;
    StorageReviewV2::frame(selection_kind, &usage, &plan, &manifest).map_err(|e| e.to_string())
}

pub(super) fn review_exact(app: &Path, selection: &str) -> Result<()> {
    print!("{}", review_exact_text(app, selection)?);
    Ok(())
}

#[cfg(windows)]
fn lease(area: &Area) -> Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    area.guard.check()?;
    let path = area.path.join(LOCK);
    if !matches!(state(&path), State::File(_)) {
        return Err(BAD.into());
    }
    // Exact legacy FileShare.None lease, existing file only. Do not truncate
    // or create lock files and never acquire another installation's scope.
    let handle = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .custom_flags(0x00200000)
        .open(&path)
        .map_err(|_| "Кэш занят другим процессом или недоступен.")?;
    let meta = handle.metadata().map_err(|_| BAD)?;
    if !meta.is_file()
        || redirected(&meta)
        || identity(&handle)?.2 != 1
        || !verify::same_open_path(&handle, &fs::canonicalize(&path).map_err(|_| BAD)?)
    {
        return Err(BAD.into());
    }
    Ok(handle)
}

#[cfg(windows)]
fn remove(area: &Area, candidate: &Candidate) -> Result<bool> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetFileInformationByHandle(
            file: *mut std::ffi::c_void,
            class: i32,
            info: *const std::ffi::c_void,
            size: u32,
        ) -> i32;
    }
    area.guard.check()?;
    if !area.category.accepts(&candidate.name) {
        return Err(BAD.into());
    }
    let path = area.path.join(&candidate.name);
    if state(&path) != State::File(candidate.stamp.size) {
        return Ok(false);
    }
    // GENERIC_READ | DELETE; no sharing. Readers, writers, replacements,
    // reparse files and other handles cause refusal. Delete the exact
    // checked handle rather than resolving the filename a second time.
    let handle = OpenOptions::new()
        .access_mode(0x80010000)
        .share_mode(0)
        .custom_flags(0x00200000)
        .open(&path);
    let handle = match handle {
        Ok(file) => file,
        Err(e) if matches!(e.raw_os_error(), Some(2 | 32 | 33)) => return Ok(false),
        Err(_) => return Err(BAD.into()),
    };
    if stamp(&handle, &path, area.category)? != candidate.stamp {
        return Ok(false);
    }
    area.guard.check()?;
    // FILE_DISPOSITION_INFO { BOOLEAN DeleteFile; }, class FileDispositionInfo=4.
    let delete: u8 = 1;
    // SAFETY: handle has DELETE access; one-byte BOOLEAN lives through call.
    if unsafe {
        SetFileInformationByHandle(handle.as_raw_handle(), 4, (&delete as *const u8).cast(), 1)
    } == 0
    {
        return Err(BAD.into());
    }
    drop(handle);
    if state(&path) != State::Missing {
        return Err(BAD.into());
    }
    Ok(true)
}

#[cfg(windows)]
#[derive(Default)]
struct Outcome {
    removed: usize,
    bytes: u64,
    failed: usize,
    skipped: usize,
    cancelled: bool,
    interrupted: bool,
    remaining: usize,
}

#[cfg(windows)]
fn execute(cache: &Cache, plan: &Plan, mut stop: impl FnMut() -> bool) -> Outcome {
    let mut result = Outcome::default();
    for (index, row) in plan.candidates.iter().enumerate() {
        if stop() {
            result.cancelled = true;
            result.remaining = plan.candidates.len() - index;
            break;
        }
        if cache.check().is_err() {
            result.interrupted = true;
            result.remaining = plan.candidates.len() - index;
            break;
        }
        match remove(&cache.areas[row.area], row) {
            Ok(true) => {
                result.removed += 1;
                result.bytes += row.stamp.size;
            }
            Ok(false) => result.skipped += 1,
            Err(_) => result.failed += 1,
        }
    }
    result
}

pub(super) fn apply(
    app: &Path,
    selection: &str,
    expected: &str,
    cancel: Option<&Path>,
) -> Result<()> {
    let expected = revision_check::hash(expected)?;
    if let Some(cancel) = cancel {
        checked_path(cancel)?;
        // A stop signal is a file, not a directory. Canonicalize its
        // parent (possibly missing), then compare the exact final component.
        let app_id = super::comparable(super::directory_identity(app)?);
        let stop_id = super::comparable(
            super::directory_identity(cancel.parent().ok_or(BAD)?)?
                .join(cancel.file_name().ok_or(BAD)?),
        );
        if stop_id.starts_with(&app_id) || app_id.starts_with(&stop_id) {
            return Err("Файл отмены должен находиться вне установки.".into());
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (app, selection, expected, cancel);
        Err("Запись в прежний кэш поддерживается только Windows.".into())
    }
    #[cfg(windows)]
    {
        let cache = Cache::open(app, &Category::parse(selection)?)?;
        // Acquire all selected leases before re-planning or deleting any file.
        let leases: Vec<_> = cache.areas.iter().map(lease).collect::<Result<_>>()?;
        let stop = || cancel.is_some_and(|p| state(p) != State::Missing);
        let Some(current) = Plan::scan(&cache, stop)? else {
            drop(leases);
            println!("PIANINO-PORTABLE-CACHE-RESULT-1");
            println!("removed.files=0");
            println!("removed.logical-bytes=0");
            println!("cancelled=true");
            println!("interrupted=false");
            println!("preflight.complete=false");
            println!("errors.files=0");
            println!("allocation=not-measured");
            println!("recalculate=true");
            return Ok(());
        };
        if current.digest != expected {
            return Err("План очистки изменился. Ничего не удалено.".into());
        }
        let outcome = execute(&cache, &current, stop);
        drop(leases);
        println!("PIANINO-PORTABLE-CACHE-RESULT-1");
        println!("removed.files={}", outcome.removed);
        println!("removed.logical-bytes={}", outcome.bytes);
        println!("skipped.preflight={}", current.skipped);
        println!("preflight.complete=true");
        println!("skipped.changed-or-in-use={}", outcome.skipped);
        println!("errors.files={}", outcome.failed);
        println!("remaining.files={}", outcome.remaining);
        println!("cancelled={}", outcome.cancelled);
        println!("interrupted={}", outcome.interrupted);
        println!("allocation=not-measured");
        println!("recalculate=true");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "pn-cleanup-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            fs::create_dir_all(root.join("UserData/playlist")).unwrap();
            let f = Self(root);
            for c in [Category::Pages, Category::Covers] {
                let dir = f.area(c);
                fs::create_dir_all(&dir).unwrap();
                fs::write(dir.join(LOCK), b"").unwrap();
            }
            f
        }

        fn area(&self, category: Category) -> PathBuf {
            self.0
                .join("Cache/profiles")
                .join(storage::portable_scope())
                .join(category.folder())
        }

        fn page(&self, page: u32) -> PathBuf {
            let query = format!(
                "https://onlinesequencer.net/sequences?search=fixture&sort=1&date=1&type=1&page={page}"
            );
            let path = self
                .area(Category::Pages)
                .join(format!("{}.page.json", hex(&sha256(query.as_bytes()))));
            fs::write(&path, format!(r#"{{"Version":1,"QueryUrl":"{query}","SavedUtcTicks":1,"Page":{{"Page":{page},"HasMore":false,"Items":[{{"Id":17,"Title":"Тест","Author":"Автор","CoverUrl":null,"Duration":"","Notes":0,"Plays":12,"Downloads":3,"HasDuration":false,"HasNotes":false,"HasPlays":true,"HasDownloads":true}}]}}}}"#)).unwrap();
            path
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn combined_read_only_review_preserves_exact_reports_and_protected_bytes() {
        use pianino_neon::maintenance::{Selection, StorageReview};
        let f = Fixture::new();
        let page = f.page(1);
        let original = fs::read(&page).unwrap();
        let protected = f.0.join("UserData/playlist/keep.mid");
        fs::write(&protected, b"private fixture").unwrap();
        for (wire, selection) in [
            ("pages", Selection::Pages),
            ("covers", Selection::Covers),
            ("pages,covers", Selection::PagesAndCovers),
        ] {
            let usage = storage::report_text(&f.0, "legacy-app").unwrap();
            let plan = plan_text(&f.0, wire).unwrap();
            let reference = StorageReview::frame(selection, &usage, &plan).unwrap();
            assert_eq!(review_text(&f.0, wire).unwrap(), reference);
        }
        assert!(review_text(&f.0, "other").is_err());
        fs::remove_file(f.area(Category::Covers).join(LOCK)).unwrap();
        assert!(review_text(&f.0, "pages,covers").is_err());
        assert_eq!(fs::read(page).unwrap(), original);
        assert_eq!(fs::read(protected).unwrap(), b"private fixture");
    }

    #[test]
    fn exact_manifest_and_plan_share_one_snapshot_and_never_touch_protected_bytes() {
        use pianino_neon::maintenance::{Selection, StorageReviewV2};
        let f = Fixture::new();
        let pages = [f.page(1), f.page(2)];
        let cover_bytes = b"GIF89a fixture";
        let cover = f.area(Category::Covers).join(format!(
            "auto-{}-{}.image",
            "a".repeat(64),
            &hex(&sha256(cover_bytes))[..16]
        ));
        fs::write(&cover, cover_bytes).unwrap();
        let protected = f.0.join("UserData/playlist/keep.pianino");
        fs::write(&protected, b"private project fixture").unwrap();
        let unknown = f.area(Category::Pages).join("not-cache.mid");
        fs::write(&unknown, b"protected input fixture").unwrap();
        let files: Vec<_> = pages
            .into_iter()
            .chain([cover, protected, unknown])
            .map(|path| {
                let bytes = fs::read(&path).unwrap();
                (path, bytes)
            })
            .collect();
        for selection in [
            Selection::Pages,
            Selection::Covers,
            Selection::PagesAndCovers,
        ] {
            let text = review_exact_text(&f.0, selection.argument()).unwrap();
            let review = StorageReviewV2::parse(selection, &text).unwrap();
            let cache = Cache::open(&f.0, &Category::parse(selection.argument()).unwrap()).unwrap();
            let plan = Plan::build(&cache).unwrap();
            assert_eq!(review.plan.digest.hex(), hex(&plan.digest));
            assert_eq!(review.manifest, plan.manifest(&cache));
            for file in &review.manifest.files {
                let bytes = fs::read(f.0.join(file.relative_path())).unwrap();
                assert_eq!(file.logical_bytes, bytes.len() as u64);
                assert_eq!(file.content_digest.hex(), hex(&sha256(&bytes)));
            }
        }
        for (path, bytes) in files {
            assert_eq!(fs::read(path).unwrap(), bytes);
        }
    }

    #[test]
    fn same_size_cache_change_revokes_digest_and_cannot_reuse_old_exact_manifest() {
        use pianino_neon::maintenance::{Selection, StorageReviewV2};
        let f = Fixture::new();
        let page = f.page(1);
        let before =
            StorageReviewV2::parse(Selection::Pages, &review_exact_text(&f.0, "pages").unwrap())
                .unwrap();
        let changed = fs::read_to_string(&page).unwrap().replace("Тест", "Иной");
        assert_eq!(changed.len() as u64, before.plan.candidates.logical_bytes);
        fs::write(&page, changed).unwrap();
        let after =
            StorageReviewV2::parse(Selection::Pages, &review_exact_text(&f.0, "pages").unwrap())
                .unwrap();
        assert_eq!(before.plan.candidates, after.plan.candidates);
        assert_ne!(before.plan.digest, after.plan.digest);
        assert_ne!(
            before.manifest.files[0].content_digest,
            after.manifest.files[0].content_digest
        );
        assert!(before.manifest.validate(&after.plan).is_err());
    }

    #[test]
    #[ignore = "paired real 10000-file read-only storage review measurement"]
    fn measured_combined_storage_review_10000() {
        use pianino_neon::maintenance::{Selection, StorageReview};
        use std::time::Instant;
        let f = Fixture::new();
        for group in 0..100 {
            let folder = f.0.join(format!("UserData/playlist/group-{group:03}"));
            fs::create_dir(&folder).unwrap();
            for i in 0..100 {
                fs::write(folder.join(format!("{i:03}.mid")), b"protected fixture").unwrap();
            }
        }
        for i in 1..=64 {
            f.page(i);
        }
        let selection = Selection::PagesAndCovers;
        let serial = || {
            let start = Instant::now();
            let usage = storage::report_text(&f.0, "legacy-app").unwrap();
            let plan = plan_text(&f.0, selection.argument()).unwrap();
            let result = StorageReview::frame(selection, &usage, &plan).unwrap();
            (result, start.elapsed().as_secs_f64() * 1000.)
        };
        let combined = || {
            let start = Instant::now();
            let result = review_text(&f.0, selection.argument()).unwrap();
            (result, start.elapsed().as_secs_f64() * 1000.)
        };
        let (reference, _) = serial();
        let parsed = StorageReview::parse(selection, &reference).unwrap();
        assert!(parsed.usage.complete);
        assert_eq!(parsed.usage.total.files, 10_066);
        assert_eq!(parsed.plan.candidates.files, 64);
        let mut a = Vec::new();
        let mut b = Vec::new();
        for pair in 0..5 {
            let ((old, old_ms), (new, new_ms)) = if pair % 2 == 0 {
                let old = serial();
                let new = combined();
                (old, new)
            } else {
                let new = combined();
                let old = serial();
                (old, new)
            };
            assert_eq!(old, reference);
            assert_eq!(new, reference);
            a.push(old_ms);
            b.push(new_ms);
            println!(
                "PN_STORAGE_REVIEW_PAIR pair={pair} serial_ms={old_ms:.6} combined_ms={new_ms:.6}"
            );
        }
        a.sort_by(f64::total_cmp);
        b.sort_by(f64::total_cmp);
        println!(
            "PN_STORAGE_REVIEW_RESULT pairs=5 files=10066 candidates=64 serial_median_ms={:.6} combined_median_ms={:.6}",
            a[2], b[2]
        );
    }

    #[test]
    fn cancelled_inventory_has_no_publishable_partial_digest() {
        let f = Fixture::new();
        let paths = [f.page(1), f.page(2), f.page(3)];
        let cache = Cache::open(&f.0, &[Category::Pages]).unwrap();
        let original = Plan::build(&cache).unwrap();
        let mut total = 0;
        let full = Plan::scan(&cache, || {
            total += 1;
            false
        })
        .unwrap()
        .unwrap();
        assert_eq!(original.digest, full.digest);
        assert!(total >= 7);
        for stop in 1..=total {
            let mut calls = 0;
            let partial = Plan::scan(&cache, || {
                calls += 1;
                calls == stop
            })
            .unwrap();
            assert!(partial.is_none());
            assert_eq!(calls, stop);
        }
        assert!(paths.iter().all(|p| p.exists()));
        assert_eq!(Plan::build(&cache).unwrap().digest, original.digest);
    }

    #[test]
    fn only_writer_names_in_exact_portable_scope_are_candidates() {
        let f = Fixture::new();
        let page = f.page(1);
        let original = fs::read(&page).unwrap();
        let pages = f.area(Category::Pages);
        for name in ["os-1.song.json", "view.json", "unknown", "other.page.json"] {
            fs::write(pages.join(name), b"keep").unwrap();
        }
        fs::write(page.with_extension("json.bak"), b"backup").unwrap();
        let alias = pages.join(format!("{}.page.json", "b".repeat(64)));
        fs::hard_link(&page, &alias).unwrap();
        let cache = Cache::open(&f.0, &[Category::Pages]).unwrap();
        let held = Plan::build(&cache).unwrap();
        assert!(held.candidates.is_empty());
        fs::remove_file(alias).unwrap();
        let first = Plan::build(&cache).unwrap();
        assert_eq!(first.candidates.len(), 1);
        assert_eq!(first.bytes, original.len() as u64);
        assert_eq!(first.digest, Plan::build(&cache).unwrap().digest);
        fs::write(&page, b"edit").unwrap();
        assert_ne!(first.digest, Plan::build(&cache).unwrap().digest);
        assert_eq!(fs::read(page).unwrap(), b"edit");
        assert!(!Category::Covers.accepts(&format!(
            "user-{}-{}.image",
            "a".repeat(64),
            "b".repeat(16)
        )));
    }

    #[cfg(windows)]
    #[test]
    fn cancellation_and_locked_file_preserve_remaining_and_protected_data() {
        use std::os::windows::fs::OpenOptionsExt;
        let f = Fixture::new();
        for page in 1..=3 {
            f.page(page);
        }
        let keep = f.0.join("UserData/playlist/original.mid");
        fs::write(&keep, b"keep").unwrap();
        let cache = Cache::open(&f.0, &[Category::Pages]).unwrap();
        let plan = Plan::build(&cache).unwrap();
        let paths: Vec<_> = plan
            .candidates
            .iter()
            .map(|row| cache.areas[row.area].path.join(&row.name))
            .collect();
        assert_eq!(paths.len(), 3);
        let original_b = fs::read(&paths[1]).unwrap();
        let guard = lease(&cache.areas[0]).unwrap();
        assert!(lease(&cache.areas[0]).is_err());
        let locked = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&paths[1])
            .unwrap();
        let mut calls = 0;
        let result = execute(&cache, &plan, || {
            calls += 1;
            calls > 2
        });
        assert_eq!(result.removed, 1);
        assert_eq!(result.bytes, plan.candidates[0].stamp.size);
        assert_eq!(result.skipped, 1);
        assert_eq!(result.failed, 0);
        assert_eq!(result.remaining, 1);
        assert!(result.cancelled);
        assert!(!paths[0].exists() && paths[2].exists());
        drop(locked);
        drop(guard);
        assert_eq!(fs::read(&paths[1]).unwrap(), original_b);
        assert_eq!(fs::read(keep).unwrap(), b"keep");
        assert_ne!(plan.digest, Plan::build(&cache).unwrap().digest);
    }
}
