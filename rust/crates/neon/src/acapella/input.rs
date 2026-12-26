//! B06: session-local ownership of physical scan-code edges. The backend
//! is never a keyboard hook and the ledger never releases an unowned key.
//! Only the explicit performance coordinator may instantiate a live backend.

use super::{
    operation::OperationError,
    voice_key::{PhysicalKey, VoiceKey, interaction_allowed},
};
use pianino_assist::majestic::Layout;

#[cfg(windows)]
pub mod supervisor;
#[cfg(windows)]
pub mod windows;

// The wire format and accepted-key ledger are portable. Exercise their
// exact production code on non-Windows CI too; the native worker keeps its
// separate real-process Windows tests.
#[cfg(all(test, not(windows)))]
#[allow(dead_code)]
mod portable_supervisor_protocol {
    mod protocol {
        include!("input/supervisor/protocol.rs");
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Down,
    Up,
}

/// Exact retained target identity. A title or a rediscovered process name
/// cannot stand in for this window/thread/process tuple.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetIdentity {
    window: u64,
    thread: u32,
    process: u32,
}
impl TargetIdentity {
    pub fn new(window: u64, thread: u32, process: u32) -> Option<Self> {
        (window != 0 && thread != 0 && process != 0).then_some(Self {
            window,
            thread,
            process,
        })
    }
}

/// Down must check the selected foreground target again at delivery.
/// Up is only used for previously acknowledged owned keys, including
/// cleanup after focus loss. Errors must not pretend an edge was accepted.
pub trait InputBackend {
    fn target_current(&self) -> bool;
    fn already_down(&self, key: PhysicalKey) -> Result<bool, String>;
    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String>;
    /// Typed admission for a new operation. Only an implementation with the
    /// coordinator's explicit Stop token may report Cancelled. A legacy
    /// boolean refusal remains a Fault, including a real focus loss.
    fn check_target(&self) -> Result<(), OperationError> {
        if self.target_current() {
            Ok(())
        } else {
            Err(UNSAFE.into())
        }
    }
    fn already_down_cancellable(&self, key: PhysicalKey) -> Result<bool, OperationError> {
        self.already_down(key).map_err(Into::into)
    }
    /// Scoped physical observation may discard a sample when the retained
    /// foreground target is absent. An owner-aware backend must still
    /// distinguish its explicit Stop from helper/protocol failures.
    fn check_physical_cancellable(&self) -> Result<bool, OperationError> {
        Ok(self.target_current())
    }
    /// None discards an otherwise successful sample after a focus change.
    /// A read's own error always wins over a subsequent Stop/focus check.
    fn read_physical_cancellable(&self, key: PhysicalKey) -> Result<Option<bool>, OperationError> {
        if !self.check_physical_cancellable()? {
            return Ok(None);
        }
        let held = self.already_down_cancellable(key)?;
        Ok(self.check_physical_cancellable()?.then_some(held))
    }
    /// An accepted Down must return Ok so the ledger can retain ownership
    /// before its next admission check. Up must remain available after Stop;
    /// cancellation alone cannot acknowledge or discard an owned release.
    fn send_cancellable(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), OperationError> {
        self.send(key, edge).map_err(Into::into)
    }
    fn target_identity(&self) -> Option<TargetIdentity> {
        None
    }
    /// Independent owner's positive empty-key receipt, not a local ledger
    /// count. Only the supervised backend may affirm this after cleanup.
    fn confirmed_keys_clean(&self) -> bool {
        false
    }
    /// Only the owned native sender supplies delivery observations. Test and
    /// non-sending backends remain unobserved by default.
    fn diagnostic_observed(&self) -> bool {
        false
    }
    /// QPC converted to WASAPI's 100ns units, sampled after SendInput accepted
    /// the most recent edge. None is an explicit gap, never GUI receipt time.
    fn diagnostic_qpc(&self) -> Option<u64> {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    Voice,
    Interaction,
    Music,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Preparing,
    Playing,
    Paused,
    Faulted,
    Stopped,
}

pub(super) fn slot(key: PhysicalKey) -> Option<usize> {
    match key.0 {
        1..=0x7f => Some(key.0 as usize),
        0xe001..=0xe07f => Some((key.0 & 0x7f) as usize + 128),
        _ => None,
    }
}

fn from_slot(index: usize) -> PhysicalKey {
    PhysicalKey(if index < 128 {
        index as u16
    } else {
        0xe000 | (index as u16 - 128)
    })
}

fn shift(key: PhysicalKey) -> bool {
    matches!(key.0, 0x2a | 0x36)
}

const STALE: &str = "Команда относится к другой сессии.";
const UNSAFE: &str = "Игровое окно больше не является активной целью.";
const BUSY: &str = "Клавиша уже удерживается или принадлежит другому владельцу.";
const PHASE: &str = "Клавиша недоступна в текущей фазе выступления.";

pub struct Ledger<B: InputBackend> {
    backend: B,
    session: u64,
    voice: Option<VoiceKey>,
    interaction: Option<PhysicalKey>,
    auto_interaction: bool,
    interaction_done: bool,
    music: [bool; 256],
    held: [Option<Owner>; 256],
    pitches: [[i16; 256]; 2],
    sounding: [Option<u8>; 256],
    phase: Phase,
}

impl<B: InputBackend> Ledger<B> {
    /// Revalidate the voice key against the exact runtime music layout and
    /// active shortcut bases. E may be a note after seating, but never
    /// overlaps an active voice or shortcut. No input is sent here.
    pub fn new(
        backend: B,
        session: u64,
        voice: VoiceKey,
        interaction: PhysicalKey,
        auto_interaction: bool,
        layout: &Layout,
        shortcuts: &[PhysicalKey],
    ) -> Result<Self, String> {
        Self::new_cancellable(
            backend,
            session,
            voice,
            interaction,
            auto_interaction,
            layout,
            shortcuts,
        )
        .map_err(Into::into)
    }

    pub fn new_cancellable(
        backend: B,
        session: u64,
        voice: VoiceKey,
        interaction: PhysicalKey,
        auto_interaction: bool,
        layout: &Layout,
        shortcuts: &[PhysicalKey],
    ) -> Result<Self, OperationError> {
        if session == 0
            || !interaction_allowed(interaction)
            || shortcuts.contains(&interaction)
            || !voice.allows_action_key(interaction)
        {
            return Err("Недопустимое назначение клавиши взаимодействия.".into());
        }
        let (music, pitches) = Self::music_layout(layout)?;
        let voice_index = slot(voice.physical()).ok_or("Неизвестная голосовая клавиша.")?;
        if shortcuts.iter().any(|&key| !voice.allows_action_key(key)) {
            return Err("Горячая клавиша образует системное сочетание с удерживаемым Alt.".into());
        }
        if music[voice_index]
            || VoiceKey::validate(voice.physical(), interaction, shortcuts).is_err()
        {
            return Err("Голосовая клавиша конфликтует с раскладкой или командами.".into());
        }
        backend.check_target()?;
        Ok(Self {
            backend,
            session,
            voice: Some(voice),
            interaction: Some(interaction),
            auto_interaction,
            interaction_done: false,
            music,
            held: [None; 256],
            pitches,
            sounding: [None; 256],
            phase: Phase::Preparing,
        })
    }

    /// Explicit notes-only owner. No voice or seating command can be
    /// issued; the musician must manually sit at the selected piano.
    pub fn new_music_only(
        backend: B,
        session: u64,
        layout: &Layout,
        shortcuts: &[PhysicalKey],
    ) -> Result<Self, String> {
        Self::new_music_only_cancellable(backend, session, layout, shortcuts).map_err(Into::into)
    }

    pub fn new_music_only_cancellable(
        backend: B,
        session: u64,
        layout: &Layout,
        shortcuts: &[PhysicalKey],
    ) -> Result<Self, OperationError> {
        let (music, pitches) = Self::music_layout(layout)?;
        if session == 0
            || !music.iter().any(|&key| key)
            || shortcuts
                .iter()
                .any(|key| slot(*key).is_none_or(|i| music[i]))
        {
            return Err("Недопустимая цель или конфликт музыкальных клавиш.".into());
        }
        backend.check_target()?;
        Ok(Self {
            backend,
            session,
            voice: None,
            interaction: None,
            auto_interaction: false,
            interaction_done: false,
            music,
            held: [None; 256],
            pitches,
            sounding: [None; 256],
            phase: Phase::Preparing,
        })
    }

    fn music_layout(layout: &Layout) -> Result<([bool; 256], [[i16; 256]; 2]), String> {
        let mut music = [false; 256];
        let mut pitches = [[-1; 256]; 2];
        for (pitch, key) in layout
            .iter()
            .enumerate()
            .filter_map(|(i, k)| k.map(|k| (i, k)))
        {
            let index =
                slot(PhysicalKey(u16::from(key.code))).ok_or("Неизвестная музыкальная клавиша.")?;
            // Only the piano's supported physical keys, never system actions.
            if !matches!(key.code, 2..=13 | 16..=27 | 30..=41 | 43..=53) {
                return Err("Недопустимая музыкальная раскладка.".into());
            }
            music[index] = true;
            let previous = &mut pitches[usize::from(key.shift)][index];
            *previous = if *previous == -1 { pitch as i16 } else { -2 }; // ambiguous aliases are not guessed
            if key.shift {
                music[0x2a] = true;
                music[0x36] = true;
            }
        }
        Ok((music, pitches))
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn session(&self) -> u64 {
        self.session
    }

    pub fn matches_config(&self, config: super::launch::Config) -> bool {
        self.voice == Some(config.voice)
            && self.interaction == Some(config.interaction)
            && self.auto_interaction == config.automatic_interaction
    }

    pub fn is_music_only(&self) -> bool {
        self.voice.is_none() && self.interaction.is_none()
    }

    pub fn voice_held(&self) -> bool {
        self.voice.is_some_and(|voice| {
            self.held[slot(voice.physical()).expect("validated key")] == Some(Owner::Voice)
        })
    }

    fn voice_ready(&self) -> bool {
        self.voice.is_none() || self.voice_held()
    }

    pub fn held_count(&self) -> usize {
        self.held.iter().flatten().count()
    }

    pub fn target_current(&self) -> bool {
        self.backend.target_current()
    }

    pub fn check_target(&self) -> Result<(), OperationError> {
        self.backend.check_target()
    }

    pub fn owned_music(&self, key: PhysicalKey) -> bool {
        slot(key).is_some_and(|index| self.held[index] == Some(Owner::Music))
    }

    pub fn confirmed_keys_clean(&self) -> bool {
        self.backend.confirmed_keys_clean()
    }

    fn check_session(&self, session: u64) -> Result<(), String> {
        if session != self.session {
            Err(STALE.into())
        } else {
            Ok(())
        }
    }

    fn operation_failed<T>(&mut self, error: OperationError) -> Result<T, OperationError> {
        if matches!(error, OperationError::Fault(_)) {
            self.phase = Phase::Faulted;
        }
        Err(error)
    }

    fn press(&mut self, key: PhysicalKey, owner: Owner) -> Result<(), OperationError> {
        let index = slot(key).ok_or("Неизвестная клавиша.")?;
        if self.held[index].is_some() {
            return self.operation_failed(BUSY.into());
        }
        if let Err(error) = self.backend.check_target() {
            return self.operation_failed(error);
        }
        match self.backend.already_down_cancellable(key) {
            Ok(false) => {}
            Ok(true) => return self.operation_failed(BUSY.into()),
            Err(error) => return self.operation_failed(error),
        }
        let shifted =
            self.held[0x2a] == Some(Owner::Music) || self.held[0x36] == Some(Owner::Music);
        let pitch = u8::try_from(self.pitches[usize::from(shifted)][index]).ok();
        let result = self.backend.send_cancellable(key, Edge::Down);
        self.observe(key, owner, pitch, Edge::Down, result.is_ok());
        if let Err(error) = result {
            return self.operation_failed(error);
        }
        // Record acceptance before a post-delivery focus check. If focus
        // changed concurrently, the cleanup path still knows this key.
        self.held[index] = Some(owner);
        if owner == Owner::Music && !shift(key) {
            self.sounding[index] = pitch;
        }
        if let Err(error) = self.backend.check_target() {
            return self.operation_failed(error);
        }
        Ok(())
    }

    fn release(&mut self, key: PhysicalKey, owner: Owner) -> Result<(), OperationError> {
        let index = slot(key).ok_or("Неизвестная клавиша.")?;
        if self.held[index] != Some(owner) {
            return Err("Отпускание чужой или уже отпущенной клавиши запрещено.".into());
        }
        let result = self.backend.send_cancellable(key, Edge::Up);
        self.observe(key, owner, self.sounding[index], Edge::Up, result.is_ok());
        if let Err(error) = result {
            return self.operation_failed(error);
        }
        self.held[index] = None;
        self.sounding[index] = None;
        Ok(())
    }

    fn observe(
        &self,
        key: PhysicalKey,
        owner: Owner,
        pitch: Option<u8>,
        edge: Edge,
        accepted: bool,
    ) {
        if owner != Owner::Music || shift(key) || !self.backend.diagnostic_observed() {
            return;
        }
        use pianino_output::loopback::trace::{self, Note};
        let stamp = self.backend.diagnostic_qpc();
        if accepted || stamp.is_some() {
            trace::accepted(pitch.zip(stamp).map(|(pitch, qpc)| Note {
                session: self.session,
                pitch,
                down: edge == Edge::Down,
                qpc,
            }));
        }
        // Rejected/lost ACKs can cause the independent owner to release keys
        // without a parent observation. Never call that a complete trace.
        if !accepted {
            trace::accepted(None);
        }
    }

    /// Only Launch::HoldVoice should call this.
    pub fn hold_voice(&mut self, session: u64) -> Result<(), String> {
        self.hold_voice_cancellable(session).map_err(Into::into)
    }

    pub fn hold_voice_cancellable(&mut self, session: u64) -> Result<(), OperationError> {
        self.check_session(session)?;
        if self.phase != Phase::Preparing {
            return Err(PHASE.into());
        }
        let voice = self.voice.ok_or(PHASE)?;
        self.press(voice.physical(), Owner::Voice)
    }

    /// The caller must execute the 1000 ms Launch delay first. The two
    /// interaction edges are separate so the coordinator can hold E for
    /// its validated interaction interval without blocking the UI thread.
    pub fn interaction_down(&mut self, session: u64) -> Result<(), String> {
        self.interaction_down_cancellable(session)
            .map_err(Into::into)
    }

    pub fn interaction_down_cancellable(&mut self, session: u64) -> Result<(), OperationError> {
        self.check_session(session)?;
        if self.phase != Phase::Preparing
            || !self.auto_interaction
            || !self.voice_held()
            || self.interaction_done
        {
            return Err(PHASE.into());
        }
        self.press(self.interaction.ok_or(PHASE)?, Owner::Interaction)
    }

    pub fn interaction_up(&mut self, session: u64) -> Result<(), String> {
        self.interaction_up_cancellable(session).map_err(Into::into)
    }

    pub fn interaction_up_cancellable(&mut self, session: u64) -> Result<(), OperationError> {
        self.check_session(session)?;
        if self.phase != Phase::Preparing {
            return Err(PHASE.into());
        }
        self.release(self.interaction.ok_or(PHASE)?, Owner::Interaction)?;
        self.interaction_done = true;
        Ok(())
    }

    /// The coordinator calls this only after Launch's seating delay or
    /// explicit manual-ready acknowledgement, not on a raw E key event.
    pub fn enter_playing(&mut self, session: u64) -> Result<(), String> {
        self.enter_playing_cancellable(session).map_err(Into::into)
    }

    pub fn enter_playing_cancellable(&mut self, session: u64) -> Result<(), OperationError> {
        self.check_session(session)?;
        if self.phase != Phase::Preparing
            || !self.voice_ready()
            || self.auto_interaction && !self.interaction_done
        {
            return Err(PHASE.into());
        }
        if let Err(error) = self.backend.check_target() {
            return self.operation_failed(error);
        }
        self.phase = Phase::Playing;
        Ok(())
    }

    pub fn music_down(&mut self, session: u64, key: PhysicalKey) -> Result<(), String> {
        self.music_down_cancellable(session, key)
            .map_err(Into::into)
    }

    pub fn music_down_cancellable(
        &mut self,
        session: u64,
        key: PhysicalKey,
    ) -> Result<(), OperationError> {
        self.check_session(session)?;
        if self.phase != Phase::Playing
            || !self.voice_ready()
            || !slot(key).is_some_and(|i| self.music[i])
        {
            return Err(PHASE.into());
        }
        self.press(key, Owner::Music)
    }

    pub fn music_up(&mut self, session: u64, key: PhysicalKey) -> Result<(), String> {
        self.music_up_cancellable(session, key).map_err(Into::into)
    }

    pub fn music_up_cancellable(
        &mut self,
        session: u64,
        key: PhysicalKey,
    ) -> Result<(), OperationError> {
        self.check_session(session)?;
        if self.phase != Phase::Playing {
            return Err(PHASE.into());
        }
        self.release(key, Owner::Music)
    }

    fn retain_failure(failure: &mut Option<OperationError>, error: OperationError) {
        // A refused admission must never hide a real release failure that
        // is observed later while draining the rest of the owned keys.
        if failure.is_none()
            || matches!(failure, Some(OperationError::Cancelled))
                && matches!(error, OperationError::Fault(_))
        {
            *failure = Some(error);
        }
    }

    fn release_owner(&mut self, owner: Owner) -> Result<(), OperationError> {
        let mut failure = None;
        // Release musical notes before their modifiers; never skip another
        // owned key because one release failed. Failed entries stay owned.
        for modifiers in [false, true] {
            for i in 0..self.held.len() {
                let key = from_slot(i);
                if self.held[i] == Some(owner)
                    && shift(key) == modifiers
                    && let Err(error) = self.release(key, owner)
                {
                    Self::retain_failure(&mut failure, error);
                }
            }
        }
        failure.map_or(Ok(()), Err)
    }

    pub fn pause(&mut self, session: u64) -> Result<(), String> {
        self.pause_cancellable(session).map_err(Into::into)
    }

    pub fn pause_cancellable(&mut self, session: u64) -> Result<(), OperationError> {
        self.check_session(session)?;
        if self.phase != Phase::Playing {
            return Err(PHASE.into());
        }
        self.release_owner(Owner::Music)?;
        if !self.voice_ready() {
            return self.operation_failed(UNSAFE.into());
        }
        if let Err(error) = self.backend.check_target() {
            return self.operation_failed(error);
        }
        self.phase = Phase::Paused;
        Ok(())
    }

    pub fn resume(&mut self, session: u64) -> Result<(), String> {
        self.resume_cancellable(session).map_err(Into::into)
    }

    pub fn resume_cancellable(&mut self, session: u64) -> Result<(), OperationError> {
        self.check_session(session)?;
        if self.phase != Phase::Paused {
            return Err(PHASE.into());
        }
        if !self.voice_ready() {
            return self.operation_failed(UNSAFE.into());
        }
        if let Err(error) = self.backend.check_target() {
            return self.operation_failed(error);
        }
        self.phase = Phase::Playing;
        Ok(())
    }

    /// Stop is valid in every phase. Voice is the last release, and the
    /// ledger cannot claim Stopped until every accepted Down has its Up.
    pub fn stop(&mut self, session: u64) -> Result<(), String> {
        self.stop_cancellable(session).map_err(Into::into)
    }

    pub fn stop_cancellable(&mut self, session: u64) -> Result<(), OperationError> {
        self.check_session(session)?;
        let music = self.release_owner(Owner::Music);
        let interaction = self.release_owner(Owner::Interaction);
        let voice = self.release_owner(Owner::Voice);
        let mut failure = None;
        for error in [music, interaction, voice]
            .into_iter()
            .filter_map(Result::err)
        {
            Self::retain_failure(&mut failure, error);
        }
        let result = failure.map_or(Ok(()), Err);
        match &result {
            Ok(()) => self.phase = Phase::Stopped,
            Err(OperationError::Fault(_)) => self.phase = Phase::Faulted,
            Err(OperationError::Cancelled) => {}
        }
        result
    }
}

impl<B: InputBackend> Drop for Ledger<B> {
    fn drop(&mut self) {
        let _ = self.stop(self.session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_assist::majestic::Key;
    use std::{cell::RefCell, rc::Rc};

    const E: PhysicalKey = PhysicalKey(0x12);
    const A: PhysicalKey = PhysicalKey(0x1e);
    const SHIFT: PhysicalKey = PhysicalKey(0x2a);
    const F8: PhysicalKey = PhysicalKey(0x42);

    #[derive(Default)]
    struct Device {
        focus: bool,
        lose_after_down: bool,
        physically_held: Option<PhysicalKey>,
        fail_up: Option<PhysicalKey>,
        edges: Vec<(PhysicalKey, Edge)>,
    }

    #[derive(Clone)]
    struct Backend(Rc<RefCell<Device>>);

    impl Backend {
        fn new() -> Self {
            Self(Rc::new(RefCell::new(Device {
                focus: true,
                ..Device::default()
            })))
        }
    }

    impl InputBackend for Backend {
        fn target_current(&self) -> bool {
            self.0.borrow().focus
        }

        fn already_down(&self, key: PhysicalKey) -> Result<bool, String> {
            Ok(self.0.borrow().physically_held == Some(key))
        }

        fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
            let mut d = self.0.borrow_mut();
            if edge == Edge::Up && d.fail_up == Some(key) {
                return Err("fixture failed release".into());
            }
            if edge == Edge::Down && !d.focus {
                return Err("fixture focus lost".into());
            }
            d.edges.push((key, edge));
            if edge == Edge::Down && d.lose_after_down {
                d.focus = false;
            }
            Ok(())
        }
    }

    fn layout() -> Layout {
        let mut layout = [None; 128];
        layout[60] = Some(Key {
            code: 0x1e,
            shift: false,
        });
        layout[61] = Some(Key {
            code: 0x1e,
            shift: true,
        });
        layout[62] = Some(Key {
            code: 0x12,
            shift: false,
        });
        layout
    }

    fn ledger(backend: &Backend, automatic: bool) -> Ledger<Backend> {
        let voice = VoiceKey::validate(F8, E, &[]).unwrap();
        Ledger::new(backend.clone(), 1, voice, E, automatic, &layout(), &[]).unwrap()
    }

    fn playing(backend: &Backend) -> Ledger<Backend> {
        let mut l = ledger(backend, true);
        l.hold_voice(1).unwrap();
        l.interaction_down(1).unwrap();
        l.interaction_up(1).unwrap();
        l.enter_playing(1).unwrap();
        l
    }

    #[test]
    fn music_only_ledger_releases_only_owned_notes_and_rejects_voice_and_seating() {
        let backend = Backend::new();
        let mut l = Ledger::new_music_only(backend.clone(), 1, &layout(), &[F8]).unwrap();
        assert!(l.hold_voice(1).is_err());
        assert!(l.interaction_down(1).is_err());
        assert!(l.interaction_up(1).is_err());
        assert!(l.music_down(1, A).is_err());
        assert!(!l.voice_held());
        l.enter_playing(1).unwrap();
        assert!(l.music_down(1, F8).is_err());
        l.music_down(1, SHIFT).unwrap();
        l.music_down(1, A).unwrap();
        l.pause(1).unwrap();
        assert_eq!(l.held_count(), 0);
        l.resume(1).unwrap();
        l.music_down(1, E).unwrap(); // E is an actual piano note, not seating
        backend.0.borrow_mut().focus = false;
        assert!(l.music_down(1, A).is_err());
        l.stop(1).unwrap();
        assert_eq!(l.phase(), Phase::Stopped);
        assert_eq!(l.held_count(), 0);
        assert_eq!(
            backend.0.borrow().edges,
            vec![
                (SHIFT, Edge::Down),
                (A, Edge::Down),
                (A, Edge::Up),
                (SHIFT, Edge::Up),
                (E, Edge::Down),
                (E, Edge::Up),
            ]
        );
        assert!(Ledger::new_music_only(Backend::new(), 2, &layout(), &[A]).is_err());
    }

    #[test]
    fn diagnostic_pitch_uses_delivered_shift_state_and_keeps_release_identity() {
        let backend = Backend::new();
        let mut l = playing(&backend);
        l.music_down(1, SHIFT).unwrap();
        l.music_down(1, A).unwrap();
        assert_eq!(l.sounding[0x1e], Some(61));
        l.music_up(1, SHIFT).unwrap();
        assert_eq!(l.sounding[0x1e], Some(61));
        l.music_up(1, A).unwrap();
        assert_eq!(l.sounding[0x1e], None);
        l.music_down(1, A).unwrap();
        assert_eq!(l.sounding[0x1e], Some(60));
        l.stop(1).unwrap();
        let mut ambiguous = layout();
        ambiguous[72] = ambiguous[60];
        let voice = VoiceKey::validate(F8, E, &[]).unwrap();
        let l = Ledger::new(backend, 2, voice, E, false, &ambiguous, &[]).unwrap();
        assert_eq!(l.pitches[0][0x1e], -2); // never guess an octave alias
    }

    #[test]
    fn voice_precedes_e_and_e_can_be_a_note_only_after_seating() {
        let backend = Backend::new();
        let mut l = ledger(&backend, true);
        assert!(l.interaction_down(1).is_err());
        assert!(l.enter_playing(1).is_err());
        l.hold_voice(1).unwrap();
        l.interaction_down(1).unwrap();
        assert!(l.enter_playing(1).is_err());
        l.interaction_up(1).unwrap();
        l.enter_playing(1).unwrap();
        l.music_down(1, E).unwrap();
        l.music_up(1, E).unwrap();
        assert!(l.music_up(1, F8).is_err());
        l.stop(1).unwrap();
        assert_eq!(
            backend.0.borrow().edges,
            [
                (F8, Edge::Down),
                (E, Edge::Down),
                (E, Edge::Up),
                (E, Edge::Down),
                (E, Edge::Up),
                (F8, Edge::Up),
            ]
        );
    }

    #[test]
    fn pause_releases_only_notes_then_modifiers_and_keeps_voice() {
        let backend = Backend::new();
        let mut l = playing(&backend);
        l.music_down(1, SHIFT).unwrap();
        l.music_down(1, A).unwrap();
        l.pause(1).unwrap();
        assert_eq!(l.phase(), Phase::Paused);
        assert_eq!(l.held_count(), 1);
        assert!(l.voice_held());
        assert_eq!(
            backend.0.borrow().edges[5..],
            [(A, Edge::Up), (SHIFT, Edge::Up)]
        );
        l.resume(1).unwrap();
        assert_eq!(backend.0.borrow().edges.len(), 7);
        l.stop(1).unwrap();
        assert_eq!(backend.0.borrow().edges.last(), Some(&(F8, Edge::Up)));
    }

    #[test]
    fn manual_seating_never_emits_e_and_stale_events_never_release_current_keys() {
        let backend = Backend::new();
        let mut l = ledger(&backend, false);
        l.hold_voice(1).unwrap();
        assert!(l.interaction_down(1).is_err());
        l.enter_playing(1).unwrap();
        assert!(l.stop(2).is_err());
        assert!(l.voice_held());
        l.stop(1).unwrap();
        assert_eq!(backend.0.borrow().edges, [(F8, Edge::Down), (F8, Edge::Up)]);
    }

    #[test]
    fn physically_held_voice_is_never_claimed_or_released() {
        let backend = Backend::new();
        let mut l = ledger(&backend, true);
        backend.0.borrow_mut().physically_held = Some(F8);
        assert!(l.hold_voice(1).is_err());
        l.stop(1).unwrap();
        assert!(backend.0.borrow().edges.is_empty());
    }

    #[test]
    fn focus_loss_after_accepted_down_keeps_ownership_for_cleanup() {
        let backend = Backend::new();
        let mut l = ledger(&backend, true);
        backend.0.borrow_mut().lose_after_down = true;
        assert!(l.hold_voice(1).is_err());
        assert_eq!(l.phase(), Phase::Faulted);
        assert!(l.voice_held());
        assert!(l.interaction_down(1).is_err());
        l.stop(1).unwrap();
        assert_eq!(l.held_count(), 0);
        assert_eq!(backend.0.borrow().edges, [(F8, Edge::Down), (F8, Edge::Up)]);
    }

    #[test]
    fn cleanup_attempts_every_owner_and_retains_failed_entries_for_retry() {
        let backend = Backend::new();
        let mut l = playing(&backend);
        l.music_down(1, A).unwrap();
        l.music_down(1, E).unwrap();
        backend.0.borrow_mut().fail_up = Some(A);
        assert!(l.stop(1).is_err());
        assert_eq!(l.phase(), Phase::Faulted);
        assert_eq!(l.held_count(), 1);
        assert!(!l.voice_held());
        assert_eq!(backend.0.borrow().edges.last(), Some(&(F8, Edge::Up)));
        backend.0.borrow_mut().fail_up = None;
        l.stop(1).unwrap();
        assert_eq!(l.held_count(), 0);
        assert_eq!(backend.0.borrow().edges.last(), Some(&(A, Edge::Up)));
    }

    #[test]
    fn left_alt_can_own_voice_during_notes_and_rejects_alt_f4() {
        let backend = Backend::new();
        let config = super::super::launch::Config::default();
        assert!(
            Ledger::new(
                backend.clone(),
                1,
                config.voice,
                E,
                true,
                &layout(),
                &[PhysicalKey(0x3e)],
            )
            .is_err()
        );
        let commands = super::super::launch::TransportKeys::for_voice(config.voice);
        let mut ledger = Ledger::new(
            backend.clone(),
            1,
            config.voice,
            E,
            true,
            &layout(),
            &commands.active().collect::<Vec<_>>(),
        )
        .unwrap();
        ledger.hold_voice(1).unwrap();
        ledger.interaction_down(1).unwrap();
        ledger.interaction_up(1).unwrap();
        ledger.enter_playing(1).unwrap();
        ledger.music_down(1, SHIFT).unwrap();
        ledger.music_down(1, A).unwrap();
        ledger.pause(1).unwrap();
        assert!(ledger.voice_held());
        ledger.resume(1).unwrap();
        ledger.stop(1).unwrap();
        assert_eq!(
            backend.0.borrow().edges.first(),
            Some(&(PhysicalKey(0x38), Edge::Down))
        );
        assert_eq!(
            backend.0.borrow().edges.last(),
            Some(&(PhysicalKey(0x38), Edge::Up))
        );
        assert_eq!(ledger.held_count(), 0);
    }

    #[test]
    fn revalidate_shortcuts_and_layout_before_any_input() {
        let backend = Backend::new();
        let voice = VoiceKey::validate(F8, E, &[]).unwrap();
        assert!(Ledger::new(backend.clone(), 1, voice, E, true, &layout(), &[F8]).is_err());
        let mut invalid = layout();
        invalid[63] = Some(Key {
            code: 0x42,
            shift: false,
        });
        assert!(Ledger::new(backend.clone(), 1, voice, E, true, &invalid, &[]).is_err());
        assert!(backend.0.borrow().edges.is_empty());
    }

    #[derive(Default)]
    struct StopFixture {
        stopped: bool,
        after_read: bool,
        after_edge: Option<Edge>,
        read_fault: bool,
        lose_focus_after_read: bool,
        reads: usize,
    }

    #[derive(Clone)]
    struct StoppingBackend {
        device: Backend,
        stop: Rc<RefCell<StopFixture>>,
    }

    impl StoppingBackend {
        fn new() -> Self {
            Self {
                device: Backend::new(),
                stop: Rc::new(RefCell::new(StopFixture::default())),
            }
        }

        fn playing(&self) -> Ledger<Self> {
            let mut ledger =
                Ledger::new_music_only_cancellable(self.clone(), 1, &layout(), &[F8]).unwrap();
            ledger.enter_playing_cancellable(1).unwrap();
            ledger
        }

        fn vocal(&self) -> Ledger<Self> {
            Ledger::new_cancellable(
                self.clone(),
                1,
                VoiceKey::validate(F8, E, &[]).unwrap(),
                E,
                true,
                &layout(),
                &[],
            )
            .unwrap()
        }
    }

    impl InputBackend for StoppingBackend {
        fn target_current(&self) -> bool {
            self.device.target_current()
        }

        fn already_down(&self, key: PhysicalKey) -> Result<bool, String> {
            self.device.already_down(key)
        }

        fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
            self.device.send(key, edge)
        }

        fn check_target(&self) -> Result<(), OperationError> {
            if !self.device.target_current() {
                return Err(UNSAFE.into());
            }
            if self.stop.borrow().stopped {
                return Err(OperationError::Cancelled);
            }
            Ok(())
        }

        fn check_physical_cancellable(&self) -> Result<bool, OperationError> {
            if !self.device.target_current() {
                return Ok(false);
            }
            self.check_target()?;
            Ok(true)
        }

        fn already_down_cancellable(&self, key: PhysicalKey) -> Result<bool, OperationError> {
            self.check_target()?;
            let result = self.device.already_down(key).map_err(Into::into);
            let mut stop = self.stop.borrow_mut();
            stop.reads += 1;
            if stop.after_read {
                stop.stopped = true;
            }
            if stop.lose_focus_after_read {
                self.device.0.borrow_mut().focus = false;
            }
            if stop.read_fault {
                return Err("observed hold-read failure".into());
            }
            result
        }

        fn send_cancellable(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), OperationError> {
            if edge == Edge::Down {
                self.check_target()?;
            }
            let result = self.device.send(key, edge).map_err(Into::into);
            let mut stop = self.stop.borrow_mut();
            if stop.after_edge == Some(edge) {
                stop.stopped = true;
            }
            result
        }
    }

    #[test]
    fn cancelled_voice_construction_keeps_invalid_configuration_as_fault() {
        let backend = StoppingBackend::new();
        backend.stop.borrow_mut().stopped = true;
        let voice = VoiceKey::validate(F8, E, &[]).unwrap();
        assert!(matches!(
            Ledger::new_cancellable(backend.clone(), 1, voice, E, true, &layout(), &[]),
            Err(OperationError::Cancelled)
        ));
        assert!(matches!(
            Ledger::new_cancellable(backend.clone(), 0, voice, E, true, &layout(), &[]),
            Err(OperationError::Fault(_))
        ));
        assert!(matches!(
            Ledger::new_cancellable(backend.clone(), 1, voice, E, true, &layout(), &[F8]),
            Err(OperationError::Fault(_))
        ));
        assert!(backend.device.0.borrow().edges.is_empty());
    }

    #[test]
    fn voice_cancellation_before_and_after_ack_does_not_lose_ownership() {
        for after_ack in [false, true] {
            let backend = StoppingBackend::new();
            let mut ledger = backend.vocal();
            if after_ack {
                backend.stop.borrow_mut().after_edge = Some(Edge::Down);
            } else {
                backend.stop.borrow_mut().stopped = true;
            }
            assert_eq!(
                ledger.hold_voice_cancellable(1),
                Err(OperationError::Cancelled)
            );
            assert_eq!(ledger.phase(), Phase::Preparing);
            assert_eq!(ledger.voice_held(), after_ack);
            ledger.stop_cancellable(1).unwrap();
            assert_eq!(ledger.held_count(), 0);
            assert_eq!(ledger.phase(), Phase::Stopped);
            let expected = if after_ack {
                vec![(F8, Edge::Down), (F8, Edge::Up)]
            } else {
                Vec::new()
            };
            assert_eq!(backend.device.0.borrow().edges, expected);
        }
    }

    #[test]
    fn cancelled_interaction_ack_still_requires_its_up_and_voice_cleanup() {
        let backend = StoppingBackend::new();
        let mut ledger = backend.vocal();
        ledger.hold_voice_cancellable(1).unwrap();
        backend.stop.borrow_mut().after_edge = Some(Edge::Down);
        assert_eq!(
            ledger.interaction_down_cancellable(1),
            Err(OperationError::Cancelled)
        );
        assert_eq!(ledger.phase(), Phase::Preparing);
        assert_eq!(ledger.held_count(), 2);
        ledger.interaction_up_cancellable(1).unwrap();
        assert!(ledger.voice_held());
        assert_eq!(ledger.held_count(), 1);
        ledger.stop_cancellable(1).unwrap();
        assert_eq!(ledger.held_count(), 0);
        assert_eq!(
            backend.device.0.borrow().edges,
            [
                (F8, Edge::Down),
                (E, Edge::Down),
                (E, Edge::Up),
                (F8, Edge::Up)
            ]
        );
    }

    #[test]
    fn physical_read_discards_only_absent_or_successfully_lost_foreground() {
        let backend = StoppingBackend::new();
        backend.device.0.borrow_mut().focus = false;
        backend.stop.borrow_mut().read_fault = true;
        assert_eq!(backend.read_physical_cancellable(A), Ok(None));
        assert_eq!(backend.stop.borrow().reads, 0);

        let backend = StoppingBackend::new();
        backend.stop.borrow_mut().lose_focus_after_read = true;
        assert_eq!(backend.read_physical_cancellable(A), Ok(None));
        assert_eq!(backend.stop.borrow().reads, 1);
        assert!(backend.device.0.borrow().edges.is_empty());
    }

    #[test]
    fn physical_read_preserves_its_fault_before_post_read_stop_or_focus_change() {
        for lose_focus_after_read in [false, true] {
            let backend = StoppingBackend::new();
            *backend.stop.borrow_mut() = StopFixture {
                after_read: true,
                read_fault: true,
                lose_focus_after_read,
                ..StopFixture::default()
            };
            assert_eq!(
                backend.read_physical_cancellable(A),
                Err(OperationError::Fault("observed hold-read failure".into()))
            );
            assert!(backend.stop.borrow().stopped);
            assert_eq!(backend.stop.borrow().reads, 1);
        }
    }

    #[test]
    fn physical_read_retains_typed_stop_without_publishing_a_partial_sample() {
        let backend = StoppingBackend::new();
        backend.stop.borrow_mut().stopped = true;
        assert_eq!(
            backend.read_physical_cancellable(A),
            Err(OperationError::Cancelled)
        );
        assert_eq!(backend.stop.borrow().reads, 0);
        backend.stop.borrow_mut().stopped = false;
        backend.stop.borrow_mut().after_read = true;
        assert_eq!(
            backend.read_physical_cancellable(A),
            Err(OperationError::Cancelled)
        );
        assert_eq!(backend.stop.borrow().reads, 1);
        assert!(backend.device.target_current());
    }

    #[test]
    fn explicit_stop_before_music_admission_sends_no_down() {
        let backend = StoppingBackend::new();
        let mut ledger = backend.playing();
        backend.stop.borrow_mut().stopped = true;
        assert_eq!(
            ledger.music_down_cancellable(1, A),
            Err(OperationError::Cancelled)
        );
        assert_eq!(ledger.phase(), Phase::Playing);
        assert_eq!(ledger.held_count(), 0);
        ledger.stop_cancellable(1).unwrap();
        assert_eq!(ledger.phase(), Phase::Stopped);
        assert!(backend.device.0.borrow().edges.is_empty());
        assert!(matches!(
            Ledger::new_music_only_cancellable(backend.clone(), 2, &layout(), &[F8]),
            Err(OperationError::Cancelled)
        ));
        // An invalid configuration remains an actual error even after Stop.
        assert!(matches!(
            Ledger::new_music_only_cancellable(backend, 0, &layout(), &[F8]),
            Err(OperationError::Fault(_))
        ));
    }

    #[test]
    fn stop_between_hold_read_and_down_never_claims_a_key() {
        let backend = StoppingBackend::new();
        let mut ledger = backend.playing();
        backend.stop.borrow_mut().after_read = true;
        assert_eq!(
            ledger.music_down_cancellable(1, A),
            Err(OperationError::Cancelled)
        );
        assert_eq!(ledger.phase(), Phase::Playing);
        assert_eq!(ledger.held_count(), 0);
        ledger.stop_cancellable(1).unwrap();
        assert!(backend.device.0.borrow().edges.is_empty());
    }

    #[test]
    fn stop_after_acknowledged_down_retains_ownership_until_up() {
        let backend = StoppingBackend::new();
        let mut ledger = backend.playing();
        backend.stop.borrow_mut().after_edge = Some(Edge::Down);
        assert_eq!(
            ledger.music_down_cancellable(1, A),
            Err(OperationError::Cancelled)
        );
        assert_eq!(ledger.phase(), Phase::Playing);
        assert!(ledger.owned_music(A));
        assert_eq!(ledger.held_count(), 1);
        ledger.stop_cancellable(1).unwrap();
        assert_eq!(ledger.held_count(), 0);
        assert_eq!(
            backend.device.0.borrow().edges,
            [(A, Edge::Down), (A, Edge::Up)]
        );
    }

    #[test]
    fn stop_during_pause_release_does_not_become_a_focus_fault() {
        let backend = StoppingBackend::new();
        let mut ledger = backend.playing();
        ledger.music_down_cancellable(1, A).unwrap();
        backend.stop.borrow_mut().after_edge = Some(Edge::Up);
        assert_eq!(ledger.pause_cancellable(1), Err(OperationError::Cancelled));
        assert_eq!(ledger.held_count(), 0);
        assert_eq!(ledger.phase(), Phase::Playing);
        ledger.stop_cancellable(1).unwrap();
        assert_eq!(
            backend.device.0.borrow().edges,
            [(A, Edge::Down), (A, Edge::Up)]
        );
    }

    #[test]
    fn cancelled_start_and_resume_keep_their_transport_phase() {
        let backend = StoppingBackend::new();
        let mut ledger =
            Ledger::new_music_only_cancellable(backend.clone(), 1, &layout(), &[F8]).unwrap();
        backend.stop.borrow_mut().stopped = true;
        assert_eq!(
            ledger.enter_playing_cancellable(1),
            Err(OperationError::Cancelled)
        );
        assert_eq!(ledger.phase(), Phase::Preparing);
        backend.stop.borrow_mut().stopped = false;
        ledger.enter_playing_cancellable(1).unwrap();
        ledger.pause_cancellable(1).unwrap();
        backend.stop.borrow_mut().stopped = true;
        assert_eq!(ledger.resume_cancellable(1), Err(OperationError::Cancelled));
        assert_eq!(ledger.phase(), Phase::Paused);
        ledger.stop_cancellable(1).unwrap();
        assert!(backend.device.0.borrow().edges.is_empty());
    }

    #[test]
    fn observed_read_fault_is_not_replaced_by_concurrent_stop() {
        let backend = StoppingBackend::new();
        let mut ledger = backend.playing();
        *backend.stop.borrow_mut() = StopFixture {
            after_read: true,
            read_fault: true,
            ..StopFixture::default()
        };
        assert_eq!(
            ledger.music_down_cancellable(1, A),
            Err(OperationError::Fault("observed hold-read failure".into()))
        );
        assert!(backend.stop.borrow().stopped);
        assert_eq!(ledger.phase(), Phase::Faulted);
        ledger.stop_cancellable(1).unwrap();
        assert!(backend.device.0.borrow().edges.is_empty());
    }

    #[test]
    fn release_fault_after_stop_keeps_failed_key_and_drains_other_keys() {
        let backend = StoppingBackend::new();
        let mut ledger = backend.playing();
        ledger.music_down_cancellable(1, A).unwrap();
        ledger.music_down_cancellable(1, E).unwrap();
        backend.stop.borrow_mut().stopped = true;
        backend.device.0.borrow_mut().fail_up = Some(A);
        assert_eq!(
            ledger.stop_cancellable(1),
            Err(OperationError::Fault("fixture failed release".into()))
        );
        assert_eq!(ledger.phase(), Phase::Faulted);
        assert!(ledger.owned_music(A));
        assert!(!ledger.owned_music(E));
        assert_eq!(ledger.held_count(), 1);
        backend.device.0.borrow_mut().fail_up = None;
        ledger.stop_cancellable(1).unwrap();
        assert_eq!(ledger.held_count(), 0);
        assert_eq!(
            backend.device.0.borrow().edges,
            [
                (A, Edge::Down),
                (E, Edge::Down),
                (E, Edge::Up),
                (A, Edge::Up)
            ]
        );
    }
}
