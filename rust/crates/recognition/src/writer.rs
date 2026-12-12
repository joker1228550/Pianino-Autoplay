//! SMF export of model output only. User-supplied MIDI remains an archive.
//! Both formats use the source clock, not a beat grid or tempo estimate.
use crate::Note;
use std::collections::BTreeMap;

pub const PPQ: u16 = 4800;
pub const TICKS_PER_SECOND: u32 = 9600;
const TEMPO: &[u8] = b"\0\xff\x51\x03\x07\xa1\x20"; // 500,000 µs/quarter
const MAX_SECONDS: f64 = 1800.0;
const MAX_BASIC: usize = 100_000;
const MAX_DETTATO: usize = 200_000;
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

// At a shared tick note-off sorts before note-on, then pitch, then velocity.
// One channel per track lets the status byte implement that ordering directly.
#[derive(Default)]
struct Events(Vec<(u32, [u8; 3])>);

impl Events {
    fn push(&mut self, n: Note, duration: Option<f64>) -> Result<(), String> {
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
        self.0.push((begin, [0x90, n.pitch, n.velocity]));
        self.0.push((end, [0x80, n.pitch, 0]));
        Ok(())
    }

    fn append(mut self, out: &mut Vec<u8>, mut track: Vec<u8>, channel: u8, end: u32) {
        self.0.sort_unstable();
        let mut previous = 0;
        for (tick, [status, pitch, velocity]) in self.0 {
            vlq(&mut track, tick - previous);
            track.extend([status | channel, pitch, velocity]);
            previous = tick;
        }
        // Basic Pitch lets a one-tick minimum release extend the source.
        finish(out, track, end.saturating_sub(previous));
    }
}

/// Encode Basic Pitch in SMF 0. Empty input yields a valid empty track for
/// testing. A worker should report no_notes and skip publication in that case.
pub fn basic(notes: &[Note], duration: f64) -> Result<Vec<u8>, String> {
    let end = limit(duration, notes.len(), MAX_BASIC)?;
    let mut events = Events::default();
    for &n in notes {
        events.push(n, None)?;
    }
    let mut out = header(0, 1);
    let mut track = named("Recognized notes - source timing");
    track.extend(TEMPO);
    track.extend([0, 0xc0, 0]);
    events.append(&mut out, track, 0, end);
    Ok(out)
}

type Groups<'a> = BTreeMap<(bool, u8), (Option<&'a str>, Events)>;

fn smf1(groups: Groups<'_>, end: u32) -> (Vec<u8>, Vec<u16>) {
    let mut out = header(1, 1 + groups.len() as u16);
    finish(&mut out, TEMPO.to_vec(), end);
    let mut masks = Vec::new();
    for (index, ((drum, program), (label, events))) in groups.into_iter().enumerate() {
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
        events.append(&mut out, track, channel, end);
    }
    (out, masks)
}

fn projection(notes: &[InstrumentNote<'_>], duration: f64) -> Result<(Vec<u8>, usize), String> {
    let mut piano: Vec<_> = notes.iter().filter(|n| !n.drum).map(|n| n.note).collect();
    piano.sort_unstable_by(|a, b| {
        a.pitch
            .cmp(&b.pitch)
            .then(a.start.total_cmp(&b.start))
            .then(a.end.total_cmp(&b.end))
    });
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
    let merged = before - piano.len();
    let mut events = Events::default();
    for n in piano {
        events.push(n, Some(duration))?;
    }
    let groups = BTreeMap::from([((false, 0), (Some("Piano"), events))]);
    Ok((smf1(groups, ticks(duration)).0, merged))
}

/// Encode Dettato in SMF 1, with one conductor and a track per GM program.
/// Only the separate piano projection merges overlapping unisons. Never
/// replace an existing archive with the projection or drop a drum-only MIDI.
pub fn dettato(notes: &[InstrumentNote<'_>], duration: f64) -> Result<Dettato, String> {
    let end = limit(duration, notes.len(), MAX_DETTATO)?;
    let mut groups = Groups::new();
    let mut melodic_notes = 0;
    for n in notes {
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
    let (transcription, channel_masks) = smf1(groups, end);
    let (studio, merged_unisons) = if channel_masks.len() > 1 {
        let (bytes, merged) = projection(notes, duration)?;
        (Some(bytes), merged)
    } else {
        (None, 0)
    };
    Ok(Dettato {
        transcription,
        studio,
        merged_unisons,
        melodic_notes,
        channel_masks,
    })
}
