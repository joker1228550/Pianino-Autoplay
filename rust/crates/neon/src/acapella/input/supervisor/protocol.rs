use super::super::{Edge, InputBackend, PhysicalKey, from_slot, shift, slot};
use crate::acapella::voice_key::{VoiceKey, interaction_allowed};

pub(super) const DOWN: u8 = 1;
pub(super) const UP: u8 = 2;
pub(super) const FINISH: u8 = 3;
pub(super) const READY: u8 = 128;
pub(super) const ACK: u8 = 129;
pub(super) const KEYS_CLEAN: u8 = 130;
pub(super) const FINAL: u8 = 131;
pub(super) const STALLED: u8 = 132;
/// A valid, unsent Down refused specifically by the helper's cancel event.
/// This is not a successful edge and never carries a delivery timestamp.
pub(super) const ACK_CANCELLED: u8 = 2;
pub(super) const FRAME: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Frame {
    pub kind: u8,
    pub status: u8,
    pub key: u16,
    pub session: u64,
    pub sequence: u64,
    pub value: u64,
    pub qpc: u64,
}

impl Frame {
    pub fn encode(self) -> [u8; FRAME] {
        let mut bytes = [0; FRAME];
        bytes[..4].copy_from_slice(b"P9I2");
        bytes[4] = self.kind;
        bytes[5] = self.status;
        bytes[6..8].copy_from_slice(&self.key.to_le_bytes());
        bytes[8..16].copy_from_slice(&self.session.to_le_bytes());
        bytes[16..24].copy_from_slice(&self.sequence.to_le_bytes());
        bytes[24..32].copy_from_slice(&self.value.to_le_bytes());
        bytes[32..].copy_from_slice(&self.qpc.to_le_bytes());
        bytes
    }

    pub fn decode(bytes: [u8; FRAME]) -> Option<Self> {
        if &bytes[..4] != b"P9I2" {
            return None;
        }
        let frame = Self {
            kind: bytes[4],
            status: bytes[5],
            key: u16::from_le_bytes(bytes[6..8].try_into().ok()?),
            session: u64::from_le_bytes(bytes[8..16].try_into().ok()?),
            sequence: u64::from_le_bytes(bytes[16..24].try_into().ok()?),
            value: u64::from_le_bytes(bytes[24..32].try_into().ok()?),
            qpc: u64::from_le_bytes(bytes[32..].try_into().ok()?),
        };
        if frame.status <= 1
            || frame.status == ACK_CANCELLED
                && frame.kind == ACK
                && slot(PhysicalKey(frame.key)).is_some()
                && frame.value == 0
                && frame.qpc == 0
        {
            Some(frame)
        } else {
            None
        }
    }

    pub fn response(self, kind: u8, ok: bool, value: u64) -> Self {
        Self {
            kind,
            status: u8::from(!ok),
            value,
            ..self
        }
    }

    pub fn signal(session: u64, kind: u8) -> Self {
        Self {
            kind,
            status: 0,
            key: 0,
            session,
            sequence: 0,
            value: 0,
            qpc: 0,
        }
    }
}

/// The helper's accepted input ledger. It is not a transport or a mirror
/// of acknowledgments observed by the parent. Only this owner sends input.
pub(super) struct Accepted<B: InputBackend> {
    backend: B,
    allowed: [bool; 256],
    held: [bool; 256],
    voice: Option<PhysicalKey>,
    stopped: bool,
    cancelled_only: bool,
    held_at_cancel: [bool; 256],
    session: u64,
    sequence: u64,
    delivered_qpc: Option<u64>,
}

impl<B: InputBackend> Accepted<B> {
    pub fn new(
        backend: B,
        session: u64,
        voice: PhysicalKey,
        interaction: PhysicalKey,
        music: [u64; 4],
    ) -> Option<Self> {
        if session == 0 || !interaction_allowed(interaction) {
            return None;
        }
        let voice_key = VoiceKey::validate(voice, interaction, &[]).ok()?;
        let mut allowed = [false; 256];
        for (i, value) in allowed.iter_mut().enumerate() {
            if music[i / 64] & (1u64 << (i % 64)) != 0 {
                let code = from_slot(i).0;
                if !matches!(code, 2..=13 | 16..=27 | 30..=54)
                    || !voice_key.allows_action_key(PhysicalKey(code))
                {
                    return None;
                }
                *value = true;
            }
        }
        let voice_index = slot(voice)?;
        if allowed[voice_index] {
            return None;
        }
        allowed[voice_index] = true;
        allowed[slot(interaction)?] = true;
        Some(Self {
            backend,
            allowed,
            held: [false; 256],
            voice: Some(voice),
            stopped: false,
            cancelled_only: false,
            held_at_cancel: [false; 256],
            session,
            sequence: 0,
            delivered_qpc: None,
        })
    }

    /// Explicitly scoped music-only owner. This never authorizes a
    /// voice key or an interaction key outside the actual piano layout.
    pub fn new_music_only(backend: B, session: u64, music: [u64; 4]) -> Option<Self> {
        if session == 0 {
            return None;
        }
        let mut allowed = [false; 256];
        for (i, value) in allowed.iter_mut().enumerate() {
            if music[i / 64] & (1u64 << (i % 64)) != 0 {
                let code = from_slot(i).0;
                if !matches!(code, 2..=13 | 16..=27 | 30..=54) {
                    return None;
                }
                *value = true;
            }
        }
        if !allowed.iter().any(|&key| key) {
            return None;
        }
        Some(Self {
            backend,
            allowed,
            held: [false; 256],
            voice: None,
            stopped: false,
            cancelled_only: false,
            held_at_cancel: [false; 256],
            session,
            sequence: 0,
            delivered_qpc: None,
        })
    }

    pub fn count(&self) -> u64 {
        self.held.iter().filter(|&&held| held).count() as u64
    }
    pub fn delivered_qpc(&self) -> u64 {
        self.delivered_qpc.unwrap_or(0)
    }

    pub fn stopped(&self) -> bool {
        self.stopped
    }

    pub fn target_current(&self) -> bool {
        self.backend.target_current()
    }

    /// Retain the first terminal reason. A later cancel event cannot turn
    /// an observed focus, protocol, watchdog or send fault into cancellation.
    pub fn cancel(&mut self) -> bool {
        if !self.stopped {
            self.cancelled_only = true;
            self.held_at_cancel = self.held;
        }
        self.stop()
    }

    pub fn stop_faulted(&mut self) -> bool {
        self.cancelled_only = false;
        self.stop()
    }

    fn fault(&mut self) {
        self.cancelled_only = false;
        self.stopped = true;
    }

    pub fn stop(&mut self) -> bool {
        self.stopped = true;
        // Notes/interactions, modifiers, then voice. A failed Up remains
        // owned; attempt every other accepted key and retry later.
        for phase in 0..3 {
            for i in 0..self.held.len() {
                let key = from_slot(i);
                let order = if self.voice == Some(key) {
                    2
                } else if shift(key) {
                    1
                } else {
                    0
                };
                if self.held[i] && order == phase {
                    if self.backend.send(key, Edge::Up).is_ok() {
                        self.held[i] = false;
                    } else {
                        // A later successful retry settles ownership, but
                        // cannot erase this already observed release fault.
                        self.cancelled_only = false;
                    }
                }
            }
        }
        self.count() == 0
    }

    /// A missing/duplicate/out-of-order request is never replayed.
    pub fn accept_sequence(&mut self, frame: Frame) -> bool {
        if frame.session != self.session
            || frame.status != 0
            || frame.qpc != 0
            || self.sequence.checked_add(1) != Some(frame.sequence)
            || !matches!(frame.kind, DOWN | UP | FINISH)
        {
            self.fault();
            return false;
        }
        self.sequence = frame.sequence;
        true
    }

    pub fn edge(&mut self, frame: Frame) -> bool {
        self.delivered_qpc = None;
        let key = PhysicalKey(frame.key);
        let Some(index) = slot(key) else {
            self.fault();
            return false;
        };
        if !self.allowed[index] || frame.value != 0 {
            self.fault();
            return false;
        }
        match frame.kind {
            DOWN => {
                if self.stopped
                    || self.held[index]
                    || !self.backend.target_current()
                    || self.backend.already_down(key) != Ok(false)
                {
                    self.fault();
                    return false;
                }
                let sent = self.backend.send(key, Edge::Down);
                self.delivered_qpc = self.backend.diagnostic_qpc();
                if sent.is_err() {
                    self.fault();
                    return false;
                }
                // No pipe operation, ACK or parent check before ownership
                // is recorded. Parent death cannot lose this accepted Down.
                self.held[index] = true;
                if !self.backend.target_current() {
                    self.fault();
                    return false;
                }
                true
            }
            UP if self.held[index] => {
                let sent = self.backend.send(key, Edge::Up);
                self.delivered_qpc = self.backend.diagnostic_qpc();
                if sent.is_ok() {
                    self.held[index] = false;
                    true
                } else {
                    self.fault();
                    false
                }
            }
            // Reconcile an outer ledger after an ACK was lost or an
            // independent Stop already released the same accepted key.
            UP if self.stopped => true,
            _ => {
                self.fault();
                false
            }
        }
    }

    /// Called only after exact sequence admission. The distinct refusal is
    /// available solely for an otherwise valid, never delivered Down after
    /// an observed cancel event. It cannot certify an invalid/duplicate key,
    /// a prior fault, a failed release, or a new real focus/physical conflict.
    pub fn edge_status(&mut self, frame: Frame) -> u8 {
        if frame.kind == DOWN && self.cancelled_only {
            self.delivered_qpc = None;
            let index = slot(PhysicalKey(frame.key));
            let valid = frame.session == self.session
                && frame.sequence != 0
                && frame.sequence == self.sequence
                && frame.status == 0
                && frame.value == 0
                && frame.qpc == 0
                && self.count() == 0
                && index.is_some_and(|i| self.allowed[i] && !self.held_at_cancel[i])
                && self.backend.target_current()
                && self.backend.already_down(PhysicalKey(frame.key)) == Ok(false);
            if valid {
                return ACK_CANCELLED;
            }
            self.fault();
            return 1;
        }
        u8::from(!self.edge(frame))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    #[derive(Default)]
    struct State {
        edges: Vec<(PhysicalKey, Edge)>,
        fail: Option<PhysicalKey>,
        lost_focus: bool,
        lose_focus_after_down: bool,
        physically_held: bool,
        delivered: Option<u64>,
    }
    struct Backend(Rc<RefCell<State>>);
    impl InputBackend for Backend {
        fn target_current(&self) -> bool {
            !self.0.borrow().lost_focus
        }
        fn already_down(&self, _: PhysicalKey) -> Result<bool, String> {
            Ok(self.0.borrow().physically_held)
        }
        fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
            let mut state = self.0.borrow_mut();
            state.delivered = None;
            if edge == Edge::Up && state.fail == Some(key) {
                return Err("fixture release failure".into());
            }
            state.edges.push((key, edge));
            state.delivered = Some(state.edges.len() as u64 * 1000);
            if edge == Edge::Down && state.lose_focus_after_down {
                state.lost_focus = true;
            }
            Ok(())
        }
        fn diagnostic_qpc(&self) -> Option<u64> {
            self.0.borrow().delivered
        }
    }
    fn fixture() -> (Accepted<Backend>, Rc<RefCell<State>>) {
        let state = Rc::new(RefCell::new(State::default()));
        let owner = Accepted::new(
            Backend(Rc::clone(&state)),
            1,
            PhysicalKey(0x38),
            PhysicalKey(0x12),
            [(1 << 0x1e) | (1 << 0x2a), 0, 0, 0],
        )
        .unwrap();
        (owner, state)
    }
    fn down(key: u16, sequence: u64) -> Frame {
        Frame {
            kind: DOWN,
            status: 0,
            key,
            session: 1,
            sequence,
            value: 0,
            qpc: 0,
        }
    }

    #[test]
    fn music_only_helper_rejects_voice_interaction_and_other_keys_outside_layout() {
        let state = Rc::new(RefCell::new(State::default()));
        let music = [(1 << 0x1e) | (1 << 0x2a), 0, 0, 0];
        for key in [0x38, 0x12, 0x3b] {
            let mut owner = Accepted::new_music_only(Backend(Rc::clone(&state)), 1, music).unwrap();
            let request = down(key, 1);
            assert!(owner.accept_sequence(request));
            assert!(!owner.edge(request));
            assert!(owner.stopped());
        }
        assert!(state.borrow().edges.is_empty());
        let mut owner = Accepted::new_music_only(Backend(Rc::clone(&state)), 1, music).unwrap();
        let request = down(0x1e, 1);
        assert!(owner.accept_sequence(request));
        assert!(owner.edge(request));
        assert!(owner.stop());
        assert_eq!(
            state.borrow().edges,
            vec![
                (PhysicalKey(0x1e), Edge::Down),
                (PhysicalKey(0x1e), Edge::Up)
            ]
        );
        assert!(Accepted::new_music_only(Backend(state), 1, [1 << 0x38, 0, 0, 0]).is_none());
    }

    #[test]
    fn delivery_clock_is_from_sender_and_cannot_be_injected_by_request() {
        let (mut owner, state) = fixture();
        state.borrow_mut().lose_focus_after_down = true;
        let request = down(0x1e, 1);
        assert!(owner.accept_sequence(request));
        assert!(!owner.edge(request)); // accepted Down, then focus changed
        assert_eq!(owner.count(), 1);
        assert_eq!(owner.delivered_qpc(), 1000);
        let reply = Frame {
            qpc: owner.delivered_qpc(),
            ..request.response(ACK, false, owner.count())
        };
        assert_eq!(Frame::decode(reply.encode()), Some(reply));
        assert!(owner.stop());
        let (mut owner, _) = fixture();
        assert!(!owner.accept_sequence(Frame {
            qpc: 1000,
            ..down(0x1e, 1)
        }));
        let mut old = request.encode();
        old[..4].copy_from_slice(b"P9I1");
        assert!(Frame::decode(old).is_none());
    }

    #[test]
    fn unacknowledged_down_remains_owned_and_cleanup_orders_voice_last() {
        let (mut owner, state) = fixture();
        for (i, key) in [0x38, 0x2a, 0x1e].into_iter().enumerate() {
            let request = down(key, i as u64 + 1);
            assert!(owner.accept_sequence(request));
            assert!(owner.edge(request));
            // No ACK has been delivered to any parent.
        }
        assert_eq!(owner.count(), 3);
        state.borrow_mut().fail = Some(PhysicalKey(0x1e));
        assert!(!owner.stop());
        assert_eq!(owner.count(), 1);
        state.borrow_mut().fail = None;
        assert!(owner.stop());
        let edges = &state.borrow().edges;
        assert_eq!(edges[3], (PhysicalKey(0x2a), Edge::Up));
        assert_eq!(edges[4], (PhysicalKey(0x38), Edge::Up));
        assert_eq!(edges[5], (PhysicalKey(0x1e), Edge::Up));
        assert!(!owner.edge(down(0x1e, 4)));
    }

    #[test]
    fn malformed_replayed_and_unowned_requests_never_send_extra_input() {
        let (mut owner, state) = fixture();
        let first = down(0x38, 1);
        assert!(owner.accept_sequence(first));
        assert!(owner.edge(first));
        assert!(!owner.accept_sequence(first));
        assert!(!owner.edge(down(0x1e, 2)));
        assert!(owner.stop());
        assert_eq!(state.borrow().edges.len(), 2);
        assert!(owner.edge(Frame { kind: UP, ..first }));
        assert_eq!(state.borrow().edges.len(), 2);
        let bytes = first.encode();
        assert_eq!(Frame::decode(bytes), Some(first));
        let mut bad = bytes;
        bad[0] = 0;
        assert!(Frame::decode(bad).is_none());
        bad = bytes;
        bad[5] = 2;
        assert!(Frame::decode(bad).is_none());
    }

    #[test]
    fn post_send_focus_loss_keeps_accepted_down_but_preexisting_hold_is_never_owned() {
        let (mut owner, state) = fixture();
        state.borrow_mut().lose_focus_after_down = true;
        let request = down(0x1e, 1);
        assert!(owner.accept_sequence(request));
        assert!(!owner.edge(request));
        assert_eq!(owner.count(), 1);
        assert!(owner.stop());
        assert_eq!(
            state.borrow().edges,
            [
                (PhysicalKey(0x1e), Edge::Down),
                (PhysicalKey(0x1e), Edge::Up)
            ]
        );

        let (mut owner, state) = fixture();
        state.borrow_mut().physically_held = true;
        assert!(owner.accept_sequence(request));
        assert!(!owner.edge(request));
        assert!(owner.stop());
        assert!(
            state.borrow().edges.is_empty(),
            "never release a pre-existing user key"
        );
    }

    #[test]
    fn cancellation_ack_has_exact_refusal_shape_and_no_delivery_clock() {
        let reply = Frame {
            kind: ACK,
            status: ACK_CANCELLED,
            ..down(0x1e, 1)
        };
        assert_eq!(Frame::decode(reply.encode()), Some(reply));
        for invalid in [
            Frame {
                kind: DOWN,
                ..reply
            },
            Frame {
                kind: FINAL,
                ..reply
            },
            Frame { key: 0, ..reply },
            Frame { status: 3, ..reply },
            Frame { value: 1, ..reply },
            Frame { qpc: 1000, ..reply },
        ] {
            assert_eq!(Frame::decode(invalid.encode()), None, "{invalid:?}");
        }
    }

    #[test]
    fn queued_valid_down_after_cancel_is_distinct_and_never_sent() {
        let (mut owner, state) = fixture();
        let request = down(0x1e, 1);
        assert!(owner.accept_sequence(request));
        assert!(owner.cancel());
        assert_eq!(owner.edge_status(request), ACK_CANCELLED);
        assert_eq!(owner.delivered_qpc(), 0);
        assert_eq!(owner.count(), 0);
        assert!(state.borrow().edges.is_empty());
        assert!(!owner.accept_sequence(request)); // cancelled ACK consumes this request
        assert_eq!(owner.edge_status(request), 1);
    }

    #[test]
    fn clean_cancel_releases_old_key_before_refusing_an_unowned_queued_down() {
        let (mut owner, state) = fixture();
        let voice = down(0x38, 1);
        assert!(owner.accept_sequence(voice));
        assert_eq!(owner.edge_status(voice), 0);
        assert!(owner.cancel());
        let queued = down(0x1e, 2);
        assert!(owner.accept_sequence(queued));
        assert_eq!(owner.edge_status(queued), ACK_CANCELLED);
        assert_eq!(owner.count(), 0);
        assert_eq!(owner.delivered_qpc(), 0);
        assert_eq!(
            state.borrow().edges,
            [
                (PhysicalKey(0x38), Edge::Down),
                (PhysicalKey(0x38), Edge::Up)
            ]
        );
    }

    #[test]
    fn cancelled_down_cannot_hide_malformed_or_mismatched_requests() {
        for changed in [
            Frame {
                value: 1,
                ..down(0x1e, 1)
            },
            Frame {
                qpc: 1,
                ..down(0x1e, 1)
            },
            Frame {
                status: 1,
                ..down(0x1e, 1)
            },
            Frame {
                session: 2,
                ..down(0x1e, 1)
            },
            down(0, 1),
            down(0x3b, 1),
            down(0x1e, 2),
        ] {
            let (mut owner, state) = fixture();
            assert!(owner.accept_sequence(down(0x1e, 1)));
            assert!(owner.cancel());
            assert_eq!(owner.edge_status(changed), 1, "{changed:?}");
            assert!(state.borrow().edges.is_empty());
        }
    }

    #[test]
    fn a_key_owned_at_cancel_cannot_be_reclassified_as_valid_queued_down() {
        let (mut owner, state) = fixture();
        let request = down(0x1e, 1);
        assert!(owner.accept_sequence(request));
        assert_eq!(owner.edge_status(request), 0);
        assert!(owner.cancel());
        let duplicate_key = down(0x1e, 2);
        assert!(owner.accept_sequence(duplicate_key));
        assert_eq!(owner.edge_status(duplicate_key), 1);
        assert_eq!(
            state.borrow().edges,
            [
                (PhysicalKey(0x1e), Edge::Down),
                (PhysicalKey(0x1e), Edge::Up)
            ]
        );
    }

    #[test]
    fn observed_protocol_focus_and_physical_faults_survive_later_cancel() {
        for kind in 0..4 {
            let (mut owner, state) = fixture();
            if kind == 0 {
                assert!(owner.accept_sequence(down(0x3b, 1)));
                assert_eq!(owner.edge_status(down(0x3b, 1)), 1);
            } else if kind == 1 {
                owner.stop_faulted(); // watchdog/parent failure has already been observed
            }
            assert!(owner.cancel());
            if kind == 2 {
                state.borrow_mut().lost_focus = true;
            } else if kind == 3 {
                state.borrow_mut().physically_held = true;
            }
            let request = down(0x1e, if kind == 0 { 2 } else { 1 });
            assert!(owner.accept_sequence(request));
            assert_eq!(owner.edge_status(request), 1, "fault kind {kind}");
            assert!(state.borrow().edges.is_empty());
        }
    }

    #[test]
    fn successful_release_retry_does_not_erase_the_prior_release_fault() {
        let (mut owner, state) = fixture();
        let voice = down(0x38, 1);
        assert!(owner.accept_sequence(voice));
        assert_eq!(owner.edge_status(voice), 0);
        state.borrow_mut().fail = Some(PhysicalKey(0x38));
        assert!(!owner.cancel());
        assert_eq!(owner.count(), 1);
        state.borrow_mut().fail = None;
        assert!(owner.stop());
        assert!(owner.cancel()); // a later event cannot relabel the earlier fault
        let request = down(0x1e, 2);
        assert!(owner.accept_sequence(request));
        assert_eq!(owner.edge_status(request), 1);
        assert_eq!(owner.count(), 0);
        assert_eq!(
            state.borrow().edges,
            [
                (PhysicalKey(0x38), Edge::Down),
                (PhysicalKey(0x38), Edge::Up)
            ]
        );
    }
}
