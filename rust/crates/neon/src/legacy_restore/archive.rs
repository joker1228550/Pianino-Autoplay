//! Shared, bounded validation of the exact preserved legacy archive.
use crate::bundle::{manifest::disk, zip};
use pianino_midi::project_file::sha256;
use std::collections::{BTreeMap, HashMap, HashSet};

pub(crate) const NAME: &str = "legacy-preservation.v1.zip";
pub(crate) const LIMIT: u64 = 98 * 1024 * 1024;
pub(crate) const BAD: &str = "Архив сохранения корзины и очереди неполон или изменён.";
pub(crate) type Files = BTreeMap<String, Vec<u8>>;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Summary {
    pub active: usize,
    pub trash: usize,
    pub queue: usize,
    pub unavailable: usize,
}

pub(crate) struct Contents {
    pub index: disk::DiskIndex,
    pub links: disk::PlaybackLinks,
    pub hashes: HashMap<String, [u8; 32]>,
    pub files: Files,
    pub summary: Summary,
}

impl Contents {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        if bytes.len() as u64 > LIMIT {
            return Err(BAD);
        }
        let files = zip::read_preservation(bytes).map_err(|_| BAD)?;
        let summary = inspect_files(&files)?;
        let index = disk::index(files.get("library.json").ok_or(BAD)?)?;
        let hashes = observed_hashes(&index, files.get("files.sha256").ok_or(BAD)?)?;
        let links = files
            .get("workspace.json")
            .map(|b| disk::playback(b))
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            index,
            links,
            hashes,
            files,
            summary,
        })
    }

    pub fn verify_active(&self, expected: &HashMap<String, [u8; 32]>) -> Result<()> {
        if self.index.tracks.len() != expected.len()
            || self
                .index
                .tracks
                .iter()
                .any(|row| expected.get(&row.track.id) != self.hashes.get(&row.track.id))
        {
            return Err(BAD);
        }
        Ok(())
    }
}

pub(crate) fn report(
    index: &disk::DiskIndex,
    workspace: Option<&[u8]>,
) -> Result<(Summary, Vec<u8>)> {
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

pub(crate) fn inspect_files(files: &Files) -> Result<Summary> {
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
pub(crate) fn observed_hashes(
    index: &disk::DiskIndex,
    bytes: &[u8],
) -> Result<HashMap<String, [u8; 32]>> {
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
            let digest = crate::catalog_destination::mapping::digest(
                line.strip_prefix(&prefix).ok_or(BAD)?,
            )?;
            result.insert(row.track.id.clone(), digest);
        }
    }
    if lines.next().is_some() {
        return Err(BAD);
    }
    Ok(result)
}

pub(crate) fn validate(bytes: &[u8]) -> Result<Summary> {
    if bytes.len() as u64 > LIMIT {
        return Err(BAD);
    }
    let files = zip::read_preservation(bytes).map_err(|_| BAD)?;
    inspect_files(&files)
}

pub(crate) fn verify_active(bytes: &[u8], expected: &HashMap<String, [u8; 32]>) -> Result<()> {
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
pub(crate) fn recovery_files(bytes: &[u8], mut active: BTreeMap<String, Vec<u8>>) -> Result<Files> {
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
