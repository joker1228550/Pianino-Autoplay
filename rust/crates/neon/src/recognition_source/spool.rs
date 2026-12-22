//! Bounded private scratch WAV. Small excerpts stay in memory; large
//! excerpts spill to a single anonymous/delete-on-close OS file. No user
//! filename, persistent queue entry, cache or external runtime is involved.
use crate::recognition_selection::SOURCE_LIMIT;
use std::{
    fs::{File, OpenOptions},
    io::{self, Cursor, Read, Seek, SeekFrom, Write},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const MEMORY_LIMIT: usize = 8 * 1024 * 1024;

enum Storage {
    Memory(Cursor<Vec<u8>>),
    File(File),
}

pub struct Spool {
    storage: Storage,
    limit: usize,
    length: u64,
    position: u64,
}

impl Spool {
    pub(super) fn new() -> Self {
        Self::with_limit(MEMORY_LIMIT)
    }

    pub(super) fn with_limit(limit: usize) -> Self {
        Self {
            storage: Storage::Memory(Cursor::new(Vec::new())),
            limit: limit.min(MEMORY_LIMIT),
            length: 0,
            position: 0,
        }
    }

    pub fn byte_len(&self) -> u64 {
        self.length
    }

    fn spill(&mut self) -> io::Result<()> {
        let Storage::Memory(memory) = &self.storage else {
            return Ok(());
        };
        let mut file = private_file()?;
        file.write_all(memory.get_ref())?;
        file.seek(SeekFrom::Start(self.position))?;
        self.storage = Storage::File(file);
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn spilled(&self) -> bool {
        matches!(self.storage, Storage::File(_))
    }
}

impl Read for Spool {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        if self.position >= self.length {
            return Ok(0);
        }
        let count = dst.len().min((self.length - self.position) as usize);
        let n = match &mut self.storage {
            Storage::Memory(c) => c.read(&mut dst[..count])?,
            Storage::File(f) => f.read(&mut dst[..count])?,
        };
        self.position += n as u64;
        Ok(n)
    }
}

impl Write for Spool {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        let end = self
            .position
            .checked_add(bytes.len() as u64)
            .filter(|&n| n <= SOURCE_LIMIT as u64)
            .ok_or(io::ErrorKind::InvalidData)?;
        if end > self.limit as u64 {
            self.spill()?;
        }
        let n = match &mut self.storage {
            Storage::Memory(c) => {
                let needed = end as usize;
                let capacity = c.get_ref().capacity();
                if needed > capacity {
                    // Amortize many small PCM writes without requesting
                    // an allocation above the configured spill threshold.
                    let target = capacity
                        .saturating_mul(2)
                        .max(4096)
                        .max(needed)
                        .min(self.limit);
                    let additional = target - c.get_ref().len();
                    c.get_mut()
                        .try_reserve_exact(additional)
                        .map_err(|_| io::ErrorKind::OutOfMemory)?;
                }
                c.write(bytes)?
            }
            Storage::File(f) => f.write(bytes)?,
        };
        self.position += n as u64;
        self.length = self.length.max(self.position);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        match &mut self.storage {
            Storage::Memory(c) => c.flush(),
            Storage::File(f) => f.flush(),
        }
    }
}

impl Seek for Spool {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let next = match pos {
            SeekFrom::Start(n) => i128::from(n),
            SeekFrom::Current(n) => i128::from(self.position) + i128::from(n),
            SeekFrom::End(n) => i128::from(self.length) + i128::from(n),
        };
        let next = u64::try_from(next)
            .ok()
            .filter(|&n| n <= SOURCE_LIMIT as u64)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let actual = match &mut self.storage {
            Storage::Memory(c) => c.seek(SeekFrom::Start(next))?,
            Storage::File(f) => f.seek(SeekFrom::Start(next))?,
        };
        self.position = actual;
        Ok(actual)
    }
}

fn private_file() -> io::Result<File> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let root = std::env::temp_dir();
    for _ in 0..128 {
        let path = root.join(format!(
            ".pianino-recognition-{}-{stamp:x}-{:x}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_FLAG_DELETE_ON_CLOSE | FILE_ATTRIBUTE_TEMPORARY.
            // Deny any other open of this private scratch file.
            options.share_mode(0).custom_flags(0x04000100);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(file) => {
                #[cfg(unix)]
                {
                    // Drop the name before any audio is written. The
                    // descriptor remains valid, even after forced exit.
                    if let Err(error) = std::fs::remove_file(&path) {
                        drop(file);
                        return Err(error);
                    }
                }
                #[cfg(not(any(unix, windows)))]
                {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    return Err(io::ErrorKind::Unsupported.into());
                }
                #[cfg(any(unix, windows))]
                return Ok(file);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_writes_grow_amortized_then_spill_without_changing_bytes() {
        let limit = 2 * 1024 * 1024;
        let mut s = Spool::with_limit(limit);
        let block = [0x5a; 2048];
        let mut last = 0;
        let mut growths = 0;
        for _ in 0..limit / block.len() {
            s.write_all(&block).unwrap();
            let Storage::Memory(c) = &s.storage else {
                panic!("premature spill");
            };
            let cap = c.get_ref().capacity();
            assert!(cap >= c.get_ref().len());
            growths += usize::from(cap != last);
            last = cap;
        }
        assert!(growths <= 12, "{growths} memory growths");
        s.write_all(b"end").unwrap();
        assert!(s.spilled());
        assert_eq!(s.byte_len(), limit as u64 + 3);
        s.seek(SeekFrom::Start(0)).unwrap();
        let mut got = Vec::new();
        s.read_to_end(&mut got).unwrap();
        assert!(got[..limit].iter().all(|&b| b == 0x5a));
        assert_eq!(&got[limit..], b"end");
    }

    #[test]
    fn spill_retains_exact_bytes_and_seek_and_never_exceeds_source_limit() {
        let data: Vec<_> = (0..200_003).map(|i| (i % 251) as u8).collect();
        let mut s = Spool::with_limit(1024);
        s.write_all(&data[..997]).unwrap();
        assert!(!s.spilled());
        s.write_all(&data[997..]).unwrap();
        assert!(s.spilled());
        assert_eq!(s.byte_len(), data.len() as u64);
        s.seek(SeekFrom::Start(43)).unwrap();
        s.write_all(b"header").unwrap();
        s.seek(SeekFrom::Start(0)).unwrap();
        let mut expected = data;
        expected[43..49].copy_from_slice(b"header");
        let mut got = Vec::new();
        s.read_to_end(&mut got).unwrap();
        assert_eq!(got, expected);
        assert!(s.seek(SeekFrom::End(-(s.byte_len() as i64) - 1)).is_err());
        assert!(s.seek(SeekFrom::Start(SOURCE_LIMIT as u64 + 1)).is_err());
        s.seek(SeekFrom::Start(SOURCE_LIMIT as u64)).unwrap();
        assert!(s.write_all(b"x").is_err());
        assert_eq!(s.byte_len(), expected.len() as u64);
    }
}
