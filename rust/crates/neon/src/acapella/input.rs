//! B06: session-local ownership of physical scan-code edges. The backend
//! is never a keyboard hook and the ledger never releases an unowned key.
//! Only the explicit performance coordinator may instantiate a live backend.

use super::voice_key::{PhysicalKey, VoiceKey};
use pianino_assist::majestic::Layout;

#[cfg(windows)]
pub mod windows;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Down,
    Up,
}

/// Down must check the selected foreground target again at delivery.
/// Up is only used for previously acknowledged owned keys, including
/// cleanup after focus loss. Errors must not pretend an edge was accepted.
pub trait InputBackend {
    fn target_current(&self) -> bool;
    fn already_down(&self, key: PhysicalKey) -> Result<bool, String>;
    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String>;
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

fn slot(key: PhysicalKey) -> Option<usize> {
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

fn interaction_allowed(key: PhysicalKey) -> bool {
    matches!(
        key.0,
        0x02..=0x0b | 0x10..=0x19 | 0x1e..=0x26 | 0x2c..=0x32
            | 0x3b..=0x44 | 0x57 | 0xe047 | 0xe049 | 0xe04f | 0xe051 | 0xe052
    )
}

const STALE: &str = "Команда относится к другой сессии.";
const UNSAFE: &str = "Игровое окно больше не является активной целью.";
const BUSY: &str = "Клавиша уже удерживается или принадлежит другому владельцу.";
const PHASE: &str = "Клавиша недоступна в текущей фазе выступления.";

pub struct Ledger<B: InputBackend> {
    backend: B,
    session: u64,
    voice: VoiceKey,
    interaction: PhysicalKey,
    auto_interaction: bool,
    interaction_done: bool,
    music: [bool; 256],
    held: [Option<Owner>; 256],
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
        if session == 0
            || !interaction_allowed(interaction)
            || shortcuts.contains(&interaction)
            || !voice.allows_action_key(interaction)
        {
            return Err("Недопустимое назначение клавиши взаимодействия.".into());
        }
        let mut music = [false; 256];
        for key in layout.iter().flatten() {
            let index =
                slot(PhysicalKey(u16::from(key.code))).ok_or("Неизвестная музыкальная клавиша.")?;
            // Only the piano's supported physical keys, never system actions.
            if !matches!(key.code, 2..=13 | 16..=27 | 30..=41 | 43..=53) {
                return Err("Недопустимая музыкальная раскладка.".into());
            }
            music[index] = true;
            if key.shift {
                music[0x2a] = true;
                music[0x36] = true;
            }
        }
        let voice_index = slot(voice.physical()).ok_or("Неизвестная голосовая клавиша.")?;
        if shortcuts.iter().any(|&key| !voice.allows_action_key(key)) {
            return Err("Горячая клавиша образует системное сочетание с удерживаемым Alt.".into());
        }
        if music[voice_index]
            || VoiceKey::validate(voice.physical(), interaction, shortcuts).is_err()
        {
            return Err("Голосовая клавиша конфликтует с раскладкой или командами.".into());
        }
        if !backend.target_current() {
            return Err(UNSAFE.into());
        }
        Ok(Self {
            backend,
            session,
            voice,
            interaction,
            auto_interaction,
            interaction_done: false,
            music,
            held: [None; 256],
            phase: Phase::Preparing,
        })
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn session(&self) -> u64 {
        self.session
    }

    pub fn matches_config(&self, config: super::launch::Config) -> bool {
        self.voice == config.voice
            && self.interaction == config.interaction
            && self.auto_interaction == config.automatic_interaction
    }

    pub fn voice_held(&self) -> bool {
        self.held[slot(self.voice.physical()).expect("validated key")] == Some(Owner::Voice)
    }

    pub fn held_count(&self) -> usize {
        self.held.iter().flatten().count()
    }

    pub fn target_current(&self) -> bool {
        self.backend.target_current()
    }

    fn check_session(&self, session: u64) -> Result<(), String> {
        if session != self.session {
            Err(STALE.into())
        } else {
            Ok(())
        }
    }

    fn fault<T>(&mut self, error: impl Into<String>) -> Result<T, String> {
        self.phase = Phase::Faulted;
        Err(error.into())
    }

    fn press(&mut self, key: PhysicalKey, owner: Owner) -> Result<(), String> {
        let index = slot(key).ok_or("Неизвестная клавиша.")?;
        if self.held[index].is_some() {
            return self.fault(BUSY);
        }
        if !self.backend.target_current() {
            return self.fault(UNSAFE);
        }
        match self.backend.already_down(key) {
            Ok(false) => {}
            Ok(true) => return self.fault(BUSY),
            Err(error) => return self.fault(error),
        }
        if let Err(error) = self.backend.send(key, Edge::Down) {
            return self.fault(error);
        }
        // Record acceptance before a post-delivery focus check. If focus
        // changed concurrently, the cleanup path still knows this key.
        self.held[index] = Some(owner);
        if !self.backend.target_current() {
            return self.fault(UNSAFE);
        }
        Ok(())
    }

    fn release(&mut self, key: PhysicalKey, owner: Owner) -> Result<(), String> {
        let index = slot(key).ok_or("Неизвестная клавиша.")?;
        if self.held[index] != Some(owner) {
            return Err("Отпускание чужой или уже отпущенной клавиши запрещено.".into());
        }
        if let Err(error) = self.backend.send(key, Edge::Up) {
            return self.fault(error);
        }
        self.held[index] = None;
        Ok(())
    }

    /// Only Launch::HoldVoice should call this.
    pub fn hold_voice(&mut self, session: u64) -> Result<(), String> {
        self.check_session(session)?;
        if self.phase != Phase::Preparing {
            return Err(PHASE.into());
        }
        self.press(self.voice.physical(), Owner::Voice)
    }

    /// The caller must execute the 1000 ms Launch delay first. The two
    /// interaction edges are separate so the coordinator can hold E for
    /// its validated interaction interval without blocking the UI thread.
    pub fn interaction_down(&mut self, session: u64) -> Result<(), String> {
        self.check_session(session)?;
        if self.phase != Phase::Preparing
            || !self.auto_interaction
            || !self.voice_held()
            || self.interaction_done
        {
            return Err(PHASE.into());
        }
        self.press(self.interaction, Owner::Interaction)
    }

    pub fn interaction_up(&mut self, session: u64) -> Result<(), String> {
        self.check_session(session)?;
        if self.phase != Phase::Preparing {
            return Err(PHASE.into());
        }
        self.release(self.interaction, Owner::Interaction)?;
        self.interaction_done = true;
        Ok(())
    }

    /// The coordinator calls this only after Launch's seating delay or
    /// explicit manual-ready acknowledgement, not on a raw E key event.
    pub fn enter_playing(&mut self, session: u64) -> Result<(), String> {
        self.check_session(session)?;
        if self.phase != Phase::Preparing
            || !self.voice_held()
            || self.auto_interaction && !self.interaction_done
        {
            return Err(PHASE.into());
        }
        if !self.backend.target_current() {
            return self.fault(UNSAFE);
        }
        self.phase = Phase::Playing;
        Ok(())
    }

    pub fn music_down(&mut self, session: u64, key: PhysicalKey) -> Result<(), String> {
        self.check_session(session)?;
        if self.phase != Phase::Playing
            || !self.voice_held()
            || !slot(key).is_some_and(|i| self.music[i])
        {
            return Err(PHASE.into());
        }
        self.press(key, Owner::Music)
    }

    pub fn music_up(&mut self, session: u64, key: PhysicalKey) -> Result<(), String> {
        self.check_session(session)?;
        if self.phase != Phase::Playing {
            return Err(PHASE.into());
        }
        self.release(key, Owner::Music)
    }

    fn release_owner(&mut self, owner: Owner) -> Result<(), String> {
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
                    failure.get_or_insert(error);
                }
            }
        }
        failure.map_or(Ok(()), Err)
    }

    pub fn pause(&mut self, session: u64) -> Result<(), String> {
        self.check_session(session)?;
        if self.phase != Phase::Playing {
            return Err(PHASE.into());
        }
        self.release_owner(Owner::Music)?;
        if !self.backend.target_current() || !self.voice_held() {
            return self.fault(UNSAFE);
        }
        self.phase = Phase::Paused;
        Ok(())
    }

    pub fn resume(&mut self, session: u64) -> Result<(), String> {
        self.check_session(session)?;
        if self.phase != Phase::Paused {
            return Err(PHASE.into());
        }
        if !self.backend.target_current() || !self.voice_held() {
            return self.fault(UNSAFE);
        }
        self.phase = Phase::Playing;
        Ok(())
    }

    /// Stop is valid in every phase. Voice is the last release, and the
    /// ledger cannot claim Stopped until every accepted Down has its Up.
    pub fn stop(&mut self, session: u64) -> Result<(), String> {
        self.check_session(session)?;
        let music = self.release_owner(Owner::Music);
        let interaction = self.release_owner(Owner::Interaction);
        let voice = self.release_owner(Owner::Voice);
        let result = music.and(interaction).and(voice);
        self.phase = if result.is_ok() {
            Phase::Stopped
        } else {
            Phase::Faulted
        };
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
            &[commands.start, commands.pause, commands.stop],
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
}
