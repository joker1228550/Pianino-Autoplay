//! Owned-window pointer editing. Captured motion changes only a preview;
//! release records a typed pending Batch and Apply reuses source::handle.
use super::*;
use crate::notes::{
    gesture::{Gesture, Grid, Kind, Preview as GesturePreview},
    roll_edit::{self, Session, view::View},
};
use pianino_midi::project_file::pending::BatchEdit;
use std::sync::atomic::{AtomicU64, Ordering};

const CI: u32 = 0x816b;
static NEXT: AtomicU64 = AtomicU64::new(1);
#[link(name = "user32")]
unsafe extern "system" {
    fn GetCapture() -> Handle;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Surface,
    Move,
    Start,
    End,
    Strength(u8),
    GridPrevious,
    GridNext,
    Earlier,
    Later,
    Lower,
    Higher,
    ZoomOut,
    ZoomIn,
    PitchZoomOut,
    PitchZoomIn,
    Apply,
    Cancel,
}
impl Action {
    pub const ALL: [Self; 19] = [
        Self::Surface,
        Self::Move,
        Self::Start,
        Self::End,
        Self::Strength(0),
        Self::Strength(50),
        Self::Strength(100),
        Self::GridPrevious,
        Self::GridNext,
        Self::Earlier,
        Self::Later,
        Self::Lower,
        Self::Higher,
        Self::ZoomOut,
        Self::ZoomIn,
        Self::PitchZoomOut,
        Self::PitchZoomIn,
        Self::Apply,
        Self::Cancel,
    ];
    pub fn id(self) -> &'static str {
        match self {
            Self::Surface => "roll.surface",
            Self::Move => "roll.move",
            Self::Start => "roll.start",
            Self::End => "roll.end",
            Self::Strength(0) => "roll.snap.0",
            Self::Strength(50) => "roll.snap.50",
            Self::Strength(_) => "roll.snap.100",
            Self::GridPrevious => "roll.grid.previous",
            Self::GridNext => "roll.grid.next",
            Self::Earlier => "roll.earlier",
            Self::Later => "roll.later",
            Self::Lower => "roll.lower",
            Self::Higher => "roll.higher",
            Self::ZoomOut => "roll.zoom.out",
            Self::ZoomIn => "roll.zoom.in",
            Self::PitchZoomOut => "roll.pitch-zoom.out",
            Self::PitchZoomIn => "roll.pitch-zoom.in",
            Self::Apply => "roll.apply",
            Self::Cancel => "roll.cancel",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Surface => "Пианоролл",
            Self::Move => "Перемещение",
            Self::Start => "Начало ноты",
            Self::End => "Конец ноты",
            Self::Strength(0) => "0%",
            Self::Strength(50) => "50%",
            Self::Strength(_) => "100%",
            Self::GridPrevious => "−",
            Self::GridNext => "+",
            Self::Earlier => "←",
            Self::Later => "→",
            Self::Lower => "↓",
            Self::Higher => "↑",
            Self::ZoomOut => "Время −",
            Self::ZoomIn => "Время +",
            Self::PitchZoomOut => "Высота −",
            Self::PitchZoomIn => "Высота +",
            Self::Apply => "Применить  Enter",
            Self::Cancel => "Отмена  Esc",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
            Self::Surface => {
                "Тяните отмеченную ноту. Стрелки меняют правку; Shift — один тик. Enter применяет, Escape отменяет."
            }
            Self::GridPrevious => "Уменьшить шаг сетки",
            Self::GridNext => "Увеличить шаг сетки",
            Self::Earlier => "Показать более ранний участок",
            Self::Later => "Показать более поздний участок",
            Self::Lower => "Показать более низкие ноты",
            Self::Higher => "Показать более высокие ноты",
            Self::ZoomOut => "Показать больше времени",
            Self::ZoomIn => "Показать меньше времени",
            Self::PitchZoomOut => {
                "Показать больше нот по высоте; черновик и масштаб времени сохраняются"
            }
            Self::PitchZoomIn => {
                "Увеличить масштаб высоты нот; черновик и масштаб времени сохраняются"
            }
            Self::Strength(_) => {
                "Привязка начала или конца опорной ноты. Взаимное положение выделения сохраняется."
            }
            Self::Apply => "Один шаг истории; воспроизведение не запускается",
            Self::Cancel => "Вернуть исходную карточку и выделение",
            _ => "Сменить вид жеста до правки; готовую правку сначала примените или отмените",
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Delta {
    ticks: i64,
    semitones: i16,
}
struct Completed {
    delta: Delta,
    preview: GesturePreview,
}
struct Drag {
    origin: (i32, i32),
    base: Delta,
    motion: Option<Completed>,
}

pub struct Panel {
    pub session: Session,
    pub kind: Kind,
    pub grid: Grid,
    pub view: View,
    pub focus: Action,
    pub revision: u64,
    pub notice: String,
    gesture: Gesture,
    completed: Option<Completed>,
    drag: Option<Drag>,
}
impl Panel {
    fn new(book: &crate::notes::Book) -> Result<Self, &'static str> {
        let session = Session::new(book)?;
        let grid = session.initial_grid;
        let gesture = session.gesture(Kind::Move, grid)?;
        let note = &session
            .project()
            .info(session.anchor())
            .ok_or("Нота отсутствует")?
            .edited;
        let view = View::around_note(
            note.start_tick,
            note.pitch,
            session.project().original().ppq,
        );
        Ok(Self {
            session,
            kind: Kind::Move,
            grid,
            gesture,
            view,
            focus: Action::Surface,
            revision: NEXT.fetch_add(1, Ordering::Relaxed),
            notice: String::new(),
            completed: None,
            drag: None,
        })
    }
    pub fn captured(&self) -> bool {
        self.drag.is_some()
    }
    pub fn preview(&self) -> Option<&GesturePreview> {
        self.drag
            .as_ref()
            .and_then(|d| d.motion.as_ref())
            .or(self.completed.as_ref())
            .map(|c| &c.preview)
    }
    pub fn changed(&self) -> bool {
        self.completed
            .as_ref()
            .is_some_and(|c| c.preview.operation() != &BatchEdit::default())
    }
    pub fn selected(&self, action: Action) -> bool {
        match action {
            Action::Move => self.kind == Kind::Move,
            Action::Start => self.kind == Kind::Start,
            Action::End => self.kind == Kind::End,
            Action::Strength(n) => self.grid.strength == n,
            _ => false,
        }
    }
    pub fn enabled(&self, action: Action) -> bool {
        !self.captured()
            && match action {
                Action::PitchZoomOut => self.view.zoom_pitch(false).is_some(),
                Action::PitchZoomIn => self.view.zoom_pitch(true).is_some(),
                Action::Lower => self.view.pan_pitch(false).is_some(),
                Action::Higher => self.view.pan_pitch(true).is_some(),
                _ => true,
            }
            && (action != Action::Apply || self.changed())
            && (!matches!(action, Action::Move | Action::Start | Action::End)
                || !self.changed()
                || self.selected(action))
    }
    fn changed_view(&mut self) {
        self.revision = NEXT.fetch_add(1, Ordering::Relaxed);
    }
    fn step_grid(&self, next: bool) -> u32 {
        let ppq = u32::from(self.session.project().original().ppq);
        let mut steps = vec![
            1,
            ppq.div_ceil(8),
            ppq.div_ceil(4),
            ppq.div_ceil(2),
            ppq,
            ppq * 2,
            ppq * 4,
        ];
        steps.sort_unstable();
        steps.dedup();
        if next {
            steps
                .into_iter()
                .find(|&v| v > self.grid.ticks)
                .unwrap_or(self.grid.ticks)
        } else {
            steps
                .into_iter()
                .rev()
                .find(|&v| v < self.grid.ticks)
                .unwrap_or(self.grid.ticks)
        }
    }
    fn set_grid(&mut self, book: &mut crate::notes::Book, grid: Grid) -> Result<(), &'static str> {
        let gesture = self.session.gesture(self.kind, grid)?;
        if let Some(c) = &self.completed {
            let preview = gesture.preview(c.delta.ticks, c.delta.semitones)?;
            self.session.pending(book, &gesture, &preview)?;
            self.completed = Some(Completed {
                delta: c.delta,
                preview,
            });
        }
        self.grid = grid;
        self.gesture = gesture;
        Ok(())
    }
    fn nudge(
        &mut self,
        book: &mut crate::notes::Book,
        horizontal: i64,
        vertical: i16,
    ) -> Result<(), &'static str> {
        let mut delta = self
            .completed
            .as_ref()
            .map_or(Delta::default(), |c| c.delta);
        delta.ticks = delta
            .ticks
            .checked_add(horizontal)
            .ok_or("Слишком большое смещение")?;
        delta.semitones = delta
            .semitones
            .checked_add(vertical)
            .ok_or("Слишком большой перенос")?;
        let preview = self.gesture.preview(delta.ticks, delta.semitones)?;
        self.session.pending(book, &self.gesture, &preview)?;
        self.completed = Some(Completed { delta, preview });
        Ok(())
    }
    pub fn status(&self) -> String {
        if !self.notice.is_empty() {
            return self.notice.clone();
        }
        if let Some(p) = self.preview() {
            format!(
                "Тики {}–{} · {} · Нот {} · Правка ещё не применена",
                p.start,
                p.end,
                crate::desk::pitch(p.pitch),
                self.session.ids().len()
            )
        } else {
            "Тяните отмеченную ноту · Стрелки — правка · Shift — один тик · Tab — действия".into()
        }
    }
}

pub(super) fn open(hwnd: Handle, app: &mut App) {
    if !source::available(app) || app.piano_edit.is_some() {
        return;
    }
    match Panel::new(&app.book) {
        Ok(panel) => {
            source::stop(app);
            app.piano_edit = Some(panel);
            app.focus = None;
            app.hover = None;
        }
        Err(error) => {
            app.book.error = true;
            app.book.export_note = Some(error.into());
        }
    }
    invalidate(hwnd);
}

fn release_capture(hwnd: Handle) {
    // SAFETY: never release a capture owned by another window.
    unsafe {
        if GetCapture() == hwnd {
            ReleaseCapture();
        }
    }
}
fn cancel_motion(hwnd: Handle, panel: &mut Panel) {
    if panel.drag.take().is_some() {
        release_capture(hwnd);
        panel.notice = "Жест отменён. Последняя готовая правка сохранена.".into();
        panel.changed_view();
    }
}

pub(super) fn select(hwnd: Handle, app: &mut App, action: Action) {
    let Some(mut panel) = app.piano_edit.take() else {
        return;
    };
    if !panel.enabled(action) {
        app.piano_edit = Some(panel);
        return;
    }
    let mut keep = true;
    let result = (|| -> Result<(), &'static str> {
        if action == Action::Cancel {
            match panel.session.cancel(&mut app.book) {
                Ok(()) => versions::cancel_pending(app),
                Err(error) => {
                    // Close only the stale view; never restore it over a
                    // replacement document or another owner's pending edit.
                    app.book.error = true;
                    app.book.export_note = Some(error.into());
                }
            }
            keep = false;
            return Ok(());
        }
        panel.session.validate(&app.book)?;
        panel.notice.clear();
        match action {
            Action::Surface => panel.focus = action,
            Action::Cancel => unreachable!("handled before owner validation"),
            Action::Apply => {
                source::handle(hwnd, app, 13);
                if app.book.draft.is_none() {
                    keep = false;
                } else {
                    panel.notice = app
                        .book
                        .export_note
                        .clone()
                        .unwrap_or_else(|| "Не удалось применить правку".into());
                }
            }
            Action::Move | Action::Start | Action::End => {
                if panel.selected(action) {
                    return Ok(());
                }
                if panel.changed() {
                    return Err("Примените или отмените правку перед сменой вида жеста.");
                }
                let kind = match action {
                    Action::Start => Kind::Start,
                    Action::End => Kind::End,
                    _ => Kind::Move,
                };
                panel.gesture = panel.session.gesture(kind, panel.grid)?;
                panel.kind = kind;
                panel.completed = None;
            }
            Action::Strength(strength) => panel.set_grid(
                &mut app.book,
                Grid {
                    strength,
                    ..panel.grid
                },
            )?,
            Action::GridPrevious | Action::GridNext => panel.set_grid(
                &mut app.book,
                Grid {
                    ticks: panel.step_grid(action == Action::GridNext),
                    ..panel.grid
                },
            )?,
            Action::Earlier | Action::Later => {
                let span = panel.view.stop - panel.view.start;
                panel.view.start = if action == Action::Earlier {
                    panel.view.start.saturating_sub(span / 2)
                } else {
                    panel
                        .view
                        .start
                        .saturating_add(span / 2)
                        .min(u64::MAX - span)
                };
                panel.view.stop = panel.view.start + span;
            }
            Action::Lower | Action::Higher => {
                if let Some(view) = panel.view.pan_pitch(action == Action::Higher) {
                    panel.view = view;
                }
            }
            Action::PitchZoomOut | Action::PitchZoomIn => {
                if let Some(view) = panel.view.zoom_pitch(action == Action::PitchZoomIn) {
                    panel.view = view;
                }
            }
            Action::ZoomOut | Action::ZoomIn => {
                let quarter = u64::from(panel.session.project().original().ppq);
                let old = panel.view.stop - panel.view.start;
                let span = if action == Action::ZoomOut {
                    old.saturating_mul(2)
                } else {
                    old / 2
                }
                .clamp(quarter * 2, quarter * 64);
                panel.view.start = panel.view.start.min(u64::MAX - span);
                panel.view.stop = panel.view.start + span;
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        panel.notice = error.into();
    }
    panel.changed_view();
    if keep {
        app.piano_edit = Some(panel);
    }
    invalidate(hwnd);
}

fn pointer(hwnd: Handle, app: &mut App, msg: u32, lp: isize) {
    let layout = app_layout(hwnd, app);
    let physical = ((lp as u16) as i16 as i32, ((lp >> 16) as u16) as i16 as i32);
    if msg == 0x201 {
        if let Some(action) = layout.piano_edit_hit(physical.0, physical.1) {
            select(hwnd, app, action);
            return;
        }
        let Some(panel) = &mut app.piano_edit else {
            return;
        };
        if panel.captured()
            || !panel.session.current(&app.book)
            || !layout.piano_edit_note_hit(panel, physical.0, physical.1)
        {
            return;
        }
        // SAFETY: capture is acquired only after an actual note hit in this
        // owned client, and verified before recording any motion.
        unsafe {
            SetCapture(hwnd);
        }
        if unsafe { GetCapture() } != hwnd {
            panel.notice = "Не удалось начать жест".into();
            return;
        }
        panel.drag = Some(Drag {
            origin: layout.logical_point(physical.0, physical.1),
            base: panel
                .completed
                .as_ref()
                .map_or(Delta::default(), |c| c.delta),
            motion: None,
        });
        panel.focus = Action::Surface;
        panel.notice.clear();
        panel.changed_view();
    } else {
        let Some(panel) = &mut app.piano_edit else {
            return;
        };
        if !panel.captured() {
            return;
        }
        if !panel.session.current(&app.book) || unsafe { GetCapture() } != hwnd {
            cancel_motion(hwnd, panel);
            invalidate(hwnd);
            return;
        }
        let point = layout.logical_point(physical.0, physical.1);
        let drag = panel.drag.as_ref().unwrap();
        let (ticks, semitones) =
            layout.piano_edit_delta(panel, point.0 - drag.origin.0, point.1 - drag.origin.1);
        if point != drag.origin {
            let delta = Delta {
                ticks: drag.base.ticks.saturating_add(ticks),
                semitones: drag
                    .base
                    .semitones
                    .saturating_add(if panel.kind == Kind::Move {
                        semitones
                    } else {
                        0
                    }),
            };
            match panel.gesture.preview(delta.ticks, delta.semitones) {
                Ok(preview) => {
                    panel.drag.as_mut().unwrap().motion = Some(Completed { delta, preview });
                    panel.notice.clear();
                }
                Err(error) => {
                    panel.drag.as_mut().unwrap().motion = None;
                    panel.notice = error.into();
                }
            }
        } else {
            panel.drag.as_mut().unwrap().motion = None;
        }
        if msg == 0x202 {
            let drag = panel.drag.take().unwrap();
            release_capture(hwnd);
            if let Some(completed) = drag.motion {
                match panel
                    .session
                    .pending(&mut app.book, &panel.gesture, &completed.preview)
                {
                    Ok(()) => {
                        panel.completed = Some(completed);
                        panel.notice.clear();
                    }
                    Err(error) => panel.notice = error.into(),
                }
            }
            panel.changed_view();
        }
    }
    invalidate(hwnd);
}

pub(super) fn route(hwnd: Handle, app: &mut App, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    if msg == CI {
        return Some(if app.ci { metric(app, wp) } else { -1 });
    }
    if app.piano_edit.is_none() {
        // Context navigation, not a configurable musical shortcut. Existing
        // source-card arrows and Tab retain their ordinary field behavior.
        if app.preferences.is_none()
            && app.appearance.panel.is_none()
            && app.music.is_none()
            && app.history.panel.is_none()
            && app.data.is_none()
            && app.catalog.is_none()
            && app.import.is_none()
            && !app.sound.open
            && !app.game.open
            && !app.calibration.active()
            && app.midi.step == 0
            && app.book.open
            && app.book.draft.is_some()
            && app.book.text.is_none()
            && app.book.rack.is_none()
            && !app.book.streams
            && msg == 0x100
            && unsafe { GetKeyState(17) >= 0 && GetKeyState(18) >= 0 }
        {
            if wp == 9 && unsafe { GetKeyState(16) < 0 } {
                accessibility::product_focus();
                app.focus = Some(roll_edit::OPEN);
                invalidate(hwnd);
                return Some(0);
            }
            if app.focus == Some(roll_edit::OPEN) {
                if wp == 13 || wp == 32 {
                    open(hwnd, app);
                    return Some(0);
                }
                app.focus = None;
                if wp == 9 {
                    invalidate(hwnd);
                    return Some(0);
                }
            }
        }
        return None;
    }
    if matches!(msg, 0x05 | 0x08 | 0x10 | 0x1f | 0x215) {
        cancel_motion(hwnd, app.piano_edit.as_mut().unwrap());
        invalidate(hwnd);
        return None;
    }
    match msg {
        0x200..=0x202 => {
            if msg == 0x201 {
                accessibility::product_focus();
            }
            pointer(hwnd, app, msg, lp);
            Some(0)
        }
        0x100 => {
            accessibility::product_focus();
            if wp == 27 && app.piano_edit.as_ref().unwrap().captured() {
                cancel_motion(hwnd, app.piano_edit.as_mut().unwrap());
                invalidate(hwnd);
                return Some(0);
            }
            if app.piano_edit.as_ref().unwrap().captured() {
                return Some(0);
            }
            if wp == 27 {
                select(hwnd, app, Action::Cancel);
            } else if wp == 9 {
                let panel = app.piano_edit.as_mut().unwrap();
                let i = Action::ALL
                    .iter()
                    .position(|&a| a == panel.focus)
                    .unwrap_or(0);
                let back = unsafe { GetKeyState(16) < 0 };
                panel.focus = Action::ALL
                    [(i + if back { Action::ALL.len() - 1 } else { 1 }) % Action::ALL.len()];
                invalidate(hwnd);
            } else if wp == 13 || wp == 32 {
                let focus = app.piano_edit.as_ref().unwrap().focus;
                select(
                    hwnd,
                    app,
                    if focus == Action::Surface {
                        Action::Apply
                    } else {
                        focus
                    },
                );
            } else if (0x25..=0x28).contains(&wp) {
                let panel = app.piano_edit.as_mut().unwrap();
                let step = if unsafe { GetKeyState(16) < 0 } {
                    1
                } else {
                    i64::from(panel.grid.ticks)
                };
                let ticks = if wp == 0x25 {
                    -step
                } else if wp == 0x27 {
                    step
                } else {
                    0
                };
                let pitch = if wp == 0x26 {
                    1
                } else if wp == 0x28 {
                    -1
                } else {
                    0
                };
                match panel.nudge(&mut app.book, ticks, pitch) {
                    Ok(()) => panel.notice.clear(),
                    Err(error) => panel.notice = error.into(),
                }
                panel.changed_view();
                invalidate(hwnd);
            }
            Some(0)
        }
        0x101..=0x109 | 0x201..=0x20e | 0x233 => Some(0),
        _ => None,
    }
}

fn metric(app: &App, key: usize) -> isize {
    let Some(p) = &app.piano_edit else {
        return if key == 0 { 0 } else { -1 };
    };
    match key {
        0 => 1,
        1 => isize::from(p.captured()),
        2 => p.session.ids().len() as isize,
        3 => match p.kind {
            Kind::Move => 0,
            Kind::Start => 1,
            Kind::End => 2,
        },
        4 => isize::from(p.grid.strength),
        5 => p.grid.ticks as isize,
        6 => isize::from(p.changed()),
        7 => app.book.project.revision() as isize,
        8 => app.book.layers.active as isize,
        9 => isize::from(p.session.current(&app.book)),
        10 => p.preview().map_or(-1, |v| v.start as isize),
        11 => p.preview().map_or(-1, |v| v.end as isize),
        12 => p.preview().map_or(-1, |v| v.pitch as isize),
        13 => p.view.low as isize,
        14 => p.view.high as isize,
        15 => p.view.start as isize,
        16 => p.view.stop as isize,
        _ => -1,
    }
}
