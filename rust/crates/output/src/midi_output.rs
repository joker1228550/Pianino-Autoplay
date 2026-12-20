//! Explicit MIDI output owns a reserved set of channels and only the notes
//! it actually attempted to send. No SysEx, mapper fallback, input echo, or
//! device-wide reset is part of this route. Device calls belong to its worker.
//! A physical port can be shared only when the user reserves these channels;
//! the MIDI 1.0 protocol cannot identify notes from another application on
//! the same channel and pitch.

pub mod plan;
#[cfg(windows)]
pub mod winmm;

const MAX_HELD: u16 = 4096;
const CHANNELS: usize = 16;
const PITCHES: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Channels(u16);

impl Channels {
    pub fn new(mask: u16) -> Result<Self, &'static str> {
        if mask == 0 {
            Err("Выберите хотя бы один канал MIDI-выхода")
        } else {
            Ok(Self(mask))
        }
    }
    pub fn mask(self) -> u16 {
        self.0
    }
    pub fn contains(self, channel: u8) -> bool {
        channel < 16 && self.0 & (1 << channel) != 0
    }
}

/// Complete channel message, never MIDI running status or system traffic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Message([u8; 3]);

impl Message {
    pub fn new(bytes: [u8; 3]) -> Result<Self, &'static str> {
        let [status, first, second] = bytes;
        if !(0x80..=0xef).contains(&status) || first > 127 || second > 127 {
            return Err("MIDI-выход принимает только полные канальные сообщения");
        }
        if matches!(status & 0xf0, 0xc0 | 0xd0) && second != 0 {
            return Err("Лишний байт в сообщении MIDI-выхода");
        }
        // Omni/mono/poly mode can change routing beyond this channel's notes.
        if status & 0xf0 == 0xb0 && first >= 124 {
            return Err("Переключение режима каналов MIDI-выхода запрещено");
        }
        Ok(Self(bytes))
    }
    pub fn bytes(self) -> [u8; 3] {
        self.0
    }
    pub fn packed(self) -> u32 {
        u32::from_le_bytes([self.0[0], self.0[1], self.0[2], 0])
    }
    pub fn channel(self) -> u8 {
        self.0[0] & 0x0f
    }
    fn on(self) -> bool {
        self.0[0] & 0xf0 == 0x90 && self.0[2] != 0
    }
    fn off(self) -> bool {
        self.0[0] & 0xf0 == 0x80 || self.0[0] & 0xf0 == 0x90 && self.0[2] == 0
    }
}

pub trait Sink {
    /// Only a session's owner thread calls this; success covers this message.
    fn short(&mut self, message: Message) -> Result<(), String>;
    fn healthy(&self) -> bool {
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Sent,
    UnownedRelease,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StopReport {
    pub attempted: usize,
    pub failed: usize,
    pub remaining_notes: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Ready,
    Paused,
    Failed,
    Stopped,
}

/// Stack/fixed storage on the sending path. Overlapping repetitions retain
/// separate release obligations. A failed NoteOn remains *possibly owned*
/// until a later successful release; an error can never authorize new notes.
pub struct Session<S: Sink> {
    sink: S,
    channels: Channels,
    held: [[u16; PITCHES]; CHANNELS],
    count: u16,
    touched: u16,
    phase: Phase,
}

impl<S: Sink> Session<S> {
    pub fn new(sink: S, channels: Channels) -> Self {
        Self {
            sink,
            channels,
            held: [[0; PITCHES]; CHANNELS],
            count: 0,
            touched: 0,
            phase: Phase::Ready,
        }
    }
    pub fn channels(&self) -> Channels {
        self.channels
    }
    pub fn owned_notes(&self) -> u16 {
        self.count
    }
    pub fn failed(&self) -> bool {
        self.phase == Phase::Failed
    }
    pub fn connected(&self) -> bool {
        self.sink.healthy()
    }
    pub fn send(&mut self, message: Message) -> Result<Delivery, String> {
        if self.phase != Phase::Ready {
            return Err("MIDI-выход остановлен. Откройте новый сеанс явно".into());
        }
        let channel = message.channel();
        if !self.channels.contains(channel) {
            return Err("Сообщение относится к незарезервированному каналу MIDI".into());
        }
        let c = usize::from(channel);
        let pitch = usize::from(message.0[1]);
        let off = message.off();
        if off && self.held[c][pitch] == 0 {
            return Ok(Delivery::UnownedRelease);
        }
        if message.on() {
            if self.count == MAX_HELD {
                return Err("Слишком много незавершённых нот MIDI-выхода".into());
            }
            self.count += 1;
            self.held[c][pitch] += 1;
        }
        // Even a driver error may follow a partial physical delivery. Retain
        // this channel for bounded cleanup rather than assuming silence.
        self.touched |= 1 << channel;
        if let Err(error) = self.sink.short(message) {
            self.phase = Phase::Failed;
            return Err(error);
        }
        if off {
            self.held[c][pitch] -= 1;
            self.count -= 1;
        } else if message.0[0] & 0xf0 == 0xb0 && matches!(message.0[1], 120 | 123) {
            self.count -= self.held[c].iter().sum::<u16>();
            self.held[c].fill(0);
        }
        Ok(Delivery::Sent)
    }

    /// Stop only this route's notes and the controllers on channels it used.
    /// Do not use midiOutReset: that function resets every channel on a port.
    /// Continue after a driver error so another owned channel can still stop.
    /// A later explicit stop/drop retries only the unresolved obligations.
    pub fn stop(&mut self) -> StopReport {
        self.clear(Phase::Stopped)
    }

    /// Silence the current run without closing its chosen port. Resumption
    /// requires explicit controller/note reconstruction by the transport.
    pub fn pause(&mut self) -> Result<StopReport, &'static str> {
        if self.phase != Phase::Ready {
            return Err("MIDI-выход не воспроизводится");
        }
        let report = self.clear(Phase::Paused);
        if report.failed != 0 {
            self.phase = Phase::Failed;
        }
        Ok(report)
    }

    pub fn resume(&mut self) -> Result<(), &'static str> {
        if self.phase != Phase::Paused || self.count != 0 || self.touched != 0 {
            return Err("MIDI-выход нельзя возобновить. Остановите сеанс");
        }
        self.phase = Phase::Ready;
        Ok(())
    }

    fn clear(&mut self, phase: Phase) -> StopReport {
        self.phase = phase;
        let mut report = StopReport::default();
        for channel in 0..CHANNELS {
            if self.touched & (1 << channel) == 0 {
                continue;
            }
            let status = channel as u8;
            for pitch in 0..PITCHES {
                let attempts = self.held[channel][pitch];
                for _ in 0..attempts {
                    let message = Message([0x80 | status, pitch as u8, 0]);
                    report.attempted += 1;
                    if self.sink.short(message).is_ok() {
                        self.held[channel][pitch] -= 1;
                        self.count -= 1;
                    } else {
                        report.failed += 1;
                    }
                }
            }
            let mut clean = true;
            for bytes in [
                [0xb0 | status, 64, 0],
                [0xb0 | status, 66, 0],
                [0xb0 | status, 67, 0],
                [0xb0 | status, 121, 0],
                [0xe0 | status, 0, 64],
                [0xd0 | status, 0, 0],
            ] {
                report.attempted += 1;
                if self.sink.short(Message(bytes)).is_err() {
                    report.failed += 1;
                    clean = false;
                }
            }
            if clean && self.held[channel].iter().all(|&n| n == 0) {
                self.touched &= !(1 << channel);
            }
        }
        report.remaining_notes = self.count;
        report
    }
}

impl<S: Sink> Drop for Session<S> {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests;
