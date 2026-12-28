//! The signed opening of an explicitly admitted whole-song fixed Virtual
//! take. Input provenance, the selected target and the start epoch belong
//! to the caller. This module never receives or sends keyboard events.
use super::super::{ClockPhase, INVALID, MAX_REVIEW_PREROLL_FRAMES, Match, Series, Session};

const BEFORE: &str =
    "Отрицательное время допустимо только до начала целой игровой партии Virtual Piano.";

impl Session {
    /// Advance the original source clock before frame zero. The UI playhead
    /// stays at zero, while scoring and the historical archive retain the
    /// exact negative position. No lead is added to calibration or notes.
    ///
    /// Only the first call admits an unstarted take. Later calls keep the
    /// timing frozen at that admission. Once ordinary advance(0 or later)
    /// enters the source, this API cannot reopen the pre-roll.
    pub fn advance_game_pre_roll(&mut self, source_frame: i64) -> Result<(), &'static str> {
        if source_frame >= 0
            || source_frame.unsigned_abs() > MAX_REVIEW_PREROLL_FRAMES
            || self.source.fixed.is_some()
            || !self.take.virtual_keys
        {
            return Err(BEFORE);
        }
        let t = &mut self.take;
        if t.closed || t.paused {
            return Err(BEFORE);
        }
        match t.clock {
            ClockPhase::Source => return Err(BEFORE),
            ClockPhase::BeforeSource(previous) if source_frame < previous => return Err(INVALID),
            ClockPhase::Unstarted if t.timing.is_some() || t.frame != 0 || t.input_id != 0 => {
                return Err(BEFORE);
            }
            _ => {}
        }
        if t.timing.is_none() {
            t.timing = Some(self.pending);
            if self.series.timing != self.pending {
                self.series = Series {
                    timing: self.pending,
                    ..Series::default()
                };
            }
        }
        t.clock = ClockPhase::BeforeSource(source_frame);
        t.expire(&self.source, false)
    }

    /// A fresh admitted Human attack at the exact last signed advance.
    /// Program edges, held keys and repeats must never call this method.
    pub fn press_game_pre_roll(
        &mut self,
        pitch: u8,
        source_frame: i64,
    ) -> Result<Option<Match>, &'static str> {
        if source_frame >= 0
            || source_frame.unsigned_abs() > MAX_REVIEW_PREROLL_FRAMES
            || self.source.fixed.is_some()
            || !self.take.virtual_keys
        {
            return Err(BEFORE);
        }
        let t = &mut self.take;
        if t.closed || t.paused {
            return Ok(None);
        }
        if t.clock != ClockPhase::BeforeSource(source_frame) || pitch > 127 {
            return Err(INVALID);
        }
        if !(36..=96).contains(&pitch) {
            return Ok(None);
        }
        let next_id = t.input_id.checked_add(1).ok_or(INVALID)?;
        let hit = t
            .section
            .rhythm
            .observe(
                next_id,
                pitch,
                t.timing.ok_or(INVALID)?.score_signed_ms(source_frame),
                true,
            )
            .map_err(|_| INVALID)?;
        t.input_id = next_id;
        if let Some(hit) = hit {
            t.score.apply(hit.grade).map_err(|_| INVALID)?;
            t.journal.press_before_source(
                &self.source,
                t.speed,
                hit,
                pitch,
                source_frame.unsigned_abs(),
            );
        }
        Ok(hit)
    }
}

#[cfg(test)]
mod tests;
