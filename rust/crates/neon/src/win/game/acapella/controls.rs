//! Mouse transport for the explicitly selected foreground game. This
//! thread-owned popup never activates either window and never emits keys.
use crate::{
    canvas::p09_controls::{self, Geometry, Hit, Painter},
    layer,
    win::{
        BeginPaint, Class, CreateWindowExW, DefWindowProcW, EndPaint, GetDpiForWindow,
        GetModuleHandleW, Handle, InvalidateRect, LoadCursorW, Paint, Rect, RegisterClassExW,
        SetWindowPos, ShowWindow, wide,
    },
};
use pianino_neon::acapella::{
    assist_live as assist,
    chord_hint::ChordHint,
    commands::{CommandState, CommandTicket, ControlPhase, REQUEST_MAX_AGE, UiCommand},
    input::{
        InputBackend,
        windows::{Selection, WindowInput},
    },
    launch::Stage,
    live::{Phase, Snapshot, UiHandle},
    manual_only_live as manual, midi_only_live as notes,
    profile::Mode,
};
use pianino_neon::keys::Mapping;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    mem::size_of,
    ptr::null,
    rc::{Rc, Weak},
    sync::{
        OnceLock,
        atomic::{AtomicIsize, Ordering},
    },
    time::{Duration, Instant},
};

const NAME: &str = "Pianino.Neon.P09.Controls";
const EX_STYLE: u32 = 0x08000000 | 0x80; // NOACTIVATE | TOOLWINDOW, deliberately clickable.
const CLICK_MAX_AGE: Duration = Duration::from_secs(2);

#[repr(C)]
struct MouseTracking {
    bytes: u32,
    flags: u32,
    window: Handle,
    hover_ms: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
    #[cfg_attr(target_pointer_width = "32", link_name = "GetWindowLongW")]
    fn GetWindowLongPtrW(hwnd: Handle, index: i32) -> isize;
    #[cfg_attr(target_pointer_width = "32", link_name = "SetWindowLongW")]
    fn SetWindowLongPtrW(hwnd: Handle, index: i32, value: isize) -> isize;
    fn GetMessageTime() -> i32;
    fn TrackMouseEvent(event: *mut MouseTracking) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetTickCount() -> u32;
}

thread_local! {
    // Weak entries cannot keep a completed Job alive. No Rust pointer is
    // accepted from a Windows message or stored in another process.
    static WINDOWS: RefCell<BTreeMap<Handle, Weak<RefCell<State>>>> = const { RefCell::new(BTreeMap::new()) };
}

struct Press {
    ticket: CommandTicket,
    command: UiCommand,
    geometry: Geometry,
    at: Instant,
}

impl Press {
    fn matches(&self, view: CommandState, command: UiCommand, geometry: Geometry) -> bool {
        self.ticket == view.ticket
            && self.command == command
            && self.geometry == geometry
            && self.at.elapsed() <= CLICK_MAX_AGE
    }
}

enum TransportUi {
    Vocal(UiHandle),
    Midi(notes::UiHandle),
    Manual(manual::UiHandle),
    Assist(assist::UiHandle),
}

impl TransportUi {
    fn state(&self) -> CommandState {
        match self {
            Self::Vocal(h) => h.state(),
            Self::Midi(h) => h.state(),
            Self::Manual(h) => h.state(),
            Self::Assist(h) => h.state(),
        }
    }

    fn request(&self, ticket: CommandTicket, command: UiCommand) -> Result<(), &'static str> {
        match self {
            Self::Vocal(h) => h.request(ticket, command),
            Self::Midi(h) => h.request(ticket, command),
            Self::Manual(h) => h.request(ticket, command),
            Self::Assist(h) => h.request(ticket, command),
        }
    }

    fn stopping(&self) -> bool {
        match self {
            Self::Vocal(h) => h.stopping(),
            Self::Midi(h) => h.stopping(),
            Self::Manual(h) => h.stopping(),
            Self::Assist(h) => h.stopping(),
        }
    }

    fn stop(&self) {
        match self {
            Self::Vocal(h) => h.stop(),
            Self::Midi(h) => h.stop(),
            Self::Manual(h) => h.stop(),
            Self::Assist(h) => h.stop(),
        }
    }

    fn fail(&self, reason: &'static str) {
        match self {
            Self::Vocal(h) => h.fail(reason),
            Self::Midi(h) => h.fail(reason),
            Self::Manual(h) => h.fail(reason),
            Self::Assist(h) => h.fail(reason),
        }
    }
}

struct State {
    cookie: isize,
    target: WindowInput,
    mapping: Mapping,
    mode: Mode,
    handle: Option<TransportUi>,
    attached_at: Option<u32>,
    controls: Option<CommandState>,
    geometry: Option<Geometry>,
    chord: Option<ChordHint>,
    status: &'static str,
    stopping: bool,
    pressed: Option<Press>,
    painted: Option<(CommandState, Geometry, u32)>,
    painter: Painter,
}

impl State {
    fn click(&mut self, down: bool, x: i32, y: i32, message_at: u32, now: u32) {
        let old = self.pressed.take();
        let Some(handle) = &self.handle else { return };
        if handle.stopping() {
            return;
        }
        let hit = self.geometry.and_then(|g| g.hit(x, y));
        if down && hit == Some(Hit::Stop) {
            // Stop may outlive a phase repaint, not the owner that created
            // this popup. A queued click from a previous HWND incarnation
            // cannot cancel a new performance.
            if self
                .attached_at
                .is_some_and(|attached| stop_is_current(now, message_at, attached))
            {
                handle.stop();
                self.stopping = true;
            }
            return;
        }
        if !self.target.target_current() {
            return;
        }
        let Some((painted, geometry, rendered_at)) = self.painted else {
            return;
        };
        if self.geometry != Some(geometry) || !message_is_fresh(now, message_at, rendered_at) {
            return;
        }
        let Some(view) = self.controls else { return };
        if painted != view || view != handle.state() {
            return;
        }
        let Some(command) = hit.and_then(|hit| p09_controls::command(hit, view.phase)) else {
            return;
        };
        if !view.enabled(command) {
            return;
        }
        if down {
            self.pressed = Some(Press {
                ticket: view.ticket,
                command,
                geometry,
                at: Instant::now(),
            });
        } else if let Some(press) = old
            && press.matches(view, command, geometry)
        {
            let _ = handle.request(press.ticket, press.command);
            self.controls = Some(handle.state());
        }
    }

    fn paint(&mut self, dc: Handle, displayed: bool) -> bool {
        match (self.geometry, self.controls) {
            (Some(geometry), Some(controls)) => {
                let ok = self.painter.paint(
                    dc,
                    geometry,
                    controls,
                    self.status,
                    self.stopping,
                    self.chord.as_ref(),
                );
                if ok
                    && displayed
                    && self
                        .painted
                        .is_none_or(|(old, size, _)| old != controls || size != geometry)
                {
                    // Only the pixels actually submitted to this window
                    // authorize the corresponding click. Queued mouse
                    // events from before a phase repaint are stale.
                    self.painted = Some((controls, geometry, unsafe { GetTickCount() }));
                }
                ok
            }
            _ => true,
        }
    }
}

fn stop_is_current(now: u32, message: u32, attached: u32) -> bool {
    let after_attach = message.wrapping_sub(attached);
    after_attach != 0 && after_attach < (1u32 << 31) && now.wrapping_sub(message) < (1u32 << 31)
}

fn message_is_fresh(now: u32, message: u32, rendered: u32) -> bool {
    let after_render = message.wrapping_sub(rendered);
    now.wrapping_sub(message) <= REQUEST_MAX_AGE.as_millis() as u32
        && after_render != 0
        && after_render < (1u32 << 31)
}

fn state(hwnd: Handle) -> Option<Rc<RefCell<State>>> {
    let value = WINDOWS.with(|windows| windows.try_borrow().ok()?.get(&hwnd)?.upgrade())?;
    let cookie = value.try_borrow().ok()?.cookie;
    // SAFETY: compare our private class cookie before operating on a
    // possibly destroyed/recycled HWND. No raw Rust pointer is decoded.
    (unsafe { GetWindowLongPtrW(hwnd, 0) } == cookie).then_some(value)
}

struct PaintSession {
    hwnd: Handle,
    paint: Paint,
}

impl PaintSession {
    fn begin(hwnd: Handle) -> Self {
        let mut session = Self {
            hwnd,
            paint: Paint {
                dc: 0,
                erase: 0,
                rect: Rect::default(),
                restore: 0,
                update: 0,
                reserved: [0; 32],
            },
        };
        // SAFETY: PAINTSTRUCT belongs to this thread and remains owned
        // until its matching EndPaint, including an unwind in the painter.
        unsafe { BeginPaint(hwnd, &mut session.paint) };
        session
    }
}

impl Drop for PaintSession {
    fn drop(&mut self) {
        // SAFETY: exactly one EndPaint for this session's BeginPaint.
        unsafe { EndPaint(self.hwnd, &self.paint) };
    }
}

extern "system" fn dispatch(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    // Do not allow a panic to cross the foreign callback boundary.
    std::panic::catch_unwind(|| dispatch_inner(hwnd, msg, wp, lp)).unwrap_or_else(|_| {
        if let Some(state) = state(hwnd)
            && let Ok(state) = state.try_borrow()
            && let Some(handle) = &state.handle
        {
            handle.stop();
        }
        0
    })
}

fn dispatch_inner(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        0x21 => 3, // WM_MOUSEACTIVATE: MA_NOACTIVATE, preserve the mouse message.
        0x84 => 1, // WM_NCHITTEST: HTCLIENT, never a draggable caption.
        0x14 => 1, // Full double-buffered paint.
        0x0f | 0x317 | 0x318 => {
            let displayed = msg == 0x0f;
            let paint = displayed.then(|| PaintSession::begin(hwnd));
            let dc = paint.as_ref().map_or(wp, |session| session.paint.dc);
            if let Some(state) = state(hwnd)
                && let Ok(mut state) = state.try_borrow_mut()
                && (dc == 0 || !state.paint(dc, displayed))
                && displayed
                && let Some(handle) = &state.handle
            {
                // Disabled hotkeys require a working mouse surface. A
                // failed caller-supplied print DC does not disable it.
                handle.fail("Не удалось нарисовать панель управления P09.");
            }
            0
        }
        0x201 | 0x202 => {
            if let Some(state) = state(hwnd)
                && let Ok(mut state) = state.try_borrow_mut()
            {
                // SAFETY: timestamps are scalar observations of this
                // thread's last queued message; subtraction is wrap-safe.
                let (message_at, now) = unsafe { (GetMessageTime() as u32, GetTickCount()) };
                state.click(
                    msg == 0x201,
                    (lp as u16 as i16) as i32,
                    ((lp >> 16) as u16 as i16) as i32,
                    message_at,
                    now,
                );
                if state.pressed.is_some() {
                    let mut tracking = MouseTracking {
                        bytes: size_of::<MouseTracking>() as u32,
                        flags: 2, // TME_LEAVE; observe only our popup, no capture.
                        window: hwnd,
                        hover_ms: 0,
                    };
                    if unsafe { TrackMouseEvent(&mut tracking) } == 0 {
                        state.pressed = None;
                    }
                }
            }
            // SAFETY: invalidation does not synchronously paint or activate.
            unsafe { InvalidateRect(hwnd, null(), 0) };
            0
        }
        0x1f | 0x215 | 0x2a3 => {
            // CANCELMODE / CAPTURECHANGED / MOUSELEAVE.
            if let Some(state) = state(hwnd)
                && let Ok(mut state) = state.try_borrow_mut()
            {
                state.pressed = None;
            }
            0
        }
        0x10 => {
            if let Some(state) = state(hwnd)
                && let Ok(state) = state.try_borrow()
                && let Some(handle) = &state.handle
            {
                handle.stop();
            }
            0
        }
        // SAFETY: preserve unrelated native messages. Never call
        // SetForegroundWindow, SetFocus or SetCapture from this popup.
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

struct Popup {
    hwnd: Handle,
    cookie: isize,
}

impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: only destroy this thread's cookie-matched window. An
        // externally destroyed or recycled HWND is never a replacement.
        if unsafe { GetWindowLongPtrW(self.hwnd, 0) } == self.cookie {
            unsafe {
                SetWindowLongPtrW(self.hwnd, 0, 0);
                DestroyWindow(self.hwnd);
            }
        }
    }
}

fn create_popup() -> Result<Popup, String> {
    static REGISTERED: OnceLock<bool> = OnceLock::new();
    static NEXT_COOKIE: AtomicIsize = AtomicIsize::new(1);
    let cookie = NEXT_COOKIE
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
        .map_err(|_| "Исчерпан счётчик окон управления.")?;
    let name = wide(NAME);
    // SAFETY: class, strings and module stay live through registration
    // and creation. No target or transport is needed to own this window.
    unsafe {
        let module = GetModuleHandleW(null());
        let registered = REGISTERED.get_or_init(|| {
            RegisterClassExW(&Class {
                size: size_of::<Class>() as u32,
                style: 0,
                proc: dispatch,
                cls: 0,
                extra: size_of::<isize>() as i32,
                module,
                icon: 0,
                cursor: LoadCursorW(0, 32512),
                background: 0,
                menu: null(),
                name: name.as_ptr(),
                small: 0,
            }) != 0
        });
        if !registered {
            return Err("Не удалось зарегистрировать панель управления P09.".into());
        }
        // Unowned TOOLWINDOW: minimizing the editor does not hide the
        // controls. The local owner also closes an unattached popup on unwind.
        let hwnd = CreateWindowExW(
            EX_STYLE,
            name.as_ptr(),
            wide("Pianino · Выступление").as_ptr(),
            0x80000000,
            0,
            0,
            376,
            66,
            0,
            0,
            module,
            0,
        );
        if hwnd == 0 {
            return Err("Не удалось открыть панель управления P09.".into());
        }
        SetWindowLongPtrW(hwnd, 0, cookie);
        if GetWindowLongPtrW(hwnd, 0) != cookie {
            DestroyWindow(hwnd);
            return Err("Не удалось связать панель управления P09.".into());
        }
        Ok(Popup { hwnd, cookie })
    }
}

pub(in crate::win::game) struct Strip {
    popup: Popup,
    state: Rc<RefCell<State>>,
    placement: Option<[i32; 4]>,
    visible: bool,
}

impl Strip {
    /// Construct hidden before starting a worker. A missing control
    /// surface cannot leave an all-disabled profile armed without Start.
    pub(in crate::win::game) fn new(
        target: &Selection,
        mapping: Mapping,
        mode: Mode,
    ) -> Result<Self, String> {
        let target = WindowInput::selected(target)?;
        let popup = create_popup()?;
        let state = Rc::new(RefCell::new(State {
            cookie: popup.cookie,
            target,
            mapping,
            mode,
            handle: None,
            attached_at: None,
            controls: None,
            geometry: None,
            chord: None,
            status: "Pianino · подготовка",
            stopping: false,
            pressed: None,
            painted: None,
            painter: Painter::default(),
        }));
        WINDOWS.with(|windows| {
            windows
                .borrow_mut()
                .insert(popup.hwnd, Rc::downgrade(&state))
        });
        Ok(Self {
            popup,
            state,
            placement: None,
            visible: false,
        })
    }

    pub(super) fn attach(&mut self, handle: UiHandle) {
        let mut state = self.state.borrow_mut();
        state.attached_at = Some(unsafe { GetTickCount() });
        state.handle = Some(TransportUi::Vocal(handle));
    }

    pub(super) fn attach_midi(&mut self, handle: notes::UiHandle) {
        let mut state = self.state.borrow_mut();
        state.attached_at = Some(unsafe { GetTickCount() });
        state.handle = Some(TransportUi::Midi(handle));
    }

    pub(super) fn attach_manual(&mut self, handle: manual::UiHandle) {
        let mut state = self.state.borrow_mut();
        state.attached_at = Some(unsafe { GetTickCount() });
        state.handle = Some(TransportUi::Manual(handle));
    }

    pub(in crate::win::game) fn attach_assist(&mut self, handle: assist::UiHandle) {
        let mut state = self.state.borrow_mut();
        state.attached_at = Some(unsafe { GetTickCount() });
        state.handle = Some(TransportUi::Assist(handle));
    }

    pub(in crate::win::game) fn sync_assist(
        &mut self,
        snapshot: &assist::Snapshot,
    ) -> Result<(), &'static str> {
        let (controls, stopping) = {
            let state = self.state.borrow();
            (
                state.handle.as_ref().map(TransportUi::state),
                state.handle.as_ref().is_some_and(TransportUi::stopping),
            )
        };
        let status = if stopping {
            "Assist · освобождаем клавиши"
        } else {
            match snapshot.phase {
                assist::Phase::AwaitingStart => "Assist · сядьте и нажмите Старт",
                assist::Phase::Playing => "Assist · играйте свою партию",
                assist::Phase::Paused => "Assist · пауза, партия сохранена",
                assist::Phase::Cleaning => "Assist · освобождаем клавиши",
                assist::Phase::Closed => "Assist · завершено",
                assist::Phase::Preparing => "Assist · подготовка",
            }
        };
        let chord = ChordHint::from_assist(
            self.state.borrow().mapping,
            controls.map_or(ControlPhase::Unavailable, |c| c.phase),
            snapshot.cue,
            snapshot.frame,
        )?;
        self.sync_surface(
            snapshot.phase == assist::Phase::Closed,
            controls,
            stopping,
            chord,
            status,
        )
    }

    pub(super) fn sync(&mut self, snapshot: &Snapshot) -> Result<(), &'static str> {
        let hwnd = self.popup.hwnd;
        if state(hwnd).is_none() {
            return Err("Панель управления P09 недоступна.");
        }
        let (controls, stopping, chord) = {
            let state = self.state.borrow();
            let controls = state.handle.as_ref().map(TransportUi::state);
            let stopping = state.handle.as_ref().is_some_and(TransportUi::stopping);
            let phase = match (snapshot.phase, snapshot.seeking, controls.map(|c| c.phase)) {
                (_, true, _) | (_, _, Some(ControlPhase::Seeking)) => ControlPhase::Seeking,
                (Phase::Running(stage), _, _) => ControlPhase::from_stage(stage),
                _ => ControlPhase::Unavailable,
            };
            let chord = match state.mode {
                Mode::Chords => ChordHint::from_guide(
                    state.mapping,
                    phase,
                    snapshot.chord,
                    snapshot.chord_keys,
                    snapshot.waiting,
                )?,
                Mode::Continuous => {
                    ChordHint::from_continuous(state.mapping, phase, snapshot.continuous_cue)?
                }
                Mode::Automatic => None,
            };
            (controls, stopping, chord)
        };
        let status = if stopping {
            "Pianino · освобождаем клавиши и звук"
        } else if controls.is_some_and(|c| c.phase == ControlPhase::Seeking) {
            "Pianino · перемотка на паузе"
        } else {
            match snapshot.phase {
                Phase::AwaitingStart => "Pianino · готово к выступлению",
                Phase::Running(Stage::ManualReady) => "Сядьте за пианино, затем подтвердите",
                Phase::Running(Stage::Playing) => "Pianino · выступление",
                Phase::Running(Stage::Paused) => "Pianino · пауза, голос удерживается",
                Phase::Running(_) => "Pianino · голос и подготовка посадки",
                _ => "Pianino · подготовка",
            }
        };
        self.sync_surface(
            snapshot.phase == Phase::Closed,
            controls,
            stopping,
            chord,
            status,
        )
    }

    pub(super) fn sync_midi(&mut self, snapshot: &notes::Snapshot) -> Result<(), &'static str> {
        let (controls, stopping) = {
            let state = self.state.borrow();
            (
                state.handle.as_ref().map(TransportUi::state),
                state.handle.as_ref().is_some_and(TransportUi::stopping),
            )
        };
        let status = if stopping {
            "MIDI · освобождаем клавиши"
        } else {
            match snapshot.phase {
                notes::Phase::AwaitingStart => "MIDI · сядьте за пианино и нажмите Старт",
                notes::Phase::Playing => "MIDI · без микрофона",
                notes::Phase::Paused => "MIDI · пауза и перемотка",
                notes::Phase::Seeking => "MIDI · перемотка",
                _ => "MIDI · подготовка",
            }
        };
        self.sync_surface(
            snapshot.phase == notes::Phase::Closed,
            controls,
            stopping,
            None,
            status,
        )
    }

    pub(super) fn sync_manual(&mut self, snapshot: &manual::Snapshot) -> Result<(), &'static str> {
        let (controls, stopping, chord) = {
            let state = self.state.borrow();
            let controls = state.handle.as_ref().map(TransportUi::state);
            let stopping = state.handle.as_ref().is_some_and(TransportUi::stopping);
            let phase = controls.map_or(ControlPhase::Unavailable, |c| c.phase);
            let chord = ChordHint::from_guide(
                state.mapping,
                phase,
                snapshot.progress.map(|p| p.chord),
                snapshot.progress.and_then(|p| p.chord_keys),
                true,
            )?;
            (controls, stopping, chord)
        };
        let status = if stopping {
            "Ручная игра · завершаем наблюдение"
        } else {
            match snapshot.phase {
                manual::Phase::AwaitingStart => "Вручную · сядьте и нажмите Старт",
                manual::Phase::Playing => "Вручную · играйте аккорд сами",
                manual::Phase::Paused => "Вручную · пауза, прогресс сохранён",
                manual::Phase::Seeking => "Вручную · выбор аккорда",
                _ => "Ручная игра · подготовка",
            }
        };
        self.sync_surface(
            snapshot.phase == manual::Phase::Closed,
            controls,
            stopping,
            chord,
            status,
        )
    }

    fn sync_surface(
        &mut self,
        closed: bool,
        controls: Option<CommandState>,
        stopping: bool,
        chord: Option<ChordHint>,
        status: &'static str,
    ) -> Result<(), &'static str> {
        let hwnd = self.popup.hwnd;
        if state(hwnd).is_none() {
            return Err("Панель управления недоступна.");
        }
        let placement = {
            let state = self.state.borrow();
            if closed || !state.target.target_current() {
                None
            } else {
                let [x, y, w, h] = layer::viewport(state.target.window_id() as Handle)
                    .ok_or("Область игрового окна недоступна для панели управления P09.")?;
                let margin = 12;
                // SAFETY: only the exact retained target's DPI is read.
                let dpi = unsafe { GetDpiForWindow(state.target.window_id() as Handle) };
                let geometry = if matches!(state.handle, Some(TransportUi::Assist(_))) {
                    Geometry::without_seeking
                } else {
                    Geometry::new
                };
                let g = geometry(
                    dpi,
                    [w - 2 * margin, h - 2 * margin],
                    controls.map_or(ControlPhase::Unavailable, |c| c.phase),
                    chord.as_ref(),
                )
                .ok_or(if chord.is_some() {
                    "Увеличьте игровое окно: должны помещаться все клавиши аккорда и кнопка «Стоп»."
                } else {
                    "Увеличьте игровое окно для панели управления P09: минимум 400 × 90 пикселей."
                })?;
                Some(([x + w - g.width - margin, y + margin, g.width, g.height], g))
            }
        };
        let Some((place, geometry)) = placement else {
            {
                let mut state = self.state.borrow_mut();
                state.pressed = None;
                state.painted = None;
            }
            if self.visible {
                // SAFETY: hide only our cookie-validated window.
                unsafe { ShowWindow(hwnd, 0) };
                self.visible = false;
            }
            return Ok(());
        };
        let changed = {
            let mut state = self.state.borrow_mut();
            let changed = state.controls != controls
                || state.geometry != Some(geometry)
                || state.chord != chord
                || state.status != status
                || state.stopping != stopping;
            if state.controls.map(|c| c.ticket) != controls.map(|c| c.ticket)
                || state.geometry != Some(geometry)
                || stopping
            {
                state.pressed = None;
            }
            state.controls = controls;
            state.geometry = Some(geometry);
            state.chord = chord;
            state.status = status;
            state.stopping = stopping;
            changed
        };
        let repaint = changed || !self.visible;
        if self.placement != Some(place) || !self.visible {
            // SAFETY: HWND_TOPMOST applies only while the selected target
            // is foreground; SWP_NOACTIVATE never grants focus to this UI.
            let ok = unsafe {
                SetWindowPos(
                    hwnd,
                    usize::MAX,
                    place[0],
                    place[1],
                    place[2],
                    place[3],
                    0x10 | 0x40,
                )
            };
            if ok == 0 {
                return Err("Не удалось показать панель управления P09.");
            }
            self.placement = Some(place);
            self.visible = true;
        }
        if repaint {
            unsafe { InvalidateRect(hwnd, null(), 0) };
        }
        Ok(())
    }
}

impl Drop for Strip {
    fn drop(&mut self) {
        let hwnd = self.popup.hwnd;
        WINDOWS.with(|windows| {
            let mut windows = windows.borrow_mut();
            if windows
                .get(&hwnd)
                .is_some_and(|entry| entry.ptr_eq(&Rc::downgrade(&self.state)))
            {
                windows.remove(&hwnd);
            }
        });
        // Popup drops next, after removing our weak entry and before the
        // State fields disappear. Destruction cannot rediscover this Job.
    }
}

#[cfg(test)]
mod chord_tests;

#[cfg(test)]
#[path = "manual_target_tests.rs"]
mod manual_target_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::{IsWindowVisible, SendMessageW};
    use pianino_neon::acapella::commands::CommandGate;
    use std::{cell::Cell, panic::AssertUnwindSafe};

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> Handle;
        fn GetActiveWindow() -> Handle;
        fn SetActiveWindow(hwnd: Handle) -> Handle;
        fn GetFocus() -> Handle;
        fn SetFocus(hwnd: Handle) -> Handle;
        fn GetCapture() -> Handle;
        fn IsWindow(hwnd: Handle) -> i32;
    }

    struct OwnWindow(Handle);

    impl Drop for OwnWindow {
        fn drop(&mut self) {
            // SAFETY: fixture windows are created and destroyed on this
            // test's thread; no target or other process is involved.
            unsafe { DestroyWindow(self.0) };
        }
    }

    fn activation() -> [Handle; 4] {
        // SAFETY: scalar observations only; no activation is requested.
        unsafe {
            [
                GetForegroundWindow(),
                GetActiveWindow(),
                GetFocus(),
                GetCapture(),
            ]
        }
    }

    #[test]
    fn native_popup_keeps_own_window_activation_and_remains_mouse_reachable() {
        let _activation_guard = crate::win::NATIVE_HWND_TEST_GUARD
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // Establish a known active/focused host on this thread. This
        // fixture never selects, activates or sends input to a game.
        let host = OwnWindow(unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("P09 controls fixture").as_ptr(),
                0x00cf0000,
                48,
                48,
                600,
                160,
                0,
                0,
                GetModuleHandleW(null()),
                0,
            )
        });
        assert_ne!(host.0, 0);
        // SAFETY: only our own host HWND receives activation/focus.
        unsafe {
            ShowWindow(host.0, 4); // SW_SHOWNOACTIVATE.
            SetActiveWindow(host.0);
            SetFocus(host.0);
        }
        let before = activation();
        assert_eq!(before[1], host.0);
        assert_eq!(before[2], host.0);

        let popup = create_popup().unwrap();
        let hwnd = popup.hwnd;
        // SAFETY: all queries and messages target this thread's real
        // production popup. SendMessage does not synthesize device input.
        unsafe {
            assert_eq!(IsWindowVisible(hwnd), 0);
            let style = GetWindowLongPtrW(hwnd, -20) as u32;
            assert_eq!(style & EX_STYLE, EX_STYLE);
            assert_eq!(style & 0x20, 0, "popup must not be click-through");
            assert_eq!(GetWindowLongPtrW(hwnd, 0), popup.cookie);
            assert_eq!(SendMessageW(hwnd, 0x21, host.0, (0x201 << 16) | 1), 3);
            assert_eq!(SendMessageW(hwnd, 0x84, 0, 0), 1);
        }
        assert_eq!(activation(), before);
        for [x, y] in [[72, 72], [96, 96]] {
            // SAFETY: show/move only the owned popup, always NOACTIVATE.
            assert_ne!(
                unsafe { SetWindowPos(hwnd, usize::MAX, x, y, 376, 66, 0x10 | 0x40) },
                0
            );
            // SAFETY: paint and mouse notifications are sent only to our
            // owned surface, with no attached Job or command authority.
            unsafe {
                assert_ne!(IsWindowVisible(hwnd), 0);
                InvalidateRect(hwnd, null(), 0);
                SendMessageW(hwnd, 0x0f, 0, 0);
                SendMessageW(hwnd, 0x201, 1, (40 << 16) | 100);
                SendMessageW(hwnd, 0x202, 0, (40 << 16) | 100);
            }
            assert_eq!(activation(), before);
        }
        // SAFETY: hide only our inactive popup; the host stays alive.
        unsafe {
            ShowWindow(hwnd, 0);
            assert_eq!(IsWindowVisible(hwnd), 0);
        }
        assert_eq!(activation(), before);
        drop(popup);
        // SAFETY: stale HWND is used only as an IsWindow lookup token.
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        assert_eq!(activation(), before);
    }

    #[test]
    fn native_popup_cleans_unattached_owner_on_unwind_and_respects_cookie() {
        let created = Cell::new(0);
        let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
            let popup = create_popup().unwrap();
            created.set(popup.hwnd);
            let _paint = PaintSession::begin(popup.hwnd);
            panic!("fixture unwind before attaching a Job");
        }));
        assert!(result.is_err());
        assert_ne!(created.get(), 0);
        // SAFETY: querying a destroyed local HWND cannot access a target.
        assert_eq!(unsafe { IsWindow(created.get()) }, 0);

        let popup = create_popup().unwrap();
        let changed = OwnWindow(popup.hwnd);
        // SAFETY: simulate loss of our cookie only on this fixture window.
        unsafe { SetWindowLongPtrW(changed.0, 0, 0) };
        drop(popup);
        // An owner must not destroy a handle whose identity changed. The
        // fixture's independent guard still disposes of its actual window.
        assert_ne!(unsafe { IsWindow(changed.0) }, 0);
    }

    #[test]
    fn native_painter_renders_neon_action_and_pending_state_at_multiple_dpi() {
        use crate::{
            canvas::{BG, CYAN, SURFACE},
            layer::Dib,
        };

        let mut painter = Painter::default();
        for dpi in [96, 120, 144, 192] {
            let geometry =
                Geometry::new(dpi, [1600, 600], ControlPhase::AwaitingStart, None).unwrap();
            let mut pixels = Dib::new([geometry.width, geometry.height]).unwrap();
            let gate = CommandGate::new().unwrap();
            let view = gate.publish_phase(ControlPhase::AwaitingStart);
            let rgb = |dib: &mut Dib, x: i32, y: i32| {
                let p = |n: i32| (n as f32 * dpi as f32 / 96.0).round() as usize;
                dib.pixels_mut()[p(y) * geometry.width as usize + p(x)] & 0x00ff_ffff
            };
            assert!(painter.paint(pixels.context(), geometry, view, "Pianino", false, None));
            assert_eq!(rgb(&mut pixels, 8, 60), BG);
            assert_eq!(rgb(&mut pixels, 100, 30), CYAN);
            assert_eq!(rgb(&mut pixels, 300, 30), SURFACE);
            gate.request(view.ticket, UiCommand::Start).unwrap();
            assert!(painter.paint(
                pixels.context(),
                geometry,
                gate.state(),
                "Pianino",
                false,
                None
            ));
            assert_eq!(rgb(&mut pixels, 100, 30), SURFACE);
            assert_eq!(rgb(&mut pixels, 300, 30), SURFACE);
        }
    }

    #[test]
    fn stop_survives_phase_delay_but_not_an_older_popup_owner() {
        assert!(stop_is_current(9000, 2000, 1000));
        assert!(!stop_is_current(9000, 999, 1000));
        assert!(!stop_is_current(9000, 1000, 1000));
        assert!(!stop_is_current(9000, 9001, 1000));
        assert!(stop_is_current(20, 5, u32::MAX - 5));
        assert!(!stop_is_current(20, u32::MAX - 5, 5));
    }

    #[test]
    fn queued_clicks_require_current_painted_phase_and_bounded_age_across_wrap() {
        assert!(message_is_fresh(1600, 1500, 1499));
        assert!(message_is_fresh(2000, 1500, 1499));
        assert!(!message_is_fresh(2001, 1500, 1499));
        assert!(!message_is_fresh(1600, 1500, 1500));
        assert!(!message_is_fresh(1600, 1500, 1501));
        assert!(message_is_fresh(20, 10, u32::MAX - 10));
        assert!(!message_is_fresh(20, u32::MAX - 10, 10));
        assert!(!message_is_fresh(100, 101, 90));
    }
}
