//! Bounded physical input retained for one explicit game attempt.
//!
//! The Windows adapter observes low-level keyboard flags on a dedicated
//! message-loop thread. It never suppresses input, injects a hook DLL,
//! records text, or uses the logical key state as physical provenance.
//! Its queue and continuity rules are independently testable here.
use super::{MAX_INPUT_EVENTS, Origin, PhysicalEvent, PhysicalKeys, PhysicalSnapshot};
use crate::acapella::{
    input::{Edge, TargetIdentity, slot},
    voice_key::PhysicalKey,
};

mod commands;
pub use commands::CommandCursor;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::WindowsObserver;

const LOOP_GAP_NS: u64 = 50_000_000;
const PACKET_GAP_MS: u32 = 50;

/// Exact values from the continuity check that actually failed. This bounded
/// evidence is diagnostic only; it neither changes admission nor identifies
/// why Windows delivered or scheduled work late.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GapObservation {
    LoopInterval {
        previous_ns: u64,
        current_ns: u64,
    },
    PacketAge {
        sampled_tick_ms: u32,
        packet_tick_ms: u32,
    },
}
impl GapObservation {
    /// The existing admission bound, in the unit carried by this variant.
    pub fn limit(self) -> u64 {
        match self {
            Self::LoopInterval { .. } => LOOP_GAP_NS,
            Self::PacketAge { .. } => u64::from(PACKET_GAP_MS),
        }
    }
}

fn continuous(previous: u64, next: u64) -> Result<(), Fault> {
    let elapsed = next.checked_sub(previous).ok_or(Fault::Clock)?;
    if elapsed > LOOP_GAP_NS {
        Err(Fault::Gap(GapObservation::LoopInterval {
            previous_ns: previous,
            current_ns: next,
        }))
    } else {
        Ok(())
    }
}

fn packet_fresh(sampled_tick_ms: u32, packet_tick_ms: u32) -> Result<(), Fault> {
    if sampled_tick_ms.wrapping_sub(packet_tick_ms) > PACKET_GAP_MS {
        Err(Fault::Gap(GapObservation::PacketAge {
            sampled_tick_ms,
            packet_tick_ms,
        }))
    } else {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    Closed,
    Focus,
    Clock,
    Gap(GapObservation),
    Overflow,
    Unsupported,
    Baseline,
    Native,
    Reentrant,
    Timeout,
    Cleanup,
}
impl Fault {
    fn message(self) -> &'static str {
        match self {
            Self::Closed => "Физический наблюдатель Assist завершён.",
            Self::Focus => "Выбранное игровое окно потеряло фокус или изменилось.",
            Self::Clock => "Монотонные часы физического наблюдателя недоступны.",
            Self::Gap(_) => "Наблюдение клавиатуры задержалось; непрерывность Assist потеряна.",
            Self::Overflow => "Очередь физических событий переполнена; Assist остановлен.",
            Self::Unsupported => "Получено неподдерживаемое событие физической клавиатуры.",
            Self::Baseline => "Отпустите музыкальные клавиши и модификаторы перед Assist.",
            Self::Native => "Windows не запустила наблюдение клавиатуры Assist.",
            Self::Reentrant => "Нарушен последовательный доступ к физическому наблюдателю.",
            Self::Timeout => "Физический наблюдатель Assist не подтвердил свежий снимок.",
            Self::Cleanup => "Windows не подтвердила завершение физического наблюдателя.",
        }
    }
}

/// A worker termination can race with a pending snapshot or explicit close.
/// Preserve its first actual failure; a closed mailbox is only a fallback,
/// and a later cleanup error must not replace the original cause.
#[derive(Default)]
struct TerminalFault(Option<Fault>);
impl TerminalFault {
    fn record(&mut self, fault: Fault) {
        self.0.get_or_insert(fault);
    }
    fn reason(&self, fallback: Fault) -> Fault {
        self.0.unwrap_or(fallback)
    }
    fn gap(&self) -> Option<GapObservation> {
        match self.0 {
            Some(Fault::Gap(observation)) => Some(observation),
            _ => None,
        }
    }
    fn cleanup(&self, result: Result<(), Fault>) -> Result<(), Fault> {
        self.0.map_or(result, Err)
    }
}

/// The only retained data are scan-code edges in this bounded session.
/// The first failure is terminal, including a transient focus leave/return.
struct Stream {
    session: u64,
    target: TargetIdentity,
    sequence: u64,
    last_ns: u64,
    held: PhysicalKeys,
    events: [Option<PhysicalEvent>; MAX_INPUT_EVENTS],
    count: usize,
    commands: Option<commands::Queue>,
    fault: Option<Fault>,
}
impl Stream {
    fn new(session: u64, target: TargetIdentity) -> Result<Self, Fault> {
        if session == 0 {
            return Err(Fault::Unsupported);
        }
        Ok(Self {
            session,
            target,
            sequence: 0,
            last_ns: 0,
            held: PhysicalKeys::default(),
            events: [None; MAX_INPUT_EVENTS],
            count: 0,
            commands: None,
            fault: None,
        })
    }
    fn fail(&mut self, fault: Fault) {
        self.fault.get_or_insert(fault);
    }
    fn record(&mut self, at_ns: u64, key: PhysicalKey, edge: Edge, origin: Origin) {
        if self.fault.is_some() {
            return;
        }
        let failure = if at_ns < self.last_ns {
            Some(Fault::Clock)
        } else if slot(key).is_none() || origin == Origin::Unknown {
            Some(Fault::Unsupported)
        } else if self.count == MAX_INPUT_EVENTS
            || self.sequence == u64::MAX
            || self
                .commands
                .as_ref()
                .is_some_and(|queue| queue.full_for(key))
        {
            Some(Fault::Overflow)
        } else {
            None
        };
        if let Some(failure) = failure {
            self.fail(failure);
            return;
        }
        let repeat = origin == Origin::Physical && edge == Edge::Down && self.held.contains(key);
        // Synthetic Up must not release a simultaneous physical hold, and
        // synthetic Down must never become a fresh transport or music key.
        if origin == Origin::Physical && self.held.set(key, edge == Edge::Down).is_err() {
            self.fail(Fault::Unsupported);
            return;
        }
        self.sequence += 1;
        self.last_ns = at_ns;
        let event = PhysicalEvent {
            session: self.session,
            target: self.target,
            sequence: self.sequence,
            at_ns,
            key,
            edge,
            origin,
            repeat,
        };
        self.events[self.count] = Some(event);
        self.count += 1;
        if let Some(commands) = &mut self.commands {
            commands.record(event, self.held);
        }
    }
    fn snapshot(&mut self, at_ns: u64) -> Result<PhysicalSnapshot, Fault> {
        if at_ns < self.last_ns {
            self.fail(Fault::Clock);
        }
        if let Some(fault) = self.fault {
            return Err(fault);
        }
        self.last_ns = at_ns;
        Ok(PhysicalSnapshot {
            session: self.session,
            target: self.target,
            through_sequence: self.sequence,
            at_ns,
            held: self.held,
        })
    }
    fn drain(&mut self, output: &mut Vec<PhysicalEvent>) {
        output.clear();
        output.extend(
            self.events[..self.count]
                .iter_mut()
                .filter_map(Option::take),
        );
        self.count = 0;
    }
    fn drain_commands(
        &mut self,
        output: &mut Vec<commands::Event>,
    ) -> Result<commands::Boundary, Fault> {
        if let Some(fault) = self.fault {
            return Err(fault);
        }
        let commands = self.commands.as_mut().ok_or(Fault::Unsupported)?;
        Ok(commands.drain(self.sequence, output))
    }
}

/// Decode precisely the documented KBDLLHOOKSTRUCT flags. Keep E0 identity;
/// a malformed transition or provenance is not silently called physical.
fn decode(message: usize, scan: u32, flags: u32) -> Result<(PhysicalKey, Edge, Origin), Fault> {
    let edge = match message {
        0x0100 | 0x0104 => Edge::Down,
        0x0101 | 0x0105 => Edge::Up,
        _ => return Err(Fault::Unsupported),
    };
    if flags & !0xb3 != 0
        || (flags & 0x80 != 0) != (edge == Edge::Up)
        || flags & 0x02 != 0 && flags & 0x10 == 0
        || !(1..=0x7f).contains(&scan)
    {
        return Err(Fault::Unsupported);
    }
    let key = PhysicalKey(scan as u16 | if flags & 1 != 0 { 0xe000 } else { 0 });
    let origin = if flags & 0x10 != 0 {
        Origin::Injected
    } else {
        Origin::Physical
    };
    Ok((key, edge, origin))
}

#[cfg(test)]
mod tests;
