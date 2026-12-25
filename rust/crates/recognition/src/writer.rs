//! SMF export of model output only. User-supplied MIDI remains an archive.
//! Both formats use the source clock, not a beat grid or tempo estimate.
use crate::Note;
use std::{collections::BTreeMap, sync::atomic::AtomicBool};

pub const PPQ: u16 = 4800;
pub const TICKS_PER_SECOND: u32 = 9600;
const TEMPO: &[u8] = b"\0\xff\x51\x03\x07\xa1\x20"; // 500,000 µs/quarter
const MAX_SECONDS: f64 = 1800.0;
const MAX_BASIC: usize = 100_000;
const MAX_DETTATO: usize = 200_000;
// Keep the existing nine-port envelope; reserve channel 9 for drums.
const MAX_FIFO_ROUTES: usize = 135;
const MELODIC: [u8; 15] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14, 15];

/// A resolved Dettato note. Program numbers are zero-based GM indices.
/// The first row of each group supplies its track name, as in 3.18.7.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InstrumentNote<'a> {
    pub note: Note,
    pub program: u8,
    pub drum: bool,
    pub name: Option<&'a str>,
}

#[derive(Debug)]
pub struct Dettato {
    /// Complete transcription, including all MIDI ports and percussion.
    pub transcription: Vec<u8>,
    /// Separate piano-only SMF when the melody spans multiple MIDI ports.
    pub studio: Option<Vec<u8>>,
    pub merged_unisons: usize,
    pub melodic_notes: usize,
    /// One mask per original MIDI port. Bit 9 on port 0 denotes drums.
    pub channel_masks: Vec<u16>,
}

impl Dettato {
    /// The preview cannot play drums. Parse the projection if present or
    /// filter a transient song only. A drum-only result is still exportable.
    pub fn studio_song(&self) -> Result<Option<pianino_midi::Song>, pianino_midi::Error> {
        let bytes = self.studio.as_deref().unwrap_or(&self.transcription);
        let mut song = pianino_midi::parse(bytes)?;
        song.notes.retain(|n| n.channel != 9);
        Ok((!song.notes.is_empty()).then_some(song))
    }
}

fn ticks(seconds: f64) -> u32 {
    (seconds * f64::from(TICKS_PER_SECOND)).round_ties_even() as u32
}

fn limit(duration: f64, count: usize, max: usize) -> Result<u32, String> {
    if !(0.0..=MAX_SECONDS).contains(&duration) {
        return Err("Длительность фрагмента должна быть в пределах 30 минут".into());
    }
    if count > max {
        return Err("Слишком много нот. Выберите более короткий фрагмент".into());
    }
    Ok(ticks(duration))
}

// All deltas are bounded by 30 minutes * 9,600 + 1, below 2^28.
fn vlq(out: &mut Vec<u8>, value: u32) {
    for shift in [21, 14, 7] {
        if value >= 1 << shift {
            out.push(0x80 | (value >> shift) as u8);
        }
    }
    out.push((value & 127) as u8);
}

fn header(format: u16, count: u16) -> Vec<u8> {
    let mut out = b"MThd\0\0\0\x06".to_vec();
    out.extend(format.to_be_bytes());
    out.extend(count.to_be_bytes());
    out.extend(PPQ.to_be_bytes());
    out
}

fn named(name: &str) -> Vec<u8> {
    // The legacy metadata limit is in bytes, including for UTF-8 labels.
    let mut data = b"\0\xff\x03".to_vec();
    let n = name.len().min(240);
    vlq(&mut data, n as u32);
    data.extend_from_slice(&name.as_bytes()[..n]);
    data
}

fn finish(out: &mut Vec<u8>, mut data: Vec<u8>, remaining: u32) {
    vlq(&mut data, remaining);
    data.extend([0xff, 0x2f, 0]);
    out.extend(b"MTrk");
    out.extend((data.len() as u32).to_be_bytes());
    out.extend(data);
}

fn interval(n: Note, duration: Option<f64>) -> Result<(u32, u32), String> {
    if !(0.0 <= n.start && n.start < n.end && n.end <= duration.unwrap_or(MAX_SECONDS))
        || n.pitch > 127
        || !(1..=127).contains(&n.velocity)
    {
        return Err("Некорректная нота распознавания".into());
    }
    let begin = ticks(n.start);
    let mut end = ticks(n.end).max(begin + 1);
    if let Some(duration) = duration {
        // Dettato must fit inside the conductor's fixed end tick.
        end = end.min(ticks(duration));
        if end <= begin {
            return Err("Нота не помещается до конца фрагмента".into());
        }
    }
    Ok((begin, end))
}

// At a shared tick note-off sorts before note-on, then pitch, then velocity.
// One channel per track lets the status byte implement that ordering directly.
#[derive(Default)]
struct Events(Vec<(u32, [u8; 3])>);

impl Events {
    fn push(&mut self, n: Note, duration: Option<f64>) -> Result<(), String> {
        let (begin, end) = interval(n, duration)?;
        self.push_interval(n.pitch, begin, n.velocity, end);
        Ok(())
    }

    fn push_interval(&mut self, pitch: u8, begin: u32, velocity: u8, end: u32) {
        self.0.push((begin, [0x90, pitch, velocity]));
        self.0.push((end, [0x80, pitch, 0]));
    }

    fn append(
        mut self,
        out: &mut Vec<u8>,
        mut track: Vec<u8>,
        channel: u8,
        end: u32,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        crate::check(stop)?;
        self.0.sort_unstable();
        crate::check(stop)?;
        let mut previous = 0;
        for (i, (tick, [status, pitch, velocity])) in self.0.into_iter().enumerate() {
            if i % 256 == 0 {
                crate::check(stop)?;
            }
            vlq(&mut track, tick - previous);
            track.extend([status | channel, pitch, velocity]);
            previous = tick;
        }
        // Basic Pitch lets a one-tick minimum release extend the source.
        crate::check(stop)?;
        finish(out, track, end.saturating_sub(previous));
        crate::check(stop)
    }
}

/// Encode Basic Pitch in SMF 0. Empty input yields a valid empty track for
/// testing. A worker should report no_notes and skip publication in that case.
pub fn basic(notes: &[Note], duration: f64) -> Result<Vec<u8>, String> {
    basic_cancellable(notes, duration, &AtomicBool::new(false))
}

/// Check source-time bounds before rounding and observe cancellation while
/// preparing and emitting events. The historical one-tick final release is
/// still permitted when a valid sub-tick note ends at the source boundary.
pub fn basic_cancellable(
    notes: &[Note],
    duration: f64,
    stop: &AtomicBool,
) -> Result<Vec<u8>, String> {
    crate::check(stop)?;
    let end = limit(duration, notes.len(), MAX_BASIC)?;
    let mut events = Events::default();
    for (i, &n) in notes.iter().enumerate() {
        if i % 256 == 0 {
            crate::check(stop)?;
        }
        if n.end > duration {
            return Err("Нота находится за пределами исходной записи".into());
        }
        events.push(n, None)?;
    }
    let mut out = header(0, 1);
    let mut track = named("Recognized notes - source timing");
    track.extend(TEMPO);
    track.extend([0, 0xc0, 0]);
    events.append(&mut out, track, 0, end, stop)?;
    Ok(out)
}

type Groups<'a> = BTreeMap<(bool, u8), (Option<&'a str>, Events)>;

fn smf1(
    groups: Groups<'_>,
    end: u32,
    stop: &AtomicBool,
) -> Result<(Vec<u8>, Vec<u16>), String> {
    smf1_routes(groups.into_iter(), end, stop)
}

type Route<'a> = ((bool, u8), (Option<&'a str>, Events));

fn smf1_routes<'a>(
    groups: impl ExactSizeIterator<Item = Route<'a>>,
    end: u32,
    stop: &AtomicBool,
) -> Result<(Vec<u8>, Vec<u16>), String> {
    crate::check(stop)?;
    let mut out = header(1, 1 + groups.len() as u16);
    finish(&mut out, TEMPO.to_vec(), end);
    let mut masks = Vec::new();
    for (index, ((drum, program), (label, events))) in groups.enumerate() {
        crate::check(stop)?;
        let (port, channel) = if drum {
            (0, 9)
        } else {
            (index / MELODIC.len(), MELODIC[index % MELODIC.len()])
        };
        if masks.len() <= port {
            masks.resize(port + 1, 0);
        }
        masks[port] |= 1 << channel;
        let mut track = match label {
            Some(name) => named(name),
            None if drum => named("Drums"),
            None => named(&format!("Instrument {}", program + 1)),
        };
        track.extend([0, 0xff, 0x21, 1, port as u8]);
        if !drum {
            track.extend([0, 0xc0 | channel, program]);
        }
        events.append(&mut out, track, channel, end, stop)?;
    }
    crate::check(stop)?;
    Ok((out, masks))
}

fn projection(
    notes: &[InstrumentNote<'_>],
    duration: f64,
    stop: &AtomicBool,
) -> Result<(Vec<u8>, usize), String> {
    let mut piano = Vec::new();
    for (i, n) in notes.iter().enumerate() {
        if i % 256 == 0 {
            crate::check(stop)?;
        }
        if !n.drum {
            piano.push(n.note);
        }
    }
    crate::check(stop)?;
    piano.sort_unstable_by(|a, b| {
        a.pitch
            .cmp(&b.pitch)
            .then(a.start.total_cmp(&b.start))
            .then(a.end.total_cmp(&b.end))
    });
    crate::check(stop)?;
    let before = piano.len();
    // Use rounded source times here, before the one-tick SMF minimum.
    // Strict overlap keeps a fresh attack on the exact release tick.
    piano.dedup_by(|next, prior| {
        if prior.pitch != next.pitch || ticks(next.start) >= ticks(prior.end) {
            return false;
        }
        prior.end = prior.end.max(next.end);
        prior.velocity = prior.velocity.max(next.velocity);
        true
    });
    crate::check(stop)?;
    let merged = before - piano.len();
    let mut events = Events::default();
    for (i, n) in piano.into_iter().enumerate() {
        if i % 256 == 0 {
            crate::check(stop)?;
        }
        events.push(n, Some(duration))?;
    }
    let groups = BTreeMap::from([((false, 0), (Some("Piano"), events))]);
    Ok((smf1(groups, ticks(duration), stop)?.0, merged))
}

/// Encode Dettato in SMF 1, with one conductor and a track per GM program.
/// Only the separate piano projection merges overlapping unisons. Never
/// replace an existing archive with the projection or drop a drum-only MIDI.
pub fn dettato(notes: &[InstrumentNote<'_>], duration: f64) -> Result<Dettato, String> {
    dettato_cancellable(notes, duration, &AtomicBool::new(false))
}

/// Ordinary archive writer, with the same grouping, clock and bytes as v1.
pub fn dettato_cancellable(
    notes: &[InstrumentNote<'_>],
    duration: f64,
    stop: &AtomicBool,
) -> Result<Dettato, String> {
    crate::check(stop)?;
    let end = limit(duration, notes.len(), MAX_DETTATO)?;
    let mut groups = Groups::new();
    let mut melodic_notes = 0;
    for (i, n) in notes.iter().enumerate() {
        if i % 256 == 0 {
            crate::check(stop)?;
        }
        if n.program > 127 {
            return Err("Некорректный номер инструмента GM".into());
        }
        let key = (n.drum, if n.drum { 0 } else { n.program });
        let (_, events) = groups
            .entry(key)
            .or_insert_with(|| (n.name, Events::default()));
        events.push(n.note, Some(duration))?;
        melodic_notes += usize::from(!n.drum);
    }
    let (transcription, channel_masks) = smf1(groups, end, stop)?;
    let (studio, merged_unisons) = if channel_masks.len() > 1 {
        let (bytes, merged) = projection(notes, duration, stop)?;
        (Some(bytes), merged)
    } else {
        (None, 0)
    };
    crate::check(stop)?;
    Ok(Dettato {
        transcription,
        studio,
        merged_unisons,
        melodic_notes,
        channel_masks,
    })
}

type TickRow = (u8, u32, u8, u32);
type TickGroups<'a> = BTreeMap<(bool, u8), (Option<&'a str>, Vec<TickRow>)>;
type IntervalIdentity = (bool, u8, u8, u32, u32, u8);

/// Explicit experimental archive writer. Preserve quantized source note
/// intervals even for descending release times on a shared pitched key.
/// Multiple routes may use the same GM program. The ordinary one-track
/// per-program writer and the separate (possibly merged) piano preview
/// remain unchanged. Refuse ambiguous drums or excessive route counts.
pub fn dettato_lossless(
    notes: &[InstrumentNote<'_>],
    duration: f64,
    stop: &AtomicBool,
) -> Result<Dettato, String> {
    crate::check(stop)?;
    let end = limit(duration, notes.len(), MAX_DETTATO)?;
    let mut groups = TickGroups::new();
    let mut melodic_notes = 0;
    for n in notes {
        crate::check(stop)?;
        if n.program > 127 {
            return Err("Некорректный номер инструмента GM".into());
        }
        let (begin, release) = interval(n.note, Some(duration))?;
        let key = (n.drum, if n.drum { 0 } else { n.program });
        let (_, rows) = groups.entry(key).or_insert_with(|| (n.name, Vec::new()));
        rows.push((n.note.pitch, begin, n.note.velocity, release));
        melodic_notes += usize::from(!n.drum);
    }
    let mut routes = Vec::new();
    for ((drum, program), (label, mut rows)) in groups {
        crate::check(stop)?;
        // Match the writer's attack order: pitch, tick, velocity. Equal
        // attacks with equal velocity are indistinguishable on the wire.
        rows.sort_unstable();
        let mut lanes = Vec::<Events>::new();
        let mut ends = Vec::<u32>::new();
        let mut current_pitch = None;
        for (pitch, begin, velocity, release) in rows {
            crate::check(stop)?;
            if current_pitch != Some(pitch) {
                current_pitch = Some(pitch);
                ends.clear();
            }
            // Partition the ordered releases into nondecreasing sequences.
            // Best-fit predecessor minimizes lanes; other pitches reuse
            // those same lanes because their FIFO keys are independent.
            let mut selected: Option<usize> = None;
            for (index, &last) in ends.iter().enumerate() {
                if last <= release && selected.is_none_or(|prior| last > ends[prior]) {
                    selected = Some(index);
                }
            }
            let lane = match selected {
                Some(index) => {
                    ends[index] = release;
                    index
                }
                None => {
                    let index = ends.len();
                    ends.push(release);
                    index
                }
            };
            if lane == lanes.len() {
                if drum && lane != 0 {
                    return Err("Неоднозначные интервалы ударных требуют отдельной проверки".into());
                }
                if !drum && routes.len() + lanes.len() >= MAX_FIFO_ROUTES {
                    return Err("Превышен лимит MIDI-маршрутов для сохранения интервалов".into());
                }
                lanes.push(Events::default());
            }
            lanes[lane].push_interval(pitch, begin, velocity, release);
        }
        routes.extend(
            lanes
                .into_iter()
                .map(|events| ((drum, program), (label, events))),
        );
    }
    crate::check(stop)?;
    let (transcription, channel_masks) = smf1_routes(routes.into_iter(), end, stop)?;
    // Verify the actual serialization, not only the assignment invariant.
    // This is an explicit archive route, not the fast ordinary writer.
    verify_intervals(&transcription, notes, duration, stop)?;
    let (studio, merged_unisons) = if channel_masks.len() > 1 {
        let (bytes, merged) = projection(notes, duration, stop)?;
        (Some(bytes), merged)
    } else {
        (None, 0)
    };
    crate::check(stop)?;
    Ok(Dettato {
        transcription,
        studio,
        merged_unisons,
        melodic_notes,
        channel_masks,
    })
}

fn verify_intervals(
    bytes: &[u8],
    notes: &[InstrumentNote<'_>],
    duration: f64,
    stop: &AtomicBool,
) -> Result<(), String> {
    crate::check(stop)?;
    let song = pianino_midi::parse(bytes).map_err(|_| "Ошибка чтения результата MIDI")?;
    if song.format != 1
        || song.ppq != PPQ
        || song.duration_ticks != u64::from(ticks(duration))
        || song.notes.len() != notes.len()
    {
        return Err("Некорректная структура результата MIDI".into());
    }
    let mut programs = BTreeMap::new();
    for c in song.controls() {
        crate::check(stop)?;
        if let pianino_midi::ControlMessage::Program(program) = c.message
            && (c.tick != 0
                || c.channel == 9
                || programs.insert((c.port, c.channel), program).is_some())
        {
            return Err("Некорректный MIDI-маршрут".into());
        }
    }
    let mut expected: Vec<IntervalIdentity> = Vec::with_capacity(notes.len());
    let mut actual: Vec<IntervalIdentity> = Vec::with_capacity(notes.len());
    for row in notes {
        crate::check(stop)?;
        let (begin, end) = interval(row.note, Some(duration))?;
        expected.push((
            row.drum,
            if row.drum { 0 } else { row.program },
            row.note.pitch,
            begin,
            end,
            row.note.velocity,
        ));
    }
    for row in &song.notes {
        crate::check(stop)?;
        let drum = row.channel == 9;
        let program = if drum {
            if row.port != 0 {
                return Err("Некорректный порт ударных".into());
            }
            0
        } else {
            *programs
                .get(&(row.port, row.channel))
                .ok_or("Нет инструмента MIDI-маршрута")?
        };
        actual.push((
            drum,
            program,
            row.pitch,
            u32::try_from(row.start_tick).map_err(|_| "Некорректный тик MIDI")?,
            u32::try_from(row.end_tick).map_err(|_| "Некорректный тик MIDI")?,
            row.velocity,
        ));
    }
    expected.sort_unstable();
    actual.sort_unstable();
    crate::check(stop)?;
    if expected != actual {
        return Err("Не удалось сохранить интервалы MIDI".into());
    }
    Ok(())
}
