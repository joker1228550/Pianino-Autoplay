//! SongDocument imports. Preserve the archive verbatim. The keyboard score
//! and the raw, multichannel MIDI messages are separate timelines.
//! No attempt is made to locate a file named in the archived metadata.
use crate::{MAX_FILE_BYTES, MAX_NOTES, Note, Song, TempoMap};
use std::borrow::Cow;

mod fingerprint;
pub(crate) mod json;
pub(crate) mod text;
pub mod timing;

pub use fingerprint::keyboard_fingerprint;

/// The same forward-only JSON grammar is used for portable library manifests.
pub use json::reader::Reader as JsonReader;

#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub version: &'static str,
    /// True only when the source has no stored TimedNotes or MIDI timeline.
    pub notation_only: bool,
    pub profile: Option<ExecutionProfile>,
    pub workspace: Option<MusicWorkspace>,
    /// Verified segment indices into this exact, unedited projection.
    pub sustain: Option<Sustain>,
    /// A structurally valid plan no longer matches its notes. None of
    /// the claimed repeats are eligible for removal in this case.
    pub sustain_invalid: bool,
    /// Reviewed attacks removed after an incompatible tempo or key change.
    pub sustain_removed: usize,
    /// Keyboard voices, after the saved key substitutions and speed.
    pub notes: Vec<Attack>,
    pub duration_ms: f64,
    /// Original messages at their stored times, independent of the keyboard.
    pub events: Vec<Event>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sustain {
    /// True only after complete reproduction of a 3.17.8 projection.
    pub unmarked: bool,
    pub spans: Vec<SustainSpan>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SustainSpan {
    pub first: usize,
    /// Indices in increasing order, disjoint across the whole plan.
    pub repeats: Vec<usize>,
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

/// Settings stored in the document. The confirmation and calibration
/// fields describe its history only. Never activate a device based on them.
#[derive(Debug, Clone, PartialEq)]
pub struct ExecutionProfile {
    /// The 3.18.7 constructor creates a random ID if this key is absent.
    /// An import must be deterministic, so leave an absent ID unspecified.
    pub id: Option<String>,
    pub name: String,
    pub minimum_hold_ms: u16,
    pub minimum_key_gap_ms: u16,
    pub minimum_modifier_lead_ms: u16,
    pub maximum_chord_keys: u16,
    pub minimum_burst_gap_ms: u16,
    pub measured_timer_p99_ms: f64,
    pub measured_timer_max_ms: f64,
    pub measured_environment: String,
    pub measured_utc: String,
    pub game_confirmed_utc: String,
    pub game_confirmed_fingerprint: String,
    pub game_window_title: String,
    pub layout: String,
    pub instrument: String,
    pub process_name: String,
    pub audio_evidence: Option<AudioEvidence>,
}

impl Default for ExecutionProfile {
    fn default() -> Self {
        Self {
            id: None,
            name: "Tower Unite".into(),
            minimum_hold_ms: 4,
            minimum_key_gap_ms: 2,
            minimum_modifier_lead_ms: 1,
            maximum_chord_keys: 128,
            minimum_burst_gap_ms: 2,
            measured_timer_p99_ms: 2.,
            measured_timer_max_ms: 2.,
            measured_environment: String::new(),
            measured_utc: String::new(),
            game_confirmed_utc: String::new(),
            game_confirmed_fingerprint: String::new(),
            game_window_title: String::new(),
            layout: "Virtual Piano / Tower Unite".into(),
            instrument: String::new(),
            process_name: String::new(),
            audio_evidence: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AudioEvidence {
    pub utc: String,
    pub profile_fingerprint: String,
    pub source: String,
    pub reason: String,
    pub expected_groups: u16,
    pub matched_groups: u16,
    pub detected_onsets: u16,
    pub discontinuities: u32,
    pub confidence: f64,
    pub estimated_offset_ms: f64,
    pub average_timing_error_ms: f64,
    pub noise_floor: f64,
    pub clipped_fraction: f64,
    pub trial_completed: bool,
}

/// Saved state on the original timeline. Its MIDI messages may differ from
/// the active arrangement. Do not apply stored transpositions a second time.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MusicWorkspace {
    pub version: u8,
    pub source_events: Vec<Event>,
    pub original_midi_sha256: String,
    /// Display only. This is never a path to open.
    pub original_midi_file_name: String,
    pub source_duration_ms: f64,
    pub position_ms: f64,
    pub range_start_ms: f64,
    pub range_end_ms: f64,
    pub repeat_range: bool,
    pub tracks: Vec<WorkspaceTrack>,
    pub bookmarks: Vec<Bookmark>,
    pub track_presets: Vec<TrackPreset>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct WorkspaceTrack {
    pub id: u16,
    pub name: String,
    pub program: i16,
    pub enabled: bool,
    pub octave_offset: i8,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Bookmark {
    pub name: String,
    pub position_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrackPreset {
    pub name: String,
    pub tracks: Vec<WorkspaceTrack>,
}

const INVALID: &str = "Проверьте кодировку файла нот и целостность текста";
const TOO_LONG: &str = "Длительность партии превышает 24 часа";
const PREFIX: &str = "Version: ";

/// Like StreamReader, accept UTF-8 and BOM-marked Unicode. Reject malformed
/// units instead of replacing an unknown key with a different symbol.
pub(crate) fn unicode(bytes: &[u8]) -> Result<Cow<'_, str>, &'static str> {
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
    load(bytes, None)
}

/// Offer an explicitly selected editable copy only for notation-only legacy
/// documents. The ordinary import reader validates the same fields and body;
/// timed notes and MIDI messages are never guessed from their display text.
pub fn editable_text(bytes: &[u8]) -> Result<Option<timing::EditableText>, String> {
    let prefix = &bytes[..bytes.len().min(32)];
    let recognized = prefix.starts_with(b"Version:")
        || prefix.starts_with(b"\xef\xbb\xbfVersion:")
        || prefix.starts_with(&[255, 254])
        || prefix.starts_with(&[254, 255])
        || prefix.starts_with(&[0, 0, 254, 255]);
    if !recognized {
        return Ok(None);
    }
    if bytes.len() > MAX_FILE_BYTES {
        return Err("Файл нот превышает 32 МБ".into());
    }
    let input = unicode(bytes)?;
    if !input.starts_with(PREFIX) {
        return Ok(None);
    }
    let (header, body) = input
        .split_once(['\r', '\n'])
        .ok_or("Нет заголовка Version или данных композиции")?;
    let result = match header.strip_prefix(PREFIX) {
        Some("3.2") => json::editable(body, "3.2")?,
        Some("3.1") => json::editable(body, "3.1")?,
        Some("2.1" | "2.2a" | "2.2b" | "2.2c" | "3.0") => Some(text::editable(&input)?),
        _ => return Err("Неизвестная версия документа нот".into()),
    };
    if result
        .as_ref()
        .is_some_and(|d| d.text.len() > crate::notation::MAX_BYTES)
    {
        return Err("Текст старого документа превышает 2 000 000 байт UTF-8 для редактора. Исходная партия сохранена.".into());
    }
    Ok(result)
}

fn load(bytes: &[u8], fingerprint: Option<&mut [u8; 32]>) -> Result<Parsed, String> {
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
        "3.2" => json::load(body, "3.2", fingerprint)?,
        "3.1" => json::load(body, "3.1", fingerprint)?,
        "2.1" | "2.2a" | "2.2b" | "2.2c" | "3.0" => {
            let parsed = text::parse(&input)?;
            if let Some(out) = fingerprint {
                *out = fingerprint::notation(&parsed, [25, 8, 5, 15]);
            }
            parsed
        }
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
                attack_order: i as u32,
                attack_event_order: 0,
                release_order: i as u32,
                release_event_order: 0,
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
        // Keyboard-only documents have no archived channel event stream.
        // Their positive-duration endpoints use chronological order, then
        // releases before new attacks, then their stable source-note index.
        let mut endpoints = Vec::with_capacity(notes.len() * 2);
        for (i, n) in notes.iter().enumerate() {
            endpoints.push((n.start_tick, true, i));
            endpoints.push((n.end_tick, false, i));
        }
        endpoints.sort_unstable();
        for (ordinal, (_, attack, i)) in endpoints.into_iter().enumerate() {
            if attack {
                notes[i].attack_event_order = ordinal as u32;
            } else {
                notes[i].release_event_order = ordinal as u32;
            }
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
