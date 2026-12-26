//! Native model management with an owned bounded companion process. Every
//! path is explicit; Use is a separate recheck and never starts inference.
use super::playback_settings::theme;
use super::*;
use crate::recognition_ui::TransferProgress;
use pianino_neon::model_package::{
    ChannelOffer, Engine, ModelChoice, ModelHistory, NO_PUBLISHER, OfferRelation, Receipt,
};
use std::sync::{Arc, Mutex};
use std::{
    cell::Cell,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[cfg(test)]
mod lifetime_tests;
#[cfg(test)]
mod tests;

const SOURCE: usize = 101;
const PICK_SOURCE: usize = 102;
const PLAN: usize = 103;
const DESTINATION: usize = 104;
const PICK_DESTINATION: usize = 105;
const INSTALL: usize = 106;
const CURRENT: usize = 107;
const PICK_CURRENT: usize = 108;
const CHECK: usize = 109;
const REPAIR: usize = 110;
const USE: usize = 111;
const CANCEL: usize = 112;
const STATUS: usize = 113;
const CLOSE: usize = 114;
const PICK_ZIP: usize = 115;
const ROLLBACK: usize = 116;
const ONLINE_BASIC: usize = 117;
const ONLINE_DETTATO: usize = 118;
const DOWNLOAD: usize = 119;
const ACTIVE: usize = 204;
const PREVIOUS: usize = 205;
const STYLE: u32 = 0x00ca0000;
const EX: u32 = 0x00010000;
const WIDTH: i32 = 760;
const HEIGHT: i32 = 570;
const OPEN_ABORTED: &str = "Окно моделей закрыто во время открытия. Повторите команду.";
const PALETTE: theme::Style = theme::Style {
    primary: &[PLAN, INSTALL, USE],
    text: &[201, 202, 203, ACTIVE, PREVIOUS],
    status: STATUS,
    source: STATUS,
};

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
    fn EnableWindow(hwnd: Handle, enabled: i32) -> i32;
    fn IsWindow(hwnd: Handle) -> i32;
    fn IsWindowEnabled(hwnd: Handle) -> i32;
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn PostMessageW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> i32;
    fn SetForegroundWindow(hwnd: Handle) -> i32;
    fn SetFocus(hwnd: Handle) -> Handle;
    fn GetAncestor(hwnd: Handle, flags: u32) -> Handle;
    fn IsDialogMessageW(hwnd: Handle, msg: *mut Msg) -> i32;
    fn GetWindowTextLengthW(hwnd: Handle) -> i32;
    fn GetWindowTextW(hwnd: Handle, text: *mut u16, length: i32) -> i32;
    fn MoveWindow(hwnd: Handle, x: i32, y: i32, w: i32, h: i32, repaint: i32) -> i32;
    fn AdjustWindowRectExForDpi(rect: *mut Rect, style: u32, menu: i32, ex: u32, dpi: u32) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateFontW(
        h: i32,
        w: i32,
        escape: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        out: u32,
        clip: u32,
        quality: u32,
        family: u32,
        face: *const u16,
    ) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
    fn GetStockObject(kind: i32) -> Handle;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Plan,
    Check,
    Install,
    Repair,
    Use,
    Rollback,
    ChannelCheck(Engine),
    ChannelDownload,
}
struct Observed {
    root: PathBuf,
    receipt: Receipt,
}
struct CancelFolder(PathBuf);
impl Drop for CancelFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0.join("cancel"));
        let _ = std::fs::remove_dir(&self.0);
    }
}
struct Pending {
    action: Action,
    root: PathBuf,
    work: recognition::Work,
    cancel: recognition::command::Cancel,
    cancel_folder: Option<CancelFolder>,
    archive_preview: bool,
    expected: Option<Receipt>,
    expected_offer: Option<ChannelOffer>,
    transfer: Option<Arc<Mutex<TransferProgress>>>,
}
impl Pending {
    fn request_cancel(&self) {
        if !self.cancel.requested() {
            if let Some(folder) = &self.cancel_folder {
                use std::io::Write;
                if let Ok(mut file) = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(folder.0.join("cancel"))
                {
                    let _ = file.write_all(b"cancel\n");
                }
            }
            self.cancel.request();
        }
    }
}
struct Panel {
    hwnd: Handle,
    owner: Handle,
    serial: usize,
    font: Handle,
    exe: PathBuf,
    plan: Option<Observed>,
    checked: Option<Observed>,
    pending: Option<Pending>,
    closing: bool,
    history: ModelHistory,
    saved: ModelHistory,
    offer: Option<ChannelOffer>,
    ci: bool,
}
impl Drop for Panel {
    fn drop(&mut self) {
        // Ordinary and forced native close retain Pending until completion.
        // Thread teardown also owns cancellation, join and the control folder;
        // it must never detach a supervisor still publishing model files.
        let _ = self.finish_owned_work();
        if self.font != 0 {
            unsafe {
                DeleteObject(self.font);
            }
        }
    }
}
thread_local! {
    static PANEL:RefCell<Option<Panel>>=const{RefCell::new(None)};
    static REGISTERED:Cell<bool>=const{Cell::new(false)};
    static NEXT_SERIAL:Cell<usize>=const{Cell::new(0)};
    static IDENTITY:Cell<Option<PanelIdentity>>=const{Cell::new(None)};
    static RETIRED:Cell<Option<PanelIdentity>>=const{Cell::new(None)};
    static MODAL_OWNER:Cell<Handle>=const{Cell::new(0)};
    static DRAINING:Cell<bool>=const{Cell::new(false)};
    static OPENING:Cell<bool>=const{Cell::new(false)};
    static LAYOUT_ACTIVE:Cell<bool>=const{Cell::new(false)};
    static REAP_TIMER:Cell<usize>=const{Cell::new(0)};
    static CLOSED_WORK:RefCell<Option<String>>=const{RefCell::new(None)};
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PanelIdentity {
    hwnd: Handle,
    owner: Handle,
    serial: usize,
}

impl PanelIdentity {
    fn alive(self) -> bool {
        IDENTITY.get() == Some(self) && RETIRED.get() != Some(self)
    }
}

struct DrainGuard;
impl Drop for DrainGuard {
    fn drop(&mut self) {
        DRAINING.set(false);
    }
}

/// Native destruction only retires a generation. Outside dispatch, request
/// cancellation and keep its worker, control folder and font until completion.
/// A thread timer wakes either message pump even if the owner no longer exists.
pub(super) fn drain() {
    if OPENING.get() || LAYOUT_ACTIVE.get() {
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
        if let Some(panel) = slot.as_mut().filter(|p| p.identity() == retired) {
            panel.closing = true;
            if let Some(pending) = &panel.pending {
                pending.request_cancel();
                if !pending.work.is_finished() {
                    if REAP_TIMER.get() == 0 {
                        REAP_TIMER.set(unsafe { SetTimer(0, 0, 40, 0) });
                        if REAP_TIMER.get() == 0 {
                            // Resource exhaustion must not strand a retired
                            // worker after its owner has disappeared.
                            unsafe {
                                PostThreadMessageW(GetCurrentThreadId(), modal_owner::WAKE, 0, 0);
                            }
                        }
                    }
                    return None;
                }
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
    let timer = REAP_TIMER.replace(0);
    if timer != 0 {
        unsafe { KillTimer(0, timer) };
    }
    let owned = panel.is_some();
    if let Some(mut panel) = panel {
        // A finished handle cannot block native UI on cooperative cancel.
        // Retain its terminal failure before releasing the control folder.
        if let Some(result) = panel.finish_owned_work() {
            CLOSED_WORK.with(|slot| slot.replace(Some(result)));
        }
        drop(panel);
    }
    if owned && MODAL_OWNER.get() == retired.owner {
        // Keep DRAINING through synchronous owner enable/focus callbacks.
        unsafe {
            if IsWindow(retired.owner) != 0 {
                EnableWindow(retired.owner, 1);
                SetForegroundWindow(retired.owner);
                SetFocus(retired.owner);
            }
        }
        MODAL_OWNER.set(0);
    }
}

fn child(hwnd: Handle, id: usize) -> Handle {
    unsafe { GetDlgItem(hwnd, id as i32) }
}
fn put(hwnd: Handle, id: usize, text: &str) {
    unsafe {
        SetWindowTextW(child(hwnd, id), wide(text).as_ptr());
    }
}
fn path(hwnd: Handle, id: usize) -> Result<PathBuf, String> {
    let window = child(hwnd, id);
    let n = unsafe { GetWindowTextLengthW(window) };
    if !(1..=32768).contains(&n) {
        return Err("Выберите полный локальный путь.".into());
    }
    let mut text = vec![0u16; n as usize + 1];
    let count = unsafe { GetWindowTextW(window, text.as_mut_ptr(), n + 1) };
    if count != n {
        return Err("Путь изменился во время чтения.".into());
    }
    let path = PathBuf::from(OsString::from_wide(&text[..n as usize]));
    if !path.is_absolute()
        || path
            .to_str()
            .is_none_or(|v| v.chars().any(char::is_control))
    {
        return Err("Укажите полный локальный путь.".into());
    }
    Ok(path)
}

impl Panel {
    fn identity(&self) -> PanelIdentity {
        PanelIdentity {
            hwnd: self.hwnd,
            owner: self.owner,
            serial: self.serial,
        }
    }

    fn finish_owned_work(&mut self) -> Option<String> {
        let pending = self.pending.take()?;
        pending.request_cancel();
        let response = pending
            .work
            .join()
            .unwrap_or_else(|_| Err("Фоновая операция с моделями прервана.".into()));
        // A companion may still be reading the cancellation marker until its
        // supervisor returns. Do not remove the control folder before joining.
        drop(pending.cancel_folder);
        let result = response
            .err()
            .unwrap_or_else(|| "Операция с моделями завершилась во время закрытия окна.".into());
        let result: String = result.chars().take(512).collect();
        Some(format!(
            "{result} Проверьте пакет и выбранную версию модели перед следующим действием."
        ))
    }

    fn update(&self) {
        let idle = self.pending.is_none() && !self.closing;
        for id in [
            SOURCE,
            PICK_SOURCE,
            PICK_ZIP,
            PLAN,
            DESTINATION,
            PICK_DESTINATION,
            CURRENT,
            PICK_CURRENT,
            CHECK,
        ] {
            unsafe {
                EnableWindow(child(self.hwnd, id), i32::from(idle));
            }
        }
        for (id, available) in [
            (INSTALL, idle && self.plan.is_some()),
            (REPAIR, idle && self.plan.is_some()),
            (USE, idle && self.checked.is_some()),
            (ROLLBACK, idle && self.history.previous().is_some()),
            (
                ONLINE_BASIC,
                idle && option_env!("PN_MODEL_CHANNEL").is_some()
                    && option_env!("PN_MODEL_ANCHOR").is_some(),
            ),
            (
                ONLINE_DETTATO,
                idle && option_env!("PN_MODEL_CHANNEL").is_some()
                    && option_env!("PN_MODEL_ANCHOR").is_some(),
            ),
            (DOWNLOAD, idle && self.offer.is_some()),
            (CANCEL, !idle),
        ] {
            unsafe {
                EnableWindow(child(self.hwnd, id), i32::from(available));
            }
        }
    }

    fn selection_labels(&self) {
        let label = |prefix: &str, choice: Option<&ModelChoice>| {
            choice.map_or_else(
                || format!("{prefix}: —"),
                |c| {
                    let r = c.receipt();
                    let name: String = c
                        .root()
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("…")
                        .chars()
                        .take(24)
                        .collect();
                    format!(
                        "{prefix}: {} · версия {} · {} · {name}",
                        r.engine.name(),
                        r.sequence,
                        &r.manifest[..12]
                    )
                },
            )
        };
        let (prefix, history) = if self.history.active().is_some() {
            ("Выбрана", &self.history)
        } else {
            ("Сохранена (проверить)", &self.saved)
        };
        put(self.hwnd, ACTIVE, &label(prefix, history.active()));
        put(
            self.hwnd,
            PREVIOUS,
            &label("Предыдущая", history.previous()),
        );
    }

    fn begin(&mut self, action: Action) -> Result<(), String> {
        if self.pending.is_some() {
            return Err("Дождитесь завершения текущей операции.".into());
        }
        let mut args = Vec::<OsString>::new();
        let root;
        let mut cancel_folder = None;
        let mut archive_preview = false;
        let mut expected = None;
        let mut expected_offer = None;
        match action {
            Action::ChannelCheck(engine) => {
                self.offer = None;
                root = PathBuf::new();
                args.extend(["--models-channel-check".into(), engine.name().into()]);
            }
            Action::ChannelDownload => {
                let offer = self
                    .offer
                    .clone()
                    .ok_or("Сначала проверьте подписанный канал.")?;
                if matches!(
                    recognition::model_offer_relation(self.owner, &offer)?,
                    OfferRelation::Older | OfferRelation::Conflict
                ) {
                    self.offer = None;
                    self.update();
                    return Err("Канал не подтвердил допустимую версию. Повторите проверку.".into());
                }
                let Some(target) = document::pick_model_zip_save(self.hwnd, self.ci)? else {
                    return Ok(());
                };
                root = target;
                archive_preview = true;
                args.extend([
                    "--models-channel-download-stdin".into(),
                    offer.engine.name().into(),
                    offer.sequence.to_string().into(),
                    offer.manifest.clone().into(),
                    root.clone().into_os_string(),
                ]);
                expected_offer = Some(offer);
            }
            Action::Plan => {
                root = path(self.hwnd, SOURCE)?;
                self.plan = None;
                archive_preview = !root.is_dir()
                    && (root.is_file()
                        || root
                            .extension()
                            .and_then(|s| s.to_str())
                            .is_some_and(|s| s.eq_ignore_ascii_case("zip")));
                args.extend([
                    if archive_preview {
                        "--models-zip-plan"
                    } else {
                        "--models-plan"
                    }
                    .into(),
                    root.clone().into_os_string(),
                ]);
            }
            Action::Check | Action::Use | Action::Rollback => {
                root = match action {
                    Action::Use => {
                        let selected = self
                            .checked
                            .as_ref()
                            .ok_or("Сначала проверьте установленную модель.")?;
                        if path(self.hwnd, CURRENT)? != selected.root {
                            return Err("Выбран другой путь модели. Проверьте его заново.".into());
                        }
                        expected = Some(selected.receipt.clone());
                        selected.root.clone()
                    }
                    Action::Rollback => {
                        let previous = self
                            .history
                            .previous()
                            .ok_or("Предыдущая проверенная модель недоступна.")?;
                        expected = Some(previous.receipt().clone());
                        previous.root().to_owned()
                    }
                    _ => path(self.hwnd, CURRENT)?,
                };
                if action != Action::Rollback {
                    self.checked = None;
                }
                args.extend(["--models-check".into(), root.clone().into_os_string()]);
            }
            Action::Install | Action::Repair => {
                let plan = self
                    .plan
                    .as_ref()
                    .ok_or("Сначала проверьте подписанный пакет.")?;
                if path(self.hwnd, SOURCE)? != plan.root {
                    return Err("Выбран другой пакет. Проверьте его заново.".into());
                }
                root = path(self.hwnd, DESTINATION)?;
                let previous = if action == Action::Repair {
                    Some(path(self.hwnd, CURRENT)?)
                } else {
                    None
                };
                let stamp = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(|_| "Не удалось создать контроль отмены.")?
                    .as_nanos();
                let control = std::env::temp_dir().join(format!(
                    "pianino-model-command-{}-{stamp}",
                    std::process::id()
                ));
                std::fs::create_dir(&control).map_err(|_| "Не удалось создать контроль отмены.")?;
                let cancel = control.join("cancel");
                cancel_folder = Some(CancelFolder(control));
                expected = Some(plan.receipt.clone());
                let archive = plan.receipt.archive_sha256.as_ref();
                args.push(
                    match (action == Action::Repair, archive.is_some()) {
                        (true, true) => "--models-zip-repair",
                        (false, true) => "--models-zip-install",
                        (true, false) => "--models-repair",
                        (false, false) => "--models-install",
                    }
                    .into(),
                );
                if let Some(previous) = previous {
                    args.push(previous.into_os_string());
                }
                args.extend([
                    plan.root.clone().into_os_string(),
                    root.clone().into_os_string(),
                    plan.receipt.manifest.clone().into(),
                ]);
                if let Some(digest) = archive {
                    args.push(digest.into());
                }
                args.push(cancel.into_os_string());
            }
        }
        let (work, cancel, transfer) = if action == Action::ChannelDownload {
            let (work, cancel, progress) = recognition::command::spawn_model_download(
                self.exe.clone(),
                args,
                Duration::from_secs(270),
            )?;
            (work, cancel, Some(progress))
        } else {
            let (work, cancel) =
                recognition::command::spawn(self.exe.clone(), args, Duration::from_secs(180))?;
            (work, cancel, None)
        };
        self.pending = Some(Pending {
            action,
            root,
            work,
            cancel,
            cancel_folder,
            archive_preview,
            expected,
            expected_offer,
            transfer,
        });
        put(
            self.hwnd,
            STATUS,
            match action {
                Action::Plan => "Проверяю подпись, состав и все файлы пакета…",
                Action::ChannelCheck(_) => "Проверяю подписанное предложение канала…",
                Action::ChannelDownload => "Получение проверенного пакета моделей…",
                Action::Check | Action::Use => "Проверяю установленную модель и лицензии…",
                Action::Rollback => "Повторно проверяю предыдущую модель перед возвратом…",
                _ => {
                    "Проверяю пакет и записываю отдельную версию. Прежняя модель остаётся доступной."
                }
            },
        );
        self.update();
        Ok(())
    }

    fn cancel(&mut self) {
        if let Some(task) = &self.pending {
            task.request_cancel();
            put(
                self.hwnd,
                STATUS,
                "Отменяю операцию. Прежняя версия и выбранный путь сохраняются.",
            );
        }
    }

    fn poll(&mut self) -> bool {
        if !self.pending.as_ref().is_some_and(|p| p.work.is_finished()) {
            if let Some(task) = self.pending.as_ref()
                && !task.cancel.requested()
                && let Some(progress) = &task.transfer
            {
                let label = progress.lock().map_or_else(
                    |_| "Прогресс получения не подтверждён".into(),
                    |p| p.model_label(),
                );
                put(self.hwnd, STATUS, &label);
            }
            return false;
        }
        if self.closing {
            // Close remains asynchronous until the worker finishes. Keep its
            // actual terminal reply instead of replacing an error with a
            // cancellation label that disappears with the native window.
            if let Some(result) = self.finish_owned_work() {
                CLOSED_WORK.with(|slot| slot.replace(Some(result)));
            }
            return true;
        }
        let task = self.pending.take().unwrap();
        let was_cancelled = task.cancel.requested();
        let response = task
            .work
            .join()
            .map_err(|_| "Не удалось завершить проверку моделей.".to_owned())
            .and_then(|r| r);
        drop(task.cancel_folder);
        let result = (|| {
            if let Action::ChannelCheck(engine) = task.action {
                self.offer = None;
                if was_cancelled {
                    return Err("Проверка канала отменена.".into());
                }
                let offer = ChannelOffer::parse(&response?)?;
                if offer.engine != engine {
                    return Err("Ответ относится к другому движку.".into());
                }
                let relation = recognition::model_offer_relation(self.owner, &offer)?;
                let description = match relation {
                    OfferRelation::NoCurrent => "Проверенный пакет доступен.",
                    OfferRelation::Newer => "Доступен более новый подписанный пакет.",
                    OfferRelation::Same => {
                        "Эта версия уже известна; можно скачать для восстановления."
                    }
                    OfferRelation::Older => {
                        return Err("Канал предложил более старую версию. Выбор сохранён.".into());
                    }
                    OfferRelation::Conflict => {
                        return Err("Та же версия имеет другой манифест. Выбор сохранён.".into());
                    }
                };
                put(
                    self.hwnd,
                    STATUS,
                    &format!(
                        "{description}\n{} · версия {} · {:.1} МиБ полезной нагрузки\nWindows x64 · Pianino 3.18.7 · размер ZIP неизвестен до получения.\nСкачивание и установка — отдельные действия.",
                        offer.engine.name(),
                        offer.sequence,
                        offer.bytes as f64 / 1048576.,
                    ),
                );
                self.offer = Some(offer);
                return Ok(());
            }
            if task.action == Action::ChannelDownload {
                let receipt = Receipt::parse(&response?)?;
                let expected = task
                    .expected_offer
                    .as_ref()
                    .ok_or("Не подтверждено предложение канала.")?;
                if !expected.matches_archive(&receipt) || Path::new(&receipt.path) != task.root {
                    return Err("Получен другой пакет моделей.".into());
                }
                self.offer = None;
                if was_cancelled {
                    put(
                        self.hwnd,
                        STATUS,
                        "ZIP уже сохранён. После отмены откройте пакет явно.",
                    );
                    return Ok(());
                }
                self.plan = Some(Observed {
                    root: task.root.clone(),
                    receipt,
                });
                put(self.hwnd, SOURCE, &task.root.to_string_lossy());
                put(
                    self.hwnd,
                    STATUS,
                    "Подписанный ZIP сохранён и проверен. Выберите отдельную папку и нажмите «Установить». Текущая модель не изменена.",
                );
                return Ok(());
            }
            if was_cancelled {
                return Err(
                    "Операция отменена. Неполная новая папка не выбрана; прежняя модель сохранена."
                        .into(),
                );
            }
            let receipt = Receipt::parse(&response?).map_err(str::to_owned)?;
            let expected_path = if task.archive_preview {
                task.root.clone()
            } else {
                task.root.join(receipt.engine.model_path())
            };
            if receipt.archive_sha256.is_some() != task.archive_preview
                || Path::new(&receipt.path) != expected_path
                || (task.action != Action::Plan && !receipt.installed)
            {
                return Err("Ответ относится к другой установке модели.".into());
            }
            if let Some(expected) = &task.expected {
                let identity_matches = receipt.engine == expected.engine
                    && receipt.manifest == expected.manifest
                    && receipt.sequence == expected.sequence
                    && receipt.bytes == expected.bytes
                    && receipt.files == expected.files;
                if !identity_matches
                    || matches!(task.action, Action::Use | Action::Rollback) && receipt != *expected
                {
                    return Err("Проверенная версия изменилась; выбор сохранён.".into());
                }
            }
            let text = format!(
                "{} · версия {} · файлов: {} · {:.1} МиБ\nWindows x64 · Pianino 3.18.7 · Apache-2.0\nПодпись и все файлы проверены. {}",
                receipt.engine.name(),
                receipt.sequence,
                receipt.files,
                receipt.bytes as f64 / (1024. * 1024.),
                if receipt.installed {
                    "«Использовать» выберет этот путь без запуска распознавания."
                } else {
                    "Выберите новую папку и нажмите «Установить»."
                }
            );
            match task.action {
                Action::Plan => {
                    self.plan = Some(Observed {
                        root: task.root,
                        receipt,
                    })
                }
                Action::Use | Action::Rollback => {
                    let rollback = task.action == Action::Rollback;
                    let choice = ModelChoice::new(task.root.clone(), receipt.clone())?;
                    self.history = recognition::use_managed_model(self.owner, choice, rollback)?;
                    self.saved = self.history.clone();
                    put(self.hwnd, CURRENT, &task.root.to_string_lossy());
                    self.checked = Some(Observed {
                        root: task.root,
                        receipt,
                    });
                    self.selection_labels();
                    put(
                        self.hwnd,
                        STATUS,
                        if rollback {
                            "Предыдущая модель выбрана. Анализ не запущен."
                        } else {
                            "Проверенная модель выбрана в распознавании. Анализ не запущен."
                        },
                    );
                    return Ok(());
                }
                _ => {
                    put(self.hwnd, CURRENT, &task.root.to_string_lossy());
                    self.checked = Some(Observed {
                        root: task.root,
                        receipt,
                    });
                }
            }
            put(self.hwnd, STATUS, &text);
            Ok::<(), String>(())
        })();
        if let Err(error) = result {
            put(
                self.hwnd,
                STATUS,
                &if task.action == Action::Rollback {
                    format!("Возврат отклонён. Текущая модель сохранена.\n{error}")
                } else {
                    error
                },
            );
        }
        self.selection_labels();
        self.update();
        self.closing
    }

    fn command(&mut self, id: usize, notification: usize) -> bool {
        if notification == 0x300 && matches!(id, SOURCE | DESTINATION | CURRENT) {
            if self.pending.is_none() {
                if id == SOURCE {
                    self.plan = None;
                }
                self.checked = None;
                self.update();
            }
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
        if self.pending.is_some() || unsafe { IsWindowEnabled(child(self.hwnd, id)) } == 0 {
            return false;
        }
        let result = match id {
            PICK_ZIP => document::pick_model_zip(self.hwnd).map(|selected| {
                if let Some(selected) = selected {
                    self.plan = None;
                    self.checked = None;
                    put(self.hwnd, SOURCE, &selected.to_string_lossy());
                    self.update();
                }
            }),
            PICK_SOURCE | PICK_DESTINATION | PICK_CURRENT => {
                document::pick_folder(self.hwnd, false).map(|mut paths| {
                    if let Some(mut picked) = paths.pop() {
                        let target = match id {
                            PICK_SOURCE => SOURCE,
                            PICK_CURRENT => CURRENT,
                            _ => DESTINATION,
                        };
                        if target == DESTINATION {
                            let identity = self
                                .plan
                                .as_ref()
                                .map_or("new", |p| &p.receipt.manifest[..12]);
                            let mut n = 1;
                            while picked
                                .join(format!("Pianino-models-{identity}-{n}"))
                                .exists()
                                && n < 1000
                            {
                                n += 1;
                            }
                            picked = picked.join(format!("Pianino-models-{identity}-{n}"));
                        }
                        if target == SOURCE {
                            self.plan = None;
                        }
                        self.checked = None;
                        put(self.hwnd, target, &picked.to_string_lossy());
                        self.update();
                    }
                })
            }
            PLAN => self.begin(Action::Plan),
            CHECK => self.begin(Action::Check),
            INSTALL => self.begin(Action::Install),
            REPAIR => self.begin(Action::Repair),
            USE => self.begin(Action::Use),
            ROLLBACK => self.begin(Action::Rollback),
            ONLINE_BASIC => self.begin(Action::ChannelCheck(Engine::BasicPitch)),
            ONLINE_DETTATO => self.begin(Action::ChannelCheck(Engine::Dettato)),
            DOWNLOAD => self.begin(Action::ChannelDownload),
            _ => Ok(()),
        };
        if let Err(error) = result {
            put(self.hwnd, STATUS, &error);
        }
        false
    }
}

struct Control {
    id: usize,
    class: &'static str,
    text: &'static str,
    style: u32,
    rect: [i32; 4],
}
fn controls() -> [Control; 24] {
    let label = |id, text, y| Control {
        id,
        class: "STATIC",
        text,
        style: 0,
        rect: [18, y, 720, 22],
    };
    let edit = |id, y| Control {
        id,
        class: "EDIT",
        text: "",
        style: 0x00810080,
        rect: [18, y, 606, 28],
    };
    let button = |id, text, x, y, w| Control {
        id,
        class: "BUTTON",
        text,
        style: 0x1000b,
        rect: [x, y, w, 32],
    };
    [
        label(201, "Подписанный пакет моделей: папка или ZIP", 16),
        edit(SOURCE, 42),
        button(PICK_SOURCE, "Папка…", 636, 40, 106),
        button(PLAN, "Проверить пакет", 18, 82, 224),
        button(PICK_ZIP, "Выбрать ZIP…", 254, 82, 190),
        button(ROLLBACK, "Вернуть предыдущую", 456, 82, 286),
        label(202, "Новая папка установки или восстановления", 130),
        edit(DESTINATION, 156),
        button(PICK_DESTINATION, "Выбрать…", 636, 154, 106),
        button(INSTALL, "Установить", 18, 196, 224),
        button(ONLINE_BASIC, "Basic Pitch · сеть", 254, 196, 158),
        button(ONLINE_DETTATO, "Dettato · сеть", 424, 196, 150),
        button(DOWNLOAD, "Скачать ZIP", 586, 196, 156),
        label(203, "Установленная модель", 244),
        edit(CURRENT, 270),
        button(PICK_CURRENT, "Выбрать…", 636, 268, 106),
        button(CHECK, "Проверить", 18, 310, 166),
        button(REPAIR, "Восстановить", 196, 310, 166),
        button(USE, "Использовать", 374, 310, 166),
        button(CANCEL, "Отмена", 552, 310, 190),
        Control {
            id: STATUS,
            class: "STATIC",
            text: "",
            style: 0,
            rect: [18, 360, 724, 104],
        },
        label(ACTIVE, "", 470),
        label(PREVIOUS, "", 492),
        button(CLOSE, "Закрыть", 552, 526, 190),
    ]
}

fn layout(hwnd: Handle) {
    let Some(identity) = IDENTITY.get().filter(|p| p.hwnd == hwnd) else {
        return;
    };
    if !identity.alive() || LAYOUT_ACTIVE.get() || PANEL.with(|slot| slot.try_borrow_mut().is_err())
    {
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
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let scale = |n: i32| ((i64::from(n) * i64::from(dpi) + 48) / 96) as i32;
    let mut rect = Rect {
        l: 0,
        t: 0,
        r: scale(WIDTH),
        b: scale(HEIGHT),
    };
    unsafe {
        AdjustWindowRectExForDpi(&mut rect, STYLE, 0, EX, dpi);
        SetWindowPos(hwnd, 0, 0, 0, rect.r - rect.l, rect.b - rect.t, 0x16);
    }
    if !identity.alive() {
        return;
    }
    let font = unsafe {
        CreateFontW(
            -scale(15),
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
        let [x, y, w, h] = c.rect;
        unsafe {
            MoveWindow(child(hwnd, c.id), scale(x), scale(y), scale(w), scale(h), 1);
        }
        if !identity.alive() {
            break;
        }
        unsafe {
            SendMessageW(
                child(hwnd, c.id),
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
    // If a native resize/font callback destroyed the dialog, this invocation
    // still owns its unadopted font. Never assign it to another generation.
    let discard = adopted.unwrap_or(font);
    if discard != 0 {
        unsafe {
            DeleteObject(discard);
        }
    }
}

extern "system" fn proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if let Some(value) = theme::message(hwnd, msg, wp, lp, PALETTE) {
        return value;
    }
    match msg {
        0x111 | 0x113 | 0x10 => {
            if msg == 0x111 && (lp == 0 || child(hwnd, wp & 0xffff) != lp as Handle)
                || msg == 0x113 && wp != 1
                || RETIRED.get().is_some_and(|p| p.hwnd == hwnd)
                || OPENING.get()
            {
                return 0;
            }
            let close = PANEL.with(|slot| {
                let Ok(mut slot) = slot.try_borrow_mut() else {
                    return false;
                };
                let Some(panel) = slot.as_mut().filter(|p| p.hwnd == hwnd) else {
                    return false;
                };
                if msg == 0x113 {
                    panel.poll()
                } else {
                    panel.command(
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

pub(super) fn open(
    owner: Handle,
    history: ModelHistory,
    saved: ModelHistory,
    warning: Option<String>,
    ci: bool,
) -> Result<(), String> {
    drain();
    if OPENING.get() || DRAINING.get() || LAYOUT_ACTIVE.get() || RETIRED.get().is_some() {
        return Err("Дождитесь завершения действия в окне моделей.".into());
    }
    let existing = PANEL.with(|slot| {
        slot.try_borrow()
            .map(|slot| slot.as_ref().map(|p| p.hwnd))
            .map_err(|_| "Дождитесь завершения действия в окне моделей.")
    })?;
    if let Some(hwnd) = existing {
        unsafe {
            SetForegroundWindow(hwnd);
        }
        return Ok(());
    }
    if unsafe { IsWindow(owner) == 0 || IsWindowEnabled(owner) == 0 } {
        return Err("Сначала закройте другое окно настроек.".into());
    }
    let exe = recognition::companion()?;
    let serial = NEXT_SERIAL.with(|next| {
        let serial = next
            .get()
            .checked_add(1)
            .ok_or("Исчерпан номер окна моделей.")?;
        next.set(serial);
        Ok::<_, &str>(serial)
    })?;
    struct OpeningGuard;
    impl Drop for OpeningGuard {
        fn drop(&mut self) {
            OPENING.set(false);
            drain();
        }
    }
    OPENING.set(true);
    let _opening = OpeningGuard;
    let name = wide("Pianino.Neon.Models");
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
            return Err("Не удалось создать окно моделей.".into());
        }
        REGISTERED.set(true);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            EX,
            name.as_ptr(),
            wide("Pianino Studio · Модели распознавания").as_ptr(),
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
        return Err("Не удалось открыть окно моделей.".into());
    }
    PANEL.with(|s| {
        s.replace(Some(Panel {
            hwnd,
            owner,
            serial,
            font: 0,
            exe,
            plan: None,
            checked: None,
            pending: None,
            closing: false,
            history,
            saved,
            offer: None,
            ci,
        }))
    });
    let identity = PanelIdentity {
        hwnd,
        owner,
        serial,
    };
    IDENTITY.set(Some(identity));
    for c in controls() {
        if !identity.alive() {
            return Err(OPEN_ABORTED.into());
        }
        if unsafe {
            CreateWindowExW(
                0,
                wide(c.class).as_ptr(),
                wide(c.text).as_ptr(),
                0x50000000 | c.style,
                0,
                0,
                0,
                0,
                hwnd,
                c.id,
                module,
                0,
            )
        } == 0
        {
            unsafe {
                DestroyWindow(hwnd);
            }
            return Err("Не удалось создать элементы окна моделей.".into());
        }
        if !identity.alive() {
            return Err(OPEN_ABORTED.into());
        }
        if c.class == "EDIT" {
            unsafe {
                SendMessageW(child(hwnd, c.id), 0xc5, 32768, 0);
            }
        }
    }
    layout(hwnd);
    if !identity.alive() {
        return Err(OPEN_ABORTED.into());
    }
    theme::refresh(hwnd);
    if !identity.alive() {
        return Err(OPEN_ABORTED.into());
    }
    // Keep a retired worker's reply until an entire replacement window has
    // opened successfully. A concurrent native destroy must not consume it.
    let closed_work = CLOSED_WORK.with(|slot| slot.borrow().clone());
    let warning = match (warning, closed_work.as_deref()) {
        (Some(warning), Some(result)) => Some(format!("{warning}\n{result}")),
        (None, Some(result)) => Some(result.to_owned()),
        (warning, None) => warning,
    };
    put(
        hwnd,
        STATUS,
        if let Some(error) = warning.as_deref() {
            error
        } else if option_env!("PN_MODEL_ANCHOR").is_none() {
            NO_PUBLISHER
        } else if option_env!("PN_MODEL_CHANNEL").is_none() {
            "Доверенный сетевой канал не настроен. Локальные подписанные пакеты доступны."
        } else {
            "Проверьте подписанный канал нужного движка или выберите локальный ZIP. Установка и использование выполняются явно."
        },
    );
    if !identity.alive() {
        return Err(OPEN_ABORTED.into());
    }
    let selected = PANEL.with(|s| {
        let slot = s.borrow();
        let panel = slot
            .as_ref()
            .filter(|p| p.identity() == identity)
            .ok_or(OPEN_ABORTED)?;
        Ok::<_, &str>(
            panel
                .history
                .active()
                .or_else(|| panel.saved.active())
                .map(|active| active.root().to_owned()),
        )
    })?;
    if let Some(active) = selected {
        put(hwnd, CURRENT, &active.to_string_lossy());
    }
    PANEL.with(|s| {
        let slot = s.borrow();
        let panel = slot
            .as_ref()
            .filter(|p| p.identity() == identity && identity.alive())
            .ok_or(OPEN_ABORTED)?;
        panel.selection_labels();
        if identity.alive() {
            panel.update();
        }
        Ok::<_, &str>(())
    })?;
    if !identity.alive() {
        return Err(OPEN_ABORTED.into());
    }
    if unsafe { SetTimer(hwnd, 1, 80, 0) } == 0 {
        unsafe { DestroyWindow(hwnd) };
        return Err("Не удалось запустить проверку завершения операции с моделями.".into());
    }
    MODAL_OWNER.set(owner);
    unsafe {
        EnableWindow(owner, 0);
    }
    if !identity.alive() {
        return Err(OPEN_ABORTED.into());
    }
    unsafe {
        ShowWindow(hwnd, 5);
    }
    if !identity.alive() {
        return Err(OPEN_ABORTED.into());
    }
    unsafe {
        SetForegroundWindow(hwnd);
    }
    if !identity.alive() {
        return Err(OPEN_ABORTED.into());
    }
    unsafe {
        SetFocus(child(hwnd, SOURCE));
    }
    if !identity.alive() {
        return Err(OPEN_ABORTED.into());
    }
    if closed_work.is_some() {
        CLOSED_WORK.with(|slot| slot.take());
    }
    Ok(())
}

pub(super) fn busy() -> bool {
    OPENING.get()
        || DRAINING.get()
        || LAYOUT_ACTIVE.get()
        || RETIRED.get().is_some()
        || PANEL.with(|slot| {
            slot.try_borrow().map_or(true, |slot| {
                slot.as_ref()
                    .is_some_and(|p| p.pending.is_some() || p.closing)
            })
        })
}
pub(super) fn close_guard() -> bool {
    if OPENING.get() || DRAINING.get() || LAYOUT_ACTIVE.get() || RETIRED.get().is_some() {
        return false;
    }
    PANEL.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else {
            return false;
        };
        let Some(p) = s.as_mut() else {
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
    if !close_guard() {
        return;
    }
    if let Some(hwnd) = PANEL.with(|s| s.borrow().as_ref().map(|p| p.hwnd)) {
        unsafe {
            DestroyWindow(hwnd);
        }
    }
    drain();
}

/// Final teardown after the message pump and every native callback have
/// unwound. Ordinary window closure continues to use close_all()/drain().
pub(super) fn shutdown() {
    if DRAINING.replace(true) {
        return;
    }
    let _guard = DrainGuard;
    // Take ownership without retaining a RefCell borrow across DestroyWindow.
    // No subsequent message or best-effort TLS destructor is needed to join.
    let panel = PANEL.with(|slot| slot.take());
    let window = IDENTITY.get().map_or(0, |identity| identity.hwnd);
    if window != 0 {
        unsafe { DestroyWindow(window) };
    }
    IDENTITY.set(None);
    RETIRED.set(None);
    MODAL_OWNER.set(0);
    let timer = REAP_TIMER.replace(0);
    if timer != 0 {
        unsafe { KillTimer(0, timer) };
    }
    if let Some(mut panel) = panel {
        if let Some(result) = panel.finish_owned_work() {
            CLOSED_WORK.with(|slot| slot.replace(Some(result)));
        }
        // Command cancellation has its existing budget/grace, while final
        // Process drop waits for OS-confirmed exit without a hard deadline.
        drop(panel);
    }
}

pub(super) fn dialog_message(message: &mut Msg) -> bool {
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
    let Some(hwnd) = PANEL.with(|s| s.try_borrow().ok().and_then(|s| s.as_ref().map(|p| p.hwnd)))
    else {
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
