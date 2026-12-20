//! Durable selection for a single, externally authenticated A/B pair.
//! Files contain slot IDs and digests, never executable paths. The caller
//! verifies both slots and holds this journal's lease before every operation.
use crate::trial::{self, Route};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

pub const PENDING: &str = "launch.pending";

pub fn lease(root: &Path) -> io::Result<File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    let dir = fs::symlink_metadata(root)?;
    if !dir.is_dir() || dir.file_attributes() & 0x400 != 0 {
        return Err(invalid());
    }
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(0x00200000)
        .open(root.join("selection.lock"))?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() != 0 {
        return Err(invalid());
    }
    // Check under the lock. A pending launch without a durable PID may
    // still be running even if the supervisor itself has exited.
    match fs::symlink_metadata(root.join(PENDING)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(file),
        _ => Err(invalid()),
    }
}

fn read(path: &Path) -> io::Result<Option<String>> {
    use std::os::windows::fs::MetadataExt;
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() > 160 {
        return Err(invalid());
    }
    let mut text = String::new();
    File::open(path)?.take(161).read_to_string(&mut text)?;
    Ok(Some(text))
}

fn boundary(phase: &str) {
    #[cfg(test)]
    if std::env::var("PN_SELECTOR_STOP").as_deref() == Ok(phase) {
        std::process::exit(86);
    }
    let _ = phase;
}

fn publish(root: &Path, name: &str, value: &str) -> io::Result<()> {
    for n in 0..64 {
        let pending = root.join(format!("selection-{n:02}.pending"));
        let mut file = match File::create_new(&pending) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            other => other?,
        };
        let (left, right) = value.as_bytes().split_at(8);
        file.write_all(left)?;
        boundary("partial");
        file.write_all(right)?;
        file.sync_all()?;
        drop(file);
        if read(&pending)?.as_deref() != Some(value) {
            return Err(invalid());
        }
        boundary("prepared");
        let current = root.join(name);
        fs::rename(&pending, &current)?;
        boundary("renamed");
        if read(&current)?.as_deref() != Some(value) {
            return Err(invalid());
        }
        return Ok(());
    }
    Err(invalid())
}

// Caller holds the journal lease and authenticates the newer release
// sequence. Reuse the last accepted binary as the next fallback without
// copying receipts. Never reinterpret an unfinished or reverted installation.
pub fn advance(root: &Path, a: &str, b: &str, c: &str) -> io::Result<()> {
    if a == b
        || b == c
        || a == c
        || trial::route(root, a, None)? == Route::Waiting
        || trial::route(root, b, None)? != Route::Accepted
        || trial::route(root, c, None)? != Route::Trial
        || read(&root.join("rollback"))?.is_some()
    {
        return Err(invalid());
    }
    let current = read(&root.join("selection"))?.ok_or_else(invalid)?;
    let next = format!("PNSLOT1 {b} {c} A\n");
    if current == next {
        return Ok(());
    }
    if current != format!("PNSLOT1 {a} {b} B\n") {
        return Err(invalid());
    }
    publish(root, "selection", &next)
}

pub fn select(
    root: &Path,
    previous: &str,
    candidate: &str,
    rollback: bool,
) -> io::Result<&'static str> {
    if previous == candidate
        || previous.len() != 64
        || !previous
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(invalid());
    }
    let state = trial::route(root, candidate, None)?;
    let record = |slot| format!("PNSLOT1 {previous} {candidate} {slot}\n");
    let a = record("A");
    let b = record("B");
    let current = read(&root.join("selection"))?;
    if let Some(text) = &current {
        if text != &a && text != &b {
            return Err(invalid());
        }
    }
    let restore = root.join("rollback");
    let intent = record("RESTORE");
    let old = read(&restore)?;
    if old.as_ref().is_some_and(|text| text != &intent)
        || ((rollback || old.is_some()) && state != Route::Accepted)
    {
        return Err(invalid());
    }
    // Validate the pair and rollback intent first. Restarting the helper
    // can record a confirmed exit, but can never synthesize a receipt.
    if state == Route::Waiting
        && trial::recover(root, candidate, crate::liveness::exited)? == Route::Waiting
    {
        return Ok("Waiting");
    }
    if rollback && old.is_none() {
        publish(root, "rollback", &intent)?;
        boundary("restore");
    }
    let accepted = state == Route::Accepted && !rollback && old.is_none();
    let (slot, expected) = if accepted { ("B", b) } else { ("A", a) };
    if current.as_ref() != Some(&expected) {
        publish(root, "selection", &expected)?;
    }
    Ok(slot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trial::{Attempt, Event};
    use std::process::Command;

    #[test]
    fn second_upgrade_keeps_the_last_acknowledged_binary() {
        let root = std::env::temp_dir().join(format!("pn-chain-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let lock = lease(&root).unwrap();
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let c = "c".repeat(64);
        let d = "d".repeat(64);
        let id = Attempt { pid: 11, nonce: 7 };
        assert_eq!(select(&root, &a, &b, false).unwrap(), "A");
        assert!(advance(&root, &a, &b, &c).is_err());
        trial::route(&root, &b, Some((id, Event::Started))).unwrap();
        assert!(advance(&root, &a, &b, &c).is_err());
        trial::route(&root, &b, Some((id, Event::Ready))).unwrap();
        assert!(advance(&root, &a, &b, &c).is_err());
        assert_eq!(select(&root, &a, &b, false).unwrap(), "B");
        assert!(advance(&root, &a, &b, &a).is_err());
        assert!(advance(&root, &d, &b, &c).is_err());
        advance(&root, &a, &b, &c).unwrap();
        advance(&root, &a, &b, &c).unwrap();
        assert!(select(&root, &a, &b, false).is_err());
        assert_eq!(select(&root, &b, &c, false).unwrap(), "A");
        for event in [Event::Started, Event::Ready] {
            trial::route(&root, &c, Some((id, event))).unwrap();
        }
        assert_eq!(select(&root, &b, &c, false).unwrap(), "B");
        assert_eq!(select(&root, &b, &c, true).unwrap(), "A");
        assert!(advance(&root, &b, &c, &d).is_err());
        assert_eq!(select(&root, &b, &c, false).unwrap(), "A");
        drop(lock);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore]
    fn child() {
        let path = std::env::var_os("PN_SELECTOR_ROOT").unwrap();
        let root = Path::new(&path);
        let _lock = lease(root).unwrap();
        let rollback = std::env::var_os("PN_SELECTOR_BACK").is_some();
        select(root, &"a".repeat(64), &"b".repeat(64), rollback).unwrap();
    }

    #[test]
    fn interrupted_pointer_and_rollback_recover_from_the_ledger() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        for phase in ["partial", "prepared", "renamed", "restore", "cancel"] {
            let root = std::env::temp_dir().join(format!("pn-slot-{}-{phase}", std::process::id()));
            fs::create_dir(&root).unwrap();
            let lock = lease(&root).unwrap();
            assert!(lease(&root).is_err());
            assert_eq!(select(&root, &a, &b, false).unwrap(), "A");
            assert!(select(&root, &a, &b, true).is_err());
            let id = Attempt { pid: 13, nonce: 7 };
            for event in [Event::Started, Event::Ready] {
                trial::route(&root, &b, Some((id, event))).unwrap();
            }
            let mut child = Command::new(std::env::current_exe().unwrap());
            child
                .args(["--ignored", "--exact", "selector::tests::child"])
                .env("PN_SELECTOR_ROOT", &root)
                .env("PN_SELECTOR_STOP", phase)
                .env_remove("PN_SELECTOR_BACK");
            if matches!(phase, "restore" | "cancel") {
                assert_eq!(select(&root, &a, &b, false).unwrap(), "B");
                child.env("PN_SELECTOR_BACK", "1");
                if phase == "cancel" {
                    child.env("PN_SELECTOR_STOP", "partial");
                }
            }
            drop(lock);
            assert_eq!(child.output().unwrap().status.code(), Some(86));
            let lock = lease(&root).unwrap();
            let expected = if phase == "restore" { "A" } else { "B" };
            assert_eq!(select(&root, &a, &b, false).unwrap(), expected);
            assert!(select(&root, &b, &a, false).is_err());
            if phase == "cancel" {
                assert_eq!(select(&root, &a, &b, true).unwrap(), "A");
                assert_eq!(select(&root, &a, &b, false).unwrap(), "A");
            }
            fs::write(root.join("selection"), b"torn").unwrap();
            assert!(select(&root, &a, &b, false).is_err());
            drop(lock);
            fs::remove_dir_all(&root).unwrap();
        }
    }
}
