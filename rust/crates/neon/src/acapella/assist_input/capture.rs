use super::{CapturedEdge, InputError, QUEUE_CAPACITY, Token, Watermark};
use crate::acapella::game_collision::{self, CaptureGuard, ProgramGate};
use pianino_assist::majestic::Layout;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    mpsc::{self, Receiver, SyncSender, TryRecvError},
};

pub(super) const SLOTS: usize = 55;
const SHIFT: u64 = (1 << 0x2a) | (1 << 0x36);
static NEXT_EPOCH: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub(super) struct Scope {
    pub mask: u64,
    pitches: [[Option<u8>; SLOTS]; 2],
}

impl Scope {
    fn new(layout: &Layout) -> Result<Self, InputError> {
        let mut scope = Self {
            mask: 0,
            pitches: [[None; SLOTS]; 2],
        };
        for (pitch, key) in layout
            .iter()
            .enumerate()
            .filter_map(|(p, k)| k.map(|k| (p, k)))
        {
            if !matches!(key.code, 2..=11 | 16..=25 | 30..=38 | 44..=50) {
                return Err(InputError::InvalidMapping);
            }
            let slot = &mut scope.pitches[usize::from(key.shift)][usize::from(key.code)];
            if slot.is_some() {
                return Err(InputError::InvalidMapping);
            }
            *slot = Some(pitch as u8);
            scope.mask |= 1 << key.code;
        }
        if scope.mask == 0 {
            return Err(InputError::InvalidMapping);
        }
        scope.mask |= SHIFT;
        Ok(scope)
    }
}

/// Raw metadata exists only at the native boundary and in controlled tests.
/// The public consumer cannot label logical keyboard state as non-injected.
#[derive(Clone, Copy)]
pub(super) struct RawEdge {
    pub code: u32,
    pub flags: u32,
    pub command_modifier: bool,
    pub down: bool,
    pub at_ns: u64,
}

struct Filter {
    token: Token,
    scope: Scope,
    held: u64,
    initial: u64,
    pitch: [Option<u8>; SLOTS],
    sequence: u64,
    last_ns: u64,
}

impl Filter {
    fn seed(&mut self, initial: u64, command_held: bool, at_ns: u64) -> Result<(), InputError> {
        if command_held {
            return Err(InputError::CommandModifier);
        }
        if self.sequence != 0 || initial & !self.scope.mask != 0 {
            return Err(InputError::InvalidEvent);
        }
        self.clock(at_ns)?;
        self.held = initial;
        self.initial = initial;
        Ok(())
    }

    fn clock(&mut self, at_ns: u64) -> Result<(), InputError> {
        if at_ns < self.last_ns {
            return Err(InputError::ClockReversed);
        }
        self.last_ns = at_ns;
        Ok(())
    }

    fn accept(&mut self, event: RawEdge) -> Result<Option<CapturedEdge>, InputError> {
        // Filter before touching time, held keys, repeat state or Shift. A
        // synthetic Up must not release the person's own observed Down.
        if event.flags & 0x12 != 0 {
            return Ok(None);
        }
        // Capture command context before discarding non-piano/extended keys.
        // A Ctrl↓ note↓ Ctrl↑ burst cannot turn into an unmodified attack
        // merely because all three events precede the consumer's next poll.
        if event.command_modifier || event.flags & 0x20 != 0 {
            return Err(InputError::CommandModifier);
        }
        if event.flags & 0x01 != 0
            || event.code >= SLOTS as u32
            || self.scope.mask & (1 << event.code) == 0
        {
            return Ok(None);
        }
        if event.flags & !0xb3 != 0 || (event.flags & 0x80 == 0) != event.down {
            return Err(InputError::InvalidEvent);
        }
        self.clock(event.at_ns)?;
        let bit = 1u64 << event.code;
        let code = event.code as usize;
        if event.down == (self.held & bit != 0) {
            return Ok(None); // Initial hold, repeat Down, or duplicate Up.
        }
        if !event.down {
            self.held &= !bit;
            if self.initial & bit != 0 {
                self.initial &= !bit;
                self.pitch[code] = None;
                return Ok(None);
            }
        } else {
            self.held |= bit;
            // An initially held Shift is ambiguous. Quarantine all attacks
            // made under it until release; never infer it from program Shift.
            if self.initial & SHIFT != 0 && bit & SHIFT == 0 {
                self.initial |= bit;
                return Ok(None);
            }
            if bit & SHIFT == 0 {
                self.pitch[code] = self.scope.pitches[usize::from(self.held & SHIFT != 0)][code];
            }
        }
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or(InputError::InvalidEvent)?;
        let pitch = self.pitch[code];
        if !event.down {
            self.pitch[code] = None;
        }
        Ok(Some(CapturedEdge {
            token: self.token,
            sequence: self.sequence,
            at_ns: event.at_ns,
            code: event.code as u8,
            down: event.down,
            pitch,
            alt_context: event.flags & 0x20 != 0,
        }))
    }
}

pub(super) struct Shared {
    error: Arc<AtomicU8>,
    capture_valid: Arc<AtomicBool>,
    held: AtomicU64,
    watermark: AtomicU64,
    #[cfg(windows)]
    pub shutdown: std::sync::atomic::AtomicBool,
    #[cfg(all(windows, test))]
    pub observed_injected: AtomicU64,
}

impl Shared {
    pub fn close(&self, error: InputError) {
        // The first human-readable cause stays stable, but a later loss of
        // observation must still revoke cleanup knowledge independently.
        if error.invalidates_capture() {
            self.capture_valid.store(false, Ordering::SeqCst);
        }
        let _ = self
            .error
            .compare_exchange(0, error as u8, Ordering::AcqRel, Ordering::Acquire);
        self.held.store(0, Ordering::Release);
    }

    pub fn status(&self) -> Result<(), InputError> {
        InputError::stored_status(self.error.load(Ordering::Acquire))
    }

    pub fn publication_status(&self) -> Result<(), InputError> {
        self.status()?;
        if !self.capture_valid.load(Ordering::SeqCst) {
            return Err(InputError::ObserverUnavailable);
        }
        Ok(())
    }
}

/// Cancellation belongs to one observation epoch. It does not send any key,
/// stop another owner, or resume when focus returns.
#[derive(Clone)]
pub struct StopHandle {
    token: Token,
    shared: Arc<Shared>,
}

impl StopHandle {
    pub fn token(&self) -> Token {
        self.token
    }
    pub fn stop(&self, expected: Token) -> Result<(), InputError> {
        if expected != self.token {
            return Err(InputError::StaleToken);
        }
        self.shared.close(InputError::Stopped);
        Ok(())
    }
}

pub(super) struct Producer {
    filter: Filter,
    collision: CaptureGuard,
    send: SyncSender<CapturedEdge>,
    pub shared: Arc<Shared>,
}

impl Producer {
    pub fn scope(&self) -> &Scope {
        &self.filter.scope
    }
    pub fn seed(&mut self, initial: u64, command_held: bool, at_ns: u64) -> Result<(), InputError> {
        self.shared.status()?;
        if let Err(error) = self.filter.seed(initial, command_held, at_ns) {
            self.shared.close(error);
            return Err(error);
        }
        self.collision.seed(initial, at_ns);
        self.shared.held.store(initial, Ordering::Release);
        self.fence(at_ns)
    }

    pub fn observe(&mut self, event: RawEdge, current: bool) {
        if !current {
            self.collision.invalidate();
            self.shared.close(InputError::FocusLost);
            return;
        }
        // Run before accept/queue publication, including releases during the
        // bounded terminal cleanup interval. Synthetic metadata never changes
        // either the interlock or the scoring source.
        if event.flags & 0x12 == 0 {
            let command = event.command_modifier || event.flags & 0x20 != 0;
            let scoped = event.flags & 0x01 == 0
                && event.code < SLOTS as u32
                && self.filter.scope.mask & (1 << event.code) != 0;
            if command || scoped {
                if event.flags & !0xb3 != 0 || (event.flags & 0x80 == 0) != event.down {
                    self.collision.invalidate();
                    self.shared.close(InputError::InvalidEvent);
                    return;
                }
                if let Err(error) = self.collision.observe(
                    if command { 0 } else { event.code as u8 },
                    event.down,
                    event.at_ns,
                    command,
                ) {
                    self.shared.close(error);
                }
            }
        }
        if self.shared.status().is_err() {
            return;
        }
        match self.filter.accept(event) {
            Ok(Some(edge)) => {
                if self.send.try_send(edge).is_err() {
                    self.shared.close(InputError::Overflow);
                    return;
                }
                self.shared.held.store(self.filter.held, Ordering::Release);
                // This Release follows the enqueue. A consumer never advances
                // past a timestamp captured by a callback still publishing.
                self.shared
                    .watermark
                    .store(self.filter.last_ns, Ordering::Release);
            }
            Ok(None) => {
                self.shared.held.store(self.filter.held, Ordering::Release);
            }
            Err(error) => self.shared.close(error),
        }
    }

    #[cfg(windows)]
    pub fn cleanup_pending(&self) -> bool {
        self.collision.cleanup_pending()
    }

    #[cfg(windows)]
    pub fn revoke_capture(&self, error: InputError) {
        self.collision.invalidate();
        self.shared.close(error);
    }

    /// Called only on the producer/message-loop thread. A later callback
    /// timestamps itself on that same clock; it cannot predate this fence.
    pub fn fence(&mut self, at_ns: u64) -> Result<(), InputError> {
        self.shared.status()?;
        if let Err(error) = self.filter.clock(at_ns) {
            self.shared.close(error);
            return Err(error);
        }
        self.shared.watermark.store(at_ns, Ordering::Release);
        Ok(())
    }

    /// A concurrent Stop can win after the message loop checks status but
    /// before this producer publishes its next fence. That stops scoring,
    /// not the still-live observation needed to release owned notes/Shift.
    /// Leave the fence unchanged and let the loop enforce its existing
    /// bounded cleanup interval. Invalid capture can never enter this path.
    pub fn fence_or_cleanup(&mut self, at_ns: u64) -> Result<(), InputError> {
        match self.fence(at_ns) {
            Ok(()) => Ok(()),
            Err(
                InputError::Stopped
                | InputError::CommandModifier
                | InputError::ProgramCollision
                | InputError::ProgramDelivery,
            ) if self.collision.cleanup_pending() => Ok(()),
            Err(error) => Err(error),
        }
    }
}

pub(super) struct Inbox {
    token: Token,
    receive: Receiver<CapturedEdge>,
    pub shared: Arc<Shared>,
    pending: Option<CapturedEdge>,
    last_sequence: u64,
    last_ns: u64,
    pub program: Option<ProgramGate>,
}

impl Inbox {
    pub fn token(&self) -> Token {
        self.token
    }
    pub fn stop_handle(&self) -> StopHandle {
        StopHandle {
            token: self.token,
            shared: Arc::clone(&self.shared),
        }
    }

    pub fn drain_into(
        &mut self,
        expected: Token,
        mut current: impl FnMut() -> bool,
        edges: &mut Vec<CapturedEdge>,
    ) -> Result<Watermark, InputError> {
        edges.clear();
        if expected != self.token {
            return Err(InputError::StaleToken);
        }
        let result = (|| {
            self.shared.publication_status()?;
            if !current() {
                return Err(InputError::FocusLost);
            }
            let through_ns = self.shared.watermark.load(Ordering::Acquire);
            if through_ns < self.last_ns {
                return Err(InputError::ClockReversed);
            }
            for _ in 0..=QUEUE_CAPACITY {
                let edge = match self.pending.take() {
                    Some(edge) => edge,
                    None => match self.receive.try_recv() {
                        Ok(edge) => edge,
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            return Err(InputError::ObserverUnavailable);
                        }
                    },
                };
                if edge.at_ns > through_ns {
                    self.pending = Some(edge);
                    break;
                }
                if edge.token != self.token
                    || edge.sequence
                        != self
                            .last_sequence
                            .checked_add(1)
                            .ok_or(InputError::InvalidEvent)?
                    || edge.at_ns < self.last_ns
                {
                    return Err(InputError::InvalidEvent);
                }
                self.last_sequence = edge.sequence;
                self.last_ns = edge.at_ns;
                edges.push(edge);
            }
            // Selected HWND/TID/retained process and foreground are checked
            // again before publishing the batch, not only during capture.
            if !current() {
                return Err(InputError::FocusLost);
            }
            self.shared.publication_status()?;
            self.last_ns = through_ns;
            Ok(Watermark {
                token: self.token,
                through_ns,
            })
        })();
        if let Err(error) = result {
            edges.clear();
            self.pending = None;
            self.shared.close(error);
            while self.receive.try_recv().is_ok() {}
        }
        result
    }

    pub fn held_mask(&self, expected: Token, current: bool) -> Result<u64, InputError> {
        if expected != self.token {
            return Err(InputError::StaleToken);
        }
        self.shared.publication_status()?;
        if !current {
            self.shared.close(InputError::FocusLost);
            return Err(InputError::FocusLost);
        }
        let held = self.shared.held.load(Ordering::Acquire);
        self.shared.publication_status()?;
        Ok(held)
    }
}

pub(super) fn open(layout: &Layout, session: u64) -> Result<(Producer, Inbox), InputError> {
    if session == 0 {
        return Err(InputError::InvalidSession);
    }
    let scope = Scope::new(layout)?;
    let epoch = NEXT_EPOCH
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1))
        .map_err(|_| InputError::InvalidSession)?;
    let token = Token { session, epoch };
    let error = Arc::new(AtomicU8::new(0));
    let mut modes = [0u64; 2];
    for key in layout.iter().flatten() {
        modes[usize::from(key.shift)] |= 1 << key.code;
    }
    let (collision, program) = game_collision::bind(token, modes, Arc::clone(&error));
    let shared = Arc::new(Shared {
        error,
        capture_valid: collision.validity(),
        held: AtomicU64::new(0),
        watermark: AtomicU64::new(0),
        #[cfg(windows)]
        shutdown: std::sync::atomic::AtomicBool::new(false),
        #[cfg(all(windows, test))]
        observed_injected: AtomicU64::new(0),
    });
    let (send, receive) = mpsc::sync_channel(QUEUE_CAPACITY);
    let producer = Producer {
        filter: Filter {
            token,
            scope,
            held: 0,
            initial: 0,
            pitch: [None; SLOTS],
            sequence: 0,
            last_ns: 0,
        },
        collision,
        send,
        shared: Arc::clone(&shared),
    };
    Ok((
        producer,
        Inbox {
            token,
            receive,
            shared,
            pending: None,
            last_sequence: 0,
            last_ns: 0,
            program: Some(program),
        },
    ))
}

#[cfg(test)]
pub(super) fn publish_without_fence(producer: &mut Producer, event: RawEdge) {
    let edge = producer.filter.accept(event).unwrap().unwrap();
    producer.send.try_send(edge).unwrap();
}

#[cfg(test)]
pub(super) fn invalidate_without_reason(producer: &Producer) {
    // Interleaving between independent validity revocation and reason CAS.
    producer.collision.invalidate();
}
