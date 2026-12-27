//! Owned, non-modal browser windows. Web content never receives App or a host
//! command surface. Only the native transfer button queues immutable material.
use super::{
    browser::{self, Host, Phase, View},
    *,
};
use crate::{
    catalog::SourceId,
    catalog_browser::{self, Material, Page},
};
use pianino_midi::project_file::sha256;
use std::{
    collections::VecDeque,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};

pub(super) const TRANSFER: u32 = 0x8077;
const TIMER: usize = 1;
const ADDRESS: usize = 200;
const CI_ACTION: u32 = 0x8170;
const CI_METRIC: u32 = 0x8171;
const CLASS: &str = "Pianino.Neon.WebView2";

thread_local! {
    static WINDOWS: RefCell<Vec<Rc<RefCell<Window>>>> = const { RefCell::new(Vec::new()) };
    static TRANSFERS: RefCell<VecDeque<Transfer>> = const { RefCell::new(VecDeque::new()) };
    static RETIRING: RefCell<Vec<Parsing>> = const { RefCell::new(Vec::new()) };
    static REGISTERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[derive(Clone)]
struct Identity {
    provider: SourceId,
    generation: u64,
    navigation: u64,
    url: String,
}
impl Identity {
    fn matches(&self, view: &View) -> bool {
        view.phase == Phase::Ready
            && !view.navigating
            && view.capture_ready
            && view.generation == self.generation
            && view.navigation_id == Some(self.navigation)
            && view.canonical_url.as_deref() == Some(self.url.as_str())
            && view.http_status == Some(200)
            && view.profile.is_absolute()
    }
}
struct Parsing {
    identity: Identity,
    cancel: Arc<AtomicBool>,
    handle: JoinHandle<Result<Page, String>>,
}
struct Sequence {
    identity: Identity,
    request: u64,
    title: Option<String>,
    api: String,
}
struct Transfer {
    window: Handle,
    owner: Handle,
    identity: Identity,
    material: Material,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FirstStart {
    Pending,
    Stopped,
    Dispatched,
}
impl FirstStart {
    fn take(&mut self) -> bool {
        if *self != Self::Pending {
            return false;
        }
        *self = Self::Dispatched;
        true
    }

    fn stop(&mut self) -> bool {
        if *self != Self::Pending {
            return false;
        }
        *self = Self::Stopped;
        true
    }
}

struct Window {
    first_start: FirstStart,
    hwnd: Handle,
    owner: Handle,
    provider: SourceId,
    ci: bool,
    profile_root: PathBuf,
    fixture_origin: Option<String>,
    host: Option<Host>,
    address: Handle,
    controls: Vec<(usize, Handle)>,
    font: Handle,
    brush: Handle,
    url: String,
    note: String,
    error: bool,
    parsing: Option<Parsing>,
    sequence: Option<Sequence>,
    ready: Option<(Identity, Material)>,
    html_request: Option<u64>,
    attempted: Option<(u64, u64)>,
    html_digest: [u8; 32],
    original_digest: [u8; 32],
    html_bytes: usize,
    sequence_bytes: usize,
    transfers: u64,
    failures: u64,
    popups: u64,
    parses: u64,
    restarts: u64,
    cache_confirming: bool,
}

#[repr(C)]
struct DrawItem {
    kind: u32,
    id: u32,
    item: u32,
    action: u32,
    state: u32,
    hwnd: Handle,
    dc: Handle,
    rect: Rect,
    data: usize,
}
#[repr(C)]
struct MinMax {
    reserved: [i32; 2],
    maximum: [i32; 2],
    position: [i32; 2],
    minimum_track: [i32; 2],
    maximum_track: [i32; 2],
}
#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn PostMessageW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> i32;
    fn GetWindowTextW(hwnd: Handle, text: *mut u16, count: i32) -> i32;
    fn GetWindowTextLengthW(hwnd: Handle) -> i32;
    fn GetFocus() -> Handle;
    fn SetFocus(hwnd: Handle) -> Handle;
    fn SetForegroundWindow(hwnd: Handle) -> i32;
    fn EnableWindow(hwnd: Handle, enable: i32) -> i32;
    fn FillRect(dc: Handle, rect: *const Rect, brush: Handle) -> i32;
    fn DrawTextW(dc: Handle, text: *const u16, len: i32, rect: *mut Rect, flags: u32) -> i32;
    fn DrawFocusRect(dc: Handle, rect: *const Rect) -> i32;
    fn GetAncestor(hwnd: Handle, flags: u32) -> Handle;
    fn IsDialogMessageW(hwnd: Handle, message: *mut Msg) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateSolidBrush(color: u32) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn SetTextColor(dc: Handle, color: u32) -> u32;
    fn SetBkColor(dc: Handle, color: u32) -> u32;
    fn SetBkMode(dc: Handle, mode: i32) -> i32;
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
}
#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(
        hwnd: Handle,
        verb: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show: i32,
    ) -> isize;
}

fn window(hwnd: Handle) -> Option<Rc<RefCell<Window>>> {
    WINDOWS.with(|windows| {
        windows
            .borrow()
            .iter()
            .find(|window| window.try_borrow().is_ok_and(|window| window.hwnd == hwnd))
            .cloned()
    })
}
fn title(provider: SourceId) -> &'static str {
    match provider {
        SourceId::OnlineSequencer => "Online Sequencer — Pianino Studio",
        _ => "Virtual Piano — Pianino Studio",
    }
}
fn observed_sequence_url(page: &str, api: &str) -> Option<String> {
    let scheme = if page.starts_with("https://") {
        "https://"
    } else if page.starts_with("http://127.0.0.1:") {
        "http://"
    } else {
        return None;
    };
    let rest = page.strip_prefix(scheme)?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let path = api.strip_prefix("https://onlinesequencer.net/")?;
    Some(format!("{scheme}{authority}/{path}"))
}
fn text(hwnd: Handle) -> Result<String, String> {
    let length = unsafe { GetWindowTextLengthW(hwnd) };
    if !(0..=2048).contains(&length) {
        return Err("Адрес слишком длинный.".into());
    }
    let mut buffer = vec![0; length as usize + 1];
    let count = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    String::from_utf16(&buffer[..count.max(0) as usize])
        .map_err(|_| "Не удалось прочитать адрес.".into())
}
fn bounds(hwnd: Handle) -> Rect {
    let mut rect = Rect::default();
    unsafe {
        GetClientRect(hwnd, &mut rect);
    }
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as i32;
    let px = |value| value * dpi / 96;
    Rect {
        l: px(12),
        t: px(86),
        r: (rect.r - px(12)).max(px(100)),
        b: (rect.b - px(66)).max(px(126)),
    }
}

/// U05 returns to an existing provider window without navigating, reading
/// page material, or accepting a cache plan on the caller's behalf.
pub(super) fn focus_cache(owner: Handle, provider: SourceId) -> Result<(), String> {
    let existing = WINDOWS.with(|windows| {
        windows.borrow().iter().find(|window| {
            window.try_borrow().is_ok_and(|window| window.owner == owner && window.provider == provider)
        }).cloned()
    }).ok_or_else(|| format!("Сначала откройте {} во встроенном браузере каталога. Его кэш управляется в отдельном окне сайта.", title(provider)))?;
    let (hwnd, focus) = {
        let window = existing
            .try_borrow()
            .map_err(|_| "Окно сайта занято. Повторите переход.")?;
        let focus = if window.cache_idle() {
            window
                .controls
                .iter()
                .find(|(id, _)| *id == 11)
                .map_or(window.hwnd, |(_, control)| *control)
        } else {
            window.hwnd
        };
        (window.hwnd, focus)
    };
    // No RefCell borrow survives the synchronous native focus notifications.
    unsafe {
        ShowWindow(hwnd, 5);
        SetForegroundWindow(hwnd);
        SetFocus(focus);
    }
    Ok(())
}

pub(super) fn open(
    owner: Handle,
    provider: SourceId,
    root: &Path,
    url: &str,
    ci: bool,
) -> Result<(), String> {
    browser::startup_mark("open_begin");
    if !matches!(provider, SourceId::OnlineSequencer | SourceId::VirtualPiano) {
        return Err("Встроенное окно доступно для Online Sequencer и Virtual Piano.".into());
    }
    let existing = WINDOWS.with(|windows| {
        windows
            .borrow()
            .iter()
            .find(|window| {
                window
                    .try_borrow()
                    .is_ok_and(|window| window.provider == provider && window.owner == owner)
            })
            .cloned()
    });
    if let Some(existing) = existing {
        let mut window = existing
            .try_borrow_mut()
            .map_err(|_| "Окно сайта занято. Повторите переход.")?;
        window.navigate(url)?;
        unsafe {
            ShowWindow(window.hwnd, 5);
            SetForegroundWindow(window.hwnd);
        }
        return Ok(());
    }
    browser::startup_mark("window_begin");
    let class_name = wide(CLASS);
    let module = unsafe { GetModuleHandleW(null()) };
    if !REGISTERED.with(|value| value.get()) {
        let class = Class {
            size: size_of::<Class>() as u32,
            style: 3,
            proc: procedure,
            cls: 0,
            extra: 0,
            module,
            icon: 0,
            cursor: unsafe { LoadCursorW(0, 32512) },
            background: 0,
            menu: null(),
            name: class_name.as_ptr(),
            small: 0,
        };
        if unsafe { RegisterClassExW(&class) } == 0 {
            return Err("Не удалось зарегистрировать окно сайта.".into());
        }
        REGISTERED.with(|value| value.set(true));
    }
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            wide(title(provider)).as_ptr(),
            0x02cf0000,
            i32::MIN,
            0,
            1100,
            760,
            owner,
            0,
            module,
            0,
        )
    };
    if hwnd == 0 {
        return Err("Не удалось создать окно сайта.".into());
    }
    let address = unsafe {
        CreateWindowExW(
            0x200,
            wide("EDIT").as_ptr(),
            wide(url).as_ptr(),
            0x50810080,
            12,
            50,
            900,
            28,
            hwnd,
            ADDRESS,
            module,
            0,
        )
    };
    if address == 0 {
        unsafe {
            DestroyWindow(hwnd);
        }
        return Err("Не удалось создать поле адреса сайта.".into());
    }
    unsafe {
        SendMessageW(address, 0xc5, 2048, 0);
    }
    let labels = [
        (1, "Назад"),
        (2, "Вперёд"),
        (3, "Обновить"),
        (4, "Стоп"),
        (5, "Прочитать"),
        (6, "В каталог"),
        (9, "Внешний браузер"),
        (8, "Перейти"),
        (11, "Кэш…"),
    ];
    let mut controls = Vec::new();
    for (id, label) in labels {
        let control = unsafe {
            CreateWindowExW(
                0,
                wide("BUTTON").as_ptr(),
                wide(label).as_ptr(),
                0x5001000b,
                0,
                0,
                1,
                1,
                hwnd,
                id,
                module,
                0,
            )
        };
        if control == 0 {
            unsafe {
                DestroyWindow(hwnd);
            }
            return Err("Не удалось создать управление сайтом.".into());
        }
        controls.push((id, control));
    }
    let origin = ci
        .then(|| std::env::var("PIANINO_BROWSER_FIXTURE_ORIGIN").ok())
        .flatten();
    let window = Rc::new(RefCell::new(Window {
        first_start: FirstStart::Pending,
        hwnd,
        owner,
        provider,
        ci,
        profile_root: root.to_owned(),
        fixture_origin: origin,
        host: None,
        address,
        controls,
        font: 0,
        brush: unsafe { CreateSolidBrush(canvas::bgr(canvas::SURFACE)) },
        url: url.into(),
        note: "Открываем установленный Microsoft WebView2…".into(),
        error: false,
        parsing: None,
        sequence: None,
        ready: None,
        html_request: None,
        attempted: None,
        html_digest: [0; 32],
        original_digest: [0; 32],
        html_bytes: 0,
        sequence_bytes: 0,
        transfers: 0,
        failures: 0,
        popups: 0,
        parses: 0,
        restarts: 0,
        cache_confirming: false,
    }));
    WINDOWS.with(|windows| windows.borrow_mut().push(window.clone()));
    browser::startup_mark("window_end");
    {
        let mut window = window.borrow_mut();
        window.layout();
        window.controls();
    }
    // Return from the catalog command with a real visible shell. Start
    // WebView2 on a later message-pump turn, still on this very STA.
    // No nested pump, cross-thread COM, or synchronous wait for a callback.
    browser::startup_mark("show_begin");
    unsafe {
        ShowWindow(hwnd, 5);
        SetForegroundWindow(hwnd);
    }
    if unsafe { SetTimer(hwnd, TIMER, 100, 0) } == 0 {
        let mut window = window.borrow_mut();
        window.first_start = FirstStart::Dispatched;
        window.fail("Не удалось запланировать открытие сайта. Нажмите «Повторить».".into());
        window.controls();
        invalidate(hwnd);
    }
    browser::startup_mark("open_end");
    Ok(())
}

impl Window {
    /// A cancelled or already dispatched first start ignores even an old
    /// queued WM_TIMER. A closed window has no Window entry to dispatch.
    fn dispatch_first_start(&mut self) {
        if !self.first_start.take() {
            return;
        }
        browser::startup_mark("host_begin");
        let url = self.url.clone();
        let host = self.create_host(&url);
        browser::startup_mark("host_end");
        match host {
            Ok(host) => self.host = Some(host),
            Err(error) => self.fail(error),
        }
        self.layout();
        self.controls();
    }

    fn create_host(&self, url: &str) -> Result<Host, String> {
        match &self.fixture_origin {
            Some(origin) => Host::create_fixture(
                self.hwnd,
                browser::WAKE,
                self.provider,
                &self.profile_root,
                url,
                bounds(self.hwnd),
                origin,
                self.ci,
            ),
            None => Host::create(
                self.hwnd,
                browser::WAKE,
                self.provider,
                &self.profile_root,
                url,
                bounds(self.hwnd),
            ),
        }
    }
    fn restart(&mut self, url: &str) -> Result<(), String> {
        self.first_start = FirstStart::Dispatched;
        self.cancel_parse();
        self.sequence = None;
        self.ready = None;
        self.html_request = None;
        self.attempted = None;
        self.html_digest = [0; 32];
        self.original_digest = [0; 32];
        self.html_bytes = 0;
        self.sequence_bytes = 0;
        TRANSFERS.with(|pending| pending.borrow_mut().retain(|old| old.window != self.hwnd));
        if let Some(host) = self.host.take() {
            host.close();
        }
        // A new Rc/epoch is essential: callbacks belonging to the abandoned
        // startup must never attach a controller to this replacement host.
        self.restarts = self.restarts.saturating_add(1);
        match self.create_host(url) {
            Ok(host) => self.host = Some(host),
            Err(error) => {
                self.controls();
                return Err(error);
            }
        }
        self.url = url.into();
        self.note = "Открываем установленный Microsoft WebView2…".into();
        self.error = false;
        unsafe {
            SetWindowTextW(self.address, wide(url).as_ptr());
            SetTimer(self.hwnd, TIMER, 100, 0);
        }
        Ok(())
    }
    fn fail(&mut self, error: String) {
        self.cancel_parse();
        self.sequence = None;
        self.ready = None;
        self.html_request = None;
        self.note = error;
        self.error = true;
        self.failures = self.failures.saturating_add(1);
    }
    fn cancel_parse(&mut self) {
        if let Some(work) = &self.parsing {
            work.cancel.store(true, Ordering::Release);
        }
    }
    fn navigate(&mut self, url: &str) -> Result<(), String> {
        if self.cache_blocked() {
            return Err("Дождитесь завершения просмотра или очистки кэша сайта.".into());
        }
        if self.first_start == FirstStart::Pending {
            browser::validate_target(self.provider, url, self.fixture_origin.as_deref(), self.ci)?;
            self.url = url.into();
            unsafe {
                SetWindowTextW(self.address, wide(url).as_ptr());
            }
            return Ok(());
        }
        if self
            .host
            .as_ref()
            .is_none_or(|host| matches!(host.snapshot().phase, Phase::Failed | Phase::Stopped))
        {
            return self.restart(url);
        }
        let host = self.host.as_ref().ok_or_else(|| self.note.clone())?;
        host.navigate(url)?;
        self.cancel_parse();
        self.sequence = None;
        self.ready = None;
        self.attempted = None;
        self.url = url.into();
        self.error = false;
        self.note = "Загрузка страницы…".into();
        Ok(())
    }
    fn identity(view: &View, provider: SourceId) -> Option<Identity> {
        Some(Identity {
            provider,
            generation: view.generation,
            navigation: view.navigation_id?,
            url: view.canonical_url.clone()?,
        })
    }
    fn poll(&mut self) {
        if self.first_start == FirstStart::Pending {
            return;
        }
        let Some(host) = &self.host else {
            unsafe {
                KillTimer(self.hwnd, TIMER);
            }
            return;
        };
        host.poll();
        let view = host.snapshot();
        let events = host.take_events();
        if self
            .ready
            .as_ref()
            .is_some_and(|(identity, _)| !identity.matches(&view))
        {
            self.ready = None;
        }
        if self
            .sequence
            .as_ref()
            .is_some_and(|sequence| !sequence.identity.matches(&view))
        {
            self.sequence = None;
        }
        if self
            .parsing
            .as_ref()
            .is_some_and(|work| !work.identity.matches(&view))
        {
            self.cancel_parse();
        }
        if view.cache.pending || self.cache_confirming {
            // Keep the maintenance status while the selected page remains
            // visible. A background site event cannot claim completion.
        } else if view.navigating {
            self.error = false;
            self.note = "Загрузка страницы…".into();
        } else if view.phase == Phase::Ready && view.canonical_url.is_none() && view.error.is_none()
        {
            self.error = false;
            self.note =
                "Выберите композицию на сайте. После чтения её можно передать в каталог.".into();
        }
        if !view.url.is_empty() && self.url != view.url {
            self.url = view.url.clone();
            if unsafe { GetFocus() } != self.address {
                unsafe {
                    SetWindowTextW(self.address, wide(&self.url).as_ptr());
                }
            }
        }
        for event in events {
            match event {
                browser::Event::Changed => {}
                browser::Event::CacheFinished(result) => {
                    self.error = result.is_err();
                    self.note = match result {
                        Ok(()) => "WebView2 подтвердил очистку дискового кэша этого сайта. Число файлов и освобождённые байты API не сообщает; открытая страница может снова наполнить кэш.".into(),
                        Err(error) => error,
                    };
                }
                browser::Event::CacheWaiting => {
                    self.error = false;
                    self.note = "WebView2 всё ещё очищает кэш. Операция не отменяется этим API; дождитесь результата перед закрытием окна.".into();
                }
                browser::Event::Failed(error) => self.fail(error),
                browser::Event::Recovering(message) => {
                    self.note = message;
                }
                browser::Event::PopupBlocked(_url) => {
                    self.popups = self.popups.saturating_add(1);
                    self.note = "Сайт попытался открыть дополнительное окно. Для внешних страниц используйте внешний браузер.".into();
                }
                browser::Event::Captured(capture) => {
                    let identity = Identity {
                        provider: capture.provider,
                        generation: capture.generation,
                        navigation: capture.navigation_id,
                        url: capture.final_url.clone(),
                    };
                    if !identity.matches(&view)
                        || identity.provider != self.provider
                        || capture.http_status != 200
                        || self.html_request != Some(capture.request_id)
                        || capture.observed_url != view.url
                    {
                        continue;
                    }
                    self.html_request = None;
                    self.html_bytes = capture.html.len();
                    self.html_digest = sha256(&capture.html);
                    if self.parsing.is_some() {
                        self.fail("Предыдущее чтение страницы ещё завершается. Нажмите «Прочитать» снова.".into());
                        continue;
                    }
                    let cancel = Arc::new(AtomicBool::new(false));
                    let flag = cancel.clone();
                    let parsed = std::thread::Builder::new()
                        .name("catalog-browser-page".into())
                        .spawn(move || {
                            catalog_browser::page(
                                capture.provider,
                                &capture.initial_url,
                                &capture.final_url,
                                capture.http_status,
                                capture.html.into(),
                                &flag,
                            )
                        });
                    match parsed {
                        Ok(handle) => {
                            self.parsing = Some(Parsing {
                                identity,
                                cancel,
                                handle,
                            })
                        }
                        Err(_) => self.fail("Не удалось начать чтение страницы.".into()),
                    }
                }
                browser::Event::SequenceCaptured(capture) => {
                    let Some(sequence) = self.sequence.take() else {
                        continue;
                    };
                    if !sequence.identity.matches(&view)
                        || sequence.identity.provider != capture.provider
                        || sequence.identity.generation != capture.generation
                        || sequence.identity.navigation != capture.navigation_id
                        || sequence.identity.url != capture.initial_url
                        || sequence.identity.url != capture.final_url
                        || sequence.request != capture.request_id
                        || sequence.api != capture.request_url
                        || sequence.api != capture.response_url
                        || capture.http_status != 200
                        || capture.observed_url != view.url
                        || observed_sequence_url(&view.url, &sequence.api).as_deref()
                            != Some(capture.observed_response_url.as_str())
                    {
                        self.fail("Ответ композиции изменился во время передачи.".into());
                        continue;
                    }
                    self.sequence_bytes = capture.bytes.len();
                    match crate::catalog_material::browser_sequence(
                        capture.final_url,
                        sequence.title,
                        capture.bytes.into(),
                    ) {
                        Ok(material) => {
                            self.set_ready(sequence.identity, Material::Online(material))
                        }
                        Err(error) => self.fail(error.label().to_owned()),
                    }
                }
            }
        }
        if !view.navigating
            && let Some(error) = &view.error
            && self.note != *error
        {
            self.fail(error.clone());
        }
        if self
            .parsing
            .as_ref()
            .is_some_and(|work| work.handle.is_finished())
        {
            let work = self.parsing.take().unwrap();
            let current = !work.cancel.load(Ordering::Acquire) && work.identity.matches(&view);
            let result = work
                .handle
                .join()
                .unwrap_or_else(|_| Err("Чтение страницы прервалось.".into()));
            if current {
                self.parses = self.parses.saturating_add(1);
                match result {
                    Ok(Page::Virtual(material)) => {
                        self.set_ready(work.identity, Material::Virtual(material))
                    }
                    Ok(Page::Sequence { url, title, api }) if url == work.identity.url => {
                        match self.host.as_ref().unwrap().capture_sequence(&api) {
                            Ok(request) => {
                                self.sequence = Some(Sequence {
                                    identity: work.identity,
                                    request,
                                    title,
                                    api,
                                });
                                self.note = "Получаем композицию из открытой страницы…".into();
                            }
                            Err(error) => self.fail(error),
                        }
                    }
                    Ok(_) => self.fail("Страница относится к другой композиции.".into()),
                    Err(error) => self.fail(error),
                }
            }
        }
        let view = self.host.as_ref().unwrap().snapshot();
        if view.phase == Phase::Ready
            && !view.navigating
            && view.capture_ready
            && self.parsing.is_none()
            && self.sequence.is_none()
            && !view.capture_pending
            && !view.cache.pending
            && !self.cache_confirming
            && let Some(identity) = Self::identity(&view, self.provider)
            && self.provider.page_url(&identity.url).is_ok()
            && self.attempted != Some((identity.generation, identity.navigation))
        {
            self.attempted = Some((identity.generation, identity.navigation));
            self.capture();
        }
        self.controls();
        invalidate(self.hwnd);
        // Native events wake an idle site. Poll only an in-flight operation
        // (including the off-thread HTML parser), never repaint an idle page.
        if view.phase == Phase::Starting
            || view.navigating
            || view.capture_pending
            || view.cache.pending
            || self.parsing.is_some()
            || self.sequence.is_some()
        {
            unsafe {
                SetTimer(self.hwnd, TIMER, 100, 0);
            }
        } else {
            unsafe {
                KillTimer(self.hwnd, TIMER);
            }
        }
    }
    fn set_ready(&mut self, identity: Identity, material: Material) {
        self.original_digest = sha256(material.bytes());
        self.note = format!(
            "Готово: {}. Нажмите «В каталог» для подготовки партии.",
            material.title()
        );
        self.ready = Some((identity, material));
        self.error = false;
    }
    fn capture(&mut self) {
        self.ready = None;
        if self.parsing.is_some() || self.sequence.is_some() {
            return;
        }
        let result = self
            .host
            .as_ref()
            .ok_or("Встроенная среда недоступна.".to_owned())
            .and_then(|host| host.capture());
        match result {
            Ok(request) => {
                self.html_request = Some(request);
                self.error = false;
                self.note = "Читаем открытую страницу…".into();
            }
            Err(error) => self.fail(error),
        }
    }
    fn command(&mut self, command: usize) -> Result<(), String> {
        if self.first_start == FirstStart::Pending {
            if command != 4 {
                return Err("Дождитесь открытия сайта или нажмите «Стоп».".into());
            }
            self.first_start.stop();
            unsafe {
                KillTimer(self.hwnd, TIMER);
            }
            self.note = "Открытие сайта остановлено до запуска WebView2.".into();
            self.error = false;
            self.controls();
            invalidate(self.hwnd);
            return Ok(());
        }
        if self.cache_blocked() {
            return Err("Дождитесь завершения просмотра или очистки кэша сайта.".into());
        }
        match command {
            3 if self.host.as_ref().is_none_or(|host| {
                matches!(host.snapshot().phase, Phase::Failed | Phase::Stopped)
            }) =>
            {
                let url = self.url.clone();
                self.restart(&url)?;
            }
            1..=4 => {
                let host = self.host.as_ref().ok_or_else(|| self.note.clone())?;
                match command {
                    1 => host.back(),
                    2 => host.forward(),
                    3 => host.reload(),
                    _ => host.stop(),
                }?;
                let stopped_startup = host.snapshot().phase == Phase::Stopped;
                self.cancel_parse();
                self.sequence = None;
                self.ready = None;
                self.attempted = None;
                self.note = if command == 4 {
                    if stopped_startup {
                        "Открытие сайта остановлено. Нажмите «Повторить», чтобы открыть его заново."
                    } else {
                        "Загрузка остановлена."
                    }
                } else {
                    "Загрузка страницы…"
                }
                .into();
                self.error = false;
            }
            5 => self.capture(),
            6 => {
                let (identity, material) = self
                    .ready
                    .as_ref()
                    .ok_or("Сначала дождитесь чтения композиции.")?;
                if !self
                    .host
                    .as_ref()
                    .is_some_and(|host| identity.matches(&host.snapshot()))
                {
                    return Err("Страница изменилась. Прочитайте её снова.".into());
                }
                let transfer = Transfer {
                    window: self.hwnd,
                    owner: self.owner,
                    identity: identity.clone(),
                    material: material.clone(),
                };
                TRANSFERS.with(|pending| {
                    let mut pending = pending.borrow_mut();
                    pending.retain(|old| old.window != self.hwnd);
                    if pending.len() < 2 {
                        pending.push_back(transfer);
                    }
                });
                if unsafe { PostMessageW(self.owner, TRANSFER, 0, 0) } == 0 {
                    return Err("Не удалось передать страницу в каталог.".into());
                }
                self.note = "Передаём композицию в каталог…".into();
            }
            7 => self
                .host
                .as_ref()
                .ok_or_else(|| self.note.clone())?
                .focus()?,
            8 => {
                let url = text(self.address)?;
                self.navigate(url.trim())?;
            }
            10 if self.ci && self.fixture_origin.is_some() => {
                // Queue a real environment creation and the normal Stop in
                // the same UI turn, before its asynchronous callback arrives.
                // The next native callback is still delivered by WebView2.
                let url = self.url.clone();
                self.restart(&url)?;
                if self.host.as_ref().unwrap().snapshot().phase != Phase::Starting {
                    return Err("CI: создание WebView2 не осталось асинхронным.".into());
                }
                self.command(4)?;
            }
            _ => return Err("Неизвестное действие браузера.".into()),
        }
        self.controls();
        invalidate(self.hwnd);
        Ok(())
    }
    fn cache_blocked(&self) -> bool {
        self.cache_confirming
            || self
                .host
                .as_ref()
                .is_some_and(|host| host.snapshot().cache.pending)
    }
    fn cache_idle(&self) -> bool {
        !self.cache_blocked()
            && self.parsing.is_none()
            && self.sequence.is_none()
            && self.html_request.is_none()
            && self.host.as_ref().is_some_and(|host| {
                let view = host.snapshot();
                view.phase == Phase::Ready && !view.navigating && !view.capture_pending
            })
            && TRANSFERS.with(|queue| {
                queue
                    .try_borrow()
                    .is_ok_and(|queue| !queue.iter().any(|transfer| transfer.window == self.hwnd))
            })
            && !retiring_busy()
    }
    fn command_error(&mut self, error: String) {
        if self.first_start == FirstStart::Pending {
            // Reject unexpected commands without abandoning the pending
            // startup or converting a loading shell into a failure.
            self.note = error;
        } else if self.cache_blocked() {
            self.note = error;
            self.error = true;
        } else {
            self.fail(error);
        }
    }
    fn controls(&self) {
        let view = self.host.as_ref().map(Host::snapshot);
        let blocked = self.cache_confirming || view.as_ref().is_some_and(|v| v.cache.pending);
        let starting = self.first_start == FirstStart::Pending;
        for (id, control) in &self.controls {
            if *id == 3 {
                let label = if !starting
                    && view
                        .as_ref()
                        .is_none_or(|v| matches!(v.phase, Phase::Failed | Phase::Stopped))
                {
                    "Повторить"
                } else {
                    "Обновить"
                };
                if text(*control).ok().as_deref() != Some(label) {
                    unsafe { SetWindowTextW(*control, wide(label).as_ptr()) };
                }
            }
            let enabled = match *id {
                _ if starting => *id == 4 || (*id == 9 && !self.ci),
                1 => view
                    .as_ref()
                    .is_some_and(|v| v.phase == Phase::Ready && v.can_back),
                2 => view
                    .as_ref()
                    .is_some_and(|v| v.phase == Phase::Ready && v.can_forward),
                3 | 8 => view.as_ref().is_none_or(|v| {
                    matches!(v.phase, Phase::Ready | Phase::Failed | Phase::Stopped)
                }),
                4 => {
                    view.as_ref()
                        .is_some_and(|v| v.navigating || v.capture_pending)
                        || self.parsing.is_some()
                        || self.sequence.is_some()
                }
                5 => {
                    view.as_ref()
                        .is_some_and(|v| v.capture_ready && !v.capture_pending && !v.navigating)
                        && self.parsing.is_none()
                        && self.sequence.is_none()
                }
                6 => self.ready.as_ref().is_some_and(|(identity, _)| {
                    view.as_ref().is_some_and(|v| identity.matches(v))
                }),
                9 => !self.ci,
                11 => self.cache_idle(),
                _ => true,
            };
            unsafe {
                EnableWindow(*control, i32::from(enabled && !blocked));
            }
        }
        unsafe {
            EnableWindow(self.address, i32::from(!blocked && !starting));
        }
    }
    fn layout(&mut self) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as i32;
        let px = |value| value * dpi / 96;
        let mut rect = Rect::default();
        unsafe {
            GetClientRect(self.hwnd, &mut rect);
        }
        let font = unsafe {
            CreateFontW(
                -px(14),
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
        if font != 0 {
            let old = self.font;
            self.font = font;
            for (_, handle) in &self.controls {
                unsafe {
                    SendMessageW(*handle, 0x30, font, 1);
                }
            }
            unsafe {
                SendMessageW(self.address, 0x30, font, 1);
            }
            if old != 0 {
                unsafe {
                    DeleteObject(old);
                }
            }
        }
        let mut x = px(12);
        for (id, control) in &self.controls {
            let width = px(match *id {
                1 => 64,
                2 => 72,
                3 => 90,
                4 => 64,
                5 => 110,
                6 => 116,
                9 => 150,
                _ => 84,
            });
            let (left, top) = if matches!(*id, 8 | 11) {
                (rect.r - px(if *id == 8 { 96 } else { 186 }), px(48))
            } else {
                (x, px(10))
            };
            unsafe {
                SetWindowPos(*control, 0, left, top, width, px(28), 0x14);
            }
            if !matches!(*id, 8 | 11) {
                x += width + px(6);
            }
        }
        unsafe {
            SetWindowPos(
                self.address,
                0,
                px(12),
                px(48),
                (rect.r - px(210)).max(px(100)),
                px(28),
                0x14,
            );
        }
        if let Some(host) = &self.host {
            let _ = host.resize(bounds(self.hwnd));
        }
        invalidate(self.hwnd);
    }
    fn paint(&self, dc: Handle) {
        let mut rect = Rect::default();
        unsafe {
            GetClientRect(self.hwnd, &mut rect);
        }
        let brush = unsafe { CreateSolidBrush(canvas::bgr(canvas::BG)) };
        unsafe {
            FillRect(dc, &rect, brush);
            DeleteObject(brush);
            SetBkMode(dc, 1);
            SetTextColor(
                dc,
                canvas::bgr(if self.error { 0xffb0b0 } else { canvas::MUTED }),
            );
        }
        let old = unsafe { SelectObject(dc, self.font) };
        let area = bounds(self.hwnd);
        let mut status = Rect {
            l: area.l,
            t: area.b + 10,
            r: area.r,
            b: rect.b - 6,
        };
        unsafe {
            DrawTextW(dc, wide(&self.note).as_ptr(), -1, &mut status, 0x10 | 0x800);
        }
        if self
            .host
            .as_ref()
            .is_none_or(|host| matches!(host.snapshot().phase, Phase::Failed | Phase::Stopped))
        {
            let mut center = Rect {
                l: area.l + 24,
                t: area.t + 40,
                r: area.r - 24,
                b: area.b - 20,
            };
            let message = if self.first_start == FirstStart::Pending {
                format!("Подготовка встроенного сайта\n\n{}", self.note)
            } else {
                let heading = if self.first_start == FirstStart::Stopped
                    || self
                        .host
                        .as_ref()
                        .is_some_and(|host| host.snapshot().phase == Phase::Stopped)
                {
                    "Открытие сайта остановлено"
                } else {
                    "Встроенный сайт недоступен"
                };
                format!(
                    "{heading}\n\n{}\n\nНажмите «Повторить», чтобы заново открыть сайт в прежнем профиле. Остальные функции Studio доступны; есть кнопка «Внешний браузер».",
                    self.note
                )
            };
            unsafe {
                DrawTextW(dc, wide(&message).as_ptr(), -1, &mut center, 0x10 | 0x800);
            }
        }
        unsafe {
            SelectObject(dc, old);
        }
    }
    fn metric(&self, metric: usize) -> isize {
        let view = self.host.as_ref().map(Host::snapshot);
        match metric {
            0 => view.as_ref().map_or(
                match self.first_start {
                    FirstStart::Pending => 0,
                    FirstStart::Stopped => 4,
                    FirstStart::Dispatched => 2,
                },
                |v| match v.phase {
                    Phase::Starting => 0,
                    Phase::Ready => 1,
                    Phase::Failed => 2,
                    Phase::Closed => 3,
                    Phase::Stopped => 4,
                },
            ),
            1 => isize::from(
                self.first_start == FirstStart::Pending
                    || view.as_ref().is_some_and(|v| v.navigating),
            ),
            2 => isize::from(
                view.as_ref().is_some_and(|v| v.capture_pending)
                    || self.parsing.is_some()
                    || self.sequence.is_some(),
            ),
            3 => self.ready.as_ref().map_or(0, |(_, material)| {
                if material.source() == SourceId::OnlineSequencer {
                    1
                } else {
                    2
                }
            }),
            4 => isize::from(self.error),
            5 => self.html_bytes as isize,
            6 => self.sequence_bytes as isize,
            7 => view
                .as_ref()
                .and_then(|v| v.navigation_id)
                .map_or(-1, |id| id as isize),
            8 => isize::from(view.as_ref().is_some_and(|v| v.can_back)),
            9 => isize::from(view.as_ref().is_some_and(|v| v.can_forward)),
            10 => view.as_ref().and_then(|v| v.http_status).unwrap_or(0) as isize,
            11 => self.transfers as isize,
            12 => self.failures as isize,
            13 => self.popups as isize,
            14 => {
                if self.provider == SourceId::OnlineSequencer {
                    1
                } else {
                    2
                }
            }
            15 => view.as_ref().map_or(0, |v| v.generation as isize),
            16..=19 => view
                .as_ref()
                .and_then(|v| v.runtime_version.split('.').nth(metric - 16)?.parse().ok())
                .unwrap_or(0),
            20..=27 => u32::from_le_bytes(
                self.original_digest[(metric - 20) * 4..(metric - 19) * 4]
                    .try_into()
                    .unwrap(),
            ) as isize,
            28..=35 => u32::from_le_bytes(
                self.html_digest[(metric - 28) * 4..(metric - 27) * 4]
                    .try_into()
                    .unwrap(),
            ) as isize,
            36 => self.parses as isize,
            37 => self.restarts as isize,
            38 => view.as_ref().map_or(0, |v| v.browser_process_id as isize),
            39 => view.as_ref().map_or(0, |v| v.startup_completions as isize),
            40 => view
                .as_ref()
                .map_or(0, |v| v.stale_startup_completions as isize),
            41 => view
                .as_ref()
                .and_then(|v| v.last_process_failure)
                .map_or(-1, |v| v as isize),
            42 => view.as_ref().map_or(0, |v| v.automatic_recoveries as isize),
            43 => isize::from(view.as_ref().is_some_and(|v| v.cache.pending)),
            44 => view.as_ref().map_or(0, |v| v.cache.requests as isize),
            45 => view.as_ref().map_or(0, |v| v.cache.succeeded as isize),
            46 => view.as_ref().map_or(0, |v| v.cache.failed as isize),
            47 => view
                .as_ref()
                .and_then(|v| v.cache.last_hresult)
                .map_or(-1, |hr| hr as isize),
            48 => isize::from(self.cache_confirming),
            // Bounded UTF-16 reads expose the same visible status to the CI
            // observer. No cross-process pointer, path lookup or action.
            49 => self.note.encode_utf16().take(1024).count() as isize,
            50..=1073 => self
                .note
                .encode_utf16()
                .nth(metric - 50)
                .map_or(-1, |unit| unit as isize),
            _ => -1,
        }
    }
}

pub(super) fn receive(owner: Handle, app: &mut App) {
    let pending = TRANSFERS.with(|queue| {
        let mut queue = queue.borrow_mut();
        let at = queue.iter().position(|pending| pending.owner == owner)?;
        queue.remove(at)
    });
    let Some(pending) = pending else {
        return;
    };
    let Some(window) = window(pending.window) else {
        return;
    };
    let current = window.try_borrow().is_ok_and(|window| {
        window
            .host
            .as_ref()
            .is_some_and(|host| pending.identity.matches(&host.snapshot()))
    });
    let result = if current {
        catalog::accept_browser(owner, app, pending.material)
    } else {
        Err("Передача отменена: окно или композиция изменились.".into())
    };
    if let Ok(mut window) = window.try_borrow_mut() {
        match result {
            Ok(()) => {
                window.transfers = window.transfers.saturating_add(1);
                window.note = "Композиция передана. Подготовка, прослушивание и сохранение доступны в каталоге Studio.".into();
                window.error = false;
            }
            Err(error) => window.fail(error),
        }
        invalidate(window.hwnd);
    }
}

fn retiring_busy() -> bool {
    RETIRING.with(|slot| {
        slot.try_borrow().map_or(true, |work| {
            work.iter().any(|work| !work.handle.is_finished())
        })
    })
}

pub(super) fn busy(owner: Handle) -> bool {
    WINDOWS.with(|slot| {
        slot.try_borrow().map_or(true, |windows| {
            windows.iter().any(|window| {
                window.try_borrow().map_or(true, |window| {
                    window.owner == owner
                        && (window.first_start == FirstStart::Pending
                            || window.cache_confirming
                            || window.parsing.is_some()
                            || window.sequence.is_some()
                            || window.html_request.is_some()
                            || window.host.as_ref().is_some_and(|host| host.busy()))
                })
            })
        })
    }) || TRANSFERS.with(|slot| {
        slot.try_borrow().map_or(true, |transfers| {
            transfers.iter().any(|transfer| transfer.owner == owner)
        })
    }) || retiring_busy()
}

/// Normal application/window close waits for the real completion. WebView2
/// documents that destroying a WebView early may drop its callback. This guard
/// never pumps COM or waits synchronously while App is mutably borrowed.
pub(super) fn close_guard(owner: Handle) -> bool {
    WINDOWS.with(|slot| {
        let Ok(windows) = slot.try_borrow() else { return false; };
        let mut allowed = true;
        for window in windows.iter() {
            let Ok(mut window) = window.try_borrow_mut() else {
                allowed = false;
                continue;
            };
            if window.owner == owner && window.cache_blocked() {
                window.note = "Дождитесь результата очистки кэша или закройте её подтверждение, затем повторите закрытие Studio.".into();
                invalidate(window.hwnd);
                allowed = false;
            }
        }
        allowed
    })
}

fn confirm_cache(hwnd: Handle) -> isize {
    let plan = {
        let Some(window) = window(hwnd) else {
            return 0;
        };
        let Ok(mut window) = window.try_borrow_mut() else {
            return 0;
        };
        if !window.cache_idle() {
            window.note =
                "Дождитесь завершения загрузки, чтения и передачи этого сайта перед очисткой кэша."
                    .into();
            window.error = true;
            invalidate(hwnd);
            return 0;
        }
        match window.host.as_ref().unwrap().cache_plan() {
            Ok(plan) => {
                window.cache_confirming = true;
                window.controls();
                plan
            }
            Err(error) => {
                window.note = error;
                window.error = true;
                invalidate(hwnd);
                return 0;
            }
        }
    };
    // Native modal loop runs with no App, Window or Host RefCell borrow. The
    // exact profile lease stays in this local plan; Cancel is the default.
    let accepted = unsafe {
        MessageBoxW(
            hwnd,
            wide(&plan.preview).as_ptr(),
            wide("Очистка кэша сайта — Pianino Studio").as_ptr(),
            0x121,
        )
    } == 1;
    let Some(window) = window(hwnd) else {
        return 0;
    };
    let Ok(mut window) = window.try_borrow_mut() else {
        return 0;
    };
    window.cache_confirming = false;
    let result = if !accepted {
        window.note = "Очистка кэша отменена до запуска. Данные сайта сохранены.".into();
        window.error = false;
        0
    } else if !window.cache_idle() {
        window.note = "Сайт начал другую операцию. Очистка не запущена; повторите просмотр после её завершения.".into();
        window.error = true;
        0
    } else {
        match window.host.as_ref().unwrap().clear_cache(plan) {
            Ok(()) => {
                window.note = "WebView2 очищает дисковый кэш выбранного сайта. Дождитесь подтверждения Runtime…".into();
                window.error = false;
                unsafe {
                    SetTimer(hwnd, TIMER, 100, 0);
                }
                1
            }
            Err(error) => {
                window.note = error;
                window.error = true;
                0
            }
        }
    };
    window.controls();
    invalidate(hwnd);
    result
}

pub(super) fn translate(message: &mut Msg) -> bool {
    if message.msg != 0x100 && message.msg != 0x104 {
        return false;
    }
    let root = unsafe { GetAncestor(message.hwnd, 2) };
    let Some(window) = window(root) else {
        return false;
    };
    let Ok(mut window) = window.try_borrow_mut() else {
        return false;
    };
    let ctrl = unsafe { GetKeyState(17) } < 0;
    if ctrl && message.wp == 0x4c {
        unsafe {
            SetFocus(window.address);
            SendMessageW(window.address, 0xb1, 0, -1);
        }
        return true;
    }
    let command = if message.wp == 13 && message.hwnd == window.address {
        Some(8)
    } else if message.wp == 0x74 {
        Some(3)
    } else if message.msg == 0x104 && message.wp == 0x25 {
        Some(1)
    } else if message.msg == 0x104 && message.wp == 0x27 {
        Some(2)
    } else {
        None
    };
    if let Some(command) = command {
        if let Err(error) = window.command(command) {
            window.command_error(error);
        }
        return true;
    }
    let native = message.hwnd == window.address
        || window
            .controls
            .iter()
            .any(|(_, hwnd)| *hwnd == message.hwnd);
    drop(window);
    native && unsafe { IsDialogMessageW(root, message) } != 0
}

fn retire(hwnd: Handle) {
    let window = WINDOWS.with(|windows| {
        let mut windows = windows.borrow_mut();
        let at = windows
            .iter()
            .position(|window| window.try_borrow().is_ok_and(|window| window.hwnd == hwnd))?;
        Some(windows.remove(at))
    });
    TRANSFERS.with(|pending| {
        pending
            .borrow_mut()
            .retain(|pending| pending.window != hwnd)
    });
    if let Some(window) = window
        && let Ok(mut window) = window.try_borrow_mut()
    {
        if let Some(host) = window.host.take() {
            host.close();
        }
        if let Some(work) = window.parsing.take() {
            work.cancel.store(true, Ordering::Release);
            RETIRING.with(|workers| workers.borrow_mut().push(work));
        }
        unsafe {
            KillTimer(hwnd, TIMER);
            if window.font != 0 {
                DeleteObject(window.font);
            }
            if window.brush != 0 {
                DeleteObject(window.brush);
            }
        }
    }
}
pub(super) fn close_all() {
    let handles = WINDOWS.with(|windows| {
        windows
            .borrow()
            .iter()
            .filter_map(|window| window.try_borrow().ok().map(|window| window.hwnd))
            .collect::<Vec<_>>()
    });
    for hwnd in handles {
        unsafe {
            DestroyWindow(hwnd);
        }
        retire(hwnd);
    }
    let retired = RETIRING.with(|workers| std::mem::take(&mut *workers.borrow_mut()));
    for work in retired {
        work.cancel.store(true, Ordering::Release);
        let _ = work.handle.join();
    }
}

extern "system" fn procedure(hwnd: Handle, message: u32, wp: usize, lp: isize) -> isize {
    if message == 0x10 {
        let allowed = WINDOWS.with(|slot| {
            let Ok(windows) = slot.try_borrow() else {
                return false;
            };
            for candidate in windows.iter() {
                // A reentrant close while a COM caller owns Window must also
                // defer. A failed lookup must not become permission to destroy
                // the controller before its asynchronous completion.
                let Ok(mut window) = candidate.try_borrow_mut() else {
                    return false;
                };
                if window.hwnd == hwnd && window.cache_blocked() {
                    window.note =
                        "Дождитесь ответа WebView2 об очистке кэша, затем повторите закрытие окна."
                            .into();
                    invalidate(hwnd);
                    return false;
                }
            }
            true
        });
        if !allowed {
            return 0;
        }
        unsafe {
            DestroyWindow(hwnd);
        }
        return 0;
    }
    if message == 0x82 {
        retire(hwnd);
        return unsafe { DefWindowProcW(hwnd, message, wp, lp) };
    }
    if message == 0x24 && lp != 0 {
        let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as i32;
        let sizes = unsafe { &mut *(lp as *mut MinMax) };
        sizes.minimum_track = [850 * dpi / 96, 520 * dpi / 96];
        return 0;
    }
    let Some(window) = window(hwnd) else {
        return unsafe { DefWindowProcW(hwnd, message, wp, lp) };
    };
    let Ok(mut window) = window.try_borrow_mut() else {
        return unsafe { DefWindowProcW(hwnd, message, wp, lp) };
    };
    if (message == CI_ACTION && window.ci && wp == 11)
        || (message == 0x111 && wp >> 16 == 0 && wp & 0xffff == 11)
    {
        drop(window);
        return confirm_cache(hwnd);
    }
    match message {
        CI_ACTION if window.ci => match window.command(wp) {
            Ok(()) => 1,
            Err(error) => {
                window.command_error(error);
                invalidate(hwnd);
                0
            }
        },
        CI_METRIC if window.ci => window.metric(wp),
        0x113 if wp == TIMER => {
            window.dispatch_first_start();
            window.poll();
            0
        }
        browser::WAKE => {
            window.poll();
            0
        }
        5 => {
            window.layout();
            0
        }
        0x47 => {
            // DefWindowProc dispatches WM_SIZE/WM_MOVE for WINDOWPOSCHANGED.
            // Release the borrow first: both messages re-enter this procedure.
            // Swallowing this notification leaves controls and WebView at the
            // previous client size after a real user or SetWindowPos resize.
            drop(window);
            unsafe { DefWindowProcW(hwnd, message, wp, lp) }
        }
        3 => {
            if let Some(host) = &window.host {
                let _ = host.parent_moved();
            }
            0
        }
        7 => {
            if let Some(host) = &window.host {
                let _ = host.focus();
            }
            0
        }
        0x2e0 if lp != 0 => {
            let rect = unsafe { &*(lp as *const Rect) };
            unsafe {
                SetWindowPos(
                    hwnd,
                    0,
                    rect.l,
                    rect.t,
                    rect.r - rect.l,
                    rect.b - rect.t,
                    0x14,
                );
            }
            window.layout();
            0
        }
        0x111 if wp >> 16 == 0 && wp & 0xffff != ADDRESS => {
            let command = wp & 0xffff;
            if command == 9 {
                let url = window
                    .host
                    .as_ref()
                    .and_then(|host| host.snapshot().canonical_url)
                    .unwrap_or_else(|| window.url.clone());
                let ci = window.ci;
                drop(window);
                if !ci {
                    let code = unsafe {
                        ShellExecuteW(
                            hwnd,
                            wide("open").as_ptr(),
                            wide(&url).as_ptr(),
                            null(),
                            null(),
                            1,
                        )
                    };
                    if code <= 32
                        && let Some(window) = self::window(hwnd)
                        && let Ok(mut window) = window.try_borrow_mut()
                    {
                        window.fail("Windows не смогла открыть внешний браузер. Проверьте приложение для HTTPS-ссылок.".into());
                        invalidate(hwnd);
                    }
                }
            } else if let Err(error) = window.command(command) {
                window.command_error(error);
                invalidate(hwnd);
            }
            0
        }
        0x135 | 0x133 => {
            unsafe {
                SetTextColor(wp, canvas::bgr(canvas::WHITE));
                SetBkColor(wp, canvas::bgr(canvas::SURFACE));
            }
            window.brush as isize
        }
        0x2b if lp != 0 => {
            let item = unsafe { &*(lp as *const DrawItem) };
            let color = if item.state & 4 != 0 {
                canvas::BORDER
            } else if item.state & 1 != 0 {
                0x30385a
            } else {
                canvas::SURFACE
            };
            let brush = unsafe { CreateSolidBrush(canvas::bgr(color)) };
            unsafe {
                FillRect(item.dc, &item.rect, brush);
                DeleteObject(brush);
                SetBkMode(item.dc, 1);
                SetTextColor(
                    item.dc,
                    canvas::bgr(if item.state & 4 != 0 {
                        canvas::MUTED
                    } else {
                        canvas::WHITE
                    }),
                );
            }
            let old = unsafe { SelectObject(item.dc, window.font) };
            let mut rect = item.rect;
            if let Ok(label) = text(item.hwnd) {
                unsafe {
                    DrawTextW(item.dc, wide(&label).as_ptr(), -1, &mut rect, 0x8025);
                }
            }
            if item.state & 0x10 != 0 {
                rect.l += 2;
                rect.t += 2;
                rect.r -= 2;
                rect.b -= 2;
                unsafe {
                    DrawFocusRect(item.dc, &rect);
                }
            }
            unsafe {
                SelectObject(item.dc, old);
            }
            1
        }
        0x0f => {
            let mut paint: Paint = unsafe { std::mem::zeroed() };
            let dc = unsafe { BeginPaint(hwnd, &mut paint) };
            window.paint(dc);
            unsafe {
                EndPaint(hwnd, &paint);
            }
            0
        }
        0x14 => 1,
        _ => {
            drop(window);
            unsafe { DefWindowProcW(hwnd, message, wp, lp) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_start_is_single_use_and_cancelled_timer_cannot_revive_it() {
        let mut first = FirstStart::Pending;
        assert!(first.take());
        assert_eq!(first, FirstStart::Dispatched);
        assert!(!first.take());
        assert!(!first.stop());

        let mut stopped = FirstStart::Pending;
        assert!(stopped.stop());
        assert_eq!(stopped, FirstStart::Stopped);
        assert!(!stopped.take());
        assert!(!stopped.stop());
    }

    #[test]
    fn native_loading_shell_stop_and_close_discard_queued_start() {
        // Real HWND and controls, no actual WebView2 launch or external
        // traffic: the initial URL is deliberately outside provider policy.
        // No message pump is run before exercising these exact boundaries.
        struct Cleanup;
        impl Drop for Cleanup {
            fn drop(&mut self) {
                close_all();
            }
        }
        let _cleanup = Cleanup;
        let root = std::env::temp_dir();
        let url = "about:blank";
        for stop in [true, false] {
            open(0, SourceId::OnlineSequencer, &root, url, true).unwrap();
            let hwnd = WINDOWS.with(|slot| {
                let windows = slot.borrow();
                assert_eq!(windows.len(), 1);
                windows[0].borrow().hwnd
            });
            let owned = window(hwnd).unwrap();
            {
                let shell = owned.borrow();
                assert_eq!(shell.first_start, FirstStart::Pending);
                assert!(shell.host.is_none());
                assert_eq!(shell.metric(0), 0);
                assert_eq!(shell.metric(1), 1);
                assert_eq!(shell.metric(3), 0);
                assert_eq!(shell.metric(4), 0);
                let refresh = shell.controls.iter().find(|(id, _)| *id == 3).unwrap().1;
                assert_eq!(text(refresh).unwrap(), "Обновить");
            }
            assert!(busy(0));
            // The U05 cache link focuses only this retained shell. It cannot
            // dispatch WebView2, navigate, or create an accepted cache plan.
            focus_cache(0, SourceId::OnlineSequencer).unwrap();
            {
                let shell = owned.borrow();
                assert_eq!(shell.first_start, FirstStart::Pending);
                assert_eq!(shell.url, url);
                assert!(shell.host.is_none());
                assert!(!shell.cache_confirming);
            }
            assert!(focus_cache(0, SourceId::VirtualPiano).is_err());
            // An unrelated WM_TIMER cannot consume the startup request.
            procedure(hwnd, 0x113, TIMER + 1, 0);
            assert_eq!(owned.borrow().first_start, FirstStart::Pending);
            // Re-opening the same pending provider with a forbidden target
            // must reject it, not create a host or a second shell.
            assert!(open(0, SourceId::OnlineSequencer, &root, "file:///test", true).is_err());
            assert_eq!(owned.borrow().url, url);
            assert!(owned.borrow().host.is_none());
            if stop {
                assert_eq!(procedure(hwnd, CI_ACTION, 4, 0), 1);
                // Simulate stale WM_TIMER delivery after KillTimer.
                for _ in 0..3 {
                    procedure(hwnd, 0x113, TIMER, 0);
                }
                let shell = owned.borrow();
                assert_eq!(shell.first_start, FirstStart::Stopped);
                assert!(shell.host.is_none());
                assert_eq!(shell.metric(0), 4);
                assert_eq!(shell.metric(1), 0);
                assert_eq!(shell.metric(3), 0);
                assert_eq!(shell.metric(4), 0);
                assert!(!busy(0));
            }
            // The other case closes an undispatched shell directly.
            drop(owned);
            procedure(hwnd, 0x10, 0, 0);
            assert!(window(hwnd).is_none());
            assert!(!busy(0));
            assert!(WINDOWS.with(|slot| slot.borrow().is_empty()));
        }
    }

    #[test]
    fn retired_parser_blocks_maintenance_only_until_actual_thread_exit() {
        let (finish, wait) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            wait.recv().unwrap();
            Err("cancelled synthetic parse".into())
        });
        RETIRING.with(|slot| {
            slot.borrow_mut().push(Parsing {
                identity: Identity {
                    provider: SourceId::OnlineSequencer,
                    generation: 1,
                    navigation: 1,
                    url: "https://onlinesequencer.net/1".into(),
                },
                cancel: Arc::new(AtomicBool::new(true)),
                handle,
            })
        });
        assert!(retiring_busy());
        assert!(busy(0));
        finish.send(()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while retiring_busy() && std::time::Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(!retiring_busy());
        assert!(!busy(0));
        let work = RETIRING.with(|slot| slot.borrow_mut().pop().unwrap());
        assert!(work.handle.join().unwrap().is_err());
    }
}
