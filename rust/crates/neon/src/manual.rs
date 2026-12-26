//! Step play uses exact musical onsets, independently of the audio device's
//! running frame count. No scoring clock, idle timeouts or automatic misses.
use crate::keys::{Held, Mapping};
use pianino_assist::majestic::PrepareError;
use pianino_midi::Song;
use pianino_preview::RATE;
use std::sync::Arc;

/// Identity of a reversible manual visit, independent of equal source bytes
/// and of the automatic or Assist player parked behind it.
#[derive(Clone, Debug, Default)]
pub struct VisitIdentity(Arc<()>);

impl PartialEq for VisitIdentity {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for VisitIdentity {}

struct Step {
    frame: u64,
    chord: u64,
}

#[derive(Default)]
struct Attempt {
    at: usize,
    accepted: u64,
    hits: usize,
    extras: usize,
    last_extra: Option<u8>,
    held: Held,
}

pub struct Guide {
    steps: Vec<Step>,
    total: usize,
    play: Attempt,
}

fn bit(pitch: u8) -> u64 {
    1u64 << (pitch - 36)
}

impl Guide {
    fn visit_steps<E: From<&'static str>>(
        song: &Song,
        mapping: Mapping,
        mut visit: impl FnMut(Step),
        mut check: impl FnMut() -> Result<(), E>,
    ) -> Result<(), E> {
        check()?;
        if song.notes.is_empty() {
            return Err("В партии нет нот для ручной игры".into());
        }
        if song.notes.len() > pianino_midi::MAX_NOTES {
            return Err("Некорректная последовательность нот для ручной игры".into());
        }
        let mut first = 0;
        let mut previous = None;
        // Walk the chord once instead of using chunk_by, which first scans
        // an entire equal-onset run before the cancellation callback.
        while first < song.notes.len() {
            check()?;
            let onset = &song.notes[first];
            let mut chord = 0u64;
            let mut end = first;
            while let Some(n) = song.notes.get(end).filter(|n| n.start_us == onset.start_us) {
                if (end - first) % 256 == 0 {
                    check()?;
                }
                if previous.is_some_and(|(us, tick)| n.start_us < us || n.start_tick < tick) {
                    return Err("Некорректная последовательность нот для ручной игры".into());
                }
                previous = Some((n.start_us, n.start_tick));
                if mapping.label(n.pitch).is_none() {
                    return Err("Для ноты нет клавиши. Проверьте раскладку".into());
                }
                chord |= bit(n.pitch);
                end += 1;
            }
            let frame = song
                .tempo_map
                .tick_to_frame(onset.start_tick, RATE)
                .ok_or("Проверьте время начала аккорда")?;
            visit(Step { frame, chord });
            first = end;
        }
        check()
    }

    /// Continuous play needs the same validation but never stores steps.
    #[cfg(test)]
    pub(crate) fn validate(song: &Song, mapping: Mapping) -> Result<(), &'static str> {
        Self::validate_cancellable(song, mapping, || Ok(()))
    }

    pub(crate) fn validate_cancellable(
        song: &Song,
        mapping: Mapping,
        check: impl FnMut() -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        Self::visit_steps(song, mapping, |_| {}, check)
    }

    pub(crate) fn validate_typed(
        song: &Song,
        mapping: Mapping,
        check: impl FnMut() -> Result<(), PrepareError>,
    ) -> Result<(), PrepareError> {
        Self::visit_steps(song, mapping, |_| {}, check)
    }

    pub fn new(song: &Song, mapping: Mapping) -> Result<Self, &'static str> {
        Self::new_cancellable(song, mapping, || Ok(()))
    }

    pub(crate) fn new_cancellable(
        song: &Song,
        mapping: Mapping,
        check: impl FnMut() -> Result<(), &'static str>,
    ) -> Result<Self, &'static str> {
        Self::new_checked(song, mapping, check)
    }

    pub(crate) fn new_typed(
        song: &Song,
        mapping: Mapping,
        check: impl FnMut() -> Result<(), PrepareError>,
    ) -> Result<Self, PrepareError> {
        Self::new_checked(song, mapping, check)
    }

    fn new_checked<E: From<&'static str>>(
        song: &Song,
        mapping: Mapping,
        check: impl FnMut() -> Result<(), E>,
    ) -> Result<Self, E> {
        let mut steps = Vec::new();
        let mut total = 0;
        Self::visit_steps(
            song,
            mapping,
            |step| {
                total += step.chord.count_ones() as usize;
                steps.push(step);
            },
            check,
        )?;
        Ok(Self {
            steps,
            total,
            play: Attempt::default(),
        })
    }
    pub fn restart(&mut self) {
        self.play = Attempt::default();
    }
    /// Prepare a fresh manual visit at the Studio source cursor. This only
    /// selects the next chord; it neither awards notes nor produces input.
    pub fn restart_at(&mut self, frame: u64) {
        self.seek_frame(frame);
    }
    /// An explicit Start repeats from the beginning when the retained cursor
    /// has no remaining chord, including a last note's release tail. Merely
    /// preparing or cancelling a visit keeps that cursor and earns no credit.
    pub fn start_at(&mut self, frame: u64) -> u64 {
        self.restart_at(frame);
        if self.done() {
            self.restart();
            0
        } else {
            frame
        }
    }
    /// A paused transport seeks to the first onset at or after this
    /// frame. Old chord credit and physical holds belong to the previous
    /// position; the input owner must seed a fresh observed baseline.
    pub(crate) fn seek_frame(&mut self, frame: u64) {
        self.play = Attempt {
            at: self.steps.partition_point(|step| step.frame < frame),
            ..Attempt::default()
        };
    }
    pub fn done(&self) -> bool {
        self.play.at == self.steps.len()
    }
    pub fn progress(&self) -> (usize, usize) {
        (self.play.at, self.steps.len())
    }
    pub fn counts(&self) -> (usize, usize, usize) {
        (self.play.hits, self.total, self.play.extras)
    }
    pub fn extra(&self) -> Option<u8> {
        self.play.last_extra
    }
    pub fn frame(&self, duration: u64) -> u64 {
        self.steps
            .get(self.play.at)
            .map_or(duration, |s| s.frame.min(duration))
    }
    pub(crate) fn chord_bits(&self) -> (u64, u64) {
        let required = self.steps.get(self.play.at).map_or(0, |s| s.chord);
        (required, required & self.play.accepted)
    }
    pub fn chord(&self) -> impl Iterator<Item = (u8, bool)> + '_ {
        let (required, accepted) = self.chord_bits();
        (36..=96)
            .filter(move |&p| required & bit(p) != 0)
            .map(move |p| (p, accepted & bit(p) != 0))
    }
    pub fn held(&self) -> &Held {
        &self.play.held
    }
    pub fn release(&mut self) {
        self.play.held.clear();
    }
    pub fn up(&mut self, pitch: u8) -> bool {
        self.play.held.edge(pitch, false, false)
    }

    /// Track actual user edges without awarding a chord hit. A note held
    /// across the next wait boundary needs a fresh release and attack.
    pub fn track(&mut self, pitch: u8, down: bool, repeated: bool) -> bool {
        self.play.held.edge(pitch, down, repeated)
    }
    // A key held across a step boundary must be released and struck again.
    // A fresh re-strike within a partial chord sounds but earns no credit.
    pub fn down(&mut self, pitch: u8, repeated: bool) -> bool {
        let changed = self.score_down(pitch, repeated);
        self.complete_step();
        changed
    }

    /// A polled keyboard sample has no ordering between its fresh attacks.
    /// Score every edge against the chord that was visible at sampling time;
    /// a later chord must wait for a later sample and fresh physical attacks.
    /// Keep all holds, including extra notes, so they cannot earn credit when
    /// the next chord becomes visible. Explicit pauses only update holds.
    pub(crate) fn observe_sample(&mut self, waiting: bool, edges: &[(u8, bool)]) -> bool {
        let before = self.progress();
        for &(pitch, down) in edges {
            if waiting && down {
                self.score_down(pitch, false);
            } else {
                self.track(pitch, down, false);
            }
        }
        if waiting {
            self.complete_step();
        }
        self.progress() != before
    }

    fn complete_step(&mut self) {
        if self
            .steps
            .get(self.play.at)
            .is_some_and(|step| self.play.accepted == step.chord)
        {
            self.play.at += 1;
            self.play.accepted = 0;
        }
    }

    fn score_down(&mut self, pitch: u8, repeated: bool) -> bool {
        let Some(step) = self.steps.get(self.play.at) else {
            return false;
        };
        let a = &mut self.play;
        if !a.held.edge(pitch, true, repeated) {
            return false;
        }
        let key = bit(pitch);
        if step.chord & key == 0 {
            a.last_extra = Some(pitch);
            a.extras += 1;
        } else if a.accepted & key == 0 {
            a.last_extra = None;
            a.hits += 1;
            a.accepted |= key;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_midi::Project;
    fn plan() -> Song {
        Project::open(include_bytes!("../../../fixtures/t10-chords.mid"))
            .unwrap()
            .song()
            .clone()
    }
    #[test]
    fn cancellable_guide_never_returns_a_partially_prepared_score() {
        use std::cell::Cell;

        let song = plan();
        let visits = Cell::new(0);
        let check = || {
            let n = visits.get() + 1;
            visits.set(n);
            if n >= 4 {
                Err("cancelled fixture")
            } else {
                Ok(())
            }
        };
        assert!(matches!(
            Guide::new_cancellable(&song, Mapping::Virtual, check),
            Err("cancelled fixture")
        ));
        assert_eq!(visits.get(), 4);
        visits.set(0);
        assert_eq!(
            Guide::validate_cancellable(&song, Mapping::Virtual, check),
            Err("cancelled fixture")
        );
        assert_eq!(visits.get(), 4);
        assert!(Guide::new(&song, Mapping::Virtual).is_ok());
    }

    #[test]
    fn typed_guide_cancel_during_a_wide_chord_never_returns_partial_steps() {
        use std::cell::Cell;
        let mut song = plan();
        song.notes = vec![song.notes[0].clone(); 8192];
        for build in [false, true] {
            let visits = Cell::new(0);
            let check = || {
                visits.set(visits.get() + 1);
                if visits.get() == 5 {
                    Err(PrepareError::Cancelled)
                } else {
                    Ok(())
                }
            };
            let result = if build {
                Guide::new_typed(&song, Mapping::Virtual, check).map(|_| ())
            } else {
                Guide::validate_typed(&song, Mapping::Virtual, check)
            };
            assert_eq!(result, Err(PrepareError::Cancelled));
            assert_eq!(visits.get(), 5);
        }
    }

    #[test]
    fn typed_guide_mapping_fault_survives_stop_after_its_last_admission() {
        use std::{
            cell::Cell,
            sync::atomic::{AtomicBool, Ordering},
        };
        let mut song = plan();
        song.notes[0].pitch = 1;
        for build in [false, true] {
            let stop = AtomicBool::new(false);
            let visits = Cell::new(0);
            let check = || {
                PrepareError::check_stop(&stop)?;
                visits.set(visits.get() + 1);
                if visits.get() == 3 {
                    stop.store(true, Ordering::Release);
                }
                Ok(())
            };
            let result = if build {
                Guide::new_typed(&song, Mapping::Virtual, check).map(|_| ())
            } else {
                Guide::validate_typed(&song, Mapping::Virtual, check)
            };
            assert!(stop.load(Ordering::Acquire));
            assert_eq!(
                result,
                Err(PrepareError::Fault(
                    "Для ноты нет клавиши. Проверьте раскладку"
                ))
            );
            assert_eq!(visits.get(), 3);
        }
    }

    #[test]
    fn validation_without_steps_accepts_and_rejects_the_same_scores() {
        let mut song = plan();
        for mapping in [Mapping::Virtual, Mapping::Studio] {
            assert_eq!(
                Guide::validate(&song, mapping),
                Guide::new(&song, mapping).map(|_| ())
            );
        }
        song.notes[0].pitch = 127;
        assert_eq!(
            Guide::validate(&song, Mapping::Virtual),
            Guide::new(&song, Mapping::Virtual).map(|_| ())
        );
        song.notes.clear();
        assert_eq!(
            Guide::validate(&song, Mapping::Virtual),
            Guide::new(&song, Mapping::Virtual).map(|_| ())
        );
    }

    #[test]
    fn step_waits_for_last_pitch_through_a_long_hold_and_pause() {
        let mut g = Guide::new(&plan(), Mapping::Virtual).unwrap();
        assert_eq!(g.progress(), (0, 3));
        assert_eq!(g.counts(), (0, 6, 0));
        assert!(g.down(61, false));
        assert!(!g.down(61, true));
        assert!(g.up(61));
        assert!(g.down(61, false));
        assert!(g.down(69, false));
        assert_eq!(g.extra(), Some(69));
        // Sample the UI for 11 minutes at 16 ms per tick. There is no
        // clock input to Guide, so output-device progress cannot leak in.
        for _ in 0..41_250 {
            assert_eq!(g.frame(100_000), 0);
            assert_eq!(g.counts(), (1, 6, 1));
        }
        g.release();
        assert!(!g.held().contains(61));
        assert!(!g.down(61, true));
        assert_eq!(
            g.chord().collect::<Vec<_>>(),
            [(60, false), (61, true), (64, false)]
        );
        assert!(g.down(60, false));
        assert!(g.down(64, false));
        assert_eq!(g.frame(100_000), RATE as u64 / 2);
        assert_eq!(g.progress(), (1, 3));
        assert!(!g.down(60, false));
        assert!(g.up(60));
        assert!(g.down(60, false));
        assert!(g.up(64));
        assert!(g.down(64, false));
        assert!(g.down(67, false));
        assert!(g.done());
        assert!(!g.down(77, false));
        assert_eq!(g.frame(100_000), 100_000);
        assert_eq!(g.counts(), (6, 6, 1));
        g.restart();
        assert_eq!(g.counts(), (0, 6, 0));
        assert_eq!(g.chord().count(), 3);
    }

    #[test]
    fn sampled_chord_credit_and_extras_do_not_depend_on_scan_order() {
        for pitches in [[60, 61, 64, 67], [67, 64, 61, 60], [61, 67, 60, 64]] {
            let mut guide = Guide::new(&plan(), Mapping::Virtual).unwrap();
            let edges = pitches.map(|pitch| (pitch, true));
            assert!(guide.observe_sample(true, &edges));
            assert_eq!(guide.progress(), (1, 3));
            assert_eq!(guide.counts(), (3, 6, 1));
            assert!(pitches.iter().all(|&pitch| guide.held().contains(pitch)));
            assert!(!guide.observe_sample(true, &edges));
            assert_eq!(guide.counts(), (3, 6, 1));
            guide.observe_sample(false, &pitches.map(|pitch| (pitch, false)));
            assert_eq!(guide.progress(), (1, 3));
            assert!(pitches.iter().all(|&pitch| !guide.held().contains(pitch)));
            let current: Vec<_> = guide.chord().map(|(pitch, _)| (pitch, true)).collect();
            assert!(guide.observe_sample(true, &current));
            assert_eq!(guide.progress(), (2, 3));
        }
    }

    #[test]
    fn all_61_pitches_fit_one_chord_including_unisons_and_both_shift_states() {
        let mut song = plan();
        let first = song.notes[0].clone();
        song.notes = (36..=96)
            .chain([36, 96])
            .map(|pitch| {
                let mut n = first.clone();
                n.pitch = pitch;
                n
            })
            .collect();
        assert!(Guide::new(&song, Mapping::Studio).is_err());
        let mut g = Guide::new(&song, Mapping::Virtual).unwrap();
        assert_eq!(g.chord().count(), 61);
        for pitch in (36..=96).rev() {
            assert!(g.down(pitch, false));
            assert!(g.up(pitch));
        }
        assert!(g.done());
        assert_eq!(g.counts(), (61, 61, 0));
        song.notes.clear();
        assert!(Guide::new(&song, Mapping::Virtual).is_err());
    }

    #[test]
    fn seek_selects_first_onset_at_or_after_frame_and_resets_chord_credit() {
        let mut guide = Guide::new(&plan(), Mapping::Virtual).unwrap();
        guide.down(60, false);
        assert_eq!(guide.chord_bits().1.count_ones(), 1);
        guide.seek_frame(0);
        assert_eq!(guide.progress(), (0, 3));
        assert_eq!(guide.chord_bits().1, 0);
        assert!(!guide.held().contains(60));
        assert!(!guide.down(60, true));
        assert!(guide.down(60, false));
        guide.seek_frame(1);
        assert_eq!(guide.progress(), (1, 3));
        assert_eq!(guide.frame(u64::MAX), 22_050);
        guide.seek_frame(22_050);
        assert_eq!(guide.progress(), (1, 3));
        guide.seek_frame(u64::MAX);
        assert!(guide.done());
        assert_eq!(guide.chord_bits(), (0, 0));
        guide.seek_frame(0);
        assert_eq!(guide.progress(), (0, 3));
        assert_eq!(guide.counts(), (0, 6, 0));
    }

    #[test]
    fn handoff_keeps_cursor_and_zero_credit_until_explicit_start_with_a_playable_chord() {
        let mut guide = Guide::new(&plan(), Mapping::Virtual).unwrap();
        for frame in [1, 22_050] {
            guide.restart_at(frame);
            assert_eq!(guide.progress(), (1, 3));
            assert_eq!(guide.counts(), (0, 6, 0));
            assert_eq!(guide.start_at(frame), frame);
            assert_eq!(guide.progress(), (1, 3));
            assert_eq!(
                guide.chord().collect::<Vec<_>>(),
                [(60, false), (64, false)]
            );
        }
        for frame in [44_101, 100_000] {
            guide.restart_at(frame);
            assert!(guide.done());
            assert_eq!(guide.counts(), (0, 6, 0));
            assert_eq!(guide.start_at(frame), 0);
            assert!(!guide.done());
            assert_eq!(guide.progress(), (0, 3));
            assert_eq!(guide.chord_bits().1, 0);
            assert_eq!(guide.chord().count(), 3);
        }
    }

    #[test]
    fn manual_onset_walk_rejects_nonmonotone_clock_and_cancels_large_chords() {
        use std::cell::Cell;

        let mut song = plan();
        song.notes.swap(0, 3);
        assert!(Guide::new(&song, Mapping::Virtual).is_err());
        assert!(Guide::validate(&song, Mapping::Virtual).is_err());

        let mut song = plan();
        let first = song.notes[0].clone();
        song.notes = vec![first; 8192];
        let checks = Cell::new(0);
        let check = || {
            let next = checks.get() + 1;
            checks.set(next);
            if next == 5 {
                Err("cancelled wide chord")
            } else {
                Ok(())
            }
        };
        assert!(matches!(
            Guide::new_cancellable(&song, Mapping::Virtual, check),
            Err("cancelled wide chord")
        ));
        assert_eq!(checks.get(), 5);
        let guide = Guide::new(&song, Mapping::Virtual).unwrap();
        assert_eq!(guide.progress(), (0, 1));
        assert_eq!(guide.counts(), (0, 1, 0));
    }
}
