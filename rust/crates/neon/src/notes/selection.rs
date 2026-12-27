//! Rows refer to original attacks. Neither a merged output index nor the
//! position of a note after reprojection is a stable selection key.
use super::{Batch, Book, NoteId};
use crate::shortcuts as sc;
use std::collections::BTreeSet;

#[path = "selection/learning.rs"]
pub mod learning;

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
pub const MARKS: usize = PICK + 11;
pub const HEAR: usize = PICK + 12;
pub const BACK: usize = PICK + 13;
pub const PREV_SLOT: usize = PICK + 14;
pub const NEXT_SLOT: usize = PICK + 15;
pub const STORE: usize = PICK + 16;
pub const LOAD: usize = PICK + 17;
pub const ERASE: usize = PICK + 18;
pub const LEARN: usize = PICK + 19;
const ACTIONS: &[usize] = &[
    APPLY,
    MARKS,
    HEAR,
    sc::PAUSE,
    sc::STOP,
    FROM,
    TO,
    TRACK,
    ALL,
    TOGGLE,
    CLEAR,
    LEARN,
];
const BOOKMARKS: &[usize] = &[
    APPLY,
    BACK,
    HEAR,
    sc::PAUSE,
    sc::STOP,
    PREV_SLOT,
    NEXT_SLOT,
    STORE,
    LOAD,
    ERASE,
    LEARN,
];

#[derive(Clone, Default)]
pub struct Selection {
    pub marks: bool,
    pub slot: usize,
    pub confirm: usize,
    pub anchor: usize,
    pub focus: usize,
    pub rows: BTreeSet<usize>,
    pub bounds: Option<(u64, u64)>,
    ids: Vec<NoteId>,
}
impl Selection {
    pub(super) fn restore_pending(
        project: &pianino_midi::Project,
        selected: &[NoteId],
        anchor: NoteId,
        marks: bool,
        slot: u8,
    ) -> Result<Self, &'static str> {
        let rows = selected
            .iter()
            .map(|id| {
                project
                    .info(*id)
                    .map(|i| i.original)
                    .ok_or("Выбранная нота отсутствует")
            })
            .collect::<Result<BTreeSet<_>, _>>()?;
        let bounds = rows.iter().fold(None, |span, &i| {
            let n = &project.info(project.ids()[i]).expect("validated ID").edited;
            let (a, z) = span.unwrap_or((u64::MAX, 0));
            Some((a.min(n.start_us), z.max(n.end_us)))
        });
        let ids = rows.iter().map(|&i| project.ids()[i]).collect();
        Ok(Self {
            anchor: project
                .info(anchor)
                .ok_or("Начало выделения отсутствует")?
                .original,
            marks,
            slot: usize::from(slot),
            rows,
            ids,
            bounds,
            ..Self::default()
        })
    }

    fn actions(&self) -> &'static [usize] {
        if self.marks { BOOKMARKS } else { ACTIONS }
    }
    pub fn action(&self) -> usize {
        self.actions()[self.focus]
    }
    /// UIA focus follows the same action order as Tab without invoking it or
    /// clearing a pending Store/Erase confirmation.
    pub fn focus_action(&mut self, key: usize) {
        if let Some(index) = self.actions().iter().position(|&action| action == key) {
            self.focus = index;
        }
    }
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
        let k = if k == 13 { s.action() } else { k };
        let confirmed = std::mem::take(&mut s.confirm) == k;
        let mut loaded = None;
        match k {
            MARKS | BACK => {
                s.marks = k == MARKS;
                s.focus = 0;
                return Ok(());
            }
            27 if s.marks => {
                s.marks = false;
                s.focus = 0;
                return Ok(());
            }
            PREV_SLOT | NEXT_SLOT if s.marks => {
                s.slot = (s.slot + if k == NEXT_SLOT { 1 } else { 15 }) % 16;
                return Ok(());
            }
            STORE | ERASE if s.marks => {
                let occupied = self.project.bookmarks().count(s.slot) > 0;
                if k == STORE && s.rows.is_empty() {
                    return Err("Для закладки отметьте хотя бы одну ноту");
                }
                if k == ERASE && !occupied {
                    return Err("Ячейка уже пуста");
                }
                if occupied && !confirmed {
                    s.confirm = k;
                    self.message = Some(if k == STORE {
                        "Нажмите ещё раз, чтобы заменить закладку"
                    } else {
                        "Нажмите ещё раз, чтобы удалить закладку"
                    });
                    return Ok(());
                }
                s.focus = 0;
                return self.store_mark(k == ERASE);
            }
            LOAD if s.marks => {
                let marks = self.project.bookmarks();
                if marks.count(s.slot) == 0 {
                    return Err("Ячейка пуста");
                }
                s.rows = marks.rows(s.slot).collect();
                self.cursor = *s.rows.first().unwrap();
                s.anchor = self.cursor;
                loaded = Some("Выделение восстановлено. Выберите «Слушать» или «Правка»");
            }
            27 => {
                self.selection = None;
                return Ok(());
            }
            9 => {
                s.focus = (s.focus + 1) % s.actions().len();
                return Ok(());
            }
            FOCUS => {
                s.focus = (s.focus + s.actions().len() - 1) % s.actions().len();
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
                let track = Self::voice(&self.project, self.cursor);
                s.rows.extend(
                    ids.iter()
                        .enumerate()
                        .filter_map(|(i, _)| (Self::voice(&self.project, i) == track).then_some(i)),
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
        self.message = loaded;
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

#[cfg(test)]
mod mark_tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn channel_split_and_noncontiguous_marks_follow_original_attacks() {
        let mid = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x24\
            \0\x90\x3c\x40\0\x91\x3c\x42\x30\x80\x3c\0\0\x81\x3c\0\
            \0\x90\x40\x3c\x30\x80\x40\0\0\x91\x43\x40\x30\x81\x43\0\0\xff\x2f\0";
        let mut b = Book::read(Path::new("channels.mid"), mid).unwrap();
        assert_eq!(b.track_label(0), "Канал 1");
        assert_eq!(b.track_label(1), "Канал 2");
        b.pick();
        for key in [TRACK, 9, 13, PREV_SLOT, STORE] {
            b.select(key).unwrap();
        }
        assert_eq!(b.metric(83), 5);
        assert_eq!(b.metric(79), 16);
        assert_eq!(b.metric(81), 2);
        assert!(b.dirty());
        for key in [CHECK, STORE] {
            b.select(key).unwrap();
        }
        assert_eq!(b.metric(82), 1);
        b.select(LOAD).unwrap();
        assert_eq!(b.metric(82), 0);
        assert_eq!(b.metric(83), 5);
        b.select(13).unwrap();
        assert_eq!(b.selected_ids(), [b.project.ids()[0], b.project.ids()[2]]);
        b.discard_draft();
        b.select(27).unwrap();
        assert!(b.selecting());
        b.select(27).unwrap();
        let update = b.prepare_update(0x5a).unwrap().unwrap();
        assert!(b.same_audio(&update));
        b.publish(update);
        assert!(!b.dirty() && b.project.bookmarks().is_empty());
        b.publish(b.prepare_update(0x59).unwrap().unwrap());
        assert!(b.dirty());
        assert_eq!(b.project.bookmarks().rows(15).collect::<Vec<_>>(), [0, 2]);
        assert_eq!(b.project.bytes(), mid);
    }

    #[test]
    fn mark_only_in_an_inactive_stream_is_persisted_and_does_not_bleed_into_keyboard() {
        use super::super::tracks as t;
        let dir = std::env::temp_dir().join(format!("pianino-marks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = include_bytes!("../../../../fixtures/t05-streams.autoplay");
        let mut b = Book::read(&dir.join("notes.autoplay"), source).unwrap();
        b.open_rack().unwrap();
        b.publish(b.prepare_update(t::APPLY).unwrap().unwrap());
        b.pick();
        for k in [MARKS, CHECK + 2, CHECK + 4, STORE, 27, 27] {
            b.select(k).unwrap();
        }
        b.open_rack().unwrap();
        b.rack_action(t::SOURCE, 5).unwrap();
        b.publish(b.prepare_update(t::APPLY).unwrap().unwrap());
        assert!(b.project.bookmarks().is_empty());
        assert!(b.dirty());
        b.save().unwrap();
        let path = dir.join("notes.pianino");
        let mut reopened = Book::read(&path, &std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(reopened.project.bytes(), source);
        assert_eq!(reopened.metric(80), 0);
        reopened.open_rack().unwrap();
        reopened.publish(reopened.prepare_update(t::APPLY).unwrap().unwrap());
        assert_eq!(reopened.metric(80), 1);
        reopened.pick();
        reopened.select(MARKS).unwrap();
        reopened.select(LOAD).unwrap();
        assert_eq!(reopened.metric(83), 21);
        assert!(reopened.project.edits().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
