// Shared by the offline importer and the local performance journal.
use super::{hex, sha256};
use pianino_assist::{Results, Score};
use pianino_midi::legacy::JsonReader;
use std::collections::HashSet;

pub(crate) const LIMIT: u64 = 8 << 20;
const INVALID: &str = "Недопустимая запись истории исполнения.";

#[derive(Clone)]
pub(crate) struct Entry {
    pub id: String,
    pub chart: String,
    pub raw: String,
    pub song: String,
    pub completed: String,
    pub score: Score,
    pub level: i32,
    pub user: usize,
    pub program: usize,
}

#[derive(Default)]
pub(crate) struct History {
    pub recent: Vec<Entry>,
    pub records: Vec<Entry>,
}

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

pub(crate) fn entry(raw: &str) -> Result<Entry, &'static str> {
    let mut r = JsonReader::new(raw);
    let (mut level, mut wrong) = (0, 0);
    let mut id = String::new();
    let mut chart = String::new();
    let mut title = String::new();
    let mut completed = String::new();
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
                title = song.into_owned();
            }
            "CompletedUtc" => {
                completed = r.string()?.into_owned();
                if !utc(&completed) {
                    return Err(INVALID);
                }
            }
            "Level" => level = counter(r)?,
            "Score" => score = r.number()?.parse::<u64>().map_err(|_| INVALID)?,
            "BestCombo" => combo = counter(r)?,
            "Perfect" => perfect = counter(r)?,
            "Great" => great = counter(r)?,
            "Good" => good = counter(r)?,
            "Miss" => miss = counter(r)?,
            "Wrong" => wrong = counter(r)?,
            "UserNotes" => user = counter(r)?,
            "ProgramNotes" => program = counter(r)?,
            "ExpectedAttacks" => attacks = counter(r)?,
            _ => return Err(INVALID),
        }
        Ok(())
    })?;
    r.finish()?;
    let hits = perfect + great + good;
    if id.len() != 32
        || !id.bytes().all(|b| b.is_ascii_hexdigit())
        || chart.len() != 64
        || !chart
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        || level > 4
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
    Ok(Entry {
        id,
        chart,
        raw: raw.to_owned(),
        song: title,
        completed,
        level: level as i32,
        user: user as usize,
        program: program as usize,
        score: Score {
            points: score as i64,
            combo: 0,
            best_combo: combo,
            results: Results::new(
                perfect as u32,
                great as u32,
                good as u32,
                miss as u32,
                wrong as u32,
            ),
        },
    })
}

pub(crate) fn snapshot(s: &str) -> Result<History, &'static str> {
    let mut r = JsonReader::new(s);
    let mut history = History::default();
    r.object(&["Recent", "Records"], |r, key| {
        let (list, limit) = match key {
            "Recent" => (&mut history.recent, 500),
            "Records" => (&mut history.records, 4096),
            _ => return Err(INVALID),
        };
        let mut seen = HashSet::new();
        r.array(|r| {
            if list.len() >= limit {
                return Err(INVALID);
            }
            let row = entry(r.raw_value()?)?;
            let index = if key == "Recent" { &row.id } else { &row.chart };
            if !seen.insert(index.clone()) {
                return Err(INVALID);
            }
            list.push(row);
            Ok(())
        })
    })?;
    r.finish()?;
    Ok(history)
}

pub(crate) fn decode(bytes: &[u8]) -> Result<History, &'static str> {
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
