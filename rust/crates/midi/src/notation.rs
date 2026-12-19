//! Editable Virtual Piano notation. A key or `[chord]` takes one eighth
//! note at 120 BPM by default. `<bpm=95>` changes this step, `{...}` doubles
//! the rate and '-' rests for one step. Spaces, tabs, newlines and '|' are
//! visual only. A semicolon outside a timing suffix comments to end of line.
//!
//! `q<250,180,95>` specifies step, hold (both in milliseconds) and velocity.
//! `[qe]<500,180,95;300,80>` sets separate holds and velocities in key order.
//! Explicit times override the tempo. Omitted hold and velocity default to
//! 80% of the step and 100. The step alone is also valid, e.g. `-<125.5>`.
//!
//! Base pitches 36–96 use the same case-sensitive keys as SongDocument.
//! Digits 1–9 and 0 are white keys, as are qwertyuiopasdfghjklzxcvbnm.
//! The shifted number row `!"#¤%&/()=` and aliases @ $ ^ * follow the same
//! historical layout. Each '+' or '~' raises or lowers the next key by
//! one octave, to cover the full MIDI range without folding pitches.
//!
//! The output is a separate piano part on the PNTR01 absolute clock, with
//! 20 µs ticks. Keep the original project for tracks, pedal and instruments.
use crate::{
    Project,
    legacy::{self, Event},
    legacy_stream,
};

mod parse;
mod render;
pub use render::{compact_text, project_text};

pub const MAX_BYTES: usize = 2_000_000;
const DAY: u64 = 86_400_000_000;
const TICK: u64 = 20;
const STEP: u64 = 250_000;
const LIMIT: &str = "Текст превышает 2 000 000 байт UTF-8. Сократите партию.";
const OVERLAP: &str =
    "Более 15 одновременных удержаний одной высоты. Укоротите или удалите лишнюю ноту.";
const TOO_LONG: &str = "Партия длиннее 24 часов. Уменьшите задержку или длительность.";

/// Read a plain .txt score as an editable draft. A recognized archive,
/// project or MIDI belongs to its normal reader even if its body is corrupt,
/// its version is unknown or it exceeds the text editor's limit.
pub fn plain_text(bytes: &[u8]) -> Result<Option<String>, &'static str> {
    // The headers are ASCII. Decode just enough code units to decide which
    // reader owns the file before inspecting the (possibly binary) body.
    let (bom, width) = match bytes {
        [255, 254, 0, 0, ..] | [0, 0, 254, 255, ..] => (4, 4),
        [255, 254, ..] | [254, 255, ..] => (2, 2),
        [239, 187, 191, ..] => (3, 1),
        _ => (0, 1),
    };
    for header in ["MThd", "PNPROJ", "Version:"] {
        if let Some(prefix) = bytes.get(..bom + width * header.len())
            && legacy::unicode(prefix).as_deref() == Ok(header)
        {
            return Ok(None);
        }
    }
    if bytes.len() > bom + width * MAX_BYTES {
        return Err(LIMIT);
    }
    let text = legacy::unicode(bytes)?;
    if text.len() > MAX_BYTES {
        return Err(LIMIT);
    }
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        return Err("В файле есть управляющие символы. Выберите обычный текст нот");
    }
    Ok(Some(text.into_owned()))
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Issue {
    /// Half-open byte range in the original UTF-8 input.
    pub start: usize,
    pub end: usize,
    pub message: String,
}

fn issue(text: &str, start: usize, end: usize, reason: &str) -> Issue {
    let (mut line, mut column, mut cr) = (1, 1, false);
    for c in text[..start].chars() {
        match c {
            '\n' if cr => (),
            '\n' | '\r' => {
                line += 1;
                column = 1;
            }
            _ => column += 1,
        }
        cr = c == '\r';
    }
    Issue {
        start,
        end,
        message: format!("Строка {line}, позиция {column}. {reason}"),
    }
}

fn round_time(us: u64) -> u64 {
    (us + TICK / 2) / TICK * TICK
}

// Equal-pitch releases in one MIDI channel would pair FIFO and corrupt
// nested holds. Use the first available melodic channel for each pitch.
struct Channels([[u64; 15]; 128]);
impl Channels {
    fn new() -> Self {
        Self([[0; 15]; 128])
    }
    fn assign(&mut self, pitch: u8, start: u64, end: u64) -> Option<u8> {
        let times = &mut self.0[usize::from(pitch)];
        let i = times.iter().position(|&until| until <= start)?;
        times[i] = end;
        Some(i as u8 + u8::from(i >= 9))
    }
}

/// Parse from scratch. A failed draft never yields the previous playable song.
pub fn compile(text: &str) -> Result<Project, Issue> {
    if text.len() > MAX_BYTES {
        let mut i = MAX_BYTES;
        while !text.is_char_boundary(i) {
            i -= 1;
        }
        let end = i + text[i..].chars().next().unwrap().len_utf8();
        return Err(issue(text, i, end, LIMIT));
    }
    let (events, end) = parse::score(text)?;
    let bytes = smf(events, end).map_err(|e| issue(text, 0, 0, e))?;
    Project::new(&bytes).map_err(|e| issue(text, 0, 0, e))
}

fn smf(mut events: Vec<Event>, end: u64) -> Result<Vec<u8>, &'static str> {
    // Stable within each kind. Releasing before pressing lets a channel
    // be reused at the exact boundary of two holds.
    events.sort_by(|a, b| {
        a.time_ms
            .total_cmp(&b.time_ms)
            .then((a.status >> 4).cmp(&(b.status >> 4)))
    });
    legacy_stream::smf(&events, end as f64 / 1000., true)
}

/// Give a legacy notation-only draft the same independently verifiable PNTR
/// representation as a Studio draft, without translating its grammar/timing.
pub(crate) fn legacy_performance(parsed: &legacy::Parsed) -> Result<Project, &'static str> {
    if parsed.notes.is_empty() || parsed.notes.len() > crate::MAX_NOTES {
        return Err("Партия должна содержать от 1 до 250 000 нот");
    }
    if !(0.0..=DAY as f64 / 1000.).contains(&parsed.duration_ms) {
        return Err(TOO_LONG);
    }
    let mut channels = Channels::new();
    let mut events = Vec::with_capacity(2 * parsed.notes.len());
    let mut end = round_time((parsed.duration_ms * 1000.) as u64);
    for note in &parsed.notes {
        let start = round_time((note.start_ms * 1000.) as u64);
        let stop = round_time(((note.start_ms + note.duration_ms) * 1000.) as u64);
        if stop <= start || stop > DAY {
            return Err(TOO_LONG);
        }
        let channel = channels.assign(note.pitch, start, stop).ok_or(OVERLAP)?;
        events.push(event(start, 0x90 | channel, note.pitch, note.velocity));
        events.push(event(stop, 0x80 | channel, note.pitch, 0));
        end = end.max(stop);
    }
    Project::new(&smf(events, end)?)
}

/// Validate a last-good text performance independently of a potentially
/// incomplete new draft. Rebuild its canonical MIDI without serializing
/// notation, which can expand beyond the draft limit for dense material.
pub(crate) fn is_performance(project: &Project) -> bool {
    if !legacy_stream::uses_archive_clock(project) {
        return false;
    }
    let song = project.original();
    if song.notes.is_empty() || song.duration_us > DAY {
        return false;
    }
    let mut events = Vec::with_capacity(2 * song.notes.len());
    let mut channels = Channels::new();
    for n in &song.notes {
        if n.end_us <= n.start_us
            || channels.assign(n.pitch, n.start_us, n.end_us) != Some(n.channel)
        {
            return false;
        }
        events.push(event(n.start_us, 0x90 | n.channel, n.pitch, n.velocity));
        events.push(event(n.end_us, 0x80 | n.channel, n.pitch, 0));
    }
    smf(events, song.duration_us).is_ok_and(|bytes| bytes == project.bytes())
}

fn event(time: u64, status: u8, pitch: u8, velocity: u8) -> Event {
    Event {
        time_ms: time as f64 / 1000.,
        status,
        data1: pitch,
        data2: velocity,
        // All channels belong to one selectable part on reopening.
        track_index: 0,
    }
}
