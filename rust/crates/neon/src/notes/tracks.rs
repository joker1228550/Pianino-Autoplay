//! An arrangement belongs to one concrete source. A change of source and
//! a simultaneous edit of its mix are a single reversible user action.
use super::{Book, Edit, NoteId, Project, selection::FOCUS};
use crate::shortcuts as sc;
use pianino_midi::{
    legacy_stream::{self, Stream},
    mix::{Mixer, SLOTS},
    tracks::Voice,
};
use std::collections::{BTreeMap, VecDeque};

pub const OPEN: usize = 0x1200;
pub const APPLY: usize = OPEN + 1;
pub const ALL: usize = OPEN + 2;
pub const MELODY: usize = OPEN + 3;
pub const LIGHT: usize = OPEN + 4;
pub const PREV_SLOT: usize = OPEN + 5;
pub const NEXT_SLOT: usize = OPEN + 6;
pub const STORE: usize = OPEN + 7;
pub const LOAD: usize = OPEN + 8;
pub const ERASE: usize = OPEN + 9;
pub const EARLIER: usize = OPEN + 10;
pub const LATER: usize = OPEN + 11;
pub const PREV_PAGE: usize = OPEN + 12;
pub const NEXT_PAGE: usize = OPEN + 13;
pub const SOURCE: usize = OPEN + 14;
pub const LAST_SOURCE: usize = SOURCE + 2;
pub const A: usize = 0x41;
pub const B: usize = 0x42;
pub const ROW: usize = 0x20000;
pub const CHECK: usize = 0x30000;
pub const DOWN: usize = 0x40000;
pub const UP: usize = 0x50000;
const STEP: u64 = pianino_preview::RATE as u64 * 5;

type State = (BTreeMap<NoteId, Edit>, Mixer, pianino_midi::Bookmarks);
pub(super) type Stamp = (usize, [Option<State>; 3]);

#[derive(Clone, Copy)]
struct Hop {
    from: usize,
    to: usize,
    edit: bool,
}

pub struct Layers {
    pub active: usize,
    pub(super) pool: [Option<Project>; 3],
    cursors: [usize; 3],
    history: VecDeque<Hop>,
    future: Vec<Hop>,
}

impl Layers {
    pub(super) fn new(pool: [Option<Project>; 3], active: usize) -> Self {
        Self {
            pool,
            active,
            cursors: [0; 3],
            history: VecDeque::new(),
            future: Vec::new(),
        }
    }
}

pub struct Rack {
    pub layer: usize,
    pub base: Project,
    pub plan: Mixer,
    pub voices: Vec<Voice>,
    pub cursor: usize,
    pub slot: usize,
    pub focus: usize,
    pub confirm: usize,
    pub anchor: u64,
}

impl Rack {
    fn new(layer: usize, base: Project) -> Result<Self, &'static str> {
        let mut voices = Vec::new();
        if base.sheet().is_none() {
            voices.extend(base.catalog()?.voices.iter().copied().filter(|v| !v.drums));
            if voices.is_empty() {
                return Err("Нет мелодических дорожек в этом источнике");
            }
        }
        Ok(Self {
            layer,
            plan: base.mix().clone(),
            base,
            voices,
            cursor: 0,
            slot: 0,
            focus: APPLY,
            confirm: 0,
            anchor: 0,
        })
    }
    pub fn enabled(&self) -> usize {
        self.voices
            .iter()
            .filter(|v| self.plan.current.enabled(v.id))
            .count()
    }
    pub fn dirty(&self) -> bool {
        &self.plan != self.base.mix()
    }
    pub fn draft(&self) -> Result<Project, &'static str> {
        let mut p = self.base.clone();
        p.set_mix(self.plan.clone())?;
        Ok(p)
    }
    fn adjust(&mut self, k: usize, page: usize) -> Result<Option<&'static str>, &'static str> {
        let confirmed = std::mem::take(&mut self.confirm) == k;
        if matches!(k, EARLIER | LATER) {
            if k == EARLIER {
                self.anchor = self.anchor.saturating_sub(STEP)
            } else {
                let frames = self
                    .base
                    .song()
                    .duration_us
                    .saturating_mul(u64::from(pianino_preview::RATE))
                    / 1_000_000;
                if self.anchor + STEP >= frames {
                    return Err("Достигнут конец партии");
                }
                self.anchor += STEP;
            }
            return Ok(None);
        }
        if self.voices.is_empty() {
            return Ok(None);
        }
        let len = self.voices.len();
        let key = if k >= ROW {
            let idx = k % 0x10000;
            if idx >= len {
                return Err("Нет такой дорожки");
            }
            self.cursor = idx;
            k - idx
        } else {
            k
        };
        let id = self.voices[self.cursor].id;
        let mix = &mut self.plan.current;
        match key {
            0x26 => self.cursor = self.cursor.saturating_sub(1),
            0x28 => self.cursor = (self.cursor + 1).min(len - 1),
            0x24 => self.cursor = 0,
            0x23 => self.cursor = len - 1,
            PREV_PAGE | 0x21 => self.cursor = self.cursor.saturating_sub(page),
            NEXT_PAGE | 0x22 => self.cursor = (self.cursor + page).min(len - 1),
            32 | CHECK => {
                if !mix.muted.remove(&id) {
                    mix.muted.insert(id);
                }
            }
            0x25 | DOWN => mix.set_octave(id, mix.octave(id) - 1)?,
            0x27 | UP => mix.set_octave(id, mix.octave(id) + 1)?,
            ALL => *mix = Default::default(),
            MELODY => mix.melody(self.base.catalog()?),
            LIGHT => mix.light = !mix.light,
            PREV_SLOT => self.slot = (self.slot + SLOTS - 1) % SLOTS,
            NEXT_SLOT => self.slot = (self.slot + 1) % SLOTS,
            LOAD => {
                *mix = self.plan.slots[self.slot].clone().ok_or("Ячейка пуста")?;
                return Ok(Some("Вариант загружен в черновик"));
            }
            STORE | ERASE => {
                let old = &self.plan.slots[self.slot];
                if key == ERASE && old.is_none() {
                    return Err("Ячейка уже пуста");
                }
                if old.is_some() && !confirmed {
                    self.confirm = key;
                    return Ok(Some(if key == STORE {
                        "Нажмите ещё раз, чтобы заменить вариант"
                    } else {
                        "Нажмите ещё раз, чтобы очистить ячейку"
                    }));
                }
                if key == STORE {
                    // Don't allow an invalid intermediate choice into an otherwise valid slot.
                    self.draft()?;
                    self.plan.slots[self.slot] = Some(self.plan.current.clone());
                    return Ok(Some("Вариант запомнен. Примените и сохраните проект"));
                }
                self.plan.slots[self.slot] = None;
                return Ok(Some("Ячейка очищена в черновике"));
            }
            _ => {}
        }
        Ok(None)
    }
}

// Prepare without mutating Book. The caller validates audio, chart and
// practice before publishing either side of a cross-source operation.
pub struct Update {
    pub next: Project,
    inactive: Option<Project>,
    hop: Hop,
    action: usize,
}

impl Book {
    pub(super) fn layer(&self, i: usize) -> Option<&Project> {
        if i == self.layers.active {
            Some(&self.project)
        } else {
            self.layers.pool.get(i)?.as_ref()
        }
    }
    pub fn root(&self) -> &Project {
        self.layer(0).expect("original source")
    }
    pub(super) fn stamp(&self) -> Stamp {
        (
            self.layers.active,
            std::array::from_fn(|i| {
                let p = self.layer(i)?;
                (!p.edits().is_empty() || !p.mix().is_empty() || !p.bookmarks().is_empty())
                    .then(|| (p.edits().clone(), p.mix().clone(), p.bookmarks().clone()))
            }),
        )
    }
    pub(super) fn matches_saved(&self) -> bool {
        self.saved_edits.0 == self.layers.active
            && self
                .saved_edits
                .1
                .iter()
                .enumerate()
                .all(|(i, old)| match (old, self.layer(i)) {
                    (None, None) => true,
                    (None, Some(p)) => {
                        p.edits().is_empty() && p.mix().is_empty() && p.bookmarks().is_empty()
                    }
                    (Some((edits, mix, marks)), Some(p)) => {
                        p.edits() == edits && p.mix() == mix && p.bookmarks() == marks
                    }
                    _ => false,
                })
    }
    pub fn has_layer(&self, i: usize) -> bool {
        match i {
            0 => true,
            1 | 2 => self.stream_stats[i - 1].notes > 0,
            _ => false,
        }
    }
    // Some SMF 0 files and both archived streams share one physical
    // track. Select and label the same voice the arrangement uses.
    pub fn voice(project: &Project, i: usize) -> u16 {
        if project.sheet().is_none()
            && let Ok(c) = project.catalog()
        {
            c.ids[i]
        } else {
            project.ids()[i].track
        }
    }
    pub fn track_name(&self, i: usize) -> String {
        match Self::voice(&self.project, i) {
            id @ 10000.. => format!("Кан. {}", id - 9999),
            id => (id + 1).to_string(),
        }
    }
    pub fn track_label(&self, i: usize) -> String {
        match Self::voice(&self.project, i) {
            id @ 10000.. => format!("Канал {}", id - 9999),
            id => format!("Дорожка {}", id + 1),
        }
    }
    pub fn has_tracks(&self) -> bool {
        self.root().sheet().is_none() || self.has_layer(1) || self.has_layer(2)
    }
    fn rack_for(&self, i: usize) -> Result<Rack, &'static str> {
        if !self.has_layer(i) {
            return Err("В этом источнике нет нот");
        }
        let p = if let Some(p) = self.layer(i) {
            p.clone()
        } else {
            let stream = if i == 1 {
                Stream::MidiEvents
            } else {
                Stream::SourceData
            };
            let bytes = legacy_stream::encode_tracks(self.root(), stream)
                .map_err(|_| "Не удалось прочитать события MIDI")?;
            Project::new(&bytes)?
        };
        Rack::new(i, p)
    }
    pub fn open_rack(&mut self) -> Result<(), &'static str> {
        let i = self.layers.active;
        self.rack = Some(if i == 0 && self.root().sheet().is_some() {
            if !self.has_tracks() {
                return Err("В файле есть только клавишная партия");
            }
            self.rack_for(1).or_else(|_| self.rack_for(2))?
        } else {
            self.rack_for(i)?
        });
        Ok(())
    }
    pub fn rack_action(&mut self, k: usize, page: usize) -> Result<(), &'static str> {
        let r = self.rack.as_ref().ok_or("Откройте дорожки")?;
        match k {
            27 => self.rack = None,
            SOURCE..=LAST_SOURCE => {
                if r.layer != k - SOURCE {
                    if r.dirty() {
                        return Err("Сначала примените вариант или отмените его клавишей Esc");
                    }
                    self.rack = Some(self.rack_for(k - SOURCE)?);
                }
            }
            9 | FOCUS => {
                let mut actions = vec![APPLY, A, B, sc::PAUSE, sc::STOP, EARLIER, LATER];
                if self.root().sheet().is_some() {
                    actions.extend((0..=2).filter(|&i| self.has_layer(i)).map(|i| SOURCE + i))
                }
                if !r.voices.is_empty() {
                    actions.extend([ALL, MELODY, LIGHT, PREV_SLOT, NEXT_SLOT, STORE, LOAD, ERASE])
                }
                let i = actions.iter().position(|&v| v == r.focus).unwrap_or(0);
                let n = actions.len();
                let r = self.rack.as_mut().unwrap();
                r.focus = actions[(i + if k == 9 { 1 } else { n - 1 }) % n];
                r.confirm = 0;
            }
            _ => self.message = self.rack.as_mut().unwrap().adjust(k, page)?,
        }
        Ok(())
    }
    pub fn can_undo(&self) -> bool {
        self.layers
            .history
            .back()
            .is_some_and(|h| !h.edit || self.project.can_undo())
    }
    pub fn can_redo(&self) -> bool {
        self.layers
            .future
            .last()
            .is_some_and(|h| !h.edit || self.layer(h.to).is_some_and(Project::can_redo))
    }
    pub fn prepare_update(&self, action: usize) -> Result<Option<Update>, &'static str> {
        let from = self.layers.active;
        let mut inactive = None;
        let (hop, next) = match action {
            0x5a if self.can_undo() => {
                let h = *self.layers.history.back().unwrap();
                let mut p = self.project.clone();
                if h.edit {
                    p.undo()?;
                }
                if h.from != h.to {
                    inactive = Some(p);
                    p = self.layer(h.from).unwrap().clone();
                }
                (h, p)
            }
            0x59 if self.can_redo() => {
                let h = *self.layers.future.last().unwrap();
                let mut p = self.layer(h.to).unwrap().clone();
                if h.edit {
                    p.redo()?;
                }
                (h, p)
            }
            0x5a | 0x59 => return Ok(None),
            _ => {
                let (to, edit, p) = if let Some(r) = &self.rack {
                    (r.layer, r.dirty(), r.draft()?)
                } else {
                    let p = self.candidate(action)?;
                    (from, p.revision() != self.project.revision(), p)
                };
                if from == to && !edit {
                    return Ok(None);
                }
                (Hop { from, to, edit }, p)
            }
        };
        Ok(Some(Update {
            next,
            inactive,
            hop,
            action,
        }))
    }
    pub fn same_audio(&self, u: &Update) -> bool {
        u.hop.from == u.hop.to
            && self.project.mix().current == u.next.mix().current
            && self.project.edits() == u.next.edits()
    }
    pub(super) fn store_mark(&mut self, erase: bool) -> Result<(), &'static str> {
        let s = self.selection.as_ref().ok_or("Выделите ноты")?;
        let mut next = self.project.clone();
        let from = self.layers.active;
        if next.set_bookmark(s.slot, (!erase).then_some(&s.rows))? {
            self.publish(Update {
                next,
                inactive: None,
                hop: Hop {
                    from,
                    to: from,
                    edit: true,
                },
                action: super::selection::STORE,
            });
            self.message = Some(if erase {
                "Закладка удалена. Сохраните проект в окне «Ноты»"
            } else {
                "Закладка добавлена. Сохраните проект в окне «Ноты»"
            });
        } else {
            self.message = Some("Закладка не изменилась");
        }
        Ok(())
    }
    pub fn publish(&mut self, u: Update) {
        let l = &mut self.layers;
        let h = u.hop;
        let to = match u.action {
            0x5a => {
                l.history.pop_back();
                l.future.push(h);
                h.from
            }
            0x59 => {
                l.future.pop();
                l.history.push_back(h);
                h.to
            }
            _ => {
                l.future.clear();
                l.history.push_back(h);
                if l.history.len() > 256 {
                    l.history.pop_front();
                }
                h.to
            }
        };
        let old = std::mem::replace(&mut self.project, u.next);
        if to != l.active {
            l.pool[l.active] = Some(u.inactive.unwrap_or(old));
            l.pool[to] = None;
            l.cursors[l.active] = self.cursor;
            self.cursor = l.cursors[to].min(self.project.ids().len() - 1);
            l.active = to;
        }
        self.rack = None;
        self.changed();
    }
    pub(super) fn track_metric(&self, k: usize) -> isize {
        let first = self.project.song().notes.first();
        match k {
            64 => return self.rack.is_some() as isize,
            70 => return self.project.song().notes.len() as isize,
            71 => return first.map_or(-1, |n| n.pitch as isize),
            72 => return first.map_or(-1, |n| n.velocity as isize),
            74 => return self.project.mix().current.active() as isize,
            76 => return self.layers.active as isize,
            _ => {}
        }
        let Some(r) = &self.rack else { return -1 };
        match k {
            65 => r.enabled() as isize,
            66 => r.cursor as isize,
            67 => r
                .voices
                .get(r.cursor)
                .map_or(0, |v| r.plan.current.octave(v.id) as isize),
            68 => r.plan.current.light as isize,
            69 => r.plan.slots.iter().flatten().count() as isize,
            73 => (r.slot + 1) as isize,
            75 => r.anchor as isize,
            77 => r.layer as isize,
            _ => -1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    const ARCHIVE: &[u8] = include_bytes!("../../../../fixtures/t05-streams.autoplay");

    fn book() -> Book {
        Book::read(Path::new("test.autoplay"), ARCHIVE).unwrap()
    }
    fn run(b: &mut Book, action: usize) {
        let update = b.prepare_update(action).unwrap().unwrap();
        b.publish(update);
        b.finish_draft();
    }
    fn rack(b: &mut Book, action: usize) {
        b.rack_action(action, 4).unwrap();
    }

    #[test]
    fn source_change_and_edit_move_through_the_same_history() {
        let mut b = book();
        b.cursor = 23;
        b.begin();
        b.adjust(0x56);
        run(&mut b, 13);
        let edit = b.edit();
        b.open_rack().unwrap();
        rack(&mut b, LIGHT);
        rack(&mut b, STORE);
        assert!(b.rack_action(SOURCE, 4).is_err());
        assert_eq!(b.layers.active, 0);
        run(&mut b, APPLY);
        assert_eq!(b.metric(76), 1);
        assert_eq!(b.cursor, 0);
        assert!(b.project.mix().current.light);
        b.cursor = 12;
        b.open_rack().unwrap();
        rack(&mut b, SOURCE + 2);
        run(&mut b, APPLY);
        assert_eq!(b.metric(76), 2);
        run(&mut b, 0x5a);
        assert_eq!(b.cursor, 12);
        run(&mut b, 0x5a);
        assert_eq!(b.cursor, 23);
        assert_eq!(b.edit(), edit);
        assert!(b.layer(1).unwrap().mix().is_empty());
        run(&mut b, 0x5a);
        assert!(!b.dirty());
        for _ in 0..3 {
            run(&mut b, 0x59);
        }
        assert_eq!(b.layers.active, 2);
        assert!(b.layer(1).unwrap().mix().slots[0].is_some());
        assert_eq!(b.root().bytes(), ARCHIVE);
        run(&mut b, 0x5a);
        b.begin();
        b.adjust(0x44);
        run(&mut b, 13);
        assert!(!b.can_redo());
        assert!(b.prepare_update(0x59).unwrap().is_none());
    }

    #[test]
    fn failed_preview_cancel_and_overwrite_are_local() {
        let mut b = book();
        b.open_rack().unwrap();
        assert!(!b.dirty());
        rack(&mut b, PREV_SLOT);
        assert_eq!(b.metric(73), 16);
        rack(&mut b, CHECK);
        assert!(b.prepare_update(APPLY).is_err());
        assert!(b.rack_action(STORE, 3).is_err());
        assert!(!b.can_undo());
        assert_eq!(b.metric(69), 0);
        rack(&mut b, ALL);
        rack(&mut b, UP);
        rack(&mut b, STORE);
        rack(&mut b, ALL);
        rack(&mut b, STORE);
        rack(&mut b, LOAD);
        assert_eq!(b.metric(67), 1);
        rack(&mut b, ALL);
        rack(&mut b, STORE);
        rack(&mut b, STORE);
        rack(&mut b, UP);
        rack(&mut b, LOAD);
        assert_eq!(b.metric(67), 0);
        rack(&mut b, ERASE);
        assert_eq!(b.metric(69), 1);
        rack(&mut b, ERASE);
        assert_eq!(b.metric(69), 0);
        rack(&mut b, LIGHT);
        assert!(b.dirty());
        rack(&mut b, 27);
        assert!(!b.dirty());
        assert_eq!(b.project.bytes(), ARCHIVE);
        assert!(!b.can_undo());
    }

    #[test]
    fn book_reopens_exact_source_preserving_each_layer_with_no_external_file() {
        let dir = std::env::temp_dir().join(format!("tracks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut b = Book::read(&dir.join("mix.autoplay"), ARCHIVE).unwrap();
        b.begin();
        b.adjust(0x56);
        run(&mut b, 13);
        b.save().unwrap();
        let before = std::fs::read(&b.path).unwrap();
        b.open_rack().unwrap();
        run(&mut b, APPLY);
        run(&mut b, 0x5a);
        assert!(b.saved);
        b.save().unwrap();
        assert_eq!(std::fs::read(&b.path).unwrap(), before);
        run(&mut b, 0x59);
        b.open_rack().unwrap();
        rack(&mut b, LIGHT);
        run(&mut b, APPLY);
        b.open_rack().unwrap();
        rack(&mut b, SOURCE + 2);
        rack(&mut b, STORE);
        run(&mut b, APPLY);
        b.save().unwrap();
        let bytes = std::fs::read(&b.path).unwrap();
        let mut b = Book::read(&b.path, &bytes).unwrap();
        assert!(b.saved && !b.can_undo());
        assert_eq!(b.layers.active, 2);
        assert_eq!(b.root().bytes(), ARCHIVE);
        assert!(b.layer(1).unwrap().mix().current.light);
        assert!(b.project.mix().slots[0].is_some());
        b.export().unwrap();
        assert_eq!(
            std::fs::read(dir.join("mix.original.autoplay")).unwrap(),
            ARCHIVE
        );
        b.open_rack().unwrap();
        rack(&mut b, SOURCE);
        run(&mut b, APPLY);
        assert_eq!(b.metric(33), 63);
        assert!(b.dirty());
        run(&mut b, 0x5a);
        assert!(!b.dirty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
