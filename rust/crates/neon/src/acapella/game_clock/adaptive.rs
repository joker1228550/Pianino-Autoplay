//! Adaptive admission uses the latest possible Human target among all
//! preflighted variants. A later ownership choice cannot shorten grace.
use super::*;
use pianino_preview::practice::PreparedGameAdaptive;

impl GameClock {
    pub(crate) fn new_adaptive(
        prepared: &PreparedGameAdaptive,
        timeline: Timeline,
        ready: Watermark,
        initial_edges: &[CapturedEdge],
        start_at_ns: u64,
    ) -> Result<Self, Error> {
        if !initial_edges.is_empty() {
            return Err(Error::NonEmptyReadiness);
        }
        let token = ready.token();
        if token.session() == 0 || token.epoch() == 0 {
            return Err(Error::StaleToken);
        }
        if start_at_ns < ready.through_ns() {
            return Err(Error::StartBeforeReady);
        }
        let plan = prepared.plan();
        let offset_ms = prepared.timing().0;
        if !offset_ms.is_finite()
            || !(-250.0..=250.0).contains(&offset_ms)
            || plan.source().offset_ms().to_bits() != offset_ms.to_bits()
            || plan.phrase_count() == 0
            || plan.phrase_count() > 256
        {
            return Err(Error::InvalidPlan);
        }
        let source_duration = prepared.source_duration_frames();
        let source_end = timeline
            .midi_start()
            .checked_add(source_duration)
            .ok_or(Error::Overflow)?;
        if source_duration == 0
            || timeline.vocal_frames() != 0
            || timeline.midi_frames() != source_duration
            || timeline.duration() < source_end
            || timeline.midi_start() < frames_ceil(plan.required_lead_us())?
            || prepared.last_possible_human_frame() >= source_duration
        {
            return Err(Error::InvalidTimeline);
        }
        let late_delta = ((130.0 + offset_ms) * f64::from(RATE) / 1000.0).ceil() as i64;
        let late_source =
            (i128::from(prepared.last_possible_human_frame()) + i128::from(late_delta) + 1).max(0);
        let late_source = u64::try_from(late_source).map_err(|_| Error::Overflow)?;
        let terminal_frame = timeline.duration().max(
            timeline
                .midi_start()
                .checked_add(late_source)
                .ok_or(Error::Overflow)?,
        );
        let clock = Self {
            token,
            start_at_ns,
            source_lead_frames: timeline.midi_start(),
            terminal_source_frame: terminal_frame - timeline.midi_start(),
            musical_eof_ns: absolute_ns(start_at_ns, source_end)?,
            program_tail_ns: absolute_ns(start_at_ns, timeline.duration())?,
            terminal_ns: absolute_ns(start_at_ns, terminal_frame)?,
            last_sequence: 0,
            watermark_ns: ready.through_ns(),
        };
        if let Position::BeforeSource(frame) = clock.position(ready.through_ns())?
            && frame.unsigned_abs() > MAX_REVIEW_PREROLL_FRAMES
        {
            return Err(Error::PreRollTooLong);
        }
        Ok(clock)
    }
}
