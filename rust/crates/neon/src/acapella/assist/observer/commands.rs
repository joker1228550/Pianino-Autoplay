//! Independent, bounded transport cursor. The musical stream has one owner;
//! draining either reader never discards the other reader's pending edges.
use super::{Fault, MAX_INPUT_EVENTS, Origin, PhysicalEvent, PhysicalKeys, PhysicalSnapshot};
use crate::acapella::{
    input::{Edge, TargetIdentity},
    live_input::Command,
    midi_only::MidiCommands,
    voice_key::PhysicalKey,
};
use std::sync::atomic::{AtomicU64, Ordering};

const INVALID: &str = "Потеряна привязка или непрерывность физических команд Assist.";
const STALE: &str = "Команда относится к устаревшему физическому наблюдателю.";
const MAX_AGE_NS: u64 = 100_000_000;
static NEXT_SCOPE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Scope {
    generation: u64,
    keys: [Option<PhysicalKey>; 3],
}
impl Scope {
    pub(super) fn new(commands: MidiCommands) -> Result<Self, Fault> {
        let keys = commands.plain_keys().map_err(|_| Fault::Unsupported)?;
        for (i, key) in keys.iter().enumerate() {
            if key.is_some() && keys[..i].contains(key) {
                return Err(Fault::Unsupported);
            }
        }
        let generation = NEXT_SCOPE
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                value.checked_add(1)
            })
            .map_err(|_| Fault::Overflow)?;
        Ok(Self { generation, keys })
    }
    pub(super) fn contains(self, key: PhysicalKey) -> bool {
        self.keys.contains(&Some(key))
    }
    pub(super) fn held(self, physical: PhysicalKeys) -> bool {
        self.keys
            .into_iter()
            .flatten()
            .any(|key| physical.contains(key))
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Event {
    physical: PhysicalEvent,
    // Capture modifiers at the event, not at a later poll after their Up.
    held: PhysicalKeys,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Boundary {
    scope: Scope,
    after_sequence: u64,
}

pub(super) struct Queue {
    scope: Scope,
    after_sequence: u64,
    events: [Option<Event>; MAX_INPUT_EVENTS],
    count: usize,
}
impl Queue {
    pub(super) fn new(scope: Scope) -> Self {
        Self {
            scope,
            after_sequence: 0,
            events: [None; MAX_INPUT_EVENTS],
            count: 0,
        }
    }
    pub(super) fn full_for(&self, key: PhysicalKey) -> bool {
        self.scope.contains(key) && self.count == MAX_INPUT_EVENTS
    }
    pub(super) fn record(&mut self, physical: PhysicalEvent, held: PhysicalKeys) {
        if self.scope.contains(physical.key) {
            self.events[self.count] = Some(Event { physical, held });
            self.count += 1;
        }
    }
    pub(super) fn drain(&mut self, through_sequence: u64, output: &mut Vec<Event>) -> Boundary {
        output.clear();
        output.extend(
            self.events[..self.count]
                .iter_mut()
                .filter_map(Option::take),
        );
        self.count = 0;
        let boundary = Boundary {
            scope: self.scope,
            after_sequence: self.after_sequence,
        };
        self.after_sequence = through_sequence;
        boundary
    }
}

/// A single consumer admitted after the coordinator's release checks. It is
/// bound to the native observer generation as well as session, target and
/// exact configured keys; a reinstall cannot reuse an earlier cursor.
pub struct CommandCursor {
    scope: Scope,
    session: u64,
    target: TargetIdentity,
    through_sequence: u64,
    at_ns: u64,
    fault: Option<&'static str>,
}
impl CommandCursor {
    /// Discard pre-admission edges. A held snapshot is only a veto and never
    /// seeds a command; the very first genuine edge after admission is kept.
    pub(super) fn admit(snapshot: PhysicalSnapshot, boundary: Boundary) -> Result<Self, String> {
        if snapshot.session == 0
            || boundary.scope.generation == 0
            || boundary.after_sequence > snapshot.through_sequence
        {
            return Err(INVALID.into());
        }
        if boundary.scope.held(snapshot.held) {
            return Err("Отпустите командные клавиши перед игровым Assist.".into());
        }
        Ok(Self {
            scope: boundary.scope,
            session: snapshot.session,
            target: snapshot.target,
            through_sequence: snapshot.through_sequence,
            at_ns: snapshot.at_ns,
            fault: None,
        })
    }

    pub(super) fn reduce(
        &mut self,
        snapshot: PhysicalSnapshot,
        boundary: Boundary,
        events: &[Event],
        now_ns: u64,
    ) -> Result<Option<Command>, String> {
        if let Some(error) = self.fault {
            return Err(error.into());
        }
        let result = self.reduce_valid(snapshot, boundary, events, now_ns);
        if let Err(error) = result {
            self.fault = Some(error);
        }
        result.map_err(String::from)
    }

    fn reduce_valid(
        &mut self,
        snapshot: PhysicalSnapshot,
        boundary: Boundary,
        events: &[Event],
        now_ns: u64,
    ) -> Result<Option<Command>, &'static str> {
        if boundary.scope != self.scope
            || snapshot.session != self.session
            || snapshot.target != self.target
            || boundary.after_sequence != self.through_sequence
            || snapshot.through_sequence < self.through_sequence
            || snapshot.at_ns < self.at_ns
            || events.len() > MAX_INPUT_EVENTS
        {
            return Err(INVALID);
        }
        if snapshot.at_ns > now_ns || now_ns - snapshot.at_ns > MAX_AGE_NS {
            return Err(STALE);
        }
        let mut last_sequence = self.through_sequence;
        let mut last_ns = self.at_ns;
        let mut fresh = [false; 3];
        for event in events {
            let physical = event.physical;
            if physical.session != self.session
                || physical.target != self.target
                || physical.sequence <= last_sequence
                || physical.sequence > snapshot.through_sequence
                || physical.at_ns < last_ns
                || physical.at_ns > snapshot.at_ns
                || !self.scope.contains(physical.key)
                || physical.origin == Origin::Unknown
                || physical.repeat
                    && (physical.origin != Origin::Physical || physical.edge != Edge::Down)
                || physical.origin == Origin::Physical
                    && event.held.contains(physical.key) != (physical.edge == Edge::Down)
            {
                return Err(INVALID);
            }
            last_sequence = physical.sequence;
            last_ns = physical.at_ns;
            if physical.origin != Origin::Physical
                || physical.edge != Edge::Down
                || physical.repeat
                || event.held.system_modifier()
            {
                continue;
            }
            for (selected, key) in fresh.iter_mut().zip(self.scope.keys) {
                *selected |= key == Some(physical.key);
            }
        }
        // Commit only after the whole bounded batch passed validation. Stop
        // wins over every Start/Pause in the batch, regardless of edge order.
        self.through_sequence = snapshot.through_sequence;
        self.at_ns = snapshot.at_ns;
        Ok(
            [(2, Command::Stop), (1, Command::Pause), (0, Command::Start)]
                .into_iter()
                .find_map(|(i, command)| fresh[i].then_some(command)),
        )
    }
}

#[cfg(test)]
mod tests;
