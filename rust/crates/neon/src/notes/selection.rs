//! Rows refer to original attacks. Neither a merged output index nor the
//! position of a note after reprojection is a stable selection key.
use super::{Batch, Book, NoteId};
use std::collections::BTreeSet;

pub const PICK: usize = 0x1100;
pub const FROM: usize = PICK + 1;
pub const TO: usize = PICK + 2;
pub const TRACK: usize = PICK + 3;
pub const ALL: usize = PICK + 4;
pub const TOGGLE: usize = PICK + 5;
pub const CLEAR: usize = PICK + 6;
pub const FOCUS: usize = PICK + 7;
pub const APPLY: usize = PICK + 8;
pub const PREV_PAGE: usize = PICK + 9;
pub const NEXT_PAGE: usize = PICK + 10;
pub const CHECK: usize = 0x2000000;
pub const ACTIONS: [usize; 7] = [APPLY, FROM, TO, TRACK, ALL, TOGGLE, CLEAR];

#[derive(Default)]
pub struct Selection {
    pub anchor: usize,
    pub focus: usize,
    pub rows: BTreeSet<usize>,
    pub bounds: Option<(u64, u64)>,
    ids: Vec<NoteId>,
}
impl Book {
    pub fn selecting(&self) -> bool {
        self.selection.is_some() && self.batch.is_none()
    }
    pub fn selected_ids(&self) -> &[NoteId] {
        self.selection.as_ref().map_or(&[], |s| s.ids.as_slice())
    }
    pub fn pick(&mut self) {
        self.pick_focus = false;
        self.selection = Some(Selection {
            anchor: self.cursor,
            ..Default::default()
        });
        self.select(TOGGLE).expect("initial note");
    }
    pub fn discard_draft(&mut self) {
        self.batch = None;
        self.draft = None;
        self.group = false;
    }
    pub fn finish_draft(&mut self) {
        self.discard_draft();
        if let Some(s) = self.selection.take()
            && let Some(first) = s.rows.first()
        {
            self.cursor = *first;
        }
    }
    pub fn select(&mut self, k: usize) -> Result<(), &'static str> {
        let Some(s) = self.selection.as_mut() else {
            return Ok(());
        };
        let ids = self.project.ids();
        let last = ids.len() - 1;
        let k = if k == 13 { ACTIONS[s.focus] } else { k };
        match k {
            27 => {
                self.selection = None;
                return Ok(());
            }
            9 => {
                s.focus = (s.focus + 1) % ACTIONS.len();
                return Ok(());
            }
            FOCUS => {
                s.focus = (s.focus + ACTIONS.len() - 1) % ACTIONS.len();
                return Ok(());
            }
            APPLY => {
                if s.rows.is_empty() {
                    return Err("Отметьте хотя бы одну ноту для правки");
                }
                s.ids = s.rows.iter().map(|&i| ids[i]).collect();
                self.begin();
                self.batch = Some(Batch::default());
                return Ok(());
            }
            FROM => s.anchor = self.cursor,
            TO => s
                .rows
                .extend(s.anchor.min(self.cursor)..=s.anchor.max(self.cursor)),
            TRACK => {
                let track = ids[self.cursor].track;
                s.rows.extend(
                    ids.iter()
                        .enumerate()
                        .filter_map(|(i, id)| (id.track == track).then_some(i)),
                );
            }
            ALL => s.rows.extend(0..ids.len()),
            CLEAR => s.rows.clear(),
            TOGGLE | 32 | CHECK..=usize::MAX => {
                if k >= CHECK {
                    self.cursor = (k - CHECK).min(last)
                }
                if !s.rows.insert(self.cursor) {
                    s.rows.remove(&self.cursor);
                }
            }
            _ => {
                s.focus = 0;
                self.jump(k);
                return Ok(());
            }
        }
        s.focus = 0;
        // Cache on change. Repaint and keyboard navigation only visit visible rows.
        s.bounds = s.rows.iter().fold(None, |span, &i| {
            let n = &self.project.info(ids[i]).unwrap().edited;
            let (a, z) = span.unwrap_or((u64::MAX, 0));
            Some((a.min(n.start_us), z.max(n.end_us)))
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::SELECT;
    use super::*;
    fn book() -> Book {
        Book::read(
            std::path::Path::new("range.mid"),
            include_bytes!("../../../../fixtures/neon-etude.mid"),
        )
        .unwrap()
    }
    #[test]
    fn reverse_range_with_holes_and_cancel_reopens_without_stale_ids() {
        let mut b = book();
        b.cursor = 6;
        b.pick();
        for k in [SELECT + 2, TO, CHECK + 3, SELECT + 1, 13] {
            b.select(k).unwrap()
        }
        assert_eq!(b.selected_ids(), [2, 4, 5, 6].map(|i| b.project.ids()[i]));
        b.adjust(super::super::FIELD + 9);
        assert!(b.dirty());
        b.discard_draft();
        assert!(b.selecting() && !b.dirty());
        for k in [CHECK + 4, 13] {
            b.select(k).unwrap()
        }
        b.adjust(super::super::FIELD + 9);
        let p = b.candidate(13).unwrap();
        for (i, id) in b.project.ids().iter().enumerate() {
            assert_eq!(p.edit(*id).offset, i64::from([2, 5, 6].contains(&i)))
        }
        b.project = p;
        b.finish_draft();
        assert_eq!(b.cursor, 2);
        assert!(b.selection.is_none());
        b.project = b.candidate(0x5a).unwrap();
        assert!(b.project.edits().is_empty());
        assert_eq!(b.candidate(0x59).unwrap().edits().len(), 3);
    }
    #[test]
    fn empty_track_and_all_selection_are_explicit_and_transient() {
        let mut b = book();
        b.pick();
        b.select(CLEAR).unwrap();
        assert!(b.select(13).is_err());
        assert!(b.batch.is_none() && !b.dirty());
        b.select(TRACK).unwrap();
        assert_eq!(
            b.metric(60),
            b.project
                .ids()
                .iter()
                .filter(|i| i.track == b.id().track)
                .count() as isize
        );
        b.select(ALL).unwrap();
        assert_eq!(b.metric(60), b.project.ids().len() as isize);
        b.select(27).unwrap();
        assert_eq!(b.metric(60), -1);
        assert!(!b.dirty());
    }
}
