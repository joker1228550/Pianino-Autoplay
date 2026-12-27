//! P05. One explicit recording session, no device access or MIDI output.
//! The owner supplies a connection token (never a display name) and converts
//! the selected input clock to absolute 44.1 kHz frames once, after count-in.
//! Consume messages in arrival order on the control thread, outside callbacks.

use crate::{MAX_EVENTS, MAX_NOTES, Song, project_file};
use std::path::Path;

pub mod files;
mod smf;
#[cfg(test)]
mod tests;

const MAX_FRAME: u64 = 44_100 * 60 * 60 * 4;
// Reserve room for a release per attack, 16 pedal lifts, two long-gap
// spacers, identity, tempo and End of Track. An interrupted take still fits.
const MAX_INPUT: usize = MAX_EVENTS - MAX_NOTES - 16 - 5;
const INVALID: &str = "Повреждён или изменён MIDI-дубль";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub frame: u64,
    pub data: [u8; 3],
    /// Only the recorder's final note-offs and pedal lifts are synthetic.
    pub synthetic: bool,
}

#[derive(Clone, Copy)]
struct Channel {
    held: [u32; 128],
    sustained: u128,
    pedal: bool,
}

pub struct Take {
    source_sha: [u8; 32],
    port: u64,
    channels: u16,
    state: Box<[Channel; 16]>,
    events: Vec<Event>,
    attacks: usize,
    end: Option<u64>,
    interrupted: bool,
}

impl Take {
    /// Channel 1 corresponds to bit 0. No name-based fallback on disconnect.
    pub fn start(source_sha: [u8; 32], port: u64, channels: u16) -> Result<Self, &'static str> {
        if channels == 0 {
            return Err("Выберите хотя бы один MIDI-канал");
        }
        Ok(Self {
            source_sha,
            port,
            channels,
            state: Box::new(
                [Channel {
                    held: [0; 128],
                    sustained: 0,
                    pedal: false,
                }; 16],
            ),
            events: Vec::with_capacity(1024),
            attacks: 0,
            end: None,
            interrupted: false,
        })
    }

    /// Returns true for an accepted attack, release or CC64. Stray releases
    /// (e.g. a key held before count-in) never silence another channel.
    pub fn push(&mut self, port: u64, frame: u64, data: [u8; 3]) -> Result<bool, &'static str> {
        let [status, key, value] = data;
        let channel = usize::from(status & 15);
        let kind = status & 0xf0;
        if !self.recording()
            || port != self.port
            || self.channels & (1 << channel) == 0
            || key >= 128
            || value >= 128
            || !matches!((kind, key), (0x80 | 0x90, _) | (0xb0, 64))
        {
            return Ok(false);
        }
        let attack = kind == 0x90 && value != 0;
        let state = &mut self.state[channel];
        let count = &mut state.held[key as usize];
        if !attack && kind != 0xb0 && *count == 0 {
            return Ok(false);
        }
        if self.events.last().is_some_and(|e| frame < e.frame) {
            self.finish(frame, true);
            return Err("Прервались часы MIDI. Доступен неполный дубль");
        }
        if frame >= MAX_FRAME
            || self.events.len() == MAX_INPUT
            || (attack && self.attacks == MAX_NOTES)
        {
            self.finish(frame, true);
            return Err("Достигнут предел записи. Доступен неполный дубль");
        }
        if kind == 0xb0 {
            state.pedal = value >= 64;
            if !state.pedal {
                state.sustained = 0;
            }
        } else if attack {
            *count += 1;
            self.attacks += 1;
        } else {
            *count -= 1;
            if state.pedal {
                state.sustained |= 1 << key;
            }
        }
        self.events.push(Event {
            frame,
            data,
            synthetic: false,
        });
        Ok(true)
    }

    /// Freeze the good prefix on stop, disconnect, loss of focus or overflow.
    /// Only this take's outstanding key presses/pedals receive releases.
    pub fn finish(&mut self, frame: u64, interrupted: bool) {
        if !self.recording() {
            return;
        }
        let last = self.events.last().map_or(0, |e| e.frame);
        self.interrupted = interrupted || !(last..=MAX_FRAME).contains(&frame);
        let frame = frame.clamp(last, MAX_FRAME);
        self.end = Some(frame);
        let mut release = |data| {
            self.events.push(Event {
                frame,
                data,
                synthetic: true,
            })
        };
        for (ch, state) in self.state.iter_mut().enumerate() {
            for (key, n) in state.held.iter_mut().enumerate() {
                for _ in 0..std::mem::take(n) {
                    release([0x80 | ch as u8, key as u8, 0]);
                }
            }
            if std::mem::take(&mut state.pedal) {
                release([0xb0 | ch as u8, 64, 0]);
            }
            state.sustained = 0;
        }
    }

    pub fn duration_frames(&self) -> u64 {
        self.end
            .unwrap_or_else(|| self.events.last().map_or(0, |e| e.frame))
    }

    pub fn recording(&self) -> bool {
        self.end.is_none()
    }

    pub fn interrupted(&self) -> bool {
        self.interrupted
    }

    pub fn held(&self, pitch: u8) -> bool {
        pitch < 128 && self.state.iter().any(|s| s.held[pitch as usize] > 0)
    }

    pub fn sounding(&self, pitch: u8) -> bool {
        self.held(pitch)
            || (pitch < 128 && self.state.iter().any(|s| s.sustained & (1 << pitch) != 0))
    }

    pub fn pedal(&self) -> bool {
        self.state.iter().any(|s| s.pedal)
    }

    pub fn attacks(&self) -> usize {
        self.attacks
    }

    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// One standalone, playable SMF. No mutation of the source project.
    pub fn save(&self, path: &Path) -> Result<(), &'static str> {
        project_file::publish(path, &self.smf()?, None)
    }

    /// Local piano projection only. The raw SMF retains all dynamics,
    /// channels, release messages and the original CC64 events.
    pub fn song(&self, dynamics: bool, sustain: bool) -> Result<Song, &'static str> {
        let end = self.end.ok_or("Сначала остановите запись")?;
        let mut track = smf::Track::new();
        let mut down = [false; 16];
        let mut waiting: [Vec<[u8; 3]>; 16] = std::array::from_fn(|_| Vec::new());
        for e in &self.events {
            let mut data = e.data;
            let ch = usize::from(data[0] & 15);
            match data[0] & 0xf0 {
                0xb0 => {
                    down[ch] = sustain && data[2] >= 64;
                    if !down[ch] {
                        for off in waiting[ch].drain(..) {
                            track.event(e.frame, off);
                        }
                    }
                }
                0x90 if data[2] != 0 => {
                    if !dynamics {
                        data[2] = 96;
                    }
                    track.event(e.frame, data);
                }
                _ if down[ch] => waiting[ch].push(data),
                _ => track.event(e.frame, data),
            }
        }
        let mut song = crate::parse(&track.close(end)).map_err(|_| INVALID)?;
        for n in &mut song.notes {
            // All selected keyboard inputs are piano here. Pair the original
            // channels first, including a keyboard transmitting on channel 10.
            if n.channel == 9 {
                n.channel = 0;
            }
            // A stop in the attack's frame must not invalidate the preview.
            if n.end_tick == n.start_tick {
                n.end_tick += 1;
                n.end_us = song.tempo_map.tick_to_us(n.end_tick).ok_or(INVALID)?;
                song.duration_ticks = song.duration_ticks.max(n.end_tick);
                song.duration_us = song.duration_us.max(n.end_us);
            }
        }
        Ok(song)
    }
}
