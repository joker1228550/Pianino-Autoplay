//! Typed one-edge Windows sender for Source's own GameAccepted endpoint.
//! It cannot be constructed from a raw PID/HWND or a legacy InputBackend.
//! The observer creates it from its retained target and unique program gate;
//! no UI, production launcher or game-mode permission is introduced here.

use super::{Input, InputBackend, SendInput, WindowInput, packet};
use crate::acapella::{
    game_collision::Delivery,
    input::{Edge, PhysicalKey, game_accepted::Writer},
};

/// The target stays alive through its existing retained process capability.
/// There is no Clone or extraction API for a bound native sender.
pub struct GameWriter {
    target: WindowInput,
}

impl GameWriter {
    pub(in crate::acapella) fn from_source(target: WindowInput) -> Self {
        Self { target }
    }
}

fn dispatch(
    key: PhysicalKey,
    edge: Edge,
    target_current: impl FnOnce() -> bool,
    send: impl FnOnce(&Input) -> u32,
) -> Delivery {
    let Ok(input) = packet(key, edge) else {
        return Delivery::Rejected;
    };
    // Cleanup Up has exactly the same selected-foreground requirement as
    // Down. A boundary refusal is proven zero dispatch, not an accepted Up.
    if !target_current() {
        return Delivery::Rejected;
    }
    match send(&input) {
        // One actual accepted edge remains delivered even if a concurrent
        // callback revokes the observer immediately afterwards. GameAccepted
        // records the boundary separately and retains the possible Down.
        1 => Delivery::Accepted,
        0 => Delivery::Rejected,
        _ => Delivery::Partial,
    }
}

impl Writer for GameWriter {
    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Delivery {
        self.target.delivered_qpc = None;
        let result = dispatch(
            key,
            edge,
            || self.target.target_current(),
            |input| {
                // SAFETY: one initialized SDK INPUT for the Source-owned
                // foreground target. Windows acceptance is not proof of
                // delivery to a game; the exact count is preserved below.
                unsafe { SendInput(1, input, std::mem::size_of::<Input>() as i32) }
            },
        );
        if result == Delivery::Accepted {
            self.target.delivered_qpc = pianino_output::loopback::qpc::now();
        }
        result
    }
}

#[cfg(test)]
mod tests;
