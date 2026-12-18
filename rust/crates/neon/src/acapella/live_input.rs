//! B09.3b: scoped observation of the three configured transport controls.
//! No global hook, command injection, stored input history or background
//! key collection. The caller must sample only while the chosen target
//! is foreground. Held keys across focus changes never trigger commands.

use super::{input::InputBackend, launch::TransportKeys, voice_key::PhysicalKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Start,
    Pause,
    Stop,
}

#[derive(Default)]
pub struct Controls {
    previous: Option<[bool; 3]>,
}

impl Controls {
    pub fn forget(&mut self) {
        self.previous = None;
    }

    /// Stop takes priority. The initial observation seeds a baseline,
    /// not a press: F2 held before the target becomes active is ignored.
    pub fn observe(&mut self, now: [bool; 3]) -> Option<Command> {
        let before = self.previous.replace(now)?;
        let fresh = |i: usize| now[i] && !before[i];
        if fresh(2) {
            Some(Command::Stop)
        } else if fresh(1) {
            Some(Command::Pause)
        } else if fresh(0) {
            Some(Command::Start)
        } else {
            None
        }
    }

    pub fn sample(
        &mut self,
        target: &impl InputBackend,
        keys: TransportKeys,
    ) -> Result<Option<Command>, String> {
        if !target.target_current() {
            self.forget();
            return Ok(None);
        }
        let mut now = [false; 3];
        for (slot, key) in now.iter_mut().zip(keys.keys()) {
            let Some(key) = key else {
                continue;
            };
            if !target.target_current() {
                self.forget();
                return Ok(None);
            }
            let read = target.already_down(key);
            // The real adapter can reject a read when focus changes between
            // our preflight and its own check. That is not a broken key while
            // armed: discard the whole sample, including previous edges.
            if !target.target_current() {
                self.forget();
                return Ok(None);
            }
            *slot = match read {
                Ok(down) => down,
                Err(error) => {
                    self.forget();
                    return Err(error);
                }
            };
        }
        if !target.target_current() {
            self.forget();
            return Ok(None);
        }
        Ok(self.observe(now))
    }
}

/// The only extra state checked during live voice ownership is that
/// single configured PTT key. This is Windows' logical down state, not
/// proof that Majestic accepted or transmitted microphone audio.
pub fn voice_still_down(target: &impl InputBackend, voice: PhysicalKey) -> Result<bool, String> {
    if !target.target_current() {
        return Ok(false);
    }
    Ok(target.already_down(voice)? && target.target_current())
}

/// Chord mode observes only the configured piano positions and Shift.
/// It cannot prove hardware provenance or recover a press shorter than
/// the polling interval; no synthetic music edges are generated in this
/// mode. Initial holds are ignored until their next fresh attack.
pub struct Notes {
    relevant: [bool; 54],
    pitches: [[Option<u8>; 54]; 2],
    previous: Option<[bool; 54]>,
    pitch: [Option<u8>; 54],
}

impl Notes {
    pub fn new(mapping: crate::keys::Mapping) -> Self {
        let pitches: [[Option<u8>; 54]; 2] = std::array::from_fn(|shift| {
            std::array::from_fn(|code| mapping.pitch((code as isize) << 16, shift != 0))
        });
        let relevant =
            std::array::from_fn(|code| pitches[0][code].is_some() || pitches[1][code].is_some());
        Self {
            relevant,
            pitches,
            previous: None,
            pitch: [None; 54],
        }
    }

    pub fn observe(&mut self, now: [bool; 54], shifted: bool) -> Vec<(u8, bool)> {
        let mut edges = Vec::new();
        self.observe_into(now, shifted, &mut edges);
        edges
    }

    pub fn observe_into(&mut self, now: [bool; 54], shifted: bool, edges: &mut Vec<(u8, bool)>) {
        edges.clear();
        let Some(previous) = self.previous.replace(now) else {
            return;
        };
        // Pair Up with the original pitch, even after Shift changed.
        for code in 0..now.len() {
            if self.relevant[code]
                && previous[code]
                && !now[code]
                && let Some(pitch) = self.pitch[code].take()
            {
                edges.push((pitch, false));
            }
        }
        for code in 0..now.len() {
            if self.relevant[code] && !previous[code] && now[code] {
                self.pitch[code] = self.pitches[usize::from(shifted)][code];
                if let Some(pitch) = self.pitch[code] {
                    edges.push((pitch, true));
                }
            }
        }
    }

    pub fn sample(&mut self, target: &impl InputBackend) -> Result<Vec<(u8, bool)>, String> {
        let mut edges = Vec::new();
        self.sample_into(target, &mut edges)?;
        Ok(edges)
    }

    pub fn sample_into(
        &mut self,
        target: &impl InputBackend,
        edges: &mut Vec<(u8, bool)>,
    ) -> Result<(), String> {
        edges.clear();
        if !target.target_current() {
            return Err("Игровое окно потеряло фокус.".into());
        }
        let read = |key| {
            if !target.target_current() {
                return Err("Игровое окно потеряло фокус.".into());
            }
            let result = target.already_down(key);
            if !target.target_current() {
                return Err("Игровое окно потеряло фокус.".into());
            }
            result
        };
        let shift = read(PhysicalKey(0x2a))? || read(PhysicalKey(0x36))?;
        let mut now = [false; 54];
        for (code, slot) in now.iter_mut().enumerate() {
            if self.relevant[code] {
                *slot = read(PhysicalKey(code as u16))?;
            }
        }
        if !target.target_current() {
            return Err("Игровое окно потеряло фокус.".into());
        }
        self.observe_into(now, shift, edges);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::{input::Edge, launch::Config};
    use std::cell::Cell;

    #[test]
    fn commands_require_fresh_press_and_stop_has_priority() {
        let mut controls = Controls::default();
        assert_eq!(controls.observe([true, false, false]), None);
        assert_eq!(controls.observe([true, false, false]), None);
        assert_eq!(controls.observe([false; 3]), None);
        assert_eq!(controls.observe([true, false, false]), Some(Command::Start));
        assert_eq!(controls.observe([true, true, false]), Some(Command::Pause));
        assert_eq!(controls.observe([false; 3]), None);
        assert_eq!(controls.observe([true; 3]), Some(Command::Stop));
        controls.forget();
        assert_eq!(controls.observe([true; 3]), None);
    }

    #[test]
    fn disabled_commands_are_never_read_and_remaining_commands_keep_edge_priority() {
        struct Keyboard {
            down: Cell<bool>,
            reads: std::cell::RefCell<Vec<PhysicalKey>>,
        }
        impl InputBackend for Keyboard {
            fn target_current(&self) -> bool {
                true
            }
            fn already_down(&self, key: PhysicalKey) -> Result<bool, String> {
                self.reads.borrow_mut().push(key);
                Ok(self.down.get())
            }
            fn send(&mut self, _: PhysicalKey, _: Edge) -> Result<(), String> {
                panic!("observation must not send input")
            }
        }

        let defaults = TransportKeys::for_voice(Config::default().voice);
        for disabled in 0..8 {
            let keys = TransportKeys {
                start: defaults.start.filter(|_| disabled & 1 == 0),
                pause: defaults.pause.filter(|_| disabled & 2 == 0),
                stop: defaults.stop.filter(|_| disabled & 4 == 0),
            };
            let keyboard = Keyboard {
                down: Cell::new(false),
                reads: Default::default(),
            };
            let mut controls = Controls::default();
            assert_eq!(controls.sample(&keyboard, keys).unwrap(), None);
            assert_eq!(*keyboard.reads.borrow(), keys.active().collect::<Vec<_>>());
            keyboard.down.set(true);
            let expected = if keys.stop.is_some() {
                Some(Command::Stop)
            } else if keys.pause.is_some() {
                Some(Command::Pause)
            } else if keys.start.is_some() {
                Some(Command::Start)
            } else {
                None
            };
            assert_eq!(controls.sample(&keyboard, keys).unwrap(), expected);
            assert_eq!(controls.sample(&keyboard, keys).unwrap(), None);
            assert_eq!(keyboard.reads.borrow().len(), keys.active().count() * 3);
        }
    }

    #[test]
    fn observed_notes_ignore_initial_holds_and_pair_release_to_original_pitch() {
        let mut notes = Notes::new(crate::keys::Mapping::Virtual);
        let mut keys = [false; 54];
        keys[2] = true;
        assert!(notes.observe(keys, false).is_empty());
        keys[2] = false;
        assert!(notes.observe(keys, false).is_empty());
        keys[2] = true;
        assert_eq!(notes.observe(keys, true), [(37, true)]);
        assert!(notes.observe(keys, false).is_empty());
        keys[2] = false;
        assert_eq!(notes.observe(keys, false), [(37, false)]);
        keys[2] = true;
        assert_eq!(notes.observe(keys, false), [(36, true)]);
    }

    #[test]
    fn reusable_note_buffer_preserves_mapping_and_release_before_attack() {
        for mapping in [crate::keys::Mapping::Virtual, crate::keys::Mapping::Studio] {
            let mut notes = Notes::new(mapping);
            let mut edges = Vec::with_capacity(54);
            let capacity = edges.capacity();
            notes.observe_into([false; 54], false, &mut edges);
            assert!(edges.is_empty());
            for shifted in [false, true] {
                notes.observe_into([true; 54], shifted, &mut edges);
                let expected: Vec<_> = (0..54)
                    .filter_map(|code| mapping.pitch((code as isize) << 16, shifted))
                    .map(|pitch| (pitch, true))
                    .collect();
                assert_eq!(edges, expected);
                notes.observe_into([false; 54], !shifted, &mut edges);
                assert_eq!(
                    edges,
                    expected
                        .iter()
                        .map(|&(p, _)| (p, false))
                        .collect::<Vec<_>>()
                );
                assert_eq!(edges.capacity(), capacity);
            }
        }
        let mut notes = Notes::new(crate::keys::Mapping::Virtual);
        let mut edges = Vec::with_capacity(54);
        let mut keys = [false; 54];
        notes.observe_into(keys, false, &mut edges);
        keys[3] = true;
        notes.observe_into(keys, false, &mut edges);
        keys[3] = false;
        keys[2] = true;
        notes.observe_into(keys, true, &mut edges);
        assert_eq!(edges, [(38, false), (37, true)]);
    }

    struct Target {
        focus: Cell<bool>,
        reads: Cell<usize>,
        lose_during_read: bool,
        fail_read: bool,
    }

    impl InputBackend for Target {
        fn target_current(&self) -> bool {
            self.focus.get()
        }

        fn already_down(&self, _: PhysicalKey) -> Result<bool, String> {
            self.reads.set(self.reads.get() + 1);
            if self.lose_during_read {
                self.focus.set(false);
            }
            if self.fail_read {
                return Err("fixture read rejected".into());
            }
            Ok(false)
        }

        fn send(&mut self, _: PhysicalKey, _: Edge) -> Result<(), String> {
            panic!("observation must not send input")
        }
    }

    #[test]
    fn unfocused_target_is_not_sampled_and_focus_loss_invalidates_baseline() {
        let keys = TransportKeys::for_voice(Config::default().voice);
        let mut controls = Controls::default();
        let target = Target {
            focus: Cell::new(false),
            reads: Cell::new(0),
            lose_during_read: false,
            fail_read: false,
        };
        assert_eq!(controls.sample(&target, keys).unwrap(), None);
        assert_eq!(target.reads.get(), 0);
        target.focus.set(true);
        assert_eq!(controls.sample(&target, keys).unwrap(), None);
        assert_eq!(target.reads.get(), 3);
        let losing = Target {
            focus: Cell::new(true),
            reads: Cell::new(0),
            lose_during_read: true,
            fail_read: false,
        };
        assert_eq!(controls.sample(&losing, keys).unwrap(), None);
        assert_eq!(controls.observe([true, false, false]), None);
    }

    #[test]
    fn read_rejection_during_focus_loss_discards_sample_but_real_error_surfaces() {
        let keys = TransportKeys::for_voice(Config::default().voice);
        let mut controls = Controls::default();
        assert_eq!(controls.observe([false; 3]), None);
        let losing = Target {
            focus: Cell::new(true),
            reads: Cell::new(0),
            lose_during_read: true,
            fail_read: true,
        };
        assert_eq!(controls.sample(&losing, keys).unwrap(), None);
        assert_eq!(losing.reads.get(), 1);
        assert_eq!(controls.observe([true, false, false]), None);

        let broken = Target {
            focus: Cell::new(true),
            reads: Cell::new(0),
            lose_during_read: false,
            fail_read: true,
        };
        assert_eq!(
            controls.sample(&broken, keys).unwrap_err(),
            "fixture read rejected"
        );
        assert_eq!(controls.observe([true, false, false]), None);
    }

    #[test]
    fn chord_observer_stops_reading_as_soon_as_focus_is_lost() {
        let mut notes = Notes::new(crate::keys::Mapping::Virtual);
        let losing = Target {
            focus: Cell::new(true),
            reads: Cell::new(0),
            lose_during_read: true,
            fail_read: false,
        };
        assert!(notes.sample(&losing).is_err());
        assert_eq!(losing.reads.get(), 1);
    }
}
