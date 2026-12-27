//! M1.89: local, explicit recognition window. The CLI owns every durable
//! transition. The GUI only starts the adjacent Rust worker, never a shell.
use super::*;
pub(super) mod command;
#[cfg(test)]
mod lifetime_tests;
pub(super) mod navigation;
mod options;
#[cfg(test)]
mod reentrant_tests;
mod theme;
#[cfg(test)]
mod worker_tests;
use crate::recognition_ui::{
    self as protocol, Action, Cache, Engine, Job, Progress, VerifiedResult,
};
use pianino_neon::recognition_selection::Selection;
use pianino_recognition::options::Options;
use std::{
    cell::Cell,
    ffi::OsString,
    io::{BufRead, BufReader, Read},
    os::windows::{ffi::OsStringExt, process::CommandExt},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const ROOT: usize = 101;
const CONNECT: usize = 102;
const INIT: usize = 103;
const MODEL: usize = 104;
const WAV: usize = 105;
const PLAN: usize = 106;
const ADD: usize = 107;
const LIST: usize = 108;
const REFRESH: usize = 109;
const RUN: usize = 110;
const CANCEL: usize = 111;
const RECOVER: usize = 112;
const RETRY: usize = 113;
const VERIFY: usize = 114;
const OUTPUT: usize = 115;
const EXPORT: usize = 116;
const STATUS: usize = 117;
const DETAIL: usize = 118;
const PROGRESS: usize = 119;
const CHECK_CACHE: usize = 120;
const SAVE_WINDOWS: usize = 121;
const RESUME: usize = 122;
const INIT_DETTATO: usize = 123;
const OPEN_STUDIO: usize = 124;
const RANGE_START: usize = 125;
const RANGE_END: usize = 126;
const MODELS: usize = 127;
const OPTIONS: usize = 128;
const LISTEN: usize = 129;
const STOP_LISTEN: usize = 130;
const AUDITION_METRIC: u32 = 0x817f;
pub(super) const TRANSFER: u32 = 0x8078;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
    fn EnableWindow(hwnd: Handle, enable: i32) -> i32;
    fn IsWindowEnabled(hwnd: Handle) -> i32;
    fn GetWindowLongW(hwnd: Handle, index: i32) -> i32;
    #[cfg(test)]
    fn GetWindow(hwnd: Handle, command: u32) -> Handle;
    fn MonitorFromWindow(hwnd: Handle, flags: u32) -> Handle;
    fn GetMonitorInfoW(monitor: Handle, info: *mut MonitorInfo) -> i32;
    fn GetWindowRect(hwnd: Handle, rect: *mut Rect) -> i32;
    fn GetWindowTextLengthW(hwnd: Handle) -> i32;
    fn GetWindowTextW(hwnd: Handle, text: *mut u16, max: i32) -> i32;
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn IsDialogMessageW(hwnd: Handle, msg: *mut Msg) -> i32;
    fn MoveWindow(hwnd: Handle, x: i32, y: i32, w: i32, h: i32, repaint: i32) -> i32;
    fn AdjustWindowRectExForDpi(rect: *mut Rect, style: u32, menu: i32, ex: u32, dpi: u32) -> i32;
    fn PostMessageW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> i32;
    fn SetForegroundWindow(hwnd: Handle) -> i32;
    fn GetAncestor(hwnd: Handle, flags: u32) -> Handle;
    fn IsWindow(hwnd: Handle) -> i32;
    fn PostThreadMessageW(thread: u32, message: u32, wp: usize, lp: isize) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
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
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face: *const u16,
    ) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
}

type Result<T> = std::result::Result<T, String>;
pub(super) type Work = JoinHandle<Result<String>>;

#[derive(Clone)]
enum Task {
    List,
    Change,
    SourceAdd,
    Plan(
        PathBuf,
        Option<Selection>,
        Options,
        Option<protocol::DownloadedSource>,
    ),
    Download {
        url: String,
        path: PathBuf,
        root: PathBuf,
        extension: &'static str,
        selection: Option<Selection>,
        options: Options,
        progress: Arc<Mutex<protocol::TransferProgress>>,
    },
    Verify(Job),
    Checkpoints(Job),
    Export,
    ExportWav(String),
    Open {
        root: PathBuf,
        job: Job,
        verified: VerifiedResult,
        audition: bool,
        epoch: u64,
    },
}

struct Pending {
    task: Task,
    work: Work,
    cancel: Option<command::Cancel>,
}

impl Pending {
    fn user_cancel(&self) -> Option<&command::Cancel> {
        // Listing and durable administrative commands have teardown ownership
        // too, but must not turn the inference Cancel button into "cancel poll".
        matches!(
            self.task,
            Task::Plan(..)
                | Task::SourceAdd
                | Task::Download { .. }
                | Task::Export
                | Task::ExportWav(_)
        )
        .then_some(self.cancel.as_ref())
        .flatten()
    }
}

struct Proposal {
    path: PathBuf,
    hash: String,
    selection: Option<Selection>,
    options: Options,
    assessment: pianino_recognition::audio::AudioAssessment,
}

struct Worker {
    job: Job,
    work: Work,
    progress: Arc<Mutex<Progress>>,
    stop: Arc<AtomicBool>,
}

struct Listening {
    root: PathBuf,
    job: Job,
    verified: VerifiedResult,
    player: Player,
}

struct Panel {
    hwnd: Handle,
    owner: Handle,
    serial: usize,
    closing: bool,
    ci: bool,
    exe: PathBuf,
    root: Option<PathBuf>,
    engine: Option<Engine>,
    rows: Vec<Job>,
    fresh: bool,
    pending: Option<Pending>,
    worker: Option<Worker>,
    progress: Option<(Job, Progress)>,
    font: Handle,
    needs_refresh: bool,
    proposal: Option<Proposal>,
    verified: Option<(Job, VerifiedResult)>,
    checked_cache: Option<(Job, Cache)>,
    last_poll: Instant,
    options: Options,
    listening: Option<Listening>,
    audition_epoch: u64,
    model_history: pianino_neon::model_package::ModelHistory,
    model_store: Option<crate::model_selection_store::Store>,
    model_snapshot: Option<crate::model_selection_store::Snapshot>,
}

impl Panel {
    fn identity(&self) -> WindowIdentity {
        WindowIdentity {
            hwnd: self.hwnd,
            owner: self.owner,
            serial: self.serial,
        }
    }

    fn request_close(&mut self) {
        if self.closing {
            return;
        }
        self.closing = true;
        if let Some(pending) = &self.pending
            && let Some(cancel) = &pending.cancel
        {
            cancel.request();
        }
        if let Some(worker) = &self.worker {
            worker.stop.store(true, Ordering::Release);
        }
        if let Some(listening) = &mut self.listening {
            listening.player.action(2);
        }
    }

    fn work_finished(&self) -> bool {
        self.pending.as_ref().is_none_or(|p| p.work.is_finished())
            && self.worker.as_ref().is_none_or(|w| w.work.is_finished())
    }

    fn finish_owned_work(&mut self) -> Option<String> {
        self.request_close();
        let mut results = Vec::new();
        if let Some(pending) = self.pending.take() {
            let completed = pending
                .work
                .join()
                .unwrap_or_else(|_| Err("Фоновая команда прервана.".into()));
            results.push(
                completed
                    .err()
                    .unwrap_or_else(|| "Команда завершилась во время закрытия окна.".into()),
            );
        }
        if let Some(worker) = self.worker.take() {
            let completed = worker
                .work
                .join()
                .unwrap_or_else(|_| Err("Фоновое распознавание прервано.".into()));
            // A late inference reply must not hide an earlier command failure.
            results.push(
                completed
                    .err()
                    .unwrap_or_else(|| "Распознавание завершилось во время закрытия окна.".into()),
            );
        }
        (!results.is_empty()).then(|| {
            let result = results
                .into_iter()
                .map(|result| result.chars().take(512).collect::<String>())
                .collect::<Vec<_>>()
                .join(" ");
            format!("{result} Повторно подключите очередь и проверьте состояние задачи.")
        })
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        // This runs on the outer pump or during final Studio shutdown,
        // never from a native destruction callback. Retain process owners
        // until their actual threads have returned, even on forced closure.
        let _ = self.finish_owned_work();
        self.listening.take();
        if self.font != 0 {
            unsafe { DeleteObject(self.font) };
        }
    }
}

struct Transfer {
    owner: Handle,
    window: Handle,
    serial: usize,
    root: PathBuf,
    job: Job,
    verified: VerifiedResult,
    path: PathBuf,
    digest: [u8; 32],
    audition: bool,
    epoch: u64,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
    static PREVIEW_DPI: Cell<Option<u32>> = const { Cell::new(None) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    static HANDOFF: RefCell<Option<Transfer>> = const { RefCell::new(None) };
    static FOCUS_PAUSE: Cell<bool> = const { Cell::new(false) };
    static NEXT_SERIAL: Cell<usize> = const { Cell::new(0) };
    static IDENTITY: Cell<Option<WindowIdentity>> = const { Cell::new(None) };
    static RETIRED: Cell<Option<WindowIdentity>> = const { Cell::new(None) };
    static DRAINING: Cell<bool> = const { Cell::new(false) };
    static OPENING: Cell<bool> = const { Cell::new(false) };
    static LAYOUT_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static PENDING_LAYOUT: Cell<Option<(WindowIdentity, u32)>> = const { Cell::new(None) };
    static REAP_TIMER: Cell<usize> = const { Cell::new(0) };
    static CLOSED_WORK: RefCell<Option<String>> = const { RefCell::new(None) };
}

struct DrainGuard;
impl Drop for DrainGuard {
    fn drop(&mut self) {
        DRAINING.set(false);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WindowIdentity {
    hwnd: Handle,
    owner: Handle,
    serial: usize,
}

impl WindowIdentity {
    fn alive(self) -> bool {
        IDENTITY.get() == Some(self) && RETIRED.get() != Some(self)
    }
}

fn retire(hwnd: Handle) {
    if let Some(identity) = IDENTITY.get().filter(|p| p.hwnd == hwnd) {
        RETIRED.set(Some(identity));
        unsafe {
            PostThreadMessageW(GetCurrentThreadId(), modal_owner::WAKE, 0, 0);
        }
    }
}

/// Destruction records the HWND generation only. Cancellation, completion
/// and resource reclamation belong to the outer message pump.
pub(super) fn drain() {
    if OPENING.get() || LAYOUT_ACTIVE.get() || DRAINING.get() {
        return;
    }
    let Some(retired) = RETIRED.get() else {
        if let Some((identity, dpi)) = PENDING_LAYOUT.take()
            && identity.alive()
        {
            layout(identity.hwnd, dpi);
        }
        return;
    };
    if DRAINING.replace(true) {
        return;
    }
    let _guard = DrainGuard;
    let taken = PANEL.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        if let Some(panel) = slot.as_mut().filter(|p| p.identity() == retired) {
            panel.request_close();
            if !panel.work_finished() {
                if REAP_TIMER.get() == 0 {
                    REAP_TIMER.set(unsafe { SetTimer(0, 0, 40, 0) });
                    if REAP_TIMER.get() == 0 {
                        unsafe {
                            PostThreadMessageW(GetCurrentThreadId(), modal_owner::WAKE, 0, 0);
                        }
                    }
                }
                return None;
            }
            Some(slot.take())
        } else {
            Some(None)
        }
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
    if PENDING_LAYOUT
        .get()
        .is_some_and(|(identity, _)| identity == retired)
    {
        PENDING_LAYOUT.set(None);
    }
    let timer = REAP_TIMER.replace(0);
    if timer != 0 {
        unsafe { KillTimer(0, timer) };
    }
    options::close();
    HANDOFF.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut()
            && slot.as_ref().is_some_and(|p| p.window == retired.hwnd)
        {
            slot.take();
        }
    });
    let owned = panel.is_some();
    if let Some(mut panel) = panel {
        if let Some(result) = panel.finish_owned_work() {
            CLOSED_WORK.with(|slot| slot.replace(Some(result)));
        }
        drop(panel);
    }
    // Standalone recognition may quit only after its actual workers joined.
    if owned && retired.owner == 0 {
        unsafe { PostQuitMessage(0) };
    }
}

pub(super) fn companion() -> Result<PathBuf> {
    let exe = std::env::current_exe()
        .map_err(|_| "Не удалось определить каталог Студии.")?
        .with_file_name("pianino-profile.exe");
    if !exe.is_file() {
        return Err("Рядом со Студией нужен проверенный pianino-profile.exe.".into());
    }
    Ok(exe)
}

pub(super) fn open(hwnd: Handle, app: &mut App) {
    if source::busy(app) {
        app.hud_error = Some("Дождитесь завершения прослушивания источника.".into());
        invalidate(hwnd);
        return;
    }
    let result = (|| {
        drain();
        if RETIRED.get().is_some() || DRAINING.get() || OPENING.get() || LAYOUT_ACTIVE.get() {
            return Err("Дождитесь завершения закрытия окна распознавания.".into());
        }
        let existing = PANEL.with(|slot| {
            slot.try_borrow()
                .map(|slot| slot.as_ref().map(|p| p.hwnd))
                .map_err(|_| "Окно распознавания занято.")
        })?;
        if let Some(window) = existing {
            unsafe {
                ShowWindow(window, 9); // Restore a minimized queue before focus.
                SetForegroundWindow(window);
            }
            return Ok(());
        }
        create_window(&[], hwnd, app.ci)?;
        Ok::<(), String>(())
    })();
    app.hud_error = result.err();
}

pub(super) fn use_managed_model(
    owner: Handle,
    choice: pianino_neon::model_package::ModelChoice,
    rollback: bool,
) -> Result<pianino_neon::model_package::ModelHistory> {
    PANEL.with(|slot| {
        let mut panel = slot
            .try_borrow_mut()
            .map_err(|_| "Окно распознавания занято.")?;
        let p = panel
            .as_mut()
            .filter(|p| p.hwnd == owner)
            .ok_or("Исходное окно распознавания закрыто.")?;
        if p.pending.is_some() || p.worker.is_some() {
            return Err("Сначала завершите фоновую команду.".into());
        }
        let receipt = choice.receipt();
        if p.engine
            .is_some_and(|selected| selected.name() != receipt.engine.name())
        {
            return Err("Модель не соответствует движку подключённой очереди.".into());
        }
        let current = path(p.hwnd, MODEL).ok();
        let session = p
            .model_history
            .choose(current.as_deref(), choice.clone(), rollback)?;
        let next = if let Some(store) = &p.model_store {
            let expected = p
                .model_snapshot
                .as_ref()
                .ok_or("Повторно откройте менеджер моделей; сохранённый выбор не подтверждён.")?;
            let engine = choice.receipt().engine;
            let snapshot = store.choose(expected, choice, rollback)?;
            let next = snapshot.history(engine).clone();
            p.model_snapshot = Some(snapshot);
            next
        } else {
            session
        };
        let selected = next.active().ok_or("Модель не подтверждена.")?;
        put(p.hwnd, MODEL, &selected.receipt().path);
        p.model_history = next.clone();
        p.proposal = None;
        p.checked_cache = None;
        notice(
            p.hwnd,
            if rollback {
                "Предыдущая модель выбрана. Запуск распознавания — отдельное действие."
            } else {
                "Проверенная модель выбрана. Запуск распознавания — отдельное действие."
            },
        );
        p.update(p.hwnd);
        Ok(next)
    })
}

pub(super) fn model_offer_relation(
    owner: Handle,
    offer: &pianino_neon::model_package::ChannelOffer,
) -> Result<pianino_neon::model_package::OfferRelation> {
    PANEL.with(|slot| {
        let panel = slot
            .try_borrow()
            .map_err(|_| "Окно распознавания занято.")?;
        let p = panel
            .as_ref()
            .filter(|p| p.hwnd == owner)
            .ok_or("Исходное окно распознавания закрыто.")?;
        if p.pending.is_some() || p.worker.is_some() {
            return Err("Сначала завершите фоновую команду.".into());
        }
        let saved = if let Some(store) = &p.model_store {
            Some(store.load()?)
        } else {
            None
        };
        let history = saved.as_ref().map(|s| s.history(offer.engine));
        // Both the current and the retained previous generation count as
        // known package identities; rollback does not authorize a silent
        // channel downgrade below the already seen compatible sequence.
        let current = p
            .model_history
            .active()
            .into_iter()
            .chain(p.model_history.previous())
            .chain(history.and_then(|h| h.active()))
            .chain(history.and_then(|h| h.previous()))
            .map(|c| c.receipt())
            .filter(|r| r.engine == offer.engine)
            .max_by_key(|r| r.sequence);
        Ok(offer.relation(current))
    })
}

pub(super) fn invoke(exe: &Path, args: &[OsString]) -> Result<String> {
    let out = Command::new(exe)
        .args(args)
        .creation_flags(0x08000000)
        .output()
        .map_err(|_| "Не удалось запустить локальный модуль Студии.")?;
    if !out.status.success() {
        let text = String::from_utf8_lossy(&out.stderr);
        let reason: String = text.trim().chars().take(240).collect();
        return Err(if reason.is_empty() {
            "Модуль отклонил операцию. Проверьте исходные данные.".into()
        } else {
            reason
        });
    }
    String::from_utf8(out.stdout).map_err(|_| "Некорректный ответ модуля.".into())
}

pub(super) fn spawn(exe: PathBuf, args: Vec<OsString>) -> Result<Work> {
    thread::Builder::new()
        .name("recognition-command".into())
        .spawn(move || invoke(&exe, &args))
        .map_err(|_| "Не удалось создать фоновую задачу.".into())
}

fn read_progress(pipe: impl Read, shared: &Mutex<Progress>) {
    let mut stream = BufReader::new(pipe);
    let mut line = Vec::with_capacity(256);
    let mut overflow = false;
    // Keep at most one 256-byte line. Even a malformed companion cannot make
    // the receiver accumulate arbitrary output. Nothing reads from the HWND.
    let read = (|| -> std::io::Result<()> {
        loop {
            let buf = stream.fill_buf()?;
            if buf.is_empty() {
                break;
            }
            let n = buf.len();
            for &byte in buf {
                if byte == b'\n' {
                    if let Ok(mut p) = shared.lock() {
                        if overflow {
                            p.invalid = true;
                        } else if let Ok(text) = std::str::from_utf8(&line) {
                            p.observe(text.trim_end_matches('\r'));
                        } else {
                            p.invalid = true;
                        }
                    }
                    line.clear();
                    overflow = false;
                } else if line.len() < 256 {
                    line.push(byte);
                } else {
                    overflow = true;
                }
            }
            stream.consume(n);
        }
        Ok(())
    })();
    if read.is_err() || overflow || !line.is_empty() {
        if let Ok(mut p) = shared.lock() {
            p.invalid = true;
        }
    }
    if read.is_err() {
        let _ = std::io::copy(&mut stream, &mut std::io::sink());
    }
}

// The private Windows job owns the inference process before its first
// instruction. Owner crash ends that entire tree. Progress stays bounded;
// durable receipts, cancellation and numerical inference remain CLI-owned.
fn spawn_worker(
    exe: PathBuf,
    args: Vec<OsString>,
    job: Job,
    engine: Engine,
    action: Action,
) -> Result<Worker> {
    let progress = Arc::new(Mutex::new(Progress::for_worker(engine, action)));
    let shared = Arc::clone(&progress);
    let stop = Arc::new(AtomicBool::new(false));
    let cancelled = Arc::clone(&stop);
    let work = thread::Builder::new()
        .name("recognition-worker".into())
        .spawn(move || {
            if cancelled.load(Ordering::Acquire) {
                return Err("Окно распознавания закрыто до запуска процесса.".into());
            }
            let mut child = super::data::process::Process::spawn(&exe, &args)
                .map_err(|_| "Не удалось запустить распознавание.")?;
            let stdout = child.stdout.take().ok_or("Нет канала прогресса.")?;
            let mut stderr = child.stderr.take().ok_or("Нет канала диагностики.")?;
            let out = thread::Builder::new()
                .name("recognition-progress".into())
                .spawn(move || read_progress(stdout, &shared));
            let err = thread::Builder::new()
                .name("recognition-diagnostics".into())
                .spawn(move || std::io::copy(&mut stderr, &mut std::io::sink()));
            let (out, err) = match (out, err) {
                (Ok(out), Ok(err)) => (out, err),
                (out, err) => {
                    let _ = child.kill();
                    drop(child);
                    if let Ok(out) = out {
                        let _ = out.join();
                    }
                    if let Ok(err) = err {
                        let _ = err.join();
                    }
                    return Err("Не удалось создать каналы фонового процесса.".into());
                }
            };
            // Observe exit first: Process closes its private job here, ending
            // descendants that could otherwise retain inherited pipe handles.
            let mut forced_stop = false;
            let status = loop {
                match child.try_wait() {
                    Ok(Some(status)) => break Ok(status),
                    Err(error) => break Err(error),
                    Ok(None) => {}
                }
                if cancelled.load(Ordering::Acquire) {
                    // Only the exact private process job is terminated. The
                    // durable recognition journal keeps its ordinary recovery
                    // state; a forced close never publishes a Ready result.
                    forced_stop = true;
                    break child.kill().and_then(|()| child.wait());
                }
                thread::sleep(Duration::from_millis(20));
            };
            if status.is_err() {
                let _ = child.kill();
            }
            drop(child);
            let out = out.join();
            let err = err.join();
            out.map_err(|_| "Поток прогресса был прерван.")?;
            err.map_err(|_| "Поток диагностики был прерван.")?
                .map_err(|_| "Диагностика процесса не дочитана.")?;
            let status = status.map_err(|_| "Не удалось дождаться процесса.")?;
            if forced_stop {
                Err("Окно распознавания закрыто; процесс остановлен. Готовность результата не подтверждена.".into())
            } else if status.success() {
                Ok(String::new())
            } else {
                Err("Процесс прерван или отклонил запуск. Обновите очередь.".into())
            }
        })
        .map_err(|_| "Не удалось создать фоновую задачу.")?;
    Ok(Worker {
        job,
        work,
        progress,
        stop,
    })
}

fn args(command: &str, root: &Path) -> Vec<OsString> {
    vec![command.into(), root.as_os_str().to_owned()]
}

fn job_args(command: &str, root: &Path, job: &Job) -> Result<Vec<OsString>> {
    let n = job.attempt.ok_or("У задачи нет опубликованной попытки.")?;
    let mut a = args(command, root);
    a.push(job.id.clone().into());
    a.push(n.to_string().into());
    Ok(a)
}

fn item(hwnd: Handle, id: usize) -> Handle {
    if RETIRED.get().is_some_and(|p| p.hwnd == hwnd) {
        return 0;
    }
    // SAFETY: all IDs belong to children of this owner-thread window.
    unsafe { GetDlgItem(hwnd, id as i32) }
}

fn put(hwnd: Handle, id: usize, value: &str) {
    let child = item(hwnd, id);
    let value = wide(value);
    // Avoid re-painting the same native text four times per second.
    // SAFETY: the local UTF-16 buffers live through the synchronous calls.
    unsafe {
        let n = GetWindowTextLengthW(child);
        if n >= 0 && n as usize + 1 == value.len() {
            let mut previous = vec![0u16; value.len()];
            if GetWindowTextW(child, previous.as_mut_ptr(), value.len() as i32) == n
                && previous == value
            {
                return;
            }
        }
        SetWindowTextW(child, value.as_ptr());
    }
}

fn field_text(hwnd: Handle, id: usize) -> Result<OsString> {
    let child = item(hwnd, id);
    // SAFETY: a local buffer with room for the trailing UTF-16 NUL.
    let n = unsafe { GetWindowTextLengthW(child) };
    if !(1..=32767).contains(&n) {
        return Err("Введите полный локальный путь.".into());
    }
    let mut buf = vec![0u16; n as usize + 1];
    let read = unsafe { GetWindowTextW(child, buf.as_mut_ptr(), n + 1) };
    if read != n {
        return Err("Путь изменился. Повторите действие.".into());
    }
    Ok(OsString::from_wide(&buf[..read as usize]))
}

fn path(hwnd: Handle, id: usize) -> Result<PathBuf> {
    let p = PathBuf::from(field_text(hwnd, id)?);
    if !p.is_absolute() {
        return Err("Укажите полный локальный путь.".into());
    }
    Ok(p)
}

fn archive_wav_target(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"))
}

fn selected_range(hwnd: Handle) -> Result<Option<Selection>> {
    let read = |id| -> Result<String> {
        let child = item(hwnd, id);
        // SAFETY: these are this panel's numeric edit controls; their UTF-16
        // text is read synchronously into a bounded local buffer.
        let n = unsafe { GetWindowTextLengthW(child) };
        if !(0..=32).contains(&n) {
            return Err("Введите границы в секундах.".into());
        }
        let mut raw = [0u16; 33];
        if unsafe { GetWindowTextW(child, raw.as_mut_ptr(), n + 1) } != n {
            return Err("Границы изменились; повторите действие.".into());
        }
        String::from_utf16(&raw[..n as usize]).map_err(|_| "Неверное время фрагмента.".into())
    };
    Ok(Selection::fields(&read(RANGE_START)?, &read(RANGE_END)?)?)
}

fn selected(hwnd: Handle) -> Option<usize> {
    let child = item(hwnd, LIST);
    if child == 0 {
        return None;
    }
    // SAFETY: LB_GETCURSEL is a read-only message with no pointer.
    usize::try_from(unsafe { SendMessageW(child, 0x188, 0, 0) }).ok()
}

fn enabled(hwnd: Handle, id: usize, value: bool) {
    let child = item(hwnd, id);
    // SAFETY: the child is owned by this UI thread.
    unsafe {
        if (IsWindowEnabled(child) != 0) != value {
            EnableWindow(child, i32::from(value));
        }
    }
}

// Read-only edit controls preserve keyboard focus, copy, and legible text
// while the root/source is locked by an active command.
fn readonly(hwnd: Handle, id: usize, value: bool) {
    let child = item(hwnd, id);
    // SAFETY: EM_SETREADONLY carries a Boolean and no pointer.
    unsafe {
        if (GetWindowLongW(child, -16) & 0x800 != 0) != value {
            SendMessageW(child, 0xcf, usize::from(value), 0);
        }
    }
}

fn notice(hwnd: Handle, text: &str) {
    put(hwnd, STATUS, text);
}

fn apply_options(window: Handle, root: Option<&Path>, options: Options) -> Result<()> {
    options.validate()?;
    PANEL.with(|slot| {
        let mut slot = slot.try_borrow_mut().map_err(|_| "Окно очереди занято.")?;
        let panel = slot
            .as_mut()
            .filter(|p| p.hwnd == window && p.root.as_deref() == root)
            .ok_or("Выбрана другая очередь. Откройте параметры заново.")?;
        if panel
            .engine
            .is_none_or(|engine| engine.name() != options.engine())
        {
            return Err("Параметры относятся к другому движку очереди.".into());
        }
        if panel.pending.is_some() {
            return Err("Дождитесь завершения проверки записи.".into());
        }
        panel.options = options;
        panel.proposal = None;
        notice(
            window,
            &format!(
                "Параметры следующей задачи: {}. Повторите проверку записи.",
                options.label()
            ),
        );
        panel.update(window);
        Ok(())
    })
}

impl Panel {
    fn handoff_pending(&self) -> bool {
        HANDOFF.with(|slot| {
            slot.try_borrow().map_or(true, |slot| {
                slot.as_ref().is_some_and(|transfer| {
                    transfer.owner == self.owner
                        && transfer.window == self.hwnd
                        && transfer.serial == self.serial
                })
            })
        })
    }

    fn accepts_transfer(&self, owner: Handle, transfer: &Transfer) -> bool {
        !self.closing
            && RETIRED.get().is_none_or(|p| p.hwnd != self.hwnd)
            && transfer.owner == owner
            && self.owner == owner
            && self.hwnd == transfer.window
            && self.serial == transfer.serial
            && self.root.as_ref() == Some(&transfer.root)
            && path(self.hwnd, ROOT).ok().as_ref() == Some(&transfer.root)
            && self.row(self.hwnd) == Some(&transfer.job)
            && self.verified.as_ref() == Some(&(transfer.job.clone(), transfer.verified.clone()))
            && self.pending.is_none()
            && self.fresh
            && (!transfer.audition || transfer.epoch == self.audition_epoch)
    }

    fn listening(&self) -> bool {
        self.listening
            .as_ref()
            .is_some_and(|item| item.player.read().0.busy())
    }

    fn audition_pending(&self) -> bool {
        self.pending.as_ref().is_some_and(|pending| {
            matches!(&pending.task, Task::Open { audition: true, epoch, .. }
                if *epoch == self.audition_epoch)
        }) || HANDOFF.with(|slot| {
            slot.try_borrow().map_or(true, |slot| {
                slot.as_ref().is_some_and(|transfer| {
                    transfer.audition
                        && transfer.window == self.hwnd
                        && transfer.epoch == self.audition_epoch
                })
            })
        })
    }

    fn audition_busy(&self) -> bool {
        self.listening() || self.audition_pending()
    }

    fn row(&self, hwnd: Handle) -> Option<&Job> {
        self.rows.get(selected(hwnd)?)
    }

    fn root(&self) -> Result<&Path> {
        self.root
            .as_deref()
            .ok_or_else(|| "Подключите отдельную очередь.".into())
    }

    fn update(&self, hwnd: Handle) {
        let handoff = self.handoff_pending();
        let idle = self.pending.is_none() && !handoff;
        let stopped = self.worker.is_none();
        let bound = self.root.is_some() && path(hwnd, ROOT).ok().as_deref() == self.root.as_deref();
        let usable = self.fresh && self.engine.is_some() && idle && bound;
        readonly(hwnd, ROOT, !(idle && stopped));
        enabled(hwnd, CONNECT, idle && stopped);
        enabled(hwnd, INIT, idle && stopped);
        enabled(hwnd, INIT_DETTATO, idle && stopped);
        enabled(hwnd, MODELS, idle && stopped);
        let engine = if bound && self.fresh {
            self.engine
        } else {
            None
        };
        put(
            hwnd,
            201,
            engine.map_or("Изолированная локальная очередь", Engine::title),
        );
        put(
            hwnd,
            203,
            engine.map_or("Путь к модели или папке моделей:", Engine::model_label),
        );
        enabled(hwnd, REFRESH, idle && bound);
        enabled(hwnd, LIST, !handoff);
        readonly(hwnd, MODEL, !(idle && stopped));
        readonly(hwnd, WAV, !(idle && stopped));
        readonly(hwnd, RANGE_START, !(idle && stopped));
        readonly(hwnd, RANGE_END, !(idle && stopped));
        readonly(hwnd, OUTPUT, !idle);
        enabled(hwnd, OPTIONS, idle && bound && self.engine.is_some());
        let empty_source = unsafe { GetWindowTextLengthW(item(hwnd, WAV)) } == 0;
        put(
            hwnd,
            PLAN,
            if empty_source {
                "Выбрать…"
            } else {
                "Проверить"
            },
        );
        enabled(hwnd, PLAN, usable && stopped);
        enabled(
            hwnd,
            ADD,
            usable
                && stopped
                && self.proposal.as_ref().is_some_and(|p| {
                    path(hwnd, WAV).ok().as_ref() == Some(&p.path)
                        && selected_range(hwnd).ok() == Some(p.selection)
                        && p.options == self.options
                }),
        );
        let row = self.row(hwnd);
        for (id, action) in [
            (RUN, Action::Run),
            (CANCEL, Action::Cancel),
            (RECOVER, Action::Recover),
            (RETRY, Action::Retry),
            (VERIFY, Action::Verify),
            (CHECK_CACHE, Action::Checkpoints),
        ] {
            enabled(
                hwnd,
                id,
                usable
                    && row.is_some_and(|j| j.allows(action, !stopped))
                    && (!action.starts_worker()
                        || !self.audition_busy() && !audio_diagnostics::busy(self.owner)),
            );
        }
        if let Some(cancel) = self.pending.as_ref().and_then(Pending::user_cancel) {
            enabled(hwnd, CANCEL, !cancel.requested());
        }
        for (id, action) in [
            (SAVE_WINDOWS, Action::RunCheckpoint),
            (RESUME, Action::Resume),
        ] {
            enabled(
                hwnd,
                id,
                usable
                    && !self.audition_busy()
                    && !audio_diagnostics::busy(self.owner)
                    && row.is_some_and(|j| j.allows(action, !stopped))
                    && self
                        .checked_cache
                        .as_ref()
                        .is_some_and(|(job, cache)| Some(job) == row && cache.allows(action)),
            );
        }
        let wav_export = path(hwnd, OUTPUT)
            .ok()
            .is_some_and(|target| archive_wav_target(&target));
        put(
            hwnd,
            EXPORT,
            if wav_export {
                "Экспорт WAV"
            } else {
                "Экспорт MIDI"
            },
        );
        enabled(
            hwnd,
            EXPORT,
            usable
                && self.verified.as_ref().is_some_and(|(j, result)| {
                    Some(j) == row
                        && (!wav_export
                            || engine == Some(Engine::Dettato)
                                && stopped
                                && !self.audition_busy()
                                && !audio_diagnostics::busy(self.owner)
                                && result.outcome.is_some())
                }),
        );
        enabled(
            hwnd,
            OPEN_STUDIO,
            self.owner != 0
                && usable
                && !HANDOFF.with(|pending| pending.borrow().is_some())
                && self
                    .verified
                    .as_ref()
                    .is_some_and(|(j, result)| Some(j) == row && result.selected().is_some()),
        );
        enabled(
            hwnd,
            LISTEN,
            self.owner != 0
                && usable
                && !HANDOFF.with(|pending| pending.borrow().is_some())
                && self.verified.as_ref().is_some_and(|(j, _)| Some(j) == row),
        );
        enabled(hwnd, STOP_LISTEN, self.audition_busy());
        let phase = self
            .listening
            .as_ref()
            .filter(|playing| Some(&playing.job) == row)
            .map(|playing| playing.player.read().0);
        put(
            hwnd,
            LISTEN,
            match phase {
                Some(Phase::Playing) => "Пауза",
                Some(Phase::Paused) => "Продолжить звук",
                _ => "Прослушать",
            },
        );
        let mut detail = match row {
            Some(j) => format!(
                "{} · попытка {} · {}",
                j.id,
                j.attempt.map_or_else(|| "—".into(), |n| n.to_string()),
                if !bound || !self.fresh {
                    "Список не подтверждён"
                } else if self.worker.as_ref().is_some_and(|active| {
                    active.job.id == j.id && active.job.attempt == j.attempt
                }) {
                    "Фоновая команда выполняется в этом окне"
                } else {
                    j.phase.label()
                },
            ),
            None => "Выберите задачу. Автозапуск выключен.".into(),
        };
        if let Some(listening) = self.listening.as_ref().filter(|p| p.player.read().0.busy()) {
            detail.push_str(&format!(
                " · звук: {} / {}",
                &listening.job.id[..8],
                listening.job.attempt.unwrap_or(0)
            ));
        }
        if usable
            && stopped
            && let Some(p) = self.proposal.as_ref().filter(|p| {
                path(hwnd, WAV).ok().as_ref() == Some(&p.path)
                    && selected_range(hwnd).ok() == Some(p.selection)
                    && p.options == self.options
            })
        {
            let a = &p.assessment;
            detail = if a.signal == 0 {
                "В выбранном фрагменте нет сигнала (точный ноль).".into()
            } else if a.mono == 0 {
                "Сведение каналов в моно полностью гасит сигнал.".into()
            } else if self.engine == Some(Engine::BasicPitch) && !matches!(a.rate, 22_050 | 44_100)
            {
                format!(
                    "Basic Pitch · {} Гц → 22 050 Гц · тип записи не определён",
                    a.rate
                )
            } else {
                format!(
                    "{} · {} Гц · тип записи не определён",
                    if self.engine == Some(Engine::BasicPitch) {
                        "Basic Pitch"
                    } else {
                        "Dettato"
                    },
                    a.rate
                )
            };
        }
        put(hwnd, DETAIL, &detail);
        let same_attempt =
            |job: &Job| row.is_some_and(|j| j.id == job.id && j.attempt == job.attempt);
        let progress = if !bound {
            Progress::default().label(false)
        } else if let Some(Pending {
            task: Task::Download { progress, .. },
            cancel,
            ..
        }) = self.pending.as_ref()
        {
            if cancel.as_ref().is_some_and(|c| c.requested()) {
                "Отмена получения исходника…".into()
            } else {
                progress.lock().map_or_else(
                    |_| "Прогресс получения не подтверждён".into(),
                    |state| state.label(),
                )
            }
        } else if let Some(w) = self.worker.as_ref().filter(|w| same_attempt(&w.job)) {
            w.progress
                .lock()
                .map_or_else(|_| "Прогресс не подтверждён".into(), |p| p.label(true))
        } else if let Some((_, p)) = self.progress.as_ref().filter(|(j, _)| same_attempt(j)) {
            p.label(false)
        } else {
            Progress::default().label(false)
        };
        put(hwnd, PROGRESS, &progress);
    }

    fn submit(&mut self, task: Task, a: Vec<OsString>) -> Result<()> {
        if self.pending.is_some() || self.handoff_pending() {
            return Err("Дождитесь ответа предыдущей команды.".into());
        }
        let (work, cancel) = if matches!(task, Task::ExportWav(_)) {
            let (work, cancel) =
                command::spawn_cooperative(self.exe.clone(), a, Duration::from_secs(600))?;
            (work, Some(cancel))
        } else {
            let (work, cancel) = command::spawn(self.exe.clone(), a, Duration::from_secs(180))?;
            (work, Some(cancel))
        };
        self.pending = Some(Pending { task, work, cancel });
        Ok(())
    }

    fn begin_plan(
        &mut self,
        hwnd: Handle,
        wav: PathBuf,
        selection: Option<Selection>,
        downloaded: Option<protocol::DownloadedSource>,
    ) -> Result<()> {
        let mut a = args("--recognition-options-plan-inspect", self.root()?);
        a.push(wav.as_os_str().to_owned());
        a.extend(
            selection
                .unwrap_or(Selection {
                    start_us: 0,
                    end_us: None,
                })
                .arguments()
                .into_iter()
                .map(Into::into),
        );
        a.push(self.options.encode().into());
        self.proposal = None;
        self.submit(Task::Plan(wav, selection, self.options, downloaded), a)?;
        notice(
            hwnd,
            "Проверяются исходник и выбранный фрагмент записи… Можно отменить.",
        );
        Ok(())
    }

    fn begin_link(
        &mut self,
        hwnd: Handle,
        url: String,
        root: PathBuf,
        selection: Option<Selection>,
    ) -> Result<()> {
        self.proposal = None;
        let (extension, packet) = crate::network::recognition_link_request(&url)?;
        let Some(target) = document::pick_recognition_audio(hwnd, self.ci, extension)? else {
            notice(hwnd, "Получение аудио не запущено.");
            return Ok(());
        };
        if self.root.as_ref() != Some(&root)
            || path(hwnd, ROOT).ok().as_ref() != Some(&root)
            || field_text(hwnd, WAV)?.to_str() != Some(url.as_str())
            || selected_range(hwnd)? != selection
        {
            return Err("Выбор изменился. Повторите проверку.".into());
        }
        if target.starts_with(&root) {
            return Err("Сохраните исходник вне служебной папки очереди.".into());
        }
        let a = vec![
            "--recognition-link-download-stdin-info".into(),
            root.as_os_str().to_owned(),
            target.as_os_str().to_owned(),
        ];
        let (work, cancel, progress) =
            command::spawn_link(self.exe.clone(), a, packet, Duration::from_secs(960))?;
        self.pending = Some(Pending {
            task: Task::Download {
                url,
                path: target,
                root,
                extension,
                selection,
                options: self.options,
                progress,
            },
            work,
            cancel: Some(cancel),
        });
        notice(hwnd, "Получение и проверка аудио по HTTPS… Можно отменить.");
        Ok(())
    }

    fn refresh(&mut self) -> Result<()> {
        let a = args("--recognition-list", self.root()?);
        self.checked_cache = None;
        self.last_poll = Instant::now();
        self.submit(Task::List, a)?;
        self.needs_refresh = false;
        Ok(())
    }

    fn replace_rows(&mut self, hwnd: Handle, rows: Vec<Job>) {
        let keep = self.row(hwnd).map(|j| j.id.clone());
        let selected = keep
            .as_ref()
            .and_then(|id| rows.iter().position(|j| &j.id == id))
            .unwrap_or(0);
        self.fresh = true;
        if self.rows != rows {
            // SAFETY: LB_ADDSTRING copies each live NUL-terminated label.
            unsafe {
                let list = item(hwnd, LIST);
                SendMessageW(list, 0x184, 0, 0);
                for j in &rows {
                    let label = format!(
                        "{}  |  №{}  |  {}",
                        j.id,
                        j.attempt.map_or_else(|| "—".into(), |n| n.to_string()),
                        j.phase.label()
                    );
                    SendMessageW(list, 0x180, 0, wide(&label).as_ptr() as isize);
                }
                if !rows.is_empty() {
                    SendMessageW(list, 0x186, selected, 0);
                }
            }
            self.rows = rows;
        }
        if self
            .verified
            .as_ref()
            .is_some_and(|(j, _)| !self.rows.contains(j))
        {
            self.verified = None;
        }
        if self
            .checked_cache
            .as_ref()
            .is_some_and(|(j, _)| !self.rows.contains(j))
        {
            self.checked_cache = None;
        }
    }

    fn dispatch(&mut self, hwnd: Handle, id: usize) -> Result<()> {
        if PREVIEW_DPI.get().is_some() {
            return Err("Стенд масштаба: операции с файлами отключены.".into());
        }
        if id == STOP_LISTEN {
            self.audition_epoch = self.audition_epoch.wrapping_add(1);
            if let Some(listening) = &mut self.listening {
                listening.player.action(2);
            }
            notice(
                hwnd,
                "Прослушивание остановлено. Распознавание продолжается независимо.",
            );
            return Ok(());
        }
        if self.pending.is_some() || self.handoff_pending() {
            if id == CANCEL
                && let Some(cancel) = self.pending.as_ref().and_then(Pending::user_cancel)
            {
                cancel.request();
                self.proposal = None;
                let wav = self
                    .pending
                    .as_ref()
                    .is_some_and(|pending| matches!(pending.task, Task::ExportWav(_)));
                notice(
                    hwnd,
                    if wav {
                        "Отмена WAV запрошена. Ожидается подтверждение…"
                    } else {
                        "Останавливается текущая операция…"
                    },
                );
                self.update(hwnd);
                return Ok(());
            }
            return Err("Предыдущая команда ещё выполняется.".into());
        }
        if id == MODELS {
            if self.worker.is_some() {
                return Err("Сначала завершите распознавание.".into());
            }
            let current = path(hwnd, MODEL).ok();
            self.model_history = self.model_history.for_path(current.as_deref());
            self.model_snapshot = None;
            let mut warning = None;
            let mut saved = pianino_neon::model_package::ModelHistory::default();
            if let Some(store) = &self.model_store {
                match store.load() {
                    Ok(snapshot) => {
                        let engine = match self.engine {
                            Some(Engine::BasicPitch) => {
                                Some(pianino_neon::model_package::Engine::BasicPitch)
                            }
                            Some(Engine::Dettato) => {
                                Some(pianino_neon::model_package::Engine::Dettato)
                            }
                            None => snapshot.last(),
                        };
                        if let Some(engine) = engine {
                            saved = snapshot.history(engine).clone();
                        }
                        self.model_snapshot = Some(snapshot);
                    }
                    Err(error) => warning = Some(error.to_owned()),
                }
            } else if !self.ci {
                warning = Some("Папка профиля недоступна; выбор действует только в сеансе.".into());
            }
            return model_manager::open(hwnd, self.model_history.clone(), saved, warning, self.ci);
        }
        if id == OPTIONS {
            return options::open(
                hwnd,
                self.root.clone(),
                self.options,
                self.verified
                    .as_ref()
                    .filter(|(job, _)| self.row(hwnd) == Some(job))
                    .and_then(|(_, verified)| verified.settings.clone()),
            );
        }
        if id == CONNECT || id == INIT || id == INIT_DETTATO {
            if self.worker.is_some() {
                return Err("Сначала завершите фоновую команду.".into());
            }
            self.root = Some(path(hwnd, ROOT)?);
            self.engine = match id {
                INIT => Some(Engine::BasicPitch),
                INIT_DETTATO => Some(Engine::Dettato),
                _ => None,
            };
            self.proposal = None;
            self.verified = None;
            self.checked_cache = None;
            self.progress = None;
            self.needs_refresh = false;
            self.replace_rows(hwnd, Vec::new());
            self.fresh = false;
            if id == INIT || id == INIT_DETTATO {
                let command = if id == INIT_DETTATO {
                    "--recognition-dettato-audio-init"
                } else {
                    "--recognition-audio-init"
                };
                let a = args(command, self.root()?);
                self.submit(Task::Change, a)?;
                notice(hwnd, "Создание отдельной очереди…");
            } else {
                self.refresh()?;
                notice(hwnd, "Чтение очереди…");
            }
            return Ok(());
        }
        if path(hwnd, ROOT).ok().as_deref() != self.root.as_deref() || self.root.is_none() {
            return Err("Изменён корень. Сначала подключите выбранную очередь.".into());
        }
        if id == REFRESH {
            return self.refresh();
        }
        if !self.fresh {
            return Err("Сначала подтвердите состояние очереди.".into());
        }
        let engine = self.engine.ok_or("Движок очереди не подтверждён.")?;
        let root = self.root()?.to_owned();
        if matches!(id, PLAN | ADD | EXPORT | OPEN_STUDIO | LISTEN) {
            if matches!(id, PLAN | ADD) && self.worker.is_some() {
                return Err("Сначала завершите фоновое распознавание.".into());
            }
            match id {
                PLAN => {
                    let selection = selected_range(hwnd)?;
                    if unsafe { GetWindowTextLengthW(item(hwnd, WAV)) } == 0 {
                        let Some(source) = document::pick_recognition_input(hwnd, self.ci)? else {
                            return Ok(());
                        };
                        if self.root.as_ref() != Some(&root)
                            || path(hwnd, ROOT).ok().as_ref() != Some(&root)
                            || selected_range(hwnd)? != selection
                            || unsafe { GetWindowTextLengthW(item(hwnd, WAV)) } != 0
                        {
                            return Err("Выбор изменился. Повторите проверку.".into());
                        }
                        put(hwnd, WAV, source.to_str().ok_or("Путь не подтверждён.")?);
                    }
                    let raw = field_text(hwnd, WAV)?;
                    if let Some(url) = raw.to_str().filter(|text| text.contains("://")) {
                        self.begin_link(hwnd, url.to_owned(), root, selection)?;
                    } else {
                        self.begin_plan(hwnd, path(hwnd, WAV)?, selection, None)?;
                    }
                }
                ADD => {
                    let wav = path(hwnd, WAV)?;
                    let proposal = self.proposal.take().ok_or("Сначала проверьте запись.")?;
                    if proposal.path != wav
                        || selected_range(hwnd)? != proposal.selection
                        || self.options != proposal.options
                    {
                        return Err(
                            "Путь, фрагмент или параметры изменились. Повторите проверку записи."
                                .into(),
                        );
                    }
                    let mut a = args("--recognition-options-add", &root);
                    a.push(proposal.hash[..32].into());
                    a.push(wav.into_os_string());
                    a.push(proposal.hash.into());
                    a.extend(
                        proposal
                            .selection
                            .unwrap_or(Selection {
                                start_us: 0,
                                end_us: None,
                            })
                            .arguments()
                            .into_iter()
                            .map(Into::into),
                    );
                    a.push(proposal.options.encode().into());
                    self.submit(Task::SourceAdd, a)?;
                    notice(hwnd, "Готовится подтверждённая запись… Можно отменить.");
                }
                EXPORT => {
                    let job = self.row(hwnd).cloned().ok_or("Выберите задачу.")?;
                    let (checked, verified) =
                        self.verified.clone().ok_or("Проверьте результат.")?;
                    if checked != job {
                        return Err("Выбрана другая попытка. Повторите проверку.".into());
                    }
                    let target = path(hwnd, OUTPUT)?;
                    if archive_wav_target(&target) {
                        if engine != Engine::Dettato
                            || self.worker.is_some()
                            || self.audition_busy()
                            || audio_diagnostics::busy(self.owner)
                        {
                            return Err("Для WAV выберите готовый Dettato и завершите другие звуковые задачи.".into());
                        }
                        let outcome = verified
                            .outcome
                            .as_ref()
                            .ok_or("Проверьте полную квитанцию MIDI.")?;
                        let n = job.attempt.ok_or("Нет проверенной попытки.")?;
                        let expected = format!(
                            "status=exported-wav\njob={}\nattempt={n}\nresult.sha256={}\nreceipt.sha256={outcome}\ntone=classic\nrender=full-midi\nencoding=pcm16-stereo-44100\ninput-audio=excluded\nactivation=none\n",
                            job.id, verified.digest
                        );
                        let mut a =
                            job_args("--recognition-export-wav-verified-cancellable", &root, &job)?;
                        a.push(verified.digest.into());
                        a.push(target.into_os_string());
                        a.push("classic".into());
                        a.push(outcome.clone().into());
                        self.submit(Task::ExportWav(expected), a)?;
                        notice(
                            hwnd,
                            "Экспорт полного MIDI в WAV · Classic · без запуска звука…",
                        );
                        return Ok(());
                    }
                    let mut a = job_args("--recognition-export-result", &root, &job)?;
                    a.push(verified.digest.clone().into());
                    a.push(target.as_os_str().to_owned());
                    if let Some(outcome) = &verified.outcome {
                        a.push(outcome.into());
                    }
                    let exe = self.exe.clone();
                    let (work, cancel) =
                        command::spawn_operation("recognition-export", move |stop| {
                            let result = command::run(
                                &exe,
                                &a,
                                stop,
                                Duration::from_secs(180),
                                16 * 1024 * 1024,
                                256 * 1024,
                            )?;
                            let receipt = protocol::hash(&result, "receipt.sha256")?;
                            if verified
                                .outcome
                                .as_ref()
                                .is_some_and(|expected| *expected != receipt)
                            {
                                return Err("Квитанция отделённого экспорта изменилась.".into());
                            }
                            let mut check = args("--recognition-check-export", &target);
                            check.push(receipt.into());
                            let readback = command::run(
                                &exe,
                                &check,
                                stop,
                                Duration::from_secs(180),
                                16 * 1024 * 1024,
                                256 * 1024,
                            )?;
                            if !readback.lines().any(|l| l == "status=verified-export")
                                || protocol::hash(&readback, "result.sha256")? != verified.digest
                            {
                                return Err("Проверка отделённого экспорта не подтверждена.".into());
                            }
                            Ok(readback)
                        })?;
                    self.pending = Some(Pending {
                        task: Task::Export,
                        work,
                        cancel: Some(cancel),
                    });
                    notice(hwnd, "Экспорт MIDI и независимая проверка…");
                }
                OPEN_STUDIO | LISTEN => {
                    if self.owner == 0 || HANDOFF.with(|pending| pending.borrow().is_some()) {
                        return Err("Откройте очередь из главного окна Студии.".into());
                    }
                    let job = self.row(hwnd).cloned().ok_or("Выберите задачу.")?;
                    let (checked, verified) =
                        self.verified.clone().ok_or("Проверьте результат.")?;
                    if checked != job {
                        return Err("Выбрана другая попытка. Повторите проверку.".into());
                    }
                    if id == OPEN_STUDIO && verified.selected().is_none() {
                        return Err(verified
                            .studio_notice()
                            .unwrap_or_else(|| "Партия для Студии недоступна.".into()));
                    }
                    if id == LISTEN
                        && let Some(listening) = self
                            .listening
                            .as_mut()
                            .filter(|p| p.root == root && p.job == job && p.verified == verified)
                    {
                        let phase = listening.player.read().0;
                        if phase == Phase::Playing {
                            listening.player.action(1);
                            return Ok(());
                        }
                        // Resume/restart returns through the owner admission
                        // check. Another preview may have started while this
                        // one was paused or stopped; it must never mix silently.
                    }
                    let mut a = job_args(
                        if id == LISTEN {
                            "--recognition-stage-audition"
                        } else {
                            "--recognition-stage-result"
                        },
                        &root,
                        &job,
                    )?;
                    a.push(verified.digest.clone().into());
                    if let Some(outcome) = &verified.outcome {
                        a.push(outcome.into());
                    }
                    self.submit(
                        Task::Open {
                            root,
                            job,
                            verified,
                            audition: id == LISTEN,
                            epoch: self.audition_epoch,
                        },
                        a,
                    )?;
                    notice(
                        hwnd,
                        if id == LISTEN {
                            "Подготовка проверенного MIDI для прослушивания…"
                        } else {
                            "Подготовка проверенного MIDI для Студии…"
                        },
                    );
                }
                _ => unreachable!(),
            }
            return Ok(());
        }
        let action = match id {
            RUN => Action::Run,
            CHECK_CACHE => Action::Checkpoints,
            SAVE_WINDOWS => Action::RunCheckpoint,
            RESUME => Action::Resume,
            CANCEL => Action::Cancel,
            RECOVER => Action::Recover,
            RETRY => Action::Retry,
            VERIFY => Action::Verify,
            _ => return Ok(()),
        };
        let job = self.row(hwnd).cloned().ok_or("Выберите задачу.")?;
        if !job.allows(action, self.worker.is_some()) {
            return Err("Действие недоступно для текущей попытки.".into());
        }
        if matches!(action, Action::RunCheckpoint | Action::Resume)
            && !self
                .checked_cache
                .as_ref()
                .is_some_and(|(checked, cache)| checked == &job && cache.allows(action))
        {
            return Err("Сначала проверьте контрольные точки выбранной задачи.".into());
        }
        let mut a = job_args(action.command(engine), &root, &job)?;
        if action.starts_worker() {
            if self.audition_busy() {
                return Err(
                    "Завершите прослушивание готового результата перед новой тяжёлой задачей."
                        .into(),
                );
            }
            if audio_diagnostics::busy(self.owner) {
                return Err("Сначала завершите захват или анализ звука.".into());
            }
            a.push(path(hwnd, MODEL)?.into_os_string());
            self.progress = None;
            self.checked_cache = None;
            self.worker = Some(spawn_worker(self.exe.clone(), a, job, engine, action)?);
            self.last_poll = Instant::now();
            notice(
                hwnd,
                match action {
                    Action::RunCheckpoint if engine == Engine::Dettato => {
                        "Запуск с сохранением сегментов. Можно отменить."
                    }
                    Action::RunCheckpoint => "Запуск с сохранением окон. Можно отменить.",
                    Action::Resume => "Продолжение после проверки кэша. Можно отменить.",
                    _ => "Распознавание с нуля. Можно отменить.",
                },
            );
        } else {
            let task = if action == Action::Verify {
                self.verified = None;
                Task::Verify(job)
            } else if action == Action::Checkpoints {
                self.checked_cache = None;
                Task::Checkpoints(job)
            } else {
                Task::Change
            };
            self.submit(task, a)?;
            notice(hwnd, "Команда выполняется…");
        }
        Ok(())
    }

    fn tick(&mut self, hwnd: Handle) {
        if FOCUS_PAUSE.replace(false)
            && let Some(listening) = &mut self.listening
        {
            listening.player.pause_for_focus();
        }
        if self.pending.as_ref().is_some_and(|p| p.work.is_finished()) {
            let pending = self.pending.take().expect("finished");
            let cancel_requested = pending.cancel.as_ref().is_some_and(|c| c.requested());
            let result = pending
                .work
                .join()
                .unwrap_or_else(|_| Err("Фоновая команда прервана.".into()));
            match (pending.task, result) {
                (Task::List, Ok(text)) => match protocol::parse(&text) {
                    Ok((engine, rows)) if self.engine.is_none_or(|old| old == engine) => {
                        self.engine = Some(engine);
                        if self.options.engine() != engine.name() {
                            self.options =
                                Options::for_engine(engine.name()).expect("known engine");
                        }
                        self.replace_rows(hwnd, rows);
                        if self.worker.is_none() {
                            notice(hwnd, "Очередь обновлена. Автозапуск выключен.");
                        }
                    }
                    Ok(_) => {
                        self.fresh = false;
                        self.proposal = None;
                        self.checked_cache = None;
                        self.verified = None;
                        notice(hwnd, "Движок очереди изменился. Подключите её заново.");
                    }
                    Err(err) => {
                        self.fresh = false;
                        notice(hwnd, err);
                    }
                },
                (Task::List, Err(err)) => {
                    self.fresh = false;
                    notice(hwnd, &err);
                }
                (
                    Task::Download {
                        url,
                        path: target,
                        root,
                        extension,
                        selection,
                        options,
                        ..
                    },
                    Ok(text),
                ) => {
                    self.proposal = None;
                    let result = (|| {
                        let (downloaded, geometry) =
                            protocol::DownloadedSource::parse_with_info(&text, extension)?;
                        if self.root.as_ref() != Some(&root)
                            || path(hwnd, ROOT).ok().as_ref() != Some(&root)
                            || field_text(hwnd, WAV)?.to_str() != Some(url.as_str())
                            || selected_range(hwnd)? != selection
                            || self.options != options
                        {
                            return Err(
                                "Исходник сохранён, но выбор изменился. Откройте файл явно.".into(),
                            );
                        }
                        put(hwnd, WAV, target.to_str().ok_or("Путь не подтверждён.")?);
                        if cancel_requested {
                            notice(hwnd, "Исходник успел сохраниться. Проверка не запущена.");
                        } else if geometry.selection(selection).is_err() {
                            notice(
                                hwnd,
                                &format!(
                                    "Исходник сохранён · длительность {} · {} Гц. Выберите непустой участок до 30 минут и нажмите «Проверить».",
                                    geometry.duration_label(),
                                    geometry.rate
                                ),
                            );
                        } else {
                            self.begin_plan(hwnd, target, selection, Some(downloaded))?;
                        }
                        Ok::<(), String>(())
                    })();
                    if let Err(error) = result {
                        notice(hwnd, &error);
                    }
                }
                (Task::Download { .. }, Err(error)) => {
                    self.proposal = None;
                    notice(hwnd, &error);
                }
                (Task::Plan(_, _, _, _), Err(error)) => {
                    self.proposal = None;
                    notice(hwnd, &error);
                }
                (Task::Plan(source_path, selection, options, downloaded), Ok(text)) => {
                    if cancel_requested
                        || self.root.as_ref() != path(hwnd, ROOT).ok().as_ref()
                        || path(hwnd, WAV).ok().as_ref() != Some(&source_path)
                        || selected_range(hwnd).ok() != Some(selection)
                        || self.options != options
                    {
                        self.proposal = None;
                        notice(
                            hwnd,
                            "Проверка отменена или выбор изменился. Повторите проверку явно.",
                        );
                        self.update(hwnd);
                        return;
                    }
                    let result = self.engine.and_then(|engine| {
                        protocol::inspected_plan(
                            &text,
                            engine,
                            selection.unwrap_or(Selection {
                                start_us: 0,
                                end_us: None,
                            }),
                            options,
                        )
                        .ok()
                    });
                    match result {
                        Some((plan, hash, assessment)) => {
                            if downloaded
                                .as_ref()
                                .is_some_and(|source| !source.matches_plan(plan))
                            {
                                self.proposal = None;
                                notice(hwnd, "Полученный файл изменился. Повторите проверку явно.");
                                self.update(hwnd);
                                return;
                            }
                            let label = if selection.is_some() {
                                "Фрагмент записи проверен"
                            } else {
                                "Запись проверена"
                            };
                            notice(hwnd, &format!("{label} · SHA-256: {hash}"));
                            self.proposal = Some(Proposal {
                                path: source_path,
                                hash,
                                selection,
                                options,
                                assessment,
                            });
                        }
                        None => notice(hwnd, "План записи или анализ входа не подтверждён."),
                    }
                }
                (Task::Verify(job), Ok(text)) => match self
                    .engine
                    .and_then(|engine| VerifiedResult::parse(&text, engine).ok())
                {
                    Some(verified) => {
                        let text = verified.studio_notice().unwrap_or_else(|| {
                            format!("MIDI проверен · SHA-256: {}", verified.digest)
                        });
                        notice(hwnd, &text);
                        self.verified = Some((job, verified));
                    }
                    _ => notice(hwnd, "Результат не подтверждён."),
                },
                (Task::Checkpoints(job), Ok(text)) => {
                    match self.engine.and_then(|engine| {
                        Cache::parse(&text, engine)
                            .ok()
                            .map(|cache| (engine, cache))
                    }) {
                        Some((engine, cache)) if self.rows.contains(&job) => {
                            notice(hwnd, &cache.label(engine));
                            self.checked_cache = Some((job, cache));
                        }
                        _ => notice(hwnd, "Контрольные точки не подтверждены."),
                    }
                }
                (Task::Checkpoints(_), Err(_)) => {
                    self.checked_cache = None;
                    notice(
                        hwnd,
                        "Контрольные точки недоступны или повреждены. Обычный запуск сохранён.",
                    );
                }
                (Task::ExportWav(_), Err(error)) if error == pianino_preview::wav::CANCELLED => {
                    notice(hwnd, "Экспорт WAV отменён до публикации. Можно повторить.");
                }
                (Task::ExportWav(expected), Ok(text)) => {
                    let pcm = text
                        .strip_prefix(&expected)
                        .and_then(|tail| {
                            tail.strip_suffix("readback=verified-before-publication\n")
                        })
                        .and_then(|receipt| {
                            pianino_preview::wav::ArchivePcm::parse_lines(receipt).ok()
                        });
                    if let Some(pcm) = pcm {
                        notice(
                            hwnd,
                            &format!(
                                "WAV сохранён: проверен · полный MIDI · стерео 44,1 кГц · {:.2} с.",
                                pcm.frames as f64 / 44_100.
                            ),
                        );
                    } else {
                        self.fresh = false;
                        notice(
                            hwnd,
                            "Квитанция WAV не подтверждена. Проверьте указанный файл.",
                        );
                    }
                }
                (Task::Export, Ok(_)) => {
                    notice(
                        hwnd,
                        "Экспорт проверен. MIDI сохранён, воспроизведение не запущено.",
                    );
                }
                (
                    Task::Open {
                        root,
                        job,
                        verified,
                        audition,
                        epoch,
                    },
                    Ok(text),
                ) => {
                    let result = (|| {
                        if self.root.as_ref() != Some(&root)
                            || self.row(hwnd) != Some(&job)
                            || self.verified.as_ref() != Some(&(job.clone(), verified.clone()))
                            || path(hwnd, ROOT).ok().as_ref() != Some(&root)
                            || audition && self.audition_epoch != epoch
                        {
                            return Err("Выбор изменился. Повторите открытие результата.".into());
                        }
                        let (selected_path, digest) = if audition {
                            let staged = protocol::AuditionResult::parse(&text, &job, &verified)?;
                            (staged.directory(&root).join(staged.filename), staged.digest)
                        } else {
                            let staged = protocol::StagedResult::parse(&text, &job, &verified)?;
                            (
                                staged.working_directory(&root).join(staged.filename),
                                staged.digest,
                            )
                        };
                        let transfer = Transfer {
                            owner: self.owner,
                            window: hwnd,
                            serial: self.serial,
                            path: selected_path,
                            digest,
                            root,
                            job,
                            verified,
                            audition,
                            epoch,
                        };
                        HANDOFF.with(|pending| pending.replace(Some(transfer)));
                        // No pointer, path or data is accepted from a message.
                        if unsafe { PostMessageW(self.owner, TRANSFER, 0, 0) } == 0 {
                            HANDOFF.with(|pending| pending.take());
                            return Err("Главное окно Студии недоступно.".into());
                        }
                        Ok::<(), String>(())
                    })();
                    if let Err(error) = result {
                        notice(hwnd, &error);
                    }
                }
                (Task::Change | Task::SourceAdd, Ok(_)) => {
                    self.fresh = false;
                    notice(hwnd, "Команда принята. Обновляется состояние.");
                    if let Err(err) = self.refresh() {
                        notice(hwnd, &err);
                    }
                }
                (_, Err(err)) => {
                    self.fresh = false;
                    notice(hwnd, &err);
                }
            }
        }
        // Publishing a verified transfer and its owner's acceptance are one
        // UI transaction. A due listing (or another worker's terminal reply)
        // must not make pending/fresh change between PostMessage and receive.
        // Stop still invalidates the audition epoch; all receiver checks stay
        // intact. The next timer resumes background work after consumption.
        if self.handoff_pending() {
            self.update(hwnd);
            return;
        }
        if self.worker.as_ref().is_some_and(|w| w.work.is_finished()) {
            let w = self.worker.take().expect("finished");
            let result = w
                .work
                .join()
                .unwrap_or_else(|_| Err("Фоновое распознавание прервано.".into()));
            let progress = w.progress.lock().map_or(
                Progress {
                    invalid: true,
                    ..Progress::default()
                },
                |p| *p,
            );
            self.progress = Some((w.job, progress));
            self.fresh = false;
            match result {
                Ok(_) => notice(hwnd, "Фоновая команда завершена. Проверьте статус задачи."),
                Err(err) => notice(hwnd, &err),
            }
            // An in-flight listing can precede the terminal receipt. Require
            // another listing after it completes, rather than trust its age.
            self.needs_refresh = true;
            self.last_poll = Instant::now() - Duration::from_secs(2);
        }
        if self.root.is_some()
            && self.pending.is_none()
            && (self.worker.is_some() || self.needs_refresh)
            && self.last_poll.elapsed() >= Duration::from_secs(1)
        {
            if let Err(err) = self.refresh() {
                self.needs_refresh = false;
                notice(hwnd, &err);
            }
        }
        self.update(hwnd);
    }
}

// The controls have stable IDs used by the owned Windows integration test.
struct Control {
    id: usize,
    class: &'static str,
    label: &'static str,
    style: u32,
    rect: [i32; 4],
}
const BASE: u32 = 0x50000000; // WS_CHILD | WS_VISIBLE
const TAB: u32 = 0x00010000;
const EDIT: u32 = TAB | 0x00800000 | 0x0080;
const BUTTON: u32 = TAB | 0xb; // BS_OWNERDRAW; native button semantics
const LIST_STYLE: u32 = TAB | 0x00800000 | 0x00200000 | 0x0101;

fn controls() -> [Control; 38] {
    let c = |id, class, label, style, rect| Control {
        id,
        class,
        label,
        style,
        rect,
    };
    [
        c(
            201,
            "STATIC",
            "Изолированная локальная очередь",
            0,
            [16, 12, 474, 24],
        ),
        c(
            INIT_DETTATO,
            "BUTTON",
            "Создать Dettato (эксп.)",
            BUTTON,
            [500, 10, 248, 26],
        ),
        c(
            202,
            "STATIC",
            "Корень очереди (отдельная папка):",
            0,
            [16, 37, 732, 22],
        ),
        c(ROOT, "EDIT", "", EDIT, [16, 60, 490, 26]),
        c(CONNECT, "BUTTON", "Подключить", BUTTON, [516, 60, 110, 26]),
        c(INIT, "BUTTON", "Создать BP", BUTTON, [636, 60, 112, 26]),
        c(
            203,
            "STATIC",
            "Путь к модели или папке моделей:",
            0,
            [16, 90, 732, 23],
        ),
        c(MODEL, "EDIT", "", EDIT, [16, 114, 610, 26]),
        c(MODELS, "BUTTON", "Модели…", BUTTON, [636, 114, 112, 26]),
        c(
            204,
            "STATIC",
            "Аудио/видео: файл или HTTPS (WAV/MP3/FLAC/OGG/M4A/MP4):",
            0,
            [16, 144, 732, 23],
        ),
        c(WAV, "EDIT", "", EDIT, [16, 168, 490, 26]),
        c(PLAN, "BUTTON", "Проверить", BUTTON, [516, 168, 110, 26]),
        c(ADD, "BUTTON", "Добавить", BUTTON, [636, 168, 112, 26]),
        c(206, "STATIC", "От, с:", 0, [16, 204, 45, 22]),
        c(RANGE_START, "EDIT", "", EDIT, [64, 200, 120, 26]),
        c(207, "STATIC", "До, с:", 0, [196, 204, 45, 22]),
        c(RANGE_END, "EDIT", "", EDIT, [244, 200, 120, 26]),
        c(208, "STATIC", "Пусто — вся запись", 0, [380, 204, 210, 22]),
        c(OPTIONS, "BUTTON", "Параметры…", BUTTON, [606, 200, 142, 26]),
        c(LIST, "LISTBOX", "", LIST_STYLE, [16, 238, 732, 78]),
        c(
            CHECK_CACHE,
            "BUTTON",
            "Проверить контрольные точки",
            BUTTON,
            [16, 324, 238, 30],
        ),
        c(
            SAVE_WINDOWS,
            "BUTTON",
            "Запуск с сохранением",
            BUTTON,
            [263, 324, 238, 30],
        ),
        c(
            RESUME,
            "BUTTON",
            "Продолжить из кэша",
            BUTTON,
            [510, 324, 238, 30],
        ),
        c(REFRESH, "BUTTON", "Обновить", BUTTON, [16, 362, 100, 30]),
        c(RUN, "BUTTON", "С нуля", BUTTON, [126, 362, 100, 30]),
        c(CANCEL, "BUTTON", "Отменить", BUTTON, [236, 362, 100, 30]),
        c(
            RECOVER,
            "BUTTON",
            "Восстановить",
            BUTTON,
            [346, 362, 130, 30],
        ),
        c(RETRY, "BUTTON", "Повторить", BUTTON, [486, 362, 110, 30]),
        c(
            VERIFY,
            "BUTTON",
            "Проверить MIDI",
            BUTTON,
            [606, 362, 142, 30],
        ),
        c(
            205,
            "STATIC",
            "Новая папка MIDI или файл WAV (Classic):",
            0,
            [16, 397, 450, 23],
        ),
        c(LISTEN, "BUTTON", "Прослушать", BUTTON, [476, 393, 142, 26]),
        c(
            STOP_LISTEN,
            "BUTTON",
            "Стоп звука",
            BUTTON,
            [628, 393, 120, 26],
        ),
        c(OUTPUT, "EDIT", "", EDIT, [16, 421, 450, 26]),
        c(
            EXPORT,
            "BUTTON",
            "Экспорт MIDI",
            BUTTON,
            [476, 421, 120, 26],
        ),
        c(
            OPEN_STUDIO,
            "BUTTON",
            "В Студию",
            BUTTON,
            [606, 421, 142, 26],
        ),
        c(DETAIL, "STATIC", "", 0, [16, 458, 732, 22]),
        c(PROGRESS, "STATIC", "", 0, [16, 482, 732, 22]),
        c(
            STATUS,
            "STATIC",
            "Подключите или создайте отдельную очередь.",
            0,
            [16, 508, 732, 48],
        ),
    ]
}

fn scale(v: i32, dpi: u32) -> i32 {
    v * dpi as i32 / 96
}

const WINDOW_STYLE: u32 = 0x00ca0000;
const WINDOW_EX: u32 = 0x10000;

fn native_window(owner: Handle, module: Handle, class: &[u16], title: &[u16]) -> Handle {
    // Both callers supply live NUL-terminated wide strings. Hosted panels
    // have the same real Win32 owner as their transfer route; standalone
    // launch deliberately retains owner 0.
    unsafe {
        CreateWindowExW(
            WINDOW_EX,
            class.as_ptr(),
            title.as_ptr(),
            WINDOW_STYLE,
            i32::MIN,
            i32::MIN,
            780,
            580,
            owner,
            0,
            module,
            0,
        )
    }
}

#[repr(C)]
struct MonitorInfo {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

#[repr(C)]
struct MinMaxInfo {
    reserved: [i32; 2],
    max_size: [i32; 2],
    max_position: [i32; 2],
    min_track_size: [i32; 2],
    max_track_size: [i32; 2],
}

fn work_area(hwnd: Handle) -> Option<Rect> {
    let mut info = MonitorInfo {
        size: size_of::<MonitorInfo>() as u32,
        monitor: Rect::default(),
        work: Rect::default(),
        flags: 0,
    };
    // SAFETY: MonitorFromWindow selects the nearest monitor and
    // GetMonitorInfoW fills only the supplied MONITORINFO.
    unsafe {
        let monitor = MonitorFromWindow(hwnd, 2);
        (monitor != 0 && GetMonitorInfoW(monitor, &mut info) != 0).then_some(info.work)
    }
}

fn resize_client(hwnd: Handle, os_dpi: u32) -> u32 {
    let mut frame = Rect::default();
    // SAFETY: AdjustWindowRectExForDpi mutates only this owned RECT.
    if unsafe { AdjustWindowRectExForDpi(&mut frame, WINDOW_STYLE, 0, WINDOW_EX, os_dpi) } == 0 {
        return os_dpi;
    }
    let work = work_area(hwnd);
    let preview = PREVIEW_DPI.get();
    let dpi = preview.unwrap_or_else(|| {
        work.map_or(os_dpi, |w| {
            protocol::fit_dpi(
                os_dpi,
                w.r - w.l - (frame.r - frame.l) - 8,
                w.b - w.t - (frame.b - frame.t) - 8,
            )
        })
    });
    let width = scale(protocol::CLIENT_WIDTH, dpi) + frame.r - frame.l;
    let height = scale(protocol::CLIENT_HEIGHT, dpi) + frame.b - frame.t;
    // Native windows are kept inside the current monitor's work area.
    // The explicit, read-only layout preview can exceed the physical
    // display, so that CI may check 120/144-DPI geometry independently.
    unsafe {
        let mut pos = Rect::default();
        if let Some(w) = work.filter(|_| preview.is_none())
            && GetWindowRect(hwnd, &mut pos) != 0
        {
            let x = pos.l.clamp(w.l, (w.r - width).max(w.l));
            let y = pos.t.clamp(w.t, (w.b - height).max(w.t));
            SetWindowPos(hwnd, 0, x, y, width, height, 0x14);
        } else {
            SetWindowPos(hwnd, 0, 0, 0, width, height, 0x16);
        }
    }
    dpi
}

fn layout(hwnd: Handle, dpi: u32) {
    let Some(identity) = IDENTITY.get().filter(|p| p.hwnd == hwnd && p.alive()) else {
        return;
    };
    if LAYOUT_ACTIVE.get() || PANEL.with(|slot| slot.try_borrow_mut().is_err()) {
        PENDING_LAYOUT.set(Some((identity, dpi)));
        unsafe { PostThreadMessageW(GetCurrentThreadId(), modal_owner::WAKE, 0, 0) };
        return;
    }
    struct LayoutGuard;
    impl Drop for LayoutGuard {
        fn drop(&mut self) {
            LAYOUT_ACTIVE.set(false);
        }
    }
    LAYOUT_ACTIVE.set(true);
    let _guard = LayoutGuard;
    PENDING_LAYOUT.set(None);
    // Segoe UI follows the monitor's DPI rather than retaining a tiny stock
    // font after a DPI transition. All child controls share one owned HFONT.
    let font = unsafe {
        CreateFontW(
            -scale(14, dpi),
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
    for c in controls() {
        if !identity.alive() {
            break;
        }
        let [x, y, w, h] = c.rect.map(|v| scale(v, dpi));
        // SAFETY: only children of the current owner-thread window.
        unsafe {
            MoveWindow(item(hwnd, c.id), x, y, w, h, 1);
        }
        if !identity.alive() {
            break;
        }
        unsafe {
            SendMessageW(
                item(hwnd, c.id),
                0x30,
                if font == 0 { GetStockObject(17) } else { font },
                1,
            );
        }
    }
    let adopted = PANEL.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        slot.as_mut()
            .filter(|p| p.identity() == identity && identity.alive())
            .map(|p| std::mem::replace(&mut p.font, font))
    });
    // A synchronous child message can destroy the queue during layout.
    // An unadopted font still belongs to this invocation, not to a new HWND.
    let discard = adopted.unwrap_or(font);
    if discard != 0 {
        unsafe { DeleteObject(discard) };
    }
}

extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if RETIRED.get().is_some_and(|p| p.hwnd == hwnd) && !matches!(msg, 0x2 | 0x82) {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    }
    if let Some(result) = theme::message(hwnd, msg, wp, lp) {
        return result;
    }
    match msg {
        0x24 if PREVIEW_DPI.get().is_some() && lp != 0 => {
            // WM_GETMINMAXINFO: the read-only layout preview is allowed to
            // exceed the runner's display. Otherwise Windows can clamp the
            // outer window before the 144-DPI children are positioned.
            // SAFETY: Win32 supplies a writable MINMAXINFO for this message.
            let info = unsafe { &mut *(lp as *mut MinMaxInfo) };
            let dpi = PREVIEW_DPI.get().unwrap_or(96);
            let mut frame = Rect::default();
            let os_dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
            if unsafe { AdjustWindowRectExForDpi(&mut frame, WINDOW_STYLE, 0, WINDOW_EX, os_dpi) }
                != 0
            {
                let width = scale(protocol::CLIENT_WIDTH, dpi) + frame.r - frame.l;
                let height = scale(protocol::CLIENT_HEIGHT, dpi) + frame.b - frame.t;
                info.max_track_size[0] = info.max_track_size[0].max(width);
                info.max_track_size[1] = info.max_track_size[1].max(height);
            }
            return 0;
        }
        0x111 => {
            if RETIRED.get().is_some_and(|p| p.hwnd == hwnd) {
                return 0;
            }
            let id = wp & 0xffff;
            let code = (wp >> 16) & 0xffff;
            let button = code == 0
                && matches!(
                    id,
                    CONNECT
                        | INIT
                        | INIT_DETTATO
                        | MODELS
                        | OPTIONS
                        | LISTEN
                        | STOP_LISTEN
                        | PLAN
                        | ADD
                        | REFRESH
                        | RUN
                        | CANCEL
                        | RECOVER
                        | RETRY
                        | VERIFY
                        | EXPORT
                        | OPEN_STUDIO
                        | CHECK_CACHE
                        | SAVE_WINDOWS
                        | RESUME
                );
            let edit = code == 0x300
                && matches!(id, ROOT | MODEL | WAV | OUTPUT | RANGE_START | RANGE_END);
            if button || edit || id == LIST && code == 1 {
                PANEL.with(|slot| {
                    if let Ok(mut slot) = slot.try_borrow_mut()
                        && let Some(p) = slot.as_mut().filter(|p| p.hwnd == hwnd)
                    {
                        if edit && id == MODEL {
                            let current = path(hwnd, MODEL).ok();
                            p.model_history = p.model_history.for_path(current.as_deref());
                        }
                        if button && let Err(err) = p.dispatch(hwnd, id) {
                            notice(hwnd, &err);
                        }
                        p.update(hwnd);
                    }
                });
                return 0;
            }
        }
        0x113 if wp == 1 => {
            if RETIRED.get().is_some_and(|p| p.hwnd == hwnd) {
                return 0;
            }
            PANEL.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut()
                    && let Some(p) = slot.as_mut().filter(|p| p.hwnd == hwnd)
                {
                    p.tick(hwnd);
                }
            });
            return 0;
        }
        0x1c if wp == 0 => {
            FOCUS_PAUSE.set(true);
            PANEL.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some(listening) = slot.as_mut().and_then(|p| p.listening.as_mut()) {
                        listening.player.pause_for_focus();
                    }
                    FOCUS_PAUSE.set(false);
                }
            });
        }
        0x2e0 if lp != 0 => {
            // SAFETY: WM_DPICHANGED provides a live RECT for this dispatch.
            let r = unsafe { &*(lp as *const Rect) };
            unsafe { SetWindowPos(hwnd, 0, r.l, r.t, r.r - r.l, r.b - r.t, 0x14) };
            let dpi = resize_client(hwnd, (wp & 0xffff) as u32);
            layout(hwnd, dpi);
            return 0;
        }
        0x10 => {
            if PANEL.with(|slot| slot.try_borrow().is_err()) {
                return 0;
            }
            if !model_manager::close_guard() {
                notice(hwnd, "Дождитесь завершения операции с моделями.");
                return 0;
            }
            PANEL.with(|slot| {
                if let Some(cancel) = slot
                    .borrow()
                    .as_ref()
                    .and_then(|p| p.pending.as_ref())
                    .and_then(|p| p.cancel.as_ref())
                {
                    cancel.request();
                }
            });
            let busy = PANEL.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .is_some_and(|p| p.worker.is_some() || p.pending.is_some())
            });
            if busy {
                notice(
                    hwnd,
                    "Дождитесь команды или отмените распознавание перед закрытием.",
                );
            } else {
                // SAFETY: WM_CLOSE belongs to this top-level window.
                model_manager::close_all();
                options::close();
                unsafe { DestroyWindow(hwnd) };
            }
            return 0;
        }
        0x2 => {
            unsafe { KillTimer(hwnd, 1) };
            retire(hwnd);
            return 0;
        }
        0x82 => {
            retire(hwnd);
        }
        AUDITION_METRIC => {
            return PANEL.with(|slot| {
                slot.try_borrow()
                    .ok()
                    .and_then(|slot| {
                        slot.as_ref().filter(|p| p.ci).map(|p| match wp {
                            1 => p
                                .listening
                                .as_ref()
                                .map_or(-1, |s| s.player.read().0 as isize),
                            2 => p
                                .listening
                                .as_ref()
                                .map_or(0, |s| s.player.read().1 as isize),
                            3 => isize::from(p.worker.is_some()),
                            _ => -1,
                        })
                    })
                    .unwrap_or(-1)
            });
        }
        _ => {}
    }
    // SAFETY: forward untouched Win32 message parameters.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

pub(super) fn launch(values: &[OsString]) -> Result<()> {
    // Unlike closing one modeless window, leaving this message loop must join
    // the queue's command and inference owners before main can return or exit.
    // This guard also runs when GetMessage fails after work has started.
    struct QueueOwner;
    impl Drop for QueueOwner {
        fn drop(&mut self) {
            model_manager::shutdown();
            shutdown();
        }
    }
    let _owner = QueueOwner;
    let ci = matches!(values, [flag] if flag == "--ci");
    launch_with(|| create_window(if ci { &[] } else { values }, 0, ci))
}

fn launch_with(open: impl FnOnce() -> Result<Handle>) -> Result<()> {
    struct StandaloneCleanup(Option<WindowIdentity>);
    impl Drop for StandaloneCleanup {
        fn drop(&mut self) {
            // Only this launch's installed generation is ours to close. This
            // also covers failure after creation but before a pump exists.
            if IDENTITY
                .get()
                .is_some_and(|identity| Some(identity) != self.0)
            {
                shutdown();
            }
        }
    }
    let _cleanup = StandaloneCleanup(IDENTITY.get());
    open()?;
    let mut message = Msg::default();
    unsafe {
        loop {
            drain();
            match GetMessageW(&mut message, 0, 0, 0) {
                -1 => return Err("Ошибка сообщений окна распознавания.".into()),
                0 => break,
                _ => {}
            }
            if !model_manager::dialog_message(&mut message) && !translate(&mut message) {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    Ok(())
}

fn create_window(values: &[OsString], owner: Handle, ci: bool) -> Result<Handle> {
    drain();
    if OPENING.get() || DRAINING.get() || LAYOUT_ACTIVE.get() || RETIRED.get().is_some() {
        return Err("Дождитесь завершения закрытия окна распознавания.".into());
    }
    if PANEL.with(|slot| slot.try_borrow().map_or(true, |slot| slot.is_some())) {
        return Err("Окно распознавания уже открыто или занято.".into());
    }
    struct OpeningGuard;
    impl Drop for OpeningGuard {
        fn drop(&mut self) {
            OPENING.set(false);
        }
    }
    OPENING.set(true);
    let _opening = OpeningGuard;
    let values = if let [ci, flag, dpi] = values
        && ci == "--ci"
        && flag == "--layout-dpi"
    {
        let dpi = dpi
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
            .filter(|n| matches!(n, 96 | 120 | 144))
            .ok_or("Допустимые масштабы стенда: 96, 120, 144.")?;
        PREVIEW_DPI.set(Some(dpi));
        &[][..]
    } else {
        values
    };
    if !matches!(values.len(), 0 | 2) {
        return Err("Использование: --recognition-queue [корень модель]".into());
    }
    let exe = companion()?;
    let serial = NEXT_SERIAL.with(|next| {
        let serial = next
            .get()
            .checked_add(1)
            .ok_or("Исчерпан номер окна распознавания.")?;
        next.set(serial);
        Ok::<_, &str>(serial)
    })?;
    let store_path = if ci {
        std::env::var_os("PIANINO_MODEL_SELECTION_PROFILE")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    } else {
        sc::location().map(|path| path.with_file_name("recognition-models.v1"))
    };
    let model_store = store_path.map(crate::model_selection_store::Store::new);
    PANEL.with(|p| {
        p.replace(Some(Panel {
            hwnd: 0,
            owner,
            serial,
            closing: false,
            ci,
            exe,
            root: None,
            engine: None,
            rows: Vec::new(),
            fresh: false,
            pending: None,
            worker: None,
            progress: None,
            font: 0,
            needs_refresh: false,
            proposal: None,
            verified: None,
            checked_cache: None,
            last_poll: Instant::now(),
            options: Options::default(),
            listening: None,
            audition_epoch: 0,
            model_history: pianino_neon::model_package::ModelHistory::default(),
            model_store,
            model_snapshot: None,
        }));
    });
    let class = wide("Pianino.Neon.Recognition.M1");
    // SAFETY: the class and all child-control buffers live through each
    // Win32 call. All HWNDs and the panel remain on this thread.
    unsafe {
        SetProcessDpiAwarenessContext(-4);
        let module = GetModuleHandleW(null());
        let window_class = Class {
            size: size_of::<Class>() as u32,
            style: 3,
            proc,
            cls: 0,
            extra: 0,
            module,
            icon: 0,
            cursor: LoadCursorW(0, 32512),
            background: 0, // WM_ERASEBKGND uses the shared Neon palette
            menu: null(),
            name: class.as_ptr(),
            small: 0,
        };
        if !REGISTERED.get() {
            if RegisterClassExW(&window_class) == 0 {
                PANEL.with(|slot| slot.take());
                return Err("Не удалось зарегистрировать окно распознавания.".into());
            }
            REGISTERED.set(true);
        }
        let hwnd = native_window(
            owner,
            module,
            &class,
            &wide(if PREVIEW_DPI.get().is_some() {
                "Pianino Studio · Стенд масштаба"
            } else {
                "Pianino Studio · Распознавание"
            }),
        );
        if hwnd == 0 {
            PANEL.with(|slot| slot.take());
            return Err("Не удалось создать окно распознавания.".into());
        }
        PANEL.with(|slot| {
            if let Some(panel) = slot.borrow_mut().as_mut() {
                panel.hwnd = hwnd;
                IDENTITY.set(Some(panel.identity()));
            }
        });
        let identity = WindowIdentity {
            hwnd,
            owner,
            serial,
        };
        let alive = || {
            if identity.alive() && IsWindow(hwnd) != 0 {
                Ok(())
            } else {
                Err("Окно распознавания закрыто во время открытия. Повторите команду.")
            }
        };
        let dpi = resize_client(hwnd, GetDpiForWindow(hwnd).max(96));
        alive()?;
        for c in controls() {
            if !identity.alive() {
                return Err("Окно распознавания закрыто во время открытия.".into());
            }
            let child = CreateWindowExW(
                0,
                wide(c.class).as_ptr(),
                wide(c.label).as_ptr(),
                BASE | c.style,
                0,
                0,
                0,
                0,
                hwnd,
                c.id,
                module,
                0,
            );
            if child == 0 {
                DestroyWindow(hwnd);
                return Err("Не удалось создать элементы очереди.".into());
            }
            alive()?;
        }
        theme::refresh(hwnd);
        alive()?;
        layout(hwnd, dpi);
        alive()?;
        for id in [ROOT, MODEL, WAV, OUTPUT] {
            SendMessageW(item(hwnd, id), 0xc5, 32767, 0);
        }
        if let [root, model] = values {
            use std::os::windows::ffi::OsStrExt;
            for (id, p) in [(ROOT, root), (MODEL, model)] {
                let units: Vec<_> = p.encode_wide().chain([0]).collect();
                SetWindowTextW(item(hwnd, id), units.as_ptr());
            }
        }
        PANEL.with(|slot| {
            if let Some(p) = slot.borrow_mut().as_mut() {
                p.update(hwnd);
                if values.len() == 2
                    && let Err(err) = p.dispatch(hwnd, CONNECT)
                {
                    notice(hwnd, &err);
                }
            }
        });
        alive()?;
        if SetTimer(hwnd, 1, 250, 0) == 0 {
            DestroyWindow(hwnd);
            return Err("Таймер обновления очереди недоступен.".into());
        }
        ShowWindow(hwnd, 5);
        alive()?;
        if let Some(result) = CLOSED_WORK.with(|slot| slot.take()) {
            notice(hwnd, &result);
        }
        alive()?;
        Ok(hwnd)
    }
}

pub(super) fn translate(message: &mut Msg) -> bool {
    let cleanup_tick = message.hwnd == 0
        && message.msg == 0x113
        && REAP_TIMER.get() != 0
        && message.wp == REAP_TIMER.get();
    drain();
    if cleanup_tick {
        return true;
    }
    if RETIRED.get().is_some() {
        return false;
    }
    if options::translate(message) {
        return true;
    }
    let hwnd = IDENTITY.get().filter(|p| p.alive()).map_or(0, |p| p.hwnd);
    // Dialog navigation belongs only to this window and its real children.
    hwnd != 0
        && unsafe { GetAncestor(message.hwnd, 2) } == hwnd
        && unsafe { IsDialogMessageW(hwnd, message) } != 0
}

pub(super) fn busy(owner: Handle) -> bool {
    if RETIRED.get().is_some_and(|p| p.owner == owner) {
        return true;
    }
    // A reentrant observation cannot prove that the owner is idle.
    PANEL.with(|slot| {
        slot.try_borrow().map_or(true, |panel| {
            panel.as_ref().is_some_and(|panel| {
                panel.owner == owner
                    && (panel.pending.is_some() || panel.worker.is_some() || panel.listening())
            })
        })
    }) || HANDOFF.with(|slot| {
        slot.try_borrow().map_or(true, |transfer| {
            transfer
                .as_ref()
                .is_some_and(|transfer| transfer.owner == owner)
        })
    })
}

pub(super) fn close_guard(owner: Handle) -> bool {
    drain();
    if RETIRED.get().is_some_and(|p| p.owner == owner) || DRAINING.get() {
        return false;
    }
    let Ok(busy) = PANEL.with(|slot| {
        let slot = slot.try_borrow().map_err(|_| ())?;
        Ok::<_, ()>(
            slot.as_ref()
                .filter(|p| p.owner == owner && (p.pending.is_some() || p.worker.is_some()))
                .map(|p| {
                    if let Some(cancel) = p.pending.as_ref().and_then(|p| p.cancel.as_ref()) {
                        cancel.request();
                    }
                    p.hwnd
                }),
        )
    }) else {
        return false;
    };
    if let Some(hwnd) = busy {
        notice(
            hwnd,
            "Сначала завершите команду или отмените распознавание.",
        );
        unsafe { SetForegroundWindow(hwnd) };
        false
    } else {
        true
    }
}

pub(super) fn close_all() {
    drain();
    options::close();
    HANDOFF.with(|pending| {
        if let Ok(mut pending) = pending.try_borrow_mut() {
            pending.take();
        }
    });
    let hwnd = IDENTITY.get().map_or(0, |p| p.hwnd);
    if hwnd != 0 {
        unsafe { DestroyWindow(hwnd) };
    }
    drain();
}

/// Called after the native message pump and its callbacks have unwound.
/// Unlike close_all(), completion never depends on another timer message.
pub(super) fn shutdown() {
    if DRAINING.replace(true) {
        return;
    }
    let _guard = DrainGuard;
    close_all();
    let panel = PANEL.with(|slot| slot.take());
    IDENTITY.set(None);
    RETIRED.set(None);
    PENDING_LAYOUT.set(None);
    let timer = REAP_TIMER.replace(0);
    if timer != 0 {
        unsafe { KillTimer(0, timer) };
    }
    if let Some(mut panel) = panel {
        if let Some(result) = panel.finish_owned_work() {
            CLOSED_WORK.with(|slot| slot.replace(Some(result)));
        }
        drop(panel);
    }
}

pub(super) fn stop_audition(owner: Handle) {
    PANEL.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut()
            && let Some(panel) = slot.as_mut().filter(|p| p.owner == owner)
        {
            panel.audition_epoch = panel.audition_epoch.wrapping_add(1);
            if let Some(listening) = &mut panel.listening {
                listening.player.action(2);
            }
            panel.update(panel.hwnd);
        }
    });
}

pub(super) fn pause_audition(owner: Handle) {
    PANEL.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut()
            && let Some(panel) = slot.as_mut().filter(|p| p.owner == owner)
            && let Some(listening) = &mut panel.listening
        {
            listening.player.pause_for_focus();
        }
    });
}

fn audition_admission(app: &App, owner: Handle) -> Result<()> {
    if app.loading.active()
        || app.player.read().0.busy()
        || app.sound.open && app.sound.phase.busy()
        || app
            .audition
            .as_ref()
            .is_some_and(|(_, p)| p.read().0.busy())
        || app
            .catalog
            .as_ref()
            .and_then(|p| p.material.listening.as_ref())
            .is_some_and(|p| p.player.read().0.busy())
    {
        return Err("Остановите другое прослушивание перед запуском результата.".into());
    }
    if audio_diagnostics::busy(owner) {
        return Err("Сначала завершите захват или анализ звука.".into());
    }
    Ok(())
}

fn listen_verified(app: &App, transfer: &Transfer) -> Result<Player> {
    audition_admission(app, transfer.owner)?;
    let bytes = read_file(&transfer.path, 32 * 1024 * 1024)?;
    if pianino_midi::project_file::sha256(&bytes) != transfer.digest {
        return Err("Копия MIDI изменилась. Повторите проверку результата.".into());
    }
    let song = pianino_midi::parse(&bytes)
        .map_err(|_| "Этот MIDI нельзя прослушать в Студии; полный экспорт доступен.")?;
    if let Some(issue) = pianino_preview::bank_issue(&song) {
        return Err(issue.to_string());
    }
    let duration = Preview::prepare_tone(&song, &app.bank, 100, None, None, app.sound.applied)
        .map_err(
            |_| "Результат превышает возможности звукового предпросмотра. Полный экспорт доступен.",
        )?
        .status()
        .duration;
    let mut player = Player::new(song, app.bank.clone(), app.ci, duration, None)?;
    player.set_sound(app.sound.applied, 1., 0, duration);
    player.set_volume(app.player.volume());
    Ok(player)
}

pub(super) fn receive(owner: Handle, app: &mut App) {
    let Some(transfer) = HANDOFF.with(|pending| pending.take()) else {
        return;
    };
    let current = PANEL.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|panel| panel.accepts_transfer(owner, &transfer))
    });
    if !current {
        return;
    }
    if transfer.audition {
        let resume = PANEL.with(|slot| {
            slot.borrow().as_ref().is_some_and(|panel| {
                panel.listening.as_ref().is_some_and(|listening| {
                    listening.root == transfer.root
                        && listening.job == transfer.job
                        && listening.verified == transfer.verified
                        && listening.player.read().0 == Phase::Paused
                })
            })
        });
        if resume {
            match audition_admission(app, owner) {
                Ok(()) => PANEL.with(|slot| {
                    if let Some(panel) = slot.borrow_mut().as_mut() {
                        if let Some(listening) = &mut panel.listening {
                            listening.player.action(1);
                        }
                        notice(
                            transfer.window,
                            "Прослушивание проверенного результата продолжено.",
                        );
                        panel.update(panel.hwnd);
                    }
                }),
                Err(error) => notice(transfer.window, &error),
            }
            return;
        }
        let result = listen_verified(app, &transfer);
        match result {
            Ok(player) => {
                PANEL.with(|slot|{
                    if let Some(panel)=slot.borrow_mut().as_mut() {
                        if let Some(previous)=&mut panel.listening { previous.player.action(2); }
                        panel.listening=Some(Listening{root:transfer.root.clone(),job:transfer.job.clone(),verified:transfer.verified.clone(),player});
                        panel.listening.as_mut().expect("installed").player.action(0);
                        notice(transfer.window, if matches!(transfer.verified.studio,protocol::StudioResult::Projection {..}) {
                            "Прослушивается сохранённая проекция для фортепиано. Полный MIDI доступен отдельно. Открытый проект сохранён."
                        } else {"Прослушивается проверенный результат. Открытый проект сохранён; текущая задача не перезапускается."});
                        panel.update(panel.hwnd);
                    }
                });
            }
            Err(error) => notice(transfer.window, &error),
        }
        return;
    }
    stop_audition(owner);
    if !workspace::leave_for_navigation(owner, app) {
        notice(
            transfer.window,
            "Остановите исполнение и сохраните правки перед открытием MIDI. Результат распознавания сохранён.",
        );
        return;
    }
    match document::open_verified(owner, app, transfer.path, transfer.digest) {
        Ok(()) => {
            notice(
                transfer.window,
                "MIDI передан. Звук запускается отдельно. Для продолжения сеанса:\n«Моя музыка» → «Действия…» → «Из студии…» → «Подтвердить».",
            );
            unsafe { SetForegroundWindow(owner) };
        }
        Err(error) => {
            notice(transfer.window, &error);
        }
    }
    PANEL.with(|slot| {
        if let Some(panel) = slot.borrow().as_ref() {
            panel.update(panel.hwnd);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognition_wav_target_is_explicit_extension_only() {
        for name in ["Music.wav", "Музыка.WAV", "music.WaV"] {
            assert!(archive_wav_target(Path::new(name)));
        }
        for name in ["Music", "Music.mid", "Music.wav.bak", "Music.wav/track"] {
            assert!(!archive_wav_target(Path::new(name)));
        }
    }

    struct HandoffWindow {
        owner: Handle,
        panel: Handle,
        root: PathBuf,
    }

    impl HandoffWindow {
        fn new() -> Self {
            // Real hidden native controls exercise the same selection/path
            // reads as receive(). The unit starts no model or audio device.
            let root = std::env::temp_dir().join(format!(
                "pianino-handoff-unit-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir(&root).unwrap();
            unsafe {
                let module = GetModuleHandleW(null());
                let owner = native_window(0, module, &wide("STATIC"), &wide("handoff owner"));
                let window = Self {
                    owner,
                    panel: native_window(owner, module, &wide("STATIC"), &wide("handoff panel")),
                    root,
                };
                assert!(window.owner != 0 && window.panel != 0);
                assert_eq!(GetWindow(window.owner, 4), 0); // GW_OWNER: standalone
                assert_eq!(GetWindow(window.panel, 4), window.owner);
                for control in controls() {
                    assert_ne!(
                        CreateWindowExW(
                            0,
                            wide(control.class).as_ptr(),
                            wide(control.label).as_ptr(),
                            BASE | control.style,
                            0,
                            0,
                            10,
                            10,
                            window.panel,
                            control.id,
                            module,
                            0
                        ),
                        0
                    );
                }
                window
            }
        }
    }

    impl Drop for HandoffWindow {
        fn drop(&mut self) {
            HANDOFF.with(|slot| slot.take());
            unsafe {
                DestroyWindow(self.panel);
                DestroyWindow(self.owner);
            }
            // Only the empty directory created by this unit is retired.
            // A foreign/nonempty path is not recursively removed.
            let _ = std::fs::remove_dir(&self.root);
        }
    }

    fn await_work(work: &Work) {
        let until = Instant::now() + Duration::from_secs(3);
        while !work.is_finished() {
            assert!(Instant::now() < until, "bounded unit worker completion");
            thread::yield_now();
        }
    }

    #[test]
    fn ready_handoff_survives_due_refresh_and_other_worker_completion_until_owner_accepts() {
        let window = HandoffWindow::new();
        let root = window.root.clone();
        assert_eq!(
            std::fs::metadata(root.join("absent-profile.exe"))
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::NotFound
        );
        put(window.panel, ROOT, root.to_str().unwrap());
        let ready = Job {
            id: "a".repeat(32),
            attempt: Some(3),
            phase: protocol::Phase::Ready,
        };
        let running = Job {
            id: "b".repeat(32),
            attempt: Some(1),
            phase: protocol::Phase::Running,
        };
        let verified = VerifiedResult {
            digest: "1".repeat(64),
            outcome: Some("2".repeat(64)),
            studio: protocol::StudioResult::Original,
            settings: None,
        };
        let (release, wait) = std::sync::mpsc::channel();
        let worker = Worker {
            job: running.clone(),
            work: thread::spawn(move || {
                wait.recv_timeout(Duration::from_secs(5))
                    .map(|()| String::new())
                    .map_err(|error| error.to_string())
            }),
            progress: Arc::new(Mutex::new(Progress::for_worker(
                Engine::BasicPitch,
                Action::Run,
            ))),
            stop: Arc::new(AtomicBool::new(false)),
        };
        let mut panel = Panel {
            hwnd: window.panel,
            owner: window.owner,
            serial: 0,
            closing: false,
            ci: true,
            exe: root.join("absent-profile.exe"),
            root: Some(root.clone()),
            engine: Some(Engine::BasicPitch),
            rows: Vec::new(),
            fresh: true,
            pending: None,
            worker: Some(worker),
            progress: None,
            font: 0,
            needs_refresh: false,
            proposal: None,
            verified: Some((ready.clone(), verified.clone())),
            checked_cache: None,
            last_poll: Instant::now() - Duration::from_secs(2),
            options: Options::for_engine("basic-pitch").unwrap(),
            listening: None,
            audition_epoch: 0,
            model_history: pianino_neon::model_package::ModelHistory::default(),
            model_store: None,
            model_snapshot: None,
        };
        panel.replace_rows(window.panel, vec![ready.clone(), running]);
        assert_eq!(panel.row(window.panel), Some(&ready));

        // Two explicit Listen completions with Stop between them. The actual
        // audio pause/resume is exercised by recognition_options_window.py;
        // this native unit fixes the precise timer/owner-message interleaving.
        for turn in 0..2 {
            assert!(!panel.worker.as_ref().unwrap().work.is_finished());
            let text = format!(
                "status=audition-result-ready\njob={}\nattempt=3\nresult.sha256={}\nreceipt.sha256={}\naudition.file=transcription.mid\naudition.sha256={}\ninput-audio=excluded\nactivation=none\n",
                ready.id,
                verified.digest,
                verified.outcome.as_ref().unwrap(),
                verified.digest
            );
            let work = thread::spawn(move || Ok(text));
            await_work(&work);
            panel.pending = Some(Pending {
                task: Task::Open {
                    root: root.clone(),
                    job: ready.clone(),
                    verified: verified.clone(),
                    audition: true,
                    epoch: panel.audition_epoch,
                },
                work,
                cancel: None,
            });
            panel.last_poll = Instant::now() - Duration::from_secs(2);
            panel.tick(window.panel);
            assert!(panel.handoff_pending());
            assert!(
                panel.pending.is_none(),
                "a due listing must not overtake its own verified handoff"
            );
            assert!(panel.fresh);
            assert!(panel.submit(Task::List, Vec::new()).is_err());
            assert!(panel.dispatch(window.panel, REFRESH).is_err());
            assert_eq!(unsafe { IsWindowEnabled(item(window.panel, LIST)) }, 0);
            HANDOFF.with(|slot| {
                assert!(panel.accepts_transfer(window.owner, slot.borrow().as_ref().unwrap()))
            });

            if turn == 0 {
                let transfer = HANDOFF.with(|slot| slot.take().unwrap());
                panel.dispatch(window.panel, STOP_LISTEN).unwrap();
                assert!(
                    !panel.accepts_transfer(window.owner, &transfer),
                    "Stop still revokes the old epoch"
                );
            }
        }
        // Finishing the other worker in this same gap must also leave the
        // selected immutable result fresh until its owner consumes it.
        release.send(()).unwrap();
        await_work(&panel.worker.as_ref().unwrap().work);
        panel.tick(window.panel);
        assert!(panel.worker.is_some());
        assert!(panel.pending.is_none() && panel.fresh);
        let transfer = HANDOFF.with(|slot| slot.take().unwrap());
        assert!(panel.accepts_transfer(window.owner, &transfer));
        panel.serial += 1;
        assert!(
            !panel.accepts_transfer(window.owner, &transfer),
            "reused HWND and matching result do not restore a prior window generation"
        );
        panel.serial -= 1;
        assert!(!panel.accepts_transfer(window.panel, &transfer));
        panel.fresh = false;
        assert!(!panel.accepts_transfer(window.owner, &transfer));
        panel.fresh = true;
        panel.verified.as_mut().unwrap().1.outcome = Some("3".repeat(64));
        assert!(!panel.accepts_transfer(window.owner, &transfer));
        panel.verified = Some((ready, verified));
        assert!(panel.accepts_transfer(window.owner, &transfer));
        panel.tick(window.panel);
        assert!(
            panel.worker.is_none(),
            "terminal worker is consumed after handoff"
        );
        let pending = panel.pending.take().expect("background refresh resumes");
        assert!(matches!(pending.task, Task::List));
        // The unit uses no filesystem queue or companion; the resumed command
        // therefore refuses its absent executable instead of doing inference.
        assert!(pending.work.join().unwrap().is_err());
    }

    #[test]
    fn owned_worker_progress_preserves_complete_records_and_refuses_truncated_or_oversized_lines() {
        let progress = Mutex::new(Progress::for_worker(Engine::BasicPitch, Action::Run));
        read_progress(
            std::io::Cursor::new(
                b"stage=inference;done=1;total=2\r\nstage=inference;done=2;total=2\n",
            ),
            &progress,
        );
        let observed = *progress.lock().unwrap();
        assert_eq!(
            (observed.done, observed.total, observed.invalid),
            (2, 2, false)
        );

        for bytes in [
            b"stage=inference;done=1;total=2".to_vec(),
            [
                vec![b'x'; 100_000],
                b"\nstage=inference;done=1;total=2\n".to_vec(),
            ]
            .concat(),
            b"\xff\n".to_vec(),
        ] {
            let progress = Mutex::new(Progress::for_worker(Engine::BasicPitch, Action::Run));
            read_progress(std::io::Cursor::new(bytes), &progress);
            let observed = *progress.lock().unwrap();
            assert!(observed.invalid);
            assert_eq!(observed.done, 0);
        }
    }
}
