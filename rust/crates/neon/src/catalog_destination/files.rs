//! Bounded stable reads. Never create a directory, follow a reparse point or
//! open a music path found inside an index. This is not a process sandbox.
use pianino_midi::project_file::sha256;
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::Read,
    path::{Component, Path, PathBuf},
};

type Result<T> = std::result::Result<T, ()>;

fn redirected(info: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        info.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        info.is_symlink()
    }
}

fn local(path: &Path) -> Result<()> {
    if !path.is_absolute()
        || path
            .to_str()
            .is_none_or(|s| s.chars().any(char::is_control))
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Err(());
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        if !matches!(path.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return Err(());
        }
        if path.components().any(|c| {
            matches!(c, Component::Normal(s)
            if s.to_str().is_none_or(|s| s.contains(':') || s.ends_with(['.', ' '])))
        }) {
            return Err(());
        }
    }
    Ok(())
}

fn directory(path: &Path) -> Result<()> {
    local(path)?;
    for parent in path.ancestors() {
        let info = fs::symlink_metadata(parent).map_err(|_| ())?;
        if !info.is_dir() || redirected(&info) {
            return Err(());
        }
    }
    Ok(())
}

struct Directory {
    path: PathBuf,
    canonical: PathBuf,
    handle: File,
}

impl Directory {
    fn open(path: &Path) -> Result<Self> {
        directory(path)?;
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(3).custom_flags(0x02200000);
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(0x10000 | 0x20000);
        }
        let value = Self {
            path: path.into(),
            canonical: fs::canonicalize(path).map_err(|_| ())?,
            handle: options.open(path).map_err(|_| ())?,
        };
        value.verify()?;
        Ok(value)
    }

    fn verify(&self) -> Result<()> {
        directory(&self.path)?;
        let opened = self.handle.metadata().map_err(|_| ())?;
        if !opened.is_dir()
            || redirected(&opened)
            || fs::canonicalize(&self.path).map_err(|_| ())? != self.canonical
        {
            return Err(());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let current = fs::symlink_metadata(&self.path).map_err(|_| ())?;
            if opened.dev() != current.dev() || opened.ino() != current.ino() {
                return Err(());
            }
        }
        Ok(())
    }
}

fn read(path: &Path, limit: u64) -> Result<Option<Vec<u8>>> {
    local(path)?;
    let info = match fs::symlink_metadata(path) {
        Ok(info) => info,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(()),
    };
    if !info.is_file() || redirected(&info) || info.len() > limit {
        return Err(());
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
        options.custom_flags(0x20000);
    }
    let file = options.open(path).map_err(|_| ())?;
    let opened = file.metadata().map_err(|_| ())?;
    if !opened.is_file() || redirected(&opened) || opened.len() > limit {
        return Err(());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ())?;
    if bytes.len() as u64 > limit {
        return Err(());
    }
    Ok(Some(bytes))
}

#[derive(Default)]
pub(crate) struct ReadSet {
    directories: Vec<Directory>,
    files: Vec<(PathBuf, u64, Option<[u8; 32]>)>,
}

impl ReadSet {
    pub fn directory(&mut self, path: &Path) -> Result<()> {
        self.directories.push(Directory::open(path)?);
        Ok(())
    }

    pub fn optional(&mut self, path: &Path, limit: u64) -> Result<Option<Vec<u8>>> {
        let bytes = read(path, limit)?;
        self.files
            .push((path.into(), limit, bytes.as_deref().map(sha256)));
        Ok(bytes)
    }

    pub fn read(&mut self, path: &Path, limit: u64) -> Result<Vec<u8>> {
        self.optional(path, limit)?.ok_or(())
    }

    pub fn verify(&self) -> Result<()> {
        for directory in &self.directories {
            directory.verify()?;
        }
        for (path, limit, expected) in &self.files {
            if read(path, *limit)?.as_deref().map(sha256) != *expected {
                return Err(());
            }
        }
        for directory in &self.directories {
            directory.verify()?;
        }
        Ok(())
    }
}
