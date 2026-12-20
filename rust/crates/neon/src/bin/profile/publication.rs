//! A single no-replacement publication point for sealed migration receipts.
//! A pending receipt, even with all payload files present, is never ready.
//! A failed write is retained for inspection; no incomplete root is reused.
//! This covers abrupt process exit, not a proof of physical power-loss safety.
use super::{destination::Directory, probe};
use crate::{State, state, verify};
#[cfg(windows)]
use std::fs;
#[cfg(unix)]
use std::fs::File;
use std::{fs::OpenOptions, io::Write, path::Path};

const BAD: &str = "Манифест не опубликован; сохраните неполную попытку.";
pub(super) const MARKERS: [&str; 5] = [
    "candidate.manifest",
    "native.manifest",
    "first-start.manifest",
    "recovery.manifest",
    "draft.manifest",
];
// Applied session-only and combined history use the same final marker.
pub(super) const APPLIED: &str = "applied-recovery.manifest";

pub(super) fn recognized(marker: &str) -> bool {
    MARKERS.contains(&marker)
        || matches!(
            marker,
            APPLIED
                | "diagnostics.manifest"
                | "audio-evidence.manifest"
                | "recognition-queue.manifest"
                | "models.ready"
                | "job.manifest"
                | "queued.manifest"
                | "started.manifest"
                | "cancel.manifest"
                | "outcome.manifest"
                | "recovered.manifest"
                | "recognition-result.manifest"
                | "basic-pitch-checkpoints.manifest"
                | "dettato-checkpoints.manifest"
                | "legacy-export.manifest"
                | "draft-profile.manifest"
        )
}

pub(super) fn sync_dir(path: &Path) -> Result<(), &'static str> {
    #[cfg(unix)]
    File::open(path)
        .and_then(|f| f.sync_all())
        .map_err(|_| "Не подтверждена запись каталога.")?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

// Never replace a destination, even if it appeared after the preflight.
// The caller retains directory guards and the exclusive cooperating lock.
#[cfg(windows)]
pub(super) fn move_new(from: &Path, to: &Path) -> Result<(), &'static str> {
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
        return Err("Не удалось атомарно опубликовать запись.");
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub(super) fn move_new(from: &Path, to: &Path) -> Result<(), &'static str> {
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
        return Err("Не удалось атомарно опубликовать запись.");
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
pub(super) fn move_new(_: &Path, _: &Path) -> Result<(), &'static str> {
    Err("Атомарная публикация на этой ОС не проверена.")
}

/// Fault boundaries exist in the test executable only. The production CLI
/// cannot be made to exit or simulate a disk fault with environment variables.
#[inline]
pub(super) fn boundary(marker: &str, phase: &str) -> Result<(), &'static str> {
    #[cfg(test)]
    {
        let wanted = format!("{marker}:{phase}");
        if std::env::var("PN_PUBLICATION_TEST_STOP").as_deref() == Ok(wanted.as_str()) {
            std::process::exit(86);
        }
        if std::env::var("PN_PUBLICATION_TEST_FAIL").as_deref() == Ok(wanted.as_str()) {
            return Err(BAD);
        }
    }
    #[cfg(not(test))]
    let _ = (marker, phase);
    Ok(())
}

/// Called only after the complete payload has been independently read back.
/// Create and flush the exact pending bytes, reread them, then atomically
/// rename without replacing an existing final file on the same volume.
pub(super) fn ready(
    root: &Directory,
    path: &Path,
    marker: &str,
    bytes: &[u8],
) -> Result<(), &'static str> {
    if !recognized(marker) || bytes.is_empty() {
        return Err(BAD);
    }
    root.check()?;
    if !root.owns(path) {
        return Err(BAD);
    }
    let final_path = path.join(marker);
    let pending = path.join(format!("{marker}.pending"));
    if state(&final_path) != State::Missing || state(&pending) != State::Missing {
        return Err(BAD);
    }
    boundary(marker, "payload-verified")?;
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&pending).map_err(|_| BAD)?;
    let (first, second) = bytes.split_at(bytes.len() / 2);
    file.write_all(first).map_err(|_| BAD)?;
    boundary(marker, "partial-receipt")?;
    file.write_all(second)
        .and_then(|()| file.sync_all())
        .map_err(|_| BAD)?;
    drop(file);
    root.check()?;
    if verify::read_stable_limited(
        &probe(pending.clone(), "pending-receipt"),
        bytes.len() as u64,
    )? != bytes
    {
        return Err(BAD);
    }
    sync_dir(path)?;
    boundary(marker, "prepared")?;
    root.check()?;
    move_new(&pending, &final_path)?;
    boundary(marker, "renamed")?;
    sync_dir(path)?;
    root.check()?;
    boundary(marker, "published")?;
    Ok(())
}
