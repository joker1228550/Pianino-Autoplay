//! B07.2: absolute PCM-frame deadlines from the existing Majestic timing
//! plan. The vocal output is the master clock; no second running timer.
//! Physical dispatch minima use acknowledged monotonic milliseconds.
//! A missed deadline fails closed instead of dumping overdue notes.

use super::{audio::Timeline, input::Edge, voice_key::PhysicalKey};
use pianino_assist::majestic::{KeyDeadline, Layout, Profile, Review, Timing};
use pianino_preview::RATE;

const SHIFT: u8 = 0x2a;
const LATE: &str = "Пропущен срок музыкального события; выступление остановлено.";
const INVALID: &str = "Некорректный план музыкальных клавиш.";
const MAX_DUE_EDGES: usize = 256;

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
    held_after: Vec<u64>,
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
        let deadlines = review.key_deadlines(layout)?;
        let duration = review
            .song
            .tempo_map
            .tick_to_frame(review.song.duration_ticks, RATE)
            .ok_or(INVALID)?;
        Self::from_deadlines(
            &deadlines,
            duration,
            review.report.after,
            vocal_frames,
            offset_ms,
            midi_correction_ms,
        )
    }

    pub fn prepare_midi_only(review: &Review, layout: &Layout) -> Result<Self, &'static str> {
        let deadlines = review.midi_only_deadlines(layout)?;
        let duration = review
            .song
            .tempo_map
            .tick_to_frame(review.song.duration_ticks, RATE)
            .ok_or(INVALID)?;
        Self::from_deadlines_with_timeline(
            &deadlines,
            duration,
            review.report.after,
            Timeline::midi_only,
        )
    }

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

    pub(super) fn from_deadlines_with_timeline(
        deadlines: &[KeyDeadline],
        midi_frames: u64,
        timing: Timing,
        timeline: impl FnOnce(u64) -> Result<Timeline, &'static str>,
    ) -> Result<Self, &'static str> {
        if deadlines.is_empty() || midi_frames == 0 || !timing.fits() {
            return Err(INVALID);
        }
        let mut events = Vec::new();
        events
            .try_reserve_exact(deadlines.len())
            .map_err(|_| INVALID)?;
        let mut held_after = Vec::new();
        held_after
            .try_reserve_exact(deadlines.len())
            .map_err(|_| INVALID)?;
        let mut held = [false; 128];
        let mut held_mask = 0u64;
        let mut last_us = 0;
        for edge in deadlines {
            if edge.at_us < last_us
                || !matches!(edge.code, 2..=13 | 16..=27 | 30..=41 | 42..=53)
                || held[edge.code as usize] == edge.down
            {
                return Err(INVALID);
            }
            // Modifier changes never overlap an existing note hold.
            if edge.code == SHIFT
                && held
                    .iter()
                    .enumerate()
                    .any(|(i, &v)| i != SHIFT as usize && v)
            {
                return Err(INVALID);
            }
            held[edge.code as usize] = edge.down;
            if edge.down {
                held_mask |= 1u64 << edge.code;
            } else {
                held_mask &= !(1u64 << edge.code);
            }
            last_us = edge.at_us;
            events.push(TimedEdge {
                frame: frames_ceil(edge.at_us)?,
                code: edge.code,
                down: edge.down,
            });
            held_after.push(held_mask);
        }
        if held.iter().any(|&v| v) {
            return Err(INVALID);
        }
        // Preserve a minimum one-frame tail after the last physical edge.
        let physical_end = events
            .last()
            .ok_or(INVALID)?
            .frame
            .checked_add(1)
            .ok_or(INVALID)?;
        let timeline = timeline(midi_frames.max(physical_end))?;
        for e in &mut events {
            e.frame = e.frame.checked_add(timeline.midi_start()).ok_or(INVALID)?;
        }
        Ok(Self {
            timeline,
            timing,
            events,
            held_after,
        })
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
            held: [false; 128],
            down_at: [None; 128],
            up_at: [None; 128],
            logical_shift: false,
            restore_notes: 0,
            restore_frame: 0,
            shift_at: None,
            last_attack: None,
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

pub struct Driver {
    plan: KeyPlan,
    next: usize,
    last_frame: u64,
    max_late: u64,
    held: [bool; 128],
    down_at: [Option<u64>; 128],
    up_at: [Option<u64>; 128],
    logical_shift: bool,
    restore_notes: u64,
    restore_frame: u64,
    shift_at: Option<u64>,
    last_attack: Option<(u64, u64)>,
    paused: bool,
    failed: bool,
    delivered: usize,
    skipped: usize,
    restored: usize,
    max_due_lag_frames: u64,
    deadline_failed: bool,
}

fn elapsed(now: u64, since: Option<u64>, minimum: u16) -> bool {
    since.is_none_or(|at| now.checked_sub(at).is_some_and(|n| n >= u64::from(minimum)))
}

impl Driver {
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
            && !self.held.iter().any(|&v| v)
    }

    /// Ledger has already released every musical hold. Forget only those
    /// actual holds, not the cursor or logical Shift of the plan. Previously
    /// emitted note attacks are never replayed on resume.
    pub fn pause(&mut self, now_ms: u64) {
        for (i, held) in self.held.iter_mut().enumerate() {
            if *held {
                self.up_at[i] = Some(now_ms);
                if i == SHIFT as usize {
                    self.shift_at = Some(now_ms);
                }
                *held = false;
            }
        }
        self.restore_notes = 0;
        self.paused = true;
    }

    /// The ledger has confirmed that all musical keys are up. Reposition
    /// in logarithmic time without replaying earlier attacks. Sustained
    /// notes crossing the target are restored only after explicit resume,
    /// through the same physical timing and deadline checks as other edges.
    pub fn seek(&mut self, frame: u64) -> Result<(), &'static str> {
        if self.failed
            || !self.paused
            || self.held.iter().any(|&held| held)
            || frame > self.duration()
        {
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
        let mask_before = next
            .checked_sub(1)
            .map_or(0, |index| self.plan.held_after[index]);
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
            return !self
                .held
                .iter()
                .enumerate()
                .any(|(i, &v)| i != SHIFT as usize && v);
        }
        if !e.down {
            return !self.held[i] || elapsed(now, self.down_at[i], t.hold_ms);
        }
        let burst_ready = t.mode != Profile::Reliable
            || self.last_attack.is_none_or(|(frame, at)| {
                frame == e.frame || elapsed(now, Some(at), t.burst_gap_ms)
            });
        !self.held[i]
            && elapsed(now, self.up_at[i], t.key_gap_ms)
            && elapsed(now, self.shift_at, t.modifier_lead_ms)
            && burst_ready
    }

    /// After a successful backend edge, sample time again. This accounts
    /// for real dispatch cost and never shortens the next key hold.
    fn deliver(
        &mut self,
        e: TimedEdge,
        clock: &impl Fn() -> u64,
        emit: &mut impl FnMut(PhysicalKey, Edge) -> Result<(), String>,
    ) -> Result<(), String> {
        let i = e.code as usize;
        emit(
            PhysicalKey(u16::from(e.code)),
            if e.down { Edge::Down } else { Edge::Up },
        )?;
        let at = clock();
        self.held[i] = e.down;
        if e.down {
            self.down_at[i] = Some(at);
        } else {
            self.up_at[i] = Some(at);
        }
        if e.code == SHIFT {
            self.shift_at = Some(at);
        } else if e.down {
            self.last_attack = Some((e.frame, at));
        }
        Ok(())
    }

    fn advance_inner(
        &mut self,
        frame: u64,
        clock: impl Fn() -> u64,
        mut emit: impl FnMut(PhysicalKey, Edge) -> Result<(), String>,
    ) -> Result<(), String> {
        if self.failed || frame < self.last_frame || frame > self.duration() {
            return Err(INVALID.into());
        }
        if self.paused {
            return if frame == self.last_frame {
                Ok(())
            } else {
                Err("Аудиошкала продолжила движение на паузе.".into())
            };
        }
        self.last_frame = frame;
        let mut count = 0;
        if self.restore_notes != 0 {
            let lag = frame - self.restore_frame;
            self.max_due_lag_frames = self.max_due_lag_frames.max(lag);
            if lag > self.max_late {
                self.deadline_failed = true;
                return Err(LATE.into());
            }
            if self.logical_shift && !self.held[SHIFT as usize] {
                let shift = TimedEdge {
                    frame: self.restore_frame,
                    code: SHIFT,
                    down: true,
                };
                if !self.ready(shift, clock()) {
                    return Ok(());
                }
                self.deliver(shift, &clock, &mut emit)?;
                self.restored += 1;
                count += 1;
            }
            while self.restore_notes != 0 {
                let code = self.restore_notes.trailing_zeros() as u8;
                let edge = TimedEdge {
                    frame: self.restore_frame,
                    code,
                    down: true,
                };
                if !self.ready(edge, clock()) {
                    return Ok(());
                }
                self.deliver(edge, &clock, &mut emit)?;
                self.restore_notes &= !(1u64 << code);
                self.restored += 1;
                count += 1;
            }
        }
        while let Some(&e) = self.plan.events.get(self.next) {
            if e.frame > frame {
                break;
            }
            let lag = frame - e.frame;
            self.max_due_lag_frames = self.max_due_lag_frames.max(lag);
            if lag > self.max_late || count >= MAX_DUE_EDGES {
                self.deadline_failed = true;
                return Err(LATE.into());
            }
            let i = e.code as usize;
            // A release already performed by pause must not send a second
            // key-up. Recreate only a needed modifier, not an old note.
            if !e.down && !self.held[i] {
                if e.code == SHIFT {
                    self.logical_shift = false;
                }
                self.skipped += 1;
                self.next += 1;
                count += 1;
                continue;
            }
            if e.down && e.code != SHIFT && self.logical_shift && !self.held[SHIFT as usize] {
                let restore = TimedEdge {
                    frame: e.frame,
                    code: SHIFT,
                    down: true,
                };
                if !self.ready(restore, clock()) {
                    break;
                }
                self.deliver(restore, &clock, &mut emit)?;
                self.restored += 1;
            }
            if !self.ready(e, clock()) {
                break;
            }
            if e.code == SHIFT {
                self.logical_shift = e.down;
            }
            self.deliver(e, &clock, &mut emit)?;
            self.delivered += 1;
            self.next += 1;
            count += 1;
        }
        // At drain no more consumed frames are available. Any unfinished
        // physical edge is an error rather than a stuck silent session.
        if frame == self.duration() && !self.finished() {
            self.deadline_failed = true;
            return Err(LATE.into());
        }
        Ok(())
    }

    pub fn advance(
        &mut self,
        frame: u64,
        clock: impl Fn() -> u64,
        emit: impl FnMut(PhysicalKey, Edge) -> Result<(), String>,
    ) -> Result<(), String> {
        let result = self.advance_inner(frame, clock, emit);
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
    fn invalid_schedule_or_clock_regression_is_rejected() {
        let bad = [deadline(0, 0x1e, true), deadline(20_000, 0x1f, false)];
        assert!(KeyPlan::from_deadlines(&bad, 100, timing(), 100, 0, 0).is_err());
        let edges = [deadline(0, 0x1e, true), deadline(20_000, 0x1e, false)];
        let mut d = plan(&edges, 0, 0).driver(20).unwrap();
        d.advance(1, || 100, |_, _| Ok(())).unwrap();
        assert!(d.advance(0, || 101, |_, _| Ok(())).is_err());
    }
}
