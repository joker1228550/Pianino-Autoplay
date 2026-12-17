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
        for (slot, key) in now.iter_mut().zip([keys.start, keys.pause, keys.stop]) {
            if !target.target_current() {
                self.forget();
                return Ok(None);
            }
            *slot = target.already_down(key)?;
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
pub fn voice_still_down(
    target: &impl InputBackend,
    voice: PhysicalKey,
) -> Result<bool, String> {
    if !target.target_current() {
        return Ok(false);
    }
    Ok(target.already_down(voice)? && target.target_current())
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

    struct Target {
        focus: Cell<bool>,
        reads: Cell<usize>,
        lose_during_read: bool,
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
        let target = Target { focus: Cell::new(false), reads: Cell::new(0), lose_during_read: false };
        assert_eq!(controls.sample(&target, keys).unwrap(), None);
        assert_eq!(target.reads.get(), 0);
        target.focus.set(true);
        assert_eq!(controls.sample(&target, keys).unwrap(), None);
        assert_eq!(target.reads.get(), 3);
        let losing = Target { focus: Cell::new(true), reads: Cell::new(0), lose_during_read: true };
        assert_eq!(controls.sample(&losing, keys).unwrap(), None);
        assert_eq!(controls.observe([true, false, false]), None);
    }
}
