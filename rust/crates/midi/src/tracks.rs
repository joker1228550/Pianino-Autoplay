//! MusicWorkspaceService track selection. A voice identifies the source of
//! an attack. Pairing, release order and the piano projection stay in Project.
use crate::{
    NoteId, Project, legacy,
    reader::{self, Detail},
};
use std::{cmp::Reverse, collections::BTreeMap};

const CHANNEL: u16 = 10_000;
const INVALID: &str = "Проверьте карту исходных дорожек PNTR01";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Voice {
    pub id: u16,
    pub count: usize,
    pub min: u8,
    pub max: u8,
    /// Program of the first attack, or -1 before any program change.
    pub program: i16,
    /// True only when all attacks use MIDI channel 10.
    pub drums: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    pub voices: Vec<Voice>,
    /// An explicit PNTR01 map was present and covered every channel event.
    pub mapped: bool,
    /// One track ID per original attack, including excluded notes.
    pub ids: Vec<u16>,
}

fn attack(voices: &mut BTreeMap<u16, Voice>, id: u16, channel: u8, pitch: u8, program: i16) {
    let v = voices.entry(id).or_insert(Voice {
        id,
        count: 0,
        min: pitch,
        max: pitch,
        program,
        drums: true,
    });
    v.count += 1;
    v.min = v.min.min(pitch);
    v.max = v.max.max(pitch);
    v.drums &= channel == 9;
}

/// Archived messages already have a stable playback order. Program changes
/// follow the channel across tracks, including at equal timestamps.
pub fn describe(events: &[legacy::Event]) -> Vec<Voice> {
    let mut programs = [-1; 16];
    let mut voices = BTreeMap::new();
    for e in events {
        let channel = e.status & 15;
        let program = &mut programs[usize::from(channel)];
        match e.status & 0xf0 {
            0xc0 => *program = i16::from(e.data1),
            0x90 if e.data2 != 0 => {
                let id = u16::try_from(e.track_index).unwrap_or(CHANNEL + u16::from(channel));
                attack(&mut voices, id, channel, e.data1, *program);
            }
            _ => (),
        }
    }
    voices.into_values().collect()
}

/// 3.18.7 selects the highest register midpoint, then the busiest voice
/// reaching below its lowest note. Equal candidates prefer the lower ID.
pub fn recommend(voices: &[Voice]) -> Vec<u16> {
    let mut candidates: Vec<_> = voices.iter().filter(|v| !v.drums).collect();
    if candidates.len() <= 2 {
        let mut ids: Vec<_> = candidates.iter().map(|v| v.id).collect();
        ids.sort_unstable();
        return ids;
    }
    if candidates.iter().any(|v| (0..=7).contains(&v.program)) {
        candidates.retain(|v| (0..=7).contains(&v.program));
    }
    let lead = candidates
        .iter()
        .max_by_key(|v| (u16::from(v.min) + u16::from(v.max), v.count, Reverse(v.id)))
        .unwrap();
    let mut ids = vec![lead.id];
    if let Some(bass) = candidates
        .iter()
        .filter(|v| v.min < lead.min)
        .max_by_key(|v| (v.count, Reverse(v.id)))
    {
        ids.push(bass.id);
    }
    ids
}

#[derive(Debug)]
struct Change {
    at: (u64, NoteId),
    port: u8,
    channel: u8,
    program: u8,
}

/// The exporter writes one 14-bit code per channel message, including
/// pressure, controller and release messages. Metadata has no slot.
fn source_id(pair: &[u8], channel: u8) -> Result<u16, &'static str> {
    let [hi, lo] = *pair else { return Err(INVALID) };
    let code = (u16::from(hi) << 7) | u16::from(lo);
    if hi >= 128 || lo >= 128 || code > CHANNEL {
        return Err(INVALID);
    }
    Ok(code.checked_sub(1).unwrap_or(CHANNEL + u16::from(channel)))
}

/// Resolve stable source IDs from a validated SMF. A keyboard document has
/// its own timeline and must first choose an archived MIDI stream explicitly.
pub fn catalog(project: &Project) -> Result<Catalog, &'static str> {
    if project.sheet().is_some() {
        return Err("Для выбора дорожек откройте MIDI или выберите исходный поток");
    }
    let song = project.original();
    let mut ids = Vec::with_capacity(song.notes.len());
    let mut changes = Vec::new();
    let mut map = None;
    let mut started = false;
    reader::inspect(project.bytes(), |tick, id, event| {
        match event {
            Detail::Sequencer(data) => {
                if let Some(codes) = data.strip_prefix(b"\x7dPNTR01") {
                    if song.format != 0 || tick != 0 || started || map.is_some() || codes.is_empty()
                    {
                        return Err(INVALID);
                    }
                    map = Some(codes.chunks(2));
                }
            }
            Detail::Channel {
                port,
                status,
                data1,
                data2,
            } => {
                started = true;
                let channel = status & 15;
                if let Some(codes) = &mut map {
                    let track = source_id(codes.next().ok_or(INVALID)?, channel)?;
                    if status & 0xf0 == 0x90 && data2 != 0 {
                        if project.ids().get(ids.len()) != Some(&id) {
                            return Err(INVALID);
                        }
                        ids.push(track);
                    }
                }
                if status & 0xf0 == 0xc0 {
                    changes.push(Change {
                        at: (tick, id),
                        port,
                        channel,
                        program: data1,
                    });
                }
            }
        }
        Ok(())
    })
    .map_err(|e| e.reason)?;
    let mapped = map.is_some();
    if let Some(codes) = map {
        if codes.len() != 0 || ids.len() != song.notes.len() {
            return Err(INVALID);
        }
    } else {
        let split = song.format == 0 && song.notes.windows(2).any(|p| p[0].channel != p[1].channel);
        ids.extend(song.notes.iter().map(|n| {
            if split {
                CHANNEL + u16::from(n.channel)
            } else {
                n.track
            }
        }));
    }
    // Merge only program changes with the existing attack order. Track and
    // ordinal are identical to file order for ties, even across MIDI ports.
    changes.sort_unstable_by_key(|c| c.at);
    let mut changes = changes.into_iter().peekable();
    let mut programs = [[-1; 16]; 128];
    let mut voices = BTreeMap::new();
    for ((note, &id), &voice) in song.notes.iter().zip(project.ids()).zip(&ids) {
        while let Some(c) = changes.next_if(|c| c.at < (note.start_tick, id)) {
            programs[usize::from(c.port)][usize::from(c.channel)] = i16::from(c.program);
        }
        let program = programs[usize::from(note.port)][usize::from(note.channel)];
        attack(&mut voices, voice, note.channel, note.pitch, program);
    }
    Ok(Catalog {
        mapped,
        voices: voices.into_values().collect(),
        ids,
    })
}
