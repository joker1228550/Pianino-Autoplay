//! Inert, byte-exact recovery data for legacy deletion history and playback
//! references. The archive is carried through sealed revisions and first-start
//! copies; it is never interpreted as a native queue or an active library.
use super::{Budget, Plan, destination, hex, probe};
use crate::{
    Roots,
    profile_manifest::{Manifest, disk},
    profile_zip as zip,
};
use pianino_midi::project_file::sha256;
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) const NAME: &str = "legacy-preservation.v1.zip";
pub(super) const LIMIT: u64 = 98 * 1024 * 1024;
const BAD: &str = "Архив сохранения корзины и очереди неполон или изменён.";
type Files = BTreeMap<String, Vec<u8>>;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Summary {
    pub active: usize,
    pub trash: usize,
    pub queue: usize,
    pub unavailable: usize,
}

fn report(index: &disk::DiskIndex, workspace: Option<&[u8]>) -> Result<(Summary, Vec<u8>)> {
    let links = workspace
        .map(disk::playback)
        .transpose()?
        .unwrap_or_default();
    if let Some(bytes) = workspace {
        disk::groups(bytes)?;
        disk::session(bytes)?;
    }
    let active: HashSet<_> = index.tracks.iter().map(|r| r.track.id.as_str()).collect();
    let trash: HashSet<_> = index.removed.iter().map(|r| r.track.id.as_str()).collect();
    let mut summary = Summary {
        active: active.len(),
        trash: trash.len(),
        queue: links.queue.len() + links.at_end.len(),
        unavailable: 0,
    };
    let mut report = format!(
        "PIANINO-LEGACY-PRESERVATION-1\nactive={}\ntrash={}\nqueue={}\nqueue_at_end={}\nskip_unavailable={}\naction=preserved-inactive\nautoplay=disabled\n",
        summary.active,
        summary.trash,
        links.queue.len(),
        links.at_end.len(),
        links.skip_unavailable
    );
    for (kind, ids) in [("queue", links.queue), ("queue_at_end", links.at_end)] {
        for (position, id) in ids.into_iter().enumerate() {
            let state = if active.contains(id.as_str()) {
                "active-deferred"
            } else if trash.contains(id.as_str()) {
                summary.unavailable += 1;
                "trash-unavailable"
            } else {
                summary.unavailable += 1;
                "missing-unavailable"
            };
            report.push_str(&format!("{kind}[{position}]={id};state={state}\n"));
        }
    }
    report.push_str("\nИсходные library.json и workspace.json сохранены дословно. Файлы удалённых записей находятся в trash/ с исходными ID и именами. Разные ID с одинаковыми байтами сохранены раздельно. Архив можно открыть обычным ZIP-архиватором; он не является импортом активной библиотеки. Корзина и ожидающая очередь не включены в music.pnlib/queue.pnq. Восстановление записей и продолжение очереди требуют отдельного явного действия. Метаданные могут содержать личные пути: архив предназначен только для владельца профиля.\n");
    Ok((summary, report.into_bytes()))
}

fn inspect_files(files: &Files) -> Result<Summary> {
    let index = disk::index(files.get("library.json").ok_or(BAD)?)?;
    if index.removed.is_empty() {
        return Err(BAD);
    }
    let workspace = files.get("workspace.json").map(Vec::as_slice);
    let hashes = observed_hashes(&index, files.get("files.sha256").ok_or(BAD)?)?;
    let (summary, expected) = report(&index, workspace)?;
    if files.get("report.txt") != Some(&expected)
        || files.len() != index.removed.len() + 3 + usize::from(workspace.is_some())
    {
        return Err(BAD);
    }
    for row in &index.removed {
        let name = format!("trash/{}.autoplay", row.track.id);
        let bytes = files.get(&name).ok_or(BAD)?;
        if bytes.is_empty() || hashes.get(&row.track.id) != Some(&sha256(bytes)) {
            return Err(BAD);
        }
    }
    Ok(summary)
}

// Legacy ContentHash may identify the original MIDI/sequence. It is preserved
// as provenance, never confused with the observed serialized file digest.
fn observed_hashes(index: &disk::DiskIndex, bytes: &[u8]) -> Result<HashMap<String, [u8; 32]>> {
    let text = std::str::from_utf8(bytes).map_err(|_| BAD)?;
    if !text.ends_with('\n') || text.contains('\r') {
        return Err(BAD);
    }
    let mut lines = text.lines();
    if lines.next() != Some("PIANINO-LEGACY-FILES-1") {
        return Err(BAD);
    }
    let mut result = HashMap::new();
    for (kind, rows) in [("active", &index.tracks), ("trash", &index.removed)] {
        for row in rows {
            let line = lines.next().ok_or(BAD)?;
            let prefix = format!("{kind}={};sha256=", row.track.id);
            let digest = super::revision_check::hash(line.strip_prefix(&prefix).ok_or(BAD)?)?;
            result.insert(row.track.id.clone(), digest);
        }
    }
    if lines.next().is_some() {
        return Err(BAD);
    }
    Ok(result)
}

pub(super) fn validate(bytes: &[u8]) -> Result<Summary> {
    if bytes.len() as u64 > LIMIT {
        return Err(BAD);
    }
    let files = zip::read_preservation(bytes).map_err(|_| BAD)?;
    inspect_files(&files)
}

pub(super) fn verify_active(bytes: &[u8], expected: &HashMap<String, [u8; 32]>) -> Result<()> {
    let files = zip::read_preservation(bytes).map_err(|_| BAD)?;
    let index = disk::index(files.get("library.json").ok_or(BAD)?)?;
    let hashes = observed_hashes(&index, files.get("files.sha256").ok_or(BAD)?)?;
    if index.tracks.len() != expected.len()
        || index
            .tracks
            .iter()
            .any(|row| expected.get(&row.track.id) != hashes.get(&row.track.id))
    {
        return Err(BAD);
    }
    Ok(())
}

/// Rebuild the exact GUID layout only from a sealed native source. No path in
/// legacy JSON is followed; a pending queue is data in the detached result.
pub(super) fn recovery_files(bytes: &[u8], mut active: BTreeMap<String, Vec<u8>>) -> Result<Files> {
    let mut files = zip::read_preservation(bytes).map_err(|_| BAD)?;
    inspect_files(&files)?;
    let index = disk::index(files.get("library.json").ok_or(BAD)?)?;
    let hashes = observed_hashes(&index, files.get("files.sha256").ok_or(BAD)?)?;
    if active.len() != index.tracks.len() {
        return Err(BAD);
    }
    let mut out = Files::new();
    for row in &index.tracks {
        let id = &row.track.id;
        let data = active.remove(id).ok_or(BAD)?;
        if hashes.get(id) != Some(&sha256(&data)) {
            return Err(BAD);
        }
        out.insert(format!("{id}.autoplay"), data);
    }
    for row in &index.removed {
        let name = format!("{}.autoplay", row.track.id);
        out.insert(
            name.clone(),
            files.remove(&format!("trash/{name}")).ok_or(BAD)?,
        );
    }
    out.insert(
        "library.json".into(),
        files.remove("library.json").ok_or(BAD)?,
    );
    if let Some(workspace) = files.remove("workspace.json") {
        out.insert("workspace.json".into(), workspace);
    }
    out.insert(
        "preservation-report.txt".into(),
        files.remove("report.txt").ok_or(BAD)?,
    );
    out.insert(
        "preservation-files.sha256".into(),
        files.remove("files.sha256").ok_or(BAD)?,
    );
    Ok(out)
}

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
            let active = active.ok_or("Нет проверенного активного индекса для сохранения.")?;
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
