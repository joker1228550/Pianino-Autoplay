//! Read-only duplicate check over the entire active library. Exact source
//! identity remains the responsibility of the index. Never delete or merge.
use crate::{
    bundle,
    library::{Library, Song},
    notes::writing::Input,
};
use pianino_midi::{
    Project, legacy, notation,
    project_file::{sha256, writing::MAX_BYTES},
};
use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering},
};
const CANCELLED: &str = "Сравнение отменено.";
type Hash = [u8; 32];
#[derive(Default, Debug)]
pub struct Report {
    pub checked: usize,
    pub groups: usize,
    pub members: usize,
    pub skipped: usize,
    pub rows: Vec<String>,
}

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.into());
    }
    Ok(())
}

// Native MIDI and studio projects have no legacy burst/profile settings.
// Keep their comparison domain separate from .autoplay. Group only the
// keyboard notes, irrespective of track names, order, channels or ID.
fn native(project: &Project, cancel: &AtomicBool) -> Result<Hash, String> {
    let song = project.song();
    if song.notes.is_empty() {
        return Err("Нет нот для сравнения.".into());
    }
    let mut notes = Vec::with_capacity(song.notes.len());
    for n in &song.notes {
        check(cancel)?;
        notes.push((n.start_us, n.pitch, n.end_us, n.velocity));
    }
    notes.sort_unstable();
    let mut data = Vec::with_capacity(16 + notes.len() * 18);
    data.extend(b"PNKEYS01");
    data.extend(song.duration_us.to_le_bytes());
    for (start, pitch, end, velocity) in notes {
        check(cancel)?;
        data.extend(start.to_le_bytes());
        data.push(pitch);
        data.extend(end.to_le_bytes());
        data.push(velocity);
    }
    Ok(sha256(&data))
}

fn fingerprint(song: &Song, cancel: &AtomicBool) -> Result<(bool, Hash), String> {
    let bytes = bundle::read(&song.path, MAX_BYTES)?;
    check(cancel)?;
    if sha256(&bytes) != song.digest {
        return Err("Файл изменён. Сначала обновите запись.".into());
    }
    // Files from the Full distribution may carry .txt file extensions.
    if !bytes.starts_with(b"MThd") && !bytes.starts_with(b"PNPROJ") {
        if song
            .path
            .extension()
            .is_some_and(|v| v.eq_ignore_ascii_case("txt"))
            && let Some(text) = notation::plain_text(&bytes)?
        {
            let p = notation::compile(&text).map_err(|e| e.message)?;
            return Ok((false, native(&p, cancel)?));
        }
        return Ok((true, legacy::keyboard_fingerprint(&bytes)?));
    }
    let key = match Input::read(&song.path, &bytes)? {
        Input::Score(b) => native(&b.project, cancel)?,
        Input::Draft(d) => native(&d.compile().map_err(|e| e.message)?, cancel)?,
    };
    Ok((false, key))
}
pub fn compare(lib: &Library, cancel: &AtomicBool) -> Result<Report, String> {
    check(cancel)?;
    let mut report = Report::default();
    let mut buckets = HashMap::new();
    let mut groups: Vec<Vec<&Song>> = vec![];
    let mut errors = vec![];
    for song in lib.songs() {
        check(cancel)?;
        let result = fingerprint(song, cancel);
        check(cancel)?;
        match result {
            Ok(key) => {
                report.checked += 1;
                let i = *buckets.entry(key).or_insert_with(|| {
                    groups.push(vec![]);
                    groups.len() - 1
                });
                groups[i].push(song);
            }
            Err(e) => errors.push(format!("№{}   ·   {}   —   {}", song.id, song.title, e)),
        }
    }
    // Preserve deterministic encounter order. IDs disambiguate equal titles.
    for group in groups.into_iter().filter(|g| g.len() > 1) {
        report.groups += 1;
        report.members += group.len();
        for s in group {
            check(cancel)?;
            let kind = s.path.extension().unwrap_or_default().to_string_lossy();
            report.rows.push(format!(
                "Группа {}     ·     №{}     {}     ·     {}",
                report.groups, s.id, s.title, kind
            ));
        }
    }
    report.skipped = errors.len();
    if report.groups == 0 {
        report.rows.push(
            if report.checked == 0 {
                "Нет доступных партий для сравнения."
            } else {
                "Среди проверенных партий совпадений нет."
            }
            .into(),
        );
    }
    if !errors.is_empty() {
        report.rows.push("Не удалось сравнить".into());
        report.rows.extend(errors);
    }
    Ok(report)
}
#[cfg(test)]
mod tests {
    use super::*;
    use pianino_midi::project_file::writing::{Draft, encode_loose};
    use std::{fs, path::PathBuf};
    const SCORE: &str = include_str!("../../../fixtures/t08-tail.autoplay");
    static GO: AtomicBool = AtomicBool::new(false);
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "pn-audit-{}-{:x}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            Self::reserve(dir)
        }
        fn reserve(base: PathBuf) -> Self {
            // Parallel Windows tests can observe exactly the same system time.
            // Only a successful create_dir grants ownership for Drop.
            for n in 0..64 {
                let path = base.with_extension(n.to_string());
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("cannot create {path:?}: {e}"),
                }
            }
            panic!("no free test directory for {base:?}")
        }
        fn with(&self, files: &[(&str, &[u8])]) -> Library {
            let mut lib = Library::open(self.0.join("index")).unwrap();
            lib.add(
                files
                    .iter()
                    .map(|(name, b)| {
                        let file = self.0.join(name);
                        fs::write(&file, b).unwrap();
                        (file, sha256(b))
                    })
                    .collect(),
            )
            .unwrap();
            lib
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn simultaneous_audits_never_share_or_delete_a_preexisting_directory() {
        let root = Temp::new();
        let base = root.0.join("same-clock-tick");
        let occupied = base.with_extension("0");
        fs::create_dir(&occupied).unwrap();
        let sentinel = occupied.join("keep");
        fs::write(&sentinel, b"prior").unwrap();
        let a = Temp::reserve(base.clone());
        let b = Temp::reserve(base);
        assert_ne!(a.0, b.0);
        drop(a);
        assert!(b.0.is_dir());
        drop(b);
        assert_eq!(fs::read(sentinel).unwrap(), b"prior");
    }
    #[test]
    fn legacy_equality_crosses_names_and_headers_but_preserves_tail_and_timing() {
        let temp = Temp::new();
        let same = format!("{SCORE}\r\n");
        let longer = SCORE.replace("7000", "7100");
        let timing = SCORE.replace("BurstGapMs\":15", "BurstGapMs\":17");
        let mut lib = temp.with(&[
            ("Один.autoplay", SCORE.as_bytes()),
            ("Копия.txt", same.as_bytes()),
            ("Длиннее.autoplay", longer.as_bytes()),
            ("Ритм.autoplay", timing.as_bytes()),
        ]);
        assert_eq!(lib.songs().len(), 4);
        let first = lib.songs()[0].id;
        lib.create_set("Соло", &[first]).unwrap();
        let index = lib.directory().join("music.pnlib");
        let before = fs::read(&index).unwrap();
        let r = compare(&lib, &GO).unwrap();
        assert_eq!((r.checked, r.groups, r.members, r.skipped), (4, 1, 2, 0));
        assert!(r.rows[0].contains("Один") && r.rows[1].contains("Копия"));
        assert_eq!(before, fs::read(index).unwrap());
        assert_eq!(lib.sets()[0].members.len(), 1);
    }
    #[test]
    fn duplicate_check_uses_the_saved_dialect_and_legacy_pause_rules() {
        use pianino_midi::{
            legacy::timing::{Pause, Rules},
            project_file::writing::Dialect,
        };
        let temp = Temp::new();
        let rules = Rules {
            normal_ms: 250,
            fast_ms: 125,
            hold_ms: 25,
            delays: vec![Pause {
                character: ';',
                milliseconds: 500,
                manual: true,
            }],
            mappings: vec![],
        };
        let mut draft = Draft {
            text: "q;w".into(),
            dialect: Dialect::LegacyTextV1(rules),
            anchor: 0,
            caret: 0,
            top: 0,
            resume: true,
        };
        let legacy = encode_loose(&draft).unwrap();
        let legacy_performance = draft.compile().unwrap();
        draft.dialect = Dialect::StudioV1;
        let studio = encode_loose(&draft).unwrap();
        let studio_performance = draft.compile().unwrap();
        assert_eq!(legacy_performance.song().notes.len(), 2);
        assert_eq!(studio_performance.song().notes.len(), 1);
        let lib = temp.with(&[
            ("Legacy.pianino", &legacy),
            ("Legacy.mid", legacy_performance.bytes()),
            ("Studio.pianino", &studio),
            ("Studio.mid", studio_performance.bytes()),
        ]);
        let report = compare(&lib, &GO).unwrap();
        assert_eq!(
            (
                report.checked,
                report.groups,
                report.members,
                report.skipped
            ),
            (4, 2, 4, 0)
        );
    }
    #[test]
    fn native_notation_and_project_agree_despite_spacing_but_velocity_and_rests_matter() {
        let temp = Temp::new();
        let draft = encode_loose(&Draft {
            dialect: pianino_midi::project_file::writing::Dialect::StudioV1,
            text: "q | w".into(),
            anchor: 1,
            caret: 0,
            top: 0,
            resume: true,
        })
        .unwrap();
        let midi = notation::compile("qw").unwrap();
        let lib = temp.with(&[
            ("G.mid", midi.bytes()),
            ("A.txt", b"qw"),
            ("B.txt", b"q w ; comment"),
            ("C.pianino", &draft),
            ("D.txt", b"q-w"),
            ("E.txt", b"q<250,200,90>w"),
            ("F.txt", b"[qw"),
        ]);
        let r = compare(&lib, &GO).unwrap();
        assert_eq!((r.checked, r.groups, r.members, r.skipped), (6, 1, 4, 1));
        assert!(r.rows.last().unwrap().contains('F'));
    }
    #[test]
    fn missing_replaced_and_unfinished_are_reported_and_cancellation_never_writes() {
        let temp = Temp::new();
        let lib = temp.with(&[
            ("A.txt", b"qw"),
            ("B.txt", b"q w"),
            ("C.txt", b"q | w"),
            ("D.txt", b"[q"),
        ]);
        fs::remove_file(temp.0.join("A.txt")).unwrap();
        fs::write(temp.0.join("C.txt"), b"qw").unwrap();
        let index = lib.directory().join("music.pnlib");
        let before = fs::read(&index).unwrap();
        let r = compare(&lib, &GO).unwrap();
        assert_eq!((r.checked, r.groups, r.members, r.skipped), (1, 0, 0, 3));
        assert!(r.rows.iter().any(|s| s.contains("изменён")));
        assert!(compare(&lib, &AtomicBool::new(true)).is_err());
        assert_eq!(before, fs::read(index).unwrap());
        assert_eq!(fs::read(temp.0.join("C.txt")).unwrap(), b"qw");
    }
}
