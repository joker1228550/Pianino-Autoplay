//! Export the applied SMF document, retaining its channel automation and
//! opaque source events. This is separate from the piano/game projection.
//!
//! Source bytes, edit history, bookmarks and mixer slots remain untouched.
//! Note edits and the current mixer are resolved by `Project` before writing.
//! A standard MIDI file cannot identify independently overlapping instances
//! of the same key: edits that break its FIFO release order are refused.

use crate::{MAX_EVENTS, MAX_FILE_BYTES, Note, NoteId, Project, reader};
use std::{
    collections::{BTreeMap, VecDeque},
    fmt,
    sync::atomic::{AtomicBool, Ordering},
};

const GAP: u64 = (1 << 28) - 1;
const MAP: &[u8] = b"\x7dPNTR01";
const TAKE: &[u8] = b"\x7dPNTK01";
const VISITOR_FAILURE: &str = "MIDI export refused";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    NotMidi,
    Cancelled,
    SizeLimit,
    EventLimit,
    InvalidSource(&'static str),
    NoteOrder(NoteId),
    SimultaneousAutomation { track: u16, tick: u64 },
    ChannelPrefix { track: u16, tick: u64 },
    SplitSysEx { track: u16, tick: u64 },
    RecordedTake,
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotMidi => f.write_str(
                "MIDI с правками требует исходный SMF. Для документа нот выберите его архивный MIDI-поток или отдельный игровой экспорт.",
            ),
            Self::Cancelled => f.write_str("Экспорт MIDI отменён."),
            Self::SizeLimit => f.write_str("Результат MIDI превышает предел 32 МиБ."),
            Self::EventLimit => f.write_str(
                "Для точного MIDI требуется больше миллиона событий. Уменьшите перенос времени или размер документа.",
            ),
            Self::InvalidSource(reason) => write!(f, "Не удалось сохранить полный MIDI: {reason}"),
            Self::NoteOrder(id) => write!(
                f,
                "Правки меняют порядок отпускания совпадающих нот на одном MIDI-порту и канале (дорожка {}, событие {}). SMF не различает такие голоса. Измените длительности или сохраните проект .pianino.",
                id.track + 1,
                id.ordinal + 1,
            ),
            Self::SimultaneousAutomation { track, tick } => write!(
                f,
                "Перенос на тик {tick} меняет порядок ноты и MIDI-автоматики между дорожками (дорожка {}). С прежними дорожками этот порядок не представим. Разнесите события по времени или сохраните проект .pianino.",
                track + 1,
            ),
            Self::ChannelPrefix { track, tick } => write!(
                f,
                "Правки убирают сброс MIDI Channel Prefix перед событием на тике {tick} дорожки {}. Такой сброс требует дополнительного канального сообщения; полный экспорт не добавляет его произвольно. Сохраните проект .pianino.",
                track + 1,
            ),
            Self::SplitSysEx { track, tick } => write!(
                f,
                "Перенос на тик {tick} меняет положение ноты внутри разделённого SysEx на дорожке {}. Завершите перенос вне SysEx или сохраните проект .pianino.",
                track + 1,
            ),
            Self::RecordedTake => f.write_str(
                "Правки изменяют записанный дубль с метаданными PNTK01. Его свидетельство записи нельзя выдать за изменённый дубль. Сохраните проект .pianino или точную копию исходного MIDI.",
            ),
        }
    }
}

impl std::error::Error for ExportError {}

impl Project {
    /// A complete applied SMF 0/1, with source tempo, track/channel routing,
    /// controllers, program changes, metadata and SysEx retained. Project-only
    /// history/bookmarks/unused mixer slots are not SMF data; save `.pianino`
    /// to preserve them. No file is opened or changed by this method.
    pub fn export_midi(&self) -> Result<Vec<u8>, ExportError> {
        encode(self, &|| false)
    }

    /// The same transaction with bounded cancellation checkpoints during
    /// collection, ordering and writing. Cancellation returns no partial MIDI.
    pub fn export_midi_cancellable(&self, cancel: &AtomicBool) -> Result<Vec<u8>, ExportError> {
        encode(self, &|| cancel.load(Ordering::Relaxed))
    }
}

fn checkpoint(cancel: &impl Fn() -> bool) -> Result<(), ExportError> {
    if cancel() {
        Err(ExportError::Cancelled)
    } else {
        Ok(())
    }
}

struct Endpoint<'a> {
    owner: NoteId,
    note: &'a Note,
    attack: bool,
    included: bool,
}

enum Body<'a> {
    Channel([u8; 3]),
    Source {
        bytes: &'a [u8],
        port: Option<u8>,
        prefix: Option<u8>,
        sysex: bool,
    },
    Map,
}

struct Event<'a> {
    tick: u64,
    source_tick: u64,
    id: NoteId,
    port: u8,
    prefix: Option<u8>,
    sysex_open: bool,
    body: Body<'a>,
    note: Option<(NoteId, bool)>,
    code: Option<[u8; 2]>,
}

#[derive(Default)]
struct Track<'a> {
    events: Vec<Event<'a>>,
    end: u64,
    prefix: Option<u8>,
    sysex_open: bool,
}

struct Collector<'a> {
    tracks: Vec<Track<'a>>,
    endpoints: BTreeMap<NoteId, Endpoint<'a>>,
    mapping: Option<&'a [u8]>,
    channel_started: bool,
    format: u16,
}

impl<'a> Collector<'a> {
    fn new(project: &'a Project, cancel: &impl Fn() -> bool) -> Result<Self, ExportError> {
        let mut endpoints = BTreeMap::new();
        for &owner in project.ids() {
            checkpoint(cancel)?;
            let info = project
                .info(owner)
                .ok_or(ExportError::InvalidSource("нет исходной ноты"))?;
            for (id, attack) in [(owner, true), (info.release, false)] {
                if endpoints
                    .insert(
                        id,
                        Endpoint {
                            owner,
                            note: &info.edited,
                            attack,
                            included: info.index.is_some(),
                        },
                    )
                    .is_some()
                {
                    return Err(ExportError::InvalidSource(
                        "повторная принадлежность MIDI-события",
                    ));
                }
            }
        }
        Ok(Self {
            tracks: (0..project.original().track_count)
                .map(|_| Track::default())
                .collect(),
            endpoints,
            mapping: None,
            channel_started: false,
            format: project.original().format,
        })
    }

    fn visit(&mut self, raw: reader::RawEvent<'a>) -> Result<(), ExportError> {
        let track = &mut self.tracks[usize::from(raw.id.track)];
        let prefix = track.prefix;
        let sysex_open = track.sysex_open;
        let mut tick = raw.tick;
        let mut note = None;
        let mut code = None;
        let body = match raw.message {
            reader::RawMessage::Meta(0x2f, _) => {
                track.end = raw.tick;
                return Ok(());
            }
            reader::RawMessage::Meta(0x7f, data) if data.starts_with(TAKE) => {
                return Err(ExportError::RecordedTake);
            }
            reader::RawMessage::Meta(0x7f, data) if data.starts_with(MAP) => {
                let data = &data[MAP.len()..];
                if self.format != 0
                    || raw.tick != 0
                    || self.channel_started
                    || self.mapping.is_some()
                    || data.is_empty()
                    || data.len() % 2 != 0
                {
                    return Err(ExportError::InvalidSource(
                        "повреждена карта дорожек PNTR01",
                    ));
                }
                self.mapping = Some(data);
                Body::Map
            }
            reader::RawMessage::Channel(mut data) => {
                // Every original channel event terminates Channel Prefix,
                // even when the applied note is excluded from the output.
                track.prefix = None;
                self.channel_started = true;
                if let Some(mapping) = &mut self.mapping {
                    let Some((pair, remaining)) = mapping.split_first_chunk::<2>() else {
                        return Err(ExportError::InvalidSource("неполная карта дорожек PNTR01"));
                    };
                    if pair.iter().any(|&v| v > 127)
                        || (u16::from(pair[0]) << 7 | u16::from(pair[1])) > 10_000
                    {
                        return Err(ExportError::InvalidSource("неверный номер дорожки PNTR01"));
                    }
                    code = Some(*pair);
                    *mapping = remaining;
                }
                if matches!(data[0] & 0xf0, 0x80 | 0x90) {
                    let endpoint = self
                        .endpoints
                        .remove(&raw.id)
                        .ok_or(ExportError::InvalidSource("не найдена принадлежность ноты"))?;
                    if !endpoint.included {
                        return Ok(());
                    }
                    tick = if endpoint.attack {
                        endpoint.note.start_tick
                    } else {
                        endpoint.note.end_tick
                    };
                    data[1] = endpoint.note.pitch;
                    data[2] = if endpoint.attack {
                        endpoint.note.velocity
                    } else if data[0] & 0xf0 == 0x90 {
                        0
                    } else {
                        endpoint.note.release_velocity
                    };
                    note = Some((endpoint.owner, endpoint.attack));
                }
                Body::Channel(data)
            }
            reader::RawMessage::Meta(kind, data) => {
                let prefix = if kind == 0x20 {
                    if data.len() != 1 || data[0] > 15 {
                        return Err(ExportError::InvalidSource("неверный MIDI Channel Prefix"));
                    }
                    track.prefix = Some(data[0]);
                    Some(data[0])
                } else {
                    None
                };
                Body::Source {
                    bytes: raw.bytes,
                    port: (kind == 0x21).then(|| data[0]),
                    prefix,
                    sysex: false,
                }
            }
            reader::RawMessage::SysEx => {
                track.sysex_open = sysex_after(raw.bytes, track.sysex_open);
                Body::Source {
                    bytes: raw.bytes,
                    port: None,
                    prefix: None,
                    sysex: true,
                }
            }
        };
        track.events.push(Event {
            tick,
            source_tick: raw.tick,
            id: raw.id,
            port: raw.port,
            prefix,
            sysex_open,
            body,
            note,
            code,
        });
        Ok(())
    }

    fn finish(mut self, cancel: &impl Fn() -> bool) -> Result<Vec<Track<'a>>, ExportError> {
        if !self.endpoints.is_empty() || self.mapping.is_some_and(|remaining| !remaining.is_empty())
        {
            return Err(ExportError::InvalidSource(
                "исходные события не совпадают с проектом",
            ));
        }
        for track in &mut self.tracks {
            checkpoint(cancel)?;
            track.events.sort_unstable_by_key(|e| (e.tick, e.id));
            if let Some(event) = track.events.last() {
                track.end = track.end.max(event.tick);
            }
        }
        check_order(&self.tracks, cancel)?;
        Ok(self.tracks)
    }
}

fn sysex_after(bytes: &[u8], open: bool) -> bool {
    (bytes[0] == 0xf0 || open) && bytes.last() != Some(&0xf7)
}

/// A moved endpoint retains its source order relative to same-tick channel
/// automation. Across tracks, SMF file order can no longer express every such
/// order. Notes with independent keys need not be rejected merely for a tie.
#[derive(Default)]
struct Boundary {
    tick: u64,
    note: Option<(u64, NoteId)>,
    control: Option<(u64, NoteId)>,
}

impl Boundary {
    fn visit(&mut self, event: &Event<'_>, control: bool) -> Result<(), ExportError> {
        if self.tick != event.tick {
            *self = Self {
                tick: event.tick,
                ..Self::default()
            };
        }
        let source = (event.source_tick, event.id);
        let wrong = if control {
            self.note.is_some_and(|before| before > source)
        } else {
            self.control.is_some_and(|before| before > source)
        };
        if wrong {
            return Err(ExportError::SimultaneousAutomation {
                track: event.id.track,
                tick: event.tick,
            });
        }
        if control {
            self.control = Some(self.control.map_or(source, |old| old.max(source)));
        } else {
            self.note = Some(self.note.map_or(source, |old| old.max(source)));
        }
        Ok(())
    }
}

fn check_order(tracks: &[Track<'_>], cancel: &impl Fn() -> bool) -> Result<(), ExportError> {
    let mut events: Vec<_> = tracks.iter().flat_map(|track| &track.events).collect();
    checkpoint(cancel)?;
    events.sort_unstable_by_key(|e| (e.tick, e.id));
    checkpoint(cancel)?;
    let mut channels = BTreeMap::<(u8, u8), Boundary>::new();
    let mut ports = BTreeMap::<u8, Boundary>::new();
    let mut active = BTreeMap::<(u8, u8, u8), VecDeque<NoteId>>::new();
    for event in events {
        checkpoint(cancel)?;
        match event.body {
            Body::Channel(data) => {
                channels
                    .entry((event.port, data[0] & 15))
                    .or_default()
                    .visit(event, event.note.is_none())?;
                if let Some((owner, attack)) = event.note {
                    ports.entry(event.port).or_default().visit(event, false)?;
                    let key = (event.port, data[0] & 15, data[1]);
                    if attack {
                        active.entry(key).or_default().push_back(owner);
                    } else {
                        let queue = active.get_mut(&key).ok_or(ExportError::NoteOrder(owner))?;
                        if queue.pop_front() != Some(owner) {
                            return Err(ExportError::NoteOrder(owner));
                        }
                        if queue.is_empty() {
                            active.remove(&key);
                        }
                    }
                }
            }
            Body::Source { sysex: true, .. } => {
                ports.entry(event.port).or_default().visit(event, true)?;
            }
            _ => {}
        }
    }
    if let Some(owner) = active.values().find_map(|queue| queue.front()) {
        return Err(ExportError::NoteOrder(*owner));
    }
    Ok(())
}

struct Writer<'a, C> {
    bytes: Vec<u8>,
    events: usize,
    cancel: &'a C,
}

impl<C: Fn() -> bool> Writer<'_, C> {
    fn append(&mut self, bytes: &[u8]) -> Result<(), ExportError> {
        if bytes.len() > MAX_FILE_BYTES.saturating_sub(self.bytes.len()) {
            return Err(ExportError::SizeLimit);
        }
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    fn vlq(&mut self, value: u64) -> Result<(), ExportError> {
        let mut data = [0; 4];
        let mut start = 3;
        data[start] = value as u8 & 127;
        let mut value = value >> 7;
        while value != 0 {
            start -= 1;
            data[start] = (value as u8 & 127) | 0x80;
            value >>= 7;
        }
        self.append(&data[start..])
    }

    fn event(&mut self, cursor: &mut u64, tick: u64, bytes: &[u8]) -> Result<(), ExportError> {
        checkpoint(self.cancel)?;
        let mut delta = tick
            .checked_sub(*cursor)
            .ok_or(ExportError::InvalidSource("время событий идёт назад"))?;
        let required = delta.saturating_sub(1) / GAP + 1;
        if required > (MAX_EVENTS - self.events) as u64 {
            return Err(ExportError::EventLimit);
        }
        self.events += required as usize;
        while delta > GAP {
            checkpoint(self.cancel)?;
            self.vlq(GAP)?;
            self.append(&[0xff, 1, 0])?;
            delta -= GAP;
        }
        self.vlq(delta)?;
        self.append(bytes)?;
        *cursor = tick;
        Ok(())
    }

    fn track(&mut self, track: &Track<'_>, mapping: &[u8]) -> Result<(), ExportError> {
        self.append(b"MTrk\0\0\0\0")?;
        let start = self.bytes.len();
        let mut cursor = 0;
        let mut port = 0;
        let mut prefix = None;
        let mut sysex_open = false;
        for event in &track.events {
            if matches!(event.body, Body::Map) && mapping.is_empty() {
                // A map with no remaining channel messages has no entries and
                // cannot retain a valid PNTR01 scope. There is no voice to map.
                continue;
            }
            if port != event.port {
                self.event(&mut cursor, event.tick, &[0xff, 0x21, 1, event.port])?;
                port = event.port;
            }
            if !matches!(
                event.body,
                Body::Channel(_)
                    | Body::Source {
                        prefix: Some(_),
                        ..
                    }
            ) && prefix != event.prefix
            {
                let Some(channel) = event.prefix else {
                    return Err(ExportError::ChannelPrefix {
                        track: event.id.track,
                        tick: event.tick,
                    });
                };
                self.event(&mut cursor, event.tick, &[0xff, 0x20, 1, channel])?;
                prefix = Some(channel);
            }
            match &event.body {
                Body::Channel(data) => {
                    if sysex_open != event.sysex_open {
                        return Err(ExportError::SplitSysEx {
                            track: event.id.track,
                            tick: event.tick,
                        });
                    }
                    let len = if matches!(data[0] & 0xf0, 0xc0 | 0xd0) {
                        2
                    } else {
                        3
                    };
                    self.event(&mut cursor, event.tick, &data[..len])?;
                    prefix = None;
                }
                Body::Source {
                    bytes,
                    port: change,
                    prefix: next_prefix,
                    sysex,
                } => {
                    self.event(&mut cursor, event.tick, bytes)?;
                    if let Some(next) = change {
                        port = *next;
                    }
                    if next_prefix.is_some() {
                        prefix = *next_prefix;
                    }
                    if *sysex {
                        sysex_open = sysex_after(bytes, sysex_open);
                    }
                }
                Body::Map => self.event(&mut cursor, event.tick, mapping)?,
            }
        }
        self.event(&mut cursor, track.end, &[0xff, 0x2f, 0])?;
        let length = (self.bytes.len() - start) as u32;
        self.bytes[start - 4..start].copy_from_slice(&length.to_be_bytes());
        Ok(())
    }
}

fn mapping(tracks: &[Track<'_>]) -> Vec<u8> {
    if !tracks
        .iter()
        .flat_map(|track| &track.events)
        .any(|e| matches!(e.body, Body::Map))
    {
        return Vec::new();
    }
    let codes: Vec<_> = tracks
        .iter()
        .flat_map(|track| &track.events)
        .filter_map(|event| event.code)
        .flatten()
        .collect();
    let length = MAP.len() + codes.len();
    if codes.is_empty() {
        return Vec::new();
    }
    let mut output = vec![0xff, 0x7f];
    for shift in [21, 14, 7] {
        if length >= (1 << shift) {
            output.push(0x80 | ((length >> shift) as u8 & 127));
        }
    }
    output.push(length as u8 & 127);
    output.extend(MAP);
    output.extend(codes);
    output
}

fn encode(project: &Project, cancel: &impl Fn() -> bool) -> Result<Vec<u8>, ExportError> {
    checkpoint(cancel)?;
    if project.sheet().is_some() {
        return Err(ExportError::NotMidi);
    }
    if project.song() == project.original() {
        let output = project.bytes().to_vec();
        checkpoint(cancel)?;
        return Ok(output);
    }
    let mut collector = Collector::new(project, cancel)?;
    let mut fault = None;
    let result = reader::inspect_raw(project.bytes(), |event| {
        checkpoint(cancel)
            .and_then(|()| collector.visit(event))
            .map_err(|error| {
                fault = Some(error);
                VISITOR_FAILURE
            })
    });
    if let Err(error) = result {
        return Err(fault.unwrap_or(ExportError::InvalidSource(error.reason)));
    }
    let tracks = collector.finish(cancel)?;
    let map = mapping(&tracks);
    checkpoint(cancel)?;
    let mut writer = Writer {
        bytes: Vec::with_capacity(project.bytes().len()),
        events: 0,
        cancel,
    };
    // The full scanner has already validated these chunk boundaries. Keep the
    // header extension and unknown complete chunks byte-for-byte in their place.
    let mut remaining = project.bytes();
    let mut track = 0;
    while !remaining.is_empty() {
        checkpoint(cancel)?;
        let size = u32::from_be_bytes(remaining[4..8].try_into().unwrap()) as usize + 8;
        let (chunk, next) = remaining.split_at(size);
        if &chunk[..4] == b"MTrk" {
            writer.track(&tracks[track], &map)?;
            track += 1;
        } else {
            writer.append(chunk)?;
        }
        remaining = next;
    }
    checkpoint(cancel)?;
    Ok(writer.bytes)
}

#[cfg(test)]
mod tests;
