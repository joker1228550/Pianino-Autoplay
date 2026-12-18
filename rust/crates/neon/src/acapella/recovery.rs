//! Windows-only P09 output interlock. A named mutex excludes output owners
//! across profiles in the same Windows session; the exclusive file keeps
//! each profile's durable recovery state. Neither guard releases input or
//! proves cleanup after an unhandled process termination.
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Seek, SeekFrom, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

mod session_owner;
use session_owner::SessionOwner;

const NAME: &str = "active-session.p09";
const ACTIVE: &[u8; 9] = b"PNP09S01A";
const CLEAN: &[u8; 9] = b"PNP09S01C";
const ACKNOWLEDGED: &[u8; 9] = b"PNP09S01R";
const BAD: &str = "Маркер сеанса P09 занят, повреждён или недоступен.";
const INTERRUPTED: &str = "Предыдущий сеанс P09 не закрыт. Проверьте клавиши и звук вручную.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryState {
    Ready,
    Interrupted,
    Unavailable,
}

impl RecoveryState {
    pub fn message(self) -> Option<&'static str> {
        match self {
            Self::Ready => None,
            Self::Interrupted => Some(INTERRUPTED),
            Self::Unavailable => Some(BAD),
        }
    }
}

fn options() -> OpenOptions {
    let mut options = OpenOptions::new();
    // No other process can acquire/read the marker while this owner is
    // alive. Refuse reparse-point handles instead of following them.
    options
        .read(true)
        .write(true)
        .share_mode(0)
        .custom_flags(0x00200000);
    options
}

fn read_state(file: &mut File) -> Result<RecoveryState, &'static str> {
    let metadata = file.metadata().map_err(|_| BAD)?;
    if !metadata.is_file()
        || metadata.file_attributes() & 0x400 != 0
        || metadata.len() != ACTIVE.len() as u64
    {
        return Err(BAD);
    }
    let mut bytes = [0; ACTIVE.len()];
    file.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
    file.read_exact(&mut bytes).map_err(|_| BAD)?;
    match &bytes {
        ACTIVE => Ok(RecoveryState::Interrupted),
        CLEAN | ACKNOWLEDGED => Ok(RecoveryState::Ready),
        _ => Err(BAD),
    }
}

fn write_state(file: &mut File, bytes: &[u8; 9]) -> Result<(), &'static str> {
    file.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
    file.write_all(bytes).map_err(|_| BAD)?;
    file.set_len(bytes.len() as u64).map_err(|_| BAD)?;
    file.sync_all().map_err(|_| BAD)
}

/// No file is created while the UI merely checks the status.
pub fn status(root: &Path) -> RecoveryState {
    if !root.is_absolute() {
        return RecoveryState::Unavailable;
    }
    match options().open(root.join(NAME)) {
        Ok(mut file) => read_state(&mut file).unwrap_or(RecoveryState::Unavailable),
        Err(error) if error.kind() == ErrorKind::NotFound => RecoveryState::Ready,
        Err(_) => RecoveryState::Unavailable,
    }
}

/// Only after an explicit manual verification. Acknowledgment is not a
/// claim that the old owner reset audio or released keys. Never clear a
/// marker held by another running process or an unknown/corrupt file.
pub fn acknowledge(root: &Path, approved: bool) -> Result<(), &'static str> {
    acknowledge_with(root, approved, SessionOwner::acquire)
}

fn acknowledge_with(
    root: &Path,
    approved: bool,
    acquire: impl FnOnce() -> Result<SessionOwner, &'static str>,
) -> Result<(), &'static str> {
    if !approved || !root.is_absolute() {
        return Err(INTERRUPTED);
    }
    let owner = acquire()?;
    if owner.abandoned() {
        // An explicit acknowledgment cannot race another output owner or
        // silently dismiss a newly observed abandoned owner.
        return Err(INTERRUPTED);
    }
    let mut file = options().open(root.join(NAME)).map_err(|_| BAD)?;
    if read_state(&mut file)? != RecoveryState::Interrupted {
        return Err(BAD);
    }
    write_state(&mut file, ACKNOWLEDGED)
}

pub struct Lease {
    // Close the profile handle before releasing the session-wide owner.
    file: File,
    _owner: SessionOwner,
}

impl Lease {
    /// Write and flush the active record before preparing ANY endpoint
    /// or accepting input. Dropping the lease never marks it clean.
    pub fn begin(root: &Path) -> Result<Self, &'static str> {
        Self::begin_with(root, SessionOwner::acquire)
    }

    #[cfg(test)]
    pub(crate) fn for_test(root: &Path, name: &str) -> Result<Self, &'static str> {
        Self::begin_with(root, || SessionOwner::for_test(name))
    }

    fn begin_with(
        root: &Path,
        acquire: impl FnOnce() -> Result<SessionOwner, &'static str>,
    ) -> Result<Self, &'static str> {
        if !root.is_absolute() {
            return Err(BAD);
        }
        // Reject a competing profile before even creating its directory
        // or marker. All P09 live, preview and cable-test workers use this.
        let owner = acquire()?;
        fs::create_dir_all(root).map_err(|_| BAD)?;
        let path = root.join(NAME);
        let mut file = match options().create_new(true).open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                let mut file = options().open(&path).map_err(|_| BAD)?;
                if read_state(&mut file)? != RecoveryState::Ready {
                    return Err(INTERRUPTED);
                }
                file
            }
            Err(_) => return Err(BAD),
        };
        write_state(&mut file, ACTIVE)?;
        if owner.abandoned() {
            // The previous mutex owner did not release normally. Persist
            // uncertainty in this validated profile before refusing Start;
            // a later attempt cannot turn that observation into Ready.
            return Err(INTERRUPTED);
        }
        Ok(Self {
            file,
            _owner: owner,
        })
    }

    /// Keep the exclusive handle until the worker also finishes its
    /// receipt. Only a confirmed cleanup may mark this record clean.
    pub fn finish(&mut self, confirmed: bool) -> Result<(), &'static str> {
        if !confirmed {
            return Err(INTERRUPTED);
        }
        write_state(&mut self.file, CLEAN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::test_fs::TestDir;
    use std::{
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    const CHILD_MODE: &str = "PIANINO_P09_OWNER_TEST_MODE";
    const CHILD_ROOT: &str = "PIANINO_P09_OWNER_TEST_ROOT";
    const CHILD_NAME: &str = "PIANINO_P09_OWNER_TEST_NAME";

    fn namespace(root: &TestDir) -> String {
        format!(
            "Local\\PianinoStudio.P09.Test.{}",
            root.0.file_name().unwrap().to_str().unwrap()
        )
    }

    fn begin(root: &Path, name: &str) -> Result<Lease, &'static str> {
        Lease::begin_with(root, || SessionOwner::for_test(name))
    }

    fn acknowledge_named(root: &Path, approved: bool, name: &str) -> Result<(), &'static str> {
        acknowledge_with(root, approved, || SessionOwner::for_test(name))
    }

    fn child(root: &Path, name: &str, mode: &str) {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "acapella::recovery::tests::session_owner_child",
                "--nocapture",
            ])
            .env(CHILD_MODE, mode)
            .env(CHILD_ROOT, root)
            .env(CHILD_NAME, name)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("P09 owner child timed out");
            }
            thread::sleep(Duration::from_millis(5));
        }
        let output = child.wait_with_output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "child failed: {stdout} {}",
            String::from_utf8_lossy(&output.stderr)
        );
        // A misspelled test filter returning success with zero tests is
        // not evidence that the second process attempted acquisition.
        assert!(stdout.contains(&format!("P09_OWNER_CHILD:{mode}")));
    }

    #[test]
    fn session_owner_child() {
        let Ok(mode) = std::env::var(CHILD_MODE) else {
            return;
        };
        let root = std::path::PathBuf::from(std::env::var_os(CHILD_ROOT).unwrap());
        let name = std::env::var(CHILD_NAME).unwrap();
        match mode.as_str() {
            "blocked" => {
                assert!(begin(&root, &name).is_err());
                assert!(!root.exists(), "rejected owner created a profile directory");
            }
            "clean" => {
                let mut lease = begin(&root, &name).unwrap();
                lease.finish(true).unwrap();
                drop(lease);
                assert_eq!(fs::read(root.join(NAME)).unwrap(), CLEAN);
            }
            "ack-blocked" => {
                assert!(acknowledge_named(&root, true, &name).is_err());
                assert_eq!(fs::read(root.join(NAME)).unwrap(), ACTIVE);
            }
            "abandon" => {
                let _lease = begin(&root, &name).unwrap();
                println!("P09_OWNER_CHILD:{mode}");
                std::io::stdout().flush().unwrap();
                // Disposable test child: no audio or keyboard backend is
                // created. Exit deliberately skips both lease destructors.
                std::process::exit(0);
            }
            _ => panic!("unknown P09 owner test mode"),
        }
        println!("P09_OWNER_CHILD:{mode}");
    }

    #[test]
    fn owned_marker_blocks_parallel_owner_and_ack_then_requires_manual_recovery() {
        let root = TestDir::new("p09-marker");
        let name = namespace(&root);
        assert_eq!(status(&root.0), RecoveryState::Ready);
        let mut lease = begin(&root.0, &name).unwrap();
        assert_eq!(status(&root.0), RecoveryState::Unavailable);
        assert!(begin(&root.0, &name).is_err());
        assert!(acknowledge_named(&root.0, true, &name).is_err());
        assert!(lease.finish(false).is_err());
        drop(lease);
        assert_eq!(status(&root.0), RecoveryState::Interrupted);
        assert!(begin(&root.0, &name).is_err());
        assert!(acknowledge_named(&root.0, false, &name).is_err());
        assert_eq!(fs::read(root.0.join(NAME)).unwrap(), ACTIVE);
        acknowledge_named(&root.0, true, &name).unwrap();
        assert_eq!(fs::read(root.0.join(NAME)).unwrap(), ACKNOWLEDGED);
        assert_eq!(status(&root.0), RecoveryState::Ready);
        let mut lease = begin(&root.0, &name).unwrap();
        lease.finish(true).unwrap();
        drop(lease);
        assert_eq!(fs::read(root.0.join(NAME)).unwrap(), CLEAN);
        assert_eq!(status(&root.0), RecoveryState::Ready);
    }

    #[test]
    fn malformed_marker_is_not_rewritten_by_start_or_acknowledgment() {
        let root = TestDir::new("p09-marker-corrupt");
        let name = namespace(&root);
        let path = root.file(NAME, b"PNP09S01");
        assert_eq!(status(&root.0), RecoveryState::Unavailable);
        assert!(begin(&root.0, &name).is_err());
        assert!(acknowledge_named(&root.0, true, &name).is_err());
        assert_eq!(fs::read(path).unwrap(), b"PNP09S01");
        let other = root.0.join("other");
        let mut lease = begin(&other, &name).unwrap();
        lease.finish(true).unwrap();
    }

    #[test]
    fn session_owner_excludes_other_profiles_and_processes_until_lease_drop() {
        let root = TestDir::new("p09-cross-profile");
        let other = TestDir::new("p09-cross-process");
        let contender = other.0.join("profile");
        let name = namespace(&root);
        let mut lease = begin(&root.0, &name).unwrap();
        // A Windows mutex alone would allow this same-thread recursion.
        assert!(begin(&contender, &name).is_err());
        assert!(!contender.exists());
        child(&contender, &name, "blocked");
        let interrupted = other.0.join("interrupted-profile");
        fs::create_dir(&interrupted).unwrap();
        fs::write(interrupted.join(NAME), ACTIVE).unwrap();
        child(&interrupted, &name, "ack-blocked");
        lease.finish(true).unwrap();
        // The receipt/worker can still use the lease after marking clean;
        // finish must not release global ownership ahead of its Drop.
        child(&contender, &name, "blocked");
        drop(lease);
        acknowledge_named(&interrupted, true, &name).unwrap();
        child(&contender, &name, "clean");
        assert_eq!(status(&contender), RecoveryState::Ready);
        assert_eq!(fs::read(contender.join(NAME)).unwrap(), CLEAN);
    }

    #[test]
    fn abandoned_owner_persists_interruption_without_rewriting_unknown_markers() {
        let root = TestDir::new("p09-abandoned");
        let name = namespace(&root);
        // Keep the kernel object alive while the owning child terminates.
        // Without an open handle Windows can destroy the named mutex; it
        // is therefore not a durable cross-profile crash-recovery record.
        let _retained = session_owner::retain_for_test(&name).unwrap();
        child(&root.0, &name, "abandon");
        let next = root.0.join("next-profile");
        assert_eq!(status(&next), RecoveryState::Ready);
        assert!(matches!(begin(&next, &name), Err(INTERRUPTED)));
        assert_eq!(fs::read(next.join(NAME)).unwrap(), ACTIVE);
        assert_eq!(fs::read(root.0.join(NAME)).unwrap(), ACTIVE);
        assert_eq!(status(&next), RecoveryState::Interrupted);
        // The abandoned observation stays blocked after the mutex itself
        // has been released normally by the rejected acquisition.
        assert!(matches!(begin(&next, &name), Err(INTERRUPTED)));
        assert!(acknowledge_named(&next, false, &name).is_err());
        acknowledge_named(&next, true, &name).unwrap();
        let mut lease = begin(&next, &name).unwrap();
        lease.finish(true).unwrap();
        drop(lease);
        assert_eq!(status(&next), RecoveryState::Ready);

        // A later abandoned owner still cannot overwrite a foreign marker.
        let later = root.0.join("later-profile");
        child(&later, &name, "abandon");
        let corrupt = root.0.join("corrupt-profile");
        fs::create_dir(&corrupt).unwrap();
        fs::write(corrupt.join(NAME), b"foreign").unwrap();
        assert!(matches!(begin(&corrupt, &name), Err(BAD)));
        assert_eq!(fs::read(corrupt.join(NAME)).unwrap(), b"foreign");
    }

    #[test]
    fn owner_open_failure_and_invalid_root_never_create_a_profile_marker() {
        let root = TestDir::new("p09-owner-error");
        let next = root.0.join("new-profile");
        // Backslash is forbidden after the Local namespace prefix.
        let invalid = "Local\\PianinoStudio.P09.Invalid\\Name";
        assert!(begin(&next, invalid).is_err());
        assert!(!next.exists());
        assert!(
            Lease::begin_with(Path::new("relative"), || {
                panic!("an invalid root must not try to acquire the owner")
            })
            .is_err()
        );
        // Failed open released the thread claim and did not poison Start.
        let mut lease = begin(&next, &namespace(&root)).unwrap();
        lease.finish(true).unwrap();
    }
}
