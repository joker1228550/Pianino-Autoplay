//! Ordinary Studio shortcuts for the independently reviewed MIDI-only route.
//! P09 has its own voice-safe assignments. An unsupported game shortcut is
//! never silently replaced by a default or by a musical key.
use crate::{
    acapella::{
        input::InputBackend, live_input::Command, operation::OperationError, voice_key::PhysicalKey,
    },
    shortcut_key::{self, CTRL},
};
use pianino_assist::majestic::Layout;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Binding {
    key: PhysicalKey,
    ctrl: bool,
}

fn physical(vk: u16) -> Option<PhysicalKey> {
    let code = match vk {
        0x08 => 0x0e, // Backspace
        0x21 => 0xe049,
        0x22 => 0xe051,
        0x23 => 0xe04f,
        0x24 => 0xe047,
        0x2d => 0xe052,
        0x70..=0x79 => 0x3b + vk - 0x70,
        0x7a => 0x57,
        0x7b => 0x58,
        0x7c..=0x86 => 0x64 + vk - 0x7c,
        0x87 => 0x76,
        // Letters/digits, including Ctrl chords, overlap the piano.
        // Synthetic musical Down must never trigger a transport command.
        _ => return None,
    };
    Some(PhysicalKey(code))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MidiCommands {
    raw: [u16; 3],
    bindings: [Option<Binding>; 3],
}

impl MidiCommands {
    pub fn from_shortcuts(raw: [u16; 3]) -> Self {
        Self {
            raw,
            bindings: raw.map(|value| {
                if value & !0x1ff != 0 {
                    return None;
                }
                Some(Binding {
                    key: physical(value & 255)?,
                    ctrl: value & CTRL != 0,
                })
            }),
        }
    }

    /// All three commands can be removed. The no-activation mouse strip
    /// and the independent cancellation/cleanup owner remain mandatory.
    pub fn validate(&self, layout: &Layout) -> Result<(), &'static str> {
        for (index, binding) in self.bindings.iter().copied().enumerate() {
            let Some(binding) = binding else { continue };
            if self.bindings[..index].contains(&Some(binding))
                || layout
                    .iter()
                    .flatten()
                    .any(|note| u16::from(note.code) == binding.key.0)
            {
                return Err("Команда MIDI конфликтует с нотой или другой клавишей.");
            }
        }
        Ok(())
    }

    pub fn active(self) -> impl Iterator<Item = PhysicalKey> {
        self.bindings
            .into_iter()
            .flatten()
            .map(|binding| binding.key)
    }

    pub fn label(&self, index: usize) -> String {
        let Some(&raw) = self.raw.get(index) else {
            return "мышью".into();
        };
        if self.bindings[index].is_some() {
            shortcut_key::name(raw)
        } else if raw == 0 {
            "мышью".into()
        } else {
            format!("мышью ({})", shortcut_key::name(raw))
        }
    }

    pub fn start_hint(&self) -> String {
        if self.bindings[0].is_some() {
            format!("«Старт» на панели или {}", self.label(0))
        } else {
            "«Старт» на панели".into()
        }
    }

    pub fn has_unsupported(&self) -> bool {
        self.raw
            .iter()
            .zip(self.bindings)
            .any(|(&raw, binding)| raw != 0 && binding.is_none())
    }

    /// Assist must not turn a transport shortcut into Ctrl plus a live
    /// automatically held piano key. Other routes retain their own policy.
    pub fn has_ctrl_binding(&self) -> bool {
        self.bindings.iter().flatten().any(|binding| binding.ctrl)
    }

    /// The physical Assist observer admits only plain, non-musical keys.
    /// Keep disabled slots in place so optional shortcuts retain their role.
    #[cfg(any(windows, test))]
    pub(crate) fn plain_keys(self) -> Result<[Option<PhysicalKey>; 3], &'static str> {
        if self.has_ctrl_binding() {
            return Err("Игровой Assist требует команду без Ctrl.");
        }
        Ok(self
            .bindings
            .map(|binding| binding.map(|binding| binding.key)))
    }
}

#[derive(Default)]
pub struct MidiControls {
    previous: Option<[bool; 3]>,
}

impl MidiControls {
    fn read(target: &impl InputBackend, key: PhysicalKey) -> Result<Option<bool>, OperationError> {
        target.read_physical_cancellable(key)
    }

    pub fn sample(
        &mut self,
        target: &impl InputBackend,
        commands: MidiCommands,
    ) -> Result<Option<Command>, String> {
        self.sample_cancellable(target, commands)
            .map_err(Into::into)
    }

    pub fn sample_cancellable(
        &mut self,
        target: &impl InputBackend,
        commands: MidiCommands,
    ) -> Result<Option<Command>, OperationError> {
        let result = self.sample_current(target, commands);
        match result {
            Ok(Some(command)) => Ok(command),
            Ok(None) => {
                self.previous = None;
                Ok(None)
            }
            Err(error) => {
                self.previous = None;
                Err(error)
            }
        }
    }

    // Outer None: lost target. Inner None: valid sample without a command.
    fn sample_current(
        &mut self,
        target: &impl InputBackend,
        commands: MidiCommands,
    ) -> Result<Option<Option<Command>>, OperationError> {
        if !target.check_physical_cancellable()? {
            return Ok(None);
        }
        let mut now = [false; 3];
        for (slot, binding) in now.iter_mut().zip(commands.bindings) {
            if let Some(binding) = binding {
                let Some(down) = Self::read(target, binding.key)? else {
                    return Ok(None);
                };
                *slot = down;
            }
        }
        if !target.check_physical_cancellable()? {
            return Ok(None);
        }
        let Some(before) = self.previous.replace(now) else {
            return Ok(Some(None));
        };
        let fresh = |i: usize| now[i] && !before[i];
        if !fresh(0) && !fresh(1) && !fresh(2) {
            return Ok(Some(None));
        }
        // Only query modifiers on a real new configured key edge. Changing
        // Ctrl while a base key is held never produces another command.
        // Shift is intentionally not sampled: the musical driver owns it.
        let mut modifiers = [false; 6];
        for (slot, code) in modifiers
            .iter_mut()
            .zip([0x1d, 0xe01d, 0x38, 0xe038, 0xe05b, 0xe05c])
        {
            let Some(down) = Self::read(target, PhysicalKey(code))? else {
                return Ok(None);
            };
            *slot = down;
        }
        if !target.check_physical_cancellable()? {
            return Ok(None);
        }
        if modifiers[2..].iter().any(|&down| down) {
            return Ok(Some(None));
        }
        let ctrl = modifiers[0] || modifiers[1];
        for (i, command) in [(2, Command::Stop), (1, Command::Pause), (0, Command::Start)] {
            if fresh(i) && commands.bindings[i].is_some_and(|b| b.ctrl == ctrl) {
                return Ok(Some(Some(command)));
            }
        }
        Ok(Some(None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::input::Edge;
    use pianino_assist::majestic::Key;
    use std::{
        cell::{Cell, RefCell},
        collections::BTreeSet,
    };

    #[derive(Default)]
    struct Target {
        focus: Cell<bool>,
        stopped: Cell<bool>,
        keys: RefCell<BTreeSet<u16>>,
        reads: RefCell<Vec<u16>>,
        lose_on: Cell<Option<u16>>,
        stop_on: Cell<Option<u16>>,
        fault_on: Cell<Option<u16>>,
    }

    impl Target {
        fn current() -> Self {
            Self {
                focus: Cell::new(true),
                ..Self::default()
            }
        }

        fn down(&self, keys: &[u16]) {
            *self.keys.borrow_mut() = keys.iter().copied().collect();
        }
    }

    impl InputBackend for Target {
        fn target_current(&self) -> bool {
            self.focus.get() && !self.stopped.get()
        }

        fn check_physical_cancellable(&self) -> Result<bool, OperationError> {
            if !self.focus.get() {
                Ok(false)
            } else if self.stopped.get() {
                Err(OperationError::Cancelled)
            } else {
                Ok(true)
            }
        }

        fn already_down(&self, key: PhysicalKey) -> Result<bool, String> {
            self.reads.borrow_mut().push(key.0);
            if self.lose_on.get() == Some(key.0) {
                self.focus.set(false);
            }
            if self.stop_on.get() == Some(key.0) {
                self.stopped.set(true);
            }
            if self.fault_on.get() == Some(key.0) {
                return Err("physical command read fault".into());
            }
            Ok(self.keys.borrow().contains(&key.0))
        }

        fn send(&mut self, _: PhysicalKey, _: Edge) -> Result<(), String> {
            panic!("command observation must never send input");
        }
    }

    #[test]
    fn ordinary_defaults_and_every_optional_combination_are_independent_of_voice() {
        for disabled in 0..8 {
            let raw = std::array::from_fn(|i| {
                if disabled & (1 << i) == 0 {
                    0x71 + i as u16
                } else {
                    0
                }
            });
            let commands = MidiCommands::from_shortcuts(raw);
            assert!(commands.validate(&[None; 128]).is_ok());
            let expected: Vec<_> = raw
                .into_iter()
                .filter(|&key| key != 0)
                .map(|key| PhysicalKey(0x3b + key - 0x70))
                .collect();
            assert_eq!(commands.active().collect::<Vec<_>>(), expected);
            let target = Target::current();
            let mut controls = MidiControls::default();
            assert_eq!(controls.sample(&target, commands).unwrap(), None);
            assert_eq!(
                *target.reads.borrow(),
                expected.iter().map(|key| key.0).collect::<Vec<_>>()
            );
            target.down(&[0x3c, 0x3d, 0x3e]);
            let command = if raw[2] != 0 {
                Some(Command::Stop)
            } else if raw[1] != 0 {
                Some(Command::Pause)
            } else if raw[0] != 0 {
                Some(Command::Start)
            } else {
                None
            };
            assert_eq!(controls.sample(&target, commands).unwrap(), command);
            assert_eq!(controls.sample(&target, commands).unwrap(), None);
        }
        let defaults = MidiCommands::from_shortcuts([0x71, 0x72, 0x73]);
        assert_eq!(defaults.label(0), "F2");
        assert_eq!(defaults.label(2), "F4");
        assert!(!defaults.has_ctrl_binding());
        assert!(!MidiCommands::from_shortcuts([0, 0, 0]).has_ctrl_binding());
    }

    #[test]
    fn supported_physical_keys_and_conflicts_have_no_implicit_fallback() {
        for vk in 0x70..=0x87 {
            assert!(physical(vk).is_some());
        }
        assert_eq!(physical(0x87), Some(PhysicalKey(0x76)));
        assert_eq!(physical(0x2d), Some(PhysicalKey(0xe052)));
        let unavailable = MidiCommands::from_shortcuts([CTRL + 0x41, 0, CTRL + 0x30]);
        assert!(unavailable.has_unsupported());
        assert_eq!(unavailable.active().count(), 0);
        assert_eq!(unavailable.label(0), "мышью (Ctrl+A)");
        assert_eq!(unavailable.start_hint(), "«Старт» на панели");
        let commands = MidiCommands::from_shortcuts([0x71, CTRL + 0x71, 0x73]);
        assert!(commands.validate(&[None; 128]).is_ok());
        assert!(commands.has_ctrl_binding());
        let duplicate = MidiCommands::from_shortcuts([0x71, 0x71, 0]);
        assert!(duplicate.validate(&[None; 128]).is_err());
        let mut layout: Layout = [None; 128];
        layout[60] = Some(Key {
            code: 0x3c,
            shift: false,
        });
        assert!(commands.validate(&layout).is_err());
    }

    #[test]
    fn ctrl_chords_need_a_fresh_base_edge_and_alt_windows_never_trigger() {
        let target = Target::current();
        let commands = MidiCommands::from_shortcuts([0x71, CTRL + 0x71, 0x73]);
        let mut controls = MidiControls::default();
        target.down(&[0x3c]);
        assert_eq!(controls.sample(&target, commands).unwrap(), None);
        target.down(&[0x3c, 0x1d]);
        assert_eq!(controls.sample(&target, commands).unwrap(), None);
        target.down(&[0x1d]);
        assert_eq!(controls.sample(&target, commands).unwrap(), None);
        target.down(&[0x3c, 0x1d]);
        assert_eq!(
            controls.sample(&target, commands).unwrap(),
            Some(Command::Pause)
        );
        target.down(&[]);
        controls.sample(&target, commands).unwrap();
        for modifier in [0x38, 0xe038, 0xe05b, 0xe05c] {
            target.down(&[0x3e, modifier]);
            assert_eq!(controls.sample(&target, commands).unwrap(), None);
            target.down(&[]);
            controls.sample(&target, commands).unwrap();
        }
        target.down(&[0x3c, 0x3e]);
        assert_eq!(
            controls.sample(&target, commands).unwrap(),
            Some(Command::Stop)
        );
    }

    #[test]
    fn lost_focus_during_key_or_modifier_read_discards_the_whole_sample() {
        let commands = MidiCommands::from_shortcuts([0x71, 0, 0x73]);
        for code in [0x3c, 0x1d] {
            let target = Target::current();
            let mut controls = MidiControls::default();
            controls.sample(&target, commands).unwrap();
            target.down(&[0x3c]);
            target.lose_on.set(Some(code));
            assert_eq!(controls.sample(&target, commands).unwrap(), None);
            target.lose_on.set(None);
            target.focus.set(true);
            assert_eq!(controls.sample(&target, commands).unwrap(), None);
            target.down(&[]);
            controls.sample(&target, commands).unwrap();
            target.down(&[0x3c]);
            assert_eq!(
                controls.sample(&target, commands).unwrap(),
                Some(Command::Start)
            );
        }
    }

    #[test]
    fn command_read_fault_survives_a_later_stop_or_focus_change_and_resets_baseline() {
        let commands = MidiCommands::from_shortcuts([0x71, 0, 0x73]);
        for code in [0x3c, 0x1d] {
            for lose_focus in [false, true] {
                let target = Target::current();
                let mut controls = MidiControls::default();
                controls.sample_cancellable(&target, commands).unwrap();
                target.down(&[0x3c]);
                target.fault_on.set(Some(code));
                target.stop_on.set(Some(code));
                target.lose_on.set(lose_focus.then_some(code));
                assert_eq!(
                    controls.sample_cancellable(&target, commands),
                    Err(OperationError::Fault("physical command read fault".into()))
                );
                assert!(controls.previous.is_none());
                target.fault_on.set(None);
                target.stop_on.set(None);
                target.lose_on.set(None);
                target.stopped.set(false);
                target.focus.set(true);
                assert_eq!(controls.sample_cancellable(&target, commands), Ok(None));
                target.down(&[]);
                controls.sample_cancellable(&target, commands).unwrap();
                target.down(&[0x3c]);
                assert_eq!(
                    controls.sample_cancellable(&target, commands),
                    Ok(Some(Command::Start))
                );
            }
        }
    }

    #[test]
    fn stop_during_successful_command_read_is_typed_cancellation_not_focus_discard() {
        let commands = MidiCommands::from_shortcuts([0x71, 0, 0x73]);
        for code in [0x3c, 0x1d] {
            let target = Target::current();
            let mut controls = MidiControls::default();
            controls.sample_cancellable(&target, commands).unwrap();
            target.down(&[0x3c]);
            target.stop_on.set(Some(code));
            assert_eq!(
                controls.sample_cancellable(&target, commands),
                Err(OperationError::Cancelled)
            );
            assert!(controls.previous.is_none());
        }
        let target = Target::current();
        target.stopped.set(true);
        assert_eq!(
            MidiControls::default()
                .sample_cancellable(&target, MidiCommands::from_shortcuts([0, 0, 0])),
            Err(OperationError::Cancelled)
        );
        assert!(target.reads.borrow().is_empty());
    }
}
