//! Required physical-observer boundary. No implementation based on logical
//! GetAsyncKeyState is provided. Native observation must supply a complete
//! scoped stream and distinguish injected edges before this can go live.
use crate::acapella::{
    input::{Edge, InputBackend, TargetIdentity, slot},
    operation::OperationError,
    voice_key::PhysicalKey,
};
use std::{cell::Cell, rc::Rc};

pub const MAX_INPUT_EVENTS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Physical,
    Injected,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysicalEvent {
    pub session: u64,
    pub target: TargetIdentity,
    pub sequence: u64,
    pub at_ns: u64,
    pub key: PhysicalKey,
    pub edge: Edge,
    pub origin: Origin,
    pub repeat: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhysicalKeys([u64; 4]);
impl PhysicalKeys {
    pub fn set(&mut self, key: PhysicalKey, down: bool) -> Result<(), String> {
        let index = slot(key).ok_or("Неизвестная физическая клавиша наблюдателя.")?;
        let bit = 1u64 << (index % 64);
        if down {
            self.0[index / 64] |= bit;
        } else {
            self.0[index / 64] &= !bit;
        }
        Ok(())
    }
    pub fn contains(self, key: PhysicalKey) -> bool {
        slot(key).is_some_and(|index| self.0[index / 64] & (1u64 << (index % 64)) != 0)
    }
    pub fn shifted(self) -> bool {
        self.contains(PhysicalKey(0x2a)) || self.contains(PhysicalKey(0x36))
    }
    pub(super) fn system_modifier(self) -> bool {
        [0x1d, 0x38, 0xe01d, 0xe038, 0xe05b, 0xe05c]
            .into_iter()
            .any(|key| self.contains(PhysicalKey(key)))
    }
    pub(super) fn piano(self) -> bool {
        (2..=53)
            .filter(|&key| matches!(key, 2..=13 | 16..=27 | 30..=41 | 43..=53))
            .any(|key| self.contains(PhysicalKey(key)))
    }
    pub(super) fn reserved(self) -> bool {
        self.shifted() || self.system_modifier() || self.piano()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysicalSnapshot {
    pub session: u64,
    pub target: TargetIdentity,
    pub through_sequence: u64,
    pub at_ns: u64,
    pub held: PhysicalKeys,
}

/// `capture` drains every scoped event through the returned timestamp and
/// sequence, or reports a gap/overflow. `current` reads known physical holds
/// immediately before an output edge without consuming that input stream.
/// Both operations must read the captured target, never a replacement HWND.
/// All timestamps share the owner's monotonic nanosecond clock domain.
/// Snapshot time is its acquisition time, not the time of the last event;
/// the through-sequence stays monotonic for the entire retained session.
pub trait PhysicalObserver: Clone {
    fn capture(&self, events: &mut Vec<PhysicalEvent>) -> Result<PhysicalSnapshot, String>;
    fn current(&self) -> Result<PhysicalSnapshot, String>;
}

pub(super) struct Guarded<B, O> {
    pub backend: B,
    pub observer: O,
    pub session: u64,
    pub target: TargetIdentity,
    pub clock: Rc<Cell<u64>>,
}
impl<B: InputBackend, O: PhysicalObserver> Guarded<B, O> {
    fn physical(&self) -> Result<PhysicalKeys, String> {
        let observed = self.observer.current()?;
        if observed.session != self.session
            || observed.target != self.target
            || observed.at_ns < self.clock.get()
        {
            return Err("Физическое наблюдение относится к другой игровой сессии.".into());
        }
        Ok(observed.held)
    }
}
impl<B: InputBackend, O: PhysicalObserver> InputBackend for Guarded<B, O> {
    fn target_identity(&self) -> Option<TargetIdentity> {
        self.backend.target_identity()
    }
    fn confirmed_keys_clean(&self) -> bool {
        self.backend.confirmed_keys_clean()
    }
    fn target_current(&self) -> bool {
        self.backend.target_identity() == Some(self.target) && self.backend.target_current()
    }
    fn check_target(&self) -> Result<(), OperationError> {
        if self.backend.target_identity() != Some(self.target) {
            return Err("Физическое наблюдение относится к другой игровой сессии.".into());
        }
        self.backend.check_target()
    }
    fn already_down(&self, key: PhysicalKey) -> Result<bool, String> {
        self.already_down_cancellable(key).map_err(String::from)
    }
    fn already_down_cancellable(&self, key: PhysicalKey) -> Result<bool, OperationError> {
        Ok(self.physical()?.contains(key) || self.backend.already_down_cancellable(key)?)
    }
    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
        self.send_cancellable(key, edge).map_err(String::from)
    }
    fn send_cancellable(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), OperationError> {
        // Broker UP is an acknowledged no-op after its independent owner
        // confirmed empty keys, even after that helper/observer has closed.
        if edge == Edge::Up && self.backend.confirmed_keys_clean() {
            return self.backend.send_cancellable(key, edge);
        }
        let physical = self.physical()?;
        if physical.contains(key)
            || edge == Edge::Down
                && (physical.shifted()
                    || physical.system_modifier()
                    || matches!(key.0, 0x2a | 0x36) && physical.piano())
        {
            return Err("Физическое нажатие конфликтует с автоматическим владением.".into());
        }
        self.backend.send_cancellable(key, edge)
    }
    fn diagnostic_observed(&self) -> bool {
        self.backend.diagnostic_observed()
    }
    fn diagnostic_qpc(&self) -> Option<u64> {
        self.backend.diagnostic_qpc()
    }
}
