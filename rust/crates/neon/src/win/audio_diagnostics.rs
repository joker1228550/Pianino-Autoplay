//! Explicit modeless sound inspection. Opening never records; Studio remains
//! usable for a deliberate performance while the owned loopback worker runs.
use super::playback_settings::theme;
use super::*;
use pianino_neon::audio_diagnostics::{Report, State};
use pianino_output::loopback::control::{Progress, Signal};
use std::{cell::Cell, ffi::OsString, time::Duration};

#[cfg(test)]
mod lifetime_tests;
#[cfg(test)]
mod tests;
mod view;
mod work;
use view::*;

const ENDPOINT: usize = 101;
const REFRESH: usize = 102;
const ROOT: usize = 103;
const NEW: usize = 104;
const CONSENT: usize = 105;
const SECONDS: usize = 106;
const START: usize = 107;
const STOP: usize = 108;
const CANCEL: usize = 109;
const INSPECT: usize = 110;
const RECOVER: usize = 111;
const OPEN: usize = 112;
const CONTENTS: usize = 113;
const ENGINE: usize = 114;
const MODEL: usize = 115;
const PICK_MODEL: usize = 116;
const ANALYZE: usize = 117;
const CLOSE: usize = 118;
const STATUS: usize = 119;
const CI_METRIC: u32 = 0x8188;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Devices,
    Capture,
    Inspect,
    Recover,
    Analyze,
}
struct Pending {
    task: work::Task,
    revision: u64,
    purpose: Purpose,
}
struct Panel {
    hwnd: Handle,
    owner: Handle,
    serial: usize,
    font: Handle,
    exe: PathBuf,
    ci: bool,
    endpoints: Vec<(String, String)>,
    observed: Option<(PathBuf, Report)>,
    pending: Option<Pending>,
    revision: u64,
    closing: bool,
    stage: isize,
}
thread_local! {
    static PANEL:RefCell<Option<Panel>>=const{RefCell::new(None)};
    static REGISTERED:Cell<bool>=const{Cell::new(false)};
    static NEXT_SERIAL:Cell<usize>=const{Cell::new(0)};
    static IDENTITY:Cell<Option<PanelIdentity>>=const{Cell::new(None)};
    static RETIRED:Cell<Option<PanelIdentity>>=const{Cell::new(None)};
    static DRAINING:Cell<bool>=const{Cell::new(false)};
    static LAYOUT_ACTIVE:Cell<bool>=const{Cell::new(false)};
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PanelIdentity {
    hwnd: Handle,
    owner: Handle,
    serial: usize,
}

struct DrainGuard;
impl Drop for DrainGuard {
    fn drop(&mut self) {
        DRAINING.set(false);
    }
}

/// Native destruction can reenter a control update while PANEL is borrowed.
/// Reap the exact retired generation only after that callback has unwound.
pub(super) fn drain() {
    if LAYOUT_ACTIVE.get() {
        return;
    }
    let Some(retired) = RETIRED.get() else {
        return;
    };
    if DRAINING.replace(true) {
        return;
    }
    let _guard = DrainGuard;
    let taken = PANEL.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        Some(if slot.as_ref().is_some_and(|p| p.identity() == retired) {
            slot.take()
        } else {
            None
        })
    });
    let Some(panel) = taken else {
        return;
    };
    if RETIRED.get() == Some(retired) {
        RETIRED.set(None);
    }
    if IDENTITY.get() == Some(retired) {
        IDENTITY.set(None);
    }
    // Cancellation, worker join and font destruction must not run inside
    // WM_NCDESTROY or while a synchronous native update owns the panel.
    drop(panel);
}
impl Drop for Panel {
    fn drop(&mut self) {
        if let Some(p) = self.pending.take() {
            p.task.cancel();
            let _ = p.task.work.join();
        }
        if self.font != 0 {
            unsafe {
                DeleteObject(self.font);
            }
        }
    }
}
impl Panel {
    fn identity(&self) -> PanelIdentity {
        PanelIdentity {
            hwnd: self.hwnd,
            owner: self.owner,
            serial: self.serial,
        }
    }
    fn engine(&self) -> &'static str {
        if selection(self.hwnd, ENGINE) == Some(1) {
            "basic-pitch"
        } else {
            "dettato-native"
        }
    }
    fn update(&self) {
        let idle = self.pending.is_none() && !self.closing;
        let ready = self.observed.as_ref().map(|(_, r)| r);
        let can_recover =
            ready.is_some_and(|r| r.state == State::Unpublished || r.analysis == "unpublished");
        let can_analyze =
            ready.is_some_and(|r| r.state == State::Recorded && r.analysis == "absent");
        let capture = self.pending.as_ref().is_some_and(|p| {
            p.purpose == Purpose::Capture && p.task.control.signal() == Signal::Continue
        });
        for (id, enabled) in [
            (ENDPOINT, idle),
            (REFRESH, idle),
            (ROOT, idle),
            (NEW, idle),
            (CONSENT, idle),
            (SECONDS, idle),
            (
                START,
                idle && checked(self.hwnd, CONSENT)
                    && selection(self.hwnd, ENDPOINT).is_some_and(|i| i < self.endpoints.len())
                    && self.observed.is_none(),
            ),
            (STOP, capture && !self.closing),
            (CANCEL, self.pending.is_some() && !self.closing),
            (INSPECT, idle),
            (RECOVER, idle && can_recover),
            (OPEN, idle),
            (ENGINE, idle),
            (MODEL, idle),
            (PICK_MODEL, idle),
            (ANALYZE, idle && can_analyze),
        ] {
            unsafe {
                EnableWindow(child(self.hwnd, id), i32::from(enabled));
            }
        }
    }
    fn invalidate(&mut self, source: bool) {
        self.revision = self.revision.wrapping_add(1);
        if source {
            self.observed = None;
            put(
                self.hwnd,
                CONTENTS,
                "Выбрана другая папка. Проверьте сохранённую запись или начните новую явно.",
            );
        }
        if let Some(p) = &self.pending {
            p.task.cancel();
            self.stage = 9;
        } else if source {
            self.stage = 0;
        }
        self.update();
    }
    fn launch(&mut self, purpose: Purpose, request: work::Request) -> Result<(), String> {
        if self.pending.is_some() {
            return Err("Дождитесь остановки предыдущей операции.".into());
        }
        let task = work::spawn(self.exe.clone(), request, self.ci)?;
        self.pending = Some(Pending {
            task,
            revision: self.revision,
            purpose,
        });
        self.stage = match purpose {
            Purpose::Devices => 1,
            Purpose::Capture => 2,
            Purpose::Inspect => 5,
            Purpose::Recover => 11,
            Purpose::Analyze => 7,
        };
        put(
            self.hwnd,
            STATUS,
            match purpose {
                Purpose::Devices => "Проверяются звуковые выходы. Запись не запускается.",
                Purpose::Capture => {
                    "Подготовка выхода и отсчёт. Переключитесь к нужному выступлению; Stop/Отмена доступны здесь."
                }
                Purpose::Inspect => {
                    "Проверяются WAV, метаданные и привязка MIDI. Записи файлов нет."
                }
                Purpose::Recover => "Проверяется полный набор файлов для завершения публикации.",
                Purpose::Analyze => {
                    "Идёт локальное распознавание. Модели не скачиваются. Отмена остановит собственную задачу и сохранит исходник."
                }
            },
        );
        self.update();
        Ok(())
    }
    fn inspect(&mut self) -> Result<(), String> {
        let root = path(self.hwnd, ROOT)?;
        self.observed = None;
        self.launch(
            Purpose::Inspect,
            work::Request::Command {
                args: vec!["--audio-diagnostic-inspect".into(), root.into_os_string()],
                analysis: false,
            },
        )
    }
    fn start(&mut self) -> Result<(), String> {
        if !checked(self.hwnd, CONSENT) {
            return Err("Подтвердите запись общего звука выбранного выхода.".into());
        }
        let root = path(self.hwnd, ROOT)?;
        let seconds = text(self.hwnd, SECONDS)?
            .parse::<u32>()
            .ok()
            .filter(|s| (1..=30).contains(s))
            .ok_or("Выберите 1–30 секунд.")?;
        let endpoint = selection(self.hwnd, ENDPOINT)
            .and_then(|i| self.endpoints.get(i))
            .ok_or("Выберите доступный звуковой выход.")?
            .0
            .clone();
        if recognition::busy(self.owner) {
            return Err("Сначала дождитесь распознавания или остановите его.".into());
        }
        self.observed = None;
        self.launch(
            Purpose::Capture,
            work::Request::Capture {
                root,
                endpoint,
                seconds,
            },
        )
    }
    fn analyze(&mut self) -> Result<(), String> {
        if recognition::busy(self.owner)
            || APP.with(|s| {
                s.try_borrow()
                    .ok()
                    .and_then(|s| s.as_ref().map(notice_bridge::performing))
                    .unwrap_or(true)
            })
        {
            return Err(
                "Сначала остановите выступление/прослушивание и другую задачу распознавания."
                    .into(),
            );
        }
        let (root, report) = self
            .observed
            .as_ref()
            .ok_or("Сначала проверьте сохранённую запись.")?;
        if root != &path(self.hwnd, ROOT)?
            || report.state != State::Recorded
            || report.analysis != "absent"
        {
            return Err("Проверьте выбранную запись заново.".into());
        }
        let args = vec![
            "--audio-diagnostic-analyze".into(),
            root.as_os_str().to_owned(),
            report.fingerprint.clone().into(),
            nonce()?.into(),
            self.engine().into(),
            path(self.hwnd, MODEL)?.into_os_string(),
        ];
        self.launch(
            Purpose::Analyze,
            work::Request::Command {
                args,
                analysis: true,
            },
        )
    }
    fn recover(&mut self) -> Result<(), String> {
        let (root, report) = self.observed.as_ref().ok_or("Сначала проверьте запись.")?;
        if root != &path(self.hwnd, ROOT)? {
            return Err("Папка записи изменилась.".into());
        }
        let args = vec![
            "--audio-diagnostic-recover".into(),
            root.as_os_str().to_owned(),
            report.fingerprint.clone().into(),
        ];
        self.launch(
            Purpose::Recover,
            work::Request::Command {
                args,
                analysis: false,
            },
        )
    }
    fn cancel(&mut self) {
        if let Some(p) = &self.pending {
            p.task.cancel();
            self.stage = 9;
            put(
                self.hwnd,
                STATUS,
                "Отмена запрошена. Дождитесь освобождения устройства или завершения собственного процесса. Сохранённые файлы остаются доступными для проверки.",
            );
        }
        self.update();
    }
    fn poll(&mut self) -> bool {
        let Some(p) = &self.pending else {
            return self.closing;
        };
        if p.purpose == Purpose::Capture
            && !p.task.cancelled()
            && p.task.control.signal() == Signal::Continue
            && let Ok(progress) = p.task.progress.try_lock()
            && let Some(progress) = *progress
        {
            let status = match progress {
                Progress::Countdown(n) => {
                    self.stage = 2;
                    format!(
                        "Запись начнётся через {n} с. Можно отменить или переключиться к выступлению."
                    )
                }
                Progress::Recording { frames, packets } => {
                    self.stage = 3;
                    format!(
                        "Идёт запись: {:.1} с полученного звука, {packets} пакетов. Общий микс может содержать другие приложения.",
                        frames as f64 / 44100.
                    )
                }
                Progress::Finishing => {
                    self.stage = 4;
                    "Захват остановлен. Сохраняются WAV и наблюдения отправителя.".into()
                }
            };
            put(self.hwnd, STATUS, &status);
        }
        if !p.task.work.is_finished() {
            return false;
        }
        let p = self.pending.take().unwrap();
        let cancelled = p.task.cancelled();
        let result = p.task.work.join().unwrap_or_else(|_| {
            Err("Задача завершилась аварийно. Файлы сохранены для явной проверки.".into())
        });
        if cancelled || p.revision != self.revision {
            self.observed = None;
            self.stage = 10;
            put(
                self.hwnd,
                STATUS,
                "Операция отменена или выбор изменился. Готовность не подтверждена. Нажмите «Проверить» для сохранённых файлов.",
            );
        } else {
            match result {
                Ok(work::Ready::Devices(rows)) => {
                    self.endpoints = rows;
                    unsafe {
                        SendMessageW(child(self.hwnd, ENDPOINT), 0x14b, 0, 0);
                    }
                    for (_, label) in &self.endpoints {
                        add(self.hwnd, ENDPOINT, label);
                    }
                    self.stage = 0;
                    put(
                        self.hwnd,
                        STATUS,
                        if self.endpoints.is_empty() {
                            if self.ci {
                                "Автоматический стенд: реальные аудиоустройства не открываются. Можно проверять сохранённые диагностические записи."
                            } else {
                                "Доступных звуковых выходов нет. Подключите выход и нажмите «Обновить». Запись не запускалась."
                            }
                        } else {
                            "Выберите выход, новую папку и согласие. Запись начинается только кнопкой «Записать»."
                        },
                    );
                }
                Ok(work::Ready::Report(report)) => {
                    self.stage = if report.analysis == "completed" {
                        12
                    } else {
                        6
                    };
                    put(self.hwnd, CONTENTS, &report.caption());
                    put(
                        self.hwnd,
                        STATUS,
                        if p.purpose == Purpose::Analyze {
                            "Анализ сохранён локально. heard.mid связан с точным WAV; системный микс не подтверждает приём команд игрой."
                        } else {
                            "Состояние записи проверено. Распознавание запускается отдельно кнопкой ниже; автоматической отправки данных нет."
                        },
                    );
                    if let Ok(root) = path(self.hwnd, ROOT) {
                        self.observed = Some((root, report));
                    }
                }
                Err(error) => {
                    self.observed = None;
                    self.stage = 8;
                    put(
                        self.hwnd,
                        STATUS,
                        &error.chars().take(1024).collect::<String>(),
                    );
                }
            }
        }
        self.update();
        self.closing
    }
    fn command(&mut self, id: usize, notification: usize) -> bool {
        if notification == 0x300 && matches!(id, ROOT | MODEL | SECONDS) {
            self.invalidate(id == ROOT);
            return false;
        }
        if notification == 1 && matches!(id, ENDPOINT | ENGINE) {
            self.invalidate(false);
            if id == ENDPOINT {
                unsafe {
                    SendMessageW(child(self.hwnd, CONSENT), 0xf1, 0, 0);
                }
            }
            self.update();
            return false;
        }
        if notification != 0 {
            return false;
        }
        if id == CLOSE {
            if self.pending.is_some() {
                self.closing = true;
                self.cancel();
                return false;
            }
            return true;
        }
        if id == CANCEL {
            self.cancel();
            return false;
        }
        if id == STOP {
            if let Some(p) = &self.pending
                && p.purpose == Purpose::Capture
            {
                p.task.control.stop();
                self.stage = 4;
                put(
                    self.hwnd,
                    STATUS,
                    "Остановка запрошена. Полученный звук будет сохранён после освобождения устройства.",
                );
                self.update();
            }
            return false;
        }
        if self.pending.is_some() || unsafe { IsWindowEnabled(child(self.hwnd, id)) } == 0 {
            return false;
        }
        let result = match id {
            CONSENT => {
                self.update();
                Ok(())
            }
            REFRESH => {
                self.invalidate(false);
                self.launch(Purpose::Devices, work::Request::Devices)
            }
            NEW | OPEN => document::pick_folder(self.hwnd, false).and_then(|mut values| {
                if let Some(mut root) = values.pop() {
                    if id == NEW {
                        root = root.join(nonce()?);
                    }
                    put(self.hwnd, ROOT, &root.to_string_lossy());
                    self.invalidate(true);
                    if id == OPEN {
                        self.inspect()?;
                    }
                }
                Ok(())
            }),
            PICK_MODEL => {
                let picked = if self.engine() == "basic-pitch" {
                    document::pick_recognition_model(self.hwnd)
                } else {
                    document::pick_folder(self.hwnd, false).map(|mut p| p.pop())
                };
                picked.map(|value| {
                    if let Some(path) = value {
                        put(self.hwnd, MODEL, &path.to_string_lossy());
                        self.invalidate(false);
                    }
                })
            }
            START => self.start(),
            INSPECT => self.inspect(),
            RECOVER => self.recover(),
            ANALYZE => self.analyze(),
            _ => Ok(()),
        };
        if let Err(error) = result {
            self.stage = 8;
            put(self.hwnd, STATUS, &error);
            self.update();
        }
        false
    }
}

extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if let Some(value) = theme::message(hwnd, msg, wp, lp, PALETTE) {
        return value;
    }
    match msg {
        CI_METRIC => PANEL.with(|s| {
            s.try_borrow()
                .ok()
                .and_then(|s| {
                    s.as_ref()
                        .filter(|p| p.ci && p.hwnd == hwnd)
                        .map(|p| match wp {
                            1 => p.stage,
                            2 => isize::from(p.pending.is_some()),
                            3 => isize::from(p.observed.is_some()),
                            4 => isize::from(p.closing),
                            5 => p.endpoints.len() as isize,
                            _ => -1,
                        })
                })
                .unwrap_or(-1)
        }),
        0x111 | 0x113 | 0x10 => {
            if msg == 0x111 && (lp == 0 || child(hwnd, wp & 0xffff) != lp as Handle)
                || msg == 0x113 && wp != 1
                || RETIRED.get().is_some_and(|p| p.hwnd == hwnd)
            {
                return 0;
            }
            let close = PANEL.with(|s| {
                let Ok(mut s) = s.try_borrow_mut() else {
                    return false;
                };
                let Some(p) = s.as_mut().filter(|p| p.hwnd == hwnd) else {
                    return false;
                };
                if msg == 0x113 {
                    p.poll()
                } else {
                    p.command(
                        if msg == 0x10 { CLOSE } else { wp & 0xffff },
                        if msg == 0x10 { 0 } else { wp >> 16 },
                    )
                }
            });
            if close {
                unsafe {
                    DestroyWindow(hwnd);
                }
            }
            0
        }
        0x82 => {
            unsafe {
                KillTimer(hwnd, 1);
            }
            if let Some(identity) = IDENTITY.get().filter(|p| p.hwnd == hwnd) {
                RETIRED.set(Some(identity));
                unsafe {
                    PostMessageW(identity.owner, modal_owner::WAKE, 0, 0);
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        0x2e0 => {
            layout(hwnd);
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

pub(super) fn open(owner: Handle, app: &mut App) -> Result<(), String> {
    open_panel(owner, app.ci)
}

fn open_panel(owner: Handle, ci: bool) -> Result<(), String> {
    drain();
    if DRAINING.get() || LAYOUT_ACTIVE.get() || RETIRED.get().is_some() {
        return Err("Дождитесь завершения закрытия проверки звучания.".into());
    }
    let existing = PANEL.with(|s| {
        s.try_borrow()
            .map(|s| s.as_ref().map(|p| p.hwnd))
            .map_err(|_| "Дождитесь завершения действия в проверке звучания.")
    })?;
    if let Some(hwnd) = existing {
        unsafe {
            SetForegroundWindow(hwnd);
        }
        return Ok(());
    }
    if unsafe { IsWindow(owner) == 0 || IsWindowEnabled(owner) == 0 } {
        return Err("Сначала закройте другое модальное окно.".into());
    }
    let exe = recognition::companion()?;
    let serial = NEXT_SERIAL.with(|next| {
        let serial = next
            .get()
            .checked_add(1)
            .ok_or("Исчерпан номер звукового окна.")?;
        next.set(serial);
        Ok::<_, &str>(serial)
    })?;
    let name = wide("Pianino.Neon.Audio.Diagnostics");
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
            name: name.as_ptr(),
            small: 0,
        };
        if unsafe { RegisterClassExW(&class) } == 0 {
            return Err("Не удалось зарегистрировать окно проверки звучания.".into());
        }
        REGISTERED.set(true);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            EX,
            name.as_ptr(),
            wide("Pianino Studio · Проверка звучания").as_ptr(),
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
        return Err("Не удалось открыть проверку звучания.".into());
    }
    PANEL.with(|s| {
        s.replace(Some(Panel {
            hwnd,
            owner,
            serial,
            font: 0,
            exe,
            ci,
            endpoints: Vec::new(),
            observed: None,
            pending: None,
            revision: 0,
            closing: false,
            stage: 0,
        }))
    });
    IDENTITY.set(Some(PanelIdentity {
        hwnd,
        owner,
        serial,
    }));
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
            unsafe {
                DestroyWindow(hwnd);
            }
            return Err("Не удалось создать элементы проверки звучания.".into());
        }
        if control.class == "EDIT" {
            unsafe {
                SendMessageW(
                    child(hwnd, control.id),
                    0xc5,
                    if control.id == SECONDS {
                        2
                    } else if control.id == CONTENTS {
                        4096
                    } else {
                        32768
                    },
                    0,
                );
            }
        }
    }
    add(hwnd, ENGINE, "Dettato (эксперимент)");
    add(hwnd, ENGINE, "Basic Pitch");
    unsafe {
        SendMessageW(child(hwnd, ENGINE), 0x14e, 0, 0);
    }
    put(hwnd, SECONDS, "10");
    put(
        hwnd,
        CONTENTS,
        "Запись не запускалась. Выберите звуковой выход и новую папку.\r\nСтудия остаётся доступной: после начала отсчёта можно включить собственное выступление.\r\nОткрытие сохранённой записи не возобновляет захват и не запускает анализ.",
    );
    layout(hwnd);
    theme::refresh(hwnd);
    // No background operation may outlive an absent UI poll loop. Start the
    // timer before launching device enumeration, and refuse cleanly on error.
    if unsafe { SetTimer(hwnd, 1, 80, 0) } == 0 {
        unsafe {
            DestroyWindow(hwnd);
        }
        return Err("Не удалось запустить наблюдение за звуковой задачей.".into());
    }
    let result = PANEL.with(|s| {
        s.borrow_mut()
            .as_mut()
            .unwrap()
            .launch(Purpose::Devices, work::Request::Devices)
    });
    if let Err(error) = result {
        unsafe {
            DestroyWindow(hwnd);
        }
        return Err(error);
    }
    unsafe {
        ShowWindow(hwnd, 5);
        SetForegroundWindow(hwnd);
        SetFocus(child(hwnd, ENDPOINT));
    }
    Ok(())
}
pub(super) fn busy(owner: Handle) -> bool {
    PANEL.with(|s| {
        s.try_borrow().map_or(true, |s| {
            s.as_ref()
                .is_some_and(|p| p.owner == owner && p.pending.is_some())
        })
    })
}
pub(super) fn close_guard(owner: Handle) -> bool {
    PANEL.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else {
            return false;
        };
        let Some(p) = s.as_mut().filter(|p| p.owner == owner) else {
            return true;
        };
        if p.pending.is_none() {
            true
        } else {
            p.closing = true;
            p.cancel();
            false
        }
    })
}
pub(super) fn close_all() {
    drain();
    if let Some(hwnd) = PANEL.with(|s| s.borrow().as_ref().map(|p| p.hwnd)) {
        unsafe {
            DestroyWindow(hwnd);
        }
    }
    drain();
}
pub(super) fn translate(message: &mut Msg) -> bool {
    let Some(hwnd) = PANEL.with(|s| s.borrow().as_ref().map(|p| p.hwnd)) else {
        return false;
    };
    if unsafe { GetAncestor(message.hwnd, 2) } != hwnd {
        return false;
    }
    if message.msg == 0x100 && message.wp == 27 && message.lp & (1 << 30) == 0 {
        unsafe {
            SendMessageW(hwnd, 0x10, 0, 0);
        }
        return true;
    }
    unsafe { IsDialogMessageW(hwnd, message) != 0 }
}
