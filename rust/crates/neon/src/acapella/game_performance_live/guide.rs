//! Immutable Human-only onset guidance. The only position input is the
//! committed source frame returned by the child; this index owns no timer,
//! physical state, scoring history or command authority.
use crate::acapella::continuous_cue::CuePosition;
use pianino_assist::Owner;
use pianino_preview::{RATE, practice::PreparedGameFixed};

const BAD: &str = "Подсказки не соответствуют подготовленной игровой партии.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cue {
    pub position: CuePosition,
    pub ordinal: usize,
    pub total: usize,
    pitches: u64,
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
pub struct Guide {
    duration: u64,
    groups: Vec<Group>,
}
impl Guide {
    /// Consume the existing checked fixed assignment. This never recomputes
    /// difficulty, moves a Program note to Human or retimes the score.
    pub fn prepare(prepared: &PreparedGameFixed) -> Result<Self, &'static str> {
        let fixed = prepared.plan();
        let mut groups: Vec<Group> = Vec::new();
        for (note, owner) in fixed.source().notes().iter().zip(fixed.part().owners()) {
            if *owner != Owner::Human {
                continue;
            }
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
            let pitch = 1u64 << (note.pitch - 36);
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
            groups.try_reserve(1).map_err(|_| BAD)?;
            groups.push(Group {
                onset,
                end,
                pitches: pitch,
            });
        }
        if groups.is_empty() || prepared.source_duration_frames() == 0 {
            return Err(BAD);
        }
        Ok(Self {
            duration: prepared.source_duration_frames(),
            groups,
        })
    }

    pub fn at(&self, committed_frame: Option<i64>) -> Option<Cue> {
        let frame = committed_frame?;
        let total = self.groups.len();
        let cue = |position, ordinal, pitches| {
            Some(Cue {
                position,
                ordinal,
                total,
                pitches,
            })
        };
        if frame < 0 {
            return cue(CuePosition::BeforeMidi, 0, self.groups[0].pitches);
        }
        let frame = frame as u64;
        if frame >= self.duration {
            return cue(CuePosition::Completed, total, 0);
        }
        let next = self.groups.partition_point(|group| group.onset <= frame);
        if next != 0 {
            let current = &self.groups[next - 1];
            if frame < current.end {
                return cue(CuePosition::Current, next - 1, current.pitches);
            }
        }
        if let Some(next_group) = self.groups.get(next) {
            cue(CuePosition::Upcoming, next, next_group.pitches)
        } else {
            cue(CuePosition::Rest, total, 0)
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
}
