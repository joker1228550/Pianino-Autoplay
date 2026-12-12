//! SongDocument imports. Preserve the archive verbatim. The keyboard score
//! and the raw, multichannel MIDI messages are separate timelines.
//! No attempt is made to locate a file named in the archived metadata.
use crate::{MAX_FILE_BYTES, MAX_NOTES, Note, Song, TempoMap};
use std::borrow::Cow;

mod json;
mod text;

#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub version: &'static str,
    /// Keyboard voices, after the saved key substitutions and speed.
    pub notes: Vec<Attack>,
    pub duration_ms: f64,
    /// Original messages at their stored times, independent of the keyboard.
    pub events: Vec<Event>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Attack {
    pub start_ms: f64,
    pub duration_ms: f64,
    pub pitch: u8,
    pub velocity: u8,
    pub character: char,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub time_ms: f64,
    pub status: u8,
    pub data1: u8,
    pub data2: u8,
    pub track_index: i32,
}

const INVALID: &str = "Проверьте кодировку файла нот и целостность текста";
const TOO_LONG: &str = "Длительность партии превышает 24 часа";
const PREFIX: &str = "Version: ";

/// Like StreamReader, accept UTF-8 and BOM-marked Unicode. Reject malformed
/// units instead of replacing an unknown key with a different symbol.
fn unicode(bytes: &[u8]) -> Result<Cow<'_, str>, &'static str> {
    if bytes.starts_with(&[255, 254, 0, 0]) || bytes.starts_with(&[0, 0, 254, 255]) {
        let read = if bytes[0] == 255 {
            u32::from_le_bytes
        } else {
            u32::from_be_bytes
        };
        let chunks = bytes[4..].chunks_exact(4);
        if !chunks.remainder().is_empty() {
            return Err(INVALID);
        }
        let s = chunks
            .map(|v| char::from_u32(read([v[0], v[1], v[2], v[3]])).ok_or(INVALID))
            .collect::<Result<String, _>>()?;
        return Ok(Cow::Owned(s));
    }
    if bytes.starts_with(&[255, 254]) || bytes.starts_with(&[254, 255]) {
        let read = if bytes[0] == 255 {
            u16::from_le_bytes
        } else {
            u16::from_be_bytes
        };
        let chunks = bytes[2..].chunks_exact(2);
        if !chunks.remainder().is_empty() {
            return Err(INVALID);
        }
        let s = char::decode_utf16(chunks.map(|v| read([v[0], v[1]])))
            .collect::<Result<String, _>>()
            .map_err(|_| INVALID)?;
        return Ok(Cow::Owned(s));
    }
    Ok(Cow::Borrowed(
        std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
            .map_err(|_| INVALID)?,
    ))
}

pub fn parse(bytes: &[u8]) -> Result<Parsed, String> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err("Файл нот превышает 32 МБ".into());
    }
    let input = unicode(bytes)?;
    let (header, body) = input
        .split_once(['\r', '\n'])
        .ok_or("Нет заголовка Version или данных композиции")?;
    let v = header
        .strip_prefix(PREFIX)
        .ok_or("Откройте MIDI, проект .pianino или документ нот с заголовком Version")?;
    let parsed = match v {
        "3.2" => json::parse(body, "3.2")?,
        "3.1" => json::parse(body, "3.1")?,
        "2.1" | "2.2a" | "2.2b" | "2.2c" | "3.0" => text::parse(&input)?,
        _ => {
            return Err(
                "Неизвестная версия документа нот. Исходный файл сохранён без изменений".into(),
            );
        }
    };
    if parsed.notes.is_empty() || parsed.notes.len() > MAX_NOTES {
        return Err("Партия должна содержать от 1 до 250 000 нот".into());
    }
    tick(parsed.duration_ms)?;
    Ok(parsed)
}

// An absolute clock, not a recovered beat grid. A 20 µs tick keeps SMF
// division within 15 bits and gives exactly 2 s per four preview quarters.
// Start and end are rounded independently, without accumulating drift.
const PPQ: u16 = 25_000;
const STEP: u64 = 20;
fn tick(ms: f64) -> Result<u64, &'static str> {
    if !(0.0..=86_400_000.0).contains(&ms) {
        return Err(TOO_LONG);
    }
    Ok((ms * 1000. / STEP as f64).round() as u64)
}
impl Parsed {
    pub(super) fn score(&self) -> Result<Song, &'static str> {
        let mut duration_ticks = tick(self.duration_ms)?;
        let mut notes = Vec::with_capacity(self.notes.len());
        for (i, a) in self.notes.iter().enumerate() {
            let start_tick = tick(a.start_ms)?;
            let end_tick = tick(a.start_ms + a.duration_ms)?;
            if end_tick <= start_tick || !(1..=127).contains(&a.velocity) || a.pitch > 127 {
                return Err("Некорректная нота или длительность меньше одного тика проекта");
            }
            duration_ticks = duration_ticks.max(end_tick);
            notes.push(Note {
                pitch: a.pitch,
                velocity: a.velocity,
                release_velocity: 0,
                release_order: i as u32,
                channel: 0,
                track: 0,
                port: 0,
                start_tick,
                end_tick,
                start_us: start_tick * STEP,
                end_us: end_tick * STEP,
            });
        }
        if notes
            .windows(2)
            .any(|pair| pair[0].start_tick > pair[1].start_tick)
        {
            return Err("Нарушен порядок нот");
        }
        // The preview engine uses release order to merge pedal automation.
        let mut order: Vec<_> = (0..notes.len()).collect();
        order.sort_unstable_by_key(|&i| (notes[i].end_tick, i));
        for (release, i) in order.into_iter().enumerate() {
            notes[i].release_order = release as u32;
        }
        Ok(Song {
            format: 0,
            track_count: 1,
            ppq: PPQ,
            notes,
            duration_ticks,
            duration_us: duration_ticks * STEP,
            tempo_map: TempoMap::new(PPQ),
        })
    }
}
