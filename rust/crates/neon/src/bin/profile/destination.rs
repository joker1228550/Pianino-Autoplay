//! Retain the actual directory handles across staging. On Windows deny
//! delete sharing; on Unix detect a moved/replaced directory by identity.
//! This is not a sandbox against an adversarial process racing path opens.
use super::{hex, probe};
use crate::{State, redirected, state, verify};
use pianino_midi::project_file::sha256;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
};

const CHANGED: &str = "Каталог или файл ревизии изменился.";

fn open_dir(path: &Path) -> Result<File, &'static str> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT.
        // Permit other readers/writers, but no deletion/rename of this dir.
        options.share_mode(3).custom_flags(0x02200000);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // O_DIRECTORY | O_NOFOLLOW.
        options.custom_flags(0x10000 | 0x20000);
    }
    let file = options.open(path).map_err(|_| CHANGED)?;
    let info = file.metadata().map_err(|_| CHANGED)?;
    if !info.is_dir() || redirected(&info) {
        return Err(CHANGED);
    }
    Ok(file)
}

pub(super) struct Directory {
    path: PathBuf,
    canonical: PathBuf,
    handle: File,
}

impl Directory {
    pub(super) fn acquire(path: &Path) -> Result<Self, &'static str> {
        if state(path) != State::Directory {
            return Err(CHANGED);
        }
        let canonical = fs::canonicalize(path).map_err(|_| CHANGED)?;
        let handle = open_dir(path)?;
        let guard = Self {
            path: path.to_owned(),
            canonical,
            handle,
        };
        guard.check()?;
        Ok(guard)
    }

    /// Read-only directory metadata enumeration on the already verified
    /// handle. The caller retains this guard and checks identity around I/O.
    #[cfg(windows)]
    pub(super) fn held_file(&self) -> &File {
        &self.handle
    }

    pub(super) fn owns(&self, path: &Path) -> bool {
        self.path == path
    }

    pub(super) fn check(&self) -> Result<(), &'static str> {
        if state(&self.path) != State::Directory
            || fs::canonicalize(&self.path).ok().as_ref() != Some(&self.canonical)
            || !verify::same_open_path(&self.handle, &self.canonical)
        {
            return Err(CHANGED);
        }
        let current = open_dir(&self.path)?;
        if !verify::same_identity(&self.handle, &current)
            || !verify::same_open_path(&current, &self.canonical)
        {
            return Err(CHANGED);
        }
        Ok(())
    }
}

#[derive(Clone, Default)]
pub(super) struct Files(BTreeMap<String, (u64, [u8; 32])>);

impl Files {
    pub(super) fn record(&mut self, name: &str, bytes: &[u8]) -> Result<(), &'static str> {
        self.record_hash(name, bytes.len() as u64, sha256(bytes))
    }

    pub(super) fn record_hash(
        &mut self,
        name: &str,
        size: u64,
        digest: [u8; 32],
    ) -> Result<(), &'static str> {
        if self.0.insert(name.to_owned(), (size, digest)).is_some() {
            return Err(CHANGED);
        }
        Ok(())
    }

    /// Recheck *all* published bytes and exact directory membership before
    /// the ready marker is written. Never walk unrecognized subdirectories.
    pub(super) fn confirm(
        &self,
        dir: &Directory,
        songs: bool,
        marker: bool,
    ) -> Result<(), &'static str> {
        self.confirm_with(
            dir,
            songs.then_some("songs"),
            marker.then_some("candidate.manifest"),
        )
    }

    pub(super) fn confirm_with(
        &self,
        dir: &Directory,
        child: Option<&str>,
        marker: Option<&str>,
    ) -> Result<(), &'static str> {
        match child {
            Some(name) => self.confirm_children(dir, &[name], marker),
            None => self.confirm_children(dir, &[], marker),
        }
    }

    pub(super) fn confirm_children(
        &self,
        dir: &Directory,
        children: &[&str],
        marker: Option<&str>,
    ) -> Result<(), &'static str> {
        dir.check()?;
        let mut expected: BTreeSet<_> = self.0.keys().map(String::as_str).collect();
        for child in children {
            if !expected.insert(child) {
                return Err(CHANGED);
            }
        }
        if let Some(marker) = marker {
            expected.insert(marker);
        }
        for entry in fs::read_dir(&dir.path).map_err(|_| CHANGED)? {
            let entry = entry.map_err(|_| CHANGED)?;
            let name = entry.file_name();
            let name = name.to_str().ok_or(CHANGED)?;
            if !expected.remove(name) {
                return Err(CHANGED);
            }
            if marker == Some(name) {
                if !matches!(state(&entry.path()), State::File(_)) {
                    return Err(CHANGED);
                }
                continue;
            }
            if children.contains(&name) {
                if state(&entry.path()) != State::Directory {
                    return Err(CHANGED);
                }
                continue;
            }
            let (size, digest) = self.0.get(name).ok_or(CHANGED)?;
            let probe = probe(entry.path(), "staged-file-final");
            if probe.state != State::File(*size) {
                return Err(CHANGED);
            }
            let bytes = verify::read_stable_limited(&probe, *size)?;
            if sha256(&bytes) != *digest {
                return Err(CHANGED);
            }
        }
        if !expected.is_empty() {
            return Err(CHANGED);
        }
        dir.check()
    }

    /// Copy the exact previously verified inventory into a new, guarded
    /// directory. Never hard-link mutable working data to a sealed revision.
    pub(super) fn copy_into(&self, source: &Directory, output: &Directory) -> Result<(), String> {
        for (name, (size, digest)) in &self.0 {
            if name.is_empty() || name.contains(['/', '\\', ':']) || name == "." || name == ".." {
                return Err(CHANGED.into());
            }
            source.check()?;
            output.check()?;
            let probe = probe(source.path.join(name), "first-start-copy");
            if probe.state != State::File(*size) {
                return Err(CHANGED.into());
            }
            let bytes = verify::read_stable_limited(&probe, *size)?;
            if sha256(&bytes) != *digest {
                return Err(CHANGED.into());
            }
            source.check()?;
            output.check()?;
            crate::bundle::create(&output.path.join(name), &bytes)?;
        }
        Ok(())
    }

    pub(super) fn fingerprint(&self) -> String {
        let mut bytes = b"pianino-revision-files-v1\0".to_vec();
        for (name, (size, digest)) in &self.0 {
            bytes.extend_from_slice(&(name.len() as u64).to_le_bytes());
            bytes.extend_from_slice(name.as_bytes());
            bytes.extend_from_slice(&size.to_le_bytes());
            bytes.extend_from_slice(digest);
        }
        hex(&sha256(&bytes))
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
            let path = std::env::temp_dir().join(format!(
                "pn-destination-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn changed_same_length_bytes_and_extra_members_prevent_completion() {
        let fixture = Fixture::new();
        let path = fixture.0.join("Candidate");
        fs::create_dir(&path).unwrap();
        let guard = Directory::acquire(&path).unwrap();
        let mut expected = Files::default();
        expected.record("shortcuts.v1", b"abc").unwrap();
        fs::write(path.join("shortcuts.v1"), b"abc").unwrap();
        expected.confirm(&guard, false, false).unwrap();
        fs::write(path.join("shortcuts.v1"), b"xyz").unwrap();
        assert!(expected.confirm(&guard, false, false).is_err());
        fs::write(path.join("shortcuts.v1"), b"abc").unwrap();
        fs::write(path.join("extra"), b"").unwrap();
        assert!(expected.confirm(&guard, false, false).is_err());
        fs::remove_file(path.join("extra")).unwrap();
        fs::remove_file(path.join("shortcuts.v1")).unwrap();
        assert!(expected.confirm(&guard, false, false).is_err());
    }

    #[test]
    fn same_name_directory_replacement_is_not_the_held_directory() {
        let fixture = Fixture::new();
        let path = fixture.0.join("Candidate");
        fs::create_dir(&path).unwrap();
        let guard = Directory::acquire(&path).unwrap();
        let moved = fixture.0.join("Moved");
        #[cfg(windows)]
        {
            assert!(fs::rename(&path, &moved).is_err());
            guard.check().unwrap();
        }
        #[cfg(not(windows))]
        {
            fs::rename(&path, &moved).unwrap();
            fs::create_dir(&path).unwrap();
            assert!(guard.check().is_err());
        }
    }
}
