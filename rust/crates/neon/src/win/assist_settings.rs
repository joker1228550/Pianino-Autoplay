//! Ordinary local Assist preparation. The current take stays intact until an
//! explicit Start publishes the exact previewed choice on the outer UI pump.
//! Native lists retain Windows keyboard navigation and accessibility roles.
use super::playback_settings::theme;
use super::*;
use crate::training::setup::{Choice, preview_label};
use crate::training::{preferences, profile};
use pianino_midi::{Project, project_file};
use pianino_preview::practice::Level;
use std::{cell::Cell, sync::Arc};

const DIFFICULTY: usize = 1001;
const LEVEL: usize = 1002;
const SPEED: usize = 1003;
const PREVIEW: usize = 1004;
const STATUS: usize = 1005;
const START: usize = 1006;
const CANCEL: usize = 1007;
const PROFILE: usize = 1008;
const SELECT_PROFILE: usize = 1009;
const BASE_PROFILE: usize = 1010;
const LEVEL_LABEL: usize = 204;
const METRIC: u32 = 0x81e4;
const WIDTH: i32 = 680;
const HEIGHT: i32 = 510;
const STYLE: u32 = 0x00ca0000;
const EX: u32 = 0x00010000;
const TAB: u32 = 0x10000;
const PALETTE: theme::Style = theme::Style {
    primary: &[START],
    text: &[201, PREVIEW, PROFILE],
    status: STATUS,
    source: 202,
};

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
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

#[derive(Clone)]
struct Input {
    project: Project,
    project_digest: [u8; 32],
    bank: Arc<Bank>,
    tone: pianino_preview::Tone,
    keyboard: keys::Mapping,
    skill: Option<pianino_assist::fixed::Skill>,
    baseline_skill: Option<Vec<u8>>,
    selection: Option<profile::Selection>,
    selection_error: Option<&'static str>,
    devices: String,
    hints: bool,
    training_owner: Option<u64>,
}

fn project_digest(project: &Project) -> Result<[u8; 32], &'static str> {
    project_file::encode_layers(project, [None, None], 0, "assist-setup")
        .map(|bytes| project_file::sha256(&bytes))
}

impl Input {
    fn capture(app: &App) -> Result<Self, &'static str> {
        Ok(Self {
            project: app.book.project.clone(),
            project_digest: project_digest(&app.book.project)?,
            bank: app.bank.clone(),
            tone: app.sound.applied,
            keyboard: app.keyboard,
            skill: app.practice.as_ref().and_then(|t| t.skill.clone()),
            baseline_skill: app
                .practice
                .as_ref()
                .and_then(|t| t.skill.as_ref().map(|skill| skill.identity_bytes())),
            selection: None,
            selection_error: None,
            devices: calibrate::keyboards(),
            hints: app.practice.as_ref().is_none_or(|t| t.hints),
            training_owner: app.practice.as_ref().map(|t| t.reviews.owner),
        })
    }

    fn matches(&self, app: &App) -> bool {
        project_digest(&app.book.project).ok() == Some(self.project_digest)
            && self.training_owner == app.practice.as_ref().map(|t| t.reviews.owner)
            && self.keyboard == app.keyboard
            && self.tone == app.sound.applied
            && Arc::ptr_eq(&self.bank, &app.bank)
            && self.baseline_skill
                == app
                    .practice
                    .as_ref()
                    .and_then(|t| t.skill.as_ref().map(|skill| skill.identity_bytes()))
    }

    fn prepare(&self, choice: Choice) -> Result<source::PreparedDocument, &'static str> {
        self.verify_profile()?;
        source::PreparedDocument::with_training(
            &self.project,
            self.bank.clone(),
            self.tone,
            Some(source::StartupTraining {
                level: choice.name().into(),
                speed: choice.speed,
                hints: self.hints,
                fixed: choice.fixed,
                keyboard: self.keyboard,
                skill: self.skill.clone(),
            }),
        )
    }

    fn verify_profile(&self) -> Result<(), &'static str> {
        if let Some(error) = self.selection_error {
            return Err(error);
        }
        if self.skill.is_some() && self.devices != calibrate::keyboards() {
            return Err("Состав клавиатур изменился. Выберите профиль навыка снова.");
        }
        if let Some(selection) = &self.selection {
            selection.verify(self.keyboard)?;
        }
        Ok(())
    }
}

struct Panel {
    hwnd: Handle,
    owner: Handle,
    ci: bool,
    input: Input,
    choice: Choice,
    preview: Result<source::PreparedDocument, &'static str>,
    accepted: bool,
    font: Handle,
    dpi: u32,
    preference_path: Option<PathBuf>,
    warning: Option<String>,
}
impl Drop for Panel {
    fn drop(&mut self) {
        if self.font != 0 {
            // All child controls have been destroyed before the panel is reaped.
            unsafe { DeleteObject(self.font) };
        }
    }
}

struct Pending {
    owner: Handle,
    input: Input,
    prepared: source::PreparedDocument,
    choice: Choice,
    preference_path: Option<PathBuf>,
}
thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
    static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    static WINDOW: Cell<Handle> = const { Cell::new(0) };
    static PICK_PROFILE: Cell<bool> = const { Cell::new(false) };
}

fn preference_path(ci: bool) -> Option<PathBuf> {
    if ci {
        std::env::var_os("PIANINO_ASSIST_PREFERENCES")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    } else {
        sc::location().map(|path| path.with_file_name(preferences::NAME))
    }
}

pub(super) fn available(app: &App) -> bool {
    source_available(app) && app.game.active.is_none()
}

/// Shared stopped-owner guard. Local Assist requires the source version;
/// offline game preparation separately requires an accepted game Review.
pub(super) fn source_available(app: &App) -> bool {
    !app.state.busy()
        && !app.player.read().0.busy()
        && !app.book.is_home()
        && !app.book.open
        && !app.book.dirty()
        && !app.loading.active()
        && app.pending.is_none()
        && app.pressed.is_none()
        && app.manual.is_none()
        && !app.placement.editing()
        && !app.calibration.active()
        && !app.game.open
        && !app.sound.open
        && app.midi.step == 0
        && app.preferences.is_none()
        && app.data.is_none()
        && app.catalog.is_none()
        && app.music.is_none()
        && app.appearance.panel.is_none()
        && app.history.panel.is_none()
        && app.practice.as_ref().is_none_or(|t| {
            !t.active
                && !t.is_saved_clip_active()
                && !t.reviews.opened()
                && !t.reviews.busy()
                && t.desk.as_ref().is_none_or(|d| d.backup.is_none())
        })
}

fn child(hwnd: Handle, id: usize) -> Handle {
    unsafe { GetDlgItem(hwnd, id as i32) }
}
fn put(hwnd: Handle, id: usize, value: &str) {
    unsafe { SetWindowTextW(child(hwnd, id), wide(value).as_ptr()) };
}
fn selection(hwnd: Handle, id: usize) -> Option<usize> {
    usize::try_from(unsafe { SendMessageW(child(hwnd, id), 0x147, 0, 0) }).ok()
}

impl Panel {
    fn update(&self) {
        put(
            self.hwnd,
            PROFILE,
            &profile::summary(self.input.skill.as_ref()),
        );
        put(
            self.hwnd,
            SELECT_PROFILE,
            &self.input.selection.as_ref().map_or_else(
                || "Выбрать профиль навыка…".to_owned(),
                |selection| format!("Профиль: {}", selection.label()),
            ),
        );
        let counts = self
            .preview
            .as_ref()
            .ok()
            .and_then(|prepared| prepared.assist_counts());
        put(
            self.hwnd,
            PREVIEW,
            &counts.map_or_else(
                || "На старте: партия пока недоступна.".into(),
                |(human, accompaniment)| preview_label(human, accompaniment),
            ),
        );
        let status = if let Err(reason) = &self.preview {
            *reason
        } else if self.choice.fixed {
            "Фиксированная партия. Выбранная сложность сохраняется до конца исполнения."
        } else {
            "Во время игры сложность не поднимется выше выбранной. Доли показаны на старте."
        };
        let status = if let Some(warning) = &self.warning {
            format!("{warning}\n{status}")
        } else {
            status.to_owned()
        };
        put(self.hwnd, STATUS, &status);
        unsafe {
            ShowWindow(
                child(self.hwnd, LEVEL),
                if self.choice.fixed { 0 } else { 5 },
            );
            ShowWindow(
                child(self.hwnd, LEVEL_LABEL),
                if self.choice.fixed { 0 } else { 5 },
            );
            EnableWindow(child(self.hwnd, LEVEL), i32::from(!self.choice.fixed));
            EnableWindow(child(self.hwnd, START), i32::from(self.preview.is_ok()));
            EnableWindow(
                child(self.hwnd, BASE_PROFILE),
                i32::from(self.input.skill.is_some() || self.input.selection_error.is_some()),
            );
        }
        invalidate(self.hwnd);
    }

    fn command(&mut self, id: usize, notification: usize) -> bool {
        if id == SELECT_PROFILE && notification == 0 {
            // The outer message pump opens the native picker. A synchronous
            // UIA Invoke callback never nests a file dialog or starts a take.
            PICK_PROFILE.set(true);
            return false;
        }
        if id == BASE_PROFILE && notification == 0 {
            self.input.skill = None;
            self.input.selection = None;
            self.input.selection_error = None;
            self.warning = None;
            self.preview = self.input.prepare(self.choice);
            self.update();
            return false;
        }
        if matches!(id, CANCEL | 2) && notification == 0 {
            self.accepted = false;
            return true;
        }
        if matches!(id, START | 1) && notification == 0 {
            if self.preview.is_ok() {
                self.accepted = true;
                return true;
            }
            return false;
        }
        if matches!(id, DIFFICULTY | LEVEL | SPEED) && notification == 1 {
            let choice = selection(self.hwnd, DIFFICULTY)
                .zip(selection(self.hwnd, LEVEL))
                .zip(selection(self.hwnd, SPEED))
                .and_then(|((difficulty, ceiling), speed)| {
                    Choice::selected(difficulty, ceiling, speed)
                });
            if let Some(choice) = choice {
                self.choice = choice;
                self.preview = self.input.prepare(choice);
            } else {
                self.preview = Err("Выберите доступную сложность, уровень и темп.");
            }
            self.update();
        }
        false
    }

    fn metric(&self, key: usize) -> isize {
        let counts = self
            .preview
            .as_ref()
            .ok()
            .and_then(|prepared| prepared.assist_counts());
        match key {
            1 => isize::from(self.preview.is_ok()),
            2 => self.choice.difficulty() as isize,
            3 => self.choice.level as isize,
            4 => self.choice.speed as isize,
            5 => counts.map_or(-1, |(human, _)| human as isize),
            6 => counts.map_or(-1, |(_, backing)| backing as isize),
            7 => isize::from(self.accepted),
            8 => self.dpi as isize,
            9 => isize::from(self.input.skill.is_some()),
            10 => isize::from(self.input.selection.is_some()),
            _ => -1,
        }
    }
}

struct Control {
    id: usize,
    class: &'static str,
    text: &'static str,
    style: u32,
    rect: [i32; 4],
}
fn controls() -> [Control; 15] {
    let c = |id, class, text, style, rect| Control {
        id,
        class,
        text,
        style,
        rect,
    };
    [
        c(201, "STATIC", "Assist · Обзор", 0, [20, 14, 640, 28]),
        c(
            202,
            "STATIC",
            "Выберите партию для следующего исполнения. Начать — Enter или F2.",
            0,
            [20, 50, 640, 34],
        ),
        c(PROFILE, "STATIC", "", 0, [20, 84, 640, 44]),
        c(
            SELECT_PROFILE,
            "BUTTON",
            "Выбрать профиль навыка…",
            TAB | 0xb,
            [20, 136, 400, 34],
        ),
        c(
            BASE_PROFILE,
            "BUTTON",
            "Базовая помощь",
            TAB | 0xb,
            [440, 136, 220, 34],
        ),
        c(203, "STATIC", "Сложность", 0, [20, 194, 150, 24]),
        c(
            DIFFICULTY,
            "COMBOBOX",
            "",
            TAB | 3 | 0x200000,
            [180, 188, 300, 220],
        ),
        c(
            LEVEL_LABEL,
            "STATIC",
            "Потолок помощи",
            0,
            [20, 242, 150, 24],
        ),
        c(
            LEVEL,
            "COMBOBOX",
            "",
            TAB | 3 | 0x200000,
            [180, 236, 300, 190],
        ),
        c(205, "STATIC", "Темп", 0, [20, 290, 150, 24]),
        c(
            SPEED,
            "COMBOBOX",
            "",
            TAB | 3 | 0x200000,
            [180, 284, 180, 160],
        ),
        c(PREVIEW, "STATIC", "", 0, [20, 332, 640, 42]),
        c(STATUS, "STATIC", "", 0, [20, 382, 640, 60]),
        c(CANCEL, "BUTTON", "Отмена", TAB | 0xb, [360, 454, 130, 38]),
        c(START, "BUTTON", "Начать", TAB | 0xb, [500, 454, 160, 38]),
    ]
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
        if GetMonitorInfoW(MonitorFromWindow(owner, 2), &mut info) != 0 {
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
        SetWindowPos(
            hwnd,
            0,
            (origin.l + (origin.r - origin.l - width) / 2).max(info.work.l),
            (origin.t + (origin.b - origin.t - height) / 2).max(info.work.t),
            width,
            height,
            0x14,
        );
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

pub(super) fn reap(hwnd: Handle) {
    if unsafe { IsWindow(hwnd) != 0 } {
        return;
    }
    let panel = PANEL.with(|slot| {
        slot.try_borrow_mut().ok().and_then(|mut slot| {
            if slot.as_ref().is_some_and(|p| p.hwnd == hwnd) {
                slot.take()
            } else {
                None
            }
        })
    });
    if let Some(mut panel) = panel {
        if panel.accepted {
            let prepared = std::mem::replace(&mut panel.preview, Err("Окно закрыто"));
            if let Ok(prepared) = prepared {
                // Input owns no HWND or worker. Moving it after destruction
                // cannot start playback inside a synchronous UIA callback.
                let input = panel.input.clone();
                PENDING.with(|slot| {
                    slot.replace(Some(Pending {
                        owner: panel.owner,
                        input,
                        prepared,
                        choice: panel.choice,
                        preference_path: panel.preference_path.clone(),
                    }))
                });
            }
        }
        if WINDOW.get() == hwnd {
            WINDOW.set(0);
        }
    }
}

extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if let Some(value) = theme::message(hwnd, msg, wp, lp, PALETTE) {
        return value;
    }
    match msg {
        0x111 => {
            let close = modal_owner::open_for(hwnd)
                && PANEL.with(|slot| {
                    slot.try_borrow_mut().is_ok_and(|mut slot| {
                        slot.as_mut()
                            .filter(|p| p.hwnd == hwnd)
                            .is_some_and(|panel| panel.command(wp & 0xffff, wp >> 16))
                    })
                });
            if close {
                modal_owner::request(hwnd);
            }
            0
        }
        0x10 => {
            PANEL.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some(panel) = slot.as_mut().filter(|p| p.hwnd == hwnd) {
                        panel.accepted = false;
                    }
                }
            });
            modal_owner::request(hwnd);
            0
        }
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

pub(super) fn open(owner: Handle, app: &App) -> Result<(), String> {
    let existing = WINDOW.get();
    if existing != 0 {
        unsafe { SetForegroundWindow(existing) };
        return Ok(());
    }
    if !available(app) || unsafe { IsWindowEnabled(owner) == 0 } {
        return Err("Остановите исполнение и закройте другое окно перед выбором сложности.".into());
    }
    let input = Input::capture(app).map_err(str::to_owned)?;
    let preference_path = preference_path(app.ci);
    let (saved, warning) = match preference_path
        .as_deref()
        .map(preferences::load)
        .transpose()
    {
        Ok(saved) => (saved.flatten(), None),
        Err(error) => (None, Some(error.to_owned())),
    };
    let choice = app
        .practice
        .as_ref()
        .map_or_else(|| saved.unwrap_or_default(), Choice::current);
    let preview = input.prepare(choice);
    let class = wide("Pianino.Neon.Assist.Settings");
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
            return Err("Не удалось создать настройку Assist.".into());
        }
        REGISTERED.set(true);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            EX,
            class.as_ptr(),
            wide("Pianino Studio · Настройка Assist").as_ptr(),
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
        return Err("Не удалось открыть настройку Assist.".into());
    }
    PANEL.with(|slot| {
        slot.replace(Some(Panel {
            hwnd,
            owner,
            ci: app.ci,
            input,
            choice,
            preview,
            accepted: false,
            font: 0,
            dpi: 96,
            preference_path,
            warning,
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
            return Err("Не удалось создать элементы настройки Assist.".into());
        }
    }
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
        )
    };
    for speed in crate::desk::SPEEDS {
        unsafe {
            SendMessageW(
                child(hwnd, SPEED),
                0x143,
                0,
                wide(&format!("{speed}%")).as_ptr() as isize,
            )
        };
    }
    for (id, index) in [
        (DIFFICULTY, choice.difficulty()),
        (LEVEL, choice.level as usize),
        (
            SPEED,
            crate::desk::SPEEDS
                .iter()
                .position(|&speed| speed == choice.speed)
                .unwrap_or(3),
        ),
    ] {
        unsafe { SendMessageW(child(hwnd, id), 0x14e, index, 0) };
    }
    theme::refresh(hwnd);
    layout(hwnd, owner);
    PANEL.with(|slot| {
        if let Ok(slot) = slot.try_borrow() {
            if let Some(panel) = slot.as_ref() {
                panel.update();
            }
        }
    });
    if !modal_owner::claim(owner, hwnd) {
        unsafe { DestroyWindow(hwnd) };
        reap(hwnd);
        return Err("Другое окно уже использует настройки студии.".into());
    }
    unsafe {
        EnableWindow(owner, 0);
        ShowWindow(hwnd, 5);
        SetForegroundWindow(hwnd);
        SetFocus(child(hwnd, DIFFICULTY));
    }
    Ok(())
}

pub(super) fn dialog_message(message: &mut Msg) -> bool {
    let hwnd = WINDOW.get();
    if hwnd == 0 || unsafe { GetAncestor(message.hwnd, 2) } != hwnd {
        return false;
    }
    if message.msg == 0x100 && matches!(message.wp, 13 | 27 | 0x71) {
        if message.lp & (1 << 30) == 0 {
            let focus = unsafe { GetDlgCtrlID(GetFocus()) } as usize;
            if message.wp != 0x71
                && matches!(focus, DIFFICULTY | LEVEL | SPEED)
                && unsafe { SendMessageW(child(hwnd, focus), 0x157, 0, 0) } != 0
            {
                unsafe { SendMessageW(child(hwnd, focus), 0x14f, 0, 0) };
            } else {
                let id = if message.wp == 27 {
                    CANCEL
                } else if message.wp == 13
                    && matches!(focus, CANCEL | SELECT_PROFILE | BASE_PROFILE)
                {
                    focus
                } else {
                    START
                };
                unsafe { SendMessageW(child(hwnd, id), 0xf5, 0, 0) };
            }
        }
        return true;
    }
    unsafe { IsDialogMessageW(hwnd, message) != 0 }
}

fn pick_profile() {
    if !PICK_PROFILE.replace(false) {
        return;
    }
    let context = PANEL.with(|slot| {
        slot.try_borrow().ok().and_then(|slot| {
            slot.as_ref()
                .filter(|panel| modal_owner::open_for(panel.hwnd))
                .map(|panel| (panel.hwnd, panel.ci, panel.input.keyboard))
        })
    });
    let Some((hwnd, ci, keyboard)) = context else {
        return;
    };
    let devices = calibrate::keyboards();
    let selected = document::pick_skill(hwnd, ci).and_then(|path| {
        path.map(|path| profile::Selection::load(&path, keyboard).map_err(str::to_owned))
            .transpose()
    });
    PANEL.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return;
        };
        let Some(panel) = slot.as_mut().filter(|panel| panel.hwnd == hwnd) else {
            return;
        };
        let selected = if devices != calibrate::keyboards() {
            Err("Состав клавиатур изменился во время выбора. Выберите профиль снова.".into())
        } else {
            selected
        };
        match selected {
            Ok(Some(selection)) => {
                panel.input.skill = Some(selection.skill().clone());
                panel.input.selection = Some(selection);
                panel.input.selection_error = None;
                panel.input.devices = devices;
                panel.warning = None;
                panel.preview = panel.input.prepare(panel.choice);
            }
            Ok(None) => return,
            Err(error) => {
                panel.warning = Some(error);
                panel.input.selection_error =
                    Some("Выберите совместимый профиль или «Базовая помощь».");
                panel.preview = Err(panel.input.selection_error.unwrap());
            }
        }
        panel.update();
    });
}

pub(super) fn drain() {
    pick_profile();
    let hwnd = WINDOW.get();
    if hwnd != 0 {
        reap(hwnd);
    }
    if !modal_owner::close_guard() {
        return;
    }
    let pending = PENDING.with(|slot| slot.borrow_mut().take());
    let Some(pending) = pending else {
        return;
    };
    if unsafe { IsWindow(pending.owner) == 0 } {
        return;
    }
    APP.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return;
        };
        let Some(app) = slot.as_mut() else {
            return;
        };
        let result = if available(app) && pending.input.matches(app) {
            pending
                .input
                .verify_profile()
                .and_then(|()| pending.prepared.finish_assist(app, &app.title))
        } else {
            Err("Партия или настройки изменились. Выберите сложность ещё раз.")
        };
        match result {
            Ok(mut take) => {
                let preference_error = pending
                    .preference_path
                    .as_deref()
                    .and_then(|path| preferences::save(path, pending.choice).err());
                take.ordinary_assist();
                if let Some(training) = &mut app.practice {
                    training.close_history();
                }
                take.activate(app);
                app.learning_page = false;
                app.focus = None;
                app.hover = None;
                app.hud_error = preference_error.map(str::to_owned);
                // finish_assist has already configured the exact previewed
                // Session and Player. Only endpoint calibration remains;
                // never rebuild or silently replace the selected plan here.
                calibrate::snapshot(app);
                if let Some(training) = &mut app.practice {
                    training.active = true;
                }
                app.player.action(0);
                refresh(pending.owner, app);
                sync_layer(pending.owner, app);
            }
            Err(error) => app.hud_error = Some(error.into()),
        }
        invalidate(pending.owner);
    });
}

pub(super) fn close_all() {
    PICK_PROFILE.set(false);
    PENDING.with(|slot| slot.borrow_mut().take());
    let hwnd = WINDOW.get();
    PANEL.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut() {
            if let Some(panel) = slot.as_mut() {
                panel.accepted = false;
            }
        }
    });
    if hwnd != 0 {
        unsafe { DestroyWindow(hwnd) };
        reap(hwnd);
    }
}
