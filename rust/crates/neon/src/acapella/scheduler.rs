//! B07.2: absolute PCM-frame deadlines from the existing Majestic timing
//! plan. Vocal playback uses consumed output frames as its only source
//! clock. Standalone MIDI has a separate entry for its monotonic source.
//! Physical dispatch minima use acknowledged monotonic milliseconds.
//! A missed deadline fails closed instead of dumping overdue notes.

use super::{audio::Timeline, input::Edge, voice_key::PhysicalKey};
use pianino_assist::majestic::{KeyDeadline, Layout, PrepareError, Profile, Review, Timing};
use pianino_preview::RATE;
use std::sync::atomic::{AtomicBool, Ordering};

mod game;

fn check(stop: &AtomicBool) -> Result<(), &'static str> {
    if stop.load(Ordering::Acquire) {
        Err("Подготовка музыкальной партии отменена.")
    } else {
        Ok(())
    }
}

const SHIFT: u8 = 0x2a;
const LATE: &str = "Пропущен срок музыкального события; выступление остановлено.";
const INVALID: &str = "Некорректный план музыкальных клавиш.";
const MAX_DUE_EDGES: usize = 256;
const SEEK_BLOCK: usize = 64;

fn frames_ceil(us: u64) -> Result<u64, &'static str> {
    let scaled = u128::from(us) * u128::from(RATE);
    u64::try_from(scaled.div_ceil(1_000_000)).map_err(|_| INVALID)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimedEdge {
    pub frame: u64,
    pub code: u8,
    pub down: bool,
}

#[derive(Debug)]
pub struct KeyPlan {
    timeline: Timeline,
    timing: Timing,
    events: Vec<TimedEdge>,
    // State before each complete block of SEEK_BLOCK edges.
    // An exact seek decodes at most SEEK_BLOCK - 1 additional edges.
    seek_masks: Vec<u64>,
    // Existing P09 plans retain zero. Game Assist reserves a physical
    // modifier tail after the acknowledged last note release.
    modifier_tail_ms: u16,
}

/// An exact reviewed musical plan in source PCM frames, before placing
/// it on the independent vocal timeline. Never owns input or an output.
pub(super) struct UnplacedPlan {
    midi_frames: u64,
    timing: Timing,
    events: Vec<TimedEdge>,
    seek_masks: Vec<u64>,
}

impl UnplacedPlan {
    pub(super) fn place_vocal(
        self,
        vocal_frames: u64,
        offset_ms: i64,
        correction_ms: i64,
        stop: &AtomicBool,
    ) -> Result<KeyPlan, &'static str> {
        self.place_vocal_typed(vocal_frames, offset_ms, correction_ms, stop)
            .map_err(PrepareError::message)
    }

    pub(super) fn place_vocal_typed(
        self,
        vocal_frames: u64,
        offset_ms: i64,
        correction_ms: i64,
        stop: &AtomicBool,
    ) -> Result<KeyPlan, PrepareError> {
        let offset = offset_ms.checked_sub(correction_ms).ok_or(INVALID)?;
        self.place(|frames| Timeline::new(frames, vocal_frames, offset), stop)
    }

    fn place(
        mut self,
        timeline: impl FnOnce(u64) -> Result<Timeline, &'static str>,
        stop: &AtomicBool,
    ) -> Result<KeyPlan, PrepareError> {
        PrepareError::check_stop(stop)?;
        let timeline = timeline(self.midi_frames)?;
        for (index, e) in self.events.iter_mut().enumerate() {
            if index % 256 == 0 {
                PrepareError::check_stop(stop)?;
            }
            e.frame = e.frame.checked_add(timeline.midi_start()).ok_or(INVALID)?;
        }
        PrepareError::check_stop(stop)?;
        Ok(KeyPlan {
            timeline,
            timing: self.timing,
            events: self.events,
            seek_masks: self.seek_masks,
            modifier_tail_ms: 0,
        })
    }
}

impl KeyPlan {
    /// Offset is the artistic delay of the vocal. Positive correction delays
    /// the piano relative to consumed vocal frames; negative advances it.
    /// Correction must come from calibration, not a guessed device latency.
    /// Both are frozen for this session; the original files are untouched.
    pub fn prepare(
        review: &Review,
        layout: &Layout,
        vocal_frames: u64,
        offset_ms: i64,
        midi_correction_ms: i64,
    ) -> Result<Self, &'static str> {
        Self::prepare_cancellable(
            review,
            layout,
            vocal_frames,
            offset_ms,
            midi_correction_ms,
            &AtomicBool::new(false),
        )
    }

    pub fn prepare_cancellable(
        review: &Review,
        layout: &Layout,
        vocal_frames: u64,
        offset_ms: i64,
        midi_correction_ms: i64,
        stop: &AtomicBool,
    ) -> Result<Self, &'static str> {
        Self::prepare_unplaced(review, layout, stop)?.place_vocal(
            vocal_frames,
            offset_ms,
            midi_correction_ms,
            stop,
        )
    }

    pub fn prepare_typed(
        review: &Review,
        layout: &Layout,
        vocal_frames: u64,
        offset_ms: i64,
        midi_correction_ms: i64,
        stop: &AtomicBool,
    ) -> Result<Self, PrepareError> {
        Self::prepare_unplaced_typed(review, layout, stop)?.place_vocal_typed(
            vocal_frames,
            offset_ms,
            midi_correction_ms,
            stop,
        )
    }

    pub(super) fn prepare_unplaced(
        review: &Review,
        layout: &Layout,
        stop: &AtomicBool,
    ) -> Result<UnplacedPlan, &'static str> {
        Self::prepare_unplaced_typed(review, layout, stop).map_err(PrepareError::message)
    }

    pub(super) fn prepare_unplaced_typed(
        review: &Review,
        layout: &Layout,
        stop: &AtomicBool,
    ) -> Result<UnplacedPlan, PrepareError> {
        let deadlines = review.key_deadlines_typed(layout, stop)?;
        let duration = review
            .song
            .tempo_map
            .tick_to_frame(review.song.duration_ticks, RATE)
            .ok_or(INVALID)?;
        Self::unplaced(&deadlines, duration, review.report.after, stop)
    }

    pub fn prepare_midi_only(review: &Review, layout: &Layout) -> Result<Self, &'static str> {
        Self::prepare_midi_only_cancellable(review, layout, &AtomicBool::new(false))
    }

    pub fn prepare_midi_only_cancellable(
        review: &Review,
        layout: &Layout,
        stop: &AtomicBool,
    ) -> Result<Self, &'static str> {
        Self::prepare_midi_only_typed(review, layout, stop).map_err(PrepareError::message)
    }

    pub fn prepare_midi_only_typed(
        review: &Review,
        layout: &Layout,
        stop: &AtomicBool,
    ) -> Result<Self, PrepareError> {
        let deadlines = review.midi_only_deadlines_typed(layout, stop)?;
        let duration = review
            .song
            .tempo_map
            .tick_to_frame(review.song.duration_ticks, RATE)
            .ok_or(INVALID)?;
        Self::unplaced(&deadlines, duration, review.report.after, stop)?
            .place(Timeline::midi_only, stop)
    }

    #[cfg(test)]
    pub(super) fn from_deadlines(
        deadlines: &[KeyDeadline],
        midi_frames: u64,
        timing: Timing,
        vocal_frames: u64,
        offset_ms: i64,
        correction_ms: i64,
    ) -> Result<Self, &'static str> {
        let effective_offset = offset_ms.checked_sub(correction_ms).ok_or(INVALID)?;
        Self::from_deadlines_with_timeline(deadlines, midi_frames, timing, |frames| {
            Timeline::new(frames, vocal_frames, effective_offset)
        })
    }

    #[cfg(test)]
    pub(super) fn from_deadlines_with_timeline(
        deadlines: &[KeyDeadline],
        midi_frames: u64,
        timing: Timing,
        timeline: impl FnOnce(u64) -> Result<Timeline, &'static str>,
    ) -> Result<Self, &'static str> {
        let stop = AtomicBool::new(false);
        Self::unplaced(deadlines, midi_frames, timing, &stop)
            .and_then(|plan| plan.place(timeline, &stop))
            .map_err(PrepareError::message)
    }

    fn unplaced(
        deadlines: &[KeyDeadline],
        midi_frames: u64,
        timing: Timing,
        stop: &AtomicBool,
    ) -> Result<UnplacedPlan, PrepareError> {
        PrepareError::check_stop(stop)?;
        if deadlines.is_empty() || midi_frames == 0 || !timing.fits() {
            return Err(INVALID.into());
        }
        let mut events = Vec::new();
        events
            .try_reserve_exact(deadlines.len())
            .map_err(|_| INVALID)?;
        let mut seek_masks = Vec::new();
        seek_masks
            .try_reserve_exact(deadlines.len() / SEEK_BLOCK + 1)
            .map_err(|_| INVALID)?;
        seek_masks.push(0);
        let mut held_mask = 0u64;
        let mut last_us = 0;
        for (index, edge) in deadlines.iter().enumerate() {
            if index % 256 == 0 {
                PrepareError::check_stop(stop)?;
            }
            if edge.at_us < last_us || !matches!(edge.code, 2..=13 | 16..=27 | 30..=41 | 42..=53) {
                return Err(INVALID.into());
            }
            let bit = 1u64 << edge.code;
            if (held_mask & bit != 0) == edge.down
                || edge.code == SHIFT && held_mask & !(1u64 << SHIFT) != 0
            {
                return Err(INVALID.into());
            }
            // Modifier changes never overlap an existing note hold.
            if edge.down {
                held_mask |= bit;
            } else {
                held_mask &= !bit;
            }
            last_us = edge.at_us;
            events.push(TimedEdge {
                frame: frames_ceil(edge.at_us)?,
                code: edge.code,
                down: edge.down,
            });
            if events.len().is_multiple_of(SEEK_BLOCK) {
                seek_masks.push(held_mask);
            }
        }
        if held_mask != 0 {
            return Err(INVALID.into());
        }
        // Preserve a minimum one-frame tail after the last physical edge.
        let physical_end = events
            .last()
            .ok_or(INVALID)?
            .frame
            .checked_add(1)
            .ok_or(INVALID)?;
        PrepareError::check_stop(stop)?;
        Ok(UnplacedPlan {
            midi_frames: midi_frames.max(physical_end),
            timing,
            events,
            seek_masks,
        })
    }

    /// State immediately before the indexed event (or after the final
    /// event when index == len). The checked plan guarantees codes < 64.
    fn held_before(&self, index: usize) -> u64 {
        let block = index / SEEK_BLOCK;
        let mut held = self.seek_masks[block];
        for edge in &self.events[block * SEEK_BLOCK..index] {
            let bit = 1u64 << edge.code;
            if edge.down {
                held |= bit;
            } else {
                held &= !bit;
            }
        }
        held
    }

    pub fn timeline(&self) -> Timeline {
        self.timeline
    }

    pub fn events(&self) -> &[TimedEdge] {
        &self.events
    }

    pub fn driver(self, max_late_ms: u16) -> Result<Driver, &'static str> {
        if !(1..=90).contains(&max_late_ms) {
            return Err("Недопустимый порог опоздания.");
        }
        Ok(Driver {
            plan: self,
            next: 0,
            last_frame: 0,
            max_late: frames_ceil(u64::from(max_late_ms) * 1000)?,
            held: 0,
            down_at: [None; 64],
            up_at: [None; 64],
            logical_shift: false,
            restore_notes: 0,
            restore_frame: 0,
            shift_at: None,
            last_attack: None,
            last_music_up: None,
            paused: false,
            failed: false,
            delivered: 0,
            skipped: 0,
            restored: 0,
            max_due_lag_frames: 0,
            deadline_failed: false,
        })
    }
}

/// Observed scheduler counters, not a measurement of acoustic latency
/// or confirmation that the game accepted the keyboard events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimingStats {
    pub total: usize,
    pub processed: usize,
    pub delivered: usize,
    pub skipped: usize,
    pub restored: usize,
    pub max_due_lag_frames: u64,
    pub deadline_failed: bool,
}

/// The source of a scheduled edge, including the modifier/sustain restored
/// after an explicit resume. Cleanup and pause releases never pass here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DeliveryKind {
    Planned,
    Restore,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SourceClock {
    ConsumedAudio,
    MonotonicMidi,
}

pub struct Driver {
    plan: KeyPlan,
    next: usize,
    last_frame: u64,
    max_late: u64,
    held: u64,
    down_at: [Option<u64>; 64],
    up_at: [Option<u64>; 64],
    logical_shift: bool,
    restore_notes: u64,
    restore_frame: u64,
    shift_at: Option<u64>,
    last_attack: Option<(u64, u64)>,
    last_music_up: Option<u64>,
    paused: bool,
    failed: bool,
    delivered: usize,
    skipped: usize,
    restored: usize,
    max_due_lag_frames: u64,
    deadline_failed: bool,
}

/// Physical ACK times survive an adaptive phrase boundary. Source rests
/// do not erase delivery latency observed by the preceding driver.
pub(super) struct DispatchHistory {
    down_at: [Option<u64>; 64],
    up_at: [Option<u64>; 64],
    shift_at: Option<u64>,
    last_attack: Option<(u64, u64)>,
    last_music_up: Option<u64>,
    last_frame: u64,
}

fn elapsed(now: u64, since: Option<u64>, minimum: u16) -> bool {
    since.is_none_or(|at| now.checked_sub(at).is_some_and(|n| n >= u64::from(minimum)))
}

impl Driver {
    pub(super) fn dispatch_history(&self) -> Result<DispatchHistory, &'static str> {
        if !self.finished() {
            return Err(INVALID);
        }
        Ok(DispatchHistory {
            down_at: self.down_at,
            up_at: self.up_at,
            shift_at: self.shift_at,
            last_attack: self.last_attack,
            last_music_up: self.last_music_up,
            last_frame: self.last_frame,
        })
    }

    pub(super) fn inherit_dispatch_history(
        &mut self,
        history: DispatchHistory,
    ) -> Result<(), &'static str> {
        if self.next != 0 || self.held != 0 || self.failed || self.paused {
            return Err(INVALID);
        }
        self.down_at = history.down_at;
        self.up_at = history.up_at;
        self.shift_at = history.shift_at;
        self.last_attack = history.last_attack;
        self.last_music_up = history.last_music_up;
        self.last_frame = history.last_frame;
        Ok(())
    }

    pub fn duration(&self) -> u64 {
        self.plan.timeline.duration()
    }

    pub fn timeline(&self) -> Timeline {
        self.plan.timeline
    }

    pub fn stats(&self) -> TimingStats {
        TimingStats {
            total: self.plan.events.len(),
            processed: self.next,
            delivered: self.delivered,
            skipped: self.skipped,
            restored: self.restored,
            max_due_lag_frames: self.max_due_lag_frames,
            deadline_failed: self.deadline_failed,
        }
    }

    pub fn finished(&self) -> bool {
        !self.failed
            && self.next == self.plan.events.len()
            && self.restore_notes == 0
            && self.held == 0
    }

    /// Ledger has already released every musical hold. Forget only those
    /// actual holds, not the cursor or logical Shift of the plan. Previously
    /// emitted note attacks are never replayed on resume.
    pub fn pause(&mut self, now_ms: u64) {
        while self.held != 0 {
            let i = self.held.trailing_zeros() as usize;
            self.up_at[i] = Some(now_ms);
            if i == SHIFT as usize {
                self.shift_at = Some(now_ms);
            } else {
                self.last_music_up = Some(now_ms);
            }
            self.held &= self.held - 1;
        }
        self.restore_notes = 0;
        self.paused = true;
    }

    /// The ledger has confirmed that all musical keys are up. Reposition
    /// in logarithmic time without replaying earlier attacks. Sustained
    /// notes crossing the target are restored only after explicit resume,
    /// through the same physical timing and deadline checks as other edges.
    pub fn seek(&mut self, frame: u64) -> Result<(), &'static str> {
        if self.failed || !self.paused || self.held != 0 || frame > self.duration() {
            return Err("Перемотка MIDI требует подтверждённой паузы.");
        }
        let next = self
            .plan
            .events
            .partition_point(|event| event.frame < frame);
        let after_target = self
            .plan
            .events
            .partition_point(|event| event.frame <= frame);
        if after_target - next > MAX_DUE_EDGES {
            return Err("Слишком много музыкальных событий в позиции перемотки.");
        }
        let mask_before = self.plan.held_before(next);
        let changed_at_target = self.plan.events[next..after_target]
            .iter()
            .fold(0u64, |mask, event| mask | 1u64 << event.code);
        self.logical_shift = mask_before & (1u64 << SHIFT) != 0;
        // Do not restore a note whose release is exactly at the target,
        // or one whose original attack is still due at that same frame.
        self.restore_notes = mask_before & !changed_at_target & !(1u64 << SHIFT);
        self.restore_frame = frame;
        self.skipped += next.saturating_sub(self.next);
        self.next = next;
        self.last_frame = frame;
        // A previous pass through this frame is not the same physical
        // burst. Retain its actual time so key/burst minima remain intact.
        if let Some((_, at)) = self.last_attack {
            self.last_attack = Some((self.duration(), at));
        }
        Ok(())
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    fn ready(&self, e: TimedEdge, now: u64) -> bool {
        let i = e.code as usize;
        let t = self.plan.timing;
        if e.code == SHIFT {
            return self.held & !(1u64 << SHIFT) == 0
                && (self.plan.modifier_tail_ms == 0
                    || e.down
                    || elapsed(now, self.last_music_up, self.plan.modifier_tail_ms));
        }
        let held = self.held & (1u64 << e.code) != 0;
        if !e.down {
            return !held || elapsed(now, self.down_at[i], t.hold_ms);
        }
        let burst_ready = t.mode != Profile::Reliable
            || self.last_attack.is_none_or(|(frame, at)| {
                frame == e.frame || elapsed(now, Some(at), t.burst_gap_ms)
            });
        !held
            && elapsed(now, self.up_at[i], t.key_gap_ms)
            && elapsed(now, self.shift_at, t.modifier_lead_ms)
            && burst_ready
    }

    /// After a successful backend edge, sample time again. This accounts
    /// for real dispatch cost and never shortens the next key hold.
    fn deliver<E: From<String> + From<&'static str>>(
        &mut self,
        e: TimedEdge,
        clock: &impl Fn() -> u64,
        emit: &mut impl FnMut(PhysicalKey, Edge) -> Result<(), E>,
    ) -> Result<(), E> {
        let i = e.code as usize;
        emit(
            PhysicalKey(u16::from(e.code)),
            if e.down { Edge::Down } else { Edge::Up },
        )?;
        let at = clock();
        if e.down {
            self.held |= 1u64 << e.code;
            self.down_at[i] = Some(at);
        } else {
            self.held &= !(1u64 << e.code);
            self.up_at[i] = Some(at);
            if e.code != SHIFT {
                self.last_music_up = Some(at);
            }
        }
        if e.code == SHIFT {
            self.shift_at = Some(at);
        } else if e.down {
            self.last_attack = Some((e.frame, at));
        }
        Ok(())
    }

    // A consumed frame clock cannot advance past its final frame.
    // Waiting for another real-time hold or gap there would leave the
    // session indefinitely alive with unfinished musical input.
    fn wait_for_restore<E: From<String> + From<&'static str>>(
        &mut self,
        frame: u64,
    ) -> Result<(), E> {
        if frame >= self.duration() {
            self.deadline_failed = true;
            Err(LATE.into())
        } else {
            Ok(())
        }
    }

    fn observe_frame<E: From<String> + From<&'static str>>(
        &mut self,
        source: SourceClock,
        observe: &mut impl FnMut() -> Result<u64, E>,
    ) -> Result<u64, E> {
        if self.failed {
            return Err(INVALID.into());
        }
        let frame = observe()?;
        if frame < self.last_frame
            || source == SourceClock::ConsumedAudio && frame > self.duration()
        {
            return Err(INVALID.into());
        }
        if self.paused && frame != self.last_frame {
            return Err("Аудиошкала продолжила движение на паузе.".into());
        }
        self.last_frame = frame;
        Ok(frame)
    }

    fn check_due<E: From<String> + From<&'static str>>(
        &mut self,
        event: TimedEdge,
        frame: u64,
    ) -> Result<(), E> {
        let lag = frame.saturating_sub(event.frame);
        self.max_due_lag_frames = self.max_due_lag_frames.max(lag);
        // A final consumed frame never authorizes a new attack, even if
        // the outer audio owner has not polled its Finished state yet.
        if lag > self.max_late || event.down && frame >= self.duration() {
            self.deadline_failed = true;
            Err(LATE.into())
        } else {
            Ok(())
        }
    }

    fn advance_inner<E: From<String> + From<&'static str>>(
        &mut self,
        source: SourceClock,
        mut observe: impl FnMut() -> Result<u64, E>,
        clock: impl Fn() -> u64,
        mut emit: impl FnMut(PhysicalKey, Edge, DeliveryKind) -> Result<(), E>,
    ) -> Result<(), E> {
        let mut frame = self.observe_frame::<E>(source, &mut observe)?;
        if self.paused {
            return Ok(());
        }
        let mut count = 0;
        if self.restore_notes != 0 {
            if self.logical_shift && self.held & (1u64 << SHIFT) == 0 {
                let shift = TimedEdge {
                    frame: self.restore_frame,
                    code: SHIFT,
                    down: true,
                };
                self.check_due::<E>(shift, frame)?;
                if !self.ready(shift, clock()) {
                    return self.wait_for_restore::<E>(frame);
                }
                self.deliver::<E>(shift, &clock, &mut |key, edge| {
                    emit(key, edge, DeliveryKind::Restore)
                })?;
                self.restored += 1;
                count += 1;
            }
            while self.restore_notes != 0 {
                frame = self.observe_frame::<E>(source, &mut observe)?;
                let code = self.restore_notes.trailing_zeros() as u8;
                let edge = TimedEdge {
                    frame: self.restore_frame,
                    code,
                    down: true,
                };
                self.check_due::<E>(edge, frame)?;
                if !self.ready(edge, clock()) {
                    return self.wait_for_restore::<E>(frame);
                }
                self.deliver::<E>(edge, &clock, &mut |key, edge| {
                    emit(key, edge, DeliveryKind::Restore)
                })?;
                self.restore_notes &= !(1u64 << code);
                self.restored += 1;
                count += 1;
            }
        }
        while let Some(&e) = self.plan.events.get(self.next) {
            frame = self.observe_frame::<E>(source, &mut observe)?;
            if e.frame > frame {
                break;
            }
            self.check_due::<E>(e, frame)?;
            if count >= MAX_DUE_EDGES {
                self.deadline_failed = true;
                return Err(LATE.into());
            }
            // A release already performed by pause must not send a second
            // key-up. Recreate only a needed modifier, not an old note.
            if !e.down && self.held & (1u64 << e.code) == 0 {
                if e.code == SHIFT {
                    self.logical_shift = false;
                }
                self.skipped += 1;
                self.next += 1;
                count += 1;
                continue;
            }
            if e.down && e.code != SHIFT && self.logical_shift && self.held & (1u64 << SHIFT) == 0 {
                let restore = TimedEdge {
                    frame: e.frame,
                    code: SHIFT,
                    down: true,
                };
                if !self.ready(restore, clock()) {
                    break;
                }
                self.deliver::<E>(restore, &clock, &mut |key, edge| {
                    emit(key, edge, DeliveryKind::Restore)
                })?;
                self.restored += 1;
                count += 1;
                // A restored Shift consumes the same physical dispatch
                // budget as every other accepted edge in this poll.
                if count >= MAX_DUE_EDGES {
                    self.deadline_failed = true;
                    return Err(LATE.into());
                }
                // The modifier's positive ACK may arrive after the audio
                // has advanced. Never use its pre-send frame for the note.
                frame = self.observe_frame::<E>(source, &mut observe)?;
                self.check_due::<E>(e, frame)?;
            }
            if !self.ready(e, clock()) {
                break;
            }
            if e.code == SHIFT {
                self.logical_shift = e.down;
            }
            self.deliver::<E>(e, &clock, &mut |key, edge| {
                emit(key, edge, DeliveryKind::Planned)
            })?;
            self.delivered += 1;
            self.next += 1;
            count += 1;
        }
        // At drain no more consumed frames are available. Any unfinished
        // physical edge is an error rather than a stuck silent session.
        if source == SourceClock::ConsumedAudio && frame == self.duration() && !self.finished() {
            self.deadline_failed = true;
            return Err(LATE.into());
        }
        Ok(())
    }

    /// Advance a deterministic, fixed-source fixture. Live transports use
    /// `advance_clocked` so a slow acknowledgement cannot stale the cursor.
    pub fn advance(
        &mut self,
        frame: u64,
        clock: impl Fn() -> u64,
        emit: impl FnMut(PhysicalKey, Edge) -> Result<(), String>,
    ) -> Result<(), String> {
        self.advance_clocked(|| Ok(frame), clock, emit)
    }

    /// Live owners supply the actual source cursor, sampled again before
    /// every edge. Backend acknowledgement time is only a physical hold /
    /// gap clock; it must not stand in for a consumed audio position.
    pub fn advance_clocked(
        &mut self,
        observe: impl FnMut() -> Result<u64, String>,
        clock: impl Fn() -> u64,
        mut emit: impl FnMut(PhysicalKey, Edge) -> Result<(), String>,
    ) -> Result<(), String> {
        let result = self.advance_inner(
            SourceClock::ConsumedAudio,
            observe,
            clock,
            |key, edge, _| emit(key, edge),
        );
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    /// Preserve an explicit cancellation from an admitted game owner without
    /// converting a backend/clock fault into a normal transport Stop.
    pub fn advance_clocked_cancellable(
        &mut self,
        observe: impl FnMut() -> Result<u64, crate::acapella::operation::OperationError>,
        clock: impl Fn() -> u64,
        mut emit: impl FnMut(
            PhysicalKey,
            Edge,
        ) -> Result<(), crate::acapella::operation::OperationError>,
    ) -> Result<(), crate::acapella::operation::OperationError> {
        self.advance_clocked_delivery_cancellable(observe, clock, |key, edge, _| emit(key, edge))
    }

    pub(super) fn advance_clocked_delivery_cancellable(
        &mut self,
        observe: impl FnMut() -> Result<u64, crate::acapella::operation::OperationError>,
        clock: impl Fn() -> u64,
        emit: impl FnMut(
            PhysicalKey,
            Edge,
            DeliveryKind,
        ) -> Result<(), crate::acapella::operation::OperationError>,
    ) -> Result<(), crate::acapella::operation::OperationError> {
        let result = self.advance_inner(SourceClock::ConsumedAudio, observe, clock, emit);
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    /// The standalone MIDI source clock keeps advancing after its reviewed
    /// final frame. Only an already-owned release may wait there for its
    /// physical hold. check_due still sees the actual, unclamped source
    /// position and enforces the same event deadline; Down and Restore
    /// remain forbidden at or beyond the end. No audio clock uses this path.
    pub(super) fn advance_midi_clocked_delivery_cancellable(
        &mut self,
        observe: impl FnMut() -> Result<u64, crate::acapella::operation::OperationError>,
        clock: impl Fn() -> u64,
        emit: impl FnMut(
            PhysicalKey,
            Edge,
            DeliveryKind,
        ) -> Result<(), crate::acapella::operation::OperationError>,
    ) -> Result<(), crate::acapella::operation::OperationError> {
        if self.plan.timeline.vocal_frames() != 0 {
            self.failed = true;
            return Err(INVALID.into());
        }
        let result = self.advance_inner(SourceClock::MonotonicMidi, observe, clock, emit);
        if result.is_err() {
            self.failed = true;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn deadline(at_us: u64, code: u8, down: bool) -> KeyDeadline {
        KeyDeadline { at_us, code, down }
    }

    fn timing() -> Timing {
        Timing {
            hold_ms: 20,
            key_gap_ms: 8,
            modifier_lead_ms: 2,
            max_notes_per_burst: 128,
            burst_gap_ms: 2,
            ..Timing::default()
        }
    }

    fn plan(edges: &[KeyDeadline], offset: i64, correction: i64) -> KeyPlan {
        KeyPlan::from_deadlines(edges, 4410, timing(), 4410, offset, correction).unwrap()
    }

    // Include Shift transitions, simultaneous chord edges, long holds
    // across block boundaries and a final partial block.
    fn dense_seek_fixture(chords: usize) -> Vec<KeyDeadline> {
        let mut edges = Vec::new();
        for chord in 0..chords as u64 {
            let at = chord * 100_000;
            edges.push(deadline(at, SHIFT, true));
            for code in 30..=41 {
                edges.push(deadline(at + 2_000, code, true));
            }
            for code in 30..=41 {
                edges.push(deadline(at + 50_000, code, false));
            }
            edges.push(deadline(at + 50_000, SHIFT, false));
        }
        edges
    }

    #[test]
    fn unplaced_plan_preserves_every_offset_and_refuses_cancelled_placement() {
        let edges = dense_seek_fixture(123);
        let stop = AtomicBool::new(false);
        for (offset, correction) in [(-100, 0), (500, -10), (0, 20), (0, 0)] {
            let unplaced = KeyPlan::unplaced(&edges, 4410, timing(), &stop).unwrap();
            let source = unplaced.events.clone();
            let masks = unplaced.seek_masks.clone();
            let result = unplaced
                .place_vocal(4410, offset, correction, &stop)
                .unwrap();
            let oracle = plan(&edges, offset, correction);
            assert_eq!(result.timeline().duration(), oracle.timeline().duration());
            assert_eq!(result.events(), oracle.events());
            assert_eq!(result.seek_masks, masks);
            for (a, b) in source.iter().zip(result.events()) {
                assert_eq!(a.frame + result.timeline().midi_start(), b.frame);
                assert_eq!((a.code, a.down), (b.code, b.down));
            }
        }
        let unplaced = KeyPlan::unplaced(&edges, 4410, timing(), &stop).unwrap();
        stop.store(true, Ordering::Release);
        assert!(unplaced.place_vocal(4410, 0, 0, &stop).is_err());
    }

    #[test]
    fn typed_placement_keeps_timeline_fault_before_a_later_stop() {
        let stop = AtomicBool::new(false);
        let edges = dense_seek_fixture(1);
        let unplaced = KeyPlan::unplaced(&edges, 4410, timing(), &stop).unwrap();
        let result = unplaced.place(
            |_| {
                stop.store(true, Ordering::Release);
                Err("timeline fault")
            },
            &stop,
        );
        assert_eq!(result.unwrap_err(), PrepareError::Fault("timeline fault"));
        assert_eq!(
            crate::acapella::operation::OperationError::from(PrepareError::Fault("timeline fault")),
            crate::acapella::operation::OperationError::Fault("timeline fault".into())
        );
    }

    #[test]
    fn typed_placement_cancels_after_a_successful_timeline_without_returning_a_plan() {
        let stop = AtomicBool::new(false);
        let edges = dense_seek_fixture(1);
        let unplaced = KeyPlan::unplaced(&edges, 4410, timing(), &stop).unwrap();
        let result = unplaced.place(
            |frames| {
                stop.store(true, Ordering::Release);
                Timeline::midi_only(frames)
            },
            &stop,
        );
        assert_eq!(result.unwrap_err(), PrepareError::Cancelled);
        assert_eq!(
            crate::acapella::operation::OperationError::from(PrepareError::Cancelled),
            crate::acapella::operation::OperationError::Cancelled
        );
        stop.store(false, Ordering::Release);
        let unplaced = KeyPlan::unplaced(&edges, 4410, timing(), &stop).unwrap();
        stop.store(true, Ordering::Release);
        assert_eq!(
            unplaced.place_vocal(4410, 0, 0, &stop).unwrap_err(),
            PrepareError::Cancelled.message()
        );
    }

    #[test]
    fn typed_placement_preserves_invalid_offset_before_stop_admission() {
        let stop = AtomicBool::new(false);
        let unplaced = KeyPlan::unplaced(&dense_seek_fixture(1), 4410, timing(), &stop).unwrap();
        stop.store(true, Ordering::Release);
        assert_eq!(
            unplaced
                .place_vocal_typed(4410, i64::MIN, 1, &stop)
                .unwrap_err(),
            PrepareError::Fault(INVALID)
        );
    }

    #[test]
    fn sparse_seek_masks_match_every_prefix_of_dense_plan() {
        let edges = dense_seek_fixture(4001);
        let a = plan(&edges, -100, 0);
        let mut held = [false; 64];
        for index in 0..=edges.len() {
            let expected = held
                .iter()
                .enumerate()
                .fold(0u64, |mask, (i, &v)| mask | (u64::from(v) << i));
            assert_eq!(a.held_before(index), expected, "prefix {index}");
            if let Some(edge) = edges.get(index) {
                held[edge.code as usize] = edge.down;
            }
        }
        assert_eq!(a.held_before(edges.len()), 0);
        assert_eq!(a.seek_masks.len(), edges.len() / SEEK_BLOCK + 1);
        assert!(a.seek_masks.len() * 60 < edges.len());
        // Exact full-block boundary also needs the final empty checkpoint.
        let exact = dense_seek_fixture(SEEK_BLOCK);
        let b = plan(&exact, 0, 0);
        assert_eq!(b.held_before(exact.len()), 0);
        assert_eq!(b.seek_masks.len(), exact.len() / SEEK_BLOCK + 1);
    }

    #[test]
    fn sparse_seek_index_does_not_admit_invalid_codes_or_transitions() {
        for edges in [
            vec![deadline(0, 64, true), deadline(20_000, 64, false)],
            vec![deadline(0, 30, false)],
            vec![deadline(0, 30, true)],
            vec![
                deadline(0, 30, true),
                deadline(1, SHIFT, true),
                deadline(2, 30, false),
                deadline(3, SHIFT, false),
            ],
            vec![deadline(10, 30, true), deadline(9, 30, false)],
        ] {
            assert!(KeyPlan::from_deadlines(&edges, 4410, timing(), 4410, 0, 0).is_err());
        }
    }

    #[test]
    fn midi_only_deadlines_keep_absolute_notes_without_vocal_frames() {
        let edges = [deadline(100_000, 30, true), deadline(150_000, 30, false)];
        let a = KeyPlan::from_deadlines_with_timeline(
            &edges,
            RATE as u64,
            timing(),
            Timeline::midi_only,
        )
        .unwrap();
        assert_eq!(a.timeline().vocal_frames(), 0);
        assert_eq!(a.timeline().duration(), RATE as u64);
        assert_eq!(a.timeline().midi_start(), 0);
        assert_eq!(a.timeline().vocal_position(0), None);
        assert_eq!(a.events()[0].frame, 4410);
        assert_eq!(a.events()[1].frame, 6615);
        let old = KeyPlan::from_deadlines(&edges, RATE as u64, timing(), 0, 0, 0);
        assert!(old.is_err()); // vocal path still requires a real clip
    }

    #[test]
    fn seek_restores_only_sustains_after_resume_with_modifier_lead() {
        let mut driver = plan(
            &[
                deadline(0, SHIFT, true),
                deadline(2_000, 0x1e, true),
                deadline(100_000, 0x1e, false),
                deadline(100_000, SHIFT, false),
                deadline(110_000, 0x20, true),
                deadline(130_000, 0x20, false),
            ],
            0,
            0,
        )
        .driver(20)
        .unwrap();
        let mut sent = Vec::new();
        driver
            .advance(
                0,
                || 100,
                |key, edge| {
                    sent.push((key, edge));
                    Ok(())
                },
            )
            .unwrap();
        driver
            .advance(
                89,
                || 102,
                |key, edge| {
                    sent.push((key, edge));
                    Ok(())
                },
            )
            .unwrap();
        driver.pause(110);
        driver.seek(2205).unwrap();
        let before = sent.len();
        driver
            .advance(
                2205,
                || 120,
                |key, edge| {
                    sent.push((key, edge));
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(sent.len(), before);
        driver.resume();
        driver
            .advance(
                2205,
                || 120,
                |key, edge| {
                    sent.push((key, edge));
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(
            &sent[before..],
            [(PhysicalKey(u16::from(SHIFT)), Edge::Down)]
        );
        driver
            .advance(
                2294,
                || 122,
                |key, edge| {
                    sent.push((key, edge));
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(sent.last(), Some(&(PhysicalKey(0x1e), Edge::Down)));
        assert_eq!(driver.stats().restored, 2);
        driver
            .advance(
                4410,
                || 200,
                |key, edge| {
                    sent.push((key, edge));
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(
            &sent[sent.len() - 2..],
            [
                (PhysicalKey(0x1e), Edge::Up),
                (PhysicalKey(u16::from(SHIFT)), Edge::Up)
            ]
        );
        driver
            .advance(
                4851,
                || 210,
                |key, edge| {
                    sent.push((key, edge));
                    Ok(())
                },
            )
            .unwrap();
        driver
            .advance(
                5733,
                || 230,
                |key, edge| {
                    sent.push((key, edge));
                    Ok(())
                },
            )
            .unwrap();
        assert!(driver.finished());
        driver.pause(231);
        driver.seek(driver.duration()).unwrap();
        assert!(driver.finished());
        driver.seek(0).unwrap();
        assert!(!driver.finished());
    }

    #[test]
    fn seek_boundary_does_not_restore_an_expired_note_or_duplicate_a_new_attack() {
        let mut driver = plan(
            &[
                deadline(0, 0x1e, true),
                deadline(20_000, 0x1e, false),
                deadline(20_000, 0x1e, true),
                deadline(40_000, 0x1e, false),
            ],
            0,
            0,
        )
        .driver(20)
        .unwrap();
        assert!(driver.seek(882).is_err());
        driver.pause(100);
        driver.seek(882).unwrap();
        driver.resume();
        let mut sent = Vec::new();
        driver
            .advance(
                882,
                || 110,
                |key, edge| {
                    sent.push((key, edge));
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(sent, [(PhysicalKey(0x1e), Edge::Down)]);
        assert_eq!(driver.stats().restored, 0);
        driver
            .advance(
                1764,
                || 130,
                |key, edge| {
                    sent.push((key, edge));
                    Ok(())
                },
            )
            .unwrap();
        assert!(driver.finished());
        driver.pause(140);
        driver.seek(1765).unwrap();
        driver.resume();
        let count = sent.len();
        driver
            .advance(
                1765,
                || 200,
                |key, edge| {
                    sent.push((key, edge));
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(sent.len(), count);
    }

    #[test]
    fn seek_preserves_real_key_gaps_and_late_restore_is_terminal() {
        let mut driver = plan(
            &[deadline(0, 0x1e, true), deadline(20_000, 0x1e, false)],
            0,
            0,
        )
        .driver(20)
        .unwrap();
        let mut sent = Vec::new();
        driver
            .advance(
                0,
                || 100,
                |key, edge| {
                    sent.push((key, edge));
                    Ok(())
                },
            )
            .unwrap();
        driver.pause(105);
        driver.seek(0).unwrap();
        driver.resume();
        driver
            .advance(
                0,
                || 106,
                |key, edge| {
                    sent.push((key, edge));
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(sent.len(), 1);
        driver
            .advance(
                0,
                || 113,
                |key, edge| {
                    sent.push((key, edge));
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(sent.len(), 2);
        driver
            .advance(
                882,
                || 114,
                |key, edge| {
                    sent.push((key, edge));
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(sent.len(), 2);
        driver
            .advance(
                882,
                || 133,
                |key, edge| {
                    sent.push((key, edge));
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(sent.last(), Some(&(PhysicalKey(0x1e), Edge::Up)));
        driver.pause(134);
        driver.seek(441).unwrap();
        driver.resume();
        assert!(
            driver
                .advance(
                    1324,
                    || 200,
                    |_, _| panic!("late restore must not send input")
                )
                .is_err()
        );
        assert!(driver.stats().deadline_failed);
        driver.pause(201);
        assert!(driver.seek(0).is_err());
    }

    #[test]
    fn restored_modifier_counts_against_the_absolute_poll_edge_budget() {
        let mut edges = vec![deadline(0, SHIFT, true)];
        for _ in 0..MAX_DUE_EDGES / 2 {
            edges.push(deadline(10_000, 30, true));
            edges.push(deadline(10_000, 30, false));
        }
        edges.push(deadline(20_000, SHIFT, false));
        let mut driver = plan(&edges, 0, 0).driver(90).unwrap();
        driver.pause(0);
        driver.seek(441).unwrap();
        driver.resume();
        let clock = Cell::new(0);
        let mut sent = Vec::new();
        assert!(
            driver
                .advance(
                    441,
                    || {
                        let now = clock.get() + 30;
                        clock.set(now);
                        now
                    },
                    |key, edge| {
                        sent.push((key, edge));
                        Ok(())
                    },
                )
                .is_err()
        );
        assert_eq!(sent.len(), MAX_DUE_EDGES);
        assert_eq!(sent[0], (PhysicalKey(u16::from(SHIFT)), Edge::Down));
        assert_eq!(driver.stats().restored, 1);
        assert!(driver.stats().deadline_failed);
    }

    #[test]
    fn blocked_sustain_at_final_audio_frame_is_terminal_not_a_stuck_session() {
        let edges = [deadline(0, 30, true), deadline(20_000, 30, false)];
        let mut driver = KeyPlan::from_deadlines(&edges, 883, timing(), 883, 0, 0)
            .unwrap()
            .driver(20)
            .unwrap();
        driver.advance(0, || 100, |_, _| Ok(())).unwrap();
        driver.pause(105);
        driver.seek(800).unwrap();
        driver.resume();
        assert!(
            driver
                .advance(883, || 106, |_, _| panic!("blocked key gap"))
                .is_err()
        );
        assert!(driver.stats().deadline_failed);
        assert!(!driver.finished());
    }

    #[test]
    fn thirty_minute_exact_clock_emits_all_edges_and_drains_both_track_tails() {
        let mut edges = dense_seek_fixture(1800);
        for edge in &mut edges {
            edge.at_us *= 10;
        }
        let midi = 30 * 60 * u64::from(RATE);
        let vocal = midi + 3 * u64::from(RATE);
        for offset in [-5000, 5000] {
            let prepared =
                KeyPlan::from_deadlines(&edges, midi, timing(), vocal, offset, 0).unwrap();
            let timeline = prepared.timeline();
            let expected = prepared.events().to_vec();
            let mut driver = prepared.driver(20).unwrap();
            let mut observed = Vec::new();
            let mut frame = 0;
            for event in &expected {
                if event.frame < frame {
                    panic!("nonmonotonic exact plan");
                }
                frame = event.frame;
                driver
                    .advance(
                        frame,
                        || frame * 1000 / u64::from(RATE),
                        |key, edge| {
                            observed.push((key, edge));
                            Ok(())
                        },
                    )
                    .unwrap();
            }
            driver
                .advance(
                    timeline.duration(),
                    || 1_900_000,
                    |_, _| panic!("unexpected input after drain"),
                )
                .unwrap();
            assert_eq!(observed.len(), expected.len());
            for ((key, edge), expected) in observed.into_iter().zip(&expected) {
                assert_eq!(key, PhysicalKey(u16::from(expected.code)));
                assert_eq!(edge, if expected.down { Edge::Down } else { Edge::Up });
            }
            assert_eq!(driver.stats().delivered, expected.len());
            assert_eq!(driver.stats().max_due_lag_frames, 0);
            assert!(driver.finished());
        }
    }

    #[test]
    fn signed_offset_and_calibration_extend_timeline_without_cutting_tracks() {
        let edges = [deadline(0, 0x1e, true), deadline(20_000, 0x1e, false)];
        let p = plan(&edges, -1000, 100);
        assert_eq!(p.timeline().midi_start(), 48_510);
        assert_eq!(p.events()[0].frame, 48_510);
        assert_eq!(p.events()[1].frame, 49_392);
        assert_eq!(p.timeline().vocal_position(0), Some(0));
        let p = plan(&edges, 1000, 100);
        assert_eq!(p.events()[0].frame, 0);
        assert_eq!(p.timeline().vocal_position(39_690), Some(0));
    }

    #[test]
    fn minimum_real_hold_is_preserved_even_when_audio_cursor_jumps() {
        let p = plan(
            &[deadline(0, 0x1e, true), deadline(20_000, 0x1e, false)],
            0,
            0,
        );
        let mut d = p.driver(20).unwrap();
        let clock = Cell::new(100);
        let mut sent = Vec::new();
        d.advance(
            0,
            || clock.get(),
            |k, e| {
                sent.push((k, e));
                Ok(())
            },
        )
        .unwrap();
        clock.set(119);
        d.advance(
            882,
            || clock.get(),
            |k, e| {
                sent.push((k, e));
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(sent.len(), 1);
        clock.set(120);
        d.advance(
            900,
            || clock.get(),
            |k, e| {
                sent.push((k, e));
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(
            sent,
            [
                (PhysicalKey(0x1e), Edge::Down),
                (PhysicalKey(0x1e), Edge::Up)
            ]
        );
        assert!(d.finished());
    }

    #[test]
    fn stats_count_only_accepted_plan_edges_and_keep_rejected_lag() {
        let edges = [deadline(0, 0x1e, true), deadline(20_000, 0x1e, false)];
        let mut d = plan(&edges, 0, 0).driver(20).unwrap();
        d.advance(10, || 100, |_, _| Ok(())).unwrap();
        assert_eq!(d.stats().delivered, 1);
        assert_eq!(d.stats().max_due_lag_frames, 10);
        assert!(d.advance(1765, || 140, |_, _| panic!("late edge")).is_err());
        assert_eq!(
            d.stats(),
            TimingStats {
                total: 2,
                processed: 1,
                delivered: 1,
                skipped: 0,
                restored: 0,
                max_due_lag_frames: 883,
                deadline_failed: true,
            }
        );
        let mut d = plan(&edges, 0, 0).driver(20).unwrap();
        assert!(d.advance(7, || 100, |_, _| Err("fixture".into())).is_err());
        assert_eq!(d.stats().delivered, 0);
        assert_eq!(d.stats().processed, 0);
        assert_eq!(d.stats().max_due_lag_frames, 7);
        assert!(!d.stats().deadline_failed);
    }

    #[test]
    fn late_poll_and_backend_failure_are_terminal_without_catch_up() {
        let edges = [deadline(0, 0x1e, true), deadline(20_000, 0x1e, false)];
        let mut d = plan(&edges, 0, 0).driver(20).unwrap();
        assert!(d.advance(883, || 100, |_, _| panic!("late edge")).is_err());
        assert!(
            d.advance(884, || 101, |_, _| panic!("failed driver"))
                .is_err()
        );
        let mut d = plan(&edges, 0, 0).driver(20).unwrap();
        assert!(
            d.advance(0, || 100, |_, _| Err("device refused".into()))
                .is_err()
        );
        assert!(!d.finished());
    }

    #[test]
    fn pause_skips_old_releases_and_restores_only_shift_for_next_note() {
        let edges = [
            deadline(0, SHIFT, true),
            deadline(2_000, 0x1e, true),
            deadline(22_000, 0x1e, false),
            deadline(30_000, 0x1f, true),
            deadline(50_000, 0x1f, false),
            deadline(50_000, SHIFT, false),
        ];
        let mut d = plan(&edges, 0, 0).driver(20).unwrap();
        let clock = Cell::new(100);
        let mut sent = Vec::new();
        let mut send = |k, e| {
            sent.push((k, e));
            Ok(())
        };
        d.advance(0, || clock.get(), &mut send).unwrap();
        clock.set(102);
        d.advance(89, || clock.get(), &mut send).unwrap();
        d.pause(103);
        d.resume();
        clock.set(1000);
        d.advance(1323, || clock.get(), &mut send).unwrap();
        clock.set(1002);
        d.advance(1324, || clock.get(), &mut send).unwrap();
        clock.set(1022);
        d.advance(2205, || clock.get(), &mut send).unwrap();
        assert!(d.finished());
        assert_eq!(d.stats().processed, 6);
        assert_eq!(d.stats().delivered, 5);
        assert_eq!(d.stats().skipped, 1);
        assert_eq!(d.stats().restored, 1);
        assert!(!d.stats().deadline_failed);
        assert_eq!(
            sent,
            [
                (PhysicalKey(SHIFT as u16), Edge::Down),
                (PhysicalKey(0x1e), Edge::Down),
                (PhysicalKey(SHIFT as u16), Edge::Down),
                (PhysicalKey(0x1f), Edge::Down),
                (PhysicalKey(0x1f), Edge::Up),
                (PhysicalKey(SHIFT as u16), Edge::Up),
            ]
        );
    }

    #[test]
    fn restored_shift_ack_rechecks_the_source_before_its_sustained_note() {
        let edges = [
            deadline(0, SHIFT, true),
            deadline(2_000, 0x1e, true),
            deadline(80_000, 0x1e, false),
            deadline(80_000, SHIFT, false),
        ];
        let mut d = plan(&edges, 0, 0).driver(20).unwrap();
        d.pause(100);
        d.seek(441).unwrap();
        d.resume();
        let frame = Cell::new(441);
        let clock = Cell::new(200);
        let mut sent = Vec::new();
        assert!(
            d.advance_clocked(
                || Ok(frame.get()),
                || clock.get(),
                |key, edge| {
                    sent.push((key, edge));
                    frame.set(1764);
                    clock.set(230);
                    Ok(())
                },
            )
            .is_err()
        );
        assert_eq!(sent, [(PhysicalKey(u16::from(SHIFT)), Edge::Down)]);
        assert_eq!(d.stats().restored, 1);
        assert_eq!(d.stats().max_due_lag_frames, 1323);
        assert!(d.stats().deadline_failed);
        assert!(
            d.advance_clocked(
                || panic!("a failed driver must not observe another cursor"),
                || panic!("a failed driver must not observe another ACK clock"),
                |_, _| panic!("a failed driver must not restore a note"),
            )
            .is_err()
        );
    }

    #[test]
    fn implicit_shift_restore_ack_rechecks_the_next_unplayed_note() {
        let edges = [
            deadline(0, SHIFT, true),
            deadline(2_000, 0x1e, true),
            deadline(22_000, 0x1e, false),
            deadline(30_000, 0x1f, true),
            deadline(50_000, 0x1f, false),
            deadline(50_000, SHIFT, false),
        ];
        let mut d = plan(&edges, 0, 0).driver(20).unwrap();
        d.advance(0, || 100, |_, _| Ok(())).unwrap();
        d.advance(89, || 102, |_, _| Ok(())).unwrap();
        d.pause(103);
        d.resume();
        let frame = Cell::new(1323);
        let clock = Cell::new(1000);
        let mut sent = Vec::new();
        assert!(
            d.advance_clocked(
                || Ok(frame.get()),
                || clock.get(),
                |key, edge| {
                    sent.push((key, edge));
                    frame.set(2646);
                    clock.set(1030);
                    Ok(())
                },
            )
            .is_err()
        );
        assert_eq!(sent, [(PhysicalKey(u16::from(SHIFT)), Edge::Down)]);
        assert_eq!(d.stats().restored, 1);
        assert_eq!(d.stats().skipped, 1);
        assert_eq!(d.stats().max_due_lag_frames, 1323);
        assert!(d.stats().deadline_failed);
    }

    #[test]
    fn final_source_frame_forbids_attack_even_inside_the_lateness_allowance() {
        let edges = [deadline(0, 0x1e, true), deadline(20_000, 0x1e, false)];
        let mut d = KeyPlan::from_deadlines(&edges, 882, timing(), 882, 0, 0)
            .unwrap()
            .driver(90)
            .unwrap();
        assert_eq!(d.duration(), 883);
        assert!(
            d.advance(d.duration(), || 100, |_, _| panic!("attack after drain"))
                .is_err()
        );
        assert_eq!(d.stats().delivered, 0);
        assert!(d.stats().deadline_failed);
    }

    #[test]
    fn invalid_schedule_or_clock_regression_is_rejected() {
        let bad = [deadline(0, 0x1e, true), deadline(20_000, 0x1f, false)];
        assert!(KeyPlan::from_deadlines(&bad, 100, timing(), 100, 0, 0).is_err());
        let edges = [deadline(0, 0x1e, true), deadline(20_000, 0x1e, false)];
        let mut d = plan(&edges, 0, 0).driver(20).unwrap();
        d.advance(1, || 100, |_, _| Ok(())).unwrap();
        assert!(d.advance(0, || 101, |_, _| Ok(())).is_err());
    }
}
