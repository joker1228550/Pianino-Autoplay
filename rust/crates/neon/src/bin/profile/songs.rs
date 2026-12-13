//! Inspect only the selected user playlist's first level. Do not follow
//! metadata references, browse other libraries, or import anything.
use super::{Budget, Plan, hex, probe};
use crate::{State, checked_path, state};
use pianino_midi::{Project, project_file::sha256};
use std::{collections::BTreeMap, fs, path::Path};

const ENTRY_LIMIT: usize = 20_000;
const SONG_LIMIT: usize = 10_000;

fn supported(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        ["autoplay", "mid", "midi"]
            .iter()
            .any(|ext| s.eq_ignore_ascii_case(ext))
    })
}

pub(super) fn scan(root: &Path, plan: &mut Plan, budget: &mut Budget) {
    match state(root) {
        State::Missing => {
            plan.add("Песни: выбранный каталог отсутствует.".into());
            return;
        }
        State::Directory => {}
        _ => {
            plan.block("Песни: каталог недоступен или перенаправлен.".into());
            return;
        }
    }
    let canonical = match fs::canonicalize(root) {
        Ok(path) => path,
        Err(_) => {
            plan.block("Песни: не удалось проверить корень.".into());
            return;
        }
    };
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(_) => {
            plan.block("Песни: не удалось перечислить каталог.".into());
            return;
        }
    };
    let mut paths = Vec::new();
    let mut ignored = 0usize;
    for (i, entry) in entries.enumerate() {
        if i >= ENTRY_LIMIT {
            plan.block("Песни: превышен предел записей каталога; список не построен.".into());
            return;
        }
        let Ok(entry) = entry else {
            plan.block("Песни: ошибка перечисления; список не построен.".into());
            return;
        };
        let path = entry.path();
        if supported(&path) {
            if paths.len() >= SONG_LIMIT {
                plan.block("Песни: превышен предел 10 000; список не построен.".into());
                return;
            }
            paths.push(path);
        } else {
            ignored += 1;
        }
    }
    paths.sort();
    if state(root) != State::Directory || fs::canonicalize(root).ok().as_ref() != Some(&canonical) {
        plan.block("Песни: корень изменился при перечислении.".into());
        return;
    }
    let mut seen = BTreeMap::new();
    let mut valid = 0usize;
    let mut duplicates = 0usize;
    let mut refused = 0usize;
    let mut notes = 0usize;
    for path in &paths {
        let name = path.file_name().unwrap_or_default();
        let entry = probe(path.clone(), "legacy-song");
        if checked_path(path).is_err() || !matches!(entry.state, State::File(_)) {
            refused += 1;
            plan.block(format!("Песня: {name:?}; недоступна или перенаправлена."));
            continue;
        }
        let bytes = match budget.read(&entry) {
            Ok(bytes) => bytes,
            Err(reason) => {
                refused += 1;
                plan.block(format!("Песня: {name:?}; {reason}"));
                continue;
            }
        };
        let digest = sha256(&bytes);
        let (kind, count) = match Project::open(&bytes) {
            Ok(project) if !project.song().notes.is_empty() => (
                if project.sheet().is_some() {
                    "Legacy"
                } else {
                    "MIDI"
                },
                project.song().notes.len(),
            ),
            _ => {
                refused += 1;
                plan.block(format!(
                    "Песня: {name:?}; SHA-256={}; документ не распознан.",
                    hex(&digest)
                ));
                continue;
            }
        };
        valid += 1;
        notes += count;
        let duplicate = if let Some(previous) = seen.get(&digest) {
            duplicates += 1;
            format!("DuplicateOf={previous:?}")
        } else {
            seen.insert(digest, name.to_owned());
            "Unique".into()
        };
        plan.add(format!(
            "Песня: {name:?}; {kind}; {} bytes; SHA-256={}; notes={count}; {duplicate}",
            bytes.len(),
            hex(&digest)
        ));
        if let Some(payload) = &mut plan.payload {
            payload.add_song(name.to_string_lossy().into_owned(), digest, kind, bytes);
        }
    }
    if state(root) != State::Directory || fs::canonicalize(root).ok().as_ref() != Some(&canonical) {
        plan.block("Песни: корень изменился при проверке.".into());
    }
    plan.add(format!(
        "Песни: candidates={}; valid={valid}; unique={}; duplicates={duplicates}; refused={refused}; notes={notes}; ignored={ignored}",
        paths.len(), seen.len()
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture(std::path::PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "pianino-song-plan-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            Self(root)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    fn empty_plan() -> Plan {
        Plan {
            lines: Vec::new(),
            blocked: false,
            payload: None,
        }
    }
    const MIDI: &[u8] =
        b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x40\x60\x80\x3c\0\0\xff\x2f\0";

    #[test]
    fn duplicates_and_damaged_document_are_reported_without_recursion_or_writes() {
        let f = Fixture::new();
        fs::write(f.0.join("01.mid"), MIDI).unwrap();
        fs::write(f.0.join("02.MIDI"), MIDI).unwrap();
        fs::write(f.0.join("03.autoplay"), b"damaged").unwrap();
        fs::create_dir(f.0.join("nested")).unwrap();
        fs::write(f.0.join("nested/04.mid"), MIDI).unwrap();
        fs::write(f.0.join("foreign.json"), b"PRIVATE_SENTINEL").unwrap();
        let mut plan = empty_plan();
        scan(&f.0, &mut plan, &mut Budget(128 * 1024 * 1024));
        let text = plan.lines.join("\n");
        assert!(plan.blocked);
        assert!(text.contains(
            "candidates=3; valid=2; unique=1; duplicates=1; refused=1; notes=2; ignored=2"
        ));
        assert!(text.contains("DuplicateOf=\"01.mid\""));
        assert!(!text.contains("04.mid") && !text.contains("PRIVATE_SENTINEL"));
        assert_eq!(fs::read(f.0.join("01.mid")).unwrap(), MIDI);
        assert_eq!(fs::read(f.0.join("03.autoplay")).unwrap(), b"damaged");
    }

    #[test]
    fn bounded_budget_refuses_to_read_extra_song() {
        let f = Fixture::new();
        fs::write(f.0.join("01.mid"), MIDI).unwrap();
        fs::write(f.0.join("02.mid"), MIDI).unwrap();
        let mut plan = empty_plan();
        scan(&f.0, &mut plan, &mut Budget(MIDI.len() as u64));
        assert!(plan.blocked);
        assert!(
            plan.lines
                .join("\n")
                .contains("candidates=2; valid=1; unique=1; duplicates=0; refused=1")
        );
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_song_is_not_read() {
        use std::os::unix::fs::symlink;
        let f = Fixture::new();
        let other = f.0.join("private");
        fs::write(&other, MIDI).unwrap();
        symlink(&other, f.0.join("alias.mid")).unwrap();
        let mut plan = empty_plan();
        scan(&f.0, &mut plan, &mut Budget(0));
        assert!(plan.blocked);
        assert!(
            plan.lines
                .join("\n")
                .contains("candidates=1; valid=0; unique=0; duplicates=0; refused=1")
        );
        assert_eq!(fs::read(other).unwrap(), MIDI);
    }
}
