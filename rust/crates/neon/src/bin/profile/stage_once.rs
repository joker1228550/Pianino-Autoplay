//! One isolated operation per confirmed plan and selected output root.
//! Abandoned attempts are never resumed, promoted, removed or overwritten.
use super::{Plan, Roots, destination::Directory, hex, publication, revision, switch_lab};
use crate::{State, bundle, state};
use std::{
    fs,
    path::{Path, PathBuf},
};

const BAD: &str = "Каталог попыток изменился или содержит посторонние записи.";
const LIMIT: usize = 64;
pub(super) const LOCK: &str = "stage.lock";

// Only the last of a contiguous series can have reached the publication
// point. Refuse gaps and ambiguous receipts instead of guessing by mtime.
pub(super) fn inspect(root: &Path) -> Result<(PathBuf, bool), &'static str> {
    let mut count = 0;
    for entry in fs::read_dir(root).map_err(|_| BAD)? {
        let name = entry.map_err(|_| BAD)?.file_name();
        if name == LOCK {
            continue;
        }
        count += 1;
        if count > LIMIT {
            return Err(BAD);
        }
    }
    for n in 0..count {
        let path = root.join(format!("attempt-{n:02}"));
        if state(&path) != State::Directory {
            return Err(BAD);
        }
        let pending = state(&path.join("candidate.manifest.pending"));
        match state(&path.join("candidate.manifest")) {
            State::Missing if matches!(pending, State::File(_) | State::Missing) => {}
            State::File(_) if n + 1 == count && pending == State::Missing => {
                return Ok((path, true));
            }
            _ => return Err(BAD),
        }
    }
    if count == LIMIT {
        return Err("Достигнут предел попыток. Проверьте сохранённые каталоги.");
    }
    Ok((root.join(format!("attempt-{count:02}")), false))
}

pub(super) fn run(
    roots: &Roots,
    target: &Path,
    backup: bool,
    plan: Plan,
    directory: &Path,
    expected: &str,
) -> Result<(), &'static str> {
    if plan.blocked || plan.payload.is_none() || hex(&plan.fingerprint()) != expected {
        return Err("План не подтверждён. Повторите предпросмотр.");
    }
    revision::isolated(roots, target, directory)?;
    let parent = Directory::acquire(directory)?;
    let root = directory.join(format!("pianino-{expected}"));
    if state(&root) == State::Missing {
        fs::create_dir(&root).map_err(|_| BAD)?;
        publication::sync_dir(directory)?;
    }
    let guard = Directory::acquire(&root)?;
    parent.check()?;
    let lock = root.join(LOCK);
    if state(&lock) == State::Missing {
        if fs::read_dir(&root).map_err(|_| BAD)?.next().is_some() {
            return Err(BAD);
        }
        // Empty by design. Termination between creation and flush cannot
        // leave a partial signature or a stale PID that blocks a retry.
        bundle::create(&lock, b"").map_err(|_| BAD)?;
        publication::sync_dir(&root)?;
    }
    let _lease = switch_lab::acquire_lock(&lock, b"")
        .map_err(|_| "Операция занята или файл блокировки повреждён.")?;
    guard.check()?;
    let (path, ready) = inspect(&root)?;
    revision::stage_or_verify(roots, target, backup, plan, &path, expected, ready)?;
    publication::sync_dir(&root)?;
    guard.check()?;
    parent.check()?;
    let (published, sealed) = inspect(&root)?;
    if !sealed || published != path {
        return Err(BAD);
    }
    println!("Неактивная ревизия: {path:?}");
    println!("Уже была готова: {ready}. Рабочий профиль не изменён.");
    Ok(())
}
