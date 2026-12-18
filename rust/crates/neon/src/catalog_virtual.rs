//! Pure Virtual Piano text conversion and approximate timing. This does not
//! perform HTTP, compile a song, start playback or change a user's settings.
//!
//! Reference: final 3.18.7 `VirtualPianoImporter.cs`, SHA-256
//! c532d06d5f07f67c7e2acb12cfc981e9b4db9726257a1e2e741f81dc40d451e5.
//! Preserve its legacy chord/fast-run/pause semantics, including UTF-16 skipped
//! counts and .NET's midpoint-to-even rounding. No individual MIDI durations
//! exist in this source notation; the resulting delays remain estimates.

use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

mod notation;
#[cfg(test)]
mod oracle;
#[cfg(test)]
mod tests;
mod timing;

pub const MAX_BYTES: usize = 6 * 1024 * 1024;
pub const APPROXIMATE_WARNING: &str = "Тайминги текстовых нот Virtual Piano рассчитаны приблизительно: индивидуальные длительности нот на странице не заданы.";
pub const DEFAULT_WARNING: &str = "На странице нет подходящей оценки времени, TEMPO или сложности. Использованы стандартные задержки 200/100 мс.";

/// A bounded provider page and its extracted text. Acquisition owns address
/// checks; the portable-project builder independently checks the final URL and
/// keeps the exact bytes as provenance. This type has no network dependency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Material {
    pub requested_url: String,
    pub url: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub difficulty: Option<String>,
    pub recommended_time_ms: Option<u32>,
    pub sheet_tempo: Option<u32>,
    pub raw_notation: String,
    pub bytes: Arc<[u8]>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Stats {
    pub chords: u32,
    pub fast_groups: u32,
    pub pauses: u32,
    pub skipped: u32,
    pub normal_events: u32,
    pub fast_events: u32,
    pub pause_weight: f64,
}

/// The delay fields are always executable. When no page estimate applies,
/// normal/fast are explicit 200/100 ms defaults rather than ambient settings.
/// `bpm` is zero in that case, matching the reference's absent suggestion.
#[derive(Debug, Clone, PartialEq)]
pub struct Converted {
    pub notation: String,
    pub stats: Stats,
    pub normal_ms: u32,
    pub fast_ms: u32,
    pub short_ms: u32,
    pub long_ms: u32,
    pub extended_ms: u32,
    pub bpm: u32,
    pub delay_source: &'static str,
    pub speed_suggestion_applied: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Cancelled,
    TooLarge,
    NestedBracket,
    UnopenedBracket,
    UnclosedBracket,
    MultilineBracket,
    NoNotes,
    InvalidDuration,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Cancelled => "Подготовка нот Virtual Piano отменена.",
            Self::TooLarge => "Текст нот Virtual Piano превышает допустимые 6 МБ.",
            Self::NestedBracket => "Вложенные квадратные скобки в нотах не поддерживаются.",
            Self::UnopenedBracket => "В нотах есть закрывающая скобка без открывающей.",
            Self::UnclosedBracket => "В нотах не закрыта квадратная скобка.",
            Self::MultilineBracket => "Аккорд должен целиком находиться на одной строке.",
            Self::NoNotes => "Не найдено ни одной исполнимой ноты.",
            Self::InvalidDuration => "Время прохождения Virtual Piano вне допустимого диапазона.",
        })
    }
}
impl std::error::Error for Error {}

fn check(cancel: &AtomicBool) -> Result<(), Error> {
    if cancel.load(Ordering::Relaxed) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

/// Convert at the reference's neutral 1.0 speed multiplier. A page TEMPO is
/// considered only when there is no duration value, exactly as ImportFromHtml.
/// The original HTML parser bounds TEMPO to 1..1999 and duration to a signed
/// Int32; invalid TEMPO is absent metadata, while oversized duration is rejected.
pub fn convert(
    raw: &str,
    difficulty: Option<&str>,
    recommended_time_ms: Option<u32>,
    page_tempo: Option<u32>,
    cancel: &AtomicBool,
) -> Result<Converted, Error> {
    check(cancel)?;
    if raw.len() > MAX_BYTES {
        return Err(Error::TooLarge);
    }
    if recommended_time_ms.is_some_and(|ms| ms > i32::MAX as u32) {
        return Err(Error::InvalidDuration);
    }
    let (notation, stats) = notation::convert(raw, cancel)?;
    if stats.normal_events + stats.fast_events == 0 {
        return Err(Error::NoNotes);
    }
    let delays = timing::suggest(difficulty, recommended_time_ms, page_tempo, stats);
    check(cancel)?;
    Ok(Converted {
        notation,
        stats,
        normal_ms: delays.normal,
        fast_ms: delays.fast,
        short_ms: (f64::from(delays.normal) * 0.75).round_ties_even() as u32,
        long_ms: (f64::from(delays.normal) * 1.75).round_ties_even() as u32,
        extended_ms: delays.normal * 3,
        bpm: delays.bpm,
        delay_source: delays.source,
        speed_suggestion_applied: delays.applied,
    })
}
