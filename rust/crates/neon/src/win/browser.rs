//! Native WebView2 host for the two explicitly approved provider sites.
//! COM lives on the owning STA; callbacks only update this host and post a wake
//! message. They never borrow App, enter a modal loop or expose host objects.
mod cache;
mod cache_policy;
mod capture;
mod com;
mod ffi;
mod handlers;
mod policy;
mod process;
mod runtime;

use super::{Handle, Rect, wide};
use crate::catalog::SourceId;
use com::Com;
use ffi::{Raw, RemoveEvent, Token};
use policy::Policy;
use std::{
    cell::RefCell,
    collections::VecDeque,
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

pub use runtime::Apartment;

pub(super) fn validate_target(
    provider: SourceId,
    url: &str,
    fixture_origin: Option<&str>,
    ci: bool,
) -> Result<(), String> {
    let policy = match fixture_origin {
        Some(origin) => Policy::fixture(provider, origin, ci)?,
        None => Policy::new(provider)?,
    };
    policy.navigate_target(url).map(|_| ())
}
pub const WAKE: u32 = 0x8076;
static NEXT_HOST: AtomicU64 = AtomicU64::new(1);

/// Opt-in timing for a private CI loopback fixture. No URLs, profile names,
/// user data or COM objects are recorded. Ordinary launches do no trace I/O.
pub(super) fn startup_mark(stage: &'static str) {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    if !*ENABLED.get_or_init(|| {
        std::env::var_os("PIANINO_BROWSER_STARTUP_TRACE").is_some()
            && std::env::var_os("PIANINO_BROWSER_FIXTURE_ORIGIN").is_some()
            && std::env::args_os().any(|arg| arg == "--ci")
    }) {
        return;
    }
    use std::io::Write;
    let elapsed = START.get_or_init(Instant::now).elapsed().as_micros();
    let _ = writeln!(
        std::io::stderr().lock(),
        "BROWSER_STARTUP {stage} {elapsed}"
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Starting,
    Ready,
    Failed,
    Closed,
    Stopped,
}
#[derive(Clone, Debug)]
pub struct View {
    pub phase: Phase,
    /// The actual address reported by WebView2, including loopback in CI.
    pub url: String,
    pub canonical_url: Option<String>,
    pub title: String,
    pub can_back: bool,
    pub can_forward: bool,
    pub navigating: bool,
    pub capture_pending: bool,
    pub capture_ready: bool,
    pub error: Option<String>,
    pub runtime_version: String,
    pub profile: PathBuf,
    pub generation: u64,
    pub navigation_id: Option<u64>,
    pub http_status: Option<u16>,
    pub browser_process_id: u32,
    pub startup_completions: u32,
    pub stale_startup_completions: u32,
    pub last_process_failure: Option<i32>,
    pub automatic_recoveries: u32,
    pub cache: cache_policy::Status,
}
#[derive(Debug)]
pub struct Capture {
    pub provider: SourceId,
    pub generation: u64,
    pub request_id: u64,
    pub navigation_id: u64,
    pub initial_url: String,
    pub final_url: String,
    pub observed_url: String,
    pub http_status: u16,
    pub html: Vec<u8>,
}
#[derive(Debug)]
pub struct SequenceCapture {
    pub provider: SourceId,
    pub generation: u64,
    pub request_id: u64,
    pub navigation_id: u64,
    pub initial_url: String,
    pub final_url: String,
    pub observed_url: String,
    pub request_url: String,
    pub response_url: String,
    pub observed_response_url: String,
    pub http_status: u16,
    pub bytes: Vec<u8>,
}
#[derive(Debug)]
pub enum Event {
    Changed,
    Failed(String),
    Recovering(String),
    PopupBlocked(String),
    Captured(Capture),
    SequenceCaptured(SequenceCapture),
    CacheFinished(Result<(), String>),
    CacheWaiting,
}

#[derive(Clone)]
struct Identity {
    provider: SourceId,
    generation: u64,
    request_id: u64,
    navigation_id: u64,
    initial_url: String,
    final_url: String,
    observed_url: String,
    http_status: u16,
    token: String,
    deadline: Instant,
}
struct Sequence {
    identity: Identity,
    request_url: String,
    transport_url: String,
    native_status: Option<u16>,
    script_status: Option<u16>,
    bytes: Vec<u8>,
    next_chunk: u32,
    complete: bool,
}
enum Pending {
    Html(Identity),
    Sequence(Sequence),
}
impl Pending {
    fn identity(&self) -> &Identity {
        match self {
            Self::Html(id) => id,
            Self::Sequence(seq) => &seq.identity,
        }
    }
}
struct Registration {
    object: Com<ffi::Unknown>,
    remove: RemoveEvent,
    token: Token,
}
impl Drop for Registration {
    fn drop(&mut self) {
        unsafe { (self.remove)(self.object.raw(), self.token) };
    }
}
struct State {
    runtime: Rc<runtime::Runtime>,
    policy: Policy,
    parent: Handle,
    wake: u32,
    bounds: Rect,
    view: View,
    initial_url: String,
    first_navigation_url: String,
    controller: Option<Com<ffi::Controller>>,
    core: Option<Com<ffi::WebView>>,
    environment: Option<Com<ffi::Environment>>,
    registrations: Vec<Registration>,
    events: VecDeque<Event>,
    pending: Option<Pending>,
    request: u64,
    startup_deadline: Instant,
    cache: cache_policy::Tracker,
    cache_target: Option<cache::Plan>,
    cache_started: Option<Instant>,
    cache_wait_reported: bool,
}
impl State {
    fn emit(&mut self, event: Event) {
        if self.view.phase == Phase::Closed {
            return;
        }
        if matches!(event, Event::Changed)
            && self
                .events
                .iter()
                .any(|event| matches!(event, Event::Changed))
        {
            return;
        }
        if self.events.len() >= 16 {
            if let Some(index) = self
                .events
                .iter()
                .position(|event| matches!(event, Event::Changed | Event::PopupBlocked(_)))
            {
                self.events.remove(index);
            } else {
                self.events.pop_front();
            }
        }
        self.events.push_back(event);
        unsafe { ffi::PostMessageW(self.parent, self.wake, 0, 0) };
    }
    fn changed(&mut self) {
        self.emit(Event::Changed);
    }
    fn invalidate(&mut self) {
        if let Some(Pending::Sequence(sequence)) = self.pending.take()
            && let Some(core) = &self.core
        {
            let script = wide(&capture::abort_script(&sequence.identity.token));
            unsafe { (core.table().execute)(core.raw(), script.as_ptr(), std::ptr::null_mut()) };
        }
        self.pending = None;
        self.view.capture_pending = false;
        self.events
            .retain(|event| !matches!(event, Event::Captured(_) | Event::SequenceCaptured(_)));
    }
    fn fail_capture(&mut self, error: String) {
        self.invalidate();
        self.view.error = Some(error.clone());
        self.emit(Event::Failed(error));
        self.changed();
    }
    fn fail(&mut self, error: String) {
        self.interrupt_cache();
        self.invalidate();
        self.view.generation += 1;
        self.view.phase = Phase::Failed;
        self.view.capture_ready = false;
        self.view.navigating = false;
        self.view.can_back = false;
        self.view.can_forward = false;
        if let Some(controller) = &self.controller {
            unsafe { (controller.table().visible)(controller.raw(), 0) };
        }
        self.view.error = Some(error.clone());
        self.emit(Event::Failed(error));
        self.changed();
    }
    fn stop_startup(&mut self) {
        self.invalidate();
        self.view.generation += 1;
        self.view.phase = Phase::Stopped;
        self.view.navigating = false;
        self.view.capture_ready = false;
        self.view.error = None;
        self.registrations.clear();
        if let Some(controller) = self.controller.take() {
            unsafe { (controller.table().close)(controller.raw()) };
        }
        self.core = None;
        self.environment = None;
        self.changed();
    }
    fn close(&mut self) {
        if self.view.phase == Phase::Closed {
            return;
        }
        self.interrupt_cache();
        self.invalidate();
        self.view.phase = Phase::Closed;
        self.view.capture_ready = false;
        self.view.navigating = false;
        self.events.clear();
        self.registrations.clear();
        if let Some(controller) = self.controller.take() {
            unsafe { (controller.table().close)(controller.raw()) };
        }
        self.core = None;
        self.environment = None;
    }
    fn matches(&self, id: &Identity) -> bool {
        self.view.phase == Phase::Ready
            && !self.view.navigating
            && self.view.capture_ready
            && self.view.generation == id.generation
            && self.view.navigation_id == Some(id.navigation_id)
            && self.view.url == id.observed_url
            && self.view.canonical_url.as_deref() == Some(id.final_url.as_str())
            && self.view.http_status == Some(id.http_status)
            && Instant::now() < id.deadline
    }
    fn identity(&mut self, duration: Duration) -> Result<Identity, String> {
        if self.view.phase != Phase::Ready
            || self.view.navigating
            || !self.view.capture_ready
            || self.pending.is_some()
            || self.cache.status().pending
        {
            return Err("Дождитесь завершения проверенной страницы и предыдущего чтения.".into());
        }
        self.request = self
            .request
            .checked_add(1)
            .ok_or("Исчерпан идентификатор чтения браузера.")?;
        Ok(Identity {
            provider: self.policy.provider,
            generation: self.view.generation,
            request_id: self.request,
            navigation_id: self
                .view
                .navigation_id
                .ok_or("Навигация страницы не подтверждена.")?,
            initial_url: self.first_navigation_url.clone(),
            final_url: self
                .view
                .canonical_url
                .clone()
                .ok_or("Откройте отдельную композицию на сайте.")?,
            observed_url: self.view.url.clone(),
            http_status: self
                .view
                .http_status
                .ok_or("HTTP-результат страницы не подтверждён.")?,
            token: capture::nonce()?,
            deadline: Instant::now() + duration,
        })
    }
    fn finish_sequence(&mut self) {
        let Some(Pending::Sequence(sequence)) = &self.pending else {
            return;
        };
        if !sequence.complete || sequence.native_status.is_none() {
            return;
        }
        if !self.matches(&sequence.identity)
            || sequence.native_status != sequence.script_status
            || !sequence
                .native_status
                .is_some_and(|status| (200..300).contains(&status))
            || sequence.bytes.is_empty()
        {
            self.fail_capture(
                "Источник или HTTP-ответ .sequence не подтверждён; материал не передан.".into(),
            );
            return;
        }
        let Some(Pending::Sequence(sequence)) = self.pending.take() else {
            return;
        };
        let id = sequence.identity;
        self.view.capture_pending = false;
        self.view.error = None;
        self.emit(Event::SequenceCaptured(SequenceCapture {
            provider: id.provider,
            generation: id.generation,
            request_id: id.request_id,
            navigation_id: id.navigation_id,
            initial_url: id.initial_url,
            final_url: id.final_url,
            observed_url: id.observed_url,
            request_url: sequence.request_url.clone(),
            response_url: sequence.request_url,
            observed_response_url: sequence.transport_url,
            http_status: sequence.native_status.expect("checked status"),
            bytes: sequence.bytes,
        }));
        self.changed();
    }
}
impl Drop for State {
    fn drop(&mut self) {
        self.close();
    }
}

/// One window-bound WebView, deliberately !Send/!Sync.
pub struct Host {
    state: Rc<RefCell<State>>,
}
impl Host {
    pub fn create(
        parent: Handle,
        wake: u32,
        provider: SourceId,
        profile_root: &Path,
        initial_url: &str,
        bounds: Rect,
    ) -> Result<Self, String> {
        Self::start(
            parent,
            wake,
            Policy::new(provider)?,
            profile_root,
            initial_url,
            bounds,
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub fn create_fixture(
        parent: Handle,
        wake: u32,
        provider: SourceId,
        profile_root: &Path,
        initial_url: &str,
        bounds: Rect,
        origin: &str,
        ci: bool,
    ) -> Result<Self, String> {
        Self::start(
            parent,
            wake,
            Policy::fixture(provider, origin, ci)?,
            profile_root,
            initial_url,
            bounds,
        )
    }
    fn start(
        parent: Handle,
        wake: u32,
        policy: Policy,
        profile_root: &Path,
        initial_url: &str,
        bounds: Rect,
    ) -> Result<Self, String> {
        if parent == 0 || !(0x8000..=0xbfff).contains(&wake) {
            return Err("Нужен действительный владелец окна браузера.".into());
        }
        let initial_url = policy.navigate_target(initial_url)?;
        startup_mark("runtime_begin");
        let runtime = runtime::Runtime::load(policy.provider, profile_root)?;
        startup_mark("runtime_end");
        let generation = NEXT_HOST
            .fetch_add(1, Ordering::Relaxed)
            .checked_mul(1u64 << 32)
            .ok_or("Исчерпан идентификатор окна браузера.")?;
        let state = Rc::new(RefCell::new(State {
            policy,
            parent,
            wake,
            bounds,
            view: View {
                phase: Phase::Starting,
                url: initial_url.clone(),
                canonical_url: None,
                title: String::new(),
                can_back: false,
                can_forward: false,
                navigating: true,
                capture_pending: false,
                capture_ready: false,
                error: None,
                runtime_version: runtime.version.clone(),
                profile: runtime.profile.clone(),
                generation,
                navigation_id: None,
                http_status: None,
                browser_process_id: 0,
                startup_completions: 0,
                stale_startup_completions: 0,
                last_process_failure: None,
                automatic_recoveries: 0,
                cache: cache_policy::Status::default(),
            },
            runtime: runtime.clone(),
            initial_url,
            first_navigation_url: String::new(),
            controller: None,
            core: None,
            environment: None,
            registrations: Vec::new(),
            events: VecDeque::new(),
            pending: None,
            request: 0,
            startup_deadline: Instant::now() + Duration::from_secs(30),
            cache: cache_policy::Tracker::default(),
            cache_target: None,
            cache_started: None,
            cache_wait_reported: false,
        }));
        let callback = handlers::Callback::create(&state, handlers::Kind::Environment);
        let profile = runtime::path_wide(&runtime.profile)?;
        startup_mark("environment_call_begin");
        com::checked(
            unsafe {
                (runtime.create)(
                    std::ptr::null(),
                    profile.as_ptr(),
                    runtime.options.raw(),
                    callback.raw(),
                )
            },
            "Не удалось начать создание WebView2",
        )?;
        startup_mark("environment_call_end");
        Ok(Self { state })
    }
    pub fn poll(&self) {
        let mut state = self.state.borrow_mut();
        if !state.runtime.apartment.check() {
            return;
        }
        if !state.cache_wait_reported
            && state
                .cache_started
                .is_some_and(|start| start.elapsed() >= Duration::from_secs(30))
        {
            state.cache_wait_reported = true;
            state.emit(Event::CacheWaiting);
        }
        if state.view.phase == Phase::Starting && Instant::now() >= state.startup_deadline {
            state.fail(
                "WebView2 не создал окно за 30 секунд. Нажмите «Повторить», чтобы заново открыть сайт.".into(),
            );
        } else if state
            .pending
            .as_ref()
            .is_some_and(|pending| Instant::now() >= pending.identity().deadline)
        {
            state.fail_capture(
                "Истекло время чтения страницы. Материал не передан; можно повторить чтение."
                    .into(),
            );
        }
    }
    pub(super) fn busy(&self) -> bool {
        // Unlike snapshot(), this observation must not poll browser work or
        // publish a startup completion while another settings page is open.
        self.state.try_borrow().map_or(true, |state| {
            state.view.phase == Phase::Starting
                || state.view.navigating
                || state.view.capture_pending
                || state.view.cache.pending
        })
    }
    pub fn snapshot(&self) -> View {
        self.poll();
        self.state.borrow().view.clone()
    }
    pub fn take_events(&self) -> Vec<Event> {
        self.poll();
        self.state.borrow_mut().events.drain(..).collect()
    }
    fn core(&self) -> Result<Com<ffi::WebView>, String> {
        let state = self.state.borrow();
        if !state.runtime.apartment.check() || state.view.phase != Phase::Ready {
            return Err("Окно сайта ещё не готово.".into());
        }
        if state.cache.status().pending {
            return Err("Дождитесь ответа WebView2 об очистке кэша этого сайта.".into());
        }
        state
            .core
            .clone()
            .ok_or_else(|| "Окно сайта недоступно.".into())
    }
    pub fn navigate(&self, url: &str) -> Result<(), String> {
        let url = self.state.borrow().policy.navigate_target(url)?;
        let core = self.core()?;
        self.state.borrow_mut().invalidate();
        com::checked(
            unsafe { (core.table().navigate)(core.raw(), wide(&url).as_ptr()) },
            "Не удалось начать переход",
        )
    }
    pub fn back(&self) -> Result<(), String> {
        let core = self.core()?;
        self.state.borrow_mut().invalidate();
        com::checked(
            unsafe { (core.table().back)(core.raw()) },
            "Переход назад недоступен",
        )
    }
    pub fn forward(&self) -> Result<(), String> {
        let core = self.core()?;
        self.state.borrow_mut().invalidate();
        com::checked(
            unsafe { (core.table().forward)(core.raw()) },
            "Переход вперёд недоступен",
        )
    }
    pub fn reload(&self) -> Result<(), String> {
        let core = self.core()?;
        self.state.borrow_mut().invalidate();
        com::checked(
            unsafe { (core.table().reload)(core.raw()) },
            "Не удалось перезагрузить страницу",
        )
    }
    pub fn stop(&self) -> Result<(), String> {
        {
            let mut state = self.state.borrow_mut();
            if !state.runtime.apartment.check() {
                return Err("Остановить сайт можно только из его окна.".into());
            }
            if state.view.phase == Phase::Starting {
                state.stop_startup();
                return Ok(());
            }
            if matches!(state.view.phase, Phase::Stopped | Phase::Failed) {
                return Ok(());
            }
        }
        let core = self.core()?;
        {
            let mut state = self.state.borrow_mut();
            state.invalidate();
            state.view.generation += 1;
            state.view.navigating = false;
            state.view.capture_ready = false;
            state.changed();
        }
        com::checked(
            unsafe { (core.table().stop)(core.raw()) },
            "Не удалось остановить загрузку",
        )
    }
    pub fn resize(&self, bounds: Rect) -> Result<(), String> {
        let controller = {
            let mut state = self.state.borrow_mut();
            state.bounds = bounds;
            state.controller.clone()
        };
        if let Some(controller) = controller {
            com::checked(
                unsafe { (controller.table().bounds)(controller.raw(), bounds) },
                "Не удалось изменить размер сайта",
            )?;
        }
        Ok(())
    }
    pub fn focus(&self) -> Result<(), String> {
        let controller = self
            .state
            .borrow()
            .controller
            .clone()
            .ok_or("Окно сайта ещё не готово.")?;
        com::checked(
            unsafe { (controller.table().move_focus)(controller.raw(), 0) },
            "Не удалось передать фокус сайту",
        )
    }
    pub fn parent_moved(&self) -> Result<(), String> {
        let controller = self.state.borrow().controller.clone();
        if let Some(controller) = controller {
            com::checked(
                unsafe { (controller.table().parent_moved)(controller.raw()) },
                "Не удалось обновить положение сайта",
            )?;
        }
        Ok(())
    }
    pub fn capture(&self) -> Result<u64, String> {
        let core = self.core()?;
        let id = self.state.borrow_mut().identity(Duration::from_secs(15))?;
        let request = id.request_id;
        let script = wide(&capture::html_script(&id.token));
        {
            let mut state = self.state.borrow_mut();
            state.pending = Some(Pending::Html(id));
            state.view.capture_pending = true;
            state.view.error = None;
            state.changed();
        }
        let callback = handlers::Callback::create(&self.state, handlers::Kind::Html(request));
        if let Err(error) = com::checked(
            unsafe { (core.table().execute)(core.raw(), script.as_ptr(), callback.raw()) },
            "Не удалось прочитать HTML страницы",
        ) {
            self.state.borrow_mut().fail_capture(error.clone());
            return Err(error);
        }
        Ok(request)
    }
    pub fn capture_sequence(&self, api_url: &str) -> Result<u64, String> {
        let core = self.core()?;
        let id = self.state.borrow_mut().identity(Duration::from_secs(60))?;
        let (request_url, transport_url) = self
            .state
            .borrow()
            .policy
            .sequence(&id.observed_url, api_url)?;
        let request = id.request_id;
        let script = wide(&capture::sequence_script(&id.token, &transport_url));
        {
            let mut state = self.state.borrow_mut();
            state.pending = Some(Pending::Sequence(Sequence {
                identity: id,
                request_url,
                transport_url,
                native_status: None,
                script_status: None,
                bytes: Vec::new(),
                next_chunk: 0,
                complete: false,
            }));
            state.view.capture_pending = true;
            state.view.error = None;
            state.changed();
        }
        let callback =
            handlers::Callback::create(&self.state, handlers::Kind::SequenceStarted(request));
        if let Err(error) = com::checked(
            unsafe { (core.table().execute)(core.raw(), script.as_ptr(), callback.raw()) },
            "Не удалось запросить .sequence в браузере",
        ) {
            self.state.borrow_mut().fail_capture(error.clone());
            return Err(error);
        }
        Ok(request)
    }
    pub fn close(&self) {
        self.state.borrow_mut().close();
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.close();
    }
}
