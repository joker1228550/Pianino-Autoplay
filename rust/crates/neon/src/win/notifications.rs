//! Owner-thread notification UI. Windows retain only scalar cookies;
//! callbacks find a weak Rust state and queue typed navigation intents.
mod interaction;
mod native;

use super::{
    GetClientRect, GetDpiForWindow, Handle, InvalidateRect, KillTimer, Rect, SetTimer, ShowWindow,
};
pub use crate::canvas::notifications::Page;
use crate::canvas::notifications::{CenterView, Geometry, Hit, Model, Painter, SettingsView};
use pianino_neon::notifications::{
    Action, Category, Center, Context, Entry, Event, PreferenceSnapshot, Preferences, Store,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    path::PathBuf,
    ptr::null,
    rc::Rc,
    time::{Duration, Instant},
};

pub const ACTION_MESSAGE: u32 = 0x8161;
const TIMER: usize = 1;
const ACTION_LIMIT: usize = 8;
const PRESS_LIMIT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowKind {
    Center,
    Settings,
    Toast,
}

enum Effect {
    Show(Handle),
    Hide(Handle, bool),
}

impl From<Page> for WindowKind {
    fn from(page: Page) -> Self {
        match page {
            Page::Center => Self::Center,
            Page::Settings => Self::Settings,
        }
    }
}

fn page_index(page: Page) -> usize {
    usize::from(page == Page::Settings)
}

struct Press {
    hit: Hit,
    geometry: Geometry,
    revision: u64,
    at: Instant,
}

struct Panel {
    window: native::Window,
    geometry: Geometry,
    model: Model,
    painter: Painter,
    visible: bool,
    revision: u64,
    pressed: Option<Press>,
    select_query: bool,
    surrogate: Option<u16>,
}

impl Panel {
    fn changed(&mut self) {
        self.revision = self.revision.saturating_add(1);
        self.pressed = None;
        self.painter.prepare(self.geometry, &mut self.model);
        unsafe { InvalidateRect(self.window.hwnd, null(), 0) };
    }

    fn resize(&mut self) {
        let mut rect = Rect::default();
        if unsafe { GetClientRect(self.window.hwnd, &mut rect) } == 0 {
            return;
        }
        let Some(geometry) =
            Geometry::panel(rect.r, rect.b, unsafe { GetDpiForWindow(self.window.hwnd) })
        else {
            return;
        };
        if self.geometry != geometry {
            self.geometry = geometry;
            self.changed();
        }
    }
}

struct Toast {
    window: native::Window,
    geometry: Geometry,
    placement: Option<[i32; 4]>,
    entry: Option<Entry>,
    painter: Painter,
    visible: bool,
    deadline: Option<u64>,
    pressed: Option<Press>,
    revision: u64,
    presented_id: Option<u64>,
}

struct State {
    ci: bool,
    ci_foreground: Option<bool>,
    epoch: Instant,
    owner: Handle,
    performing: bool,
    center: Center,
    store: Option<Store>,
    snapshot: Option<PreferenceSnapshot>,
    storage_error: Option<String>,
    load_warning_pending: bool,
    panels: [Option<Panel>; 2],
    toast: Option<Toast>,
    actions: VecDeque<Action>,
    sound_count: usize,
    toast_count: usize,
    save_count: usize,
    stop_binding: u16,
    stop_requested: bool,
    unread_cache: Rc<Cell<usize>>,
    effects: Vec<Effect>,
}

/// The App owns this service. Dropping it removes registry entries, stops
/// its one expiry timer and destroys all three possible native windows.
pub struct Service {
    state: Rc<RefCell<State>>,
    unread_cache: Rc<Cell<usize>>,
    pending: Vec<Effect>,
}

/// Owns no App borrow. Activation must run after the caller has released
/// the main-window state, because Win32 sends focus messages synchronously.
pub(super) struct Deferred {
    state: Rc<RefCell<State>>,
    owner: Handle,
    effects: Vec<Effect>,
}

impl Deferred {
    pub(super) fn flush(self) {
        native::flush_effects(&self.state, self.owner, self.effects);
    }
}

impl Service {
    pub fn new(ci: bool) -> Self {
        let path = if ci {
            std::env::var_os("PIANINO_NOTICE_PROFILE")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        } else {
            None
        }
        .or_else(|| crate::shortcuts::location().map(|p| p.with_file_name("neon-ui3180.json")));
        Self::with_store(ci, path.map(Store::new))
    }

    fn with_store(ci: bool, store: Option<Store>) -> Self {
        let loaded = store
            .as_ref()
            .ok_or("Папка настроек уведомлений недоступна.")
            .and_then(Store::load);
        let (snapshot, storage_error) = match loaded {
            Ok(value) => (Some(value), None),
            Err(error) => (None, Some(error.to_owned())),
        };
        let preferences = snapshot
            .as_ref()
            .map_or_else(Preferences::default, PreferenceSnapshot::preferences);
        let unread_cache = Rc::new(Cell::new(0));
        Self {
            state: Rc::new(RefCell::new(State {
                ci,
                ci_foreground: None,
                epoch: Instant::now(),
                owner: 0,
                performing: false,
                center: Center::new(preferences),
                store,
                snapshot,
                load_warning_pending: storage_error.is_some(),
                storage_error,
                panels: [None, None],
                toast: None,
                actions: VecDeque::with_capacity(ACTION_LIMIT),
                sound_count: 0,
                toast_count: 0,
                save_count: 0,
                stop_binding: 0,
                stop_requested: false,
                unread_cache: unread_cache.clone(),
                effects: Vec::new(),
            })),
            unread_cache,
            pending: Vec::new(),
        }
    }

    pub fn record(&mut self, owner: Handle, event: Event, performing: bool) {
        let mut state = self.state.borrow_mut();
        if !state.bind(owner, performing) {
            return;
        }
        let context = state.context();
        if state.center.record(event, context) {
            state.publish();
        }
        state.sync(&self.state);
    }

    pub fn set_update(&mut self, owner: Handle, event: Option<Event>, performing: bool) {
        let mut state = self.state.borrow_mut();
        if !state.bind(owner, performing) {
            return;
        }
        let context = state.context();
        if state.center.set_update(event, context) {
            state.publish();
        }
        state.sync(&self.state);
    }

    pub fn sync(&mut self, owner: Handle, performing: bool) {
        let Ok(mut state) = self.state.try_borrow_mut() else {
            return;
        };
        if state.bind(owner, performing) {
            state.sync(&self.state);
        }
    }

    pub fn open_deferred(&mut self, owner: Handle, page: Page) -> Result<(), String> {
        let mut state = self.state.borrow_mut();
        let performing = state.performing;
        if !state.bind(owner, performing) {
            return Err("Окно уведомлений принадлежит другой студии.".into());
        }
        let result = state.open(page, &self.state);
        // Native callbacks must not flush these owner-originated effects
        // while the caller still owns the main App borrow.
        self.pending.append(&mut state.effects);
        result
    }

    pub(super) fn take_deferred(&mut self) -> Option<Deferred> {
        if self.pending.is_empty() {
            return None;
        }
        Some(Deferred {
            state: Rc::clone(&self.state),
            owner: self.state.borrow().owner,
            effects: std::mem::take(&mut self.pending),
        })
    }

    #[cfg(test)]
    pub fn open(&mut self, owner: Handle, page: Page) -> Result<(), String> {
        let result = self.open_deferred(owner, page);
        if let Some(deferred) = self.take_deferred() {
            deferred.flush();
        }
        result
    }

    pub fn unread(&self) -> usize {
        self.unread_cache.get()
    }
    pub fn take_action(&mut self) -> Option<Action> {
        self.state.borrow_mut().actions.pop_front()
    }
    pub fn set_stop_binding(&mut self, binding: u16) {
        self.state.borrow_mut().stop_binding = binding;
    }
    pub fn take_stop(&mut self) -> bool {
        std::mem::take(&mut self.state.borrow_mut().stop_requested)
    }
    #[cfg(test)]
    pub fn window(&self, page: Page) -> Handle {
        self.state.borrow().panels[page_index(page)]
            .as_ref()
            .filter(|p| p.window.valid())
            .map_or(0, |p| p.window.hwnd)
    }
    #[cfg(test)]
    pub fn toast_window(&self) -> Handle {
        self.state
            .borrow()
            .toast
            .as_ref()
            .filter(|p| p.window.valid())
            .map_or(0, |p| p.window.hwnd)
    }

    /// Explicit CI fixture context only. It never activates a desktop
    /// window, emits sound, or changes authorization outside this service.
    pub fn ci_foreground(&mut self, foreground: Option<bool>) {
        let mut state = self.state.borrow_mut();
        if state.ci {
            state.ci_foreground = foreground;
        }
    }

    pub fn metric(&self, index: usize) -> isize {
        self.state.borrow().metric(index)
    }
}

impl State {
    fn bind(&mut self, owner: Handle, performing: bool) -> bool {
        if owner == 0 || self.owner != 0 && self.owner != owner {
            return false;
        }
        self.owner = owner;
        self.performing = performing;
        if std::mem::take(&mut self.load_warning_pending) {
            let mut event = Event::new(
                Category::Warnings,
                "Настройки уведомлений",
                "Настройки уведомлений не прочитаны; исходный файл сохранён.",
            );
            event.key = Some("notifications-profile-load".into());
            event.action = Some(Action::OpenSettings);
            let context = self.context();
            self.center.record(event, context);
            self.publish();
        }
        true
    }

    fn now(&self) -> u64 {
        self.epoch.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
    }

    fn context(&self) -> Context {
        let foreground = self.ci_foreground.unwrap_or_else(|| {
            let active = native::foreground();
            active == self.owner
                || self.panels[0]
                    .as_ref()
                    .is_some_and(|p| p.visible && active == p.window.hwnd)
        });
        Context {
            now_ms: self.now(),
            foreground,
            performing: self.performing,
        }
    }

    fn publish(&mut self) {
        self.unread_cache.set(self.center.unread());
        if let Some(panel) = &mut self.panels[0]
            && let Model::Center(view) = &mut panel.model
        {
            view.entries = self.center.entries().iter().cloned().collect();
            view.unread = self.center.unread();
            view.update_pending = self.center.update_pending();
            panel.changed();
        }
        if self.owner != 0 {
            unsafe { InvalidateRect(self.owner, null(), 0) };
        }
    }

    fn reload(&mut self) {
        let result = self
            .store
            .as_ref()
            .ok_or("Папка настроек уведомлений недоступна.")
            .and_then(Store::load);
        match result {
            Ok(snapshot) => {
                let preferences = snapshot.preferences();
                if preferences != self.center.preferences() {
                    self.center.apply_preferences(preferences);
                }
                self.snapshot = Some(snapshot);
                self.storage_error = None;
            }
            Err(error) => {
                self.snapshot = None;
                self.storage_error = Some(error.to_owned());
            }
        }
    }

    fn open(&mut self, page: Page, shared: &Rc<RefCell<Self>>) -> Result<(), String> {
        let index = page_index(page);
        let showing = self.panels[index]
            .as_ref()
            .is_some_and(|p| p.visible && p.window.valid());
        if page == Page::Settings && !showing {
            self.reload();
        }
        if self.panels[index]
            .as_ref()
            .is_none_or(|p| !p.window.valid())
        {
            let window = native::Window::new(self.owner, page.into(), Rc::downgrade(shared))?;
            let model = match page {
                Page::Center => Model::Center(CenterView::new()),
                Page::Settings => Model::Settings(SettingsView::new(
                    self.center.preferences(),
                    self.snapshot.is_some(),
                    self.storage_error.clone(),
                )),
            };
            let mut panel = Panel {
                window,
                geometry: Geometry::panel(640, 560, 96).unwrap(),
                model,
                painter: Painter::default(),
                visible: false,
                revision: 0,
                pressed: None,
                select_query: false,
                surrogate: None,
            };
            panel.resize();
            self.panels[index] = Some(panel);
        }
        if page == Page::Center {
            self.center.open();
        }
        if page == Page::Settings && !showing {
            let panel = self.panels[index].as_mut().unwrap();
            panel.model = Model::Settings(SettingsView::new(
                self.center.preferences(),
                self.snapshot.is_some(),
                self.storage_error.clone(),
            ));
            panel.select_query = false;
            panel.surrogate = None;
        }
        self.publish();
        let panel = self.panels[index].as_mut().unwrap();
        panel.visible = true;
        panel.changed();
        self.effects.push(Effect::Show(panel.window.hwnd));
        self.sync(shared);
        Ok(())
    }

    fn close(&mut self, page: Page, restore: bool) {
        if let Some(panel) = &mut self.panels[page_index(page)] {
            if let Model::Center(view) = &mut panel.model {
                view.cancel_clear();
            }
            panel.visible = false;
            panel.pressed = None;
            panel.surrogate = None;
            self.effects.push(Effect::Hide(panel.window.hwnd, restore));
        }
        if page == Page::Center {
            self.center.close();
        }
    }

    fn sync(&mut self, shared: &Rc<RefCell<Self>>) {
        let mut context = self.context();
        let placement = native::client(self.owner).and_then(|client| {
            Geometry::toast(
                unsafe { GetDpiForWindow(self.owner) },
                client,
                self.center.preferences().corner,
            )
        });
        // Do not consume the first-display flag when no readable surface
        // fits inside the owner's content or the owner is minimized.
        context.foreground &= placement.is_some();
        let presentation = self.center.observe(context);
        let entry = presentation.toast.cloned();
        let sound = presentation.play_sound;
        let deadline = presentation.deadline_ms;
        if self.toast.as_ref().is_none_or(|t| !t.window.valid()) && deadline.is_some() {
            let geometry = placement.map(|(_, geometry)| geometry).unwrap_or_else(|| {
                Geometry::toast(96, [0, 0, 880, 520], self.center.preferences().corner)
                    .unwrap()
                    .1
            });
            match native::Window::new(self.owner, WindowKind::Toast, Rc::downgrade(shared)) {
                Ok(window) => {
                    self.toast = Some(Toast {
                        window,
                        geometry,
                        placement: None,
                        entry: None,
                        painter: Painter::default(),
                        visible: false,
                        deadline: None,
                        pressed: None,
                        revision: 0,
                        presented_id: None,
                    })
                }
                Err(_) => {
                    self.center.dismiss_toast();
                    return;
                }
            }
        }
        let Some(toast) = &mut self.toast else {
            return;
        };
        if toast.deadline != deadline {
            unsafe { KillTimer(toast.window.hwnd, TIMER) };
            toast.deadline = None;
            if let Some(deadline) = deadline {
                let wait = deadline
                    .saturating_sub(context.now_ms)
                    .clamp(1, u64::from(u32::MAX)) as u32;
                if unsafe { SetTimer(toast.window.hwnd, TIMER, wait, 0) } != 0 {
                    toast.deadline = Some(deadline);
                } else {
                    self.center.dismiss_toast();
                    toast.entry = None;
                    toast.visible = false;
                    unsafe { ShowWindow(toast.window.hwnd, 0) };
                    return;
                }
            }
        }
        let Some((entry, (place, geometry))) = entry.zip(placement) else {
            toast.pressed = None;
            toast.entry = None;
            if toast.visible {
                unsafe { ShowWindow(toast.window.hwnd, 0) };
                toast.visible = false;
            }
            return;
        };
        let changed = toast.entry.as_ref() != Some(&entry) || toast.geometry != geometry;
        let entry_id = entry.id;
        if changed {
            toast.revision = toast.revision.saturating_add(1);
            toast.pressed = None;
            toast.entry = Some(entry);
            toast.geometry = geometry;
        }
        if toast.placement != Some(place) || !toast.visible {
            if !native::show_toast(toast.window.hwnd, place) {
                self.center.dismiss_toast();
                unsafe {
                    KillTimer(toast.window.hwnd, TIMER);
                    ShowWindow(toast.window.hwnd, 0);
                }
                toast.deadline = None;
                toast.visible = false;
                return;
            }
            toast.placement = Some(place);
            toast.visible = true;
        }
        if changed {
            unsafe { InvalidateRect(toast.window.hwnd, null(), 0) };
        }
        if toast.presented_id != Some(entry_id) {
            self.toast_count = self.toast_count.saturating_add(1);
            toast.presented_id = Some(entry_id);
        }
        if sound
            && toast.visible
            && !self.ci
            && toast.entry.as_ref().is_some_and(|entry| {
                native::paint_now(toast.window.hwnd, &mut toast.painter, toast.geometry, entry)
            })
            && native::beep()
        {
            self.sound_count = self.sound_count.saturating_add(1);
        }
    }

    fn save(&mut self, shared: &Rc<RefCell<Self>>) {
        let Some(Panel {
            model: Model::Settings(view),
            ..
        }) = self.panels[1].as_ref()
        else {
            return;
        };
        if !view.can_save {
            return;
        }
        let next = view.draft.normalized();
        let result = self
            .store
            .as_ref()
            .zip(self.snapshot.as_ref())
            .ok_or("Профиль настроек недоступен; изменения не сохранены.")
            .and_then(|(store, snapshot)| store.save(next, snapshot));
        match result {
            Ok(snapshot) => {
                self.snapshot = Some(snapshot);
                self.center.apply_preferences(next);
                self.save_count = self.save_count.saturating_add(1);
                self.close(Page::Settings, true);
                let context = self.context();
                self.center.record(
                    Event::new(
                        Category::SettingsSaved,
                        "Уведомления",
                        "Настройки уведомлений сохранены.",
                    ),
                    context,
                );
                self.publish();
                self.sync(shared);
            }
            Err(error) => {
                if let Some(panel) = &mut self.panels[1] {
                    if let Model::Settings(view) = &mut panel.model {
                        view.error = Some(error.into());
                    }
                    panel.changed();
                }
            }
        }
    }

    fn queue(&mut self, action: Action) {
        if self.actions.len() >= ACTION_LIMIT || self.actions.back() == Some(&action) {
            return;
        }
        self.actions.push_back(action);
        if !native::post_action(self.owner) {
            self.actions.pop_back();
            return;
        }
        self.close(Page::Center, true);
        self.center.dismiss_toast();
    }

    fn activate(&mut self, page: Page, hit: Hit, shared: &Rc<RefCell<Self>>) {
        let Some(panel) = self.panels[page_index(page)].as_ref().filter(|p| p.visible) else {
            return;
        };
        if !panel
            .geometry
            .controls(&panel.model)
            .iter()
            .any(|c| c.enabled && c.hit == hit)
        {
            return;
        }
        match hit {
            Hit::Close | Hit::Cancel => self.close(page, true),
            Hit::Settings => {
                let _ = self.open(Page::Settings, shared);
            }
            Hit::Clear => {
                if let Some(panel) = &mut self.panels[0]
                    && let Model::Center(view) = &mut panel.model
                    && view.begin_clear()
                {
                    panel.changed();
                }
            }
            Hit::ClearCancel => {
                if let Some(panel) = &mut self.panels[0]
                    && let Model::Center(view) = &mut panel.model
                    && view.cancel_clear()
                {
                    panel.changed();
                }
            }
            Hit::ClearConfirm => {
                let confirmed = self.panels[0]
                    .as_mut()
                    .and_then(|panel| match &mut panel.model {
                        Model::Center(view) => view.clear.take(),
                        _ => None,
                    });
                let Some(confirmed) = confirmed else {
                    return;
                };
                let removed = self.center.clear(&confirmed.entries);
                if let Some(panel) = &mut self.panels[0]
                    && let Model::Center(view) = &mut panel.model
                {
                    view.focus = Hit::Search;
                    view.notice = Some(format!(
                        "Удалено: {removed} из {}. Новые и изменившиеся события сохранены.",
                        confirmed.entries.len()
                    ));
                }
                self.publish();
            }
            Hit::MarkRead(id, revision) => {
                if self.center.mark_read(id, revision) {
                    self.publish();
                }
            }
            Hit::Save => self.save(shared),
            Hit::Action => {
                let action = self.panels[0].as_ref().and_then(|p| match &p.model {
                    Model::Center(v) => v.selected().and_then(|e| e.action),
                    _ => None,
                });
                if let Some(action) = action {
                    self.queue(action);
                }
            }
            _ => {
                if let Some(panel) = &mut self.panels[page_index(page)] {
                    interaction::activate(&mut panel.model, panel.geometry, hit);
                    panel.changed();
                }
            }
        }
        self.sync(shared);
    }

    fn paint(&mut self, kind: WindowKind, dc: Handle) -> bool {
        match kind {
            WindowKind::Center | WindowKind::Settings => self.panels
                [usize::from(kind == WindowKind::Settings)]
            .as_mut()
            .is_none_or(|panel| panel.painter.paint(dc, panel.geometry, &panel.model)),
            WindowKind::Toast => self.toast.as_mut().is_none_or(|toast| {
                toast
                    .entry
                    .as_ref()
                    .is_none_or(|entry| toast.painter.toast(dc, toast.geometry, entry))
            }),
        }
    }

    fn click(&mut self, kind: WindowKind, down: bool, x: i32, y: i32, shared: &Rc<RefCell<Self>>) {
        if kind == WindowKind::Toast {
            let Some(toast) = &mut self.toast else {
                return;
            };
            let previous = toast.pressed.take();
            if !toast.visible {
                return;
            }
            let Some(hit) = toast.geometry.toast_hit(x, y) else {
                return;
            };
            if down {
                toast.pressed = Some(Press {
                    hit,
                    geometry: toast.geometry,
                    revision: toast.revision,
                    at: Instant::now(),
                });
            } else if previous.is_some_and(|p| {
                p.hit == hit
                    && p.geometry == toast.geometry
                    && p.revision == toast.revision
                    && p.at.elapsed() <= PRESS_LIMIT
            }) {
                let action = toast.entry.as_ref().and_then(|entry| entry.action);
                self.center.dismiss_toast();
                if hit == Hit::ToastOpen {
                    if let Some(action) = action {
                        self.queue(action);
                    } else {
                        let _ = self.open(Page::Center, shared);
                    }
                }
                self.sync(shared);
            }
            return;
        }
        let page = if kind == WindowKind::Center {
            Page::Center
        } else {
            Page::Settings
        };
        let Some(panel) = &mut self.panels[page_index(page)] else {
            return;
        };
        let previous = panel.pressed.take();
        if !panel.visible {
            return;
        }
        let Some(hit) = panel.geometry.hit(&panel.model, x, y) else {
            return;
        };
        if down {
            panel.model.set_focus(hit);
            panel.select_query = false;
            panel.surrogate = None;
            panel.pressed = Some(Press {
                hit,
                geometry: panel.geometry,
                revision: panel.revision,
                at: Instant::now(),
            });
            unsafe { InvalidateRect(panel.window.hwnd, null(), 0) };
        } else if previous.is_some_and(|p| {
            p.hit == hit
                && p.geometry == panel.geometry
                && p.revision == panel.revision
                && p.at.elapsed() <= PRESS_LIMIT
        }) {
            self.activate(page, hit, shared);
        }
    }

    fn key(
        &mut self,
        page: Page,
        key: u32,
        shift: bool,
        control: bool,
        shared: &Rc<RefCell<Self>>,
    ) -> bool {
        let Some(panel) = &mut self.panels[page_index(page)] else {
            return false;
        };
        if !panel.visible {
            return false;
        }
        if control && key == 0x41 && panel.model.focus() == Hit::Search {
            panel.select_query = true;
            return true;
        }
        let (handled, action) =
            interaction::key(&mut panel.model, panel.geometry, key, shift, control);
        if handled {
            panel.surrogate = None;
            panel.changed();
        }
        if let Some(action) = action {
            self.activate(page, action, shared);
        }
        handled
    }

    fn character(&mut self, page: Page, unit: u16) {
        let Some(panel) = &mut self.panels[page_index(page)] else {
            return;
        };
        if !panel.visible || panel.model.focus() != Hit::Search {
            panel.surrogate = None;
            return;
        }
        if interaction::character(
            panel.model.query_mut(),
            &mut panel.surrogate,
            &mut panel.select_query,
            unit,
        ) {
            if let Model::Center(view) = &mut panel.model {
                view.scroll = 0;
                view.detail_scroll = 0;
                view.notice = None;
            }
            panel.changed();
        }
    }

    fn wheel(&mut self, page: Page, x: i32, y: i32, amount: i32) {
        let Some(panel) = &mut self.panels[page_index(page)] else {
            return;
        };
        if !panel.visible {
            return;
        }
        interaction::wheel(&mut panel.model, panel.geometry, x, y, amount);
        panel.changed();
    }

    fn timer(&mut self, shared: &Rc<RefCell<Self>>) {
        if let Some(toast) = &mut self.toast {
            unsafe { KillTimer(toast.window.hwnd, TIMER) };
            toast.deadline = None;
        }
        self.sync(shared);
    }

    fn metric(&self, index: usize) -> isize {
        let prefs = self.center.preferences();
        let settings = self.panels[1].as_ref().and_then(|p| match &p.model {
            Model::Settings(v) => Some(v),
            _ => None,
        });
        let center = self.panels[0].as_ref().and_then(|p| match &p.model {
            Model::Center(v) => Some(v),
            _ => None,
        });
        match index {
            0 => self.center.entries().len() as isize,
            1 => self.center.unread() as isize,
            2 | 3 => self.panels[index - 2]
                .as_ref()
                .filter(|p| p.window.valid())
                .map_or(0, |p| p.window.hwnd as isize),
            4 => self
                .toast
                .as_ref()
                .filter(|p| p.window.valid())
                .map_or(0, |p| p.window.hwnd as isize),
            5 => self.toast.as_ref().is_some_and(|p| p.visible) as isize,
            6 | 7 => self.panels[index - 6].as_ref().is_some_and(|p| p.visible) as isize,
            8 => prefs.popup_mask as isize,
            9 => prefs.history_mask as isize,
            10 => prefs.corner as isize,
            11 => prefs.seconds as isize,
            12 => prefs.sound as isize,
            13 => prefs.quiet_during_playback as isize,
            14 => self.toast.as_ref().is_some_and(|p| p.deadline.is_some()) as isize,
            15 => self.actions.len() as isize,
            16 => self
                .toast
                .as_ref()
                .and_then(|t| t.entry.as_ref())
                .map_or(0, |e| e.id as isize),
            17 => self.sound_count as isize,
            18 => self.toast_count as isize,
            19 => self.storage_error.is_some() as isize,
            20 => center.and_then(|v| v.selected).map_or(0, |id| id as isize),
            21 => settings.map_or(-1, |v| v.draft.popup_mask as isize),
            22 => settings.map_or(-1, |v| v.draft.history_mask as isize),
            23 => settings.map_or(-1, |v| v.draft.corner as isize),
            24 => settings.map_or(-1, |v| v.draft.seconds as isize),
            25 => settings.map_or(-1, |v| v.draft.sound as isize),
            26 => settings.map_or(-1, |v| v.draft.quiet_during_playback as isize),
            27 => settings.is_some_and(SettingsView::dirty) as isize,
            28 => settings.map_or(0, |v| v.categories().len() as isize),
            29 => center.map_or(0, |v| v.filtered().len() as isize),
            30 => self.center.update_pending() as isize,
            31 => self.center.is_open() as isize,
            32 => self.save_count as isize,
            33 => settings.is_some_and(|v| v.error.is_some()) as isize,
            34 => settings.is_some_and(|v| v.can_save) as isize,
            35 => self
                .center
                .entries()
                .iter()
                .map(|e| e.count as isize)
                .max()
                .unwrap_or(0),
            36 => settings.map_or(0, |v| interaction::focus_code(v.focus)),
            37 => center.map_or(0, |v| interaction::focus_code(v.focus)),
            38 => center.map_or(0, |v| v.scroll as isize),
            39 => center.map_or(0, |v| v.detail_scroll as isize),
            40 => settings.map_or(0, |v| v.query.chars().count() as isize),
            41 => center.map_or(0, |v| v.query.chars().count() as isize),
            42 => self
                .toast
                .as_ref()
                .and_then(|t| t.entry.as_ref())
                .map_or(0, |e| e.count as isize),
            43 => self.stop_requested as isize,
            45 => center.is_some_and(|v| v.unread_only) as isize,
            46 => center
                .and_then(|v| v.clear.as_ref())
                .map_or(-1, |c| c.entries.len() as isize),
            47 => center
                .and_then(CenterView::selected)
                .map_or(-1, |e| e.revision as isize),
            48 => center
                .and_then(CenterView::selected)
                .map_or(-1, |e| isize::from(e.unread)),
            49 => center.map_or(0, CenterView::clearable_count) as isize,
            _ => -1,
        }
    }
}

#[cfg(test)]
mod tests;
