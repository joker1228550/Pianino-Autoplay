//! SMF 0/1 import, source provenance and reversible edits.
//!
//! Use [parse] for lightweight playback, or [Project] to retain the source.
//! Both use key durations before pedal tails, with percussion on channel 9.
//! Simultaneous events follow file order, including the order of track chunks.
//! Invalid or unpaired events fail the import before any song is returned.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::sync::Arc;

mod bookmarks;
pub mod deflate;
mod editor;
pub mod legacy;
pub mod legacy_export;
pub mod legacy_stream;
mod meter;
pub mod mix;
pub mod notation;
pub mod project_file;
mod reader;
pub mod take;
pub mod tracks;

pub use bookmarks::Bookmarks;
pub use editor::{Edit, NoteId, Project, SourceInfo};
pub use meter::Bar;

pub const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_TRACKS: u16 = 256;
pub const MAX_EVENTS: usize = 1_000_000;
pub const MAX_NOTES: usize = 250_000;
pub const MAX_TEMPO_EVENTS: usize = 65_536;
pub const MAX_METER_EVENTS: usize = 65_536;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Error {
    /// Absolute byte offset in the input, including its chunk headers.
    pub offset: usize,
    pub reason: &'static str,
}

impl Error {
    fn at(offset: usize, reason: &'static str) -> Self {
        Self { offset, reason }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MIDI at byte {}: {}", self.offset, self.reason)
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    pub format: u16,
    pub track_count: u16,
    pub ppq: u16,
    pub notes: Vec<Note>,
    /// Latest End of Track, including trailing silence.
    pub duration_ticks: u64,
    pub duration_us: u64,
    pub tempo_map: TempoMap,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub pitch: u8,
    pub velocity: u8,
    pub release_velocity: u8,
    /// Number of earlier note-offs in the merged source. Preserved across
    /// edits and stem splits to order same-tick pedal changes and releases.
    pub release_order: u32,
    /// Zero-based channel and track of the attack.
    pub channel: u8,
    pub track: u16,
    pub port: u8,
    pub start_tick: u64,
    pub end_tick: u64,
    pub start_us: u64,
    pub end_us: u64,
}

/// Piano automation, in source order within each tick. Both the SMF port
/// number and the channel are part of the route, independently of track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Control {
    pub tick: u64,
    pub port: u8,
    pub channel: u8,
    /// Apply this event before a note-off at this tick if this value
    /// is less than or equal to that note's zero-based release order.
    pub prior_releases: u32,
    pub message: ControlMessage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlMessage {
    Change(u8, u8),
    PitchBend(u16),
}

impl Song {
    pub fn controls(&self) -> &[Control] {
        &self.tempo_map.controls
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TempoMap {
    ppq: u16,
    segments: Vec<Segment>,
    meters: Vec<meter::Meter>,
    // Share the immutable source timeline between document projections.
    controls: Arc<Vec<Control>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Segment {
    tick: u64,
    /// Absolute time in microseconds multiplied by PPQ. Fractional time
    /// crosses every segment boundary without rounding.
    numerator: u128,
    us_per_quarter: u32,
}

impl TempoMap {
    fn new(ppq: u16) -> Self {
        Self {
            ppq,
            meters: Vec::new(),
            controls: Arc::default(),
            segments: vec![Segment {
                tick: 0,
                numerator: 0,
                us_per_quarter: 500_000,
            }],
        }
    }

    fn segment(&self, tick: u64) -> &Segment {
        // The map always begins at tick zero and all ticks are unsigned.
        let index = self.segments.partition_point(|s| s.tick <= tick);
        &self.segments[index - 1]
    }

    fn numerator(&self, tick: u64) -> u128 {
        let s = self.segment(tick);
        // A u64 score length times a 24-bit tempo fits in 88 bits.
        s.numerator + u128::from(tick - s.tick) * u128::from(s.us_per_quarter)
    }

    fn change(&mut self, tick: u64, us_per_quarter: u32) {
        // Called only in chronological order. The last tempo at a tick wins.
        let numerator = self.numerator(tick);
        if let Some(last) = self.segments.last_mut() {
            if last.tick == tick {
                last.us_per_quarter = us_per_quarter;
                return;
            }
        }
        self.segments.push(Segment {
            tick,
            numerator,
            us_per_quarter,
        });
    }

    /// Effective tempo segments, including the initial SMF default at tick
    /// zero when no Set Tempo was supplied there. Values are µs per quarter.
    pub fn changes(&self) -> impl ExactSizeIterator<Item = (u64, u32)> + '_ {
        self.segments.iter().map(|s| (s.tick, s.us_per_quarter))
    }

    pub fn us_per_quarter_at(&self, tick: u64) -> u32 {
        self.segment(tick).us_per_quarter
    }

    /// Floor the absolute position once. A value past u64 is not representable.
    pub fn tick_to_us(&self, tick: u64) -> Option<u64> {
        u64::try_from(self.numerator(tick) / u128::from(self.ppq)).ok()
    }

    /// Convert directly to an absolute frame, without truncating to whole
    /// microseconds first. Returns None for a zero rate or a result past u64.
    pub fn tick_to_frame(&self, tick: u64, sample_rate: u32) -> Option<u64> {
        if sample_rate == 0 {
            return None;
        }
        let scaled = self.numerator(tick).checked_mul(u128::from(sample_rate))?;
        u64::try_from(scaled / (u128::from(self.ppq) * 1_000_000)).ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    port: u8,
    channel: u8,
    pitch: u8,
}

enum Message {
    Tempo(u32),
    Meter(meter::Signature),
    Attack(Key, u8),
    Release(Key, u8),
    Control(u8, u8, ControlMessage),
}

struct Event {
    tick: u64,
    offset: usize,
    end_offset: usize,
    id: NoteId,
    message: Message,
}

/// Parse a complete SMF byte slice. Running status is local to each track.
/// Notes are in attack order, with same-key overlaps released FIFO across
/// tracks on the same MIDI port and channel.
pub fn parse(bytes: &[u8]) -> Result<Song, Error> {
    decode(bytes, None)
}

// Capture attack and release identities only for an editable document.
// Lightweight callers keep the original Song and Note layout.
fn decode(bytes: &[u8], mut provenance: Option<&mut Vec<editor::Pair>>) -> Result<Song, Error> {
    let mut input = reader::read(bytes)?;
    input.events.sort_unstable_by_key(|e| (e.tick, e.offset));
    let mut tempo_map = TempoMap::new(input.ppq);
    let mut notes = Vec::with_capacity(input.attacks);
    let mut controls = Vec::new();
    let mut releases = 0;
    let mut active: BTreeMap<Key, VecDeque<(usize, usize)>> = BTreeMap::new();

    for event in input.events {
        let at = tempo_map
            .tick_to_us(event.tick)
            .ok_or_else(|| Error::at(event.offset, "timestamp overflow"))?;
        match event.message {
            Message::Control(port, channel, message) => controls.push(Control {
                tick: event.tick,
                prior_releases: releases,
                port,
                channel,
                message,
            }),
            Message::Tempo(value) => tempo_map.change(event.tick, value),
            Message::Meter(signature) => {
                if input.meters_valid {
                    tempo_map.change_meter(event.tick, signature);
                }
            }
            Message::Attack(key, velocity) => {
                active
                    .entry(key)
                    .or_default()
                    .push_back((notes.len(), event.offset));
                if let Some(pairs) = provenance.as_deref_mut() {
                    let on = editor::EventRef {
                        id: event.id,
                        bytes: event.offset..event.end_offset,
                    };
                    pairs.push(editor::Pair {
                        on: on.clone(),
                        off: on,
                    });
                }
                notes.push(Note {
                    pitch: key.pitch,
                    velocity,
                    release_velocity: 0,
                    release_order: 0,
                    channel: key.channel,
                    track: event.id.track,
                    port: key.port,
                    start_tick: event.tick,
                    end_tick: event.tick,
                    start_us: at,
                    end_us: at,
                });
            }
            Message::Release(key, velocity) => {
                let queue = active
                    .get_mut(&key)
                    .ok_or_else(|| Error::at(event.offset, "note off without note on"))?;
                let (index, _) = queue
                    .pop_front()
                    .ok_or_else(|| Error::at(event.offset, "note off without note on"))?;
                if let Some(pairs) = provenance.as_deref_mut() {
                    pairs[index].off = editor::EventRef {
                        id: event.id,
                        bytes: event.offset..event.end_offset,
                    };
                }
                notes[index].release_velocity = velocity;
                notes[index].release_order = releases;
                releases += 1;
                notes[index].end_tick = event.tick;
                notes[index].end_us = at;
                if queue.is_empty() {
                    active.remove(&key);
                }
            }
        }
    }
    if let Some(offset) = active.values().filter_map(|q| q.front().map(|v| v.1)).min() {
        return Err(Error::at(offset, "unterminated note"));
    }
    let duration_us = tempo_map
        .tick_to_us(input.end_tick)
        .ok_or_else(|| Error::at(bytes.len(), "duration overflow"))?;
    tempo_map.controls = Arc::new(controls);
    Ok(Song {
        format: input.format,
        track_count: input.track_count,
        ppq: input.ppq,
        duration_ticks: input.end_tick,
        duration_us,
        notes,
        tempo_map,
    })
}
