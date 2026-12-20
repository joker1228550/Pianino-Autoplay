//! Immutable source package plus one bounded inert marker. A separate lock is
//! required because the live launch already owns setup.lock. No selection,
//! release extraction or readiness record is published here.
use super::{Context, Prepared, archive, bad, cancelled, model, policy, record, source, store};
use crate::{signed, trial};
use std::{
    fs::{self, File},
    io::{self, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

const MARKER: &str = "update-channel.stage";

#[link(name = "kernel32")]
unsafe extern "system" {
    fn MoveFileExW(source: *const u16, target: *const u16, flags: u32) -> i32;
}

struct Lock {
    _file: File,
    _pins: Vec<File>,
    work: PathBuf,
}

impl Lock {
    fn open(root: &Path) -> io::Result<Self> {
        let work = root.join("work");
        let pins = signed::pin_directory(&work)
            .ok_or_else(|| bad("Каталог сохранения обновлений содержит ссылку."))?;
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(0x0020_0000)
            .open(work.join("update-channel.lock"))
            .map_err(|_| bad("Другая проверка уже сохраняет обновление."))?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.len() != 0 || meta.file_attributes() & 0x400 != 0 {
            return Err(bad("Повреждён замок сохранения обновлений."));
        }
        Ok(Self {
            _file: file,
            _pins: pins,
            work,
        })
    }

    fn read(&self) -> io::Result<Option<Vec<u8>>> {
        match fs::symlink_metadata(self.work.join(MARKER)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
            Ok(_) => archive::read(&self.work.join(MARKER), record::LIMIT).map(Some),
        }
    }

    fn matches(&self, record: &record::Record) -> io::Result<()> {
        if self.read()?.as_deref() == Some(record.frame()?.as_slice()) {
            Ok(())
        } else {
            Err(bad("Сохранённое обновление изменилось или было отменено."))
        }
    }

    fn remove(&self, record: &record::Record) -> io::Result<()> {
        if self.read()?.as_deref() == Some(record.frame()?.as_slice()) {
            fs::remove_file(self.work.join(MARKER))?;
        }
        Ok(())
    }

    fn publish(&self, expected: Option<&[u8]>, raw: &[u8]) -> io::Result<()> {
        if self.read()?.as_deref() != expected {
            return Err(bad("Сохранённое описание изменилось перед записью."));
        }
        let temporary = self
            .work
            .join(format!("current-channel-{:032x}.pending", store::nonce()?));
        let result = (|| {
            let mut file = File::create_new(&temporary)?;
            file.write_all(raw)?;
            file.sync_all()?;
            drop(file);
            if archive::read(&temporary, record::LIMIT)? != raw
                || self.read()?.as_deref() != expected
            {
                return Err(bad("Не совпало проверочное чтение описания обновления."));
            }
            let target = self.work.join(MARKER);
            if expected.is_none() {
                store::publish(&temporary, &target)?;
            } else {
                let from: Vec<u16> = temporary.as_os_str().encode_wide().chain([0]).collect();
                let to: Vec<u16> = target.as_os_str().encode_wide().chain([0]).collect();
                // SAFETY: pinned work directory, exact previously read marker,
                // one held channel writer. Only this known marker is replaced;
                // the original package, selection and user data are untouched.
                if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 1 | 8) } == 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            if self.read()?.as_deref() != Some(raw) {
                return Err(bad("Итоговое описание обновления не совпало."));
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

pub(super) fn stage(
    context: &Context,
    policy: &policy::Snapshot,
    record: &record::Record,
    package: &archive::Package,
    cancel: &AtomicBool,
) -> io::Result<()> {
    let lock = Lock::open(&context.root)?;
    let before = lock.read()?;
    if let Some(raw) = &before {
        record::Record::parse(raw)?;
    }
    cancelled(cancel)?;
    context.fresh()?;
    policy.fresh(&context.profile)?;
    if package.verified != record.release {
        return Err(bad("Изменилась сохраняемая версия."));
    }
    store::retain_acquired(&context.root, package, cancel)?;
    cancelled(cancel)?;
    context.fresh()?;
    let _policy = policy::Guard::lock(&context.profile, policy)?;
    cancelled(cancel)?;
    let raw = record.frame()?;
    lock.publish(before.as_deref(), &raw)?;
    if let Err(error) = cancelled(cancel)
        .and_then(|()| context.fresh())
        .and_then(|()| policy.fresh(&context.profile))
    {
        lock.remove(record)?;
        return Err(error);
    }
    Ok(())
}

pub(super) fn discard(root: &Path, record: &record::Record) -> io::Result<()> {
    Lock::open(root)?.remove(record)
}

pub(super) fn pending(root: &Path, profile: &Path, source: &str) -> io::Result<Option<Prepared>> {
    let root = archive::absolute(root)?;
    let state = store::snapshot(&root)?;
    // Recovery of an existing pending/trial installation takes precedence.
    if !state.committed
        || state.route != trial::Route::Accepted
        || state.initialization_pending
        || state.selection.as_ref().is_none_or(|s| s.pending.is_some())
    {
        return Ok(None);
    }
    let context = Context::open(&root, profile, &state)?;
    let lock = Lock::open(&root)?;
    let Some(raw) = lock.read()? else {
        return Ok(None);
    };
    let record = record::Record::parse(&raw)?;
    let policy = policy::Snapshot::read(&context.profile)?;
    if !record.matches(&context, source)? || policy.raw() != record.policy_raw.as_deref() {
        return Ok(None);
    }
    let package = archive::inspect(&archive::retained(&context.root, &record.release.package))?;
    if package.verified != record.release
        || model::action(&state, &package.verified).map_err(bad)? != model::Action::Offer
    {
        return Err(bad(
            "Сохранённый исходный пакет больше не соответствует обновлению.",
        ));
    }
    Ok(Some(Prepared {
        context,
        policy,
        record,
    }))
}

pub(super) fn plan(prepared: &Prepared) -> io::Result<store::Plan> {
    let lock = Lock::open(&prepared.context.root)?;
    lock.matches(&prepared.record)?;
    let source = source()?.ok_or_else(|| bad(model::UNCONFIGURED))?;
    if !prepared.record.matches(&prepared.context, source)? {
        return Err(bad("Изменилась привязка канала обновлений."));
    }
    let plan = store::plan(
        &prepared.context.root,
        &prepared.context.profile,
        &archive::retained(&prepared.context.root, &prepared.record.release.package),
    )?;
    if plan.action != model::Action::Offer || plan.package.verified != prepared.record.release {
        return Err(bad(
            "Проверенный план отличается от сохранённого обновления.",
        ));
    }
    Ok(plan)
}

pub(super) fn validate(prepared: &Prepared) -> io::Result<()> {
    let lock = Lock::open(&prepared.context.root)?;
    lock.matches(&prepared.record)?;
    let source = source()?.ok_or_else(|| bad(model::UNCONFIGURED))?;
    if !prepared.record.matches(&prepared.context, source)? {
        return Err(bad("Канал сохранённого обновления изменился."));
    }
    let package = archive::inspect(&archive::retained(
        &prepared.context.root,
        &prepared.record.release.package,
    ))?;
    if package.verified != prepared.record.release {
        return Err(bad("Сохранённый пакет обновления изменился."));
    }
    Ok(())
}

/// Held only until the durable Offer boundary, never during the new Studio's
/// lifetime. Both automatic and explicit channel returns must recheck it.
pub(crate) struct ApplyGuard {
    _channel: Lock,
    _policy: policy::Guard,
    record: record::Record,
}

impl ApplyGuard {
    pub(crate) fn consumed(self) -> io::Result<()> {
        self._channel.matches(&self.record)?;
        self._channel.remove(&self.record)
    }
}

pub(super) fn authorize(prepared: &Prepared) -> io::Result<ApplyGuard> {
    let channel = Lock::open(&prepared.context.root)?;
    channel.matches(&prepared.record)?;
    let source = source()?.ok_or_else(|| bad(model::UNCONFIGURED))?;
    if !prepared.record.matches(&prepared.context, source)? {
        return Err(bad("Канал сохранённого обновления изменился."));
    }
    prepared.context.fresh()?;
    let policy = policy::Guard::lock(&prepared.context.profile, &prepared.policy)?;
    Ok(ApplyGuard {
        _channel: channel,
        _policy: policy,
        record: prepared.record.clone(),
    })
}
