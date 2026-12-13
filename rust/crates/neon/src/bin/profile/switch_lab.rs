//! A detached profile-selection laboratory. Immutable native snapshots only.
//! The running studio does not consume this journal. No legacy/active files
//! are moved, overwritten or deleted. The single commit point is a same-volume
//! no-replace rename; the chain, not a timestamp or a temporary file, selects
//! the current snapshot. Recovery preserves abandoned prepared records.
use super::{comparable, destination, directory_identity, hex, native, probe, revision_check};
use crate::{State, bundle, checked_path, redirected, state, verify};
use pianino_midi::project_file::sha256;
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::Read,
    path::{Path, PathBuf},
};

const BAD: &str = "Журнал переключения повреждён или изменился.";
const BUSY: &str = "Стенд занят другой операцией; повторите проверку.";
const STALE: &str = "Состояние изменилось; подтвердите свежий SHA-256.";
const MARKER: &[u8] = b"PIANINO-SWITCH-LAB-1\n";
const LOCK: &[u8] = b"PIANINO-SWITCH-LOCK-1\n";
#[cfg(test)]
const ZERO: [u8; 32] = [0; 32];
const MAX_GENERATION: u32 = 4096;
const MAX_RECORD: u64 = 4096;
type Result<T> = std::result::Result<T, String>;

fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    Ok(verify::read_stable_limited(
        &probe(path.to_owned(), "switch-journal"),
        limit,
    )?)
}

fn digest(value: &str) -> Result<[u8; 32]> {
    Ok(revision_check::hash(value)?)
}

fn isolated(path: &Path) -> Result<()> {
    checked_path(path)?;
    if path
        .file_name()
        .is_none_or(|n| n.eq_ignore_ascii_case("NeonPreview"))
    {
        return Err("Укажите отдельный стенд, не рабочий профиль.".into());
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let active = PathBuf::from(local).join("PianinoStudio/NeonPreview");
        if active.is_absolute() {
            let active = comparable(directory_identity(&active)?);
            let path = comparable(directory_identity(path)?);
            if active.starts_with(&path) || path.starts_with(&active) {
                return Err("Стенд пересекается с рабочим профилем.".into());
            }
        }
    }
    Ok(())
}

fn sync_dir(path: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(path)
        .and_then(|f| f.sync_all())
        .map_err(|_| "Не подтверждена запись каталога; проверьте журнал.")?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

// Never replace a destination, even if it appeared after the preflight.
// The caller retains directory guards and the exclusive cooperating lock.
#[cfg(windows)]
fn move_new(from: &Path, to: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    let source = fs::canonicalize(from).map_err(|_| BAD)?;
    let target = fs::canonicalize(to.parent().ok_or(BAD)?)
        .map_err(|_| BAD)?
        .join(to.file_name().ok_or(BAD)?);
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let from = wide(&source);
    let to = wide(&target);
    // SAFETY: both nul-terminated paths live through the call. No replace,
    // no cross-volume copy, MOVEFILE_WRITE_THROUGH.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 8) } == 0 {
        return Err("Не удалось атомарно опубликовать запись; проверьте журнал.".into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn move_new(from: &Path, to: &Path) -> Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    unsafe extern "C" {
        fn renameat2(
            olddirfd: i32,
            oldpath: *const std::ffi::c_char,
            newdirfd: i32,
            newpath: *const std::ffi::c_char,
            flags: u32,
        ) -> i32;
    }
    let from = CString::new(from.as_os_str().as_bytes()).map_err(|_| BAD)?;
    let to = CString::new(to.as_os_str().as_bytes()).map_err(|_| BAD)?;
    // SAFETY: both C strings live through the call. AT_FDCWD is -100,
    // RENAME_NOREPLACE is 1; a filesystem without support must fail closed.
    if unsafe { renameat2(-100, from.as_ptr(), -100, to.as_ptr(), 1) } != 0 {
        return Err("Не удалось атомарно опубликовать запись; проверьте журнал.".into());
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn move_new(_: &Path, _: &Path) -> Result<()> {
    Err("Атомарное переключение на этой ОС не проверено.".into())
}

// flock belongs to the open file description, not to a descriptor number.
// A concurrent fork can briefly retain a CLOEXEC descriptor until exec.
// Release our lock explicitly on normal Drop, rather than relying on the
// last inherited descriptor closing. Abrupt exit still uses OS cleanup.
struct Lock {
    _file: File,
}

#[cfg(target_os = "linux")]
fn flock(file: &File, operation: i32) -> i32 {
    use std::os::unix::io::AsRawFd;
    unsafe extern "C" {
        fn flock(fd: i32, operation: i32) -> i32;
    }
    // SAFETY: owned live file descriptor; operation is LOCK_EX|LOCK_NB or
    // LOCK_UN. No pointer or memory is passed to the kernel.
    unsafe { flock(file.as_raw_fd(), operation) }
}

#[cfg(target_os = "linux")]
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = flock(&self._file, 8);
    }
}

fn lock(path: &Path) -> Result<Lock> {
    if state(path) != State::File(LOCK.len() as u64) {
        return Err(BAD.into());
    }
    let canonical = fs::canonicalize(path).map_err(|_| BAD)?;
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0).custom_flags(0x00200000);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(0x20000 | 0x800);
        let file = options.open(path).map_err(|_| BUSY)?;
        if flock(&file, 2 | 4) != 0 {
            return Err(BUSY.into());
        }
        let mut lock = Lock { _file: file };
        check_lock(&mut lock._file, path, &canonical)?;
        Ok(lock)
    }
    #[cfg(windows)]
    {
        let mut lock = Lock {
            _file: options.open(path).map_err(|_| BUSY)?,
        };
        check_lock(&mut lock._file, path, &canonical)?;
        Ok(lock)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    Err("Блокировка стенда на этой ОС не проверена.".into())
}

fn check_lock(file: &mut File, path: &Path, canonical: &Path) -> Result<()> {
    let meta = file.metadata().map_err(|_| BAD)?;
    if !meta.is_file()
        || redirected(&meta)
        || meta.len() != LOCK.len() as u64
        || !verify::same_open_path(file, canonical)
    {
        return Err(BAD.into());
    }
    let mut bytes = Vec::new();
    file.take(128)
        .read_to_end(&mut bytes)
        .map_err(|_| BAD)?;
    if bytes != LOCK {
        return Err(BAD.into());
    }
    #[cfg(unix)]
    {
        let again = File::open(path).map_err(|_| BAD)?;
        if !verify::same_identity(file, &again) || state(path) != State::File(LOCK.len() as u64) {
            return Err(BAD.into());
        }
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn id_ok(id: &str) -> bool {
    id.len() <= 48
        && id.starts_with("rev-")
        && id.len() > 4
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.ends_with('-')
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Revision {
    id: String,
    manifest: [u8; 32],
}
impl Revision {
    fn new(id: &str, hash: &str) -> Result<Self> {
        if !id_ok(id) {
            return Err("Нужно локальное имя rev-... без путей и пробелов.".into());
        }
        Ok(Self {
            id: id.into(),
            manifest: digest(hash)?,
        })
    }

    fn text(&self) -> String {
        format!("{}:{}", self.id, hex(&self.manifest))
    }
}

fn selection(value: &Option<Revision>) -> String {
    value.as_ref().map_or_else(|| "-".into(), Revision::text)
}

fn parse_selection(value: &str) -> Result<Option<Revision>> {
    if value == "-" {
        return Ok(None);
    }
    let (id, hash) = value.split_once(':').ok_or(BAD)?;
    Ok(Some(Revision::new(id, hash)?))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Head {
    generation: u32,
    hash: [u8; 32],
    current: Option<Revision>,
    previous: Option<Revision>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Select,
    Rollback,
}
impl Action {
    fn text(self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::Rollback => "rollback",
        }
    }
}

fn record(head: &Head, action: Action, next: &Option<Revision>) -> Result<Vec<u8>> {
    if head.generation >= MAX_GENERATION
        || *next == head.current
        || match action {
            Action::Select => next.is_none(),
            Action::Rollback => head.generation == 0 || *next != head.previous,
        }
    {
        return Err("Недопустимое переключение или исчерпан лимит журнала.".into());
    }
    let body = format!(
        "PIANINO-SWITCH-COMMIT-1\ngeneration={}\nparent={}\naction={}\ncurrent={}\nprevious={}\n",
        head.generation + 1,
        hex(&head.hash),
        action.text(),
        selection(next),
        selection(&head.current)
    );
    let checksum = hex(&sha256(body.as_bytes()));
    Ok(format!("{body}sha256={checksum}\n").into_bytes())
}

fn field<'a>(lines: &mut impl Iterator<Item = &'a str>, prefix: &str) -> Result<&'a str> {
    lines
        .next()
        .and_then(|s| s.strip_prefix(prefix))
        .ok_or_else(|| BAD.into())
}

fn advance(head: &Head, bytes: &[u8]) -> Result<Head> {
    let text = std::str::from_utf8(bytes).map_err(|_| BAD)?;
    let mut lines = text.lines();
    if lines.next() != Some("PIANINO-SWITCH-COMMIT-1") {
        return Err(BAD.into());
    }
    let generation: u32 = field(&mut lines, "generation=")?.parse().map_err(|_| BAD)?;
    let parent = digest(field(&mut lines, "parent=")?)?;
    let action = match field(&mut lines, "action=")? {
        "select" => Action::Select,
        "rollback" => Action::Rollback,
        _ => return Err(BAD.into()),
    };
    let current = parse_selection(field(&mut lines, "current=")?)?;
    let previous = parse_selection(field(&mut lines, "previous=")?)?;
    if generation != head.generation + 1
        || parent != head.hash
        || previous != head.current
        || record(head, action, &current)? != bytes
    {
        return Err(BAD.into());
    }
    Ok(Head {
        generation,
        hash: sha256(bytes),
        current,
        previous,
    })
}

fn commit_name(generation: u32) -> String {
    format!("{generation:08}.commit")
}

pub(super) fn init(path: &Path) -> Result<()> {
    isolated(path)?;
    if state(path) != State::Missing {
        return Err("Стенд должен быть новым каталогом.".into());
    }
    let parent = path.parent().ok_or(BAD)?;
    let parent_guard = destination::Directory::acquire(parent)?;
    fs::create_dir(path).map_err(|_| BAD)?;
    let root = destination::Directory::acquire(path)?;
    for child in ["revisions", "journal", "recovery"] {
        root.check()?;
        fs::create_dir(path.join(child)).map_err(|_| BAD)?;
    }
    bundle::create(&path.join("switch.lock"), LOCK)?;
    bundle::create(&path.join("switch-lab.manifest"), MARKER)?;
    root.check()?;
    parent_guard.check()?;
    sync_dir(path)?;
    sync_dir(parent)?;
    println!("Создан изолированный стенд. Рабочий профиль не выбран и не изменён.");
    Ok(())
}

struct Lab {
    path: PathBuf,
    root: destination::Directory,
    journal: destination::Directory,
    revisions: destination::Directory,
    recovery: destination::Directory,
    _lock: Lock,
}

impl Lab {
    fn open(path: &Path) -> Result<Self> {
        isolated(path)?;
        let root = destination::Directory::acquire(path)?;
        if read(&path.join("switch-lab.manifest"), 128)? != MARKER {
            return Err(BAD.into());
        }
        let lock = lock(&path.join("switch.lock"))?;
        let result = Self {
            path: path.to_owned(),
            journal: destination::Directory::acquire(&path.join("journal"))?,
            revisions: destination::Directory::acquire(&path.join("revisions"))?,
            recovery: destination::Directory::acquire(&path.join("recovery"))?,
            root,
            _lock: lock,
        };
        result.check()?;
        Ok(result)
    }

    fn check(&self) -> Result<()> {
        self.root.check()?;
        self.journal.check()?;
        self.revisions.check()?;
        self.recovery.check()?;
        if read(&self.path.join("switch-lab.manifest"), 128)? != MARKER {
            return Err(BAD.into());
        }
        Ok(())
    }

    fn pending(&self) -> PathBuf {
        self.path.join("journal/pending")
    }

    fn journal(&self) -> Result<(Head, HashMap<String, [u8; 32]>)> {
        self.check()?;
        let dir = self.path.join("journal");
        let mut count = 0u32;
        for entry in fs::read_dir(&dir).map_err(|_| BAD)? {
            let entry = entry.map_err(|_| BAD)?;
            let name = entry.file_name();
            let name = name.to_str().ok_or(BAD)?;
            if name == "pending" {
                if !matches!(state(&entry.path()), State::File(n) if n <= MAX_RECORD) {
                    return Err(BAD.into());
                }
                continue;
            }
            let num: u32 = name
                .strip_suffix(".commit")
                .ok_or(BAD)?
                .parse()
                .map_err(|_| BAD)?;
            if num == 0 || num > MAX_GENERATION || commit_name(num) != name {
                return Err(BAD.into());
            }
            count += 1;
            if count > MAX_GENERATION {
                return Err(BAD.into());
            }
        }
        let mut head = Head::default();
        let mut identities = HashMap::new();
        for generation in 1..=count {
            head = advance(
                &head,
                &read(&dir.join(commit_name(generation)), MAX_RECORD)?,
            )?;
            if head.current.as_ref().is_some_and(|rev| {
                identities
                    .insert(rev.id.clone(), rev.manifest)
                    .is_some_and(|old| old != rev.manifest)
            }) {
                return Err("Имя ревизии повторно связано с другим манифестом.".into());
            }
        }
        self.check()?;
        Ok((head, identities))
    }

    fn head(&self) -> Result<Head> {
        self.journal().map(|(head, _)| head)
    }

    fn pending_bytes(&self) -> Result<Option<Vec<u8>>> {
        let path = self.pending();
        if state(&path) == State::Missing {
            Ok(None)
        } else {
            Ok(Some(read(&path, MAX_RECORD)?))
        }
    }

    fn verify_revision(&self, rev: &Option<Revision>) -> Result<()> {
        self.check()?;
        if let Some(rev) = rev {
            let path = self.path.join("revisions").join(&rev.id);
            let guard = destination::Directory::acquire(&path)?;
            native::check(&path, &hex(&rev.manifest))?;
            guard.check()?;
        }
        self.check()
    }

    fn report(&self, head: &Head) -> Result<()> {
        println!("Switch generation: {}", head.generation);
        println!("Switch HEAD SHA-256: {}", hex(&head.hash));
        println!("Switch current: {}", selection(&head.current));
        println!("Switch previous: {}", selection(&head.previous));
        if let Some(bytes) = self.pending_bytes()? {
            println!("Switch pending SHA-256: {}", hex(&sha256(&bytes)));
        } else {
            println!("Switch pending: none");
        }
        Ok(())
    }

    fn require_head(&self, expected: &str) -> Result<Head> {
        let head = self.head()?;
        if head.hash != digest(expected)? {
            return Err(STALE.into());
        }
        Ok(head)
    }

    // A single publication boundary. The hook is used only by tests to kill
    // a child process exactly before/after that boundary.
    fn commit(
        &self,
        head: &Head,
        action: Action,
        next: &Option<Revision>,
        validate: impl Fn() -> Result<()>,
        boundary: impl Fn(Phase),
    ) -> Result<Head> {
        let (actual, identities) = self.journal()?;
        if self.pending_bytes()?.is_some() || actual != *head {
            return Err("Есть незавершённая запись или изменился HEAD.".into());
        }
        if next.as_ref().is_some_and(|rev| {
            identities
                .get(&rev.id)
                .is_some_and(|old| *old != rev.manifest)
        }) {
            return Err("Имя уже связано с другой ревизией. Выберите новое имя.".into());
        }
        let bytes = record(head, action, next)?;
        validate()?;
        self.check()?;
        let pending = self.pending();
        bundle::create(&pending, &bytes)?;
        sync_dir(&self.path.join("journal"))?;
        boundary(Phase::Prepared);
        if self.head()? != *head || self.pending_bytes()?.as_ref() != Some(&bytes) {
            return Err(STALE.into());
        }
        validate()?;
        self.check()?;
        if self.head()? != *head || self.pending_bytes()?.as_ref() != Some(&bytes) {
            return Err(STALE.into());
        }
        let committed = self
            .path
            .join("journal")
            .join(commit_name(head.generation + 1));
        move_new(&pending, &committed)?;
        boundary(Phase::Published);
        sync_dir(&self.path.join("journal"))?;
        let expected = advance(head, &bytes)?;
        let actual = self.head()?;
        if actual != expected || self.pending_bytes()?.is_some() {
            return Err("Результат публикации не подтверждён; проверьте журнал.".into());
        }
        Ok(actual)
    }

    fn recover(&self, expected: &str, pending_hash: &str) -> Result<Head> {
        let head = self.require_head(expected)?;
        let bytes = self.pending_bytes()?.ok_or("Нет незавершённой записи.")?;
        let hash = sha256(&bytes);
        if hash != digest(pending_hash)? {
            return Err(STALE.into());
        }
        self.check()?;
        let name = format!("{}.pending", hex(&hash));
        let target = self.path.join("recovery").join(name);
        if self.head()? != head || self.pending_bytes()?.as_ref() != Some(&bytes) {
            return Err(STALE.into());
        }
        match state(&target) {
            State::Missing => move_new(&self.pending(), &target)?,
            State::File(_) if read(&target, MAX_RECORD)? == bytes => {
                // The exact evidence was already archived on a previous
                // recovery. Never replace it, or discard unique bytes.
                fs::remove_file(self.pending()).map_err(|_| BAD)?;
            }
            _ => return Err(BAD.into()),
        }
        sync_dir(&self.path.join("recovery"))?;
        sync_dir(&self.path.join("journal"))?;
        if read(&target, MAX_RECORD)? != bytes
            || self.head()? != head
            || self.pending_bytes()?.is_some()
        {
            return Err(BAD.into());
        }
        Ok(head)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Prepared,
    Published,
}

pub(super) fn status(path: &Path, expected: Option<&str>) -> Result<()> {
    let lab = Lab::open(path)?;
    let head = lab.head()?;
    lab.report(&head)?;
    // An independently retained HEAD also detects removal of the final
    // valid commit(s), which internal chain checks alone cannot detect.
    if expected
        .map(digest)
        .transpose()?
        .is_some_and(|hash| hash != head.hash)
    {
        return Err(STALE.into());
    }
    // Never auto-fallback to a different revision after corruption.
    lab.verify_revision(&head.current)?;
    if lab.pending_bytes()?.is_some() {
        return Err("Незавершённая запись требует явного восстановления.".into());
    }
    println!("Стенд проверен. Приложение не переключалось.");
    Ok(())
}

pub(super) fn select(path: &Path, id: &str, hash: &str, expected: &str) -> Result<()> {
    let lab = Lab::open(path)?;
    let head = lab.require_head(expected)?;
    let next = Some(Revision::new(id, hash)?);
    let result = lab.commit(
        &head,
        Action::Select,
        &next,
        || {
            lab.verify_revision(&head.current)?;
            lab.verify_revision(&next)
        },
        |_| {},
    )?;
    lab.report(&result)?;
    println!("Указатель стенда переключён. Рабочий профиль не изменён.");
    Ok(())
}

pub(super) fn rollback(path: &Path, expected: &str) -> Result<()> {
    let lab = Lab::open(path)?;
    let head = lab.require_head(expected)?;
    let next = head.previous.clone();
    // The current snapshot can be damaged: do not overwrite or delete it.
    // Validate the actual rollback target, not the broken current data.
    let result = lab.commit(
        &head,
        Action::Rollback,
        &next,
        || lab.verify_revision(&next),
        |_| {},
    )?;
    lab.report(&result)?;
    println!("Указатель стенда возвращён. Все ревизии сохранены.");
    Ok(())
}

pub(super) fn prepare_start(path: &Path, expected: &str, output: &Path) -> Result<()> {
    let lab = Lab::open(path)?;
    let head = lab.require_head(expected)?;
    if lab.pending_bytes()?.is_some() {
        return Err("Незавершённая запись требует явного восстановления.".into());
    }
    let selected = head
        .current
        .as_ref()
        .ok_or("Стенд не содержит выбранной ревизии.")?;
    super::first_start::outside_lab(path, output)?;
    lab.verify_revision(&head.current)?;
    super::first_start::prepare(
        &path.join("revisions").join(&selected.id),
        &hex(&selected.manifest),
        output,
        Some(head.hash),
    )?;
    if lab.require_head(expected)? != head || lab.pending_bytes()?.is_some() {
        return Err(STALE.into());
    }
    Ok(())
}

pub(super) fn recover(path: &Path, expected: &str, pending_hash: &str) -> Result<()> {
    let lab = Lab::open(path)?;
    let head = lab.recover(expected, pending_hash)?;
    lab.report(&head)?;
    println!("Незавершённая запись сохранена в recovery; выбранная ревизия не изменена.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        process::Command,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "pn-switch-lab-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            init(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn revision(id: &str, byte: u8) -> Option<Revision> {
        Some(Revision {
            id: id.into(),
            manifest: [byte; 32],
        })
    }

    #[test]
    fn immutable_chain_and_explicit_rollback_and_lock() {
        let f = Fixture::new();
        let a = revision("rev-a", 1);
        let b = revision("rev-b", 2);
        let lab = Lab::open(&f.0).unwrap();
        assert!(Lab::open(&f.0).is_err());
        let empty = lab.head().unwrap();
        assert_eq!(empty.hash, ZERO);
        let h1 = lab
            .commit(&empty, Action::Select, &a, || Ok(()), |_| {})
            .unwrap();
        assert_eq!(h1.current, a);
        assert!(lab.require_head(&hex(&ZERO)).is_err());
        let h2 = lab
            .commit(&h1, Action::Select, &b, || Ok(()), |_| {})
            .unwrap();
        assert_eq!(h2.previous, a);
        assert!(
            lab.commit(
                &h2,
                Action::Select,
                &revision("rev-a", 9),
                || Ok(()),
                |_| {}
            )
            .is_err()
        );
        let h3 = lab
            .commit(&h2, Action::Rollback, &a, || Ok(()), |_| {})
            .unwrap();
        assert_eq!(h3.current, a);
        assert_eq!(h3.previous, b);
        assert_eq!(h3.generation, 3);
        assert!(Revision::new("../outside", &hex(&ZERO)).is_err());
        assert!(init(&f.0).is_err());
        drop(lab);
        let lab = Lab::open(&f.0).unwrap();
        assert_eq!(lab.head().unwrap(), h3);
        let first = f.0.join("journal").join(commit_name(1));
        let mut bytes = fs::read(&first).unwrap();
        bytes[0] ^= 1;
        fs::write(&first, bytes).unwrap();
        assert!(lab.head().is_err());
    }

    // Ignored in the ordinary matrix. A parent test starts this exact
    // test executable in a separate process with a private fixture path.
    #[test]
    #[ignore]
    fn crash_worker() {
        let path = PathBuf::from(std::env::var_os("PN_SWITCH_TEST_ROOT").unwrap());
        let phase = std::env::var("PN_SWITCH_TEST_PHASE").unwrap();
        if phase == "busy" {
            match Lab::open(&path) {
                Err(reason) => assert_eq!(reason, BUSY),
                Ok(_) => panic!("Second process acquired the exclusive lock"),
            }
            std::process::exit(87);
        }
        let lab = Lab::open(&path).unwrap();
        let head = lab.head().unwrap();
        let target = revision("rev-next", 7);
        lab.commit(
            &head,
            Action::Select,
            &target,
            || Ok(()),
            |at| {
                if (at == Phase::Prepared && phase == "prepared")
                    || (at == Phase::Published && phase == "published")
                {
                    std::process::exit(86);
                }
            },
        )
        .unwrap();
        panic!("fault boundary not reached");
    }

    #[test]
    fn second_process_cannot_open_locked_journal() {
        let f = Fixture::new();
        let lab = Lab::open(&f.0).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "plan::switch_lab::tests::crash_worker",
                "--ignored",
                "--nocapture",
            ])
            .env("PN_SWITCH_TEST_ROOT", &f.0)
            .env("PN_SWITCH_TEST_PHASE", "busy")
            .output()
            .unwrap();
        assert_eq!(child.status.code(), Some(87), "{child:?}");
        assert_eq!(lab.head().unwrap(), Head::default());
        drop(lab);
        let reopened = Lab::open(&f.0).expect("Lock must be released after normal Drop");
        assert_eq!(reopened.head().unwrap(), Head::default());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn normal_drop_unlocks_even_with_another_live_descriptor() {
        let f = Fixture::new();
        let lab = Lab::open(&f.0).unwrap();
        // Simulate a forked child retaining the same open file description.
        let inherited = lab._lock._file.try_clone().unwrap();
        assert!(Lab::open(&f.0).is_err());
        drop(lab);
        let reopened = Lab::open(&f.0).unwrap();
        drop(inherited);
        assert!(Lab::open(&f.0).is_err());
        assert_eq!(reopened.head().unwrap(), Head::default());
    }

    #[test]
    fn abrupt_process_exit_before_and_after_publication() {
        for phase in ["prepared", "published"] {
            let f = Fixture::new();
            let first = revision("rev-first", 3);
            let lab = Lab::open(&f.0).unwrap();
            let h1 = lab
                .commit(
                    &lab.head().unwrap(),
                    Action::Select,
                    &first,
                    || Ok(()),
                    |_| {},
                )
                .unwrap();
            drop(lab);
            let child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "plan::switch_lab::tests::crash_worker",
                    "--ignored",
                    "--nocapture",
                ])
                .env("PN_SWITCH_TEST_ROOT", &f.0)
                .env("PN_SWITCH_TEST_PHASE", phase)
                .output()
                .unwrap();
            assert_eq!(child.status.code(), Some(86), "{child:?}");
            let lab = Lab::open(&f.0).unwrap();
            let head = lab.head().unwrap();
            if phase == "prepared" {
                assert_eq!(head, h1);
                let pending = lab.pending_bytes().unwrap().unwrap();
                let hash = hex(&sha256(&pending));
                assert!(lab.recover(&hex(&head.hash), &hex(&ZERO)).is_err());
                assert_eq!(lab.recover(&hex(&head.hash), &hash).unwrap(), h1);
                assert_eq!(
                    fs::read(f.0.join("recovery").join(format!("{hash}.pending"))).unwrap(),
                    pending
                );
                assert!(lab.pending_bytes().unwrap().is_none());
            } else {
                assert_eq!(head.generation, 2);
                assert_eq!(head.current, revision("rev-next", 7));
                assert_eq!(head.previous, first);
                assert!(lab.pending_bytes().unwrap().is_none());
            }
        }
    }

    #[test]
    fn incomplete_prepare_is_preserved_without_advancing() {
        let f = Fixture::new();
        let lab = Lab::open(&f.0).unwrap();
        let bytes = b"PIANINO-SWITCH-COMMIT-1\npartial";
        bundle::create(&lab.pending(), bytes).unwrap();
        let empty = lab.head().unwrap();
        assert!(
            lab.commit(
                &empty,
                Action::Select,
                &revision("rev-new", 4),
                || Ok(()),
                |_| {}
            )
            .is_err()
        );
        let hash = hex(&sha256(bytes));
        assert_eq!(lab.recover(&hex(&ZERO), &hash).unwrap(), empty);
        assert_eq!(
            fs::read(f.0.join("recovery").join(format!("{hash}.pending"))).unwrap(),
            bytes
        );
        assert!(lab.pending_bytes().unwrap().is_none());
    }
}
