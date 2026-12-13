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
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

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
        if incoming.is_none() {
            plan.block("Нет структурированного входящего архива для отдельной ревизии.".into());
            return;
        }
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
    let names: HashSet<_> = local
        .active()
        .iter()
        .map(|song| song.title.to_lowercase())
        .collect();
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
            if names.contains(&track.title.to_lowercase()) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        library::Library,
        profile_manifest::{Group, Track},
    };
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "pn-conflicts-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn row(id: u8, digest: u8, title: &str) -> Track {
        Track {
            id: format!("{id:032x}"),
            digest: [digest; 32],
            title: title.into(),
            ext: "autoplay".into(),
            ..Track::default()
        }
    }

    #[test]
    fn classify_active_deleted_and_independent_same_name_without_opening_paths() {
        let f = Fixture::new();
        let music = f.0.join("Music");
        let mut lib = Library::open(music.clone()).unwrap();
        lib.add(vec![
            (f.0.join("NeverOpened/Один.mid"), [1; 32]),
            (f.0.join("NeverOpened/Два.mid"), [2; 32]),
            (f.0.join("NeverOpened/Три.mid"), [3; 32]),
        ])
        .unwrap();
        lib.favorite(&[2], true).unwrap();
        lib.create_set("Сцена", &[1, 2]).unwrap();
        lib.create_set("Пауза", &[]).unwrap();
        lib.remove(&[3]).unwrap();
        let file = music.join("music.pnlib");
        let bytes = fs::read(&file).unwrap();
        let local = Snapshot::decode(&music, &bytes).unwrap();
        let tracks = vec![
            row(1, 1, "Один"),
            row(2, 2, "Два"),
            row(3, 3, "Три"),
            row(4, 4, "Один"),
        ];
        let incoming = Manifest {
            groups: vec![
                Group {
                    id: "a".repeat(32),
                    name: "Сцена".into(),
                    members: vec![tracks[1].id.clone(), tracks[0].id.clone()],
                },
                Group {
                    id: "b".repeat(32),
                    name: "Пауза".into(),
                    members: vec![],
                },
                Group {
                    id: "c".repeat(32),
                    name: "Новая".into(),
                    members: vec![],
                },
            ],
            tracks,
        };
        let mut plan = Plan {
            lines: vec![],
            blocked: false,
            payload: None,
        };
        classify(&local, &incoming, &mut plan);
        let report = plan.lines.join("\n");
        assert!(report.contains("same=1; metadata_conflict=1; removed=1; new=1; same_title_new=1"));
        assert!(report.contains("подборок: same=1; conflict=1; new=1"));
        assert!(!report.contains("NeverOpened"));
        assert!(!f.0.join("NeverOpened").exists());
        assert_eq!(fs::read(&file).unwrap(), bytes);
        let mut corrupt = bytes;
        corrupt[10] ^= 1;
        assert!(Snapshot::decode(&music, &corrupt).is_err());
    }
}
