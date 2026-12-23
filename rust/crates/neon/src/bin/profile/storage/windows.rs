//! Windows-only metadata inventory by already held directory handles.
//! Unlike a path-based per-file probe this never opens a file entry or
//! follows its reparse target. Retain ancestor guards; only descend into
//! a verified ordinary directory with the matching volume/file identity.
//! Read-only reporting only: cache cleanup retains its original per-file
//! checks, lease and plan fingerprint. This is not an atomic snapshot.
use super::{BAD, MAX_DEPTH, MAX_ENTRIES, Mode, Scan, category, destination, entries};
use std::{
    ffi::{OsString, c_void},
    fs::File,
    io,
    os::windows::{ffi::OsStringExt, io::AsRawHandle},
    path::Path,
};

const BUFFER_BYTES: usize = 64 * 1024;
const NO_MORE_FILES: i32 = 18;
const RESTART: i32 = 11;
const CONTINUE: i32 = 10;

#[repr(align(8))]
struct Buffer([u8; BUFFER_BYTES]);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetFileInformationByHandleEx(
        file: *mut c_void,
        class: i32,
        buffer: *mut c_void,
        bytes: u32,
    ) -> i32;
    fn GetFileInformationByHandle(file: *mut c_void, information: *mut u32) -> i32;
}

#[derive(Debug, PartialEq, Eq)]
enum Failure {
    Unsupported,
    Changed,
}

fn identity(file: &File) -> Result<(u32, u64), Failure> {
    let mut info = [0u32; 13];
    // SAFETY: live borrowed handle and writable BY_HANDLE_FILE_INFORMATION.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
        return Err(Failure::Changed);
    }
    let id = (u64::from(info[11]) << 32) | u64::from(info[12]);
    if id == 0 {
        return Err(Failure::Unsupported);
    }
    Ok((info[7], id))
}

fn next(
    file: &File,
    first: bool,
    buffer: &mut Buffer,
) -> Result<Option<Vec<entries::Entry>>, Failure> {
    buffer.0.fill(0);
    // SAFETY: live directory handle, 8-byte aligned writable buffer.
    // The safe parser bounds every offset before reading any data.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            if first { RESTART } else { CONTINUE },
            buffer.0.as_mut_ptr().cast(),
            BUFFER_BYTES as u32,
        )
    };
    if ok != 0 {
        return entries::parse(&buffer.0)
            .map(Some)
            .map_err(|_| Failure::Changed);
    }
    match io::Error::last_os_error().raw_os_error() {
        Some(NO_MORE_FILES) => Ok(None),
        // Explicitly unsupported information class/filesystem. Fall back
        // to the previous guarded traversal, discarding the entire scan.
        Some(1 | 50 | 87 | 120 | 124) => Err(Failure::Unsupported),
        _ => Err(Failure::Changed),
    }
}

struct Walker<'a> {
    root: &'a Path,
    mode: Mode,
    scope: &'a str,
    volume: u32,
    scan: Scan,
}

impl Walker<'_> {
    fn visit(
        &mut self,
        folder: &Path,
        guard: &destination::Directory,
        depth: usize,
    ) -> Result<(), Failure> {
        if depth > MAX_DEPTH {
            self.scan.limited = true;
            return Ok(());
        }
        guard.check().map_err(|_| Failure::Changed)?;
        let mut buffer = Box::new(Buffer([0; BUFFER_BYTES]));
        let mut first = true;
        loop {
            let Some(batch) = next(guard.held_file(), first, &mut buffer)? else {
                break;
            };
            first = false;
            guard.check().map_err(|_| Failure::Changed)?;
            for row in batch {
                if row.dot() {
                    continue;
                }
                if self.scan.entries >= MAX_ENTRIES {
                    self.scan.limited = true;
                    return Ok(());
                }
                self.scan.entries += 1;
                if !row.valid_component() || row.is_device() {
                    self.scan.unavailable += 1;
                    continue;
                }
                if row.is_redirected() {
                    self.scan.links += 1;
                    continue;
                }
                let path = folder.join(OsString::from_wide(&row.name));
                if row.is_directory() {
                    if depth == MAX_DEPTH {
                        self.scan.limited = true;
                        continue;
                    }
                    if row.id == 0 {
                        return Err(Failure::Unsupported);
                    }
                    guard.check().map_err(|_| Failure::Changed)?;
                    let Ok(child) = destination::Directory::acquire(&path) else {
                        self.scan.unavailable += 1;
                        continue;
                    };
                    if identity(child.held_file())? != (self.volume, row.id) {
                        return Err(Failure::Changed);
                    }
                    guard.check().map_err(|_| Failure::Changed)?;
                    self.visit(&path, &child, depth + 1)?;
                } else {
                    let relative = path.strip_prefix(self.root).map_err(|_| Failure::Changed)?;
                    let usage = self
                        .scan
                        .groups
                        .entry(category(self.mode, relative, self.scope))
                        .or_default();
                    usage.files += 1;
                    usage.bytes = usage.bytes.saturating_add(row.size);
                }
            }
            guard.check().map_err(|_| Failure::Changed)?;
        }
        guard.check().map_err(|_| Failure::Changed)
    }
}

pub(super) fn scan(
    root: &Path,
    guard: &destination::Directory,
    mode: Mode,
    scope: &str,
) -> Result<Option<Scan>, String> {
    let result = (|| {
        let (volume, _) = identity(guard.held_file())?;
        let mut walker = Walker {
            root,
            mode,
            scope,
            volume,
            scan: Scan::default(),
        };
        walker.visit(root, guard, 0)?;
        Ok(walker.scan)
    })();
    match result {
        Ok(scan) => Ok(Some(scan)),
        Err(Failure::Unsupported) => Ok(None),
        // Do not publish a complete report for an invalid/replaced
        // enumeration. An explicit access/identity failure is not hidden.
        Err(Failure::Changed) => Err(BAD.into()),
    }
}
