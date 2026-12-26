//! Target-bound manual Guide without audio, voice, interaction or key emission.
//! The native owner supplies a retained target and explicit transport commands.
//! Input is sampled through the existing observer; no Ledger or sender exists.
use super::{
    audio::Timeline,
    input::InputBackend,
    live_input::Notes,
    manual_sync::{ChordKeys, ManualPlan},
    voice_key::PhysicalKey,
};
use crate::keys::Mapping;
use pianino_midi::Song;
use std::sync::atomic::AtomicBool;

const LOST: &str = "Выбранное окно потеряло фокус; ручная игра остановлена.";
const PHASE: &str = "Ручная команда недоступна в текущем состоянии.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Armed,
    Playing,
    Paused,
    Completed,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub state: State,
    pub frame: u64,
    pub duration: u64,
    pub chord: (usize, usize),
    pub chord_keys: Option<ChordKeys>,
    pub hits: usize,
    pub total_notes: usize,
    pub extras: usize,
}

pub struct Session {
    plan: ManualPlan,
    mapping: Mapping,
    notes: Notes,
    edges: Vec<(u8, bool)>,
    state: State,
}

impl Session {
    pub fn prepare(song: &Song, mapping: Mapping, stop: &AtomicBool) -> Result<Self, &'static str> {
        // Timeline is exact musical arithmetic only. No reader, PCM buffer
        // or endpoint is instantiated by this no-vocal session.
        let frames = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, pianino_preview::RATE)
            .ok_or("Некорректная длительность ручной партии.")?;
        let timeline = Timeline::midi_only(frames)?;
        Ok(Self {
            plan: ManualPlan::prepare_cancellable(song, mapping, timeline, stop)?,
            mapping,
            notes: Notes::new(mapping),
            edges: Vec::with_capacity(54),
            state: State::Armed,
        })
    }

    pub fn progress(&self) -> Progress {
        let (hits, total_notes, extras) = self.plan.counts();
        Progress {
            state: self.state,
            frame: self.plan.fence(),
            duration: self.plan.timeline().duration(),
            chord: self.plan.progress(),
            chord_keys: self.plan.chord_keys(),
            hits,
            total_notes,
            extras,
        }
    }

    fn clear_holds(&mut self) {
        self.plan.release();
        self.notes = Notes::new(self.mapping);
        self.edges.clear();
    }

    fn fail<T>(&mut self, error: String) -> Result<T, String> {
        self.stop();
        Err(error)
    }

    fn current(&mut self, target: &impl InputBackend) -> Result<(), String> {
        if !target.target_current() {
            return self.fail(LOST.into());
        }
        Ok(())
    }

    fn seed(&mut self, target: &impl InputBackend) -> Result<(), String> {
        self.clear_holds();
        self.current(target)?;
        if let Err(error) = self.notes.sample_into(target, &mut self.edges) {
            return self.fail(error);
        }
        self.current(target)?;
        Ok(())
    }

    pub fn start(&mut self, target: &impl InputBackend) -> Result<(), String> {
        if self.state != State::Armed {
            return Err(PHASE.into());
        }
        self.seed(target)?;
        self.state = State::Playing;
        Ok(())
    }

    pub fn pause(&mut self) -> Result<(), String> {
        if self.state != State::Playing {
            return Err(PHASE.into());
        }
        self.clear_holds();
        self.state = State::Paused;
        Ok(())
    }

    pub fn resume(&mut self, target: &impl InputBackend) -> Result<(), String> {
        if self.state != State::Paused {
            return Err(PHASE.into());
        }
        self.seed(target)?;
        let (done, total) = self.plan.progress();
        self.state = if done == total {
            State::Completed
        } else {
            State::Playing
        };
        Ok(())
    }

    pub fn seek(&mut self, frame: u64) -> Result<(), String> {
        if self.state != State::Paused {
            return Err(PHASE.into());
        }
        self.plan.seek(frame)?;
        self.clear_holds();
        Ok(())
    }

    /// Only releases the Guide's observations. The person's physically
    /// held keys remain theirs; this route never sends either Down or Up.
    pub fn stop(&mut self) {
        self.clear_holds();
        if self.state != State::Completed {
            self.state = State::Stopped;
        }
    }

    pub fn tick(&mut self, target: &impl InputBackend) -> Result<(), String> {
        if !matches!(self.state, State::Playing | State::Paused) {
            return Ok(());
        }
        self.current(target)?;
        if self.state == State::Paused {
            return Ok(());
        }
        // Ctrl/Alt/Win combinations are transport or system commands, not
        // piano attacks. Suppress them without reading unrelated text keys.
        for code in [0x1d, 0xe01d, 0x38, 0xe038, 0xe05b, 0xe05c] {
            self.current(target)?;
            let down = target.already_down(PhysicalKey(code));
            self.current(target)?;
            match down {
                Ok(true) => {
                    self.clear_holds();
                    return Ok(());
                }
                Ok(false) => {}
                Err(error) => return self.fail(error),
            }
        }
        if let Err(error) = self.notes.sample_into(target, &mut self.edges) {
            return self.fail(error);
        }
        self.current(target)?;
        // The whole sample was validated before advancing the Guide. Its
        // simultaneous attacks belong to one visible chord, never to later
        // chords in the scan-code order used by the keyboard observer.
        self.plan.observe_sample(true, &self.edges);
        if self.plan.progress().0 == self.plan.progress().1 {
            self.clear_holds();
            self.state = State::Completed;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "manual_only/tests.rs"]
mod tests;
