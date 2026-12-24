//! Durable metadata publication for P09, catalog history and download queues.
//! A regular old .writing file is never reclaimed. Only the bounded new
//! directory protocol can be archived, under a process-owned native lease.
//! No incomplete data is promoted and no source audio/MIDI is ever opened.
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

const LEASE: &str = ".p09-writer.lease";
const CANDIDATE: &str = "candidate.p09";
const RECOVERIES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    Busy,
    Conflict,
    Unknown,
    Full,
    Io,
}
type Result<T> = std::result::Result<T, Fault>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layout {
    P09,
    CatalogHistory,
    CatalogQueue,
}

impl Layout {
    fn lease(self) -> &'static str {
        match self {
            Self::P09 => LEASE,
            Self::CatalogHistory => ".catalog-history.lease",
            Self::CatalogQueue => ".catalog-queue.lease",
        }
    }

    fn candidate(self) -> &'static str {
        match self {
            Self::P09 => CANDIDATE,
            Self::CatalogHistory => "candidate.pnhistory",
            Self::CatalogQueue => "candidate.pnqueue",
        }
    }

    fn recovery_prefix(self) -> &'static str {
        match self {
            Self::P09 => ".p09-recovery-",
            Self::CatalogHistory => ".catalog-history-recovery-",
            Self::CatalogQueue => ".catalog-queue-recovery-",
        }
    }

    fn limit(self) -> usize {
        match self {
            Self::P09 => 128 * 1024,
            Self::CatalogHistory => 192 * 1024,
            Self::CatalogQueue => 2 * 1024 * 1024,
        }
    }

    pub(crate) fn stage(self, target: &Path) -> PathBuf {
        match self {
            Self::P09 => target.with_extension("writing"),
            Self::CatalogHistory | Self::CatalogQueue => {
                let mut name = target.as_os_str().to_owned();
                name.push(match self {
                    Self::CatalogHistory => ".catalog-writing",
                    Self::CatalogQueue => ".queue-writing",
                    Self::P09 => unreachable!(),
                });
                PathBuf::from(name)
            }
        }
    }

    pub(crate) fn check_stage(self, target: &Path) -> Result<()> {
        inspect_stage(&self.stage(target), self.limit(), self).map(|_| ())
    }
}

fn redirected(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

fn ordinary_file(meta: &Metadata) -> bool {
    meta.is_file() && !redirected(meta)
}

fn ordinary_dir(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path).map_err(|_| Fault::Io)?;
    if meta.is_dir() && !redirected(&meta) {
        Ok(())
    } else {
        Err(Fault::Unknown)
    }
}

fn no_follow(options: &mut OpenOptions) {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(0x20000);
    }
}

#[cfg(unix)]
fn flock(file: &File, operation: std::ffi::c_int) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    unsafe extern "C" {
        fn flock(fd: std::ffi::c_int, operation: std::ffi::c_int) -> std::ffi::c_int;
    }
    loop {
        // SAFETY: the File owns the descriptor throughout this call.
        if unsafe { flock(file.as_raw_fd(), operation) } == 0 {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        if error.kind() != ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

// Canonical names alone do not identify a directory: a path can be
// renamed and recreated with the same spelling. Retain the actual
// directory throughout a write. On Windows deny deletion/rename while
// the directory handle is open; on Unix recheck device and inode.
struct DirectoryPin {
    path: PathBuf,
    file: File,
}

#[cfg(unix)]
fn same_object(a: &Metadata, b: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.dev() == b.dev() && a.ino() == b.ino()
}

#[cfg(windows)]
fn directory_identity(file: &File) -> Result<(u32, u64)> {
    use std::{ffi::c_void, os::windows::io::AsRawHandle};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandle(file: *mut c_void, info: *mut u32) -> i32;
    }
    let mut info = [0u32; 13];
    // SAFETY: borrowed live handle, complete BY_HANDLE_FILE_INFORMATION.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
        return Err(Fault::Io);
    }
    let id = (u64::from(info[11]) << 32) | u64::from(info[12]);
    if id == 0 {
        return Err(Fault::Unknown);
    }
    Ok((info[7], id))
}

impl DirectoryPin {
    fn open(path: &Path) -> Result<Self> {
        ordinary_dir(path)?;
        let mut options = OpenOptions::new();
        options.read(true);
        no_follow(&mut options);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Metadata-only directory handle, sharing read/write but not
            // DELETE. No enumeration or write access is requested.
            options
                .access_mode(0)
                .share_mode(3)
                .custom_flags(0x02200000);
        }
        let file = options.open(path).map_err(|_| Fault::Io)?;
        let meta = file.metadata().map_err(|_| Fault::Io)?;
        if !meta.is_dir() || redirected(&meta) {
            return Err(Fault::Unknown);
        }
        let pin = Self {
            path: path.to_owned(),
            file,
        };
        pin.check()?;
        Ok(pin)
    }

    fn check(&self) -> Result<()> {
        ordinary_dir(&self.path)?;
        #[cfg(unix)]
        {
            let opened = self.file.metadata().map_err(|_| Fault::Io)?;
            let current = fs::symlink_metadata(&self.path).map_err(|_| Fault::Io)?;
            if !same_object(&opened, &current) || !current.is_dir() || redirected(&current) {
                return Err(Fault::Conflict);
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let current = OpenOptions::new()
                .access_mode(0)
                .share_mode(3)
                .custom_flags(0x02200000)
                .open(&self.path)
                .map_err(|_| Fault::Conflict)?;
            let meta = current.metadata().map_err(|_| Fault::Io)?;
            if !meta.is_dir()
                || redirected(&meta)
                || directory_identity(&self.file)? != directory_identity(&current)?
            {
                return Err(Fault::Conflict);
            }
        }
        Ok(())
    }
}

struct Lease {
    file: File,
    #[cfg(unix)]
    path: PathBuf,
}

#[cfg(unix)]
impl Drop for Lease {
    fn drop(&mut self) {
        // Release even if a fork retained the open file description.
        let _ = flock(&self.file, 8);
    }
}

impl Lease {
    fn acquire(parent: &Path, layout: Layout) -> Result<Self> {
        ordinary_dir(parent)?;
        let path = parent.join(layout.lease());
        match fs::symlink_metadata(&path) {
            Ok(meta) if ordinary_file(&meta) && meta.len() == 0 => {}
            Ok(_) => return Err(Fault::Unknown),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(_) => return Err(Fault::Io),
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        no_follow(&mut options);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&path).map_err(|_| Fault::Busy)?;
        let meta = file.metadata().map_err(|_| Fault::Io)?;
        if !ordinary_file(&meta) || meta.len() != 0 {
            return Err(Fault::Unknown);
        }
        #[cfg(unix)]
        flock(&file, 2 | 4).map_err(|_| Fault::Busy)?;
        #[cfg(not(any(unix, windows)))]
        return Err(Fault::Io);
        #[cfg(any(unix, windows))]
        {
            let lease = Self {
                file,
                #[cfg(unix)]
                path,
            };
            lease.check()?;
            Ok(lease)
        }
    }

    fn check(&self) -> Result<()> {
        let meta = self.file.metadata().map_err(|_| Fault::Io)?;
        if !ordinary_file(&meta) || meta.len() != 0 {
            return Err(Fault::Unknown);
        }
        #[cfg(unix)]
        {
            let current = fs::symlink_metadata(&self.path).map_err(|_| Fault::Conflict)?;
            if !ordinary_file(&current) || current.len() != 0 || !same_object(&meta, &current) {
                return Err(Fault::Conflict);
            }
        }
        Ok(())
    }
}

// Read at most one record plus the invalid-length sentinel. A redirected
// target or replacement is not a writable record.
pub(crate) fn read_record(path: &Path, limit: usize) -> Result<Option<Vec<u8>>> {
    let before = match fs::symlink_metadata(path) {
        Ok(meta) if ordinary_file(&meta) => meta,
        Ok(_) => return Err(Fault::Unknown),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Fault::Io),
    };
    let mut options = OpenOptions::new();
    options.read(true);
    no_follow(&mut options);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Prevent a cooperating write/rename during this bounded read.
        options.share_mode(1);
    }
    let file = options.open(path).map_err(|_| Fault::Io)?;
    let same = |meta: &Metadata| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if !same_object(meta, &before)
                || meta.ctime() != before.ctime()
                || meta.ctime_nsec() != before.ctime_nsec()
            {
                return false;
            }
        }
        ordinary_file(meta)
            && meta.len() == before.len()
            && meta.modified().ok() == before.modified().ok()
    };
    if !same(&file.metadata().map_err(|_| Fault::Io)?) {
        return Err(Fault::Conflict);
    }
    let mut raw = Vec::new();
    (&file)
        .take(limit as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| Fault::Io)?;
    if raw.len() as u64 != before.len().min(limit as u64 + 1)
        || !same(&file.metadata().map_err(|_| Fault::Io)?)
        || !same(&fs::symlink_metadata(path).map_err(|_| Fault::Io)?)
    {
        return Err(Fault::Conflict);
    }
    Ok(Some(raw))
}

fn inspect_stage(stage: &Path, limit: usize, layout: Layout) -> Result<bool> {
    match fs::symlink_metadata(stage) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err(Fault::Io),
        Ok(meta) if redirected(&meta) => return Err(Fault::Unknown),
        Ok(meta) if meta.is_file() => return Err(Fault::Busy),
        Ok(meta) if !meta.is_dir() => return Err(Fault::Unknown),
        Ok(_) => {}
    }
    for entry in fs::read_dir(stage).map_err(|_| Fault::Io)? {
        let entry = entry.map_err(|_| Fault::Io)?;
        let meta = fs::symlink_metadata(entry.path()).map_err(|_| Fault::Io)?;
        if entry.file_name() != layout.candidate()
            || !ordinary_file(&meta)
            || meta.len() > limit as u64
        {
            return Err(Fault::Unknown);
        }
    }
    Ok(true)
}

fn preserve(parent: &Path, stage: &Path, limit: usize, layout: Layout) -> Result<()> {
    if !inspect_stage(stage, limit, layout)? {
        return Ok(());
    }
    let name = stage.file_name().ok_or(Fault::Io)?;
    for index in 0..RECOVERIES {
        let archive = parent.join(format!("{}{index:02}", layout.recovery_prefix()));
        match fs::create_dir(&archive) {
            Ok(()) => {
                // The exact original record name travels with its candidate.
                let result = fs::rename(stage, archive.join(name)).map_err(|_| Fault::Io);
                if result.is_err() {
                    let _ = fs::remove_dir(&archive);
                }
                return result;
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(_) => return Err(Fault::Io),
        }
    }
    Err(Fault::Full)
}

#[cfg(unix)]
fn sync_directory(path: &Path) -> Result<()> {
    File::open(path)
        .and_then(|file| file.sync_all())
        .map_err(|_| Fault::Io)
}

#[cfg(not(unix))]
fn sync_directory(_: &Path) -> Result<()> {
    // File data has been flushed. No Windows directory-fsync claim.
    Ok(())
}

pub(crate) struct Writer {
    original_parent: PathBuf,
    parent: PathBuf,
    target: PathBuf,
    stage: PathBuf,
    limit: usize,
    layout: Layout,
    lease: Lease,
    parent_pin: DirectoryPin,
    stage_pin: Option<DirectoryPin>,
}

impl Writer {
    pub(super) fn begin(target: &Path, limit: usize) -> Result<Self> {
        Self::begin_with(target, limit, Layout::P09)
    }

    pub(crate) fn begin_with(target: &Path, limit: usize, layout: Layout) -> Result<Self> {
        if !target.is_absolute() || limit == 0 || limit > layout.limit() {
            return Err(Fault::Io);
        }
        let original_parent = target.parent().ok_or(Fault::Io)?.to_owned();
        fs::create_dir_all(&original_parent).map_err(|_| Fault::Io)?;
        // Existing directory aliases remain usable, but a transaction owns
        // one resolved parent and rechecks the original path before publish.
        let parent = fs::canonicalize(&original_parent).map_err(|_| Fault::Io)?;
        let parent_pin = DirectoryPin::open(&parent)?;
        let target = parent.join(target.file_name().ok_or(Fault::Io)?);
        let stage = layout.stage(&target);
        inspect_stage(&stage, limit, layout)?;
        let lease = Lease::acquire(&parent, layout)?;
        parent_pin.check()?;
        inspect_stage(&stage, limit, layout)?;
        Ok(Self {
            original_parent,
            parent,
            target,
            stage,
            limit,
            layout,
            lease,
            parent_pin,
            stage_pin: None,
        })
    }

    fn check_parent(&self) -> Result<()> {
        self.parent_pin.check()?;
        self.lease.check()?;
        if fs::canonicalize(&self.original_parent).map_err(|_| Fault::Io)? != self.parent {
            return Err(Fault::Conflict);
        }
        Ok(())
    }

    pub(crate) fn current(&self) -> Result<Option<Vec<u8>>> {
        self.check_parent()?;
        read_record(&self.target, self.limit)
    }

    fn compare(&self, expected: Option<&[u8]>) -> Result<()> {
        if self.current()?.as_deref() == expected {
            Ok(())
        } else {
            Err(Fault::Conflict)
        }
    }

    pub(crate) fn prepare(&mut self, expected: Option<&[u8]>) -> Result<()> {
        self.compare(expected)?;
        if self.stage_pin.is_some() {
            return Err(Fault::Busy);
        }
        preserve(&self.parent, &self.stage, self.limit, self.layout)?;
        self.check_parent()?;
        // The directory also excludes older cooperating versions whose
        // create-new writer uses the same .writing path as a regular file.
        fs::create_dir(&self.stage).map_err(|e| {
            if e.kind() == ErrorKind::AlreadyExists {
                Fault::Busy
            } else {
                Fault::Io
            }
        })?;
        self.stage_pin = Some(DirectoryPin::open(&self.stage)?);
        self.compare(expected)
    }

    fn check_stage_owner(&self) -> Result<()> {
        self.check_parent()?;
        self.stage_pin.as_ref().ok_or(Fault::Conflict)?.check()
    }

    fn verify_candidate(&self, bytes: &[u8]) -> Result<()> {
        self.check_stage_owner()?;
        if !inspect_stage(&self.stage, self.limit, self.layout)?
            || read_record(&self.stage.join(self.layout.candidate()), self.limit)?.as_deref()
                != Some(bytes)
        {
            return Err(Fault::Conflict);
        }
        Ok(())
    }

    pub(crate) fn write_candidate(&self, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() || bytes.len() > self.limit {
            return Err(Fault::Io);
        }
        self.check_stage_owner()?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(self.stage.join(self.layout.candidate()))
            .map_err(|_| Fault::Io)?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|_| Fault::Io)?;
        drop(file);
        self.verify_candidate(bytes)?;
        sync_directory(&self.stage)
    }

    pub(crate) fn commit_candidate(&self, bytes: &[u8], expected: Option<&[u8]>) -> Result<()> {
        self.verify_candidate(bytes)?;
        self.compare(expected)?;
        self.check_stage_owner()?;
        let candidate = self.stage.join(self.layout.candidate());
        if expected.is_none() {
            // First creation must never replace a newly introduced target.
            fs::hard_link(&candidate, &self.target).map_err(|_| Fault::Io)?;
            if self.verify_candidate(bytes).is_ok() {
                let _ = fs::remove_file(&candidate);
            }
        } else {
            fs::rename(&candidate, &self.target).map_err(|_| Fault::Io)?;
        }
        // The new record is now authoritative. A later cleanup failure
        // does not report that the previous revision still owns the store.
        let _ = sync_directory(&self.parent);
        Ok(())
    }

    /// Retire only a complete candidate written by this transaction.
    /// Partial or foreign bytes remain for bounded recovery after a crash.
    pub(crate) fn discard_candidate(&self, bytes: &[u8]) {
        if self.verify_candidate(bytes).is_ok() {
            let _ = fs::remove_file(self.stage.join(self.layout.candidate()));
        }
    }

    pub(crate) fn publish(&mut self, bytes: &[u8], expected: Option<&[u8]>) -> Result<()> {
        self.prepare(expected)?;
        self.write_candidate(bytes)?;
        self.commit_candidate(bytes, expected)
    }

    pub(super) fn remove(&mut self, expected: &[u8]) -> Result<()> {
        self.prepare(Some(expected))?;
        self.compare(Some(expected))?;
        self.check_stage_owner()?;
        fs::remove_file(&self.target).map_err(|_| Fault::Io)?;
        let _ = sync_directory(&self.parent);
        Ok(())
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        // Never recursively delete a partial, changed or unknown candidate.
        let owned = self.check_stage_owner().is_ok();
        // Release the Windows no-delete directory handle before removal.
        // An empty unknown/replaced stage is never deliberately cleaned.
        drop(self.stage_pin.take());
        if owned {
            let _ = fs::remove_dir(&self.stage);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::{
        binding::{Binding, Settings, SongIdentity, Store as BindingStore},
        profile::{Profile, Store as ProfileStore},
        test_fs::TestDir,
    };
    use std::{
        process::{Child, Command, Stdio},
        sync::atomic::AtomicBool,
        thread,
        time::{Duration, Instant},
    };

    #[test]
    fn legacy_and_unknown_stages_and_lease_are_never_removed() {
        let root = TestDir::new("metadata-unknown");
        let target = root.file("acapella.v1", b"original");
        let stage = target.with_extension("writing");
        fs::write(&stage, b"legacy").unwrap();
        assert_eq!(Writer::begin(&target, 32).err(), Some(Fault::Busy));
        assert_eq!(fs::read(&stage).unwrap(), b"legacy");
        assert!(!root.0.join(LEASE).exists());
        fs::remove_file(&stage).unwrap();
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join("unknown"), b"untouched").unwrap();
        assert_eq!(Writer::begin(&target, 32).err(), Some(Fault::Unknown));
        assert_eq!(fs::read(stage.join("unknown")).unwrap(), b"untouched");
        fs::remove_file(stage.join("unknown")).unwrap();
        fs::remove_dir(&stage).unwrap();
        fs::write(root.0.join(LEASE), b"not ours").unwrap();
        assert_eq!(Writer::begin(&target, 32).err(), Some(Fault::Unknown));
        assert_eq!(fs::read(root.0.join(LEASE)).unwrap(), b"not ours");
        assert_eq!(fs::read(&target).unwrap(), b"original");
    }

    #[test]
    fn bounded_recovery_and_stale_requests_preserve_every_revision() {
        let root = TestDir::new("metadata-bounded");
        let target = root.file("acapella.v1", b"first");
        let stage = target.with_extension("writing");
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join(CANDIDATE), b"partial").unwrap();
        let mut writer = Writer::begin(&target, 32).unwrap();
        assert_eq!(writer.publish(b"new", Some(b"stale")), Err(Fault::Conflict));
        drop(writer);
        assert_eq!(fs::read(stage.join(CANDIDATE)).unwrap(), b"partial");
        assert!(!root.0.join(".p09-recovery-00").exists());
        for i in 0..RECOVERIES {
            fs::create_dir(root.0.join(format!(".p09-recovery-{i:02}"))).unwrap();
        }
        let mut writer = Writer::begin(&target, 32).unwrap();
        assert_eq!(writer.publish(b"new", Some(b"first")), Err(Fault::Full));
        drop(writer);
        assert_eq!(fs::read(&target).unwrap(), b"first");
        assert_eq!(fs::read(stage.join(CANDIDATE)).unwrap(), b"partial");
    }

    #[cfg(unix)]
    #[test]
    fn replaced_lease_and_same_name_stage_never_authorize_a_write() {
        let root = TestDir::new("metadata-replaced-owner");
        let target = root.file("acapella.v1", b"first");
        let stage = Layout::P09.stage(&target);
        let mut writer = Writer::begin(&target, 64).unwrap();
        writer.prepare(Some(b"first")).unwrap();
        writer.write_candidate(b"second").unwrap();
        let original = root.0.join("old-stage");
        fs::rename(&stage, &original).unwrap();
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join(CANDIDATE), b"second").unwrap();
        assert_eq!(
            writer.commit_candidate(b"second", Some(b"first")),
            Err(Fault::Conflict)
        );
        writer.discard_candidate(b"second");
        drop(writer);
        assert_eq!(fs::read(&target).unwrap(), b"first");
        assert_eq!(fs::read(stage.join(CANDIDATE)).unwrap(), b"second");
        assert_eq!(fs::read(original.join(CANDIDATE)).unwrap(), b"second");

        let separate = root.file("another.pnv", b"first");
        let mut writer = Writer::begin(&separate, 64).unwrap();
        fs::rename(root.0.join(LEASE), root.0.join("old-lease")).unwrap();
        fs::write(root.0.join(LEASE), b"").unwrap();
        assert_eq!(writer.publish(b"second", Some(b"first")), Err(Fault::Conflict));
        assert_eq!(fs::read(separate).unwrap(), b"first");
    }

    #[cfg(unix)]
    #[test]
    fn parent_replacement_with_identical_bytes_cannot_publish_or_retire_foreign_stage() {
        let root = TestDir::new("metadata-replaced-directory");
        let parent = root.0.join("owner");
        fs::create_dir(&parent).unwrap();
        let target = parent.join("acapella.v1");
        fs::write(&target, b"first").unwrap();
        let mut writer = Writer::begin(&target, 64).unwrap();
        writer.prepare(Some(b"first")).unwrap();
        writer.write_candidate(b"second").unwrap();
        let old = root.0.join("old-owner");
        fs::rename(&parent, &old).unwrap();
        fs::create_dir(&parent).unwrap();
        fs::write(&target, b"first").unwrap();
        fs::write(parent.join(LEASE), b"").unwrap();
        let stage = Layout::P09.stage(&target);
        fs::create_dir(&stage).unwrap();
        assert_eq!(
            writer.commit_candidate(b"second", Some(b"first")),
            Err(Fault::Conflict)
        );
        drop(writer);
        assert!(stage.is_dir());
        assert_eq!(fs::read(&target).unwrap(), b"first");
        assert_eq!(
            fs::read(old.join("acapella.writing").join(CANDIDATE)).unwrap(),
            b"second"
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_directory_ownership_blocks_rename_until_transaction_finishes() {
        let root = TestDir::new("metadata-directory-pin");
        let parent = root.0.join("owner");
        fs::create_dir(&parent).unwrap();
        let target = parent.join("acapella.v1");
        fs::write(&target, b"first").unwrap();
        let mut writer = Writer::begin(&target, 64).unwrap();
        let other = root.0.join("other-owner");
        assert!(fs::rename(&parent, &other).is_err());
        writer.prepare(Some(b"first")).unwrap();
        writer.write_candidate(b"second").unwrap();
        assert!(fs::rename(&writer.stage, parent.join("foreign-stage")).is_err());
        writer.commit_candidate(b"second", Some(b"first")).unwrap();
        drop(writer);
        assert_eq!(fs::read(&target).unwrap(), b"second");
        assert!(!Layout::P09.stage(&target).exists());
        fs::rename(&parent, &other).unwrap();
    }

    #[test]
    fn same_store_lease_excludes_other_records_and_releases_on_drop() {
        let root = TestDir::new("metadata-shared");
        let a = root.0.join("a.pnv");
        let b = root.0.join("b.pnv");
        let first = Writer::begin(&a, 64).unwrap();
        assert_eq!(Writer::begin(&b, 64).err(), Some(Fault::Busy));
        drop(first);
        let mut second = Writer::begin(&b, 64).unwrap();
        second.publish(b"new", None).unwrap();
        drop(second);
        assert_eq!(fs::read(b).unwrap(), b"new");
        assert!(!a.exists());
    }

    struct ChildGuard(Child);

    impl Drop for ChildGuard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn metadata_writer_child() {
        let Some(target) = std::env::var_os("PN_METADATA_CHILD_TARGET") else {
            return;
        };
        let target = PathBuf::from(target);
        let candidate = fs::read(std::env::var_os("PN_METADATA_CHILD_CANDIDATE").unwrap()).unwrap();
        let ready = PathBuf::from(std::env::var_os("PN_METADATA_CHILD_READY").unwrap());
        let after = std::env::var("PN_METADATA_CHILD_AFTER").unwrap() == "1";
        let layout = match std::env::var("PN_METADATA_CHILD_LAYOUT").as_deref() {
            Ok("history") => Layout::CatalogHistory,
            Ok("queue") => Layout::CatalogQueue,
            _ => Layout::P09,
        };
        let mut writer = Writer::begin_with(&target, layout.limit(), layout).unwrap();
        let expected = writer.current().unwrap();
        writer.prepare(expected.as_deref()).unwrap();
        writer.write_candidate(&candidate).unwrap();
        if after {
            writer
                .commit_candidate(&candidate, expected.as_deref())
                .unwrap();
        }
        fs::write(ready.with_extension("tmp"), b"owned-stage-ready").unwrap();
        fs::rename(ready.with_extension("tmp"), ready).unwrap();
        loop {
            // Parent forcibly terminates this process while its native
            // lease and transaction stage are still owned.
            thread::sleep(Duration::from_secs(1));
        }
    }

    fn terminate_writer(target: &Path, candidate: &Path, ready: &Path, after: bool) {
        terminate_writer_with(target, candidate, ready, after, Layout::P09);
    }

    fn terminate_writer_with(
        target: &Path,
        candidate: &Path,
        ready: &Path,
        after: bool,
        layout: Layout,
    ) {
        let mut child = ChildGuard(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "acapella::metadata_writer::tests::metadata_writer_child",
                    "--nocapture",
                ])
                .env("PN_METADATA_CHILD_TARGET", target)
                .env("PN_METADATA_CHILD_CANDIDATE", candidate)
                .env("PN_METADATA_CHILD_READY", ready)
                .env("PN_METADATA_CHILD_AFTER", if after { "1" } else { "0" })
                .env(
                    "PN_METADATA_CHILD_LAYOUT",
                    match layout {
                        Layout::P09 => "p09",
                        Layout::CatalogHistory => "history",
                        Layout::CatalogQueue => "queue",
                    },
                )
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready.exists() {
            assert!(
                child.0.try_wait().unwrap().is_none(),
                "metadata child exited"
            );
            assert!(Instant::now() < deadline, "metadata child not ready");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(fs::read(ready).unwrap(), b"owned-stage-ready");
        assert_eq!(
            Writer::begin_with(target, layout.limit(), layout).err(),
            Some(Fault::Busy)
        );
        if layout == Layout::CatalogQueue {
            let peer = target.with_file_name("another-provider.json");
            assert_eq!(
                Writer::begin_with(&peer, layout.limit(), layout).err(),
                Some(Fault::Busy)
            );
        }
        child.0.kill().unwrap();
        assert!(!child.0.wait().unwrap().success());
        fs::remove_file(ready).unwrap();
    }

    #[test]
    fn catalog_crash_recovery_keeps_history_and_both_queue_formats() {
        use crate::{
            catalog::{Query, SourceId, Store as HistoryStore},
            catalog_queue::{Destination, FILE_NAME, NewJob, Queue, State, VP_FILE_NAME},
        };

        let root = TestDir::new("catalog-crash");
        let stop = AtomicBool::new(false);
        let ready = root.0.join("catalog-ready");
        for after in [false, true] {
            let dir = root.0.join(if after { "after" } else { "before" });
            let detached = dir.join("fixture");
            fs::create_dir_all(&detached).unwrap();
            let history_path = dir.join(crate::catalog::history::FILE_NAME);
            let (mut store, mut history) = HistoryStore::load(history_path.clone()).unwrap();
            history
                .remember(Query::new(SourceId::OnlineSequencer, "first").unwrap())
                .unwrap();
            store.save(&history).unwrap();
            let old_history = fs::read(&history_path).unwrap();
            let mut next = history.clone();
            next.remember(Query::new(SourceId::OnlineSequencer, "next").unwrap())
                .unwrap();
            let new_history = detached.join("next-history.bin");
            fs::write(&new_history, next.encode().unwrap()).unwrap();
            terminate_writer_with(
                &history_path,
                &new_history,
                &ready,
                after,
                Layout::CatalogHistory,
            );
            let (mut reopened, mut loaded) = HistoryStore::load(history_path.clone()).unwrap();
            assert_eq!(loaded, if after { next } else { history });
            assert_eq!(
                fs::read(&history_path).unwrap(),
                if after {
                    fs::read(&new_history).unwrap()
                } else {
                    old_history
                }
            );
            loaded
                .remember(Query::new(SourceId::OnlineSequencer, "retry").unwrap())
                .unwrap();
            reopened.save(&loaded).unwrap();
            assert_eq!(HistoryStore::load(history_path.clone()).unwrap().1, loaded);
            let archive = dir.join(".catalog-history-recovery-00").join(
                Layout::CatalogHistory
                    .stage(&history_path)
                    .file_name()
                    .unwrap(),
            );
            assert!(archive.is_dir());
            if after {
                assert_eq!(fs::read_dir(archive).unwrap().count(), 0);
            } else {
                assert_eq!(
                    fs::read(archive.join(Layout::CatalogHistory.candidate())).unwrap(),
                    fs::read(&new_history).unwrap()
                );
            }

            for (name, url, virtual_piano, index) in [
                (FILE_NAME, "https://onlinesequencer.net/1", false, 0),
                (
                    VP_FILE_NAME,
                    "https://virtualpiano.net/music-sheet/fixture/",
                    true,
                    1,
                ),
            ] {
                let open = |path: &Path| {
                    if virtual_piano {
                        Queue::open_virtual(path)
                    } else {
                        Queue::open(path)
                    }
                };
                let mut queue = open(&dir).unwrap();
                queue
                    .enqueue(
                        &[NewJob {
                            url: url.into(),
                            title: "Fixture".into(),
                        }],
                        Destination::default(),
                        1,
                        &stop,
                    )
                    .unwrap();
                let id = queue.snapshot()[0].id.clone();
                let path = dir.join(name);
                let old = fs::read(&path).unwrap();
                let backup = dir.join(format!("{name}.bak"));
                fs::write(&backup, b"immutable backup").unwrap();
                fs::write(detached.join(name), &old).unwrap();
                let mut candidate = open(&detached).unwrap();
                candidate.cancel(&[&id], 2, &stop).unwrap();
                let new = detached.join(name);
                let other = dir.join(if virtual_piano {
                    FILE_NAME
                } else {
                    VP_FILE_NAME
                });
                let peer_before = fs::read(&other).ok();
                terminate_writer_with(&path, &new, &ready, after, Layout::CatalogQueue);
                let mut loaded = open(&dir).unwrap();
                assert_eq!(
                    loaded.snapshot()[0].state,
                    if after {
                        State::Canceled
                    } else {
                        State::Waiting
                    }
                );
                assert_eq!(
                    fs::read(&path).unwrap(),
                    if after { fs::read(&new).unwrap() } else { old }
                );
                if after {
                    loaded.retry(&[&id], 3, &stop).unwrap();
                    assert_eq!(open(&dir).unwrap().snapshot()[0].state, State::Waiting);
                } else {
                    loaded.cancel(&[&id], 3, &stop).unwrap();
                    assert_eq!(open(&dir).unwrap().snapshot()[0].state, State::Canceled);
                }
                assert_eq!(fs::read(&other).ok(), peer_before);
                assert_eq!(fs::read(&backup).unwrap(), b"immutable backup");
                let stage = Layout::CatalogQueue.stage(&path);
                let archive = dir
                    .join(format!(".catalog-queue-recovery-{index:02}"))
                    .join(stage.file_name().unwrap());
                assert!(!stage.exists());
                assert!(archive.is_dir());
                if after {
                    assert_eq!(fs::read_dir(archive).unwrap().count(), 0);
                } else {
                    assert_eq!(
                        fs::read(archive.join(Layout::CatalogQueue.candidate())).unwrap(),
                        fs::read(new).unwrap()
                    );
                }
            }
        }
    }

    #[test]
    fn killed_profile_and_binding_writers_preserve_old_or_committed_revision_and_retry() {
        let root = TestDir::new("metadata-crash");
        let stop = AtomicBool::new(false);
        let audio = root.file("voice.mp3", b"immutable source fixture");
        let song = SongIdentity {
            id: 1,
            digest: [7; 32],
        };
        let first_binding =
            Binding::attach(song, audio.clone(), Settings::default(), &stop).unwrap();
        let mut next_binding = first_binding.clone();
        next_binding.settings.volume = 17;
        let mut last_binding = next_binding.clone();
        last_binding.settings.volume = 31;
        let first_profile = Profile::default();
        let next_profile = Profile {
            correction_ms: 17,
            ..first_profile.clone()
        };
        let last_profile = Profile {
            correction_ms: 31,
            ..next_profile.clone()
        };
        let name = format!("{:016x}-{}.pnv", song.id, "07".repeat(32));
        let ready = root.0.join("child-ready");
        for after in [false, true] {
            let path = root.0.join(if after { "after" } else { "before" });
            let staged = root
                .0
                .join(if after { "next-after" } else { "next-before" });
            let bindings = BindingStore::new(&path);
            let profiles = ProfileStore::new(&path);
            bindings.save(&first_binding, None).unwrap();
            profiles.save(&first_profile, None).unwrap();
            BindingStore::new(&staged)
                .save(&next_binding, None)
                .unwrap();
            ProfileStore::new(&staged)
                .save(&next_profile, None)
                .unwrap();
            let bind_path = path.join("vocals.v1").join(&name);
            let profile_path = path.join("acapella.v1");
            let new_bind = staged.join("vocals.v1").join(&name);
            let new_profile = staged.join("acapella.v1");
            let old_bind_bytes = fs::read(&bind_path).unwrap();
            let old_profile_bytes = fs::read(&profile_path).unwrap();
            terminate_writer(&bind_path, &new_bind, &ready, after);
            terminate_writer(&profile_path, &new_profile, &ready, after);
            let expected_binding = if after { &next_binding } else { &first_binding };
            let expected_profile = if after { &next_profile } else { &first_profile };
            assert_eq!(
                bindings.load(song).unwrap().as_ref(),
                Some(expected_binding)
            );
            assert_eq!(profiles.load().unwrap().as_ref(), Some(expected_profile));
            assert_eq!(
                fs::read(&bind_path).unwrap(),
                if after {
                    fs::read(&new_bind).unwrap()
                } else {
                    old_bind_bytes
                }
            );
            assert_eq!(
                fs::read(&profile_path).unwrap(),
                if after {
                    fs::read(&new_profile).unwrap()
                } else {
                    old_profile_bytes
                }
            );
            bindings
                .save(&last_binding, Some(expected_binding))
                .unwrap();
            profiles
                .save(&last_profile, Some(expected_profile))
                .unwrap();
            assert_eq!(bindings.load(song).unwrap(), Some(last_binding.clone()));
            assert_eq!(profiles.load().unwrap(), Some(last_profile.clone()));
            for (target, candidate) in [(&bind_path, &new_bind), (&profile_path, &new_profile)] {
                let stage = target.with_extension("writing");
                let archive = target
                    .parent()
                    .unwrap()
                    .join(".p09-recovery-00")
                    .join(stage.file_name().unwrap());
                assert!(archive.is_dir());
                assert!(!stage.exists());
                if after {
                    assert_eq!(fs::read_dir(&archive).unwrap().count(), 0);
                } else {
                    assert_eq!(
                        fs::read(archive.join(CANDIDATE)).unwrap(),
                        fs::read(candidate).unwrap()
                    );
                }
            }
            bindings.remove(&last_binding).unwrap();
            assert!(bindings.load(song).unwrap().is_none());
            assert_eq!(profiles.load().unwrap(), Some(last_profile.clone()));
        }
        assert_eq!(fs::read(audio).unwrap(), b"immutable source fixture");
    }
}
