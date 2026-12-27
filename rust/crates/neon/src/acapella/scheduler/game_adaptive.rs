//! Project immutable, already checked phrase variants onto one shared clock.
//! A replacement chooses among those variants; it never reruns assignment or
//! physical-plan preparation while the session is playing.
use super::*;
use pianino_assist::Level;
use pianino_preview::practice::PreparedGameAdaptive;

impl KeyPlan {
    /// Build only the program edges of the selected prepared variants. Every
    /// combination shares the original source end and the union's maximum
    /// release tail, so choosing a future phrase cannot move the transport.
    /// The live owner remains responsible for source/epoch admission and for
    /// retaining the committed assignment prefix before replacing a Driver.
    pub(crate) fn prepare_adaptive_game_session(
        prepared: &PreparedGameAdaptive,
        levels: &[Level],
        source_origin_ms: u16,
        stop: &AtomicBool,
    ) -> Result<Self, &'static str> {
        check(stop)?;
        let checked = prepared.plan();
        if levels.len() != checked.phrase_count()
            || levels.iter().any(|&level| level > checked.selected())
        {
            return Err("Уровни будущих фраз не соответствуют подготовленной партии.");
        }
        let origin_us = u64::from(source_origin_ms) * 1000;
        if origin_us < checked.required_lead_us() {
            return Err("До начала партии не хватает времени для подготовки Shift.");
        }
        let origin_frames = frames_ceil(origin_us)?;
        let source_frames = prepared.source_duration_frames();
        let source_end = source_frames.checked_add(origin_frames).ok_or(INVALID)?;
        let last_us =
            u64::try_from(i128::from(prepared.max_program_edge_us()) + i128::from(origin_us))
                .map_err(|_| INVALID)?;
        let release_end = frames_ceil(last_us)?.checked_add(1).ok_or(INVALID)?;
        let timeline = Timeline::midi_only_with_lead_and_tail(
            source_frames,
            origin_frames,
            release_end.saturating_sub(source_end),
        )?;

        let mut edge_count = 0usize;
        for (phrase, &level) in levels.iter().enumerate() {
            check(stop)?;
            edge_count = edge_count
                .checked_add(checked.phrase(phrase, level).ok_or(INVALID)?.edges().len())
                .ok_or(INVALID)?;
        }
        let mut deadlines = Vec::new();
        deadlines
            .try_reserve_exact(edge_count)
            .map_err(|_| INVALID)?;
        for (phrase, &level) in levels.iter().enumerate() {
            check(stop)?;
            for edge in checked.phrase(phrase, level).ok_or(INVALID)?.edges() {
                if deadlines.len() % 256 == 0 {
                    check(stop)?;
                }
                let at_us = u64::try_from(i128::from(edge.at_us) + i128::from(origin_us))
                    .map_err(|_| INVALID)?;
                deadlines.push(KeyDeadline {
                    at_us,
                    code: edge.code,
                    down: edge.down,
                });
            }
        }
        // Identical to fixed Assist's 15/12/8-ms physical contract. These are
        // already placed absolute deadlines; UnplacedPlan::place would add
        // the source origin twice. Reuse only pairing and sparse seek indexing.
        let timing = Timing {
            hold_ms: 15,
            key_gap_ms: 12,
            modifier_lead_ms: 8,
            max_notes_per_burst: 128,
            ..Timing::default()
        };
        let unplaced = Self::unplaced(&deadlines, timeline.duration(), timing, stop)?;
        if unplaced.midi_frames != timeline.duration() {
            return Err("Будущая партия вышла за подготовленную шкалу времени.");
        }
        check(stop)?;
        Ok(Self {
            timeline,
            timing: unplaced.timing,
            events: unplaced.events,
            seek_masks: unplaced.seek_masks,
        })
    }
}

#[cfg(test)]
mod tests;
