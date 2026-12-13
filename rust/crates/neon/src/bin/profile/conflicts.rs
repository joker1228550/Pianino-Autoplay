//! Review conflicts using only a stable snapshot of the active native index.
//! No path recorded in that index is followed. A matching digest describes
//! the index record, not a verified copy of the active song.
use super::{Budget, Plan, hex, probe};
use crate::{
    Roots, State,
    library::{Incoming, migration::Snapshot},
    profile_manifest::Manifest,
    state, verify,
};
use pianino_midi::project_file::sha256;
use std::{collections::HashMap, path::Path};

const MAX_INDEX: u64 = 32 * 1024 * 1024;

pub(super) fn review(
    roots: &Roots,
    target: &Path,
    incoming: Option<&Manifest>,
    plan: &mut Plan,
    budget: &mut Budget,
) {
    let music = target.join("Music");
    let path = music.join("music.pnlib");
    // A cooperating writer or an interrupted publication must never be
    // mistaken for a stable empty library.
    if state(&music.join("music.pnlib.writing")) != State::Missing {
        plan.block("Индекс Rust: незавершённая запись; требуется проверка.".into());
        return;
    }
    let snapshot = probe(path, "rust-library-index");
    let size = match snapshot.state {
        State::Missing => {
            plan.add("Индекс Rust: отсутствует.".into());
            if roots.keep_active_library {
                plan.block("Нет существующей библиотеки для выбранного режима.".into());
            }
            return;
        }
        State::File(n) if n <= MAX_INDEX && n <= budget.0 => n,
        _ => {
            plan.block("Индекс Rust: недоступен или превышен бюджет.".into());
            return;
        }
    };
    budget.0 -= size;
    let bytes = match verify::read_stable_limited(&snapshot, MAX_INDEX) {
        Ok(bytes) => bytes,
        Err(reason) => {
            plan.block(format!("Индекс Rust: {reason}"));
            return;
        }
    };
    let hash = sha256(&bytes);
    let local = match Snapshot::decode(&music, &bytes) {
        Ok(value) => value,
        Err(reason) => {
            plan.block(format!("Индекс Rust: {reason}"));
            return;
        }
    };
    plan.add(format!("Индекс Rust: bytes={size}; SHA-256={}", hex(&hash)));
    plan.add(format!(
        "Текущий индекс: active={}; removed={}; collections={}",
        local.active().len(),
        local.removed().len(),
        local.sets().len()
    ));
    if let Some(incoming) = incoming {
        classify(&local, incoming, plan);
    } else {
        plan.add("Структурированная входящая библиотека отсутствует.".into());
    }
    if state(&music.join("music.pnlib.writing")) != State::Missing {
        plan.block("Индекс Rust изменяется; повторите план.".into());
        return;
    }
    if roots.keep_active_library {
        plan.add("Решение: сохранить активный индекс; только отдельный архив, без слияния.".into());
        if let Some(payload) = &mut plan.payload {
            payload.preserved_index = Some(hash);
        }
    } else {
        plan.block("Индекс Rust: выберите отдельный архив (--keep-active-library) или отдельное согласование слияния.".into());
    }
}

fn classify(local: &Snapshot, incoming: &Manifest, plan: &mut Plan) {
    let live: HashMap<_, _> = local.active().iter().map(|s| (s.digest, s)).collect();
    let removed: HashMap<_, _> = local.removed().iter().map(|s| (s.digest, s)).collect();
    let mut names: HashMap<String, usize> = HashMap::new();
    for song in local.active() {
        *names.entry(song.title.to_lowercase()).or_default() += 1;
    }
    let mut mapped = HashMap::new();
    let (mut same, mut changed, mut deleted, mut new, mut same_title) = (0, 0, 0, 0, 0);
    for track in &incoming.tracks {
        let row = Incoming {
            // No path is needed or opened to compare the metadata.
            path: Default::default(),
            digest: track.digest,
            title: track.title.clone(),
            favorite: track.favorite,
            checked: track.checked,
            tags: track.tags.clone(),
        };
        if let Some(song) = live.get(&track.digest) {
            mapped.insert(track.id.as_str(), song.id);
            if local.same_details(song, &row) {
                same += 1;
            } else {
                changed += 1;
                plan.add(format!(
                    "Конфликт записи: legacy_id={}; native_id={}; sha256={}; metadata=differs",
                    track.id,
                    song.id,
                    hex(&track.digest)
                ));
            }
        } else if let Some(song) = removed.get(&track.digest) {
            deleted += 1;
            plan.add(format!(
                "Удалённая запись: legacy_id={}; native_id={}; sha256={}",
                track.id,
                song.id,
                hex(&track.digest)
            ));
        } else {
            new += 1;
            if names.contains_key(&track.title.to_lowercase()) {
                same_title += 1;
                plan.add(format!(
                    "Совпадает название, но не байты: legacy_id={}; sha256={}",
                    track.id,
                    hex(&track.digest)
                ));
            }
        }
    }
    let sets: HashMap<_, _> = local
        .sets()
        .iter()
        .map(|set| (set.title.to_lowercase(), set))
        .collect();
    let (mut groups_equal, mut groups_changed, mut groups_new) = (0, 0, 0);
    for group in &incoming.groups {
        if let Some(set) = sets.get(&group.name.to_lowercase()) {
            let order: Option<Vec<_>> = group
                .members
                .iter()
                .map(|id| mapped.get(id.as_str()).copied())
                .collect();
            if group.name == set.title && order.as_ref() == Some(&local.ordered_members(set)) {
                groups_equal += 1;
            } else {
                groups_changed += 1;
                plan.add(format!(
                    "Конфликт подборки: legacy_id={}; native_id={}",
                    group.id, set.id
                ));
            }
        } else {
            groups_new += 1;
        }
    }
    plan.add(format!(
        "Сопоставление записей: same={same}; metadata_conflict={changed}; removed={deleted}; new={new}; same_title_new={same_title}"
    ));
    plan.add(format!(
        "Сопоставление подборок: same={groups_equal}; conflict={groups_changed}; new={groups_new}"
    ));
    plan.add("Проверены записи индекса, не доступность их файлов и не вложения.".into());
}
