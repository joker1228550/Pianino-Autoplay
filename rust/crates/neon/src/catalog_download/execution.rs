use super::{Signal, Stage};
use crate::{
    catalog_material, catalog_project,
    catalog_queue::Job,
    library::{Id, Library},
};
use pianino_midi::project_file;
use std::{
    path::Path,
    sync::{Arc, atomic::Ordering},
};

#[path = "test_gate.rs"]
mod test_gate;

pub(super) fn prepare(job: &Job, signal: &Signal, ci: bool) -> Result<Arc<[u8]>, String> {
    test_gate::wait(job, &signal.cancel, ci)?;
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
    let prepared = catalog_project::prepare(&sequence, &job.url, &signal.cancel)?;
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

pub(super) fn validate_snapshot(snapshot: &[u8], url: &str) -> Result<(), String> {
    if snapshot.len() > super::intent::MAX_SNAPSHOT {
        return Err("Подготовленный проект превышает допустимый размер.".into());
    }
    let (loaded, layers, active) = project_file::decode_layers(snapshot)?;
    let id = url
        .strip_prefix("https://onlinesequencer.net/")
        .ok_or("Неизвестный источник проекта очереди.")?;
    if loaded.name != format!("online-sequencer-{id}.autoplay")
        || active != 0
        || layers.iter().any(Option::is_some)
        || !loaded.project.edits().is_empty()
    {
        return Err("Проект очереди имеет неизвестные изменения или слои.".into());
    }
    let original = catalog_project::original(&loaded.project)?
        .ok_or("Подготовленный проект не содержит исходного .sequence.")?;
    if original.url != url {
        return Err("Исходник проекта принадлежит другому заданию.".into());
    }
    Ok(())
}

pub(super) fn destination_exists(library: &Library, set: Option<Id>) -> Result<(), String> {
    if set.is_some_and(|id| !library.sets().iter().any(|set| set.id == id)) {
        return Err(
            "Захваченная подборка удалена. Задание не перенаправлено в другую подборку.".into(),
        );
    }
    library.verify_current()
}
