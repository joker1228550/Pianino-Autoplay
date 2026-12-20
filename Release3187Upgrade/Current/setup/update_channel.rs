//! A configured owner may acquire trusted bytes while its Studio is running.
//! Staging never takes the already-held installation lease, extracts a release,
//! changes the selection, or grants return consent. A later Plan uses all the
//! existing installation, high-water, signature and readiness gates again.
mod policy;
mod record;
mod storage;
#[cfg(test)]
mod tests;

pub(crate) use super::download::Progress;

use super::{
    archive::{self, bad},
    download, download_policy,
    model::{self, Action, Snapshot},
    store,
};
use crate::{
    signed, trial,
    update_owner::channel::{OfferIdentity, PersistedPolicy, Policy, PolicyEpoch, Trigger},
};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
};

#[cfg(current_setup_test)]
const SOURCE: Option<&str> = option_env!("PN_CURRENT_CHANNEL");
#[cfg(not(current_setup_test))]
const SOURCE: Option<&str> = None;

/// Trust and URL are compile-time owner configuration, never child messages.
pub fn configured() -> bool {
    !crate::native::ANCHOR.is_empty() && SOURCE.is_some_and(|s| !s.is_empty())
}

fn source() -> io::Result<Option<&'static str>> {
    if !configured() {
        return Ok(None);
    }
    let source = SOURCE.unwrap();
    download_policy::parse(source).map_err(bad)?;
    Ok(Some(source))
}

fn cancelled(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(bad("Проверка обновления отменена."))
    } else {
        Ok(())
    }
}

fn digest(value: &[u8]) -> io::Result<String> {
    signed::hex(value).ok_or_else(|| bad("Не удалось закрепить идентичность обновления."))
}

fn bytes<const N: usize>(value: &str) -> io::Result<[u8; N]> {
    if value.len() != N * 2
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(bad("Неверная идентичность подписанной версии."));
    }
    let mut result = [0; N];
    for (out, pair) in result.iter_mut().zip(value.as_bytes().chunks_exact(2)) {
        *out = u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16)
            .map_err(|_| bad("Неверная идентичность подписанной версии."))?;
    }
    Ok(result)
}

fn identity(value: &signed::Verified) -> io::Result<OfferIdentity> {
    let offer = OfferIdentity {
        sequence: value.sequence,
        build: bytes(&value.build)?,
        package: bytes(&value.package)?,
        inventory: bytes(&value.inventory)?,
        length: value.length,
    };
    offer
        .validate()
        .map_err(|_| bad("Неверное описание обновления."))?;
    if offer.length > download_policy::MAX_PACKAGE {
        return Err(bad("Обновление превышает допустимый размер."));
    }
    Ok(offer)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
    root: PathBuf,
    profile: PathBuf,
    accepted: Snapshot,
}

impl Context {
    pub fn policy(&self) -> io::Result<PersistedPolicy> {
        self.fresh()?;
        Ok(policy::Snapshot::read(&self.profile)?.value())
    }

    /// Called by the owner with its accepted launch snapshot, before handing
    /// a capability to Studio. A live journal may subsequently be Waiting.
    pub fn open(root: &Path, profile: &Path, accepted: &Snapshot) -> io::Result<Self> {
        if !accepted.committed
            || accepted.identity.is_none()
            || accepted.initialization_pending
            || accepted.route != trial::Route::Accepted
            || accepted
                .selection
                .as_ref()
                .is_none_or(|s| s.pending.is_some())
        {
            return Err(bad("Для канала нужна завершённая принятая установка."));
        }
        let context = Self {
            root: archive::absolute(root)?,
            profile: archive::absolute(profile)?,
            accepted: accepted.clone(),
        };
        if store::profile_path(accepted.identity.as_ref().unwrap())? != context.profile {
            return Err(bad("Канал относится к другому профилю."));
        }
        context.fresh()?;
        let selected = context.accepted.selection.as_ref().unwrap();
        let (actual, _pins) = archive::pinned(&context.root, &selected.current.package)?;
        if actual != selected.current {
            return Err(bad("Изменились файлы принятой версии."));
        }
        Ok(context)
    }

    fn fresh(&self) -> io::Result<()> {
        let actual = store::snapshot(&self.root)?;
        if actual.identity != self.accepted.identity
            || actual.selection != self.accepted.selection
            || !actual.committed
            || actual.initialization_pending
            || !matches!(actual.route, trial::Route::Accepted | trial::Route::Waiting)
        {
            return Err(bad(
                "Состояние установки изменилось; результат проверки устарел.",
            ));
        }
        Ok(())
    }

    fn installation(&self) -> io::Result<String> {
        digest(self.accepted.identity.as_ref().unwrap().frame().as_bytes())
    }
}

pub struct Observed {
    context: Context,
    policy: policy::Snapshot,
    trigger: Trigger,
    release: signed::Verified,
}

impl Observed {
    pub fn identity(&self) -> io::Result<OfferIdentity> {
        identity(&self.release)
    }

    pub fn epoch(&self) -> PolicyEpoch {
        self.policy.value().epoch()
    }
}

pub enum Check {
    Disabled,
    Unconfigured,
    NoUpdate,
    Available(Observed),
}

/// Off never starts a background request; a manual check is metadata-only in
/// every mode. The caller chooses acquisition as a separate operation.
pub fn check(
    context: &Context,
    epoch: PolicyEpoch,
    trigger: Trigger,
    events: &Sender<store::Event>,
    cancel: &AtomicBool,
) -> io::Result<Check> {
    cancelled(cancel)?;
    let policy = policy::Snapshot::read(&context.profile)?;
    if policy.value().epoch() != epoch {
        return Err(bad("Режим обновлений изменился после запроса."));
    }
    if trigger == Trigger::Automatic && policy.value().policy() == Policy::Off {
        return Ok(Check::Disabled);
    }
    let Some(source) = source()? else {
        return Ok(Check::Unconfigured);
    };
    context.fresh()?;
    let release = download::probe(source, events, cancel)?;
    identity(&release)?;
    cancelled(cancel)?;
    context.fresh()?;
    policy.fresh(&context.profile)?;
    let selected = context.accepted.selection.as_ref().unwrap();
    if release == selected.current {
        return Ok(Check::NoUpdate);
    }
    if model::action(&context.accepted, &release).map_err(bad)? != Action::Offer {
        return Err(bad("Описание не разрешает новое обновление."));
    }
    Ok(Check::Available(Observed {
        context: context.clone(),
        policy,
        trigger,
        release,
    }))
}

pub struct Prepared {
    context: Context,
    policy: policy::Snapshot,
    record: record::Record,
}

impl Prepared {
    pub fn validate(&self) -> io::Result<()> {
        self.context.fresh()?;
        self.policy.fresh(&self.context.profile)?;
        storage::validate(self)
    }

    pub fn identity(&self) -> io::Result<OfferIdentity> {
        identity(&self.record.release)
    }

    pub fn automatic(&self) -> bool {
        self.record.automatic
    }

    pub fn epoch(&self) -> PolicyEpoch {
        self.policy.value().epoch()
    }
}

pub fn acquire(
    context: &Context,
    observed: Observed,
    automatic: bool,
    events: &Sender<store::Event>,
    cancel: &AtomicBool,
    progress: &Progress,
) -> io::Result<Prepared> {
    if observed.context != *context
        || automatic
            && (observed.trigger != Trigger::Automatic
                || observed.policy.value().policy() != Policy::Automatic)
    {
        return Err(bad(
            "Получение не соответствует подтверждённому запросу и режиму.",
        ));
    }
    cancelled(cancel)?;
    context.fresh()?;
    observed.policy.fresh(&context.profile)?;
    let source = source()?.ok_or_else(|| bad(model::UNCONFIGURED))?;
    let acquired = download::acquire(
        &context.root,
        &context.profile,
        source,
        events,
        cancel,
        progress,
    )?;
    if acquired.package.verified != observed.release {
        return Err(bad(
            "Канал изменился после проверки. Новый пакет не подготовлен.",
        ));
    }
    let record = record::Record::new(
        context,
        &observed.policy,
        &observed.release,
        automatic,
        source,
    )?;
    storage::stage(
        context,
        &observed.policy,
        &record,
        &acquired.package,
        cancel,
    )?;
    Ok(Prepared {
        context: context.clone(),
        policy: observed.policy,
        record,
    })
}

/// A late/cancelled owner response revokes only its exact inert marker. Cached
/// authenticated bytes can remain; they cannot authorize a later installation.
pub fn discard(prepared: &Prepared) -> io::Result<()> {
    storage::discard(&prepared.context.root, &prepared.record)
}

/// Used only after actual child exit; the normal Plan rejects a live journal.
pub fn prepared_plan(prepared: Prepared) -> io::Result<store::Plan> {
    prepared.context.fresh()?;
    prepared.policy.fresh(&prepared.context.profile)?;
    let mut plan = storage::plan(&prepared)?;
    plan.channel = Some(Authority { prepared });
    Ok(plan)
}

/// A manual acquisition remains available for an explicit owner handoff, but
/// is never interpreted as automatic next-launch installation consent.
pub fn pending(root: &Path, profile: &Path) -> io::Result<Option<store::Plan>> {
    let Some(source) = source()? else {
        return Ok(None);
    };
    let Some(prepared) = storage::pending(root, profile, source)? else {
        return Ok(None);
    };
    if !prepared.automatic() {
        return Ok(None);
    }
    prepared_plan(prepared).map(Some)
}

pub(super) struct Authority {
    prepared: Prepared,
}

impl Authority {
    pub(super) fn authorize(&self, plan: &store::Plan) -> io::Result<storage::ApplyGuard> {
        if plan.action != Action::Offer
            || plan.root != self.prepared.context.root
            || plan.profile != self.prepared.context.profile
            || plan.package.verified != self.prepared.record.release
        {
            return Err(bad("Сохранённое разрешение относится к другому плану."));
        }
        storage::authorize(&self.prepared)
    }
}
