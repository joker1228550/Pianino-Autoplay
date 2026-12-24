//! Explicit persistence on the existing HUD and sound surfaces. The ordinary
//! profile follows LOCALAPPDATA selected by the native profile launcher.
use super::*;
use crate::desktop_settings::{Preview, Settings, Snapshot, Store};

const UNAVAILABLE: &str = "Папка настроек HUD и звука недоступна. Действующие значения сохранены.";

pub(crate) struct State {
    store: Option<Store>,
    temporary: bool,
    pub initial: Settings,
    pub warning: Option<String>,
    hud_snapshot: Option<Snapshot>,
    hud_review: Option<crate::desktop_settings::legacy_hud::Review>,
    pub hud_revision: u64,
    pub hud_focus: Option<usize>,
    hud_import_failed: bool,
    pub hud_choosing: bool,
    monitor_saved: Option<String>,
    monitor_draft: Option<String>,
    displays: Vec<layer::Display>,
    drag_before: Option<(crate::desktop_settings::Hud, Option<String>)>,
}
impl State {
    pub fn new(ci: bool) -> Self {
        let override_path = ci
            .then(|| std::env::var_os("PIANINO_DESKTOP_PROFILE"))
            .flatten();
        let temporary = ci && override_path.is_none();
        let path = if ci {
            override_path.map(PathBuf::from).filter(|p| p.is_absolute())
        } else {
            sc::location().map(|p| p.with_file_name("desktop-settings.v1"))
        };
        let store = path.map(Store::new);
        let loaded = if temporary {
            Ok(None)
        } else {
            store
                .as_ref()
                .ok_or(UNAVAILABLE)
                .and_then(Store::load)
                .map(Some)
        };
        let (initial, monitor_saved, warning) = match loaded {
            Ok(snapshot) => {
                let monitor = snapshot.as_ref().and_then(|s| s.monitor.clone());
                (
                    snapshot.map(|s| s.settings).unwrap_or_default(),
                    monitor,
                    None,
                )
            }
            Err(error) => (Settings::default(), None, Some(error.to_owned())),
        };
        Self {
            store,
            temporary,
            initial,
            warning,
            hud_snapshot: None,
            hud_review: None,
            hud_revision: 0,
            hud_focus: None,
            hud_import_failed: false,
            hud_choosing: false,
            monitor_draft: monitor_saved.clone(),
            monitor_saved,
            displays: Vec::new(),
            drag_before: None,
        }
    }

    pub fn snapshot(&self) -> Result<Option<Snapshot>, String> {
        if self.temporary {
            return Ok(None);
        }
        self.store
            .as_ref()
            .ok_or(UNAVAILABLE)
            .and_then(Store::load)
            .map(Some)
            .map_err(str::to_owned)
    }

    pub fn save_preview(
        &self,
        next: Preview,
        expected: Option<&Snapshot>,
        legacy: Option<&crate::desktop_settings::legacy::Review>,
    ) -> Result<(), String> {
        if self.temporary {
            return legacy.map_or(Ok(()), |source| source.verify().map_err(str::to_owned));
        }
        let store = self.store.as_ref().ok_or(UNAVAILABLE)?;
        let expected = expected
            .ok_or("Снова откройте «Звучание», чтобы перечитать настройки перед сохранением.")?;
        match legacy {
            Some(source) => store.save_preview_review(next, expected, Some(source)),
            None => store.save_preview(next, expected),
        }
        .map(|_| ())
        .map_err(str::to_owned)
    }

    fn save_hud(&self, next: crate::desktop_settings::Hud) -> Result<(), String> {
        if self.hud_import_failed {
            return Err(
                "Выберите корректный прежний HUD или отмените импорт. Настройки не изменены."
                    .into(),
            );
        }
        if self.temporary {
            return self
                .hud_review
                .as_ref()
                .map_or(Ok(()), |source| source.verify().map_err(str::to_owned));
        }
        let store = self.store.as_ref().ok_or(UNAVAILABLE)?;
        let expected = self
            .hud_snapshot
            .as_ref()
            .ok_or("Снова откройте настройку HUD, чтобы перечитать профиль перед сохранением.")?;
        let result = if self.monitor_draft != expected.monitor {
            store.save_hud_placement(
                next,
                self.monitor_draft.clone(),
                expected,
                self.hud_review.as_ref(),
            )
        } else if let Some(review) = self.hud_review.as_ref() {
            store.save_hud_review(next, expected, Some(review))
        } else {
            store.save_hud(next, expected)
        };
        result.map(|_| ()).map_err(str::to_owned)
    }
    pub(crate) fn refresh_displays(&mut self, hwnd: Handle) {
        self.displays = layer::displays(unsafe { GetDpiForWindow(hwnd) }.max(96));
    }

    fn monitor(&self, editing: bool) -> Option<&str> {
        if editing {
            self.monitor_draft.as_deref()
        } else {
            self.monitor_saved.as_deref()
        }
    }

    pub(crate) fn display(&self, editing: bool) -> Option<&layer::Display> {
        let name = self.monitor(editing)?;
        self.displays.iter().find(|display| display.device == name)
    }

    pub(crate) fn monitor_label(&self) -> String {
        match self.monitor(true) {
            None => "По окну студии".into(),
            Some(_) => self
                .display(true)
                .map_or_else(|| "Монитор отключён".into(), layer::Display::label),
        }
    }

    pub fn hud_identity(&self) -> String {
        format!(
            "hud:{}:{}",
            self.hud_revision,
            self.hud_review
                .as_ref()
                .map_or_else(String::new, |v| v.identity())
        )
    }
    pub fn hud_reviewing(&self) -> bool {
        self.hud_review.is_some()
    }
    pub fn hud_status(&self, error: Option<&str>, extended: bool) -> String {
        if let Some(error) = error {
            return error.into();
        }
        if self.hud_reviewing() {
            "Прежний HUD · формат 2. Просмотрите параметры и сохраните. Автопоказ — со следующего ручного сеанса.".into()
        } else if extended {
            "HUD · формат 2. Изменения видны в оверлее. Автопоказ — со следующего ручного сеанса."
                .into()
        } else {
            "Настройка HUD. «Прежний HUD…» открывает сохранённые параметры для просмотра.".into()
        }
    }
}

pub(super) fn hud_tab(app: &mut App, back: bool) {
    let keys = hud_actions(app);
    let i = app
        .desktop
        .hud_focus
        .and_then(|k| keys.iter().position(|v| *v == k));
    app.desktop.hud_focus = Some(
        keys[i.map_or(if back { keys.len() - 1 } else { 0 }, |i| {
            (i + if back { keys.len() - 1 } else { 1 }) % keys.len()
        })],
    );
}
fn hud_actions(app: &App) -> Vec<usize> {
    let mut keys = vec![0x25, 0x27, 0x26, 0x28, 0xbd, 0xbb, 0x22, 0x21];
    if app.placement.settings().legacy().is_some() {
        keys.extend([
            crate::hud::WIDTH_DOWN,
            crate::hud::WIDTH_UP,
            crate::hud::HEIGHT_DOWN,
            crate::hud::HEIGHT_UP,
            crate::hud::AHEAD_DOWN,
            crate::hud::AHEAD_UP,
            crate::hud::AUTO_SHOW,
            crate::hud::ALL_KEYS,
        ]);
    }
    if workspace::requested() {
        keys.extend([crate::hud::MONITOR, crate::hud::RESET_POSITION]);
    }
    keys.extend([0x52, crate::hud::IMPORT, 27, 13]);
    keys
}
pub(super) fn hud_allowed(app: &App, key: usize, revision: u64) -> bool {
    app.placement.editing()
        && app.desktop.hud_revision == revision
        && hud_actions(app).contains(&key)
}
pub(super) fn hud_activate(hwnd: Handle, app: &mut App) {
    let key = app.desktop.hud_focus.unwrap_or(13);
    hud_command(hwnd, app, key, false);
}

pub(super) fn hud_command(hwnd: Handle, app: &mut App, key: usize, repeat: bool) -> bool {
    if key == 0x50 && !repeat && !app.placement.editing() {
        app.desktop.hud_snapshot = None;
        app.desktop.hud_review = None;
        app.desktop.hud_revision = app.desktop.hud_revision.wrapping_add(1);
        app.desktop.hud_focus = None;
        app.desktop.hud_import_failed = false;
        match app.desktop.snapshot() {
            Ok(snapshot) => {
                let value = snapshot
                    .as_ref()
                    .map_or(app.placement.saved.stored(), |s| s.settings.hud);
                app.desktop.monitor_draft = snapshot
                    .as_ref()
                    .map_or_else(|| app.desktop.monitor_saved.clone(), |s| s.monitor.clone());
                app.desktop
                    .monitor_saved
                    .clone_from(&app.desktop.monitor_draft);
                app.desktop.refresh_displays(hwnd);
                app.placement.draft(value);
                app.desktop.hud_snapshot = snapshot;
                app.hud_error = None;
            }
            Err(error) => {
                app.desktop
                    .monitor_draft
                    .clone_from(&app.desktop.monitor_saved);
                app.desktop.refresh_displays(hwnd);
                app.placement.key(key, false);
                app.hud_error = Some(error);
            }
        }
        return true;
    }
    if !repeat && app.placement.editing() && workspace::enabled(hwnd) {
        if key == crate::hud::MONITOR {
            app.desktop.refresh_displays(hwnd);
            let mut labels = vec!["По окну студии".to_owned()];
            labels.extend(app.desktop.displays.iter().map(layer::Display::label));
            let selected = match app.desktop.monitor_draft.as_deref() {
                None => Some(0),
                Some(name) => app
                    .desktop
                    .displays
                    .iter()
                    .position(|d| d.device == name)
                    .map(|i| i + 1),
            };
            app.desktop.hud_choosing = true;
            app.layer.hide();
            let result = game::acapella::picker::choose(hwnd, &labels, selected);
            app.desktop.hud_choosing = false;
            match result {
                Ok(Some(0)) => app.desktop.monitor_draft = None,
                Ok(Some(i)) => {
                    if let Some(d) = app.desktop.displays.get(i - 1) {
                        app.desktop.monitor_draft = Some(d.device.clone());
                    }
                }
                Ok(None) => {}
                Err(error) => app.hud_error = Some(error),
            }
            return true;
        }
        if key == crate::hud::RESET_POSITION {
            app.placement.reset_position();
            app.desktop.monitor_draft = None;
            return true;
        }
    }
    if key == crate::hud::IMPORT && !repeat && app.placement.editing() {
        app.desktop.hud_choosing = true;
        app.layer.hide();
        let selected = document::pick_legacy_hud(hwnd, app.ci).and_then(|path| {
            path.map(|path| {
                crate::desktop_settings::legacy_hud::Review::load(&path).map_err(str::to_owned)
            })
            .transpose()
        });
        app.desktop.hud_choosing = false;
        match selected {
            Ok(Some(review)) => {
                app.placement.import(review.preferences());
                app.desktop.hud_review = Some(review);
                app.desktop.hud_revision = app.desktop.hud_revision.wrapping_add(1);
                app.desktop.hud_focus = Some(13);
                app.desktop.hud_import_failed = false;
                app.hud_error = None;
            }
            Ok(None) => {}
            Err(error) => {
                app.hud_error = Some(error);
                app.desktop.hud_import_failed = true;
            }
        }
        return true;
    }
    if key == 13 && !repeat && app.placement.editing() {
        if let Err(error) = app.desktop.save_hud(app.placement.settings().stored()) {
            app.hud_error = Some(error);
            return true;
        }
        app.desktop
            .monitor_saved
            .clone_from(&app.desktop.monitor_draft);
        app.placement.key(key, false);
        app.desktop.hud_snapshot = None;
        app.desktop.hud_review = None;
        app.desktop.hud_revision = app.desktop.hud_revision.wrapping_add(1);
        app.desktop.hud_focus = None;
        app.desktop.hud_import_failed = false;
        app.hud_error = None;
        notice_bridge::emit(
            hwnd,
            app,
            pianino_neon::notifications::Event::new(
                pianino_neon::notifications::Category::SettingsSaved,
                "HUD",
                "Параметры HUD сохранены; автопоказ действует со следующего ручного сеанса",
            ),
        );
        return true;
    }
    let was_editing = app.placement.editing();
    let result = app.placement.key(key, repeat);
    if !app.placement.editing() {
        app.desktop
            .monitor_draft
            .clone_from(&app.desktop.monitor_saved);
        app.desktop.drag_before = None;
        app.desktop.hud_snapshot = None;
        app.desktop.hud_review = None;
        app.desktop.hud_focus = None;
        app.desktop.hud_import_failed = false;
        if was_editing {
            app.desktop.hud_revision = app.desktop.hud_revision.wrapping_add(1);
        }
        if was_editing && key == 27 && !repeat {
            app.hud_error = None;
        }
    }
    result
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetCursorPos(point: *mut [i32; 2]) -> i32;
    fn GetCapture() -> Handle;
}

fn move_pointer(hwnd: Handle, app: &mut App) {
    let mut point = [0; 2];
    // SAFETY: live POINT; signed physical desktop coordinates.
    if unsafe { GetCursorPos(&mut point) } == 0 {
        return;
    }
    let Some(display) = app.desktop.displays.iter().find(|d| d.contains(point)) else {
        return;
    };
    let keys = canvas::overlay::keyboard(app);
    let whites = (keys.first..=keys.last)
        .filter(|p| !matches!(p % 12, 1 | 3 | 6 | 8 | 10))
        .count();
    if app
        .placement
        .move_to(display.work, display.dpi, whites, point)
    {
        app.desktop.monitor_draft = Some(display.device.clone());
        sync_layer(hwnd, app);
        invalidate(hwnd);
    }
}

pub(super) fn drag_route(hwnd: Handle, app: &mut App, msg: u32, wp: usize, lp: isize) -> bool {
    if app.desktop.drag_before.is_some() {
        if msg == 0x200 {
            move_pointer(hwnd, app);
            return true;
        }
        if msg == 0x202 {
            app.desktop.drag_before = None;
            if unsafe { GetCapture() } == hwnd {
                unsafe { ReleaseCapture() };
            }
            invalidate(hwnd);
            return true;
        }
        if matches!(msg, 0x08 | 0x1f | 0x215 | 0x10 | 0x7e)
            || (msg == 0x05 && wp == 1)
            || (msg == 0x100 && wp == 27)
        {
            if let Some((geometry, monitor)) = app.desktop.drag_before.take() {
                if app.placement.editing() {
                    app.placement.draft(geometry);
                    app.desktop.monitor_draft = monitor;
                }
            }
            if unsafe { GetCapture() } == hwnd {
                unsafe { ReleaseCapture() };
            }
            sync_layer(hwnd, app);
            invalidate(hwnd);
            return msg == 0x100;
        }
        if matches!(msg, 0x201 | 0x203..=0x209 | 0x20a | 0x20e | 0x100..=0x109) {
            return true;
        }
    }
    if msg != 0x201
        || !app.placement.editing()
        || !workspace::enabled(hwnd)
        || app.pressed.is_some()
        || app.scrub_frame.is_some()
        || app.data.is_some()
    {
        return false;
    }
    let layout = app_layout(hwnd, app);
    let x = lp as i16 as i32;
    let y = (lp >> 16) as i16 as i32;
    if !layout.hud_drag_hit(x, y, app.placement.settings().legacy().is_some()) {
        return false;
    }
    app.desktop.refresh_displays(hwnd);
    app.desktop.drag_before = Some((
        app.placement.settings().stored(),
        app.desktop.monitor_draft.clone(),
    ));
    // SAFETY: capture belongs exclusively to the explicit edit gesture.
    unsafe { SetCapture(hwnd) };
    if unsafe { GetCapture() } != hwnd {
        app.desktop.drag_before = None;
    }
    invalidate(hwnd);
    true
}

pub(super) fn metric(app: &App, key: usize, part: isize) -> isize {
    let hud = app.placement.settings().stored();
    match key {
        710 => app.placement.editing() as isize,
        711 => app.placement.active as isize,
        712 => hud.x.into(),
        713 => hud.y.into(),
        714 => hud.zoom.into(),
        715 => app.placement.settings().opacity().into(),
        716 => hud.still as isize,
        717 => app.player.volume().into(),
        718 => crate::runtime::selected_output().is_some() as isize,
        719 => app.hud_error.is_some() as isize,
        720 => app
            .sound
            .picker
            .as_ref()
            .map_or(app.sound.remember, |p| p.remember) as isize,
        721 => app.sound.error as isize,
        722 => app.sound.picker.as_ref().map_or(-1, |p| p.cursor as isize),
        723 => crate::runtime::selected_output().map_or(0, |id| {
            // Read-only digest words, never the private endpoint text.
            let digest = pianino_midi::project_file::sha256(id.as_bytes());
            usize::try_from(part)
                .ok()
                .filter(|p| *p < 8)
                .map_or(-1, |p| {
                    u32::from_le_bytes(digest[p * 4..p * 4 + 4].try_into().unwrap()) as isize
                })
        }),
        724 => {
            (crate::runtime::selected_route().profile
                == pianino_output::latency::BufferProfile::LowLatency) as isize
        }
        725 => {
            (app.sound
                .picker
                .as_ref()
                .map_or(app.sound.buffer_profile, |p| p.buffer_profile)
                == pianino_output::latency::BufferProfile::LowLatency) as isize
        }
        970 => app.placement.settings().legacy().is_some() as isize,
        971 => app
            .placement
            .settings()
            .legacy()
            .is_some_and(|v| v.enabled()) as isize,
        972 => app
            .placement
            .settings()
            .legacy()
            .is_some_and(|v| v.all_keys()) as isize,
        973 => app.placement.visible() as isize,
        974 => app.placement.settings().lookahead() as isize,
        975 => canvas::overlay::keyboard(app).first.into(),
        976 => canvas::overlay::keyboard(app).last.into(),
        977 => app.desktop.hud_reviewing() as isize,
        978 => app.placement.settings().legacy().map_or(-1, |v| {
            usize::try_from(part)
                .ok()
                .filter(|i| *i < 7)
                .map_or(-1, |i| (v.value(i) * 1_000_000.).round_ties_even() as isize)
        }),
        _ => -1,
    }
}
