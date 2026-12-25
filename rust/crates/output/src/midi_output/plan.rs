//! Immutable channel-message schedule. Source ports are never merged and
//! selection never remaps channels. The MIDI parser's merged ordinals retain
//! same-tick attack/release/controller order, including zero-length notes.
//!
//! MIDI 1.0 cannot seek an external synthesizer's oscillator/envelope phase.
//! Resume reconstructs controller state and currently held/pedal-held voices
//! with new NoteOns. Internal PCM seeking has its own exact-phase renderer.
use super::{Channels, MAX_HELD, Message};
use pianino_midi::{ControlMessage, MAX_EVENTS, MAX_NOTES, Song};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Attack(u32),
    Release(u32),
    Control,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub at_us: u64,
    pub message: Message,
    order: u32,
    kind: Kind,
}

pub struct Plan {
    events: Vec<Event>,
    duration_us: u64,
    channels: Channels,
    source_port: u8,
    notes: usize,
    used_channels: u16,
}

impl Plan {
    /// All validation precedes opening or silencing an existing endpoint.
    /// A mask is an explicit filter, not a promise to remap excluded notes.
    pub fn prepare(
        song: &Song,
        source_port: u8,
        channels: Channels,
        speed: u8,
    ) -> Result<Self, String> {
        Self::prepare_if(song, source_port, channels, speed, || true)?
            .ok_or_else(|| "Подготовка MIDI-выхода отменена".into())
    }

    /// The worker's generation is checked throughout preflight, even for
    /// excluded routes. No partial schedule can be opened as a MIDI session.
    pub fn prepare_if(
        song: &Song,
        source_port: u8,
        channels: Channels,
        speed: u8,
        mut allowed: impl FnMut() -> bool,
    ) -> Result<Option<Self>, String> {
        if !allowed() {
            return Ok(None);
        }
        if !pianino_preview::valid_queue_speed(speed) || source_port > 127 {
            return Err("Неверная скорость или исходный MIDI-порт".into());
        }
        if song.notes.len() > MAX_NOTES || song.controls().len() > MAX_EVENTS {
            return Err("Слишком много событий MIDI-выхода".into());
        }
        let time = |us: u64| {
            u64::try_from(u128::from(us) * 100 / u128::from(speed))
                .map_err(|_| "Слишком длинная композиция для MIDI-выхода".to_string())
        };
        let mut events = Vec::new();
        let mut notes = 0;
        let mut duration_us = time(song.duration_us)?;
        for (id, note) in song.notes.iter().enumerate() {
            if id % 256 == 0 && !allowed() {
                return Ok(None);
            }
            if note.port != source_port || !channels.contains(note.channel) {
                continue;
            }
            if note.pitch > 127
                || !(1..=127).contains(&note.velocity)
                || note.release_velocity > 127
                || note.start_tick > note.end_tick
                || note.start_us > note.end_us
                || note.attack_event_order == note.release_event_order
            {
                return Err("Повреждена нота или её порядок в MIDI-выходе".into());
            }
            let start = time(note.start_us)?;
            let end = time(note.end_us)?;
            if start == end && note.attack_event_order > note.release_event_order {
                return Err("Нулевая нота MIDI начинается после своего отпускания".into());
            }
            duration_us = duration_us.max(end);
            events.push(Event {
                at_us: start,
                order: note.attack_event_order,
                kind: Kind::Attack(id as u32),
                message: Message::new([0x90 | note.channel, note.pitch, note.velocity])?,
            });
            events.push(Event {
                at_us: end,
                order: note.release_event_order,
                kind: Kind::Release(id as u32),
                message: Message::new([0x80 | note.channel, note.pitch, note.release_velocity])?,
            });
            notes += 1;
        }
        if !allowed() {
            return Ok(None);
        }
        if notes == 0 {
            return Err("На выбранном порту и каналах нет нот".into());
        }
        for (i, control) in song.controls().iter().enumerate() {
            if i % 256 == 0 && !allowed() {
                return Ok(None);
            }
            if control.port != source_port || !channels.contains(control.channel) {
                continue;
            }
            let bytes = match control.message {
                ControlMessage::Change(key, value) => [0xb0 | control.channel, key, value],
                ControlMessage::PitchBend(value) if value <= 16383 => [
                    0xe0 | control.channel,
                    (value & 127) as u8,
                    (value >> 7) as u8,
                ],
                ControlMessage::PitchBend(_) => return Err("Некорректный MIDI Pitch Bend".into()),
                ControlMessage::Program(value) => [0xc0 | control.channel, value, 0],
                ControlMessage::ChannelPressure(value) => [0xd0 | control.channel, value, 0],
                ControlMessage::PolyPressure(pitch, value) => {
                    [0xa0 | control.channel, pitch, value]
                }
            };
            let us = song
                .tempo_map
                .tick_to_us(control.tick)
                .ok_or("Некорректное время MIDI-контроллера")?;
            events.push(Event {
                at_us: time(us)?,
                order: control.event_order,
                kind: Kind::Control,
                message: Message::new(bytes)?,
            });
        }
        if events.len() > MAX_EVENTS {
            return Err("Слишком много событий MIDI-выхода".into());
        }
        if !allowed() {
            return Ok(None);
        }
        events.sort_by_key(|event| (event.at_us, event.order));
        if !allowed() {
            return Ok(None);
        }
        if let Some(last) = events.last() {
            duration_us = duration_us.max(last.at_us);
        }
        // Validate the bounded sounding-voice set before any device action.
        let mut state = Voices::default();
        let mut previous = None;
        let mut used_channels = 0u16;
        for (i, &event) in events.iter().enumerate() {
            if i % 256 == 0 && !allowed() {
                return Ok(None);
            }
            let order = (event.at_us, event.order);
            if previous == Some(order) {
                return Err("Неоднозначный порядок MIDI-событий".into());
            }
            previous = Some(order);
            state.apply(event)?;
            used_channels |= 1 << event.message.channel();
        }
        Ok(allowed().then_some(Self {
            events,
            duration_us,
            channels,
            source_port,
            notes,
            used_channels,
        }))
    }

    pub fn duration_us(&self) -> u64 {
        self.duration_us
    }
    pub fn note_count(&self) -> usize {
        self.notes
    }
    pub fn channels(&self) -> Channels {
        self.channels
    }

    pub fn used_channels(&self) -> u16 {
        self.used_channels
    }
    pub fn source_port(&self) -> u8 {
        self.source_port
    }
    pub fn events(&self) -> &[Event] {
        &self.events
    }
    pub fn next_at(&self, position_us: u64) -> usize {
        self.events
            .partition_point(|event| event.at_us < position_us)
    }

    /// Preserve arbitrary controller/RPN/NRPN ordering. Replaying only each
    /// controller's last byte would lose parameter writes, increments and
    /// bank latches. The bounded prefix keeps those messages in source order
    /// and removes only note pairs that are no longer held by keys or pedals.
    /// The sending worker checks cancellation before every replayed message.
    pub fn seed(&self, position_us: u64) -> Result<Vec<Message>, String> {
        if position_us > self.duration_us {
            return Err("Позиция MIDI-выхода находится за концом композиции".into());
        }
        self.seed_before(self.next_at(position_us))
    }

    /// A pause can occur between two events with the same timestamp. Keep
    /// the actual next-event cursor rather than replaying an already emitted
    /// zero-length note or moving a controller across a pending attack.
    pub fn seed_before(&self, next_event: usize) -> Result<Vec<Message>, String> {
        self.seed_before_if(next_event, || true)?
            .ok_or_else(|| "Подготовка MIDI-выхода отменена".into())
    }

    /// Cancellation of a stopped generation must never yield a partial
    /// controller/voice reconstruction. The actual event cursor is retained.
    pub fn seed_before_if(
        &self,
        next_event: usize,
        mut allowed: impl FnMut() -> bool,
    ) -> Result<Option<Vec<Message>>, String> {
        let prefix = self
            .events
            .get(..next_event)
            .ok_or("Неверный курсор событий MIDI-выхода")?;
        if !allowed() {
            return Ok(None);
        }
        let mut state = Voices::default();
        for (i, &event) in prefix.iter().enumerate() {
            if i % 256 == 0 && !allowed() {
                return Ok(None);
            }
            state.apply(event)?;
        }
        let mut messages = Vec::new();
        for (i, event) in prefix.iter().enumerate() {
            if i % 256 == 0 && !allowed() {
                return Ok(None);
            }
            if match event.kind {
                Kind::Control => true,
                Kind::Attack(id) | Kind::Release(id) => state.voices.contains_key(&id),
            } {
                messages.push(event.message);
            }
        }
        Ok(allowed().then_some(messages))
    }
}

#[derive(Clone, Copy)]
struct Voice {
    channel: usize,
    held: bool,
    captured: bool,
}

#[derive(Default)]
struct Voices {
    voices: BTreeMap<u32, Voice>,
    sustain: [bool; 16],
    sostenuto: [bool; 16],
}
impl Voices {
    fn release_dead(&mut self, channel: usize) {
        let sustain = self.sustain[channel];
        let sostenuto = self.sostenuto[channel];
        self.voices.retain(|_, voice| {
            voice.channel != channel || voice.held || sustain || voice.captured && sostenuto
        });
    }
    fn apply(&mut self, event: Event) -> Result<(), String> {
        let channel = usize::from(event.message.channel());
        match event.kind {
            Kind::Attack(id) => {
                if self.voices.len() >= usize::from(MAX_HELD) {
                    return Err("Слишком много одновременно звучащих нот MIDI-выхода".into());
                }
                if self
                    .voices
                    .insert(
                        id,
                        Voice {
                            channel,
                            held: true,
                            captured: false,
                        },
                    )
                    .is_some()
                {
                    return Err("Повторный идентификатор ноты MIDI-выхода".into());
                }
            }
            Kind::Release(id) => {
                // Every other voice already satisfies the retention
                // invariant; only this release can change eligibility.
                // Pedal and channel-mode changes still sweep the channel.
                if let Some(voice) = self.voices.get_mut(&id) {
                    voice.held = false;
                    if !(self.sustain[voice.channel]
                        || voice.captured && self.sostenuto[voice.channel])
                    {
                        self.voices.remove(&id);
                    }
                }
            }
            Kind::Control => {
                let [status, control, value] = event.message.bytes();
                if status & 0xf0 != 0xb0 {
                    return Ok(());
                }
                match control {
                    64 => {
                        self.sustain[channel] = value >= 64;
                        self.release_dead(channel);
                    }
                    66 => {
                        let down = value >= 64;
                        if down && !self.sostenuto[channel] {
                            for voice in self.voices.values_mut().filter(|v| v.channel == channel) {
                                voice.captured = voice.held;
                            }
                        }
                        self.sostenuto[channel] = down;
                        if !down {
                            for voice in self.voices.values_mut().filter(|v| v.channel == channel) {
                                voice.captured = false;
                            }
                        }
                        self.release_dead(channel);
                    }
                    120 => self.voices.retain(|_, voice| voice.channel != channel),
                    121 => {
                        self.sustain[channel] = false;
                        self.sostenuto[channel] = false;
                        for voice in self.voices.values_mut().filter(|v| v.channel == channel) {
                            voice.captured = false;
                        }
                        self.release_dead(channel);
                    }
                    123 => {
                        for voice in self.voices.values_mut().filter(|v| v.channel == channel) {
                            voice.held = false;
                        }
                        self.release_dead(channel);
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
