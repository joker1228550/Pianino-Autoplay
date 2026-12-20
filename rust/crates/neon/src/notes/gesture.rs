//! A pointer gesture is measured against one immutable applied project.
//! Motion only computes a bounded relative operation; projection happens
//! when the existing editor accepts the pending operation, not per pixel.
use super::Batch;
use pianino_midi::{Edit, NoteId, Project, project_file::pending::BatchEdit};
use std::collections::BTreeSet;

const STALE: &str = "Партия изменилась. Начните перетаскивание заново.";
const BOUNDS: &str = "Перетаскивание выходит за диапазон нот или времени.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Move,
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    pub ticks: u32,
    pub strength: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    operation: BatchEdit,
    delta_ticks: i64,
    semitones: i16,
    pub start: u64,
    pub end: u64,
    pub pitch: u8,
}
impl Preview {
    pub fn operation(&self) -> &BatchEdit {
        &self.operation
    }
}

/// Bounds are intersected once. Even a large selection needs constant work
/// while the pointer moves, and rejected updates cannot alter the base.
pub struct Gesture {
    origin: Project,
    ids: Vec<NoteId>,
    anchor: NoteId,
    kind: Kind,
    grid: Grid,
    start: u64,
    end: u64,
    pitch: u8,
    time_low: i128,
    time_high: i128,
    pitch_low: i16,
    pitch_high: i16,
}

impl Gesture {
    pub fn new(
        project: &Project,
        ids: &[NoteId],
        anchor: NoteId,
        kind: Kind,
        grid: Grid,
    ) -> Result<Self, &'static str> {
        if ids.is_empty() || ids.len() > pianino_midi::MAX_NOTES {
            return Err("Выберите ноты для перетаскивания.");
        }
        if grid.strength > 100 || grid.ticks == 0 {
            return Err("Проверьте шаг сетки и силу привязки.");
        }
        let unique: BTreeSet<_> = ids.iter().copied().collect();
        if unique.len() != ids.len() || !unique.contains(&anchor) {
            return Err("Проверьте состав выбранных нот.");
        }
        let mut time_low = i128::from(i32::MIN);
        let mut time_high = i128::from(i32::MAX);
        let (mut pitch_low, mut pitch_high) = (-73i16, 73i16);
        for &id in &unique {
            let info = project.info(id).ok_or(STALE)?;
            let note = &info.edited;
            if info.index.is_none() || note.end_tick <= note.start_tick {
                return Err("Перетаскивание доступно для нот с ненулевой длиной в партии.");
            }
            let edit = project.edit(id);
            let length = i128::from(note.end_tick - note.start_tick);
            match kind {
                Kind::Move => {
                    time_low = time_low.max(-i128::from(note.start_tick));
                    time_high = time_high.min(i128::from(u64::MAX - note.end_tick));
                }
                Kind::Start => {
                    time_low = time_low.max(-i128::from(note.start_tick));
                    time_high = time_high.min(length - 1);
                    // The shared batch format stores the opposite length delta.
                    time_low = time_low.max(-i128::from(i32::MAX));
                }
                Kind::End => {
                    time_low = time_low.max(1 - length);
                    time_high = time_high.min(i128::from(u64::MAX - note.end_tick));
                }
            }
            if kind != Kind::End {
                time_low = time_low.max(i128::from(i64::MIN) - i128::from(edit.offset));
                time_high = time_high.min(i128::from(i64::MAX) - i128::from(edit.offset));
            }
            pitch_low = pitch_low
                .max(-i16::from(note.pitch))
                .max(-36 - i16::from(edit.transpose));
            pitch_high = pitch_high
                .min(127 - i16::from(note.pitch))
                .min(36 - i16::from(edit.transpose));
        }
        let note = &project.info(anchor).ok_or(STALE)?.edited;
        Ok(Self {
            origin: project.clone(),
            ids: unique.into_iter().collect(),
            anchor,
            kind,
            grid,
            start: note.start_tick,
            end: note.end_tick,
            pitch: note.pitch,
            time_low,
            time_high,
            pitch_low,
            pitch_high,
        })
    }

    pub fn ids(&self) -> &[NoteId] {
        &self.ids
    }

    pub fn anchor(&self) -> NoteId {
        self.anchor
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn current(&self, project: &Project) -> bool {
        self.origin.shares_snapshot(project)
    }

    pub fn preview(&self, delta_ticks: i64, semitones: i16) -> Result<Preview, &'static str> {
        if self.kind != Kind::Move && semitones != 0 {
            return Err("Для изменения границы сохраните высоту ноты.");
        }
        let anchor_tick = if self.kind == Kind::End {
            self.end
        } else {
            self.start
        };
        let target =
            u64::try_from(i128::from(anchor_tick) + i128::from(delta_ticks)).map_err(|_| BOUNDS)?;
        let snapped = Edit {
            grid: self.grid.ticks,
            strength: self.grid.strength,
            ..Edit::default()
        }
        .position(target)?;
        let delta = i128::from(snapped) - i128::from(anchor_tick);
        if !(self.time_low..=self.time_high).contains(&delta)
            || !(self.pitch_low..=self.pitch_high).contains(&semitones)
        {
            return Err(BOUNDS);
        }
        let shift = i32::try_from(delta).map_err(|_| BOUNDS)?;
        let (offset, length) = match self.kind {
            Kind::Move => (shift, 0),
            Kind::Start => (shift, shift.checked_neg().ok_or(BOUNDS)?),
            Kind::End => (0, shift),
        };
        let start =
            u64::try_from(i128::from(self.start) + i128::from(offset)).map_err(|_| BOUNDS)?;
        let end = u64::try_from(i128::from(self.end) + i128::from(offset) + i128::from(length))
            .map_err(|_| BOUNDS)?;
        let pitch = u8::try_from(i16::from(self.pitch) + semitones).map_err(|_| BOUNDS)?;
        Ok(Preview {
            operation: BatchEdit {
                offset,
                length,
                transpose: semitones,
                ..BatchEdit::default()
            },
            delta_ticks,
            semitones,
            start,
            end,
            pitch,
        })
    }

    /// The existing Batch implementation validates the complete projection
    /// and records exactly one ordinary Project undo step.
    pub fn candidate(&self, current: &Project, preview: &Preview) -> Result<Project, &'static str> {
        if !self.current(current)
            || self.preview(preview.delta_ticks, preview.semitones)? != *preview
        {
            return Err(STALE);
        }
        Batch::restore(preview.operation.clone()).apply(current, &self.ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        // PPQ480, attacks at510/630, different channels; both end at1110.
        let events: &[u8] = &[
            0x83, 0x7e, 0x90, 60, 90, 120, 0x91, 64, 80, 0x83, 0x60, 0x80, 60, 0, 0, 0x81, 64, 0,
            0, 0xff, 0x2f, 0,
        ];
        let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
        bytes.extend_from_slice(&(events.len() as u32).to_be_bytes());
        bytes.extend_from_slice(events);
        Project::open(&bytes).unwrap()
    }

    fn gesture(project: &Project, kind: Kind, strength: u8) -> Gesture {
        Gesture::new(
            project,
            project.ids(),
            project.ids()[0],
            kind,
            Grid {
                ticks: 120,
                strength,
            },
        )
        .unwrap()
    }

    #[test]
    fn grid_is_resolved_from_the_immutable_target_without_rounding_accumulation() {
        let base = project();
        for (strength, expected) in [(0, 510), (50, 495), (100, 480)] {
            let g = gesture(&base, Kind::Move, strength);
            let first = g.preview(0, 0).unwrap();
            assert_eq!(first.start, expected);
            let far = g.preview(500, 12).unwrap();
            assert_ne!(far, first);
            assert_eq!(g.preview(0, 0).unwrap(), first);
            let next = g.candidate(&base, &first).unwrap();
            assert_eq!(
                next.song().notes[1].start_tick - next.song().notes[0].start_tick,
                120
            );
            assert!(base.edits().is_empty());
        }
    }

    #[test]
    fn one_selection_move_is_one_undo_and_redo_with_original_bytes_untouched() {
        let base = project();
        let g = gesture(&base, Kind::Move, 0);
        let preview = g.preview(17, -2).unwrap();
        let mut next = g.candidate(&base, &preview).unwrap();
        let changed = next.song().clone();
        assert_eq!(next.revision(), base.revision() + 1);
        assert_eq!(next.edits().len(), 2);
        assert_eq!(next.bytes(), base.bytes());
        assert!(next.undo().unwrap());
        assert_eq!(next.song(), base.song());
        assert!(!next.can_undo());
        assert!(next.redo().unwrap());
        assert_eq!(next.song(), &changed);
    }

    #[test]
    fn start_and_end_resize_keep_opposite_boundary_and_reject_zero_length() {
        let base = project();
        let g = gesture(&base, Kind::Start, 0);
        let p = g.preview(80, 0).unwrap();
        let next = g.candidate(&base, &p).unwrap();
        for (old, new) in base.song().notes.iter().zip(&next.song().notes) {
            assert_eq!(new.start_tick, old.start_tick + 80);
            assert_eq!(new.end_tick, old.end_tick);
        }
        assert!(g.preview(480, 0).is_err());
        let g = gesture(&base, Kind::End, 0);
        let p = g.preview(-40, 0).unwrap();
        let next = g.candidate(&base, &p).unwrap();
        for (old, new) in base.song().notes.iter().zip(&next.song().notes) {
            assert_eq!(new.start_tick, old.start_tick);
            assert_eq!(new.end_tick, old.end_tick - 40);
        }
        assert!(g.preview(-480, 0).is_err());
        assert!(g.preview(0, 1).is_err());
    }

    #[test]
    fn stale_project_reopened_archive_duplicates_and_invalid_selection_are_refused() {
        let base = project();
        let ids = base.ids();
        let grid = Grid {
            ticks: 120,
            strength: 0,
        };
        assert!(Gesture::new(&base, &[ids[0], ids[0]], ids[0], Kind::Move, grid).is_err());
        assert!(Gesture::new(&base, &ids[1..], ids[0], Kind::Move, grid).is_err());
        let missing = NoteId {
            track: 99,
            ordinal: 99,
        };
        assert!(Gesture::new(&base, &[missing], missing, Kind::Move, grid).is_err());
        let g = gesture(&base, Kind::Move, 0);
        let preview = g.preview(10, 0).unwrap();
        assert!(
            g.candidate(&Project::open(base.bytes()).unwrap(), &preview)
                .is_err()
        );
        let changed = g.candidate(&base, &preview).unwrap();
        assert!(g.candidate(&changed, &preview).is_err());
        assert!(g.preview(-511, 0).is_err());
        assert!(g.preview(i64::MAX, 0).is_err());
        assert!(g.preview(0, 37).is_err());
        assert_eq!(g.anchor(), ids[0]);
        assert_eq!(g.ids(), ids);
        assert_eq!(g.kind(), Kind::Move);
    }

    #[test]
    fn divergent_sibling_clones_with_equal_revision_are_not_the_same_snapshot() {
        let base = project();
        let mut left = base.clone();
        let mut right = base.clone();
        left.set(&[(
            base.ids()[0],
            Edit {
                velocity: Some(80),
                ..Edit::default()
            },
        )])
        .unwrap();
        right
            .set(&[(
                base.ids()[0],
                Edit {
                    velocity: Some(70),
                    ..Edit::default()
                },
            )])
            .unwrap();
        assert_eq!(left.revision(), right.revision());
        let g = gesture(&left, Kind::Move, 0);
        let preview = g.preview(20, 0).unwrap();
        assert!(!g.current(&right));
        assert!(g.candidate(&right, &preview).is_err());
        assert!(g.candidate(&left.clone(), &preview).is_ok());
    }
}
