use super::{Signal, Stage};
use crate::{
    catalog_material, catalog_project,
    catalog_queue::Job,
    catalog_virtual_fetch,
    library::{Id, Library},
};
use pianino_neon::catalog::SourceId;
use std::{
    path::Path,
    sync::{Arc, atomic::Ordering},
};

#[path = "snapshot.rs"]
mod snapshot;
#[path = "test_gate.rs"]
mod test_gate;
pub(super) use snapshot::{validate as validate_snapshot, validate_with_cancel};

#[cfg(test)]
#[path = "prepared_test_support.rs"]
pub(super) mod test_support;
#[cfg(test)]
#[path = "execution_tests.rs"]
mod tests;

/// Queue identities are already canonical. Do not normalize a different URL
/// into an existing job's identity when dispatching or recovering its result.
pub(super) fn provider(url: &str) -> Result<SourceId, String> {
    [SourceId::OnlineSequencer, SourceId::VirtualPiano]
        .into_iter()
        .find(|source| source.page_url(url).is_ok_and(|page| page == url))
        .ok_or_else(|| "Неизвестный или неканонический источник проекта очереди.".into())
}

pub(super) fn prepare(job: &Job, signal: &Signal, ci: bool) -> Result<Arc<[u8]>, String> {
    let provider = provider(&job.url)?;
    test_gate::wait(job, &signal.cancel, ci)?;
    let prepared = match provider {
        SourceId::OnlineSequencer => {
            let material = catalog_material::fetch(&job.url, &signal.cancel, ci)
                .map_err(|error| error.label().to_owned())?;
            signal
                .stage
                .store(Stage::Decoding as usize, Ordering::Release);
            let sequence = pianino_neon::catalog_sequence::decode(material.bytes, &signal.cancel)
                .map_err(|error| error.to_string())?;
            signal
                .stage
                .store(Stage::Preparing as usize, Ordering::Release);
            catalog_project::prepare(&sequence, &job.url, &signal.cancel)?
        }
        SourceId::VirtualPiano => {
            let material = catalog_virtual_fetch::fetch(&job.url, &signal.cancel, ci)?;
            signal
                .stage
                .store(Stage::Preparing as usize, Ordering::Release);
            catalog_project::prepare_virtual_piano(&material, &signal.cancel)?
        }
        _ => return Err("Неизвестный источник проекта очереди.".into()),
    };
    if prepared.snapshot.len() > super::intent::MAX_SNAPSHOT {
        return Err("Подготовленный проект превышает допустимый размер.".into());
    }
    Ok(prepared.snapshot.into())
}

pub(super) fn native_destination(id: &str) -> bool {
    id == "neon:all"
        || id.strip_prefix("neon:").is_some_and(|value| {
            !value.is_empty()
                && !value.starts_with('0')
                && value.bytes().all(|b| b.is_ascii_digit())
                && value.parse::<Id>().is_ok_and(|id| id > 0)
        })
}

pub(super) fn resolve(job: &Job, music: &Path) -> Result<Option<Id>, String> {
    crate::catalog_destination::resolve(job.collection_id.as_deref().unwrap_or(""), music)
}

pub(super) fn destination_exists(library: &Library, set: Option<Id>) -> Result<(), String> {
    if set.is_some_and(|id| !library.sets().iter().any(|set| set.id == id)) {
        return Err(
            "Захваченная подборка удалена. Задание не перенаправлено в другую подборку.".into(),
        );
    }
    library.verify_current()
}
