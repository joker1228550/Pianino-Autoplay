//! Execute one of the already admitted adaptive phrase variants with the
//! existing ACK-aware driver. This is not a Majestic re-arrangement pass.
use super::*;
use pianino_assist::{
    Level,
    game::{Action, Prepared},
};
use pianino_preview::practice::GameAttempt;

impl KeyPlan {
    /// All-human phrases need no key driver. Every automatic edge retains
    /// its exact source identity/order; only the shared clock origin is added.
    pub fn prepare_game_phrase(
        source: &Prepared,
        phrase: usize,
        tier: Level,
        origin_frame: u64,
        duration_frame: u64,
        stop: &AtomicBool,
    ) -> Result<Option<Self>, &'static str> {
        Self::prepare_game_phrase_inner(source, phrase, tier, origin_frame, duration_frame, || {
            check(stop)
        })
    }

    pub fn prepare_game_phrase_cancellable(
        source: &Prepared,
        phrase: usize,
        tier: Level,
        origin_frame: u64,
        duration_frame: u64,
        stop: &AtomicBool,
    ) -> Result<Option<Self>, crate::acapella::operation::OperationError> {
        Self::prepare_game_phrase_inner(source, phrase, tier, origin_frame, duration_frame, || {
            crate::acapella::operation::OperationError::check_stop(stop)
        })
    }

    fn prepare_game_phrase_inner<E: From<&'static str>>(
        source: &Prepared,
        phrase: usize,
        tier: Level,
        origin_frame: u64,
        duration_frame: u64,
        check: impl Fn() -> Result<(), E>,
    ) -> Result<Option<Self>, E> {
        check()?;
        let variant = source.variant(phrase, tier).ok_or(INVALID)?;
        let timeline = Timeline::midi_only(duration_frame)?;
        if variant.edges().is_empty() {
            return Ok(None);
        }
        let mut events = Vec::new();
        events
            .try_reserve_exact(variant.edges().len())
            .map_err(|_| INVALID)?;
        let mut seek_masks = Vec::new();
        seek_masks
            .try_reserve_exact(variant.edges().len() / SEEK_BLOCK + 1)
            .map_err(|_| INVALID)?;
        seek_masks.push(0);
        let mut held = 0u64;
        let mut previous = 0;
        for (index, edge) in variant.edges().iter().enumerate() {
            if index % 256 == 0 {
                check()?;
            }
            let frame = GameAttempt::place_edge(origin_frame, edge.at_us()).map_err(|_| INVALID)?;
            let code = edge.key().scan_code().code();
            let down = edge.action() == Action::Down;
            let bit = 1u64 << code;
            if frame < previous
                || frame >= duration_frame
                || (held & bit != 0) == down
                || code == SHIFT && held & !(1u64 << SHIFT) != 0
            {
                return Err(INVALID.into());
            }
            if down {
                held |= bit;
            } else {
                held &= !bit;
            }
            events.push(TimedEdge { frame, code, down });
            if events.len().is_multiple_of(SEEK_BLOCK) {
                seek_masks.push(held);
            }
            previous = frame;
        }
        if held != 0 {
            return Err(INVALID.into());
        }
        check()?;
        Ok(Some(Self {
            timeline,
            timing: source.accepted_timing().unwrap_or(Timing {
                hold_ms: 15,
                key_gap_ms: 24,
                modifier_lead_ms: 8,
                max_notes_per_burst: 128,
                ..Timing::default()
            }),
            events,
            seek_masks,
            modifier_tail_ms: 8,
        }))
    }
}

#[cfg(test)]
mod tests;
