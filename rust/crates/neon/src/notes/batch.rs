//! One relative operation over stable source IDs. Keep the controls separate
//! from the projection, so previews never become inputs to later previews.
use pianino_midi::{Edit, NoteId, Project};

#[derive(Clone, Debug, Default)]
pub struct Batch {
    strength: u8,
    grid: Option<u32>,
    velocity: i16,
    length: i32,
    offset: i32,
    transpose: i16,
    included: Option<bool>,
    free: Option<bool>,
}

const TIME: &str = "Проверьте смещение и длительность выбранных нот";

impl Batch {
    pub(super) fn snapshot(&self) -> pianino_midi::project_file::pending::BatchEdit {
        pianino_midi::project_file::pending::BatchEdit {
            strength: self.strength,
            grid: self.grid,
            velocity: self.velocity,
            length: self.length,
            offset: self.offset,
            transpose: self.transpose,
            included: self.included,
            free: self.free,
        }
    }

    pub(super) fn restore(edit: pianino_midi::project_file::pending::BatchEdit) -> Self {
        Self {
            strength: edit.strength,
            grid: edit.grid,
            velocity: edit.velocity,
            length: edit.length,
            offset: edit.offset,
            transpose: edit.transpose,
            included: edit.included,
            free: edit.free,
        }
    }

    fn grid(&self, ppq: u16) -> u32 {
        self.grid.unwrap_or_else(|| u32::from(ppq).div_ceil(4))
    }

    pub fn dirty(&self) -> bool {
        self.strength != 0
            || self.velocity != 0
            || self.length != 0
            || self.offset != 0
            || self.transpose != 0
            || self.included.is_some()
            || self.free.is_some()
    }

    pub fn adjust(&mut self, field: usize, up: bool, ppq: u16) {
        let step: i16 = if up { 1 } else { -1 };
        // Either direction cycles through both choices and the untouched state.
        let cycle = |v| match v {
            None => Some(up),
            Some(b) if b == up => Some(!up),
            _ => None,
        };
        match field {
            0 => self.strength = (i16::from(self.strength) + step * 5).clamp(0, 100) as u8,
            1 => {
                let q = u32::from(ppq);
                let choices = [
                    1,
                    q.div_ceil(16),
                    q.div_ceil(8),
                    q.div_ceil(6),
                    q.div_ceil(4),
                    q.div_ceil(3),
                    q.div_ceil(2),
                    q,
                    q * 2,
                    q * 4,
                ];
                let current = self.grid(ppq);
                let next = if up {
                    choices.into_iter().find(|&x| x > current)
                } else {
                    choices.into_iter().rev().find(|&x| x < current)
                };
                self.grid = Some(next.unwrap_or(current));
            }
            2 => self.velocity = (self.velocity + step).clamp(-127, 127),
            3 => self.length = self.length.saturating_add(i32::from(step)),
            4 => self.offset = self.offset.saturating_add(i32::from(step)),
            5 => self.transpose = (self.transpose + step).clamp(-73, 73),
            6 => self.included = cycle(self.included),
            7 => self.free = cycle(self.free),
            _ => {}
        }
    }

    pub fn value(&self, field: usize, ppq: u16) -> String {
        match field {
            0 => format!("{}%", self.strength),
            1 => format!("{} тик.", self.grid(ppq)),
            2 => format!("{:+}", self.velocity),
            3 => format!("{:+} тик.", self.length),
            4 => format!("{:+} тик.", self.offset),
            5 => format!("{:+} пт.", self.transpose),
            6 => self
                .included
                .map_or("Оставить", |b| if b { "Да" } else { "Нет" })
                .into(),
            7 => self
                .free
                .map_or("Оставить", |b| {
                    if b {
                        "Свободный"
                    } else {
                        "По сетке"
                    }
                })
                .into(),
            _ => String::new(),
        }
    }

    fn edit(&self, project: &Project, id: NoteId) -> Result<Edit, &'static str> {
        let info = project.info(id).ok_or("Выбранная нота не найдена")?;
        let n = &info.edited;
        let mut e = project.edit(id);
        if self.velocity != 0 {
            let v = i16::from(n.velocity) + self.velocity;
            if !(1..=127).contains(&v) {
                return Err("Сила нажатия каждой ноты должна быть от 1 до 127");
            }
            e.velocity = Some(v as u8);
        }
        if self.length != 0 {
            let ticks = (n.end_tick - n.start_tick)
                .checked_add_signed(i64::from(self.length))
                .filter(|&v| v > 0)
                .ok_or("Длина каждой ноты должна быть не меньше одного тика")?;
            e.length = Some(ticks);
        }
        if self.transpose != 0 {
            let shift = i16::from(e.transpose) + self.transpose;
            if !(-36..=36).contains(&shift)
                || !(0..=127).contains(&(i16::from(n.pitch) + self.transpose))
            {
                return Err("Перенос выходит за пределы трёх октав или диапазона MIDI");
            }
            e.transpose = shift as i8;
        }
        if let Some(included) = self.included {
            e.excluded = !included;
        }

        let free = self.free.unwrap_or(e.free);
        let snap = self.strength != 0 && !free;
        if snap || free != e.free {
            e.free = free;
            // Edit::position uses the earlier tick on ties. Evaluate the
            // new grid on this operation's input, then compensate for the
            // project format, which always evaluates it on the raw source.
            let mut target = n.start_tick;
            e.offset = 0;
            if snap {
                e.strength = self.strength;
                e.grid = self.grid(project.original().ppq);
                target = e.position(n.start_tick)?;
            }
            let raw = project.original().notes[info.original].start_tick;
            e.offset = i64::try_from(i128::from(target) - i128::from(e.position(raw)?))
                .map_err(|_| TIME)?;
        }
        e.offset = e.offset.checked_add(i64::from(self.offset)).ok_or(TIME)?;
        Ok(e)
    }

    pub fn apply(&self, project: &Project, ids: &[NoteId]) -> Result<Project, &'static str> {
        if ids.is_empty() {
            return Err("Выберите ноты для правки");
        }
        if ids.len() > project.ids().len() {
            return Err("Проверьте список выбранных нот");
        }
        let mut updates = Vec::with_capacity(ids.len());
        for &id in ids {
            updates.push((id, self.edit(project, id)?));
        }
        let mut next = project.clone();
        next.set(&updates)?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Project {
        // At 40 PPQ the default grid is 10 ticks. Starts at 5, 16 and 48.
        let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x28MTrk\0\0\0\x1c".to_vec();
        bytes.extend([
            5, 144, 60, 70, 5, 128, 60, 40, 6, 144, 67, 90, 8, 128, 67, 45, 24, 144, 72, 127, 1,
            128, 72, 50, 0, 255, 47, 0,
        ]);
        Project::new(&bytes).unwrap()
    }

    #[test]
    fn deltas_preserve_previous_edits_dynamics_and_distinct_releases() {
        let mut p = sample();
        let (a, b, c) = (p.ids()[0], p.ids()[1], p.ids()[2]);
        p.set(&[(
            b,
            Edit {
                velocity: Some(87),
                length: Some(9),
                offset: 2,
                transpose: -1,
                ..Default::default()
            },
        )])
        .unwrap();
        let mut batch = Batch::default();
        for k in 2..=5 {
            batch.adjust(k, true, 40)
        }
        let mut next = batch.apply(&p, &[b, a]).unwrap();
        let n = &next.info(a).unwrap().edited;
        assert_eq!(
            (
                n.velocity,
                n.start_tick,
                n.end_tick,
                n.pitch,
                n.release_velocity
            ),
            (71, 6, 12, 61, 40)
        );
        let n = &next.info(b).unwrap().edited;
        assert_eq!(
            (
                n.velocity,
                n.start_tick,
                n.end_tick,
                n.pitch,
                n.release_velocity
            ),
            (88, 19, 29, 67, 45)
        );
        assert_eq!(next.info(c), p.info(c));
        assert_eq!(next.revision(), p.revision() + 1);
        let changed = next.song().clone();
        assert!(next.undo().unwrap());
        assert_eq!(next.song(), p.song());
        assert_eq!(next.edits(), p.edits());
        assert!(next.redo().unwrap());
        assert_eq!(next.song(), &changed);
    }

    #[test]
    fn a_bad_last_note_never_changes_the_valid_prefix_or_consumes_redo() {
        let mut p = sample();
        let (a, b, c) = (p.ids()[0], p.ids()[1], p.ids()[2]);
        p.set(&[(
            b,
            Edit {
                transpose: 36,
                ..Default::default()
            },
        )])
        .unwrap();
        p.set(&[(
            c,
            Edit {
                free: true,
                ..Default::default()
            },
        )])
        .unwrap();
        p.undo().unwrap();
        let revision = p.revision();
        for (field, up, last) in [(2, true, c), (3, false, c), (5, true, b)] {
            let mut batch = Batch::default();
            batch.adjust(field, up, 40);
            assert!(batch.apply(&p, &[a, last]).is_err());
        }
        let mut batch = Batch::default();
        for _ in 0..6 {
            batch.adjust(4, false, 40);
        }
        assert!(batch.apply(&p, &[b, a]).is_err());
        for ids in [
            &[][..],
            &[b, b],
            &[
                b,
                NoteId {
                    track: 5,
                    ordinal: 0,
                },
            ],
        ] {
            assert!(batch.apply(&p, ids).is_err());
        }
        assert_eq!(p.revision(), revision);
        assert_eq!(p.edit(a), Edit::default());
        assert!(p.redo().unwrap());
        assert!(p.edit(c).free);
    }

    #[test]
    fn grid_restarts_from_the_opening_position_and_respects_both_kinds_of_tie() {
        let mut p = sample();
        let (a, b, c) = (p.ids()[0], p.ids()[1], p.ids()[2]);
        // Previous grid puts note b at 15, manual offset moves it to 17.
        p.set(&[
            (
                b,
                Edit {
                    grid: 5,
                    strength: 100,
                    offset: 2,
                    ..Default::default()
                },
            ),
            (
                c,
                Edit {
                    free: true,
                    ..Default::default()
                },
            ),
        ])
        .unwrap();
        let at = |p: &Project, id| p.info(id).unwrap().edited.start_tick;
        assert_eq!(at(&p, b), 17);
        let mut batch = Batch::default();
        assert_eq!(batch.value(1, 40), "10 тик.");
        for _ in 0..10 {
            batch.adjust(0, true, 40);
        }
        let half = batch.apply(&p, p.ids()).unwrap();
        assert_eq!((at(&half, a), at(&half, b), at(&half, c)), (2, 18, 48));
        assert_eq!(half.edit(c), p.edit(c));
        for _ in 0..10 {
            batch.adjust(0, true, 40);
        }
        let full = batch.apply(&p, p.ids()).unwrap();
        assert_eq!((at(&full, a), at(&full, b), at(&full, c)), (0, 20, 48));
        for _ in 0..10 {
            batch.adjust(0, false, 40);
        }
        assert_eq!(batch.apply(&p, p.ids()).unwrap().edits(), half.edits());
        for _ in 0..10 {
            batch.adjust(0, false, 40);
        }
        batch.adjust(1, true, 40);
        assert!(!batch.dirty());
        let no_move = batch.apply(&p, p.ids()).unwrap();
        assert_eq!(no_move.revision(), p.revision());
        assert_eq!(no_move.edits(), p.edits());
        batch.adjust(4, true, 40);
        let moved = batch.apply(&p, p.ids()).unwrap();
        assert_eq!(at(&moved, b), 18);
        assert_eq!(moved.edit(b).grid, 5);
        assert_eq!(moved.edit(b).strength, 100);
    }

    #[test]
    fn three_state_controls_restore_mixed_values_and_keep_onsets() {
        let mut p = sample();
        let (a, b) = (p.ids()[0], p.ids()[1]);
        p.set(&[
            (
                a,
                Edit {
                    free: true,
                    excluded: true,
                    grid: 10,
                    strength: 100,
                    ..Default::default()
                },
            ),
            (
                b,
                Edit {
                    grid: 10,
                    strength: 100,
                    ..Default::default()
                },
            ),
        ])
        .unwrap();
        let mut batch = Batch::default();
        for turn in 0..3 {
            for k in [6, 7] {
                batch.adjust(k, true, 40);
            }
            let next = batch.apply(&p, p.ids()).unwrap();
            for &id in p.ids() {
                assert_eq!(next.info(id).unwrap().edited, p.info(id).unwrap().edited);
                if turn < 2 {
                    assert_eq!(next.edit(id).excluded, turn == 1);
                    assert_eq!(next.edit(id).free, turn == 0);
                }
            }
            if turn == 2 {
                assert_eq!(next.edits(), p.edits());
                assert!(!batch.dirty());
            }
        }
        batch.adjust(6, false, 40);
        batch.adjust(7, false, 40);
        assert_eq!(batch.value(6, 40), "Нет");
        assert_eq!(batch.value(7, 40), "По сетке");
    }
}
