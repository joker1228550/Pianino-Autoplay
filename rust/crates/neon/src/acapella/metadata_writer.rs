//! Durable P09 metadata writer shared by song bindings and local controls.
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
pub(super) enum Fault {
    Busy,
    Conflict,
    Unknown,
    Full,
    Io,
}
type Result<T> = std::result::Result<T, Fault>;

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

struct Lease(File);

#[cfg(unix)]
impl Drop for Lease {
    fn drop(&mut self) {
        // Release even if a fork retained the open file description.
        let _ = flock(&self.0, 8);
    }
}

impl Lease {
    fn acquire(parent: &Path) -> Result<Self> {
        ordinary_dir(parent)?;
        let path = parent.join(LEASE);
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
        let file = options.open(path).map_err(|_| Fault::Busy)?;
        let meta = file.metadata().map_err(|_| Fault::Io)?;
        if !ordinary_file(&meta) || meta.len() != 0 {
            return Err(Fault::Unknown);
        }
        #[cfg(unix)]
        flock(&file, 2 | 4).map_err(|_| Fault::Busy)?;
        #[cfg(not(any(unix, windows)))]
        return Err(Fault::Io);
        #[cfg(any(unix, windows))]
        Ok(Self(file))
    }

    fn check(&self) -> Result<()> {
        let meta = self.0.metadata().map_err(|_| Fault::Io)?;
        if ordinary_file(&meta) && meta.len() == 0 {
            Ok(())
        } else {
            Err(Fault::Unknown)
        }
    }
}

// Read at most one record plus the invalid-length sentinel. A redirected
// target or replacement is not a writable record.
fn read_record(path: &Path, limit: usize) -> Result<Option<Vec<u8>>> {
    let before = match fs::symlink_metadata(path) {
        Ok(meta) if ordinary_file(&meta) => meta,
        Ok(_) => return Err(Fault::Unknown),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Fault::Io),
    };
    let mut options = OpenOptions::new();
    options.read(true);
    no_follow(&mut options);
    let file = options.open(path).map_err(|_| Fault::Io)?;
    let same = |meta: &Metadata| {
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

fn inspect_stage(stage: &Path, limit: usize) -> Result<bool> {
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
        if entry.file_name() != CANDIDATE || !ordinary_file(&meta) || meta.len() > limit as u64 {
            return Err(Fault::Unknown);
        }
    }
    Ok(true)
}

fn preserve(parent: &Path, stage: &Path, limit: usize) -> Result<()> {
    if !inspect_stage(stage, limit)? {
        return Ok(());
    }
    let name = stage.file_name().ok_or(Fault::Io)?;
    for index in 0..RECOVERIES {
        let archive = parent.join(format!(".p09-recovery-{index:02}"));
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

pub(super) struct Writer {
    original_parent: PathBuf,
    parent: PathBuf,
    target: PathBuf,
    stage: PathBuf,
    limit: usize,
    lease: Lease,
    stage_owned: bool,
}

impl Writer {
    pub(super) fn begin(target: &Path, limit: usize) -> Result<Self> {
        if !target.is_absolute() || limit == 0 || limit > 128 * 1024 {
            return Err(Fault::Io);
        }
        let original_parent = target.parent().ok_or(Fault::Io)?.to_owned();
        fs::create_dir_all(&original_parent).map_err(|_| Fault::Io)?;
        // Existing directory aliases remain usable, but a transaction owns
        // one resolved parent and rechecks the original path before publish.
        let parent = fs::canonicalize(&original_parent).map_err(|_| Fault::Io)?;
        ordinary_dir(&parent)?;
        let target = parent.join(target.file_name().ok_or(Fault::Io)?);
        let stage = target.with_extension("writing");
        inspect_stage(&stage, limit)?;
        let lease = Lease::acquire(&parent)?;
        inspect_stage(&stage, limit)?;
        Ok(Self {
            original_parent,
            parent,
            target,
            stage,
            limit,
            lease,
            stage_owned: false,
        })
    }

    fn check_parent(&self) -> Result<()> {
        self.lease.check()?;
        ordinary_dir(&self.parent)?;
        if fs::canonicalize(&self.original_parent).map_err(|_| Fault::Io)? != self.parent {
            return Err(Fault::Conflict);
        }
        Ok(())
    }

    pub(super) fn current(&self) -> Result<Option<Vec<u8>>> {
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

    fn prepare(&mut self, expected: Option<&[u8]>) -> Result<()> {
        self.compare(expected)?;
        preserve(&self.parent, &self.stage, self.limit)?;
        // The directory also excludes older cooperating versions whose
        // create-new writer uses the same .writing path as a regular file.
        fs::create_dir(&self.stage).map_err(|e| {
            if e.kind() == ErrorKind::AlreadyExists {
                Fault::Busy
            } else {
                Fault::Io
            }
        })?;
        self.stage_owned = true;
        self.compare(expected)
    }

    fn verify_candidate(&self, bytes: &[u8]) -> Result<()> {
        ordinary_dir(&self.stage)?;
        if !inspect_stage(&self.stage, self.limit)?
            || read_record(&self.stage.join(CANDIDATE), self.limit)?.as_deref() != Some(bytes)
        {
            return Err(Fault::Conflict);
        }
        Ok(())
    }

    fn write_candidate(&self, bytes: &[u8]) -> Result<()> {
        if !self.stage_owned || bytes.is_empty() || bytes.len() > self.limit {
            return Err(Fault::Io);
        }
        ordinary_dir(&self.stage)?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(self.stage.join(CANDIDATE))
            .map_err(|_| Fault::Io)?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|_| Fault::Io)?;
        drop(file);
        self.verify_candidate(bytes)?;
        sync_directory(&self.stage)
    }

    fn commit_candidate(&self, bytes: &[u8], expected: Option<&[u8]>) -> Result<()> {
        self.verify_candidate(bytes)?;
        self.compare(expected)?;
        let candidate = self.stage.join(CANDIDATE);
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

    pub(super) fn publish(&mut self, bytes: &[u8], expected: Option<&[u8]>) -> Result<()> {
        self.prepare(expected)?;
        self.write_candidate(bytes)?;
        self.commit_candidate(bytes, expected)
    }

    pub(super) fn remove(&mut self, expected: &[u8]) -> Result<()> {
        self.prepare(Some(expected))?;
        self.compare(Some(expected))?;
        fs::remove_file(&self.target).map_err(|_| Fault::Io)?;
        let _ = sync_directory(&self.parent);
        Ok(())
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        // Never recursively delete a partial, changed or unknown candidate.
        if self.stage_owned && ordinary_dir(&self.stage).is_ok() {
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
        let mut writer = Writer::begin(&target, 128 * 1024).unwrap();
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
        assert_eq!(Writer::begin(target, 128 * 1024).err(), Some(Fault::Busy));
        child.0.kill().unwrap();
        assert!(!child.0.wait().unwrap().success());
        fs::remove_file(ready).unwrap();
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
