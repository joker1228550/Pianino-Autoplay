//! Ordinary approved-R2 game destination for the measured semi-automatic
//! mode. The exact prepared attempt is moved to one native worker. The
//! retained local take is neither advanced nor replaced by this dialog.
mod placement;

use super::super::playback_settings::theme;
use super::super::*;
use super::acapella::controls::Strip;
use crate::training::{
    game::{Completed, Input, Prepared, Summary},
    reviews,
    setup::Choice,
};
use pianino_neon::acapella::{
    assist_live::{Job, Phase as GamePhase, Request, Snapshot},
    input::windows::{Selection, selectable_windows},
    midi_only::MidiCommands,
    profile::Mode,
    recovery,
};
use pianino_preview::practice::Level;
use std::{
    cell::Cell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

const DIFFICULTY: usize = 1101;
const LEVEL: usize = 1102;
const TARGET: usize = 1103;
const REFRESH: usize = 1104;
const PREVIEW: usize = 1105;
const STATUS: usize = 1106;
const ARM: usize = 1107;
const STOP: usize = 1108;
const CANCEL: usize = 1109;
const SAVE_REVIEW: usize = 1110;
const ACCEPT_LEVEL: usize = 1111;
const LEVEL_LABEL: usize = 204;
const PROFILE: usize = 206;
const COMMANDS: usize = 207;
const TIMER: usize = 1;
const METRIC: u32 = 0x81e5;
const WIDTH: i32 = 720;
const HEIGHT: i32 = 510;
const STYLE: u32 = 0x00ca0000;
const EX: u32 = 0x00010000;
const TAB: u32 = 0x10000;
const PALETTE: theme::Style = theme::Style {
    primary: &[ARM],
    text: &[201, PREVIEW],
    status: STATUS,
    source: 202,
};

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
    fn GetWindowLongPtrW(hwnd: Handle, index: i32) -> isize;
    fn EnableWindow(hwnd: Handle, value: i32) -> i32;
    fn IsWindow(hwnd: Handle) -> i32;
    fn IsWindowEnabled(hwnd: Handle) -> i32;
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn GetFocus() -> Handle;
    fn SetFocus(hwnd: Handle) -> Handle;
    fn GetDlgCtrlID(hwnd: Handle) -> i32;
    fn GetAncestor(hwnd: Handle, flags: u32) -> Handle;
    fn IsDialogMessageW(hwnd: Handle, msg: *mut Msg) -> i32;
    fn SetForegroundWindow(hwnd: Handle) -> i32;
    fn MoveWindow(hwnd: Handle, x: i32, y: i32, w: i32, h: i32, paint: i32) -> i32;
    fn AdjustWindowRectExForDpi(rect: *mut Rect, style: u32, menu: i32, ex: u32, dpi: u32) -> i32;
    fn GetWindowRect(hwnd: Handle, rect: *mut Rect) -> i32;
    fn GetWindowTextW(hwnd: Handle, text: *mut u16, max: i32) -> i32;
    fn MonitorFromWindow(hwnd: Handle, flags: u32) -> Handle;
    fn GetMonitorInfoW(monitor: Handle, info: *mut MonitorInfo) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetStockObject(kind: i32) -> Handle;
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strikeout: u32,
        charset: u32,
        out: u32,
        clip: u32,
        quality: u32,
        family: u32,
        face: *const u16,
    ) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
}
#[repr(C)]
struct MonitorInfo {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

struct Work {
    choice: Choice,
    cancel: Arc<AtomicBool>,
    handle: JoinHandle<Result<Prepared, String>>,
}

struct Panel {
    hwnd: Handle,
    owner: Handle,
    ci: bool,
    input: Input,
    preferences_generation: u64,
    devices: String,
    title: String,
    choice: Choice,
    root: PathBuf,
    commands: MidiCommands,
    targets: Vec<Selection>,
    selected: Option<Selection>,
    prepare: Option<Work>,
    needs_prepare: bool,
    preview: Option<Prepared>,
    summary: Option<Summary>,
    job: Option<Job>,
    snapshot: Option<Snapshot>,
    completed: Option<Completed>,
    result_work: Option<JoinHandle<Completed>>,
    reviews: reviews::Panel,
    attempt_target: Option<Selection>,
    strip: Option<Strip>,
    close_requested: bool,
    pending_arm: bool,
    pending_refresh: bool,
    uncertain_cleanup: bool,
    error: Option<String>,
    font: Handle,
    dpi: u32,
}

impl Drop for Panel {
    fn drop(&mut self) {
        // Normal close has already joined; this also covers an abnormal
        // outer-pump shutdown. Never detach a native owner or prepare worker.
        if let Some(work) = self.prepare.take() {
            work.cancel.store(true, Ordering::Release);
            let _ = work.handle.join();
        }
        if let Some(job) = self.job.take() {
            job.stop();
            let _ = job.finish_with_snapshot();
        }
        self.strip.take();
        if let Some(work) = self.result_work.take() {
            let _ = work.join();
        }
        self.reviews.finish();
        if self.font != 0 {
            unsafe { DeleteObject(self.font) };
        }
    }
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    static WINDOW: Cell<Handle> = const { Cell::new(0) };
    static DRAINING: Cell<bool> = const { Cell::new(false) };
}

pub(in crate::win) fn available(app: &App) -> bool {
    super::assist_setup::source(app).is_ok()
}

fn child(hwnd: Handle, id: usize) -> Handle {
    unsafe { GetDlgItem(hwnd, id as i32) }
}
fn put(hwnd: Handle, id: usize, value: &str) {
    let control = child(hwnd, id);
    let mut old = [0u16; 2048];
    let n = unsafe { GetWindowTextW(control, old.as_mut_ptr(), old.len() as i32) }.max(0) as usize;
    let new = wide(value);
    if old.get(..n) != Some(&new[..new.len() - 1]) {
        unsafe { SetWindowTextW(control, new.as_ptr()) };
    }
}
fn selection(hwnd: Handle, id: usize) -> Option<usize> {
    usize::try_from(unsafe { SendMessageW(child(hwnd, id), 0x147, 0, 0) }).ok()
}

fn show_choice(hwnd: Handle, id: usize, visible: bool) {
    let control = child(hwnd, id);
    // Re-showing a visible ComboBox from CBN_SELCHANGE can disturb its
    // native selection. Only change visibility, without activating it.
    unsafe {
        if (GetWindowLongPtrW(control, -16) & 0x10000000 != 0) != visible {
            ShowWindow(control, if visible { 8 } else { 0 });
        }
    }
}

impl Panel {
    fn working(&self) -> bool {
        self.job.is_some()
            || self.prepare.is_some()
            || self.result_work.is_some()
            || self.reviews.busy()
    }

    fn request_close(&mut self) {
        self.close_requested = true;
        self.pending_arm = false;
        self.pending_refresh = false;
        self.needs_prepare = false;
        self.preview = None;
        if let Some(work) = &self.prepare {
            work.cancel.store(true, Ordering::Release);
        }
        if let Some(job) = &self.job {
            job.stop();
        }
    }

    fn invalidate_comparison(&mut self) {
        let inherited = self
            .completed
            .as_ref()
            .is_some_and(|result| result.continuation.is_some() || result.offer.is_some());
        if let Some(result) = &mut self.completed {
            result.continuation = None;
            result.offer = None;
        }
        if inherited {
            // A prepare worker or ready object may already contain the
            // previous target's comparison. Revoke that object as well.
            if let Some(work) = &self.prepare {
                work.cancel.store(true, Ordering::Release);
            }
            self.preview = None;
            self.needs_prepare = true;
            self.pending_arm = false;
        }
    }

    fn refresh_targets(&mut self) {
        let previous = self.selected.clone();
        self.targets = if self.ci {
            Vec::new()
        } else {
            match selectable_windows() {
                Ok(rows) => rows,
                Err(error) => {
                    self.error = Some(error);
                    Vec::new()
                }
            }
        };
        self.selected = previous.filter(|old| self.targets.iter().any(|row| row.same_window(old)));
        if self
            .attempt_target
            .as_ref()
            .zip(self.selected.as_ref())
            .is_none_or(|(old, selected)| !old.same_window(selected))
        {
            self.invalidate_comparison();
        }
        unsafe {
            SendMessageW(child(self.hwnd, TARGET), 0x14b, 0, 0);
            SendMessageW(
                child(self.hwnd, TARGET),
                0x143,
                0,
                wide("Выберите конкретное окно").as_ptr() as isize,
            );
            for row in &self.targets {
                SendMessageW(
                    child(self.hwnd, TARGET),
                    0x143,
                    0,
                    wide(&row.label()).as_ptr() as isize,
                );
            }
            let chosen = self
                .selected
                .as_ref()
                .and_then(|old| self.targets.iter().position(|row| row.same_window(old)))
                .map_or(0, |i| i + 1);
            SendMessageW(child(self.hwnd, TARGET), 0x14e, chosen, 0);
        }
    }

    fn begin_prepare(&mut self) {
        if self.close_requested
            || self.prepare.is_some()
            || self.job.is_some()
            || self.result_work.is_some()
            || self.reviews.busy()
            || !self.needs_prepare
        {
            return;
        }
        self.needs_prepare = false;
        self.preview = None;
        self.summary = None;
        self.snapshot = None;
        self.error = None;
        self.reviews.status.clear();
        let input = self.input.clone();
        let choice = self.choice;
        let continuation = self
            .completed
            .as_ref()
            .filter(|result| {
                !choice.fixed
                    && result.ceiling == choice.level
                    && self
                        .attempt_target
                        .as_ref()
                        .zip(self.selected.as_ref())
                        .is_some_and(|(old, current)| old.same_window(current))
            })
            .and_then(|result| result.continuation.clone());
        let cancel = Arc::new(AtomicBool::new(false));
        let token = cancel.clone();
        match thread::Builder::new()
            .name("Game Assist preparation".into())
            .spawn(move || {
                let mut prepared = input.prepare(choice, &token)?;
                if let Some(previous) = continuation {
                    prepared.attempt.continue_series(&previous).map_err(|_| {
                        "Предыдущая игровая попытка больше не соответствует партии.".to_owned()
                    })?;
                }
                Ok(prepared)
            }) {
            Ok(handle) => {
                self.prepare = Some(Work {
                    choice,
                    cancel,
                    handle,
                })
            }
            Err(_) => self.error = Some("Не удалось начать подготовку игровой партии.".into()),
        }
    }

    fn verify_ready(&self, ready: &Prepared) -> Result<(), String> {
        if self.devices != calibrate::keyboards() {
            return Err("Состав клавиатур изменился. Подготовьте игровой Assist снова.".into());
        }
        APP.with(|slot| {
            let slot = slot
                .try_borrow()
                .map_err(|_| "Источник занят другой операцией.")?;
            let app = slot.as_ref().ok_or("Источник больше недоступен.")?;
            if self.preferences_generation != app.assist_preferences.generation() {
                return Err(
                    "Измеренный профиль или настройки изменились. Подготовьте Assist снова.".into(),
                );
            }
            app.assist_preferences.verify_current()?;
            let source = super::assist_setup::source(app)?;
            ready.verify(&source)
        })
    }

    fn arm(&mut self) -> Result<(), String> {
        if self.ci || self.close_requested || self.job.is_some() || self.uncertain_cleanup {
            return Err("Игровой старт недоступен в тестовом или незавершённом сеансе.".into());
        }
        if self.commands.has_ctrl_binding() {
            return Err("Для игрового Assist выберите команды без Ctrl, например F2 / F3 / F4, или управление мышью на панели.".into());
        }
        if let Some(reason) = recovery::status(&self.root).message() {
            return Err(reason.into());
        }
        let target = self
            .selected
            .as_ref()
            .and_then(Selection::refresh)
            .ok_or("Выбранное окно недоступно. Обновите список и выберите его заново.")?;
        let ready = self
            .preview
            .as_ref()
            .ok_or("Дождитесь завершения подготовки.")?;
        if ready.summary.choice != self.choice || !ready.attempt.is_fresh() {
            return Err("Подготовка устарела. Выберите сложность заново.".into());
        }
        self.verify_ready(ready)?;
        let prompt = format!(
            "Окно: {}\n\n{} · исходный темп 100%.\n{}\n\nСядьте за пианино самостоятельно. В выбранном окне нажмите {}. Старт появится на компактной панели рядом с подсказкой ваших клавиш. Отсчёт — 3 секунды.\n\nПауза: {}; остановка: {}. Потеря фокуса остановит сеанс. Разрешить исполнение только в этом окне?",
            target.label(),
            ready.summary.mode(),
            ready.summary.counts_label(),
            self.commands.start_hint(),
            self.commands.label(1),
            self.commands.label(2),
        );
        // Explicit confirmation of the reviewed target. Default No. This
        // dialog never activates the game or sends input on the user's behalf.
        if unsafe {
            MessageBoxW(
                self.hwnd,
                wide(&prompt).as_ptr(),
                wide("Игровой Assist").as_ptr(),
                0x124,
            )
        } != 6
        {
            return Ok(());
        }
        if self.close_requested {
            return Ok(());
        }
        // The native confirmation may pump messages; recheck the exact
        // accepted owner and disk snapshot immediately before opening input.
        self.verify_ready(
            self.preview
                .as_ref()
                .ok_or("Подготовка больше недоступна.")?,
        )?;
        let mut strip = Strip::new(&target, keys::Mapping::Virtual, Mode::Automatic)?;
        let ready = self.preview.take().ok_or("Подготовка больше недоступна.")?;
        let summary = ready.summary;
        let selected = target.clone();
        let job = Job::start(Request {
            diagnostic_root: self.root.clone(),
            attempt: ready.attempt,
            layout: keys::Mapping::Virtual.preparation(),
            target,
            commands: self.commands,
            authorized: true,
        })?;
        self.summary = Some(summary);
        strip.attach_assist(job.ui_handle());
        self.snapshot = Some(job.snapshot());
        self.strip = Some(strip);
        self.job = Some(job);
        self.attempt_target = Some(selected);
        self.completed = None;
        self.reviews.saved = None;
        self.reviews.status.clear();
        self.error = None;
        Ok(())
    }

    fn poll(&mut self) {
        self.reviews.poll();
        if self
            .result_work
            .as_ref()
            .is_some_and(JoinHandle::is_finished)
        {
            match self
                .result_work
                .take()
                .expect("completed result work")
                .join()
            {
                Ok(result) => {
                    if let Err(error) = &result.detail {
                        self.error = Some(error.clone());
                    }
                    self.completed = Some(result);
                }
                Err(_) => {
                    self.error = Some("Не удалось подготовить подробный игровой разбор.".into())
                }
            }
        }
        if self
            .prepare
            .as_ref()
            .is_some_and(|work| work.handle.is_finished())
        {
            let work = self.prepare.take().expect("finished preparation");
            let cancelled = work.cancel.load(Ordering::Acquire);
            let result = work
                .handle
                .join()
                .unwrap_or_else(|_| Err("Подготовка игровой партии прервана.".into()));
            if !self.close_requested
                && !cancelled
                && work.choice == self.choice
                && !self.needs_prepare
            {
                match result {
                    Ok(prepared) => {
                        self.summary = Some(prepared.summary.clone());
                        self.preview = Some(prepared);
                        self.error = None;
                    }
                    Err(error) => self.error = Some(error),
                }
            }
        }
        if let Some(job) = &self.job {
            let snapshot = job.snapshot();
            if let Some(strip) = &mut self.strip {
                if let Err(error) = strip.sync_assist(&snapshot) {
                    job.fail(error);
                }
            }
            self.snapshot = Some(snapshot);
        }
        if self.job.as_ref().is_some_and(Job::finished) {
            let job = self.job.take().expect("finished game attempt");
            let (snapshot, result, attempt) = job.finish_with_attempt();
            self.uncertain_cleanup |= !snapshot.cleanup_confirmed;
            self.error = result.err().or_else(|| snapshot.error.clone());
            self.snapshot = Some(snapshot);
            self.strip = None;
            if let Some(attempt) = attempt {
                let input = self.input.clone();
                let title = self.title.clone();
                let target = self
                    .attempt_target
                    .as_ref()
                    .map(Selection::label)
                    .unwrap_or_default();
                match thread::Builder::new()
                    .name("Game Assist result".into())
                    .spawn(move || input.completed(attempt, &title, &target))
                {
                    Ok(work) => self.result_work = Some(work),
                    Err(_) => {
                        self.error = Some("Не удалось начать подготовку игрового разбора.".into())
                    }
                }
            }
            // A new attempt always needs an explicit prepare and Arm.
            // Neither focus return nor terminal polling restarts input.
        }
        if self.close_requested {
            return;
        }
        if std::mem::take(&mut self.pending_refresh) && self.job.is_none() {
            self.refresh_targets();
        }
        self.begin_prepare();
        if std::mem::take(&mut self.pending_arm) {
            if let Err(error) = self.arm() {
                self.error = Some(error);
            }
        }
    }

    fn command(&mut self, id: usize, notification: usize) {
        if self.close_requested {
            return;
        }
        if matches!(id, CANCEL | 2) && notification == 0 {
            self.request_close();
            return;
        }
        if id == STOP && notification == 0 {
            if let Some(job) = &self.job {
                job.stop();
            }
            return;
        }
        if self.job.is_some() {
            return;
        }
        if self.result_work.is_some() || self.reviews.busy() {
            return;
        }
        if id == SAVE_REVIEW && notification == 0 && self.reviews.saved.is_none() {
            if let Some(Ok(detail)) = self.completed.as_ref().map(|result| &result.detail) {
                self.reviews.save(detail.clone());
            }
            return;
        }
        if id == ACCEPT_LEVEL && notification == 0 {
            if let Some(result) = self.completed.as_mut() {
                if let Some(level) = result.offer.take() {
                    result.continuation = None;
                    self.choice = Choice {
                        level,
                        fixed: false,
                        speed: 100,
                    };
                    if let Some(work) = &self.prepare {
                        work.cancel.store(true, Ordering::Release);
                    }
                    self.preview = None;
                    self.needs_prepare = true;
                    self.pending_arm = false;
                    unsafe {
                        SendMessageW(
                            child(self.hwnd, DIFFICULTY),
                            0x14e,
                            self.choice.difficulty(),
                            0,
                        );
                        SendMessageW(child(self.hwnd, LEVEL), 0x14e, level as usize, 0);
                    }
                }
            }
            return;
        }
        if id == REFRESH && notification == 0 {
            self.pending_refresh = true;
        }
        if id == TARGET && notification == 1 {
            self.selected = selection(self.hwnd, TARGET)
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| self.targets.get(i))
                .cloned();
            if self
                .attempt_target
                .as_ref()
                .zip(self.selected.as_ref())
                .is_none_or(|(old, selected)| !old.same_window(selected))
            {
                self.invalidate_comparison();
            }
        }
        if matches!(id, DIFFICULTY | LEVEL) && notification == 1 {
            if let Some(choice) = selection(self.hwnd, DIFFICULTY)
                .zip(selection(self.hwnd, LEVEL))
                .and_then(|(difficulty, ceiling)| Choice::selected(difficulty, ceiling, 3))
            {
                if choice != self.choice {
                    self.choice = choice;
                    if let Some(work) = &self.prepare {
                        work.cancel.store(true, Ordering::Release);
                    }
                    self.preview = None;
                    self.needs_prepare = true;
                    self.pending_arm = false;
                    if let Some(result) = &mut self.completed {
                        result.continuation = None;
                        result.offer = None;
                    }
                }
            }
        }
        if matches!(id, ARM | 1) && notification == 0 && self.prepare.is_none() {
            if self.preview.is_some() {
                self.pending_arm = true;
            } else if self.snapshot.is_some() || self.error.is_some() {
                self.needs_prepare = true;
            }
        }
    }

    fn update(&self) {
        let busy = self.job.is_some()
            || self.close_requested
            || self.result_work.is_some()
            || self.reviews.busy();
        put(self.hwnd, PROFILE, &self.input.profile_label());
        put(
            self.hwnd,
            PREVIEW,
            &self.summary.as_ref().map_or_else(
                || {
                    if self.error.is_some() && self.prepare.is_none() && !self.needs_prepare {
                        "Подготовка остановлена. Исходная партия сохранена.".into()
                    } else {
                        "Проверяем назначение нот, клавиш и вариантов фраз…".into()
                    }
                },
                Summary::counts_label,
            ),
        );
        let status = if self.close_requested {
            "Завершаем сеанс и освобождаем собственные клавиши…".into()
        } else if self.result_work.is_some() {
            "Подготавливаем игровой разбор по завершённой попытке…".into()
        } else if !self.reviews.status.is_empty() {
            self.reviews.status.clone()
        } else if let Some(error) = &self.error {
            error.clone()
        } else if self.prepare.is_some() || self.needs_prepare {
            "Подготовка… Исходная партия и локальная попытка сохранены.".into()
        } else if let Some(snapshot) = &self.snapshot {
            snapshot_label(snapshot)
        } else if self.preview.is_some() {
            if self.ci {
                "Предварительная проверка готова. В автоматической проверке игровой ввод отключён."
                    .into()
            } else if self.selected.is_none() {
                "Партия готова. Выберите конкретное окно игры.".into()
            } else {
                "Партия готова. После разрешения сеанса перейдите в выбранное окно и нажмите Старт."
                    .into()
            }
        } else {
            "Выберите сложность для подготовки новой партии.".into()
        };
        put(self.hwnd, STATUS, &status);
        let offer = self.completed.as_ref().and_then(|result| result.offer);
        put(
            self.hwnd,
            ACCEPT_LEVEL,
            &offer.map_or_else(
                || "Повышение пока не предложено".into(),
                |level| format!("Принять уровень «{}»", level.label()),
            ),
        );
        put(
            self.hwnd,
            SAVE_REVIEW,
            if self.reviews.saved.is_some() {
                "Разбор сохранён"
            } else {
                "Сохранить игровой разбор"
            },
        );
        put(
            self.hwnd,
            ARM,
            if self.preview.is_some() {
                "Разрешить сеанс"
            } else if self.snapshot.is_some() || self.error.is_some() {
                "Подготовить заново"
            } else {
                "Подготовка…"
            },
        );
        put(
            self.hwnd,
            COMMANDS,
            &format!(
                "Старт: {} · Пауза: {} · Стоп: {} · доступны и кнопки игровой панели",
                self.commands.label(0),
                self.commands.label(1),
                self.commands.label(2)
            ),
        );
        unsafe {
            for id in [DIFFICULTY, TARGET, REFRESH] {
                EnableWindow(child(self.hwnd, id), i32::from(!busy));
            }
            show_choice(self.hwnd, LEVEL, !self.choice.fixed);
            show_choice(self.hwnd, LEVEL_LABEL, !self.choice.fixed);
            EnableWindow(
                child(self.hwnd, LEVEL),
                i32::from(!busy && !self.choice.fixed),
            );
            let can_arm = !busy
                && self.prepare.is_none()
                && !self.needs_prepare
                && !self.uncertain_cleanup
                && ((self.preview.is_some() && self.selected.is_some() && !self.ci)
                    || (self.preview.is_none()
                        && (self.snapshot.is_some() || self.error.is_some())));
            EnableWindow(child(self.hwnd, ARM), i32::from(can_arm));
            EnableWindow(child(self.hwnd, STOP), i32::from(self.job.is_some()));
            EnableWindow(child(self.hwnd, CANCEL), i32::from(!self.close_requested));
            EnableWindow(
                child(self.hwnd, SAVE_REVIEW),
                i32::from(
                    !busy
                        && self
                            .completed
                            .as_ref()
                            .is_some_and(|result| result.detail.is_ok())
                        && self.reviews.saved.is_none(),
                ),
            );
            EnableWindow(
                child(self.hwnd, ACCEPT_LEVEL),
                i32::from(!busy && offer.is_some()),
            );
        }
    }

    fn metric(&self, key: usize) -> isize {
        match key {
            1 => isize::from(self.preview.is_some()),
            2 => self.choice.difficulty() as isize,
            3 => self.choice.level as isize,
            4 => self.choice.speed as isize,
            5 => self
                .summary
                .as_ref()
                .map_or(-1, |s| s.counts.human as isize),
            6 => self
                .summary
                .as_ref()
                .map_or(-1, |s| s.counts.automatic as isize),
            7 => isize::from(self.job.is_some()),
            8 => self.dpi as isize,
            9 => isize::from(self.selected.is_some()),
            10 => isize::from(self.close_requested),
            11 => isize::from(self.uncertain_cleanup),
            12 => isize::from(
                self.completed
                    .as_ref()
                    .is_some_and(|result| result.detail.is_ok()),
            ),
            13 => self
                .completed
                .as_ref()
                .and_then(|result| result.offer)
                .map_or(-1, |level| level as isize),
            14 => isize::from(self.reviews.saved.is_some()),
            _ => -1,
        }
    }
}

fn snapshot_label(snapshot: &Snapshot) -> String {
    let elapsed =
        snapshot.frame.saturating_sub(snapshot.origin_frame) / u64::from(pianino_preview::RATE);
    let state = match snapshot.phase {
        GamePhase::Preparing => "Подготавливаем выбранное окно и исполнение",
        GamePhase::AwaitingStart => {
            "Готово. Сядьте за пианино, отпустите клавиши, затем нажмите Старт"
        }
        GamePhase::Playing if snapshot.frame < snapshot.origin_frame => "Отсчёт перед исполнением",
        GamePhase::Playing => "Исполнение · играйте выделенную партию",
        GamePhase::Paused => "Пауза · требуется отдельное Продолжить",
        GamePhase::Cleaning => "Освобождаем клавиши и завершаем сеанс",
        GamePhase::Closed if !snapshot.cleanup_confirmed => {
            "Очистка не подтверждена. Повторный запуск заблокирован"
        }
        GamePhase::Closed if snapshot.completed => "Игровая попытка завершена",
        GamePhase::Closed => "Игровая попытка остановлена",
    };
    if let Some(score) = snapshot.score {
        format!(
            "{state}. {elapsed} с · попаданий {} · пропусков {} · лишних {} · очков {}. Игровой результат.",
            score.results.hits(),
            score.results.miss,
            score.results.wrong,
            score.points
        )
    } else {
        state.into()
    }
}

struct Control {
    id: usize,
    class: &'static str,
    text: &'static str,
    style: u32,
    rect: [i32; 4],
}
fn controls() -> [Control; 19] {
    let c = |id, class, text, style, rect| Control {
        id,
        class,
        text,
        style,
        rect,
    };
    [
        c(
            201,
            "STATIC",
            "Полуавтоматически · игра",
            0,
            [20, 14, 680, 28],
        ),
        c(202, "STATIC", "", 0, [20, 50, 680, 28]),
        c(PROFILE, "STATIC", "", 0, [20, 82, 680, 28]),
        c(203, "STATIC", "Сложность", 0, [20, 122, 150, 24]),
        c(
            DIFFICULTY,
            "COMBOBOX",
            "",
            TAB | 3 | 0x200000,
            [180, 116, 290, 220],
        ),
        c(
            LEVEL_LABEL,
            "STATIC",
            "Верхний уровень",
            0,
            [20, 164, 150, 24],
        ),
        c(
            LEVEL,
            "COMBOBOX",
            "",
            TAB | 3 | 0x200000,
            [180, 158, 290, 200],
        ),
        c(
            205,
            "STATIC",
            "Темп исходной композиции: 100% · отсчёт перед началом: 3 с",
            0,
            [20, 201, 680, 24],
        ),
        c(208, "STATIC", "Игровое окно", 0, [20, 235, 150, 24]),
        c(
            TARGET,
            "COMBOBOX",
            "",
            TAB | 3 | 0x200000,
            [180, 229, 380, 220],
        ),
        c(
            REFRESH,
            "BUTTON",
            "Обновить",
            TAB | 0xb,
            [570, 228, 130, 32],
        ),
        c(PREVIEW, "STATIC", "", 0, [20, 273, 680, 40]),
        c(STATUS, "STATIC", "", 0, [20, 315, 680, 56]),
        c(COMMANDS, "STATIC", "", 0, [20, 376, 680, 38]),
        c(
            CANCEL,
            "BUTTON",
            "Вернуться в студию",
            TAB | 0xb,
            [20, 460, 190, 34],
        ),
        c(
            SAVE_REVIEW,
            "BUTTON",
            "Сохранить игровой разбор",
            TAB | 0xb,
            [20, 420, 290, 34],
        ),
        c(
            ACCEPT_LEVEL,
            "BUTTON",
            "Повышение пока не предложено",
            TAB | 0xb,
            [320, 420, 380, 34],
        ),
        c(STOP, "BUTTON", "Стоп", TAB | 0xb, [400, 460, 130, 34]),
        c(ARM, "BUTTON", "Подготовка…", TAB | 0xb, [540, 460, 160, 34]),
    ]
}

extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if let Some(value) = theme::message(hwnd, msg, wp, lp, PALETTE) {
        return value;
    }
    match msg {
        0x111 => {
            if modal_owner::open_for(hwnd) {
                PANEL.with(|slot| {
                    if let Ok(mut slot) = slot.try_borrow_mut() {
                        if let Some(panel) = slot.as_mut().filter(|p| p.hwnd == hwnd) {
                            panel.command(wp & 0xffff, wp >> 16);
                        }
                    }
                });
            }
            0
        }
        0x10 => {
            PANEL.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some(panel) = slot.as_mut().filter(|p| p.hwnd == hwnd) {
                        panel.request_close();
                    }
                }
            });
            0
        }
        0x113 if wp == TIMER => 0,
        2 => {
            accessibility::release_window_map(hwnd);
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x82 => {
            modal_owner::detached(hwnd);
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x2e0 => {
            let owner = PANEL.with(|slot| {
                slot.try_borrow()
                    .ok()
                    .and_then(|slot| slot.as_ref().filter(|p| p.hwnd == hwnd).map(|p| p.owner))
            });
            if let Some(owner) = owner {
                layout(hwnd, owner);
            }
            0
        }
        METRIC => PANEL.with(|slot| {
            slot.try_borrow()
                .ok()
                .and_then(|slot| {
                    slot.as_ref()
                        .filter(|p| p.hwnd == hwnd && p.ci)
                        .map(|p| p.metric(wp))
                })
                .unwrap_or(-1)
        }),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

pub(in crate::win) fn open(owner: Handle, app: &mut App) -> Result<(), String> {
    let existing = WINDOW.get();
    if existing != 0 {
        unsafe { SetForegroundWindow(existing) };
        return Ok(());
    }
    if !available(app) || unsafe { IsWindowEnabled(owner) == 0 } {
        return Err(
            "Остановите исполнение и закройте текущую операцию перед подготовкой игры.".into(),
        );
    }
    app.assist_preferences.retry_read()?;
    let settings = app.assist_preferences.settings();
    app.assist_preferences.verify_current()?;
    let source = super::assist_setup::source(app)?;
    let input = Input::capture_accepted(&source, settings)?;
    let choice = Choice {
        speed: 100,
        ..settings.choice
    };
    let commands = MidiCommands::from_shortcuts([app.keys.0[0], app.keys.0[1], app.keys.0[2]]);
    commands
        .validate(&keys::Mapping::Virtual.preparation())
        .map_err(str::to_owned)?;
    let root = music::directory(app.ci)
        .ok_or("Папка профиля недоступна.")?
        .join("P09");
    let mut reviews = reviews::Panel::default();
    reviews.attach(music::directory(app.ci), app.ci);
    let class = wide("Pianino.Neon.Assist.Game");
    let module = unsafe { GetModuleHandleW(null()) };
    if !REGISTERED.get() {
        let class = Class {
            size: size_of::<Class>() as u32,
            style: 3,
            proc,
            cls: 0,
            extra: 0,
            module,
            icon: 0,
            cursor: unsafe { LoadCursorW(0, 32512) },
            background: 0,
            menu: null(),
            name: class.as_ptr(),
            small: 0,
        };
        if unsafe { RegisterClassExW(&class) } == 0 {
            return Err("Не удалось создать окно игрового Assist.".into());
        }
        REGISTERED.set(true);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            EX,
            class.as_ptr(),
            wide("Pianino Studio · Игровой Assist").as_ptr(),
            STYLE,
            i32::MIN,
            i32::MIN,
            WIDTH,
            HEIGHT,
            owner,
            0,
            module,
            0,
        )
    };
    if hwnd == 0 {
        return Err("Не удалось открыть игровой Assist.".into());
    }
    PANEL.with(|slot| {
        slot.replace(Some(Panel {
            hwnd,
            owner,
            ci: app.ci,
            input,
            preferences_generation: app.assist_preferences.generation(),
            devices: calibrate::keyboards(),
            title: app.title.clone(),
            choice,
            root,
            commands,
            targets: Vec::new(),
            selected: None,
            prepare: None,
            needs_prepare: true,
            preview: None,
            summary: None,
            job: None,
            snapshot: None,
            completed: None,
            result_work: None,
            reviews,
            attempt_target: None,
            strip: None,
            close_requested: false,
            pending_arm: false,
            pending_refresh: true,
            uncertain_cleanup: false,
            error: None,
            font: 0,
            dpi: 96,
        }))
    });
    WINDOW.set(hwnd);
    for control in controls() {
        if unsafe {
            CreateWindowExW(
                0,
                wide(control.class).as_ptr(),
                wide(control.text).as_ptr(),
                0x50000000 | control.style,
                0,
                0,
                0,
                0,
                hwnd,
                control.id,
                module,
                0,
            )
        } == 0
        {
            unsafe { DestroyWindow(hwnd) };
            reap(hwnd);
            return Err("Не удалось создать элементы игрового Assist.".into());
        }
    }
    put(hwnd, 202, &app.title);
    for level in Level::ALL {
        for id in [DIFFICULTY, LEVEL] {
            unsafe {
                SendMessageW(
                    child(hwnd, id),
                    0x143,
                    0,
                    wide(level.label()).as_ptr() as isize,
                )
            };
        }
    }
    unsafe {
        SendMessageW(
            child(hwnd, DIFFICULTY),
            0x143,
            0,
            wide("Адаптивный").as_ptr() as isize,
        );
        SendMessageW(child(hwnd, DIFFICULTY), 0x14e, choice.difficulty(), 0);
        SendMessageW(child(hwnd, LEVEL), 0x14e, choice.level as usize, 0);
    }
    theme::refresh(hwnd);
    layout(hwnd, owner);
    if !modal_owner::claim(owner, hwnd) {
        unsafe { DestroyWindow(hwnd) };
        reap(hwnd);
        return Err("Другое окно уже использует студию.".into());
    }
    if unsafe { SetTimer(hwnd, TIMER, 50, 0) } == 0 {
        PANEL.with(|slot| {
            if let Some(panel) = slot.borrow_mut().as_mut() {
                panel.request_close();
            }
        });
        modal_owner::request(hwnd);
        return Err("Не удалось запустить наблюдение окна игрового Assist.".into());
    }
    unsafe {
        EnableWindow(owner, 0);
        ShowWindow(hwnd, 5);
        SetForegroundWindow(hwnd);
        SetFocus(child(hwnd, DIFFICULTY));
    }
    Ok(())
}

pub(in crate::win) fn dialog_message(message: &mut Msg) -> bool {
    let hwnd = WINDOW.get();
    if hwnd == 0 || unsafe { GetAncestor(message.hwnd, 2) } != hwnd {
        return false;
    }
    if message.msg == 0x100 && message.wp == 27 {
        if message.lp & (1 << 30) == 0 {
            let focus = unsafe { GetDlgCtrlID(GetFocus()) } as usize;
            if matches!(focus, DIFFICULTY | LEVEL | TARGET)
                && unsafe { SendMessageW(child(hwnd, focus), 0x157, 0, 0) } != 0
            {
                unsafe { SendMessageW(child(hwnd, focus), 0x14f, 0, 0) };
            } else {
                unsafe { SendMessageW(child(hwnd, CANCEL), 0xf5, 0, 0) };
            }
        }
        return true;
    }
    unsafe { IsDialogMessageW(hwnd, message) != 0 }
}

/// Return false only while a destroyed native window still has an owner
/// being joined. The parent remains disabled until independent cleanup ends.
pub(in crate::win) fn reap(hwnd: Handle) -> bool {
    if WINDOW.get() != hwnd {
        return true;
    }
    if unsafe { IsWindow(hwnd) != 0 } {
        return false;
    }
    PANEL.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return false;
        };
        if let Some(panel) = slot.as_mut().filter(|p| p.hwnd == hwnd) {
            panel.request_close();
            panel.poll();
            if panel.working() {
                return false;
            }
        }
        slot.take();
        WINDOW.set(0);
        true
    })
}

pub(in crate::win) fn drain() {
    if DRAINING.replace(true) {
        return;
    }
    let hwnd = WINDOW.get();
    if hwnd != 0 {
        if unsafe { IsWindow(hwnd) == 0 } {
            reap(hwnd);
        } else {
            let close = PANEL.with(|slot| {
                let Ok(mut slot) = slot.try_borrow_mut() else {
                    return false;
                };
                let Some(panel) = slot.as_mut().filter(|p| p.hwnd == hwnd) else {
                    return false;
                };
                panel.poll();
                panel.update();
                panel.close_requested && !panel.working()
            });
            if close {
                unsafe { KillTimer(hwnd, TIMER) };
                modal_owner::request(hwnd);
            }
        }
    }
    DRAINING.set(false);
}

pub(in crate::win) fn close_all() {
    let hwnd = WINDOW.replace(0);
    let panel = PANEL.with(|slot| slot.borrow_mut().take());
    // Drop joins and cancels on the outer pump, before native destruction.
    drop(panel);
    if hwnd != 0 {
        unsafe {
            KillTimer(hwnd, TIMER);
            DestroyWindow(hwnd);
        }
    }
}

fn scaled(value: i32, dpi: u32) -> i32 {
    value * dpi as i32 / 96
}
fn layout(hwnd: Handle, owner: Handle) {
    let Some(_layout) = modal_owner::LayoutGuard::enter() else {
        return;
    };
    let os_dpi = unsafe { GetDpiForWindow(owner).max(96) };
    let mut frame = Rect::default();
    let mut info = MonitorInfo {
        size: size_of::<MonitorInfo>() as u32,
        monitor: Rect::default(),
        work: Rect::default(),
        flags: 0,
    };
    let mut origin = Rect::default();
    let mut dpi = os_dpi;
    unsafe {
        AdjustWindowRectExForDpi(&mut frame, STYLE, 0, EX, os_dpi);
        GetWindowRect(owner, &mut origin);
        let has_monitor = GetMonitorInfoW(MonitorFromWindow(owner, 2), &mut info) != 0;
        if has_monitor {
            dpi = dpi
                .min(
                    ((info.work.r - info.work.l - (frame.r - frame.l) - 8).max(1) * 96 / WIDTH)
                        as u32,
                )
                .min(
                    ((info.work.b - info.work.t - (frame.b - frame.t) - 8).max(1) * 96 / HEIGHT)
                        as u32,
                )
                .max(48);
        }
        let width = scaled(WIDTH, dpi) + frame.r - frame.l;
        let height = scaled(HEIGHT, dpi) + frame.b - frame.t;
        let [x, y] = placement::centered(
            [origin.l, origin.t, origin.r, origin.b],
            [width, height],
            has_monitor.then_some([info.work.l, info.work.t, info.work.r, info.work.b]),
        );
        SetWindowPos(hwnd, 0, x, y, width, height, 0x14);
    }
    let font = unsafe {
        CreateFontW(
            -scaled(14, dpi),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Segoe UI").as_ptr(),
        )
    };
    let old = PANEL.with(|slot| {
        slot.try_borrow_mut().ok().and_then(|mut slot| {
            let panel = slot.as_mut().filter(|p| p.hwnd == hwnd)?;
            panel.dpi = dpi;
            Some(std::mem::replace(&mut panel.font, font))
        })
    });
    let Some(old) = old else {
        if font != 0 {
            unsafe { DeleteObject(font) };
        }
        return;
    };
    for control in controls() {
        let [x, y, w, h] = control.rect.map(|value| scaled(value, dpi));
        unsafe {
            MoveWindow(child(hwnd, control.id), x, y, w, h, 1);
            SendMessageW(
                child(hwnd, control.id),
                0x30,
                if font == 0 { GetStockObject(17) } else { font },
                1,
            );
        }
    }
    if old != 0 {
        unsafe { DeleteObject(old) };
    }
}
