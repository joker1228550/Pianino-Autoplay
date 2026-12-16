//! Inactive, byte-for-byte migration of PerformanceHistoryStore3187.
//! Snapshot is a JSON *string*. Verify its decoded UTF-8 bytes before
//! parsing either list. Never rebuild scores or combine different revisions.
use super::{
    State, checked_path,
    destination::{Directory, Files},
    probe, state, verify,
};
#[cfg(test)]
use crate::session::attempts::format::snapshot;
use crate::session::attempts::format::{self, LIMIT};
use std::{ffi::OsString, fs, path::Path};

const MAIN: &str = "neon-performance-results3187.json";
const BACKUP: &str = "neon-performance-results3187.json.bak";
const SOURCE: &str = "Нет исправной истории исполнения. Источник сохранён.";
const TARGET: &str = "Укажите новую папку вне исходного каталога.";
const WRITE: &str = "Не удалось записать проверенную историю исполнения.";

fn validate(bytes: &[u8]) -> Result<(usize, usize), &'static str> {
    let data = format::decode(bytes)?;
    Ok((data.recent.len(), data.records.len()))
}

struct Version {
    bytes: Vec<u8>,
    recent: usize,
    records: usize,
}

fn read(source: &Path, name: &str) -> Result<Option<Version>, &'static str> {
    let input = probe(source.join(name), "performance");
    match input.state {
        State::Missing => return Ok(None),
        State::File(size) if size > LIMIT => return Ok(None),
        State::File(_) => {}
        State::Blocked | State::Directory => return Err(SOURCE),
    }
    let bytes = verify::read_stable_limited(&input, LIMIT)?;
    let Ok((recent, records)) = validate(&bytes) else {
        return Ok(None);
    };
    Ok(Some(Version {
        bytes,
        recent,
        records,
    }))
}

// Only a failed create in our private two-file transaction reaches here.
// Unknown entries, changed bytes and a replaced directory prevent cleanup.
fn discard_partial(stage: &Path, output: Directory, files: &Files, wrote_main: bool) {
    if !output.owns(stage) || files.confirm(&output, false, false).is_err() {
        return;
    }
    if wrote_main && fs::remove_file(stage.join(MAIN)).is_err() {
        return;
    }
    drop(output);
    let _ = fs::remove_dir(stage);
}

pub(super) fn import(args: &[OsString]) -> Result<(), &'static str> {
    let [from, to] = args else {
        return Err("--import-performance <папка истории> <новая папка>");
    };
    let source = checked_path(Path::new(from))?;
    let target = checked_path(Path::new(to))?;
    let parent = target.parent().ok_or(TARGET)?;
    let origin = Directory::acquire(&source)?;
    let root = Directory::acquire(parent)?;
    let src = fs::canonicalize(&source).map_err(|_| SOURCE)?;
    let dst = fs::canonicalize(parent).map_err(|_| TARGET)?;
    if state(&target) != State::Missing || dst.starts_with(src) {
        return Err(TARGET);
    }

    let main = read(&source, MAIN)?;
    let backup = read(&source, BACKUP)?;
    let current = main.as_ref().or(backup.as_ref()).ok_or(SOURCE)?;
    let previous = backup.as_ref().unwrap_or(current);
    origin.check()?;
    root.check()?;
    let stage = parent.join(format!(".pianino-performance-{}", std::process::id()));
    if stage == target {
        return Err(TARGET);
    }
    fs::create_dir(&stage).map_err(|_| WRITE)?;
    let output = Directory::acquire(&stage)?;
    let mut files = Files::default();
    for (name, version) in [(MAIN, current), (BACKUP, previous)] {
        output.check()?;
        if crate::bundle::create(&stage.join(name), &version.bytes).is_err() {
            discard_partial(&stage, output, &files, name == BACKUP);
            return Err(WRITE);
        }
        files.record(name, &version.bytes)?;
    }
    files.confirm(&output, false, false)?;
    origin.check()?;
    root.check()?;
    drop(output);
    if state(&target) != State::Missing {
        return Err(TARGET);
    }
    fs::rename(stage, target).map_err(|_| WRITE)?;

    if main.is_none() {
        println!("Восстановлено из проверенного резерва .bak.");
    } else if backup.is_none() {
        println!("Создан новый резерв .bak из проверенного основного файла.");
    }
    println!(
        "Последних результатов: {}. Рекордов: {}. Профиль не изменён.",
        current.recent, current.records
    );
    Ok(())
}

// Skill profiles are independent of both history generations. The imported
// file remains inactive until a user explicitly selects it for Virtual Piano.
pub(super) fn import_skill(args: &[OsString]) -> Result<(), &'static str> {
    use pianino_assist::fixed::Skill;

    const NAME: &str = "neon-performance3187.json";
    const FAILED: &str = "Не удалось сохранить копию профиля навыков.";
    let [from, to] = args else {
        return Err("--import-skill <папка профиля> <новая папка>");
    };
    let source = checked_path(Path::new(from))?;
    let target = checked_path(Path::new(to))?;
    let parent = target.parent().ok_or(TARGET)?;
    let origin = Directory::acquire(&source)?;
    let root = Directory::acquire(parent)?;
    let src = fs::canonicalize(&source).map_err(|_| FAILED)?;
    let dst = fs::canonicalize(parent).map_err(|_| TARGET)?;
    if state(&target) != State::Missing || dst.starts_with(src) {
        return Err(TARGET);
    }
    let input = probe(source.join(NAME), "skill");
    let bytes = verify::read_stable_limited(&input, Skill::LIMIT as u64)?;
    Skill::decode(&bytes)?;
    let stage = parent.join(format!(".pianino-skill-{}", std::process::id()));
    if stage == target {
        return Err(TARGET);
    }
    origin.check()?;
    root.check()?;
    fs::create_dir(&stage).map_err(|_| FAILED)?;
    let output = Directory::acquire(&stage)?;
    let mut files = Files::default();
    crate::bundle::create(&stage.join(NAME), &bytes).map_err(|_| FAILED)?;
    files.record(NAME, &bytes)?;
    files.confirm(&output, false, false)?;
    origin.check()?;
    root.check()?;
    if verify::read_stable_limited(&input, Skill::LIMIT as u64)? != bytes {
        return Err("Исходный профиль изменился во время копирования.");
    }
    output.check()?;
    drop(output);
    if state(&target) != State::Missing {
        return Err(TARGET);
    }
    fs::rename(stage, target).map_err(|_| FAILED)?;
    println!("Профиль навыков проверен и скопирован без активации.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_backup_discards_only_verified_primary_in_an_unchanged_stage() {
        let stage = std::env::temp_dir().join(format!("pn-history-{}", std::process::id()));
        fs::create_dir(&stage).unwrap();
        let main = stage.join(MAIN);
        let extra = stage.join("other");
        let mut files = Files::default();
        files.record(MAIN, b"original").unwrap();
        let discard = || {
            let output = Directory::acquire(&stage).unwrap();
            discard_partial(&stage, output, &files, true);
        };
        fs::write(&main, b"modified").unwrap();
        discard();
        assert_eq!(fs::read(&main).unwrap(), b"modified");
        fs::write(&main, b"original").unwrap();
        fs::write(&extra, b"keep").unwrap();
        discard();
        assert_eq!(fs::read(&extra).unwrap(), b"keep");
        assert_eq!(fs::read(&main).unwrap(), b"original");
        fs::remove_file(&extra).unwrap();
        discard();
        assert!(!stage.exists());
        fs::create_dir(&stage).unwrap();
        let output = Directory::acquire(&stage).unwrap();
        discard_partial(&stage, output, &Files::default(), false);
        assert!(!stage.exists());
    }

    const ROW: &str = concat!(
        r#"{"Id":"0123456789abcdef0123456789abcdef","#,
        r#""Chart":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","#,
        r#""Song":"Этюд 🎹","CompletedUtc":"2000-02-29T23:59:59.1234567Z","#,
        r#""Level":4,"Score":900,"BestCombo":3,"Perfect":1,"Great":1,"Good":1,"#,
        r#""Miss":1,"Wrong":0,"UserNotes":5,"ProgramNotes":1,"ExpectedAttacks":4}"#
    );

    fn envelope(s: &str) -> String {
        let digest = super::super::hex(&super::super::sha256(s.as_bytes()));
        let quoted = s.replace('\\', "\\\\").replace('"', "\\\"");
        format!(r#"{{"Version":1,"Snapshot":"{quoted}","Sha256":"{digest}"}}"#)
    }

    #[test]
    fn checksum_covers_decoded_string_including_spacing_before_parsing() {
        let data = format!(r#"{{ "Recent":[{ROW}], "Records":[{ROW}] }}"#);
        let json = envelope(&data);
        assert_eq!(validate(json.as_bytes()), Ok((1, 1)));
        let escaped = json.replace('🎹', r"\ud83c\udfb9");
        assert_eq!(validate(escaped.as_bytes()), Ok((1, 1)));
        for changed in [
            json.replace("{ ", "{"),
            json.replace("Этюд", "Вальс"),
            json.replace("Version\":1", "Version\":2"),
            json.replace("Version\":1", "Version\":1,\"Version\":1"),
            format!("{json} null"),
            envelope(&format!("{data} null")),
        ] {
            assert!(validate(changed.as_bytes()).is_err());
        }
    }

    #[test]
    fn valid_hash_does_not_authorize_impossible_results_or_repeated_keys() {
        let data = format!(r#"{{"Recent":[{ROW}],"Records":[]}}"#);
        for (before, after) in [
            ("2000", "1900"),
            ("59.1234567Z", "60.1234567Z"),
            ("1234567Z", "1234567+00:00"),
            ("Этюд 🎹", "  "),
            ("Level\":4", "Level\":5"),
            ("900", "901"),
            ("900", "9e2"),
            ("Combo\":3", "Combo\":4"),
            ("Wrong\":0", "Wrong\":2147483648"),
            ("Miss\":1", "Miss\":0"),
            ("Notes\":5", "Notes\":2000000"),
            ("Notes\":1", "Notes\":0"),
            ("Attacks\":4", "Attacks\":6"),
            ("Perfect\":1", "Perfect\":-1"),
            ("012345", "G12345"),
        ] {
            let bad = envelope(&data.replace(before, after));
            assert!(validate(bad.as_bytes()).is_err(), "{after}");
        }
        let pair = format!("{ROW},{ROW}");
        assert!(snapshot(&format!(r#"{{"Recent":[{pair}],"Records":[]}}"#)).is_err());
        assert!(snapshot(&format!(r#"{{"Recent":[],"Records":[{pair}]}}"#)).is_err());
    }
}
