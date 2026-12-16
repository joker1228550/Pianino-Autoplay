//! Private fixed-local history. Only the worker touches the filesystem.
use super::{
    BAD, IO, Update, clock,
    format::{self, Entry, History, LIMIT},
    hex, sha256, write,
};
use pianino_assist::{Score, fixed};
use std::{
    fmt::Write,
    fs::{self, File},
    io::Read,
    path::Path,
};

const MAIN: &str = "neon-performance-results3187.json";
const BACKUP: &str = "neon-performance-results3187.json.bak";
const INVALID: &str = "Не удалось подтвердить результат партии";

pub(crate) struct ResultRow {
    pub notes: Vec<fixed::Assignment>,
    pub level: i32,
    pub offset: f64,
    pub song: String,
    pub score: Score,
}

fn timestamp(ns: u128) -> Result<String, &'static str> {
    let seconds = ns / 1_000_000_000;
    let mut days = seconds / 86400;
    let mut year = 1970u32;
    let leap = |y: u32| y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    loop {
        let length = 365 + u128::from(leap(year));
        if days < length {
            break;
        }
        days -= length;
        year += 1;
        if year > 9999 {
            return Err(INVALID);
        }
    }
    let feb = 28 + u128::from(leap(year));
    let mut month = 1;
    for n in [31, feb, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if days < n {
            break;
        }
        days -= n;
        month += 1;
    }
    Ok(format!(
        "{year:04}-{month:02}-{:02}T{:02}:{:02}:{:02}.{:07}Z",
        days + 1,
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60,
        ns / 100 % 10_000_000
    ))
}

fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\0'..='\x1f' => write!(out, "\\u{:04x}", ch as u32).unwrap(),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn row(chart: &fixed::Identity, result: ResultRow, now: u128) -> Result<Entry, &'static str> {
    let mut units = 0;
    let mut song: String = result
        .song
        .trim()
        .chars()
        .take_while(|ch| {
            units += ch.len_utf16();
            units <= 1024
        })
        .collect();
    if song.is_empty() {
        song = "Композиция".into();
    }
    let r = result.score.results;
    let raw = format!(
        concat!(
            r#"{{"Id":"{:032x}","Chart":"{}","Song":{},"CompletedUtc":"{}","#,
            r#""Level":{},"Score":{},"BestCombo":{},"Perfect":{},"Great":{},"#,
            r#""Good":{},"Miss":{},"Wrong":{},"UserNotes":{},"ProgramNotes":{},"#,
            r#""ExpectedAttacks":{}}}"#
        ),
        now,
        chart.hash,
        quote(&song),
        timestamp(now)?,
        chart.level,
        result.score.points,
        result.score.best_combo,
        r.perfect,
        r.great,
        r.good,
        r.miss,
        r.wrong,
        chart.user_notes,
        chart.program_notes,
        chart.expected_attacks
    );
    format::entry(&raw)
}

fn encode(history: &History) -> Result<Vec<u8>, &'static str> {
    let join = |rows: &[Entry]| {
        rows.iter()
            .map(|e| e.raw.as_str())
            .collect::<Vec<_>>()
            .join(",")
    };
    let data = format!(
        r#"{{"Recent":[{}],"Records":[{}]}}"#,
        join(&history.recent),
        join(&history.records)
    );
    let hash = hex(&sha256(data.as_bytes()));
    let bytes = format!(
        r#"{{"Version":1,"Snapshot":{},"Sha256":"{hash}"}}"#,
        quote(&data)
    )
    .into_bytes();
    format::decode(&bytes)?;
    Ok(bytes)
}

fn update(
    mut history: History,
    result: ResultRow,
    now: u128,
) -> Result<(Vec<u8>, bool), &'static str> {
    let chart = fixed::identity(&result.notes, result.level, result.offset).map_err(|_| INVALID)?;
    let eligible = |s| {
        chart
            .record(fixed::Session::CompletedFixedLocal, s)
            .ok_or(INVALID)
    };
    let current = eligible(result.score)?;
    let new = row(&chart, result, now)?;
    if history
        .recent
        .iter()
        .chain(&history.records)
        .any(|old| old.id == new.id)
    {
        return Err(INVALID);
    }
    let prior = history.records.iter_mut().find(|e| e.chart == chart.hash);
    let improved = if let Some(old) = prior {
        if (old.level, old.user, old.program)
            != (chart.level, chart.user_notes, chart.program_notes)
        {
            return Err(INVALID);
        }
        let better = current
            .improves(&eligible(old.score)?)
            .map_err(|_| INVALID)?;
        if better {
            *old = new.clone();
        }
        better
    } else {
        if history.records.len() == 4096 {
            return Err("Достигнут предел в 4096 рекордов");
        }
        history.records.push(new.clone());
        true
    };
    history
        .records
        .sort_unstable_by(|a, b| a.chart.cmp(&b.chart));
    history.recent.insert(0, new);
    history.recent.truncate(500);
    Ok((encode(&history)?, improved))
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, &'static str> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && m.len() <= LIMIT => (),
        Ok(m) if m.is_file() => return Err(BAD),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        _ => return Err(IO),
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|_| IO)?;
    Ok(Some(bytes))
}

fn replace(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), &'static str> {
    let stage = dir.join(format!("record-{}.writing", clock()));
    let mut file = File::create_new(&stage).map_err(|_| IO)?;
    let written = write(&mut file, bytes);
    drop(file);
    let commit = written.and_then(|()| fs::rename(&stage, dir.join(name)).map_err(|_| IO));
    if commit.is_err() {
        let _ = fs::remove_file(stage);
    }
    commit
}

pub(super) fn save(dir: &Path, result: ResultRow, now: u128) -> Result<Update, &'static str> {
    let root = dir.join("Records");
    fs::create_dir_all(&root).map_err(|_| IO)?;
    if !fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
        return Err(IO);
    }
    #[cfg(windows)]
    let _lease = super::lease_path(&root.join(format!("{MAIN}.lock")))?;
    let main = read(&root.join(MAIN));
    let valid = match &main {
        Ok(Some(bytes)) => format::decode(bytes).ok().map(|data| (data, Some(bytes))),
        Err(reason) if *reason == IO => return Err(IO),
        _ => None,
    };
    let (history, previous) = match valid {
        Some(pair) => pair,
        None => match read(&root.join(BACKUP))? {
            Some(bytes) => (format::decode(&bytes)?, None),
            None if matches!(main, Ok(None)) => (History::default(), None),
            None => return Err(BAD),
        },
    };
    let (next, improved) = update(history, result, now)?;
    if let Some(bytes) = previous {
        replace(&root, BACKUP, bytes)?;
    }
    replace(&root, MAIN, &next)?;
    Ok(Update::Ranked(improved))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_assist::Results;

    fn result(offset: f64, hit: bool) -> ResultRow {
        let note = fixed::Assignment {
            id: 1,
            pitch: 60,
            key: 16,
            modifier: 0,
            key_position: 12,
            start_ms: 500.0,
            duration_ms: 100.0,
            owner: 0,
            auto_supported: true,
        };
        let backing = fixed::Assignment {
            id: 2,
            pitch: 48,
            key: 30,
            key_position: 0,
            owner: 1,
            ..note
        };
        ResultRow {
            notes: vec![note, backing],
            level: 1,
            offset,
            song: "  Этюд \"\\\n🎹  ".into(),
            score: Score {
                points: if hit { 100 } else { 0 },
                best_combo: u64::from(hit),
                results: Results::new(hit.into(), 0, 0, (!hit).into(), 0),
                ..Score::default()
            },
        }
    }

    #[test]
    fn utc_and_ranking_across_restarts() {
        assert_eq!(timestamp(0).unwrap(), "1970-01-01T00:00:00.0000000Z");
        assert_eq!(
            timestamp(951782400123456789).unwrap(),
            "2000-02-29T00:00:00.1234567Z"
        );
        let mut history = History::default();
        for (i, (offset, hit, expected)) in [
            (0.0, false, true),
            (-0.0, true, true),
            (0.0, true, false),
            (0.0, false, false),
            (1.0, false, true),
        ]
        .into_iter()
        .enumerate()
        {
            let (bytes, improved) = update(history, result(offset, hit), i as u128).unwrap();
            assert_eq!(improved, expected);
            history = format::decode(&bytes).unwrap();
        }
        assert_eq!(history.recent.len(), 5);
        assert_eq!(history.records.len(), 2);
        assert!(history.records[0].chart < history.records[1].chart);
        let best = history.records.iter().find(|e| e.score.points > 0).unwrap();
        assert_eq!(best.id, history.recent[3].id);
        assert!(update(history, result(1.0, true), 4).is_err());
    }

    #[test]
    fn no_empty_overwrite_and_no_backup_of_corruption() {
        let dir = std::env::temp_dir().join(format!("pianino-record-{}", clock()));
        let main = dir.join("Records").join(MAIN);
        let bak = dir.join("Records").join(BACKUP);
        save(&dir, result(0.0, false), 1).unwrap();
        let original = fs::read(&main).unwrap();
        save(&dir, result(0.0, true), 2).unwrap();
        assert_eq!(fs::read(&bak).unwrap(), original);
        fs::write(&main, b"broken").unwrap();
        save(&dir, result(2.0, true), 3).unwrap();
        assert_eq!(fs::read(&bak).unwrap(), original);
        let recovered = format::decode(&fs::read(&main).unwrap()).unwrap();
        assert_eq!(recovered.records.len(), 2);
        fs::write(&main, b"bad").unwrap();
        fs::write(&bak, b"bad backup").unwrap();
        assert!(save(&dir, result(1.0, true), 4).is_err());
        assert_eq!(fs::read(&main).unwrap(), b"bad");
        assert_eq!(fs::read(&bak).unwrap(), b"bad backup");
        fs::remove_dir_all(dir).unwrap();
    }
}
