//! Read-only onset guidance for Continuous. The caller supplies the one
//! confirmed transport frame; this index has no clock, advancing cursor,
//! physical key state, accepted attacks or music-input authority.
use super::{audio::Timeline, manual_sync::ManualPlan};
use crate::keys::Mapping;
use pianino_assist::majestic::PrepareError;
use pianino_midi::Song;
use pianino_preview::RATE;
use std::sync::atomic::AtomicBool;

const INVALID: &str = "Некорректная временная граница подсказки MIDI.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CuePosition {
    BeforeMidi,
    Upcoming,
    Current,
    Rest,
    Completed,
}

/// At most 61 distinct pitches from one current or upcoming onset group.
/// `ordinal` is zero-based; Rest/Completed use `total` and carry no keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContinuousCue {
    pub position: CuePosition,
    pub ordinal: usize,
    pub total: usize,
    pitches: u64,
}

impl ContinuousCue {
    pub fn keys(self) -> impl Iterator<Item = u8> {
        (36..=96).filter(move |&pitch| self.pitches & (1u64 << (pitch - 36)) != 0)
    }
}

struct Group {
    onset: u64,
    end: u64,
    pitches: u64,
}

pub struct ContinuousCuePlan {
    timeline: Timeline,
    groups: Vec<Group>,
}

impl ContinuousCuePlan {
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
        let group_limit =
            ManualPlan::validate_continuous_cancellable(song, mapping, timeline, stop)?;
        Self::build_typed(song, timeline, group_limit, stop).map_err(PrepareError::message)
    }

    pub fn prepare_typed(
        song: &Song,
        mapping: Mapping,
        timeline: Timeline,
        stop: &AtomicBool,
    ) -> Result<Self, PrepareError> {
        let group_limit = ManualPlan::validate_continuous_typed(song, mapping, timeline, stop)?;
        Self::build_typed(song, timeline, group_limit, stop)
    }

    fn build_typed(
        song: &Song,
        timeline: Timeline,
        group_limit: usize,
        stop: &AtomicBool,
    ) -> Result<Self, PrepareError> {
        // Reuse the validated group count, without another whole-note
        // scan. A large chord still needs only one group allocation.
        let mut groups: Vec<Group> = Vec::new();
        groups
            .try_reserve_exact(group_limit)
            .map_err(|_| "Недостаточно памяти для подсказок MIDI.")?;
        let mut first = 0;
        while first < song.notes.len() {
            PrepareError::check_stop(stop)?;
            let head = &song.notes[first];
            let onset = song
                .tempo_map
                .tick_to_frame(head.start_tick, RATE)
                .ok_or(INVALID)?;
            if onset >= timeline.midi_frames() {
                return Err(INVALID.into());
            }
            // Even a zero-duration attack has a one-frame cue. It never
            // extends past the validated MIDI endpoint.
            let mut end = onset + 1;
            let mut pitches = 0;
            let mut next = first;
            while let Some(note) = song
                .notes
                .get(next)
                .filter(|note| note.start_us == head.start_us)
            {
                if (next - first) % 256 == 0 {
                    PrepareError::check_stop(stop)?;
                }
                end = end.max(
                    song.tempo_map
                        .tick_to_frame(note.end_tick, RATE)
                        .ok_or(INVALID)?,
                );
                pitches |= 1u64 << (note.pitch - 36);
                next += 1;
            }
            first = next;
            if let Some(previous) = groups.last_mut() {
                if previous.onset > onset {
                    return Err(INVALID.into());
                }
                if previous.onset == onset {
                    // Guide's equal-microsecond onsets are the starting
                    // groups. If two such groups resolve to the same PCM
                    // frame, keep every pitch in that observable instant.
                    previous.end = previous.end.max(end);
                    previous.pitches |= pitches;
                    continue;
                }
            }
            groups.push(Group {
                onset,
                end,
                pitches,
            });
        }
        PrepareError::check_stop(stop)?;
        Ok(Self { timeline, groups })
    }

    /// Binary search over the immutable index. Seeking backward needs no
    /// reset, and repeatedly reading one frame cannot award any progress.
    /// Current describes the latest attack group, not all held note tails.
    pub fn at(&self, frame: u64) -> ContinuousCue {
        let total = self.groups.len();
        let cue = |position, ordinal, pitches| ContinuousCue {
            position,
            ordinal,
            total,
            pitches,
        };
        let Some(midi_frame) = frame.checked_sub(self.timeline.midi_start()) else {
            return cue(CuePosition::BeforeMidi, 0, self.groups[0].pitches);
        };
        if midi_frame >= self.timeline.midi_frames() {
            return cue(CuePosition::Completed, total, 0);
        }
        let next = self
            .groups
            .partition_point(|group| group.onset <= midi_frame);
        if next != 0 {
            let current = &self.groups[next - 1];
            if midi_frame < current.end {
                return cue(CuePosition::Current, next - 1, current.pitches);
            }
        }
        if let Some(upcoming) = self.groups.get(next) {
            cue(CuePosition::Upcoming, next, upcoming.pitches)
        } else {
            // A trailing rest is still inside MIDI. Only its declared
            // endpoint produces Completed, independently of vocal tail.
            cue(CuePosition::Rest, total, 0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_midi::{Note, Project};

    fn song() -> Song {
        let mut song = Project::open(include_bytes!("../../../../fixtures/t10-chords.mid"))
            .unwrap()
            .song()
            .clone();
        let base = song.notes[0].clone();
        song.notes = [(60, 0, 120), (61, 0, 120), (64, 480, 600), (67, 960, 1080)]
            .into_iter()
            .map(|(pitch, start_tick, end_tick)| Note {
                pitch,
                start_tick,
                end_tick,
                start_us: song.tempo_map.tick_to_us(start_tick).unwrap(),
                end_us: song.tempo_map.tick_to_us(end_tick).unwrap(),
                ..base.clone()
            })
            .collect();
        song.duration_ticks = 1440;
        song.duration_us = song.tempo_map.tick_to_us(song.duration_ticks).unwrap();
        song
    }

    fn frame(song: &Song, tick: u64) -> u64 {
        song.tempo_map.tick_to_frame(tick, RATE).unwrap()
    }

    #[test]
    fn typed_continuous_preparation_preserves_cancel_fault_and_exact_cues() {
        use std::sync::atomic::Ordering;
        let mut song = song();
        let timeline = Timeline::from_midi(&song, 20 * u64::from(RATE), -1000).unwrap();
        let stop = AtomicBool::new(true);
        assert_eq!(
            ContinuousCuePlan::prepare_typed(&song, Mapping::Virtual, timeline, &stop).map(|_| ()),
            Err(PrepareError::Cancelled)
        );
        assert_eq!(
            ContinuousCuePlan::prepare_cancellable(&song, Mapping::Virtual, timeline, &stop)
                .map(|_| ()),
            Err(PrepareError::Cancelled.message())
        );
        stop.store(false, Ordering::Release);
        let typed =
            ContinuousCuePlan::prepare_typed(&song, Mapping::Virtual, timeline, &stop).unwrap();
        let legacy = ContinuousCuePlan::prepare(&song, Mapping::Virtual, timeline).unwrap();
        for position in (0..=timeline.duration()).step_by(257) {
            assert_eq!(typed.at(position), legacy.at(position));
        }
        song.notes[0].end_tick = song.duration_ticks + 1;
        assert_eq!(
            ContinuousCuePlan::prepare_typed(&song, Mapping::Virtual, timeline, &stop).map(|_| ()),
            Err(PrepareError::Fault("Некорректная последовательность нот."))
        );
    }

    #[test]
    fn shared_frame_distinguishes_lead_attacks_gaps_tail_and_completed() {
        let song = song();
        let timeline = Timeline::from_midi(&song, 20 * u64::from(RATE), -1000).unwrap();
        let plan = ContinuousCuePlan::prepare(&song, Mapping::Virtual, timeline).unwrap();
        let start = timeline.midi_start();
        let before = plan.at(start - 1);
        assert_eq!(before.position, CuePosition::BeforeMidi);
        assert_eq!(before.keys().collect::<Vec<_>>(), [60, 61]);
        let first = plan.at(start);
        assert_eq!(
            (first.position, first.ordinal, first.total),
            (CuePosition::Current, 0, 3)
        );
        assert_eq!(
            plan.at(start + frame(&song, 120)).position,
            CuePosition::Upcoming
        );
        assert_eq!(
            plan.at(start + frame(&song, 120))
                .keys()
                .collect::<Vec<_>>(),
            [64]
        );
        assert_eq!(plan.at(start + frame(&song, 480)).ordinal, 1);
        assert_eq!(
            plan.at(start + frame(&song, 960)).position,
            CuePosition::Current
        );
        let rest = plan.at(start + frame(&song, 1080));
        assert_eq!((rest.position, rest.ordinal), (CuePosition::Rest, 3));
        assert_eq!(rest.keys().count(), 0);
        assert_eq!(
            plan.at(start + timeline.midi_frames() - 1).position,
            CuePosition::Rest
        );
        let completed = plan.at(start + timeline.midi_frames());
        assert_eq!(
            (completed.position, completed.ordinal),
            (CuePosition::Completed, 3)
        );
        assert_eq!(completed.keys().count(), 0);
        assert_eq!(plan.at(timeline.duration()), completed);
        // Reads and a backward seek reuse exactly the caller's position.
        assert_eq!(plan.at(start), first);
        assert_eq!(plan.at(0), before);
    }

    #[test]
    fn initial_rest_and_positive_vocal_offset_do_not_delay_midi() {
        let mut song = song();
        for note in &mut song.notes[..2] {
            note.start_tick = 240;
            note.end_tick = 360;
            note.start_us = song.tempo_map.tick_to_us(240).unwrap();
            note.end_us = song.tempo_map.tick_to_us(360).unwrap();
        }
        let timeline = Timeline::from_midi(&song, 44_100, 1000).unwrap();
        let plan = ContinuousCuePlan::prepare(&song, Mapping::Virtual, timeline).unwrap();
        assert_eq!(timeline.midi_start(), 0);
        assert_eq!(plan.at(0).position, CuePosition::Upcoming);
        assert_eq!(plan.at(frame(&song, 240)).position, CuePosition::Current);
    }

    #[test]
    fn wide_unisons_and_same_frame_onsets_keep_every_physical_pitch() {
        let mut song = song();
        let first = song.notes[0].clone();
        song.notes = (36..=96)
            .chain([36, 96])
            .map(|pitch| Note {
                pitch,
                ..first.clone()
            })
            .collect();
        // Distinct Guide groups can still refer to one observable frame.
        song.notes.last_mut().unwrap().start_us = 1;
        let timeline = Timeline::from_midi(&song, 44_100, 0).unwrap();
        let plan = ContinuousCuePlan::prepare(&song, Mapping::Virtual, timeline).unwrap();
        let cue = plan.at(0);
        assert_eq!((cue.ordinal, cue.total), (0, 1));
        assert_eq!(
            cue.keys().collect::<Vec<_>>(),
            (36..=96).collect::<Vec<_>>()
        );
        assert!(ContinuousCuePlan::prepare(&song, Mapping::Studio, timeline).is_err());
        assert!(std::mem::size_of::<ContinuousCue>() <= 40);
    }

    #[test]
    fn invalid_timeline_note_end_and_note_limit_are_rejected() {
        let mut song = song();
        let timeline = Timeline::from_midi(&song, 44_100, 0).unwrap();
        let mismatch = Timeline::new(timeline.midi_frames() + 1, 44_100, 0).unwrap();
        assert!(ContinuousCuePlan::prepare(&song, Mapping::Virtual, mismatch).is_err());
        song.notes[0].end_tick = song.duration_ticks + 1;
        assert!(ContinuousCuePlan::prepare(&song, Mapping::Virtual, timeline).is_err());
        song.notes[0].end_tick = song.notes[0].start_tick;
        song.notes[1].end_tick = song.notes[1].start_tick;
        let plan = ContinuousCuePlan::prepare(&song, Mapping::Virtual, timeline).unwrap();
        assert_eq!(plan.at(0).position, CuePosition::Current);
        assert_eq!(plan.at(1).position, CuePosition::Upcoming);
        song.notes = vec![song.notes[0].clone(); pianino_midi::MAX_NOTES + 1];
        assert!(ContinuousCuePlan::prepare(&song, Mapping::Virtual, timeline).is_err());
    }
}
