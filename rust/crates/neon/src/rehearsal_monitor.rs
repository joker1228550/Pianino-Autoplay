//! Bounded live state for an explicitly selected MIDI input verification.
//! This is not a recording: no clock, event log, source file or MIDI output.

#[derive(Clone, Copy)]
struct Channel {
    held: [u16; 128],
    sustained: u128,
    pedal: bool,
    pedal_seen: bool,
}

const EMPTY: Channel = Channel {
    held: [0; 128],
    sustained: 0,
    pedal: false,
    pedal_seen: false,
};

pub struct Monitor {
    channels: Box<[Channel; 16]>,
}

impl Default for Monitor {
    fn default() -> Self {
        Self {
            channels: Box::new([EMPTY; 16]),
        }
    }
}

impl Monitor {
    /// Zero means all MIDI channels; 1..16 selects one explicit channel.
    /// Keep note-off velocity and CC64 out of the control-note decision;
    /// the caller alone grants recording after a real NoteOn with velocity.
    pub fn accept(&mut self, selected_channel: u8, data: [u8; 3]) -> Result<bool, &'static str> {
        let [status, key, value] = data;
        let channel = status & 15;
        let kind = status & 0xf0;
        if selected_channel > 16
            || (selected_channel != 0 && selected_channel != channel + 1)
            || key >= 128
            || value >= 128
            || !matches!((kind, key), (0x80 | 0x90, _) | (0xb0, 64))
        {
            return Ok(false);
        }
        let state = &mut self.channels[usize::from(channel)];
        if kind == 0xb0 {
            state.pedal_seen = true;
            state.pedal = value >= 64;
            if !state.pedal {
                state.sustained = 0;
            }
        } else if kind == 0x90 && value != 0 {
            let count = &mut state.held[usize::from(key)];
            *count = count
                .checked_add(1)
                .ok_or("Слишком много повторных MIDI-нажатий. Проверьте вход снова")?;
        } else {
            let count = &mut state.held[usize::from(key)];
            if *count == 0 {
                return Ok(false);
            }
            *count -= 1;
            if state.pedal {
                state.sustained |= 1 << key;
            }
        }
        Ok(true)
    }

    pub fn held(&self, pitch: u8) -> bool {
        pitch < 128
            && self
                .channels
                .iter()
                .any(|state| state.held[usize::from(pitch)] != 0)
    }

    pub fn sounding(&self, pitch: u8) -> bool {
        self.held(pitch)
            || (pitch < 128
                && self
                    .channels
                    .iter()
                    .any(|state| state.sustained & (1 << pitch) != 0))
    }

    /// Until CC64 actually arrives, the physical pedal state is unknown.
    pub fn pedal(&self) -> Option<bool> {
        self.channels
            .iter()
            .any(|state| state.pedal_seen)
            .then(|| self.channels.iter().any(|state| state.pedal))
    }

    pub fn pedal_label(&self) -> &'static str {
        match self.pedal() {
            Some(true) => "Педаль нажата",
            Some(false) => "Педаль отпущена",
            None => "Педаль: нет сигнала",
        }
    }

    /// Disconnection, a different input, count-in and recording each have a
    /// fresh state. No preceding monitor key or pedal can enter the take.
    pub fn clear(&mut self) {
        self.channels.fill(EMPTY);
    }
}

#[cfg(test)]
#[path = "rehearsal_monitor/tests.rs"]
mod tests;
