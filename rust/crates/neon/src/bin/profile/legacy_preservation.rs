//! Carry the shared, byte-exact legacy archive through sealed revisions.
use super::{Budget, Plan, destination, hex, probe};
use crate::legacy_restore::archive::{BAD, Files, inspect_files, report};
pub(super) use crate::legacy_restore::archive::{
    LIMIT, NAME, Summary, recovery_files, validate, verify_active,
};
use crate::{
    Roots,
    profile_manifest::{Manifest, disk},
    profile_zip as zip,
};
use pianino_midi::project_file::sha256;
#[cfg(test)]
use std::collections::HashMap;
type Result<T> = std::result::Result<T, &'static str>;

pub(super) fn prepare(
    roots: &Roots,
    index: Option<&[u8]>,
    workspace: Option<&[u8]>,
    active: Option<&Manifest>,
    plan: &mut Plan,
    budget: &mut Budget,
) {
    let Some(index_bytes) = index else { return };
    let mut run = || -> Result<Option<(Vec<u8>, Summary)>> {
        let index = disk::index(index_bytes)?;
        // Keep byte-for-byte v2-v4 behavior for profiles without deletion
        // history. General queue conversion remains its own migration step.
        if index.removed.is_empty() {
            return Ok(None);
        }
        let directory = destination::Directory::acquire(&roots.playlist)?;
        let mut hashes = String::from("PIANINO-LEGACY-FILES-1\n");
        if !index.tracks.is_empty() {
            let active = active.ok_or("Активный индекс выбран, но его записи или вложения не прошли проверку. См. причины по записям в плане библиотеки.")?;
            if active.tracks.len() != index.tracks.len() {
                return Err(BAD);
            }
            for (source, captured) in index.tracks.iter().zip(&active.tracks) {
                if source.track.id != captured.id {
                    return Err(BAD);
                }
                hashes.push_str(&format!(
                    "active={};sha256={}\n",
                    captured.id,
                    hex(&captured.digest)
                ));
            }
        }
        let (_, report) = report(&index, workspace)?;
        let mut files = Files::from([
            ("library.json".into(), index_bytes.to_vec()),
            ("report.txt".into(), report),
        ]);
        if let Some(bytes) = workspace {
            files.insert("workspace.json".into(), bytes.to_vec());
        }
        for row in &index.removed {
            directory.check()?;
            let name = format!("{}.autoplay", row.track.id);
            let bytes = budget.read(&probe(roots.playlist.join(&name), "retained-trash-song"))?;
            if bytes.is_empty() {
                return Err("Сохранённая запись корзины пуста.");
            }
            hashes.push_str(&format!(
                "trash={};sha256={}\n",
                row.track.id,
                hex(&sha256(&bytes))
            ));
            files.insert(format!("trash/{name}"), bytes);
        }
        files.insert("files.sha256".into(), hashes.into_bytes());
        directory.check()?;
        let summary = inspect_files(&files)?;
        let bytes = zip::write_preservation(&files).map_err(|_| BAD)?;
        if validate(&bytes)? != summary {
            return Err(BAD);
        }
        Ok(Some((bytes, summary)))
    };
    match run() {
        Ok(Some((bytes, summary))) => {
            plan.add(format!(
                "Архив сохранения: active={}; trash={}; pending_queue={}; unavailable_queue={}; bytes={}; SHA-256={}. Корзина и очередь сохранены без активации; report.txt содержит состояние каждой ссылки.",
                summary.active, summary.trash, summary.queue, summary.unavailable, bytes.len(), hex(&sha256(&bytes))
            ));
            if let Some(payload) = &mut plan.payload {
                payload.preservation = Some(bytes);
            }
        }
        Ok(None) => {}
        Err(reason) => plan.block(format!("Сохранение корзины и очереди: {reason}")),
    }
}

#[cfg(test)]
#[path = "legacy_preservation_tests.rs"]
mod tests;
