//! A pure clock boundary for a whole-song Game Assist owner.
//! No input is sent, scored or replayed here. The caller must still revalidate
//! PreparedGameFixed::matches, its active document/target/observer epoch and
//! exact output receipts before committing a live run or natural completion.
//!
//! Capture timestamps and start_at_ns share the observer's Instant origin.
//! Source::start may wait for hook readiness, so that origin is not itself
//! the transport start. Supply the actual first, empty drain as readiness,
//! then explicitly choose the transport start at or after that watermark.
//!
//! Negative source positions remain BeforeSource. An admitted owner can
//! pass them to Session::advance_game_pre_roll/press_game_pre_roll; signed
//! review data uses PNREVIEW2 without changing old PNREVIEW1 bytes. This
//! clock does not authorize that owner or add source lead to calibration.
//! On interruption preserve an Interrupted snapshot before Session::cancel
//! clears the journal.

use super::{
    assist_input::{CapturedEdge, QUEUE_CAPACITY, Token, Watermark},
    audio::Timeline,
};
use pianino_assist::Owner;
use pianino_preview::{
    RATE,
    practice::{MAX_REVIEW_PREROLL_FRAMES, PreparedGameFixed},
};

const NANOS_PER_SECOND: i128 = 1_000_000_000;
/// Inbox may return its one pending edge followed by a complete queue.
const MAX_BATCH: usize = QUEUE_CAPACITY + 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidPlan,
    InvalidTimeline,
    NonEmptyReadiness,
    StartBeforeReady,
    PreRollTooLong,
    Overflow,
    StaleToken,
    BatchTooLarge,
    InvalidEvent,
    Sequence,
    ClockReversed,
    BeyondWatermark,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidPlan => "Игровые часы не соответствуют подготовленной партии.",
            Self::InvalidTimeline => {
                "Игровая шкала не покрывает исходную партию и подготовку Shift."
            }
            Self::NonEmptyReadiness => "До начала игровой партии уже получены новые нажатия.",
            Self::StartBeforeReady => "Игровая партия начинается раньше готовности наблюдения.",
            Self::PreRollTooLong => "Ожидание старта превышает предел раннего игрового ввода.",
            Self::Overflow => "Время игровой партии выходит за допустимые пределы.",
            Self::StaleToken => "Игровое нажатие относится к другой сессии или прежнему этапу.",
            Self::BatchTooLarge => "Пакет игровых нажатий превышает размер очереди.",
            Self::InvalidEvent => "В игровом пакете есть недопустимое нажатие.",
            Self::Sequence => "Нарушена последовательность игровых нажатий.",
            Self::ClockReversed => "Время игровых нажатий изменилось в обратную сторону.",
            Self::BeyondWatermark => "Игровое нажатие ещё не подтверждено наблюдаемым временем.",
        })
    }
}

impl std::error::Error for Error {}

/// The original source clock, including the declared scoring grace after
/// musical EOF. A position alone never grants permission to score an attack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    BeforeSource(i64),
    InSource(u64),
    AfterTerminal(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attack {
    sequence: u64,
    at_ns: u64,
    pitch: u8,
    position: Position,
}

impl Attack {
    pub fn sequence(self) -> u64 {
        self.sequence
    }
    pub fn at_ns(self) -> u64 {
        self.at_ns
    }
    pub fn pitch(self) -> u8 {
        self.pitch
    }
    pub fn position(self) -> Position {
        self.position
    }
}

/// A completely validated batch. Process attacks in this order, advancing
/// the future Session to each admitted source frame before its press. Only
/// afterwards may that owner advance to advance_source_frame. A bad batch
/// returns no attacks and leaves the clock cursor unchanged.
#[derive(Debug, PartialEq, Eq)]
pub struct Batch {
    attacks: Vec<Attack>,
    watermark: Watermark,
    frontier: Position,
    advance_source_frame: Option<u64>,
    musical_eof_elapsed: bool,
    program_tail_elapsed: bool,
    finish_time_ready: bool,
}

impl Batch {
    pub fn attacks(&self) -> &[Attack] {
        &self.attacks
    }
    pub fn watermark(&self) -> Watermark {
        self.watermark
    }
    pub fn frontier(&self) -> Position {
        self.frontier
    }
    /// Never exceeds the capture watermark or declared terminal frame.
    /// BeforeSource returns None, never a fabricated source frame zero.
    pub fn advance_source_frame(&self) -> Option<u64> {
        self.advance_source_frame
    }
    pub fn musical_eof_elapsed(&self) -> bool {
        self.musical_eof_elapsed
    }
    pub fn program_tail_elapsed(&self) -> bool {
        self.program_tail_elapsed
    }
    /// A temporal prerequisite only. The owner must also validate the active
    /// phase, target/epoch, observation and all possibly delivered output.
    pub fn finish_time_ready(&self) -> bool {
        self.finish_time_ready
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameClock {
    token: Token,
    start_at_ns: u64,
    source_lead_frames: u64,
    terminal_source_frame: u64,
    musical_eof_ns: u64,
    program_tail_ns: u64,
    terminal_ns: u64,
    last_sequence: u64,
    watermark_ns: u64,
}

fn frames_ceil(us: u64) -> Result<u64, Error> {
    u64::try_from((u128::from(us) * u128::from(RATE)).div_ceil(1_000_000))
        .map_err(|_| Error::Overflow)
}

fn absolute_ns(start_at_ns: u64, frame: u64) -> Result<u64, Error> {
    let delta = (u128::from(frame) * NANOS_PER_SECOND as u128).div_ceil(u128::from(RATE));
    let delta = u64::try_from(delta).map_err(|_| Error::Overflow)?;
    start_at_ns.checked_add(delta).ok_or(Error::Overflow)
}

impl GameClock {
    /// Bind a fresh observer to the exact already prepared MIDI-only clock.
    /// The caller supplies the Timeline from the KeyPlan built from this
    /// PreparedGameFixed, never one reconstructed from the last note. Its
    /// duration already includes the scheduler's jointly rounded Shift tail.
    /// This temporal check is not proof of source/target ownership.
    pub fn new(
        prepared: &PreparedGameFixed,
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
        let source = plan.source();
        let offset_ms = prepared.timing().0;
        if !offset_ms.is_finite()
            || !(-250.0..=250.0).contains(&offset_ms)
            || source.offset_ms().to_bits() != offset_ms.to_bits()
            || source.notes().len() != plan.part().owners().len()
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
        {
            return Err(Error::InvalidTimeline);
        }
        let mut last_human = None;
        for (note, owner) in source.notes().iter().zip(plan.part().owners()) {
            // PreparedGameFixed exports floor(frame * 1e6 / RATE); ceil is
            // the inverse, not a second musical-time rescaling.
            let start = frames_ceil(note.start_us)?;
            let end = frames_ceil(note.end_us)?;
            if start >= end || end > source_duration {
                return Err(Error::InvalidPlan);
            }
            if *owner == Owner::Human || prepared.is_adaptive() {
                last_human = Some(last_human.map_or(start, |previous: u64| previous.max(start)));
            }
        }
        let last_human = last_human.ok_or(Error::InvalidPlan)?;
        // Session uses rounded binary-fraction milliseconds. One complete
        // frame exceeds that rounding uncertainty and keeps this strictly
        // after its inclusive 130 ms window, including fractional offsets.
        // Never retime the notes or add source lead to the calibration.
        let late_delta = ((130.0 + offset_ms) * f64::from(RATE) / 1000.0).ceil() as i64;
        let late_source = (i128::from(last_human) + i128::from(late_delta) + 1).max(0);
        let late_source = u64::try_from(late_source).map_err(|_| Error::Overflow)?;
        // The original EOF and final attack window alone do not finish an
        // adaptive Session: its final phrase also has a strict review grace.
        // Preparation exports that Session-owned frame without changing the
        // source duration, scheduler timeline or calibrated attack window.
        let completion_source = late_source.max(prepared.completion_source_frame());
        let terminal_frame = timeline.duration().max(
            timeline
                .midi_start()
                .checked_add(completion_source)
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
        // Events may arrive at the first readiness watermark, including
        // while the owner waits before transport start. Their full negative
        // source position must fit Session and the saved review before this
        // clock can admit any batch. Never hide excess wait by clamping it.
        if let Position::BeforeSource(frame) = clock.position(ready.through_ns())?
            && frame.unsigned_abs() > MAX_REVIEW_PREROLL_FRAMES
        {
            return Err(Error::PreRollTooLong);
        }
        Ok(clock)
    }

    pub fn token(&self) -> Token {
        self.token
    }
    pub fn start_at_ns(&self) -> u64 {
        self.start_at_ns
    }
    pub fn source_lead_frames(&self) -> u64 {
        self.source_lead_frames
    }
    pub fn terminal_source_frame(&self) -> u64 {
        self.terminal_source_frame
    }
    pub fn terminal_ns(&self) -> u64 {
        self.terminal_ns
    }

    fn position(&self, at_ns: u64) -> Result<Position, Error> {
        let elapsed = i128::from(at_ns) - i128::from(self.start_at_ns);
        // Euclidean division is essential before start: -1 ns maps to the
        // preceding frame, never source zero through integer truncation.
        let transport = (elapsed * i128::from(RATE)).div_euclid(NANOS_PER_SECOND);
        let frame = transport - i128::from(self.source_lead_frames);
        if frame < 0 {
            return i64::try_from(frame)
                .map(Position::BeforeSource)
                .map_err(|_| Error::Overflow);
        }
        let frame = u64::try_from(frame).map_err(|_| Error::Overflow)?;
        Ok(if frame >= self.terminal_source_frame {
            Position::AfterTerminal(frame)
        } else {
            Position::InSource(frame)
        })
    }

    /// Validate every edge, including releases and Shift, before exposing any
    /// attacks or committing the cursor. The owner must interrupt on an
    /// error; ignoring/retrying a bad live batch cannot repair provenance.
    pub fn admit(&mut self, edges: &[CapturedEdge], watermark: Watermark) -> Result<Batch, Error> {
        if watermark.token() != self.token {
            return Err(Error::StaleToken);
        }
        if watermark.through_ns() < self.watermark_ns {
            return Err(Error::ClockReversed);
        }
        if edges.len() > MAX_BATCH {
            return Err(Error::BatchTooLarge);
        }
        let mut sequence = self.last_sequence;
        let mut at_ns = self.watermark_ns;
        let mut attacks = Vec::with_capacity(edges.len());
        for edge in edges {
            if edge.token() != self.token {
                return Err(Error::StaleToken);
            }
            sequence = sequence.checked_add(1).ok_or(Error::Sequence)?;
            if edge.sequence() != sequence {
                return Err(Error::Sequence);
            }
            if edge.at_ns() < at_ns {
                return Err(Error::ClockReversed);
            }
            if edge.at_ns() > watermark.through_ns() {
                return Err(Error::BeyondWatermark);
            }
            if edge.alt_context() || edge.pitch().is_some_and(|pitch| pitch > 127) {
                return Err(Error::InvalidEvent);
            }
            at_ns = edge.at_ns();
            if let Some(pitch) = edge.note_attack() {
                attacks.push(Attack {
                    sequence,
                    at_ns,
                    pitch,
                    position: self.position(at_ns)?,
                });
            }
        }
        let frontier = self.position(watermark.through_ns())?;
        let advance_source_frame = match frontier {
            Position::BeforeSource(_) => None,
            Position::InSource(frame) => Some(frame),
            Position::AfterTerminal(_) => Some(self.terminal_source_frame),
        };
        let batch = Batch {
            attacks,
            watermark,
            frontier,
            advance_source_frame,
            musical_eof_elapsed: watermark.through_ns() >= self.musical_eof_ns,
            program_tail_elapsed: watermark.through_ns() >= self.program_tail_ns,
            // Future callbacks may equal an observed watermark. Equality
            // therefore cannot establish terminal input completeness.
            finish_time_ready: watermark.through_ns() > self.terminal_ns,
        };
        self.last_sequence = sequence;
        self.watermark_ns = watermark.through_ns();
        Ok(batch)
    }
}

#[cfg(test)]
pub(crate) mod tests;
