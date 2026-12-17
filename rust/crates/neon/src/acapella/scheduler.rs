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

    pub(super) fn from_deadlines(
        deadlines: &[KeyDeadline],
        midi_frames: u64,
        timing: Timing,
        vocal_frames: u64,
        offset_ms: i64,
        correction_ms: i64,
    ) -> Result<Self, &'static str> {
        if deadlines.is_empty() || midi_frames == 0 || !timing.fits() {
            return Err(INVALID);
        }
        let mut events = Vec::new();
        events
            .try_reserve_exact(deadlines.len())
            .map_err(|_| INVALID)?;
        let mut held = [false; 128];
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
            last_us = edge.at_us;
            events.push(TimedEdge {
                frame: frames_ceil(edge.at_us)?,
                code: edge.code,
                down: edge.down,
            });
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
        let effective_offset = offset_ms.checked_sub(correction_ms).ok_or(INVALID)?;
        let timeline = Timeline::new(
            midi_frames.max(physical_end),
            vocal_frames,
            effective_offset,
        )?;
        for e in &mut events {
            e.frame = e.frame.checked_add(timeline.midi_start()).ok_or(INVALID)?;
        }
        Ok(Self {
            timeline,
            timing,
            events,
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
        !self.failed && self.next == self.plan.events.len() && !self.held.iter().any(|&v| v)
    }

    /// Ledger has already released every musical hold. Forget only those
    /// actual holds, not the cursor or logical Shift of the plan. Previously
    /// emitted note attacks are never replayed on resume.
    pub fn pause(&mut self, now_ms: u64) {
        for (i, held) in self.held.iter_mut().enumerate() {
            if *held {
                self.up_at[i] = Some(now_ms);
                *held = false;
            }
        }
        self.paused = true;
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
        assert!(
            d.advance(1765, || 140, |_, _| panic!("late edge"))
                .is_err()
        );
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
