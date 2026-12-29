//! Ordinary Assist preparation. The current take stays intact until an
//! explicit Start publishes the exact previewed choice on the outer UI pump.
//! Native lists retain Windows keyboard navigation and accessibility roles.
use super::playback_settings::theme;
use super::*;
use crate::training::setup::{Choice, preferences, preview_label};
use pianino_midi::Project;
use pianino_preview::practice::Level;
use std::{cell::Cell, sync::Arc};
mod game;
#[cfg(test)]
mod lifetime_tests;
use pianino_neon::acapella::{
    game_performance::Settings as GameSettings,
    input::windows::{Selection, selectable_windows},
    midi_only::MidiCommands,
};
use std::sync::atomic::{AtomicU64, Ordering};

static DOCUMENT: AtomicU64 = AtomicU64::new(1);

const DIFFICULTY: usize = 1001;
const LEVEL: usize = 1002;
const SPEED: usize = 1003;
const PREVIEW: usize = 1004;
const STATUS: usize = 1005;
const START: usize = 1006;
const CANCEL: usize = 1007;
const RECOVER: usize = 1008;
const TARGET: usize = 1009;
const TARGET_REFRESH: usize = 1010;
const REVIEW: usize = 1011;
const HINTS: usize = 1012;
const GAME_TIMER: usize = 1;
const LEVEL_LABEL: usize = 204;
const METRIC: u32 = 0x81e4;
const WIDTH: i32 = 680;
const HEIGHT: i32 = 488;
const STYLE: u32 = 0x00ca0000;
const EX: u32 = 0x00010000;
const TAB: u32 = 0x10000;
const PALETTE: theme::Style = theme::Style {
    primary: &[START],
    text: &[201, PREVIEW],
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
    fn SetTimer(hwnd: Handle, id: usize, ms: u32, callback: usize) -> usize;
    fn PostMessageW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> i32;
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
    title: String,
    project: Project,
    bank: Arc<Bank>,
    tone: pianino_preview::Tone,
    keyboard: keys::Mapping,
    skill: Option<pianino_assist::fixed::Skill>,
    hints: bool,
    training_owner: Option<u64>,
    place: studio_mode::Place,
    game_settings: GameSettings,
    game_commands: MidiCommands,
}

impl Input {
    fn capture(app: &App) -> Result<Self, &'static str> {
        Ok(Self {
            title: app.title.clone(),
            project: app.book.project.clone(),
            bank: app.bank.clone(),
            tone: app.sound.applied,
            keyboard: app.keyboard,
            skill: calibrate::exercise::selected(app).cloned(),
            hints: app.practice.as_ref().is_none_or(|t| t.hints),
            training_owner: app.practice.as_ref().map(|t| t.reviews.owner),
            place: app.studio.place,
            game_settings: GameSettings {
                document: DOCUMENT.fetch_add(1, Ordering::Relaxed),
                timing: (
                    calibrate::exercise::selected(app).map_or(0., |s| s.offset_ms()),
                    0,
                ),
                source_lead_ms: 1000,
                max_late_ms: 20,
            },
            // Continuous Game Assist has no pause protocol. Retain
            // the ordinary Start/Stop choices without assigning new keys.
            game_commands: MidiCommands::from_shortcuts([app.keys.0[0], 0, app.keys.0[2]]),
        })
    }

    fn matches(&self, app: &App) -> bool {
        self.project.shares_snapshot(&app.book.project)
            && self.training_owner == app.practice.as_ref().map(|t| t.reviews.owner)
            && self.place == app.studio.place
            && self.keyboard == app.keyboard
            && self.tone == app.sound.applied
            && Arc::ptr_eq(&self.bank, &app.bank)
            && self.skill.as_ref().map(|skill| skill.identity_bytes())
                == calibrate::exercise::selected(app).map(|skill| skill.identity_bytes())
            && self.game_commands == MidiCommands::from_shortcuts([app.keys.0[0], 0, app.keys.0[2]])
    }

    fn prepare(&self, choice: Choice) -> Result<Prepared, String> {
        if self.place == studio_mode::Place::Game {
            return crate::training::setup::game::Prepared::new(
                &self.project,
                self.keyboard,
                choice,
                self.skill.as_ref(),
                self.hints,
                self.game_settings,
            )
            .map(|prepared| Prepared::Game(Box::new(prepared)));
        }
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
        .map(|prepared| Prepared::Local(Box::new(prepared)))
        .map_err(str::to_owned)
    }
}

enum Prepared {
    Local(Box<source::PreparedDocument>),
    Game(Box<crate::training::setup::game::Prepared>),
}
impl Prepared {
    fn counts(&self) -> Option<(usize, usize)> {
        match self {
            Self::Local(prepared) => prepared.assist_counts(),
            Self::Game(prepared) => {
                let summary = prepared.payload.summary();
                Some((summary.human_notes, summary.accompaniment_notes))
            }
        }
    }
}

struct Panel {
    hwnd: Handle,
    owner: Handle,
    ci: bool,
    input: Input,
    choice: Choice,
    preview: Result<Prepared, String>,
    remembered: Result<Option<preferences::Editor>, &'static str>,
    accepted: bool,
    font: Handle,
    dpi: u32,
    targets: Vec<Selection>,
    target: Option<Selection>,
    target_error: Option<String>,
    game: Option<game::Run>,
    game_requested: bool,
    close_after_game: bool,
    game_warning: Option<&'static str>,
    review_requested: Option<game::ReviewTarget>,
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
    remembered: Result<Option<preferences::Editor>, &'static str>,
}
struct PendingReview {
    owner: Handle,
    input: Input,
    target: game::ReviewTarget,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Dismiss {
    hwnd: Handle,
    // Close waits for a running Game owner to join; Cancel is its ordinary
    // Stop button and leaves the completed result open for review/retry.
    close: bool,
    delivered: bool,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
    static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) };
    static PENDING_REVIEW: RefCell<Option<PendingReview>> = const { RefCell::new(None) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    static WINDOW: Cell<Handle> = const { Cell::new(0) };
    // Final cleanup can reenter while Panel is borrowed. Cancellation owns
    // this window even when the accepted choice cannot yet be cleared there.
    static CANCELLED: Cell<Handle> = const { Cell::new(0) };
    static DISMISS: Cell<Option<Dismiss>> = const { Cell::new(None) };
}

fn request_dismiss(hwnd: Handle, close: bool) {
    if WINDOW.get() != hwnd || !modal_owner::owns(hwnd) {
        return;
    }
    let next = match DISMISS.get().filter(|request| request.hwnd == hwnd) {
        Some(request) if request.close || !close => request,
        _ => Dismiss {
            hwnd,
            close,
            delivered: false,
        },
    };
    DISMISS.set(Some(next));
    apply_dismiss();
    // A retained request must reach the outer pump even if this native
    // callback could not borrow Panel. No pointer crosses the queued wake.
    unsafe { PostMessageW(hwnd, modal_owner::WAKE, 0, 0) };
}

fn apply_dismiss() {
    let Some(request) = DISMISS.get().filter(|request| !request.delivered) else {
        return;
    };
    let result = PANEL.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        let panel = slot.as_mut().filter(|panel| panel.hwnd == request.hwnd)?;
        let delivered = Dismiss {
            delivered: true,
            ..request
        };
        // Publish delivery before request_close/command can reenter through
        // native text controls. A nested Close can still upgrade a Stop.
        DISMISS.set(Some(delivered));
        let close = if request.close {
            panel.request_close()
        } else {
            panel.command(CANCEL, 0)
        };
        Some((close, delivered))
    });
    let Some((close, delivered)) = result else {
        return;
    };
    if close {
        modal_owner::request(request.hwnd);
    } else if !request.close && DISMISS.get() == Some(delivered) {
        // The Game Stop was delivered. The existing Run now owns its join;
        // the window remains available for its completed result and retry.
        DISMISS.set(None);
    }
}

pub(super) fn available(app: &App) -> bool {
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
        && app.game.active.is_none()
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

fn preference_path(ci: bool, place: studio_mode::Place) -> Result<Option<PathBuf>, &'static str> {
    const UNAVAILABLE: &str =
        "Папка выбора Assist недоступна. Выбор действует только для этой попытки.";
    if ci {
        let name = if place == studio_mode::Place::Game {
            "PIANINO_GAME_ASSIST_PROFILE"
        } else {
            "PIANINO_ASSIST_PROFILE"
        };
        return std::env::var_os(name)
            .map(PathBuf::from)
            .map(|path| path.is_absolute().then_some(path).ok_or(UNAVAILABLE))
            .transpose();
    }
    let name = if place == studio_mode::Place::Game {
        "game-assist-settings.v1"
    } else {
        preferences::NAME
    };
    sc::location()
        .map(|path| Some(path.with_file_name(name)))
        .ok_or(UNAVAILABLE)
}

fn preferences_for(
    ci: bool,
    place: studio_mode::Place,
) -> Result<Option<preferences::Editor>, &'static str> {
    preference_path(ci, place).and_then(|path| {
        path.map(|path| preferences::Editor::new(preferences::Store::new(path)))
            .transpose()
    })
}

pub(super) fn learning_choice(
    ci: bool,
    keyboard: keys::Mapping,
) -> (preferences::Selection, Option<&'static str>) {
    // Learning always creates a local owner, even when the source Studio was
    // set to Game. Game preferences and measured Skill have separate owners.
    preferences::learning_choice(preferences_for(ci, studio_mode::Place::Computer), keyboard)
}

fn remember(
    ci: bool,
    place: studio_mode::Place,
    editor: &Result<Option<preferences::Editor>, &'static str>,
    keyboard: keys::Mapping,
    choice: preferences::Selection,
) -> Result<(), &'static str> {
    match editor {
        Ok(Some(editor)) => editor.save(
            &preference_path(ci, place)?
                .ok_or("Папка выбора Assist изменилась. Выбор не сохранён.")?,
            keyboard,
            choice,
        ),
        Ok(None) => Ok(()),
        Err(error) => Err(error),
    }
}

fn select_choice(hwnd: Handle, choice: Choice) {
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
}

impl Panel {
    fn update(&self) {
        let is_game = self.is_game();
        let busy = self.game_busy();
        let editable = !busy && (!is_game || self.game_retry_allowed());
        put(
            self.hwnd,
            201,
            if is_game {
                "Assist · В игре"
            } else {
                "Assist · Обзор"
            },
        );
        put(
            self.hwnd,
            205,
            if is_game {
                "Игровое окно"
            } else {
                "Темп"
            },
        );
        let profile = self.input.skill.as_ref().map_or_else(
            || "Базовая партия. Измеренный профиль можно выбрать в разделе «Обучение».".into(),
            |skill| {
                let (rate, keys, chords) = skill.limits();
                format!("Выбранный профиль Virtual Piano: {rate} нот/с · {keys} клавиш вместе · {chords} проверенных аккордов.")
            },
        );
        put(self.hwnd, 202, &profile);
        let counts = self
            .preview
            .as_ref()
            .ok()
            .and_then(Prepared::counts)
            .or_else(|| {
                self.game
                    .as_ref()
                    .filter(|game| !game.finished())
                    .map(|game| {
                        let summary = game.snapshot.summary;
                        (summary.human_notes, summary.accompaniment_notes)
                    })
            });
        put(
            self.hwnd,
            PREVIEW,
            &counts.map_or_else(
                || "На старте: партия пока недоступна.".into(),
                |(human, accompaniment)| preview_label(human, accompaniment),
            ),
        );
        let status = if let Err(reason) = &self.preview {
            reason.as_str()
        } else if is_game && self.choice.fixed {
            "Фиксированная партия · темп 100%. Вы отправляете свои ноты, Pianino — сопровождение."
        } else if is_game {
            "Адаптивная помощь · темп 100%. Меняются только будущие фразы, выше выбранного потолка сложность не поднимется. Показанная партия сохраняется."
        } else if self.choice.fixed {
            "Фиксированная партия. Выбранная сложность сохраняется до конца исполнения."
        } else {
            "Во время игры сложность не поднимется выше выбранной. Доли показаны на старте."
        };
        let remembered = match &self.remembered {
            Ok(Some(editor)) if is_game && editor.recovery() => {
                "Первый подтверждённый «Старт» сохранит игровой выбор и копию прежнего файла."
            }
            Ok(Some(editor)) if editor.recovery() => {
                "Базовый выбор подготовлен. «Начать» сохранит новый выбор и копию прежнего файла."
            }
            Ok(Some(editor)) if editor.damaged() => preferences::BAD,
            Ok(Some(_)) if is_game => {
                "«Старт» на игровой панели запомнит этот выбор. До старта отмена не изменяет профиль."
            }
            Ok(Some(_)) => {
                "«Начать» запомнит выбор для этой раскладки. Профиль навыка выбирается отдельно."
            }
            Ok(None) => "",
            Err(reason) => reason,
        };
        let game_status = self
            .game
            .as_ref()
            .filter(|game| !game.finished() || self.preview.is_ok())
            .map(game::Run::status);
        let status = game_status.as_deref().unwrap_or(status);
        // Target availability and preference recovery are independent. A
        // missing target must not hide why the visible recovery action is
        // offered, or replace the staged recovery's no-write explanation.
        let mut lines = vec![status];
        for message in [
            self.game_warning,
            Some(remembered),
            self.target_error.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if !message.is_empty() && !lines.contains(&message) {
                lines.push(message);
            }
        }
        put(self.hwnd, STATUS, &lines.join("\n"));
        let review = self
            .game
            .as_ref()
            .and_then(game::Run::saved_review)
            .is_some();
        let recover = !review
            && self
                .remembered
                .as_ref()
                .ok()
                .and_then(Option::as_ref)
                .is_some_and(|editor| editor.damaged() && !editor.recovery())
            && editable;
        put(
            self.hwnd,
            START,
            if is_game {
                "Подготовить"
            } else {
                "Начать"
            },
        );
        put(
            self.hwnd,
            CANCEL,
            if busy {
                "Стоп"
            } else if self.game.is_some() {
                "Закрыть"
            } else {
                "Отмена"
            },
        );
        unsafe {
            for id in [SPEED, 205] {
                ShowWindow(
                    child(self.hwnd, id),
                    if id == SPEED && is_game { 0 } else { 5 },
                );
            }
            for id in [TARGET, TARGET_REFRESH] {
                ShowWindow(child(self.hwnd, id), if is_game { 5 } else { 0 });
                EnableWindow(child(self.hwnd, id), i32::from(is_game && editable));
            }
            EnableWindow(child(self.hwnd, DIFFICULTY), i32::from(editable));
            EnableWindow(child(self.hwnd, HINTS), i32::from(editable));
            SendMessageW(
                child(self.hwnd, HINTS),
                0xf1,
                usize::from(self.input.hints),
                0,
            );
            ShowWindow(child(self.hwnd, RECOVER), if recover { 5 } else { 0 });
            EnableWindow(child(self.hwnd, RECOVER), i32::from(recover));
            if is_game {
                ShowWindow(child(self.hwnd, REVIEW), if review { 5 } else { 0 });
                EnableWindow(child(self.hwnd, REVIEW), i32::from(review));
            }
            ShowWindow(
                child(self.hwnd, LEVEL),
                if self.choice.fixed { 0 } else { 5 },
            );
            ShowWindow(
                child(self.hwnd, LEVEL_LABEL),
                if self.choice.fixed { 0 } else { 5 },
            );
            EnableWindow(
                child(self.hwnd, LEVEL),
                i32::from(editable && !self.choice.fixed),
            );
            EnableWindow(
                child(self.hwnd, START),
                i32::from(
                    self.preview.is_ok()
                        && (!is_game || (self.target.is_some() && self.game_retry_allowed())),
                ),
            );
        }
        invalidate(self.hwnd);
    }

    fn command(&mut self, id: usize, notification: usize) -> bool {
        if matches!(id, CANCEL | 2) && notification == 0 {
            self.review_requested = None;
            self.game_requested = false;
            if let Some(game) = &self.game
                && !game.finished()
            {
                game.stop();
                self.update();
                return false;
            }
            self.accepted = false;
            return true;
        }
        if self.game_busy() {
            return false;
        }
        if self.is_game() && !self.game_retry_allowed() {
            return false;
        }
        if self.is_game() && id == REVIEW && notification == 0 {
            self.review_requested = self.game.as_ref().and_then(game::Run::saved_review);
            self.accepted = false;
            return self.review_requested.is_some();
        }
        if matches!(id, START | 1) && notification == 0 {
            if self.preview.is_ok() {
                if self.is_game() {
                    if self.target.is_some() && self.game_retry_allowed() {
                        self.game_requested = true;
                        self.target_error = None;
                        self.update();
                    }
                    return false;
                }
                self.accepted = true;
                return true;
            }
            return false;
        }
        if self.is_game() && id == TARGET_REFRESH && notification == 0 {
            self.clear_game_result();
            self.refresh_targets();
            self.update();
            return false;
        }
        if self.is_game() && id == TARGET && notification == 1 {
            self.clear_game_result();
            self.target = selection(self.hwnd, TARGET)
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| self.targets.get(i))
                .cloned();
            self.target_error = None;
            self.update();
            return false;
        }
        if id == RECOVER && notification == 0 {
            self.clear_game_result();
            if let Ok(Some(editor)) = &mut self.remembered
                && editor.damaged()
            {
                editor.recover();
                self.choice = Choice::default();
                self.input.hints = true;
                self.preview = self.input.prepare(self.choice);
                select_choice(self.hwnd, self.choice);
                self.update();
            }
            return false;
        }
        if id == HINTS && notification == 0 {
            self.clear_game_result();
            self.input.hints = unsafe { SendMessageW(child(self.hwnd, HINTS), 0xf0, 0, 0) == 1 };
            self.preview = self.input.prepare(self.choice);
            self.update();
            return false;
        }
        if matches!(id, DIFFICULTY | LEVEL | SPEED) && notification == 1 {
            self.clear_game_result();
            let choice = selection(self.hwnd, DIFFICULTY)
                .zip(selection(self.hwnd, LEVEL))
                .zip(selection(self.hwnd, SPEED))
                .and_then(|((difficulty, ceiling), speed)| {
                    Choice::selected(difficulty, ceiling, speed)
                });
            if let Some(choice) = choice {
                self.choice = choice;
                // The fixed difficulty also becomes the next adaptive
                // ceiling. Keep the hidden native selector in step with
                // the prepared choice before it can be shown again.
                select_choice(self.hwnd, choice);
                self.preview = self.input.prepare(choice);
            } else {
                self.preview = Err("Выберите доступную сложность, уровень и темп.".into());
            }
            self.update();
        }
        false
    }

    fn metric(&self, key: usize) -> isize {
        let counts = self.preview.as_ref().ok().and_then(Prepared::counts);
        match key {
            1 => isize::from(self.preview.is_ok()),
            2 => self.choice.difficulty() as isize,
            3 => self.choice.level as isize,
            4 => self.choice.speed as isize,
            5 => counts.map_or(-1, |(human, _)| human as isize),
            6 => counts.map_or(-1, |(_, backing)| backing as isize),
            7 => isize::from(self.accepted),
            8 => self.dpi as isize,
            9 => match &self.remembered {
                Ok(Some(editor)) if editor.recovery() => 3,
                Ok(Some(editor)) if editor.damaged() => 2,
                Ok(Some(_)) => 1,
                Ok(None) => 0,
                Err(_) => -1,
            },
            10 => isize::from(self.is_game()),
            11 => self.targets.len() as isize,
            12 => isize::from(self.target.is_some()),
            13 => isize::from(self.game_busy()),
            14 => self
                .game
                .as_ref()
                .map_or(-1, |game| game.snapshot.phase as isize),
            15 => self
                .game
                .as_ref()
                .map_or(-1, |game| isize::from(game.snapshot.cleanup_confirmed())),
            16 => isize::from(
                self.game
                    .as_ref()
                    .and_then(game::Run::saved_review)
                    .is_some(),
            ),
            17 => isize::from(self.input.hints),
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
fn controls(game: bool) -> Vec<Control> {
    let c = |id, class, text, style, rect| Control {
        id,
        class,
        text,
        style,
        rect,
    };
    let mut controls: Vec<_> = [
        c(201, "STATIC", "Assist · Обзор", 0, [20, 14, 640, 28]),
        c(
            202,
            "STATIC",
            "Выберите партию для следующего исполнения. Начать — Enter или F2.",
            0,
            [20, 50, 640, 34],
        ),
        c(203, "STATIC", "Сложность", 0, [20, 98, 150, 24]),
        c(
            DIFFICULTY,
            "COMBOBOX",
            "",
            TAB | 3 | 0x200000,
            [180, 92, 300, 220],
        ),
        c(LEVEL_LABEL, "STATIC", "Потолок", 0, [20, 146, 150, 24]),
        c(
            LEVEL,
            "COMBOBOX",
            "",
            TAB | 3 | 0x200000,
            [180, 140, 300, 190],
        ),
        c(205, "STATIC", "Темп", 0, [20, 194, 150, 24]),
        c(
            SPEED,
            "COMBOBOX",
            "",
            TAB | 3 | 0x200000,
            [180, 188, 180, 160],
        ),
        c(
            TARGET,
            "COMBOBOX",
            "",
            TAB | 3 | 0x200000,
            [180, 188, 300, 180],
        ),
        c(
            TARGET_REFRESH,
            "BUTTON",
            "Обновить",
            TAB | 0xb,
            [500, 184, 160, 36],
        ),
        c(
            HINTS,
            "BUTTON",
            "Показывать подсказки об успехах",
            TAB | 3,
            [20, 232, 640, 28],
        ),
        c(PREVIEW, "STATIC", "", 0, [20, 272, 640, 42]),
        c(STATUS, "STATIC", "", 0, [20, 322, 640, 86]),
        c(
            RECOVER,
            "BUTTON",
            "Восстановить выбор",
            TAB | 0xb,
            [20, 428, 300, 38],
        ),
        c(
            REVIEW,
            "BUTTON",
            "Открыть разбор",
            TAB | 0xb,
            [20, 428, 300, 38],
        ),
        c(CANCEL, "BUTTON", "Отмена", TAB | 0xb, [360, 428, 130, 38]),
        c(START, "BUTTON", "Начать", TAB | 0xb, [500, 428, 160, 38]),
    ]
    .into_iter()
    .filter(|control| game || !matches!(control.id, TARGET | TARGET_REFRESH | REVIEW))
    .collect();
    if game {
        for control in &mut controls {
            if control.id == STATUS {
                control.rect[3] = 150;
            }
            if matches!(control.id, RECOVER | REVIEW | CANCEL | START) {
                control.rect[1] += 68;
            }
        }
    }
    controls
}
fn scaled(value: i32, dpi: u32) -> i32 {
    value * dpi as i32 / 96
}
fn layout(hwnd: Handle, owner: Handle) {
    let Some(_layout) = modal_owner::LayoutGuard::enter() else {
        return;
    };
    let os_dpi = unsafe { GetDpiForWindow(owner).max(96) };
    let game = PANEL.with(|slot| {
        slot.try_borrow()
            .ok()
            .is_some_and(|slot| slot.as_ref().is_some_and(Panel::is_game))
    });
    let logical_height = HEIGHT + if game { 68 } else { 0 };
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
                    ((info.work.b - info.work.t - (frame.b - frame.t) - 8).max(1) * 96
                        / logical_height) as u32,
                )
                .max(48);
        }
        let width = scaled(WIDTH, dpi) + frame.r - frame.l;
        let height = scaled(logical_height, dpi) + frame.b - frame.t;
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
    for control in controls(game) {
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

pub(super) fn reap(hwnd: Handle) -> bool {
    if WINDOW.get() != hwnd {
        return true;
    }
    if modal_owner::layout_active() {
        return false;
    }
    if unsafe { IsWindow(hwnd) != 0 } {
        return false;
    }
    let panel = PANEL.with(|slot| {
        let mut slot = slot.try_borrow_mut().map_err(|_| ())?;
        if slot.as_ref().is_some_and(|panel| panel.hwnd != hwnd) {
            return Err(());
        }
        Ok(slot.take())
    });
    let Ok(panel) = panel else { return false };
    if let Some(mut panel) = panel {
        if CANCELLED.get() == hwnd || DISMISS.get().is_some_and(|request| request.hwnd == hwnd) {
            panel.accepted = false;
            panel.review_requested = None;
        }
        if let Some(target) = panel.review_requested.take() {
            // The live Job has already joined before this explicit action
            // becomes available. Navigation waits for native destruction and
            // restoration of the Studio owner on the outer pump.
            if panel
                .game
                .as_ref()
                .and_then(game::Run::saved_review)
                .as_ref()
                == Some(&target)
            {
                PENDING_REVIEW.with(|slot| {
                    slot.replace(Some(PendingReview {
                        owner: panel.owner,
                        input: panel.input.clone(),
                        target,
                    }))
                });
            }
        } else if panel.accepted {
            let prepared = std::mem::replace(&mut panel.preview, Err("Окно закрыто".into()));
            if let Ok(Prepared::Local(prepared)) = prepared {
                // Input owns no HWND or worker. Moving it after destruction
                // cannot start playback inside a synchronous UIA callback.
                let input = panel.input.clone();
                PENDING.with(|slot| {
                    slot.replace(Some(Pending {
                        owner: panel.owner,
                        input,
                        prepared: *prepared,
                        choice: panel.choice,
                        remembered: std::mem::replace(&mut panel.remembered, Ok(None)),
                    }))
                });
            }
        }
        if WINDOW.get() == hwnd {
            WINDOW.set(0);
        }
    }
    if CANCELLED.get() == hwnd {
        CANCELLED.set(0);
    }
    if DISMISS.get().is_some_and(|request| request.hwnd == hwnd) {
        DISMISS.set(None);
    }
    true
}

extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if let Some(value) = theme::message(hwnd, msg, wp, lp, PALETTE) {
        return value;
    }
    match msg {
        0x111 => {
            if matches!(wp & 0xffff, CANCEL | 2) && wp >> 16 == 0 {
                request_dismiss(hwnd, false);
                return 0;
            }
            let close = DISMISS.get().is_none_or(|request| request.hwnd != hwnd)
                && modal_owner::open_for(hwnd)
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
            request_dismiss(hwnd, true);
            0
        }
        0x113 if wp == GAME_TIMER => 0,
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
    let mut input = Input::capture(app).map_err(str::to_owned)?;
    let remembered = preferences_for(app.ci, app.studio.place);
    let selected = (input.place != studio_mode::Place::Game)
        .then_some(app.practice.as_ref())
        .flatten()
        .filter(|training| training.layout == app.keyboard)
        .map(|training| preferences::Selection {
            choice: Choice::current(training),
            hints: training.hints,
        })
        .filter(|selected| crate::desk::SPEEDS.contains(&selected.choice.speed))
        .or_else(|| {
            remembered
                .as_ref()
                .ok()
                .and_then(Option::as_ref)
                .and_then(|editor| editor.selected(app.keyboard))
        })
        .unwrap_or_default();
    input.hints = selected.hints;
    let mut choice = selected.choice;
    if input.place == studio_mode::Place::Game {
        choice.speed = 100;
    }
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
            remembered,
            accepted: false,
            font: 0,
            dpi: 96,
            targets: Vec::new(),
            target: None,
            target_error: None,
            game: None,
            game_requested: false,
            close_after_game: false,
            game_warning: None,
            review_requested: None,
        }))
    });
    WINDOW.set(hwnd);
    for control in controls(app.studio.place == studio_mode::Place::Game) {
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
    select_choice(hwnd, choice);
    theme::refresh(hwnd);
    layout(hwnd, owner);
    PANEL.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut() {
            if let Some(panel) = slot.as_mut() {
                if panel.is_game() {
                    panel.refresh_targets();
                }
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
        if app.studio.place == studio_mode::Place::Game && SetTimer(hwnd, GAME_TIMER, 20, 0) == 0 {
            DestroyWindow(hwnd);
            reap(hwnd);
            return Err(
                "Не удалось включить наблюдение игрового окна. Исполнение не подготовлено.".into(),
            );
        }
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
                && matches!(focus, DIFFICULTY | LEVEL | SPEED | TARGET)
                && unsafe { SendMessageW(child(hwnd, focus), 0x157, 0, 0) } != 0
            {
                unsafe { SendMessageW(child(hwnd, focus), 0x14f, 0, 0) };
            } else {
                let id = if message.wp == 27 || message.wp == 13 && focus == CANCEL {
                    CANCEL
                } else if message.wp == 13 && focus == REVIEW {
                    REVIEW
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

pub(super) fn drain() {
    // Preserve ordinary WM_CLOSE/Cancel through a borrowed callback. Game
    // still uses its existing stop/join rules before native destruction.
    apply_dismiss();
    let hwnd = WINDOW.get();
    if hwnd != 0 {
        reap(hwnd);
    }
    PANEL.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut()
            && let Some(panel) = slot.as_mut()
            && modal_owner::open_for(panel.hwnd)
        {
            panel.poll_game();
        }
    });
    if !modal_owner::close_guard() {
        return;
    }
    if PENDING_REVIEW.with(|slot| slot.borrow().is_some()) {
        APP.with(|slot| {
            let Ok(mut slot) = slot.try_borrow_mut() else {
                // A reentrant borrow cannot consume the user's explicit
                // navigation. Keep the request for the next outer drain.
                return;
            };
            let pending = PENDING_REVIEW.with(|slot| slot.borrow_mut().take());
            let Some(pending) = pending else {
                return;
            };
            if unsafe { IsWindow(pending.owner) == 0 } {
                return;
            }
            let Some(app) = slot.as_mut() else {
                return;
            };
            let result = if available(app) && pending.input.matches(app) {
                practice_history::open_game_review(
                    pending.owner,
                    app,
                    pending.target.root,
                    pending.target.link,
                )
            } else {
                Err("Композиция или настройки изменились. Откройте сохранённый разбор через историю.".into())
            };
            app.hud_error = result.err();
            invalidate(pending.owner);
        });
        return;
    }
    APP.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            // The explicit Start belongs to the restored owner. A nested
            // callback must not consume it before App can accept the action.
            // The next outer drain revalidates the captured source as usual.
            return;
        };
        let pending = PENDING.with(|slot| slot.borrow_mut().take());
        let Some(pending) = pending else { return };
        if unsafe { IsWindow(pending.owner) == 0 } {
            return;
        }
        let Some(app) = slot.as_mut() else {
            return;
        };
        let result = if available(app) && pending.input.matches(app) {
            pending.prepared.finish_assist(app, &app.title)
        } else {
            Err("Партия или настройки изменились. Выберите сложность ещё раз.")
        };
        match result {
            Ok(mut take) => {
                // Only a fully prepared, explicitly accepted choice may be
                // remembered. Storage failure is a visible preference warning;
                // it does not turn a valid Start into an unavailable instrument.
                let preference_warning = remember(
                    app.ci,
                    pending.input.place,
                    &pending.remembered,
                    pending.input.keyboard,
                    preferences::Selection {
                        choice: pending.choice,
                        hints: pending.input.hints,
                    },
                )
                .err();
                take.ordinary_assist();
                if let Some(training) = &mut app.practice {
                    training.close_history();
                }
                take.activate(app);
                app.focus = None;
                app.hover = None;
                app.hud_error = preference_warning.map(str::to_owned);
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
    let hwnd = WINDOW.get();
    CANCELLED.set(hwnd);
    PENDING.with(|slot| slot.borrow_mut().take());
    PENDING_REVIEW.with(|slot| slot.borrow_mut().take());
    PANEL.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut() {
            if let Some(panel) = slot.as_mut() {
                panel.accepted = false;
                panel.review_requested = None;
            }
        }
    });
    if hwnd != 0 {
        unsafe { DestroyWindow(hwnd) };
        reap(hwnd);
    }
}
