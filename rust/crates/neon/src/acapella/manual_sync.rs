//! Use the existing manual Guide; the audio fence prevents issuing PCM
//! beyond the current chord. No synthetic music input is generated.

use super::audio::Timeline;
use crate::{keys::Mapping, manual::Guide};
use pianino_assist::majestic::PrepareError;
use pianino_midi::Song;
use pianino_preview::RATE;
use std::sync::atomic::AtomicBool;

pub(super) fn check_preparation(stop: &AtomicBool) -> Result<(), &'static str> {
    PrepareError::check_stop(stop).map_err(PrepareError::message)
}

/// A bounded view of the current chord. No physical key history or
/// separate musical cursor is stored in this value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChordKeys {
    required: u64,
    accepted: u64,
}

impl ChordKeys {
    pub fn total(self) -> u32 {
        self.required.count_ones()
    }

    pub fn remaining(self) -> u32 {
        (self.required & !self.accepted).count_ones()
    }

    /// Every required pitch in the existing Guide, including accepted
    /// attacks. Keeping accepted keys visible preserves a stable layout.
    pub fn keys(self) -> impl Iterator<Item = (u8, bool)> {
        (36..=96)
            .filter(move |&pitch| self.required & (1u64 << (pitch - 36)) != 0)
            .map(move |pitch| (pitch, self.accepted & (1u64 << (pitch - 36)) != 0))
    }

    /// Use the exact existing keyboard legends, including shifted symbols.
    /// For very wide chords group six adjacent labels to fit the existing
    /// compact full-width status row without omitting any pitch.
    pub fn remaining_labels(self, mapping: Mapping) -> String {
        let mut text = String::with_capacity(80);
        let pending = self.required & !self.accepted;
        let group = if self.remaining() <= 24 { 1 } else { 6 };
        let mut count = 0;
        for pitch in 36..=96 {
            if pending & (1u64 << (pitch - 36)) == 0 {
                continue;
            }
            if count != 0 && count % group == 0 {
                text.push(' ');
            }
            text.push_str(mapping.label(pitch).unwrap_or("?"));
            count += 1;
        }
        text
    }
}

pub struct ManualPlan {
    guide: Guide,
    timeline: Timeline,
}

impl ManualPlan {
    fn validate_timeline(
        song: &Song,
        timeline: Timeline,
        stop: &AtomicBool,
    ) -> Result<usize, PrepareError> {
        PrepareError::check_stop(stop)?;
        let midi_frames = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, RATE)
            .ok_or("Некорректная длительность MIDI.")?;
        if midi_frames != timeline.midi_frames() {
            return Err("Ручная партия не совпадает со шкалой вокала.".into());
        }
        if song.notes.is_empty() || song.notes.len() > pianino_midi::MAX_NOTES {
            return Err("Некорректная последовательность нот.".into());
        }
        let mut group_count = 0;
        let mut previous = None;
        for (i, note) in song.notes.iter().enumerate() {
            if i % 256 == 0 {
                PrepareError::check_stop(stop)?;
            }
            if note.end_tick < note.start_tick
                || note.end_tick > song.duration_ticks
                || note.end_us < note.start_us
                || previous.is_some_and(|(us, tick)| note.start_us < us || note.start_tick < tick)
            {
                return Err("Некорректная последовательность нот.".into());
            }
            if previous.is_none_or(|(us, _)| note.start_us != us) {
                group_count += 1;
            }
            previous = Some((note.start_us, note.start_tick));
        }
        let last = song.notes.last().ok_or("В партии нет нот.")?;
        let last_frame = song
            .tempo_map
            .tick_to_frame(last.start_tick, RATE)
            .ok_or("Некорректная граница последнего аккорда.")?;
        if last_frame >= midi_frames {
            return Err("Последний аккорд должен предшествовать концу MIDI.".into());
        }
        PrepareError::check_stop(stop)?;
        Ok(group_count)
    }

    #[cfg(test)]
    pub(super) fn validate_continuous(
        song: &Song,
        mapping: Mapping,
        timeline: Timeline,
    ) -> Result<(), &'static str> {
        Self::validate_continuous_cancellable(song, mapping, timeline, &AtomicBool::new(false))
            .map(|_| ())
    }

    pub(super) fn validate_continuous_cancellable(
        song: &Song,
        mapping: Mapping,
        timeline: Timeline,
        stop: &AtomicBool,
    ) -> Result<usize, &'static str> {
        let groups =
            Self::validate_timeline(song, timeline, stop).map_err(PrepareError::message)?;
        Guide::validate_cancellable(song, mapping, || check_preparation(stop))?;
        Ok(groups)
    }

    pub(super) fn validate_continuous_typed(
        song: &Song,
        mapping: Mapping,
        timeline: Timeline,
        stop: &AtomicBool,
    ) -> Result<usize, PrepareError> {
        let groups = Self::validate_timeline(song, timeline, stop)?;
        Guide::validate_typed(song, mapping, || PrepareError::check_stop(stop))?;
        Ok(groups)
    }

    pub fn prepare(
        song: &Song,
        mapping: Mapping,
        timeline: Timeline,
    ) -> Result<Self, &'static str> {
        Self::prepare_cancellable(song, mapping, timeline, &AtomicBool::new(false))
    }

    pub(super) fn prepare_cancellable(
        song: &Song,
        mapping: Mapping,
        timeline: Timeline,
        stop: &AtomicBool,
    ) -> Result<Self, &'static str> {
        Self::validate_timeline(song, timeline, stop).map_err(PrepareError::message)?;
        Ok(Self {
            guide: Guide::new_cancellable(song, mapping, || check_preparation(stop))?,
            timeline,
        })
    }

    pub fn prepare_typed(
        song: &Song,
        mapping: Mapping,
        timeline: Timeline,
        stop: &AtomicBool,
    ) -> Result<Self, PrepareError> {
        Self::validate_timeline(song, timeline, stop)?;
        Ok(Self {
            guide: Guide::new_typed(song, mapping, || PrepareError::check_stop(stop))?,
            timeline,
        })
    }

    pub fn timeline(&self) -> Timeline {
        self.timeline
    }

    pub fn fence(&self) -> u64 {
        if self.guide.done() {
            self.timeline.duration()
        } else {
            self.timeline.midi_start() + self.guide.frame(self.timeline.midi_frames())
        }
    }

    pub fn midi_done(&self, frame: u64) -> bool {
        self.guide.done() && frame >= self.timeline.midi_start() + self.timeline.midi_frames()
    }

    pub fn progress(&self) -> (usize, usize) {
        self.guide.progress()
    }

    pub(super) fn counts(&self) -> (usize, usize, usize) {
        self.guide.counts()
    }

    /// A manual-only pause drops observation holds, never physical keys.
    /// Already accepted notes in the partial chord remain accepted.
    pub(super) fn release(&mut self) {
        self.guide.release();
    }

    pub fn chord(&self) -> impl Iterator<Item = (u8, bool)> + '_ {
        self.guide.chord()
    }

    pub fn chord_keys(&self) -> Option<ChordKeys> {
        let (required, accepted) = self.guide.chord_bits();
        (required != 0).then_some(ChordKeys { required, accepted })
    }

    /// Keep the absolute shared timeline, including negative-offset lead
    /// and either track's tail. Only onsets strictly before the position
    /// are skipped; an onset at the target needs entirely fresh attacks.
    pub fn seek(&mut self, frame: u64) -> Result<(), &'static str> {
        if frame > self.timeline.duration() {
            return Err("Позиция вне общей шкалы ручного выступления.");
        }
        self.guide
            .seek_frame(frame.saturating_sub(self.timeline.midi_start()));
        Ok(())
    }

    /// Only fresh observed user attacks at a drained fence earn credit.
    /// Earlier edges and edges on an explicit pause merely update holds.
    /// The owner must validate focus, session and provenance of events.
    pub fn observe(&mut self, waiting: bool, pitch: u8, down: bool, repeated: bool) -> bool {
        let before = self.guide.progress();
        if waiting && down {
            self.guide.down(pitch, repeated);
        } else {
            self.guide.track(pitch, down, repeated);
        }
        self.guide.progress() != before
    }

    /// One physical poll can complete only the chord displayed before that
    /// poll. All held notes remain observed across the resulting boundary.
    pub fn observe_sample(&mut self, waiting: bool, edges: &[(u8, bool)]) -> bool {
        self.guide.observe_sample(waiting, edges)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_midi::Project;

    #[test]
    fn seek_negative_offset_lead_chord_boundaries_and_vocal_tail_are_consistent() {
        let project = Project::open(include_bytes!("../../../../fixtures/t10-chords.mid")).unwrap();
        let song = project.song();
        let timeline = Timeline::from_midi(song, 10 * 44_100, -100).unwrap();
        let mut plan = ManualPlan::prepare(song, Mapping::Virtual, timeline).unwrap();
        plan.observe(true, 60, true, false);
        plan.seek(0).unwrap();
        assert_eq!(plan.fence(), 4410);
        assert_eq!(plan.chord_keys().unwrap().remaining(), 3);
        plan.seek(4410).unwrap();
        assert_eq!(plan.progress(), (0, 3));
        plan.seek(4411).unwrap();
        assert_eq!(plan.progress(), (1, 3));
        assert_eq!(plan.fence(), 26_460);
        let midi_end = timeline.midi_start() + timeline.midi_frames();
        plan.seek(midi_end).unwrap();
        assert!(plan.midi_done(midi_end));
        assert_eq!(plan.fence(), timeline.duration());
        assert_eq!(plan.chord_keys(), None);
        plan.seek(timeline.duration()).unwrap();
        assert!(plan.midi_done(timeline.duration()));
        assert!(plan.seek(timeline.duration() + 1).is_err());
        plan.seek(0).unwrap();
        assert!(!plan.midi_done(0));
        assert_eq!(plan.progress(), (0, 3));
    }

    #[test]
    fn real_chord_uses_shared_guide_without_credit_for_early_holds() {
        let project = Project::open(include_bytes!("../../../../fixtures/t10-chords.mid")).unwrap();
        let song = project.song();
        let timeline = Timeline::from_midi(song, 44_100, -100).unwrap();
        let mut plan = ManualPlan::prepare(song, Mapping::Virtual, timeline).unwrap();
        assert_eq!(plan.fence(), 4410);
        assert_eq!(plan.progress(), (0, 3));
        let initial = plan.chord_keys().unwrap();
        assert_eq!(initial.total(), 3);
        assert_eq!(initial.remaining(), 3);
        assert_eq!(initial.remaining_labels(Mapping::Virtual), "t T u");
        assert!(!plan.observe(false, 60, true, false));
        assert!(!plan.observe(true, 60, true, false));
        assert!(!plan.observe(true, 61, true, false));
        assert!(!plan.observe(true, 64, true, false));
        assert_eq!(plan.progress(), (0, 3));
        let partial = plan.chord_keys().unwrap();
        assert_eq!(partial.remaining(), 1);
        assert_eq!(partial.remaining_labels(Mapping::Virtual), "t");
        assert!(!plan.observe(true, 60, false, false));
        assert!(plan.observe(true, 60, true, false));
        assert_eq!(plan.progress(), (1, 3));
        assert_eq!(plan.fence(), 4410 + RATE as u64 / 2);
        assert!(!plan.midi_done(timeline.duration()));
    }

    #[test]
    fn wide_chord_keeps_every_pending_keyboard_legend() {
        let required = (1u64 << 61) - 1;
        let chord = ChordKeys {
            required,
            accepted: 1 | (1u64 << 60),
        };
        assert_eq!(chord.total(), 61);
        assert_eq!(chord.remaining(), 59);
        let labels = chord.remaining_labels(Mapping::Virtual);
        let expected: String = (37..96)
            .map(|pitch| Mapping::Virtual.label(pitch).unwrap())
            .collect();
        assert_eq!(labels.replace(' ', ""), expected);
        assert!(labels.len() <= 80);
        assert!(labels.split(' ').all(|group| group.len() <= 6));
    }

    #[test]
    fn mismatched_midi_duration_is_rejected() {
        let project = Project::open(include_bytes!("../../../../fixtures/t10-chords.mid")).unwrap();
        let timeline = Timeline::new(1, 44_100, 0).unwrap();
        assert!(ManualPlan::prepare(project.song(), Mapping::Virtual, timeline).is_err());
        assert!(
            ManualPlan::validate_continuous(project.song(), Mapping::Virtual, timeline).is_err()
        );
        let timeline = Timeline::from_midi(project.song(), 44_100, -100).unwrap();
        assert!(
            ManualPlan::validate_continuous(project.song(), Mapping::Virtual, timeline).is_ok()
        );
    }

    #[test]
    fn both_manual_modes_refuse_invalid_note_extent_and_clock_before_arming() {
        let project = Project::open(include_bytes!("../../../../fixtures/t10-chords.mid")).unwrap();
        let original = project.song();
        let timeline = Timeline::from_midi(original, 44_100, 0).unwrap();
        let accepts = |song: &Song| {
            (
                ManualPlan::prepare(song, Mapping::Virtual, timeline).is_ok(),
                ManualPlan::validate_continuous(song, Mapping::Virtual, timeline).is_ok(),
            )
        };
        assert_eq!(accepts(original), (true, true));
        let mut song = original.clone();
        song.notes[0].end_tick = song.duration_ticks + 1;
        assert_eq!(accepts(&song), (false, false));
        let mut song = original.clone();
        let last = song.notes.last_mut().unwrap();
        last.end_tick = last.start_tick - 1;
        assert_eq!(accepts(&song), (false, false));
        let mut song = original.clone();
        song.notes.last_mut().unwrap().start_us = 0;
        assert_eq!(accepts(&song), (false, false));
        let mut song = original.clone();
        let last = song.notes.last_mut().unwrap();
        last.end_us = last.start_us - 1;
        assert_eq!(accepts(&song), (false, false));
        let count = ManualPlan::validate_continuous_cancellable(
            original,
            Mapping::Virtual,
            timeline,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(count, 3);
    }

    #[test]
    fn typed_manual_preparation_keeps_cancel_and_validation_fault_distinct() {
        use std::sync::atomic::Ordering;
        let project = Project::open(include_bytes!("../../../../fixtures/t10-chords.mid")).unwrap();
        let song = project.song();
        let timeline = Timeline::from_midi(song, 44_100, 0).unwrap();
        let stop = AtomicBool::new(true);
        assert_eq!(
            ManualPlan::prepare_typed(song, Mapping::Virtual, timeline, &stop).map(|_| ()),
            Err(PrepareError::Cancelled)
        );
        assert_eq!(
            ManualPlan::validate_continuous_typed(song, Mapping::Virtual, timeline, &stop),
            Err(PrepareError::Cancelled)
        );
        assert_eq!(
            ManualPlan::prepare_cancellable(song, Mapping::Virtual, timeline, &stop).map(|_| ()),
            Err(PrepareError::Cancelled.message())
        );
        stop.store(false, Ordering::Release);
        let invalid = Timeline::new(1, 44_100, 0).unwrap();
        let result = ManualPlan::prepare_typed(song, Mapping::Virtual, invalid, &stop).map(|_| ());
        stop.store(true, Ordering::Release);
        assert_eq!(
            result,
            Err(PrepareError::Fault(
                "Ручная партия не совпадает со шкалой вокала."
            ))
        );
    }

    #[test]
    fn typed_manual_plan_keeps_legacy_chords_fences_and_seek_positions() {
        let project = Project::open(include_bytes!("../../../../fixtures/t10-chords.mid")).unwrap();
        let song = project.song();
        let timeline = Timeline::from_midi(song, 5 * 44_100, -100).unwrap();
        let mut legacy = ManualPlan::prepare(song, Mapping::Virtual, timeline).unwrap();
        let mut typed =
            ManualPlan::prepare_typed(song, Mapping::Virtual, timeline, &AtomicBool::new(false))
                .unwrap();
        for frame in [0, 4410, 4411, 26_460, timeline.duration()] {
            legacy.seek(frame).unwrap();
            typed.seek(frame).unwrap();
            assert_eq!(typed.fence(), legacy.fence());
            assert_eq!(typed.progress(), legacy.progress());
            assert_eq!(typed.counts(), legacy.counts());
            assert_eq!(
                typed.chord().collect::<Vec<_>>(),
                legacy.chord().collect::<Vec<_>>()
            );
        }
    }
}
