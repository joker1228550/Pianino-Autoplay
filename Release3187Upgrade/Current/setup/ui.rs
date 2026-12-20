//! Standard native controls: keyboard navigation and native accessibility are
//! provided by Windows. All verification, unpacking and child waits run away
//! from the UI thread; no callback from a worker may mutate controls.
use super::{archive, model, store};
mod layout;
#[cfg(test)]
mod tests;
mod theme;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    ffi::c_void,
    io,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
};

type Handle = usize;
const SOURCE: usize = 101;
const ROOT: usize = 102;
const PROFILE: usize = 103;
const BROWSE: usize = 201;
const PLAN: usize = 202;
const APPLY: usize = 203;
const LAUNCH: usize = 204;
const ROLLBACK: usize = 205;
const REFRESH: usize = 206;
const RECOVER: usize = 207;
const CLOSE: usize = 208;
const CANCEL: usize = 209;
const BODY: usize = 302;
const BUTTONS: [usize; 9] = [
    BROWSE, PLAN, APPLY, LAUNCH, ROLLBACK, REFRESH, RECOVER, CLOSE, CANCEL,
];
const CLASS: &str = "PianinoNativeSetup1";
const TITLE: &str = "Pianino Studio — установка и запуск";

#[repr(C)]
struct Class {
    style: u32,
    procedure: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    brush: Handle,
    menu: *const u16,
    name: *const u16,
}
#[repr(C)]
#[derive(Default)]
struct Point {
    x: i32,
    y: i32,
}
#[repr(C)]
#[derive(Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
#[repr(C)]
#[derive(Default)]
struct Message {
    window: Handle,
    message: u32,
    wp: usize,
    lp: isize,
    time: u32,
    point: Point,
    private: u32,
}
#[repr(C)]
struct Minimum {
    reserved: Point,
    maximum_size: Point,
    maximum_position: Point,
    minimum: Point,
    maximum: Point,
}
#[repr(C)]
struct OpenFile {
    size: u32,
    owner: Handle,
    instance: Handle,
    filter: *const u16,
    custom: *mut u16,
    max_custom: u32,
    selected: u32,
    file: *mut u16,
    max_file: u32,
    file_title: *mut u16,
    max_title: u32,
    folder: *const u16,
    title: *const u16,
    flags: u32,
    offset: u16,
    extension: u16,
    default_ext: *const u16,
    data: isize,
    hook: usize,
    template: *const u16,
    reserved: usize,
    reserved32: u32,
    flags_ex: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const Class) -> u16;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        data: *mut c_void,
    ) -> Handle;
    fn DefWindowProcW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> isize;
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn ShowWindow(hwnd: Handle, command: i32) -> i32;
    fn SetForegroundWindow(hwnd: Handle) -> i32;
    fn IsWindowVisible(hwnd: Handle) -> i32;
    fn IsIconic(hwnd: Handle) -> i32;
    fn GetWindowThreadProcessId(hwnd: Handle, pid: *mut u32) -> u32;
    fn SetWindowTextW(hwnd: Handle, text: *const u16) -> i32;
    fn GetWindowTextLengthW(hwnd: Handle) -> i32;
    fn GetWindowTextW(hwnd: Handle, text: *mut u16, limit: i32) -> i32;
    fn SendMessageW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> isize;
    fn SetWindowLongPtrW(hwnd: Handle, index: i32, value: isize) -> isize;
    fn GetWindowLongPtrW(hwnd: Handle, index: i32) -> isize;
    fn GetPropW(hwnd: Handle, name: *const u16) -> Handle;
    fn SetPropW(hwnd: Handle, name: *const u16, value: Handle) -> i32;
    fn RemovePropW(hwnd: Handle, name: *const u16) -> Handle;
    fn SetTimer(hwnd: Handle, id: usize, ms: u32, callback: usize) -> usize;
    fn KillTimer(hwnd: Handle, id: usize) -> i32;
    fn GetMessageW(message: *mut Message, hwnd: Handle, low: u32, high: u32) -> i32;
    fn IsDialogMessageW(hwnd: Handle, message: *mut Message) -> i32;
    fn TranslateMessage(message: *const Message) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn PostQuitMessage(code: i32);
    fn GetClientRect(hwnd: Handle, rect: *mut Rect) -> i32;
    fn MoveWindow(hwnd: Handle, x: i32, y: i32, w: i32, h: i32, repaint: i32) -> i32;
    fn EnableWindow(hwnd: Handle, enable: i32) -> i32;
    fn SetFocus(hwnd: Handle) -> Handle;
    fn GetFocus() -> Handle;
    fn IsWindowEnabled(hwnd: Handle) -> i32;
    fn AdjustWindowRectExForDpi(rect: *mut Rect, style: u32, menu: i32, ex: u32, dpi: u32) -> i32;
    fn LoadCursorW(instance: Handle, name: *const u16) -> Handle;
    fn MessageBoxW(hwnd: Handle, text: *const u16, title: *const u16, kind: u32) -> i32;
    fn GetDpiForWindow(hwnd: Handle) -> u32;
    fn GetDpiForSystem() -> u32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn SetProcessDpiAwarenessContext(value: isize) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetStockObject(index: i32) -> Handle;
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
        output: u32,
        clip: u32,
        quality: u32,
        pitch: u32,
        face: *const u16,
    ) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
}
#[link(name = "comdlg32")]
unsafe extern "system" {
    fn GetOpenFileNameW(file: *mut OpenFile) -> i32;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

struct Window {
    hwnd: Handle,
    controls: BTreeMap<usize, Handle>,
    tx: Sender<store::Event>,
    rx: Receiver<store::Event>,
    cancel: Arc<AtomicBool>,
    busy: bool,
    closing: bool,
    plan: Option<store::Plan>,
    owner_launch: Option<crate::owner::Config>,
    partial: Option<super::download::Partial>,
    snapshot: Option<model::Snapshot>,
    automatic: bool,
    fonts: [Handle; 2],
    automatic_profile: bool,
    download_pid: u32,
    default_button: Cell<usize>,
}

impl Drop for Window {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        for font in self.fonts {
            if font != 0 {
                unsafe {
                    DeleteObject(font);
                }
            }
        }
    }
}

impl Window {
    fn fonts(&mut self) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as i32;
        let face = wide("Segoe UI");
        let fonts = [(15, 400), (22, 600)].map(|(height, weight)| unsafe {
            CreateFontW(
                -height * dpi / 96,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                face.as_ptr(),
            )
        });
        if fonts.contains(&0) {
            for font in fonts {
                if font != 0 {
                    unsafe {
                        DeleteObject(font);
                    }
                }
            }
            return;
        }
        for (&id, &control) in &self.controls {
            unsafe {
                SendMessageW(control, 0x30, fonts[usize::from(id == 300)], 1);
            }
        }
        for font in std::mem::replace(&mut self.fonts, fonts) {
            if font != 0 {
                unsafe {
                    DeleteObject(font);
                }
            }
        }
    }
    fn control(&self, id: usize) -> Handle {
        self.controls[&id]
    }
    fn set(&self, id: usize, text: &str) {
        unsafe {
            SetWindowTextW(self.control(id), wide(text).as_ptr());
        }
    }
    fn get(&self, id: usize) -> String {
        let handle = self.control(id);
        let size = unsafe { GetWindowTextLengthW(handle) }.clamp(0, 32767) as usize;
        let mut data = vec![0; size + 1];
        let count =
            unsafe { GetWindowTextW(handle, data.as_mut_ptr(), data.len() as i32) }.max(0) as usize;
        String::from_utf16_lossy(&data[..count.min(size)])
    }
    fn enable(&self, id: usize, yes: bool) {
        unsafe {
            EnableWindow(self.control(id), i32::from(yes));
        }
    }
    fn body(&self, text: &str) {
        self.set(BODY, text);
    }

    fn buttons(&self) {
        self.set(
            PLAN,
            if self.partial.is_some() {
                "Продолжить"
            } else {
                "Проверить план"
            },
        );
        let configured = !crate::native::ANCHOR.is_empty();
        for id in [SOURCE, ROOT, BROWSE, PLAN, REFRESH, CLOSE] {
            self.enable(id, !self.busy);
        }
        self.enable(
            PROFILE,
            !self.busy && self.snapshot.as_ref().is_none_or(|s| s.identity.is_none()),
        );
        let fresh_plan = self
            .plan
            .as_ref()
            .is_some_and(|plan| self.snapshot.as_ref() == Some(&plan.before));
        self.enable(APPLY, !self.busy && configured && fresh_plan);
        let selected = self.snapshot.as_ref().and_then(|s| s.selection.as_ref());
        self.enable(
            LAUNCH,
            !self.busy && configured && selected.is_some_and(|s| s.pending.is_none()),
        );
        self.enable(
            ROLLBACK,
            !self.busy
                && configured
                && selected.is_some_and(|s| s.pending.is_none() && s.previous.is_some()),
        );
        self.enable(
            RECOVER,
            !self.busy && configured && self.snapshot.as_ref().is_some_and(|s| s.committed),
        );
        self.enable(CANCEL, self.busy);
        let primary = if self.busy {
            CANCEL
        } else if fresh_plan && configured {
            APPLY
        } else if selected.is_some_and(|s| s.pending.is_none()) && configured {
            LAUNCH
        } else {
            PLAN
        };
        self.set_default(primary);
        let focus = unsafe { GetFocus() };
        if self.controls.values().any(|&h| h == focus) && unsafe { IsWindowEnabled(focus) } == 0 {
            unsafe {
                SetFocus(self.control(primary));
            }
        }
        theme::invalidate(self.hwnd);
    }

    fn set_default(&self, id: usize) {
        if !BUTTONS.contains(&id) || unsafe { IsWindowEnabled(self.control(id)) } == 0 {
            return;
        }
        self.default_button.set(id);
        // DM_GETDEFID can re-enter through native control/provider callbacks.
        // The HWND property avoids borrowing Window during those callbacks.
        unsafe {
            SetPropW(self.hwnd, wide("Pianino.Setup.Default").as_ptr(), id);
        }
        for button in BUTTONS {
            // Keep native BS_PUSHBUTTON/BS_DEFPUSHBUTTON, including DLGC_* and
            // the Windows Invoke provider. No owner-draw style is introduced.
            unsafe {
                SendMessageW(self.control(button), 0xf4, usize::from(button == id), 1);
            }
        }
    }

    fn start(&mut self) {
        self.cancel = Arc::new(AtomicBool::new(false));
        self.busy = true;
        self.buttons();
    }

    fn confirm(&self, title: &str, text: &str) -> bool {
        theme::confirm(self.hwnd, title, text)
    }

    fn close(&mut self) {
        if self.busy {
            if self.confirm("Остановить действие", "Остановить действие этого мастера и закрыть окно после завершения? Неполный пакет не будет использован. Журнал подтверждённой установки сохранится для явного продолжения.") {
                self.closing = true;
                self.cancel.store(true, Ordering::Release);
            }
        } else {
            unsafe {
                DestroyWindow(self.hwnd);
            }
        }
    }

    fn refresh(&mut self) {
        self.plan = None;
        self.partial = None;
        self.start();
        let root = PathBuf::from(self.get(ROOT));
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(store::Event::Refreshed(
                store::refresh(&root).map_err(|e| e.to_string()),
            ));
        });
    }

    fn manage(&mut self, action: store::Manage) {
        let Some(before) = self.snapshot.clone() else {
            return;
        };
        if matches!(action, store::Manage::Rollback) {
            let Some(s) = &before.selection else {
                return;
            };
            let Some(previous) = &s.previous else {
                return;
            };
            if !self.confirm("Подтверждение возврата", &format!("Вернуть ранее принятую версию {} (номер {}) вместо {} (номер {})?\n\nПрофиль сохраняется. Номер уже использованного обновления остаётся занятым. Приложение автоматически не запускается.", previous.build, previous.sequence, s.current.build, s.current.sequence)) { return; }
        }
        if matches!(action, store::Manage::Recover) && !self.confirm("Восстановление установки", "Проверить, завершился ли принадлежащий установке процесс, и продолжить сохранённое решение?\n\nЖивой процесс не будет принят за завершённый. Другая версия или другой профиль не будут подставлены.") { return; }
        let root = PathBuf::from(self.get(ROOT));
        let launch = if matches!(action, store::Manage::Launch) {
            match store::launch_config(self.hwnd, &root, &before, self.plan.as_ref()) {
                Ok(config) => Some(config),
                Err(error) => {
                    self.body(&format!("Запуск не разрешён\r\n\r\n{error}"));
                    return;
                }
            }
        } else {
            self.plan = None;
            None
        };
        self.owner_launch = launch;
        self.partial = None;
        self.start();
        let (tx, cancel) = (self.tx.clone(), self.cancel.clone());
        self.body("Проверяю подпись сохранённой версии и журнал установки…");
        std::thread::spawn(move || {
            if let Some(config) = launch {
                let result = store::launch_owned(&root, &before, config, &tx, &cancel)
                    .map_err(|e| e.to_string());
                let _ = tx.send(store::Event::LaunchFinished(result));
            } else {
                let result =
                    store::manage(&root, action, &before, &tx, &cancel).map_err(|e| e.to_string());
                let _ = tx.send(store::Event::Finished(result));
            }
        });
    }

    fn show_owner(&self, request: crate::owner::ShowRequest) {
        let mut observed = crate::owner::Shown {
            owner_pid: 0,
            hwnd: 0,
            visible: false,
            iconic: false,
        };
        if self.owner_launch == Some(request.config)
            && request.request != 0
            && self.busy
            && !self.closing
            && !self.cancel.load(Ordering::Acquire)
            && request.config.seed.owner_hwnd == self.hwnd
            && crate::update_owner_transport::owner_window(self.hwnd, request.config.seed.owner_pid)
        {
            unsafe {
                ShowWindow(self.hwnd, 9);
            }
            // poll owns the RefCell borrow, so the synchronous WM_SIZE from
            // SW_RESTORE cannot borrow Window again. Finish the actual child
            // layout before acknowledging that this owner has been shown.
            self.layout();
            unsafe {
                SetForegroundWindow(self.hwnd);
                GetWindowThreadProcessId(self.hwnd, &mut observed.owner_pid);
                observed.hwnd = self.hwnd;
                observed.visible = IsWindowVisible(self.hwnd) != 0;
                observed.iconic = IsIconic(self.hwnd) != 0;
            }
        }
        let _ = request.response.try_send(observed);
    }

    fn launch_finished(&mut self, result: Result<store::LaunchFinished, String>) {
        let config = self.owner_launch.take();
        self.busy = false;
        self.snapshot = store::snapshot(&PathBuf::from(self.get(ROOT))).ok();
        match result {
            Ok(result) => {
                if let Some(authorized) = result.channel {
                    let exact = !self.closing && !self.cancel.load(Ordering::Acquire)
                        && config.is_some_and(|config| authorized.matches(config))
                        && self.snapshot.as_ref().is_some_and(|before|
                            authorized.matches_fields(&PathBuf::from(self.get(ROOT)),
                                &PathBuf::from(self.get(PROFILE)), before));
                    if !exact {
                        self.body("Подтверждение канала устарело. Принятая версия сохранена; снова проверьте обновление.");
                        return;
                    }
                    self.plan = None;
                    self.start();
                    self.body("Studio и её проверяющий завершены. Повторно проверяю исходный пакет и сохранённый режим обновлений…");
                    let (tx, cancel) = (self.tx.clone(), self.cancel.clone());
                    std::thread::spawn(move || {
                        let result = store::apply_channel_return(authorized, &tx, &cancel).map_err(|e| e.to_string());
                        let _ = tx.send(store::Event::Finished(result));
                    });
                } else if let Some(authorized) = result.authorized {
                    let exact = !self.closing && !self.cancel.load(Ordering::Acquire)
                        && config.is_some_and(|config| authorized.matches(config))
                        && self.plan.as_ref().is_some_and(|plan|
                            self.snapshot.as_ref() == Some(&plan.before)
                            && plan.matches_fields(&PathBuf::from(self.get(ROOT)), &PathBuf::from(self.get(PROFILE))));
                    if !exact {
                        self.body("Подтверждение возврата устарело. Файлы установки не изменялись; заново проверьте план.");
                        return;
                    }
                    let Some(plan) = self.plan.take() else { return; };
                    self.start();
                    self.body("Studio и её проверяющий завершены. Применяю именно подтверждённый план обновления…");
                    let (tx, cancel) = (self.tx.clone(), self.cancel.clone());
                    std::thread::spawn(move || {
                        let result = store::apply_return(plan, authorized, &tx, &cancel).map_err(|e| e.to_string());
                        let _ = tx.send(store::Event::Finished(result));
                    });
                } else {
                    self.body(&format!("Действие завершено\r\n\r\n{}", result.text));
                }
            }
            Err(error) => self.body(&format!("Действие не завершено\r\n\r\n{error}\r\n\r\nУстановка автоматически не изменялась. Проверьте состояние и подтвердите новый план.")),
        }
    }

    fn clicked(&mut self, id: usize) {
        if !BUTTONS.contains(&id) || unsafe { IsWindowEnabled(self.control(id)) } == 0 {
            return;
        }
        if self.busy {
            if id == CANCEL {
                self.cancel.store(true, Ordering::Release);
                self.body("Останавливаю действие этого мастера. Неполный пакет не будет использован; журнал подтверждённой установки сохранится для проверки и явного продолжения…");
            }
            return;
        }
        match id {
            BROWSE => {
                if let Some(path) = choose(self.hwnd) {
                    self.set(SOURCE, &path.to_string_lossy());
                    self.plan = None;
                    if self.partial.take().is_some() {
                        self.body("Поля изменены. Частичный файл удалён. Нажмите «Проверить план» для нового источника.");
                    }
                    self.buttons();
                }
            }
            PLAN => {
                let (root, profile, source) = (
                    PathBuf::from(self.get(ROOT)),
                    PathBuf::from(self.get(PROFILE)),
                    self.get(SOURCE),
                );
                self.plan = None;
                let partial = self.partial.take();
                self.start();
                self.body("Шаг 1 из 3 — проверяю доверие, подпись, исходный ZIP, состав файлов и сохранённое состояние. Каталог установки ещё не изменяется…");
                let (tx, cancel) = (self.tx.clone(), self.cancel.clone());
                std::thread::spawn(move || {
                    let result = if source.contains("://") {
                        match super::download::plan(&root, &profile, &source, partial, &tx, &cancel)
                        {
                            Ok(super::download::Outcome::Plan(plan)) => Ok(plan),
                            Ok(super::download::Outcome::Partial(partial, reason)) => {
                                let _ = tx.send(store::Event::DownloadPartial(partial, reason));
                                return;
                            }
                            Err(error) => Err(error),
                        }
                    } else {
                        drop(partial);
                        store::plan(&root, &profile, &PathBuf::from(source))
                    };
                    let _ = tx.send(store::Event::Planned(result.map_err(|e| e.to_string())));
                });
            }
            APPLY => {
                if self.plan.is_none() || !self.confirm("Подтверждение плана", "Выполнить показанный проверенный план?\n\nБудут созданы каталог версии, сохранённый подписанный пакет и launcher. Pianino Studio запустится для фактической проверки готовности; сначала откройте «Моя музыка», затем штатно закройте приложение. Профиль и предыдущая принятая версия сохраняются.") { return; }
                let plan = self.plan.take().unwrap();
                self.start();
                let (tx, cancel) = (self.tx.clone(), self.cancel.clone());
                std::thread::spawn(move || {
                    let result = store::apply(plan, &tx, &cancel).map_err(|e| e.to_string());
                    let _ = tx.send(store::Event::Finished(result));
                });
            }
            REFRESH => self.refresh(),
            LAUNCH => self.manage(store::Manage::Launch),
            ROLLBACK => self.manage(store::Manage::Rollback),
            RECOVER => self.manage(store::Manage::Recover),
            CLOSE => self.close(),
            _ => {}
        }
    }

    fn poll(&mut self) {
        for _ in 0..64 {
            let Ok(event) = self.rx.try_recv() else {
                break;
            };
            match event {
                store::Event::OwnerShow(request) => self.show_owner(request),
                store::Event::LaunchFinished(result) => self.launch_finished(result),
                store::Event::Text(text) => self.body(&text),
                store::Event::DownloadWorker(pid) => self.download_pid = pid,
                store::Event::DownloadPartial(partial, reason) => {
                    self.busy = false;
                    if self.cancel.load(Ordering::Acquire) {
                        self.body("Проверка отменена. Частичный пакет удалён; файлы установки не изменялись.");
                    } else {
                        self.body(&partial.describe(&reason));
                        self.partial = Some(partial);
                    }
                }
                store::Event::Planned(result) => {
                    self.busy = false;
                    match result {
                        Ok(plan) if !self.cancel.load(Ordering::Acquire) => {
                            self.snapshot = Some(plan.before.clone());
                            self.body(&plan.describe());
                            self.plan = Some(plan);
                        }
                        Ok(_) => self.body("Проверка отменена. Файлы установки не изменялись."),
                        Err(error) => self.body(&format!("План не разрешён\r\n\r\n{error}")),
                    }
                }
                store::Event::Refreshed(result) => {
                    self.busy = false;
                    match result {
                        Ok((text, snapshot, profile, source)) => {
                            if let Some(path) = profile {
                                self.set(PROFILE, &path.to_string_lossy());
                                self.automatic_profile = false;
                            }
                            if let Some(path) = source {
                                self.set(SOURCE, &path.to_string_lossy());
                            }
                            self.body(&text);
                            self.snapshot = Some(snapshot);
                        }
                        Err(error) => {
                            self.snapshot = None;
                            self.body(&format!("Состояние не подтверждено\r\n\r\n{error}"));
                        }
                    }
                }
                store::Event::Finished(result) => {
                    self.busy = false;
                    self.plan = None;
                    self.snapshot = store::snapshot(&PathBuf::from(self.get(ROOT))).ok();
                    match result {
                        Ok(text) => self.body(&format!("Действие завершено\r\n\r\n{text}")),
                        Err(error) => self.body(&format!("Действие не завершено\r\n\r\n{error}\r\n\r\nВыберите «Обновить состояние». Для незавершённого процесса используйте «Восстановить», затем проверьте сохранённый пакет и подтвердите новый план.")),
                    }
                }
            }
            if !self.busy && self.closing {
                unsafe {
                    DestroyWindow(self.hwnd);
                }
                return;
            }
            self.buttons();
            if !self.busy && self.automatic {
                self.automatic = false;
                if self
                    .snapshot
                    .as_ref()
                    .and_then(|s| s.selection.as_ref())
                    .is_some_and(|s| s.pending.is_none())
                {
                    self.manage(store::Manage::Launch);
                }
            }
        }
    }

    fn measured_layout(&self, width: i32, height: i32) -> layout::Layout {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as i32;
        let space = (width - 44 * dpi / 96).max(1);
        let measure = |id, wrap| theme::extent(self.control(id), space, wrap);
        layout::arrange(
            width,
            height,
            &layout::Metrics {
                dpi,
                line: measure(310, false)[1],
                heading: measure(300, true)[1],
                channel: measure(301, true)[1],
                labels: [310, 311, 312].map(|id| measure(id, true)[1]),
                buttons: BUTTONS.map(|id| measure(id, false)[0]),
            },
        )
    }

    fn layout(&self) {
        let mut rect = Rect::default();
        if unsafe { IsIconic(self.hwnd) != 0 || GetClientRect(self.hwnd, &mut rect) == 0 }
            || rect.right <= 0
            || rect.bottom <= 0
        {
            return;
        }
        for (id, bounds) in self.measured_layout(rect.right, rect.bottom).controls {
            if let Some(&window) = self.controls.get(&id) {
                unsafe {
                    MoveWindow(window, bounds.x, bounds.y, bounds.width, bounds.height, 1);
                }
            }
        }
        theme::invalidate(self.hwnd);
    }

    fn controls(&mut self, root: &std::path::Path) -> io::Result<()> {
        let ordinary = "Канал: не настроен. Подписи издателя и адреса обновления пока нет.";
        let channel = if crate::native::ANCHOR.is_empty() {
            ordinary
        } else {
            model::INTERNAL
        };
        for (id, class, text, style) in [
            (
                300,
                "STATIC",
                "Pianino Studio · установка и управление",
                0x80,
            ),
            (301, "STATIC", channel, 0x80),
            (
                310,
                "STATIC",
                "Пакет &Full (.pnfull) или подписанный Portable ZIP: путь либо HTTPS-ссылка",
                0,
            ),
            (SOURCE, "EDIT", "", 0x10000 | 0x80),
            (BROWSE, "BUTTON", "&Обзор…", 0x10000),
            (311, "STATIC", "Отдельный &каталог приложения", 0),
            (ROOT, "EDIT", "", 0x10000 | 0x80),
            (
                312,
                "STATIC",
                "&Профиль: каталог данных, который останется привязан к этой установке",
                0,
            ),
            (PROFILE, "EDIT", "", 0x10000 | 0x80),
            (PLAN, "BUTTON", "&Проверить план", 0x10000),
            (APPLY, "BUTTON", "Под&твердить план…", 0x10000),
            (REFRESH, "BUTTON", "Обновить &состояние", 0x10000),
            (RECOVER, "BUTTON", "&Восстановить…", 0x10000),
            (303, "STATIC", "План и состояние", 0),
            (BODY, "EDIT", "", 0x10000 | 0x200000 | 0x800 | 0x40 | 4),
            (LAUNCH, "BUTTON", "&Запустить Studio", 0x10000),
            (ROLLBACK, "BUTTON", "Ве&рнуть предыдущую…", 0x10000),
            (CANCEL, "BUTTON", "&Остановить", 0x10000),
            (CLOSE, "BUTTON", "З&акрыть", 0x10000),
        ] {
            let ex = if class == "EDIT" { 0x200 } else { 0 };
            let control = unsafe {
                CreateWindowExW(
                    ex,
                    wide(class).as_ptr(),
                    wide(text).as_ptr(),
                    0x5000_0000 | style,
                    0,
                    0,
                    1,
                    1,
                    self.hwnd,
                    id,
                    GetModuleHandleW(null()),
                    null_mut(),
                )
            };
            if control == 0 {
                return Err(io::Error::last_os_error());
            }
            self.controls.insert(id, control);
            unsafe {
                SendMessageW(control, 0x30, GetStockObject(17), 1);
            }
            if class == "EDIT" {
                unsafe {
                    SendMessageW(control, 0xc5, 32767, 0);
                }
            }
        }
        self.set(ROOT, &root.to_string_lossy());
        self.set(PROFILE, &root.join("Profile").to_string_lossy());
        theme::refresh(self.hwnd);
        self.fonts();
        self.layout();
        self.buttons();
        if crate::native::ANCHOR.is_empty() {
            self.body(model::UNCONFIGURED);
        } else {
            self.refresh();
        }
        unsafe {
            SetFocus(self.control(SOURCE));
        }
        Ok(())
    }
}

fn choose(owner: Handle) -> Option<PathBuf> {
    let mut name = vec![0_u16; 32768];
    let filter = wide("Пакеты Pianino\0*.pnfull;*.zip\0Full\0*.pnfull\0Portable ZIP\0*.zip\0\0");
    let title = wide("Выберите Full или исходный подписанный Portable");
    let mut file: OpenFile = unsafe { std::mem::zeroed() };
    file.size = std::mem::size_of::<OpenFile>() as u32;
    file.owner = owner;
    file.filter = filter.as_ptr();
    file.selected = 1;
    file.file = name.as_mut_ptr();
    file.max_file = name.len() as u32;
    file.title = title.as_ptr();
    file.flags = 0x80000 | 0x1000 | 0x800 | 8;
    if unsafe { GetOpenFileNameW(&mut file) } == 0 {
        return None;
    }
    let end = name.iter().position(|&c| c == 0)?;
    Some(PathBuf::from(std::ffi::OsString::from_wide(&name[..end])))
}

unsafe extern "system" fn procedure(hwnd: Handle, message: u32, wp: usize, lp: isize) -> isize {
    if message == 0x400 {
        let id = unsafe { GetPropW(hwnd, wide("Pianino.Setup.Default").as_ptr()) };
        if id != 0 {
            return (0x534b << 16) | id as isize;
        }
    }
    if message == 0x82 {
        unsafe {
            RemovePropW(hwnd, wide("Pianino.Setup.Default").as_ptr());
        }
    }
    if let Some(result) = theme::message(hwnd, message, wp, lp) {
        return result;
    }
    // DestroyWindow can synchronously reenter while a button/close action
    // holds the RefCell borrow. Final lifecycle messages do not borrow state.
    if message == 2 {
        unsafe {
            KillTimer(hwnd, 1);
            PostQuitMessage(0);
        }
        return 0;
    }
    let raw = unsafe { GetWindowLongPtrW(hwnd, -21) } as *const RefCell<Window>;
    if !raw.is_null()
        && let Ok(mut window) = unsafe { &*raw }.try_borrow_mut()
    {
        match message {
            0x401 => {
                window.set_default(wp);
                return 1;
            }
            // Observation only in the separate internal-test binary. The
            // controller retains this exact worker handle before cancellation.
            #[cfg(current_setup_test)]
            0x8550 if wp == 0 && lp == 0 => {
                return isize::try_from(window.download_pid).unwrap_or(0);
            }
            #[cfg(current_setup_test)]
            0x8551 if wp == 0 && lp == 0 => {
                return window
                    .partial
                    .as_ref()
                    .map_or(0, |p| isize::try_from(p.bytes()).unwrap_or(0));
            }
            0x111 => {
                let id = wp & 0xffff;
                if id == 2 && wp >> 16 == 0 {
                    window.close();
                } else if id == 1 && wp >> 16 == 0 {
                    let default = window.default_button.get();
                    window.clicked(default);
                } else if [SOURCE, ROOT, PROFILE].contains(&id) && wp >> 16 == 0x300 && !window.busy
                {
                    window.plan = None;
                    let discarded_partial = window.partial.take().is_some();
                    if id == ROOT {
                        window.snapshot = None;
                        if window.automatic_profile {
                            window.set(
                                PROFILE,
                                &PathBuf::from(window.get(ROOT))
                                    .join("Profile")
                                    .to_string_lossy(),
                            );
                        }
                    }
                    if id == PROFILE {
                        window.automatic_profile = false;
                    }
                    window.body(if discarded_partial {
                        "Поля изменены. Частичный файл удалён. Нажмите «Проверить план»; прежнее получение отменено."
                    } else {
                        "Поля изменены. Нажмите «Проверить план»; подтверждение прежнего плана отменено."
                    });
                    window.buttons();
                } else if wp >> 16 == 0 {
                    window.clicked(id);
                }
                return 0;
            }
            0x113 => {
                window.poll();
                return 0;
            }
            5 => {
                window.layout();
                return 0;
            }
            0x2e0 => {
                if lp != 0 {
                    let rect = unsafe { &*(lp as *const Rect) };
                    unsafe {
                        MoveWindow(
                            hwnd,
                            rect.left,
                            rect.top,
                            rect.right - rect.left,
                            rect.bottom - rect.top,
                            1,
                        );
                    }
                    window.fonts();
                    window.layout();
                }
                return 0;
            }
            0x24 => {
                if lp != 0 {
                    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as i32;
                    let limits = unsafe { &mut *(lp as *mut Minimum) };
                    let width = 800 * dpi / 96;
                    let mut rect = Rect {
                        right: width,
                        bottom: window.measured_layout(width, 1).minimum_height,
                        ..Rect::default()
                    };
                    unsafe {
                        AdjustWindowRectExForDpi(&mut rect, 0x02cf_0000, 0, 0x10000, dpi as u32);
                    }
                    limits.minimum = Point {
                        x: rect.right - rect.left,
                        y: rect.bottom - rect.top,
                    };
                }
                return 0;
            }
            0x10 => {
                window.close();
                return 0;
            }
            _ => {}
        }
    }
    unsafe { DefWindowProcW(hwnd, message, wp, lp) }
}

pub fn run(chosen: Option<PathBuf>) -> io::Result<()> {
    let executable = std::env::current_exe()?;
    let parent = executable
        .parent()
        .ok_or_else(|| archive::bad("Нет каталога мастера."))?;
    let automatic = chosen.is_none() && parent.join("setup.identity").is_file();
    let full_source = (!automatic && chosen.is_none())
        .then(|| parent.join(super::initial_contract::SELECTOR))
        .filter(|path| path.is_file());
    let root = chosen.unwrap_or_else(|| {
        if automatic {
            parent.to_path_buf()
        } else {
            std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| parent.to_path_buf())
                .join("PianinoStudio-Installed")
        }
    });
    unsafe {
        SetProcessDpiAwarenessContext(-4);
    }
    let instance = unsafe { GetModuleHandleW(null()) };
    let dpi = unsafe { GetDpiForSystem() }.max(96) as i32;
    let width = (940 * dpi / 96).min(unsafe { GetSystemMetrics(0) } - 32 * dpi / 96);
    let height = (780 * dpi / 96).min(unsafe { GetSystemMetrics(1) } - 64 * dpi / 96);
    let name = wide(CLASS);
    let class = Class {
        style: 3,
        procedure,
        class_extra: 0,
        window_extra: 0,
        instance,
        icon: 0,
        cursor: unsafe { LoadCursorW(0, 32512_usize as *const u16) },
        brush: 16,
        menu: null(),
        name: name.as_ptr(),
    };
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let hwnd = unsafe {
        CreateWindowExW(
            0x10000,
            name.as_ptr(),
            wide(TITLE).as_ptr(),
            0x02cf_0000,
            i32::MIN,
            i32::MIN,
            width,
            height,
            0,
            0,
            instance,
            null_mut(),
        )
    };
    if hwnd == 0 {
        return Err(io::Error::last_os_error());
    }
    let (tx, rx) = mpsc::channel();
    let state = Box::new(RefCell::new(Window {
        hwnd,
        controls: BTreeMap::new(),
        tx,
        rx,
        cancel: Arc::new(AtomicBool::new(false)),
        busy: false,
        closing: false,
        plan: None,
        owner_launch: None,
        partial: None,
        snapshot: None,
        automatic,
        fonts: [0, 0],
        automatic_profile: true,
        download_pid: 0,
        default_button: Cell::new(PLAN),
    }));
    unsafe {
        SetWindowLongPtrW(hwnd, -21, (&*state as *const RefCell<Window>) as isize);
    }
    state.borrow_mut().controls(&root)?;
    if let Some(source) = full_source {
        state.borrow().set(SOURCE, &source.to_string_lossy());
    }
    if unsafe { SetTimer(hwnd, 1, 50, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    unsafe {
        ShowWindow(hwnd, 5);
    }
    let mut message = Message::default();
    loop {
        match unsafe { GetMessageW(&mut message, 0, 0, 0) } {
            -1 => return Err(io::Error::last_os_error()),
            0 => break,
            _ => {
                if unsafe { IsDialogMessageW(hwnd, &mut message) } == 0 {
                    unsafe {
                        TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            }
        }
    }
    Ok(())
}
