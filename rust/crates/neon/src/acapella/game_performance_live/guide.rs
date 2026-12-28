//! Immutable Human-only onset guidance. The only position input is the
//! committed source frame returned by the child; this index owns no timer,
//! physical state, scoring history or command authority.
use crate::acapella::continuous_cue::CuePosition;
use pianino_assist::{Level, Owner};
use pianino_preview::{
    RATE,
    practice::{PreparedGameFixed, Session},
};

use crate::acapella::input::game_supervisor::performance::Progress;

const BAD: &str = "Подсказки не соответствуют подготовленной игровой партии.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cue {
    pub position: CuePosition,
    pub ordinal: usize,
    pub total: usize,
    pub(crate) pitches: u64,
    pub(crate) onset: u64,
    pub(crate) end: u64,
}
impl Cue {
    pub fn keys(self) -> impl Iterator<Item = u8> {
        (36..=96).filter(move |pitch| self.pitches & (1u64 << (pitch - 36)) != 0)
    }
}

#[derive(Clone)]
struct Group {
    onset: u64,
    end: u64,
    pitches: u64,
}

#[derive(Clone)]
struct Note {
    onset: u64,
    end: u64,
    pitch: u8,
}

#[derive(Clone)]
struct Phrase {
    range: std::ops::Range<usize>,
    masks: [Vec<bool>; 5],
}

pub struct Guide {
    duration: u64,
    adaptive: bool,
    notes: Vec<Note>,
    phrases: Vec<Phrase>,
    levels: Vec<Level>,
    levels_observed: bool,
    mask: Vec<bool>,
    groups: Vec<Group>,
}
impl Clone for Guide {
    fn clone(&self) -> Self {
        // Cloning a preparation preserves the reusable group's capacity.
        // A Vec clone alone would shrink it to the initial Human part.
        let mut groups = Vec::with_capacity(self.groups.capacity());
        groups.extend_from_slice(&self.groups);
        Self {
            duration: self.duration,
            adaptive: self.adaptive,
            notes: self.notes.clone(),
            phrases: self.phrases.clone(),
            levels: self.levels.clone(),
            levels_observed: self.levels_observed,
            mask: self.mask.clone(),
            groups,
        }
    }
}
impl Guide {
    /// Consume the existing checked fixed assignment. This never recomputes
    /// difficulty, moves a Program note to Human or retimes the score.
    pub fn prepare(prepared: &PreparedGameFixed) -> Result<Self, &'static str> {
        let fixed = prepared.plan();
        let mut notes = Vec::new();
        let mut mask = Vec::new();
        let note_count = fixed.source().notes().len();
        notes.try_reserve_exact(note_count).map_err(|_| BAD)?;
        mask.try_reserve_exact(note_count).map_err(|_| BAD)?;
        for (note, owner) in fixed.source().notes().iter().zip(fixed.part().owners()) {
            let frame = |us| -> Result<u64, &'static str> {
                u64::try_from((u128::from(us) * u128::from(RATE)).div_ceil(1_000_000))
                    .map_err(|_| BAD)
            };
            let onset = frame(note.start_us)?;
            let end = frame(note.end_us)?;
            if !(36..=96).contains(&note.pitch)
                || onset >= end
                || end > prepared.source_duration_frames()
            {
                return Err(BAD);
            }
            notes.push(Note {
                onset,
                end,
                pitch: note.pitch,
            });
            mask.push(*owner == Owner::Human);
        }
        // Every later Human assignment is a subset of these folded notes.
        // Reserve the bound during preparation, before the output owner arms.
        let mut groups = Vec::new();
        groups.try_reserve_exact(notes.len()).map_err(|_| BAD)?;
        Self::refill_groups(&mut groups, &notes, &mask)?;
        if groups.is_empty() || prepared.source_duration_frames() == 0 {
            return Err(BAD);
        }
        let mut phrases = Vec::new();
        if let Some(adaptive) = prepared.adaptive_plan() {
            for index in 0..adaptive.phrase_count() {
                let initial = adaptive.phrase(index, Level::Beginner).ok_or(BAD)?;
                let range = initial.range();
                let mut masks = Vec::with_capacity(5);
                for level in Level::ALL {
                    let variant = adaptive.phrase(index, level).ok_or(BAD)?;
                    if variant.range() != range
                        || range.end > notes.len()
                        || variant.owners().len() != range.len()
                    {
                        return Err(BAD);
                    }
                    masks.push(
                        variant
                            .owners()
                            .iter()
                            .map(|owner| *owner == Owner::Human)
                            .collect(),
                    );
                }
                phrases.push(Phrase {
                    range,
                    masks: masks.try_into().map_err(|_| BAD)?,
                });
            }
        }
        let mut levels = Vec::new();
        levels.try_reserve_exact(phrases.len()).map_err(|_| BAD)?;
        levels.resize(phrases.len(), Level::Beginner);
        Ok(Self {
            duration: prepared.source_duration_frames(),
            adaptive: prepared.is_adaptive(),
            notes,
            phrases,
            levels,
            levels_observed: false,
            mask,
            groups,
        })
    }

    fn refill_groups(
        groups: &mut Vec<Group>,
        notes: &[Note],
        mask: &[bool],
    ) -> Result<(), &'static str> {
        if notes.len() != mask.len() || groups.capacity() < notes.len() {
            return Err(BAD);
        }
        groups.clear();
        for (note, &human) in notes.iter().zip(mask) {
            if !human {
                continue;
            }
            let Note { onset, end, pitch } = *note;
            let pitch = 1u64 << (pitch - 36);
            if let Some(prior) = groups.last_mut() {
                if onset < prior.onset {
                    return Err(BAD);
                }
                if onset == prior.onset {
                    prior.end = prior.end.max(end);
                    prior.pitches |= pitch;
                    continue;
                }
            }
            groups.push(Group {
                onset,
                end,
                pitches: pitch,
            });
        }
        Ok(())
    }

    pub fn at(&self, committed_frame: Option<i64>) -> Option<Cue> {
        // An initial adaptive mask does not own future notes. Only the
        // independent child may publish a cue from its admitted Session.
        if self.adaptive {
            return None;
        }
        self.at_admitted(committed_frame, self.duration)
    }

    pub(crate) fn observe(
        &mut self,
        session: &Session,
    ) -> Result<(u64, Option<Cue>), &'static str> {
        let horizon = if self.adaptive {
            let levels = session.game_phrase_levels().ok_or(BAD)?;
            if !self.levels_observed || self.levels != levels {
                // Session exposes levels for its already committed phrases.
                // Apply those exact admitted variants to folded target order;
                // Session.assigned() is in original MIDI order and may have
                // more rows because of unisons.
                if levels.len() != self.phrases.len() || levels.len() != self.levels.len() {
                    return Err(BAD);
                }
                self.mask.fill(false);
                for (phrase, level) in self.phrases.iter().zip(levels) {
                    self.mask[phrase.range.clone()].copy_from_slice(&phrase.masks[*level as usize]);
                }
                Self::refill_groups(&mut self.groups, &self.notes, &self.mask)?;
                self.levels.copy_from_slice(levels);
                self.levels_observed = true;
            }
            session.game_frozen_until_frame().min(self.duration)
        } else {
            self.duration
        };
        Ok((
            horizon,
            self.at_admitted(session.committed_source_frame(), horizon),
        ))
    }

    /// Consume an observation after the pipe admitted its generation and
    /// source frame. Never guess an adaptive mask from the preview or a UI
    /// wall clock; absent child guidance stays absent.
    pub fn from_progress(&self, progress: Option<Progress>) -> Result<Option<Cue>, &'static str> {
        let Some(progress) = progress else {
            return Ok(None);
        };
        let Some(cue) = progress.guide_cue() else {
            return Ok(if self.adaptive {
                None
            } else {
                self.at(progress.musical_frame())
            });
        };
        if !self.adaptive {
            return if self.at(progress.musical_frame()) == Some(cue) {
                Ok(Some(cue))
            } else {
                Err(BAD)
            };
        }
        if cue.pitches != 0 {
            let matching = self.notes.iter().filter(|note| note.onset == cue.onset);
            let (possible, end) = matching.fold((0, 0), |(mask, end), note| {
                let bit = 1u64 << (note.pitch - 36);
                (
                    mask | bit,
                    if cue.pitches & bit != 0 {
                        end.max(note.end)
                    } else {
                        end
                    },
                )
            });
            if cue.pitches & !possible != 0 || cue.end != end {
                return Err(BAD);
            }
        }
        Ok(Some(cue))
    }

    fn at_admitted(&self, committed_frame: Option<i64>, horizon: u64) -> Option<Cue> {
        let frame = committed_frame?;
        let total = self.groups.len();
        let cue = |position, ordinal, group: Option<&Group>| {
            Some(Cue {
                position,
                ordinal,
                total,
                pitches: group.map_or(0, |g| g.pitches),
                onset: group.map_or(0, |g| g.onset),
                end: group.map_or(0, |g| g.end),
            })
        };
        if frame < 0 {
            let first = self.groups.first().filter(|first| first.onset < horizon)?;
            return cue(CuePosition::BeforeMidi, 0, Some(first));
        }
        let frame = frame as u64;
        if frame >= self.duration {
            return cue(CuePosition::Completed, total, None);
        }
        let next = self.groups.partition_point(|group| group.onset <= frame);
        if next != 0 {
            let current = &self.groups[next - 1];
            if frame < current.end {
                return cue(CuePosition::Current, next - 1, Some(current));
            }
        }
        if let Some(next_group) = self.groups.get(next).filter(|group| group.onset < horizon) {
            cue(CuePosition::Upcoming, next, Some(next_group))
        } else {
            cue(CuePosition::Rest, next, None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::game_clock::tests::fixture_complete;

    #[test]
    fn only_the_existing_human_mask_reaches_the_guide() {
        for human_bass in [true, false] {
            let (_, _, prepared) = fixture_complete(0., human_bass, 1000, false);
            let guide = Guide::prepare(&prepared).unwrap();
            assert_eq!(guide.at(None), None);
            let first = guide.at(Some(-1)).unwrap();
            assert_eq!(first.position, CuePosition::BeforeMidi);
            assert_eq!(
                first.keys().collect::<Vec<_>>(),
                [if human_bass { 36 } else { 60 }]
            );
            assert_eq!(first.total, 1);
            assert_eq!(guide.at(Some(-1)), Some(first));
            let onset = if human_bass { 0 } else { 207_270 };
            assert_eq!(
                guide.at(Some(onset)).unwrap().position,
                CuePosition::Current
            );
            let rest = guide
                .at(Some(prepared.source_duration_frames() as i64 - 1))
                .unwrap();
            assert_eq!(rest.position, CuePosition::Rest);
            assert_eq!(rest.keys().count(), 0);
            let end = guide
                .at(Some(prepared.source_duration_frames() as i64))
                .unwrap();
            assert_eq!(end.position, CuePosition::Completed);
            assert_eq!(end.keys().count(), 0);
            // Reading an earlier observation has no mutable cursor and
            // never changes the existing take or awards musical progress.
            assert_eq!(guide.at(Some(-1)), Some(first));
        }
    }

    #[test]
    fn adaptive_observation_reuses_reserved_buffers_and_preserves_shown_cues() {
        use crate::keys::Mapping;
        use pianino_midi::Project;
        use std::sync::atomic::AtomicBool;
        let project = Project::new(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/p09/assist-adaptive-exercise.mid"
        )))
        .unwrap();
        let mut session =
            Session::new_virtual_adaptive(project.song(), "medium", 100, None).unwrap();
        let prepared = session
            .prepare_game_adaptive_virtual(
                project.song(),
                &Mapping::Virtual.preparation(),
                (0., 0),
                &AtomicBool::new(false),
            )
            .unwrap();
        session
            .stage_prepared_game_timing(&prepared, project.song(), (0., 0))
            .unwrap();
        // A cloned preparation has the same pre-ARM capacity guarantee.
        let mut guide = Guide::prepare(&prepared).unwrap().clone();
        assert!(guide.groups.capacity() >= guide.notes.len());
        let buffers = |guide: &Guide| {
            (
                (guide.mask.as_ptr(), guide.mask.capacity()),
                (guide.levels.as_ptr(), guide.levels.capacity()),
                (guide.groups.as_ptr(), guide.groups.capacity()),
            )
        };
        let reserved = buffers(&guide);
        let signature = |cue: Cue| (cue.position, cue.ordinal, cue.pitches, cue.onset, cue.end);
        let mut shown = Vec::new();
        let mut changes = 0;
        for ms in (0..project.song().duration_us / 1000).step_by(10) {
            let frame = ms * u64::from(RATE) / 1000;
            session.advance(frame, frame).unwrap();
            let changed =
                guide.levels_observed && guide.levels != session.game_phrase_levels().unwrap();
            let (horizon, cue) = guide.observe(&session).unwrap();
            assert_eq!(
                buffers(&guide),
                reserved,
                "the armed observation reallocated a buffer"
            );
            if changed {
                changes += 1;
                for &(old_frame, old_horizon, old_cue) in &shown {
                    let retained = guide.at_admitted(Some(old_frame), old_horizon).unwrap();
                    assert_eq!(
                        signature(retained),
                        old_cue,
                        "future adaptation rewrote a previously shown Human cue"
                    );
                }
            }
            if let Some(cue) = cue.filter(|cue| cue.pitches != 0) {
                shown.push((frame as i64, horizon, signature(cue)));
            }
        }
        assert!(changes > 0 && !shown.is_empty());
    }
}
