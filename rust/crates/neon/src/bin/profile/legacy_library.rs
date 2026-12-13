//! Read a closed legacy library, build a portable candidate using the
//! existing checked manifest and ZIP codecs, never activate or follow Source.
use super::{Budget, Plan, hex, probe};
use crate::{
    Roots, State, profile_image, profile_manifest as manifest, profile_zip as zip, state,
};
use manifest::{Manifest, disk};
use pianino_midi::{Project, project_file::sha256};
use std::{collections::{BTreeMap, HashSet}, path::Path};

type Read<T> = Result<T, &'static str>;
type Files = BTreeMap<String, Vec<u8>>;

fn required(path: &Path, budget: &mut Budget) -> Read<Vec<u8>> {
    budget.read(&probe(path.to_owned(), "legacy-library-attachment"))
}

// Stable keys in SongTitleResolver.Identity. No URL is opened. The numeric
// Online Sequencer identity is canonical; other web metadata needs review.
fn identity(row: &disk::DiskTrack) -> Read<String> {
    let source = row.source.to_ascii_lowercase();
    for prefix in ["https://onlinesequencer.net/", "https://www.onlinesequencer.net/"] {
        if let Some(rest) = source.strip_prefix(prefix) {
            let id = rest.split(['/', '?', '#']).next().unwrap_or_default();
            if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
                return Ok(format!("url:https://onlinesequencer.net/{id}"));
            }
            return Err("Веб-сведения требуют отдельной сверки.");
        }
    }
    if source.starts_with("https://virtualpiano.net")
        || source.starts_with("https://www.virtualpiano.net")
        || source.starts_with("https://onlinesequencer.net")
        || source.starts_with("https://www.onlinesequencer.net")
    {
        return Err("Веб-сведения требуют отдельной сверки.");
    }
    Ok(row.track.original_hash().map_or_else(
        || format!("entry:{}", row.track.id),
        |hash| format!("content:sha256:{}", hex(&hash)),
    ))
}

fn cover_name(name: &str, key: &str) -> Read<String> {
    let prefix = format!("user-{key}-");
    let short = name
        .strip_prefix(&prefix)
        .and_then(|s| s.strip_suffix(".image"))
        .filter(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("Недопустимое имя пользовательской обложки.")?;
    Ok(short.to_ascii_lowercase())
}

fn appearance(
    roots: &Roots,
    row: &mut disk::DiskTrack,
    files: &mut Files,
    budget: &mut Budget,
) -> Read<()> {
    let identity = identity(row)?;
    let key = hex(&sha256(identity.as_bytes()));
    let root = roots.settings.join("workspace/metadata");
    let path = root.join(format!("{key}.json"));
    if state(&path) == State::Missing {
        if row.expects_cover() || state(&path.with_extension("json.bak")) != State::Missing {
            return Err("Сведения или обложка отсутствуют; резервная копия не выбирается автоматически.");
        }
        return Ok(());
    }
    let metadata = required(&path, budget)?;
    let value = disk::appearance(&metadata, &identity)?;
    let cover = if value.hidden {
        None
    } else if !value.user_cover.is_empty() {
        let short = cover_name(&value.user_cover, &key)?;
        let data = required(&root.join("covers").join(&value.user_cover), budget)?;
        let digest = sha256(&data);
        if data.len() > 2 * 1024 * 1024
            || !profile_image::valid(&data)
            || !hex(&digest).starts_with(&short)
        {
            return Err("Пользовательская обложка не прошла проверку.");
        }
        files.insert(format!("covers/{}.image", row.track.id), data);
        Some(digest)
    } else if !value.auto_cover.is_empty() || row.expects_cover() {
        return Err("Автоматическая обложка: требуется проверка отдельного CacheScope.");
    } else {
        None
    };
    row.apply_appearance(value, cover);
    Ok(())
}

fn track(
    roots: &Roots,
    row: &mut disk::DiskTrack,
    files: &mut Files,
    budget: &mut Budget,
    seen: &mut HashSet<[u8; 32]>,
) -> Read<()> {
    let filename = format!("{}.autoplay", row.track.id);
    let data = required(&roots.playlist.join(&filename), budget)?;
    let project = Project::open(&data).map_err(|_| "Документ библиотеки повреждён.")?;
    if project.sheet().is_none() || project.bytes() != data || project.song().notes.is_empty() {
        return Err("Документ библиотеки не является исходной партией.");
    }
    let digest = sha256(&data);
    if !seen.insert(digest) {
        return Err("Разные ID имеют одинаковые байты; необходимо отдельное решение о слиянии.");
    }
    row.track.digest = digest;
    row.track.notes = project.song().notes.len();
    row.track.duration_ms = project.song().duration_us as f64 / 1000.;
    if let Some(hash) = row.track.original_hash() {
        let reference = project.sheet().and_then(|s| s.workspace.as_ref())
            .map(|w| w.original_midi_sha256.as_str());
        let key = format!("originals/{}.mid", hex(&hash));
        if reference.is_none_or(|s| !s.eq_ignore_ascii_case(&hex(&hash))) {
            return Err("Оригинал MIDI не соответствует документу библиотеки.");
        }
        if !files.contains_key(&key) {
            let data = required(
                &roots.settings.join("workspace/original-midi").join(format!("{}.mid", hex(&hash))),
                budget,
            )?;
            if sha256(&data) != hash || pianino_midi::parse(&data).is_err() {
                return Err("Оригинал MIDI не прошёл проверку.");
            }
            files.insert(key, data);
        }
        row.track.original = Some(hash);
    }
    files.insert(format!("songs/{filename}"), data);
    appearance(roots, row, files, budget)
}

// Native library limits are intentionally checked before offering a ZIP.
// The importer deduplicates tags/group titles; never silently collapse them.
fn compatible(m: &Manifest) -> Read<()> {
    let mut names = HashSet::new();
    for group in &m.groups {
        if group.name != group.name.trim() || group.name.chars().count() > 64
            || !names.insert(group.name.to_lowercase()) {
            return Err("Название подборки требует согласования.");
        }
    }
    for track in &m.tracks {
        let mut tags = HashSet::new();
        if track.tags.len() > 16 || track.tags.iter().any(|tag| {
            tag != tag.trim() || tag.contains(',') || tag.chars().count() > 32
                || !tags.insert(tag.to_lowercase())
        }) {
            return Err("Теги превышают возможности текущего индекса Rust.");
        }
    }
    Ok(())
}

fn archive(
    roots: &Roots,
    index: &[u8],
    workspace: Option<&[u8]>,
    budget: &mut Budget,
) -> Read<(Vec<u8>, usize, usize, usize, usize, usize)> {
    let mut index = disk::index(index)?;
    let groups = workspace.map(disk::groups).transpose()?.unwrap_or_default();
    let mut files = Files::new();
    let mut seen = HashSet::new();
    for row in &mut index.tracks {
        track(roots, row, &mut files, budget, &mut seen)?;
    }
    let m = Manifest {
        tracks: index.tracks.into_iter().map(|row| row.track).collect(),
        groups,
    };
    compatible(&m)?;
    let tracks = m.tracks.len();
    let sets = m.groups.len();
    let covers = m.tracks.iter().filter(|t| t.cover.is_some()).count();
    let originals = files.keys().filter(|s| s.starts_with("originals/")).count();
    let data = manifest::encode(&m).map_err(|_| "Индекс или связи подборок не поддерживаются.")?;
    // Reuse the proven portable reader and deterministic writer.
    let parsed = manifest::parse(&data).map_err(|_| "Не удалось перечитать описание библиотеки.")?;
    if manifest::encode(&parsed).ok().as_ref() != Some(&data) {
        return Err("Описание библиотеки изменилось после перечитывания.");
    }
    files.insert("library.json".into(), data);
    let bytes = zip::write(&files).map_err(|_| "Не удалось собрать ZIP библиотеки.")?;
    if zip::read(&bytes).ok().as_ref() != Some(&files) {
        return Err("ZIP библиотеки не прошёл повторное чтение.");
    }
    Ok((bytes, tracks, sets, covers, originals, index.trash))
}

pub(super) fn prepare(
    roots: &Roots,
    index: Option<&[u8]>,
    workspace: Option<&[u8]>,
    plan: &mut Plan,
    budget: &mut Budget,
) {
    if (index.is_none() && state(&roots.playlist.join("library.json.bak")) != State::Missing)
        || (workspace.is_none() && state(&roots.playlist.join("workspace.json.bak")) != State::Missing)
    {
        plan.block("Библиотека: резервный индекс требует явного решения.".into());
        return;
    }
    let Some(index) = index else {
        if workspace.is_some() {
            plan.block("Библиотека: подборки без выбранного индекса.".into());
        }
        return;
    };
    match archive(roots, index, workspace, budget) {
        Ok((bytes, tracks, sets, covers, originals, trash)) => {
            plan.add(format!(
                "Библиотека ZIP: tracks={tracks}; collections={sets}; covers={covers}; originals={originals}; trash_deferred={trash}; bytes={}; SHA-256={}",
                bytes.len(), hex(&sha256(&bytes))
            ));
            if let Some(payload) = &mut plan.payload {
                payload.library = Some(bytes);
            }
        }
        Err(reason) => plan.block(format!("Библиотека: {reason}")),
    }
}
