//! SMF 0/1 import/export, source provenance and reversible edits.
//!
//! Use [parse] for lightweight playback, or [Project] to retain the source.
//! Both use key durations before pedal tails, with percussion on channel 9.
//! Simultaneous events follow file order, including the order of track chunks.
//! Invalid or unpaired events fail the import before any song is returned.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, VecDeque, btree_map::Entry};
use std::fmt;
use std::sync::Arc;

pub mod archive;
mod bookmarks;
pub mod deflate;
mod editor;
pub mod legacy;
pub mod legacy_export;
pub mod legacy_stream;
mod meter;
pub mod midi_export;
pub mod mix;
pub mod notation;
pub mod project_file;
mod reader;
mod song_identity;
pub mod take;
pub mod tracks;

pub use bookmarks::Bookmarks;
pub use editor::{Edit, NoteId, Project, ProjectSnapshot, SourceInfo};
pub use meter::Bar;
pub use song_identity::SongIdentity;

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
    /// Zero-based attack order in the merged source, preserved across edits
    /// and stem splits. Orders same-tick program changes and pedal captures.
    pub attack_order: u32,
    /// Exact ordinal among retained merged source events. Together with the
    /// tick this orders attacks, releases and all channel messages without
    /// imposing an artificial note-off-before-note-on rule.
    pub attack_event_order: u32,
    /// Number of earlier note-offs in the merged source. Preserved across
    /// edits and stem splits to order same-tick pedal changes and releases.
    pub release_order: u32,
    /// Matching release's ordinal in the same stream as attack_event_order.
    pub release_event_order: u32,
    /// Zero-based channel and track of the attack.
    pub channel: u8,
    pub track: u16,
    pub port: u8,
    pub start_tick: u64,
    pub end_tick: u64,
    pub start_us: u64,
    pub end_us: u64,
}

/// Channel automation, in source order within each tick. Both the SMF port
/// number and the channel are part of the route, independently of track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Control {
    pub tick: u64,
    /// Exact ordinal in the same merged stream as each note endpoint.
    pub event_order: u32,
    pub port: u8,
    pub channel: u8,
    /// Apply before an attack at this tick when this value is less than or
    /// equal to that note's zero-based attack order.
    pub prior_attacks: u32,
    /// Apply this event before a note-off at this tick if this value
    /// is less than or equal to that note's zero-based release order.
    pub prior_releases: u32,
    pub message: ControlMessage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlMessage {
    Change(u8, u8),
    PitchBend(u16),
    Program(u8),
    ChannelPressure(u8),
    PolyPressure(u8, u8),
}

impl Song {
    pub fn controls(&self) -> &[Control] {
        &self.tempo_map.controls
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TempoMap {
    ppq: u16,
    // A projection can move notes but never edits the archived maps.
    segments: Arc<Vec<Segment>>,
    meters: Arc<Vec<meter::Meter>>,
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
            meters: Arc::default(),
            controls: Arc::default(),
            segments: Arc::new(vec![Segment {
                tick: 0,
                numerator: 0,
                us_per_quarter: 500_000,
            }]),
        }
    }

    fn segment(&self, tick: u64) -> &Segment {
        // Sequential decoding always queries the current tempo. Only
        // random access to earlier segments needs the binary search.
        let last = self.segments.last().unwrap();
        if tick >= last.tick {
            return last;
        }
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
        let segments = Arc::make_mut(&mut self.segments);
        let last = segments.last_mut().unwrap();
        if last.tick == tick {
            last.us_per_quarter = us_per_quarter;
            return;
        }
        segments.push(Segment {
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

    /// Original MIDI import rounds absolute endpoints to microseconds before
    /// subtracting their millisecond values. Keep the transport clock separate.
    pub fn legacy_millis(&self, tick: u64) -> Option<f64> {
        let ppq = u128::from(self.ppq);
        let value = self.numerator(tick);
        let us = value / ppq;
        let twice = (value % ppq) * 2;
        let round_up = twice > ppq || (twice == ppq && us % 2 == 1);
        let endpoint = u64::try_from(us + u128::from(round_up)).ok()?;
        Some(endpoint as f64 / 1000.0)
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

// Byte positions and note indices are bounded before collection.
const _: () = assert!(MAX_FILE_BYTES <= u32::MAX as usize);
const _: () = assert!(MAX_NOTES <= u32::MAX as usize);
const _: () = assert!(MAX_EVENTS <= u32::MAX as usize);

struct Event {
    tick: u64,
    offset: u32,
    end_offset: u32,
    id: NoteId,
    message: Message,
}

#[derive(Clone, Copy)]
struct Pending {
    index: u32,
    offset: u32,
}

// Keep the first attack inline. Most keys never overlap, so those keys
// do not allocate a FIFO buffer on every press.
struct Active {
    first: Pending,
    rest: VecDeque<Pending>,
}

/// Parse a complete SMF byte slice. Running status is local to each track.
/// Notes are in attack order, with same-key overlaps released FIFO across
/// tracks on the same MIDI port and channel.
pub fn parse(bytes: &[u8]) -> Result<Song, Error> {
    decode(bytes, None)
}

/// Validate a retained source SMF without constructing a playable note model.
///
/// This checks the same bounded chunks, track endings, event encodings and
/// message data as the ordinary importer. It deliberately does not require
/// paired note attacks/releases: an archived original may contain a redundant
/// release or an unfinished note. Its bytes remain untouched. Use [`parse`]
/// or [`Project`] when the caller needs a playable or editable score.
pub fn validate_source_smf(bytes: &[u8]) -> Result<(), Error> {
    reader::inspect(bytes, |_, _, _| Ok(()))
}

// Capture attack and release identities only for an editable document.
// Lightweight callers keep the original Song and Note layout.
fn decode(bytes: &[u8], mut provenance: Option<&mut Vec<editor::Pair>>) -> Result<Song, Error> {
    let mut input = reader::read(bytes)?;
    // Delta times cannot go backwards inside one validated track.
    if input.track_count > 1 {
        input.events.sort_unstable_by_key(|e| (e.tick, e.offset));
    }
    if let Some(pairs) = provenance.as_deref_mut() {
        pairs.reserve_exact(input.attacks);
    }
    let mut tempo_map = TempoMap::new(input.ppq);
    let mut notes = Vec::with_capacity(input.attacks);
    let mut controls = Vec::new();
    let mut releases = 0;
    let mut active: BTreeMap<Key, Active> = BTreeMap::new();

    for (event_order, event) in input.events.into_iter().enumerate() {
        let event_order = event_order as u32;
        let offset = event.offset as usize;
        let at = tempo_map
            .tick_to_us(event.tick)
            .ok_or_else(|| Error::at(offset, "timestamp overflow"))?;
        match event.message {
            Message::Control(port, channel, message) => controls.push(Control {
                tick: event.tick,
                event_order,
                prior_attacks: notes.len() as u32,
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
                let pending = Pending {
                    index: notes.len() as u32,
                    offset: event.offset,
                };
                match active.entry(key) {
                    Entry::Vacant(slot) => {
                        slot.insert(Active {
                            first: pending,
                            rest: VecDeque::new(),
                        });
                    }
                    Entry::Occupied(mut slot) => slot.get_mut().rest.push_back(pending),
                }
                if let Some(pairs) = provenance.as_deref_mut() {
                    let on = editor::EventRef {
                        id: event.id,
                        bytes: offset..event.end_offset as usize,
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
                    attack_order: pending.index,
                    attack_event_order: event_order,
                    release_order: 0,
                    release_event_order: 0,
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
                let Entry::Occupied(mut slot) = active.entry(key) else {
                    return Err(Error::at(offset, "note off without note on"));
                };
                let queue = slot.get_mut();
                let index = queue.first.index as usize;
                if let Some(next) = queue.rest.pop_front() {
                    queue.first = next;
                } else {
                    slot.remove();
                }
                if let Some(pairs) = provenance.as_deref_mut() {
                    pairs[index].off = editor::EventRef {
                        id: event.id,
                        bytes: offset..event.end_offset as usize,
                    };
                }
                notes[index].release_velocity = velocity;
                notes[index].release_order = releases;
                notes[index].release_event_order = event_order;
                releases += 1;
                notes[index].end_tick = event.tick;
                notes[index].end_us = at;
            }
        }
    }
    if let Some(offset) = active.values().map(|q| q.first.offset).min() {
        return Err(Error::at(offset as usize, "unterminated note"));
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

#[cfg(test)]
mod decode_tests {
    use super::*;

    #[test]
    fn bounded_import_records_and_shared_maps() {
        assert!(size_of::<Event>() <= 32);
        assert_eq!(size_of::<Pending>(), 8);
        let mut map = TempoMap::new(480);
        map.change(480, 1_000_000);
        let signature = meter::Signature::read(&[4, 2, 24, 8]).unwrap();
        map.change_meter(0, signature);
        let mut view = map.clone();
        assert!(Arc::ptr_eq(&map.segments, &view.segments));
        assert!(Arc::ptr_eq(&map.meters, &view.meters));
        view.change(480, 250_000);
        let other = meter::Signature::read(&[3, 2, 24, 8]).unwrap();
        view.change_meter(0, other);
        assert_eq!(map.tick_to_frame(960, 48_000), Some(72_000));
        assert_eq!(view.tick_to_frame(960, 48_000), Some(36_000));
        assert_eq!(map.bar_beat(1440), Some((1, 4)));
        assert_eq!(view.bar_beat(1440), Some((2, 1)));
    }

    fn source_smf(events: &[u8]) -> Vec<u8> {
        let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
        bytes.extend_from_slice(&(events.len() as u32).to_be_bytes());
        bytes.extend_from_slice(events);
        bytes
    }

    #[test]
    fn source_smf_validation_retains_unpaired_messages_without_accepting_a_playable_song() {
        for events in [
            &[0, 0x80, 60, 0, 0, 0xff, 0x2f, 0][..],
            &[0, 0x90, 60, 80, 0, 0xff, 0x2f, 0][..],
        ] {
            let bytes = source_smf(events);
            let before = bytes.clone();
            assert!(validate_source_smf(&bytes).is_ok());
            assert!(parse(&bytes).is_err());
            assert!(Project::new(&bytes).is_err());
            assert_eq!(bytes, before);
        }
    }

    #[test]
    fn source_smf_validation_keeps_chunk_message_end_and_limit_refusals() {
        for events in [
            &[0, 0x80, 0x80, 0, 0, 0xff, 0x2f, 0][..],
            &[0, 0x90, 60][..],
            &[0, 0xff, 0x2f, 1, 0][..],
            &[0, 0x80, 60, 0][..],
            &[0x80, 0x80, 0x80, 0x80, 0, 0xff, 0x2f, 0][..],
        ] {
            assert!(validate_source_smf(&source_smf(events)).is_err());
        }
        let valid = source_smf(&[0, 0xff, 0x2f, 0]);
        for (offset, value) in [(0, b'X'), (11, 0), (8, 0xff), (12, 0x80), (21, 0xff)] {
            let mut bytes = valid.clone();
            bytes[offset] = value;
            assert!(validate_source_smf(&bytes).is_err());
        }
        let oversized = vec![0; MAX_FILE_BYTES + 1];
        assert_eq!(
            validate_source_smf(&oversized).unwrap_err().reason,
            "file size limit"
        );
    }
}
