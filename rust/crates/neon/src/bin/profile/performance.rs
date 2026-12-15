//! Inactive, byte-for-byte migration of PerformanceHistoryStore3187.
//! Snapshot is a JSON *string*. Verify its decoded UTF-8 bytes before
//! parsing either list. Never rebuild scores or combine different revisions.
use super::{
    JsonReader, State, checked_path,
    destination::{Directory, Files},
    hex, probe, sha256, state, verify,
};
use std::{collections::HashSet, ffi::OsString, fs, path::Path};

const MAIN: &str = "neon-performance-results3187.json";
const BACKUP: &str = "neon-performance-results3187.json.bak";
const LIMIT: u64 = 8 << 20;
const INVALID: &str = "Недопустимая запись истории исполнения.";
const SOURCE: &str = "Нет исправной истории исполнения. Источник сохранён.";
const TARGET: &str = "Укажите новую папку вне исходного каталога.";
const WRITE: &str = "Не удалось записать проверенную историю исполнения.";

// DateTime.ToUniversalTime().ToString("o", InvariantCulture)
fn utc(s: &str) -> bool {
    let pattern = b"0000-00-00T00:00:00.0000000Z";
    if s.len() != pattern.len() {
        return false;
    }
    for (b, &token) in s.bytes().zip(pattern) {
        if b != token && (token != b'0' || !b.is_ascii_digit()) {
            return false;
        }
    }
    let number = |part: &str| part.parse::<u32>().unwrap_or_default();
    let year = number(&s[..4]);
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match number(&s[5..7]) {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    year != 0
        && (1..=days).contains(&number(&s[8..10]))
        && number(&s[11..13]) < 24
        && number(&s[14..16]) < 60
        && number(&s[17..19]) < 60
}

const FIELDS: &[&str] = &[
    "Id",
    "Chart",
    "Song",
    "CompletedUtc",
    "Level",
    "Score",
    "BestCombo",
    "Perfect",
    "Great",
    "Good",
    "Miss",
    "Wrong",
    "UserNotes",
    "ProgramNotes",
    "ExpectedAttacks",
];

fn counter(r: &mut JsonReader<'_>) -> Result<u64, &'static str> {
    let value = r.number()?.parse::<i32>().map_err(|_| INVALID)?;
    u64::try_from(value).map_err(|_| INVALID)
}

fn entry(r: &mut JsonReader<'_>) -> Result<(String, String), &'static str> {
    let mut id = String::new();
    let mut chart = String::new();
    let (mut user, mut program, mut attacks) = (0, 0, 0);
    let (mut perfect, mut great, mut good, mut miss) = (0, 0, 0, 0);
    let (mut score, mut combo) = (0, 0);
    r.object(FIELDS, |r, key| {
        match key {
            "Id" => id = r.string()?.into_owned(),
            "Chart" => chart = r.string()?.into_owned(),
            "Song" => {
                let song = r.string()?;
                if song.trim().is_empty() || song.encode_utf16().count() > 1024 {
                    return Err(INVALID);
                }
            }
            "CompletedUtc" if utc(&r.string()?) => {}
            "Level" if counter(r)? <= 4 => {}
            "Score" => score = r.number()?.parse::<u64>().map_err(|_| INVALID)?,
            "BestCombo" => combo = counter(r)?,
            "Perfect" => perfect = counter(r)?,
            "Great" => great = counter(r)?,
            "Good" => good = counter(r)?,
            "Miss" => miss = counter(r)?,
            "Wrong" => {
                counter(r)?;
            }
            "UserNotes" => user = counter(r)?,
            "ProgramNotes" => program = counter(r)?,
            "ExpectedAttacks" => attacks = counter(r)?,
            _ => return Err(INVALID),
        }
        Ok(())
    })?;
    let hits = perfect + great + good;
    if id.len() != 32
        || !id.bytes().all(|b| b.is_ascii_hexdigit())
        || chart.len() != 64
        || !chart
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        || program == 0
        || user + program > 2_000_000
        || attacks == 0
        || attacks > user
        || hits + miss != attacks
        || combo > hits
        || score > 400 * perfect + 300 * great + 200 * good
    {
        return Err(INVALID);
    }
    Ok((id, chart))
}

fn snapshot(s: &str) -> Result<(usize, usize), &'static str> {
    let mut r = JsonReader::new(s);
    let mut recent = HashSet::new();
    let mut records = HashSet::new();
    r.object(&["Recent", "Records"], |r, key| {
        let (list, limit) = match key {
            "Recent" => (&mut recent, 500),
            "Records" => (&mut records, 4096),
            _ => return Err(INVALID),
        };
        r.array(|r| {
            if list.len() >= limit {
                return Err(INVALID);
            }
            let (id, chart) = entry(r)?;
            if !list.insert(if key == "Recent" { id } else { chart }) {
                return Err(INVALID);
            }
            Ok(())
        })
    })?;
    r.finish()?;
    Ok((recent.len(), records.len()))
}

fn validate(bytes: &[u8]) -> Result<(usize, usize), &'static str> {
    if bytes.len() as u64 > LIMIT {
        return Err(INVALID);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| INVALID)?;
    let mut r = JsonReader::new(text.strip_prefix('\u{feff}').unwrap_or(text));
    let mut data = None;
    let mut digest = None;
    r.object(&["Version", "Snapshot", "Sha256"], |r, key| {
        match key {
            "Version" if r.number()? == "1" => {}
            "Snapshot" => data = Some(r.string()?),
            "Sha256" => digest = Some(r.string()?),
            _ => return Err(INVALID),
        }
        Ok(())
    })?;
    r.finish()?;
    let data = data.ok_or(INVALID)?;
    if digest.ok_or(INVALID)? != hex(&sha256(data.as_bytes())) {
        return Err(INVALID);
    }
    snapshot(&data)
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
        let digest = hex(&sha256(s.as_bytes()));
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
