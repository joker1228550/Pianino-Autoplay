//! Resolve a captured queue destination without following titles or writing.
//! Sealed migration provenance describes the initial IDs. Older writers could
//! reuse a deleted last set ID, so changed legacy indices need an explicit new
//! native assignment. This never rejects the library itself or undoes edits.
#[path = "catalog_destination/files.rs"]
mod files;
#[path = "catalog_destination/manifest.rs"]
mod manifest;
#[path = "catalog_destination/mapping.rs"]
mod mapping;
#[cfg(test)]
#[path = "catalog_destination/tests.rs"]
mod tests;

use crate::library::{Id, migration::Snapshot};
use files::ReadSet;
use mapping::Mapping;
use pianino_midi::project_file::sha256;
use std::path::Path;

const INVALID: &str = "Неизвестный адресат очереди. Создайте новое задание с выбранной подборкой.";
const DELETED: &str = "Подборка назначения удалена. Создайте новое задание с другой подборкой.";
const NO_MAP: &str = "Для прежней подборки нет подтверждённой карты переноса в этой папке. Создайте новое задание с выбранной подборкой.";
const UNMAPPED: &str = "Прежняя подборка отсутствует в проверенной карте переноса. Создайте новое задание с выбранной подборкой.";
const BAD_PROVENANCE: &str =
    "Карта переноса или её подтверждение повреждены либо изменились. Адресат очереди не выбран.";
const BAD_LIBRARY: &str = "Библиотека назначения недоступна или изменилась. Откройте её заново.";
const CHANGED: &str = "Данные адресата изменились во время проверки. Повторите действие.";
const UNCONFIRMED: &str =
    "Назначение прежней очереди не подтверждено; выберите подборку для нового задания.";

#[derive(Debug, PartialEq, Eq)]
enum Target<'a> {
    All,
    Native(Id),
    Legacy(&'a str),
}

fn target(id: &str) -> Result<Target<'_>, &'static str> {
    if matches!(id, "" | "neon:all") {
        return Ok(Target::All);
    }
    if let Some(value) = id.strip_prefix("neon:") {
        let id: Id = value.parse().map_err(|_| INVALID)?;
        return if id != 0 && id.to_string() == value {
            Ok(Target::Native(id))
        } else {
            Err(INVALID)
        };
    }
    if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(Target::Legacy(id))
    } else {
        Err(INVALID)
    }
}

fn named(path: &Path, name: &str) -> bool {
    path.file_name().is_some_and(|value| value == name)
}

fn initial_manifest(root: &Path, files: &mut ReadSet) -> Result<Vec<u8>, String> {
    // A working LocalAppData profile has one fixed receipt location. Do not
    // search siblings, accept paths from receipts or use an adjacent manifest
    // to bypass a missing/changed working-copy receipt.
    if named(root, "NeonPreview") && root.parent().is_some_and(|p| named(p, "PianinoStudio")) {
        let wrapper = root.parent().ok_or(NO_MAP)?;
        let local = wrapper.parent().ok_or(NO_MAP)?;
        files.directory(wrapper).map_err(|_| BAD_PROVENANCE)?;
        files.directory(local).map_err(|_| BAD_PROVENANCE)?;
        let first = files
            .optional(&local.join("first-start.manifest"), 4096)
            .map_err(|_| BAD_PROVENANCE)?;
        let recovery = files
            .optional(&local.join("applied-recovery.manifest"), 16 * 1024)
            .map_err(|_| BAD_PROVENANCE)?;
        let expected = match (first, recovery) {
            (Some(bytes), None) => manifest::first_start(&bytes),
            (None, Some(bytes)) => manifest::recovery(&bytes),
            (None, None) => return Err(NO_MAP.into()),
            (Some(_), Some(_)) => return Err(BAD_PROVENANCE.into()),
        }
        .map_err(|_| BAD_PROVENANCE)?;
        let initial = files
            .read(&local.join("initial-native.manifest"), 4096)
            .map_err(|_| BAD_PROVENANCE)?;
        if sha256(&initial) != expected {
            return Err(BAD_PROVENANCE.into());
        }
        Ok(initial)
    } else {
        files
            .optional(&root.join("native.manifest"), 4096)
            .map_err(|_| BAD_PROVENANCE)?
            .ok_or_else(|| NO_MAP.into())
    }
}

fn legacy(id: &str, music: &Path, files: &mut ReadSet) -> Result<(Id, manifest::Native), String> {
    if !named(music, "Music") {
        return Err(NO_MAP.into());
    }
    let root = music.parent().ok_or(NO_MAP)?;
    files.directory(root).map_err(|_| BAD_PROVENANCE)?;
    let bytes = initial_manifest(root, files)?;
    if bytes.starts_with(b"PIANINO-NATIVE-LIBRARY-1\n") {
        return Err(NO_MAP.into());
    }
    let seal = manifest::native(&bytes).map_err(|_| BAD_PROVENANCE)?;
    let bytes = files
        .optional(&root.join(mapping::NAME), mapping::LIMIT)
        .map_err(|_| BAD_PROVENANCE)?
        .ok_or(NO_MAP)?;
    if sha256(&bytes) != seal.map {
        return Err(BAD_PROVENANCE.into());
    }
    let map = Mapping::parse(&bytes).map_err(|_| BAD_PROVENANCE)?;
    if map.source != seal.source
        || map.songs.len() != seal.tracks
        || map.groups.len() != seal.collections
        || map.deferred.len() != seal.deferred
    {
        return Err(BAD_PROVENANCE.into());
    }
    let id = map
        .groups
        .iter()
        .find(|row| row.legacy.eq_ignore_ascii_case(id))
        .map(|row| row.native)
        .ok_or(UNMAPPED)?;
    Ok((id, seal))
}

fn initial_index(index: &[u8], seal: &manifest::Native) -> bool {
    use crate::queue::{Queue, Repeat};
    let mut base = b"pianino-revision-files-v1\0".to_vec();
    base.extend_from_slice(&("music.pnlib".len() as u64).to_le_bytes());
    base.extend_from_slice(b"music.pnlib");
    base.extend_from_slice(&(index.len() as u64).to_le_bytes());
    base.extend_from_slice(&sha256(index));
    let fingerprint = |queue: Option<&[u8]>| {
        let mut bytes = base.clone();
        if let Some(queue) = queue {
            bytes.extend_from_slice(&("queue.pnq".len() as u64).to_le_bytes());
            bytes.extend_from_slice(b"queue.pnq");
            bytes.extend_from_slice(&(queue.len() as u64).to_le_bytes());
            bytes.extend_from_slice(&sha256(queue));
        }
        sha256(&bytes)
    };
    if fingerprint(None) == seal.index {
        return true;
    }
    // The sealed CLI puts at most these six *empty* preference queues beside
    // the initial index. Enumerating their existing codec proves the captured
    // index bytes without depending on today's mutable playback queue.
    seal.preferences
        && [Repeat::Off, Repeat::One, Repeat::All]
            .into_iter()
            .any(|repeat| {
                [false, true].into_iter().any(|shuffle| {
                    Queue::migration_preferences(repeat, shuffle)
                        .is_ok_and(|queue| fingerprint(Some(&queue)) == seal.index)
                })
            })
}

/// Resolves only identity. The coordinator retains the raw ID and resolves it
/// again before publication, requiring the same native ID. Library's own CAS
/// and set checks still protect the subsequent save. No index is created here.
pub(crate) fn resolve(id: &str, library_directory: &Path) -> Result<Option<Id>, String> {
    let selected = target(id)?;
    if selected == Target::All {
        return Ok(None);
    }
    let mut files = ReadSet::default();
    files
        .directory(library_directory)
        .map_err(|_| BAD_LIBRARY)?;
    let (id, seal) = match selected {
        Target::Native(id) => (id, None),
        Target::Legacy(id) => {
            let (id, seal) = legacy(id, library_directory, &mut files)?;
            (id, Some(seal))
        }
        Target::All => unreachable!("handled without filesystem access"),
    };
    let index = files
        .optional(&library_directory.join("music.pnlib"), 32 * 1024 * 1024)
        .map_err(|_| BAD_LIBRARY)?
        .ok_or(DELETED)?;
    let current = Snapshot::decode(library_directory, &index).map_err(|_| BAD_LIBRARY)?;
    if !current.sets().iter().any(|set| set.id == id) {
        return Err(DELETED.into());
    }
    if seal
        .as_ref()
        .is_some_and(|seal| !initial_index(&index, seal))
    {
        return Err(UNCONFIRMED.into());
    }
    files.verify().map_err(|_| CHANGED)?;
    Ok(Some(id))
}
