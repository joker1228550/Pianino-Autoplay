//! SDK-typed COM callbacks. Each carries a weak host reference and a strong
//! loader/apartment lease; late completions close an orphan controller safely.
use super::*;
use ffi::{Guid, Hr, Unknown};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::null_mut,
    rc::Weak,
    sync::atomic::AtomicU32,
};

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Environment,
    Controller,
    Starting,
    Completed,
    Source,
    History,
    Title,
    Permission,
    ProcessFailed,
    NewWindow,
    Download,
    ExternalScheme,
    Response,
    Message,
    Html(u64),
    SequenceStarted(u64),
    CacheCleared(cache_policy::Request),
}
impl Kind {
    fn iid(self) -> Guid {
        match self {
            Self::Environment => ffi::ENV_CREATED,
            Self::Controller => ffi::CONTROLLER_CREATED,
            Self::Starting => ffi::NAV_STARTING,
            Self::Completed => ffi::NAV_COMPLETED,
            Self::Source => ffi::SOURCE_CHANGED,
            Self::History => ffi::HISTORY_CHANGED,
            Self::Title => ffi::TITLE_CHANGED,
            Self::Permission => ffi::PERMISSION_REQUESTED,
            Self::ProcessFailed => ffi::PROCESS_FAILED,
            Self::NewWindow => ffi::NEW_WINDOW,
            Self::Download => ffi::DOWNLOAD_STARTING,
            Self::ExternalScheme => ffi::EXTERNAL_SCHEME,
            Self::Response => ffi::RESPONSE_RECEIVED,
            Self::Message => ffi::MESSAGE_RECEIVED,
            Self::Html(_) | Self::SequenceStarted(_) => ffi::SCRIPT_COMPLETED,
            Self::CacheCleared(_) => ffi::CLEAR_DATA_COMPLETED,
        }
    }
}
#[repr(C)]
pub(super) struct Callback {
    table: *const Unknown,
    refs: AtomicU32,
    iid: Guid,
    kind: Kind,
    target: Weak<RefCell<State>>,
    runtime: Rc<runtime::Runtime>,
}
#[repr(C)]
struct EventMethods {
    base: Unknown,
    invoke: unsafe extern "system" fn(Raw, Raw, Raw) -> Hr,
}
#[repr(C)]
struct CreatedMethods {
    base: Unknown,
    invoke: unsafe extern "system" fn(Raw, Hr, Raw) -> Hr,
}
#[repr(C)]
struct ScriptMethods {
    base: Unknown,
    invoke: unsafe extern "system" fn(Raw, Hr, *const u16) -> Hr,
}
#[repr(C)]
struct ClearedMethods {
    base: Unknown,
    invoke: unsafe extern "system" fn(Raw, Hr) -> Hr,
}
impl Callback {
    pub fn create(state: &Rc<RefCell<State>>, kind: Kind) -> Com<Unknown> {
        Self::parts(Rc::downgrade(state), state.borrow().runtime.clone(), kind)
    }
    fn parts(
        target: Weak<RefCell<State>>,
        runtime: Rc<runtime::Runtime>,
        kind: Kind,
    ) -> Com<Unknown> {
        let table = match kind {
            Kind::Environment | Kind::Controller => &CREATED_METHODS.base,
            Kind::Html(_) | Kind::SequenceStarted(_) => &SCRIPT_METHODS.base,
            Kind::CacheCleared(_) => &CLEARED_METHODS.base,
            _ => &EVENT_METHODS.base,
        };
        let raw = Box::into_raw(Box::new(Self {
            table,
            refs: AtomicU32::new(1),
            iid: kind.iid(),
            kind,
            target,
            runtime,
        }));
        unsafe { Com::owned(raw.cast()).expect("Box is non-null") }
    }
}
unsafe extern "system" fn query(raw: Raw, iid: *const Guid, out: *mut Raw) -> Hr {
    if iid.is_null() || out.is_null() {
        return ffi::E_POINTER;
    }
    unsafe {
        *out = null_mut();
        let handler = &*raw.cast::<Callback>();
        if *iid != ffi::UNKNOWN && *iid != handler.iid {
            return ffi::E_NOINTERFACE;
        }
        *out = raw;
        add_ref(raw);
    }
    ffi::S_OK
}
unsafe extern "system" fn add_ref(raw: Raw) -> u32 {
    unsafe {
        (*raw.cast::<Callback>())
            .refs
            .fetch_add(1, Ordering::Relaxed)
            + 1
    }
}
unsafe extern "system" fn release(raw: Raw) -> u32 {
    let count = unsafe {
        (*raw.cast::<Callback>())
            .refs
            .fetch_sub(1, Ordering::AcqRel)
            - 1
    };
    if count == 0 {
        unsafe { drop(Box::from_raw(raw.cast::<Callback>())) };
    }
    count
}
const fn unknown() -> Unknown {
    Unknown {
        query,
        add_ref,
        release,
    }
}
static EVENT_METHODS: EventMethods = EventMethods {
    base: unknown(),
    invoke: event,
};
static CREATED_METHODS: CreatedMethods = CreatedMethods {
    base: unknown(),
    invoke: created,
};
static SCRIPT_METHODS: ScriptMethods = ScriptMethods {
    base: unknown(),
    invoke: script,
};
static CLEARED_METHODS: ClearedMethods = ClearedMethods {
    base: unknown(),
    invoke: cleared,
};

unsafe extern "system" fn cleared(raw: Raw, hr: Hr) -> Hr {
    guarded(raw, |handler, _owner, state| {
        if let Kind::CacheCleared(request) = handler.kind {
            state.finish_cache(request, hr);
        }
        Ok(())
    })
}

fn guarded(
    raw: Raw,
    run: impl FnOnce(&Callback, &Rc<RefCell<State>>, &mut State) -> Result<(), String>,
) -> Hr {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let handler = unsafe { &*raw.cast::<Callback>() };
        if !handler.runtime.apartment.check() {
            return ffi::E_FAIL;
        }
        let Some(owner) = handler.target.upgrade() else {
            return ffi::S_OK;
        };
        let Ok(mut state) = owner.try_borrow_mut() else {
            return ffi::E_FAIL;
        };
        if state.view.phase == Phase::Closed {
            return ffi::S_OK;
        }
        if let Err(error) = run(handler, &owner, &mut state) {
            if matches!(
                handler.kind,
                Kind::Environment | Kind::Controller | Kind::ProcessFailed
            ) {
                state.fail(error);
            } else {
                state.fail_capture(error);
            }
        }
        ffi::S_OK
    }));
    match result {
        Ok(hr) => hr,
        Err(_) => {
            let handler = unsafe { &*raw.cast::<Callback>() };
            if let Some(owner) = handler.target.upgrade()
                && let Ok(mut state) = owner.try_borrow_mut()
            {
                state.fail("Встроенный браузер остановил некорректный ответ. Нажмите «Повторить», чтобы заново открыть сайт.".into());
            }
            ffi::E_FAIL
        }
    }
}

unsafe extern "system" fn created(raw: Raw, hr: Hr, value: Raw) -> Hr {
    // The produced controller is borrowed by the completion callback. Close it
    // even when its owner disappeared while environment creation was pending.
    let handler = unsafe { &*raw.cast::<Callback>() };
    if !handler.runtime.apartment.check() {
        return ffi::E_FAIL;
    }
    let starting = handler.target.upgrade().is_some_and(|owner| {
        let Ok(mut state) = owner.try_borrow_mut() else {
            return false;
        };
        state.view.startup_completions = state.view.startup_completions.saturating_add(1);
        let starting = state.view.phase == Phase::Starting;
        if !starting {
            state.view.stale_startup_completions =
                state.view.stale_startup_completions.saturating_add(1);
        }
        state.changed();
        starting
    });
    if matches!(handler.kind, Kind::Controller) && hr >= 0 && !value.is_null() && !starting {
        if let Some(controller) = unsafe { Com::<ffi::Controller>::retain(value) } {
            unsafe { (controller.table().close)(controller.raw()) };
        }
        return ffi::S_OK;
    }
    guarded(raw, |handler, owner, state| {
        if state.view.phase != Phase::Starting {
            return Ok(());
        }
        com::checked(hr, "Не удалось создать встроенный браузер")?;
        match handler.kind {
            Kind::Environment => environment(owner, state, value),
            Kind::Controller => controller(owner, state, value),
            _ => Err("Неверный тип завершения WebView2.".into()),
        }
    })
}

fn environment(owner: &Rc<RefCell<State>>, state: &mut State, raw: Raw) -> Result<(), String> {
    let environment =
        unsafe { Com::<ffi::Environment>::retain(raw) }.ok_or("WebView2 не создал среду.")?;
    let version = com::string(128, |out| unsafe {
        (environment.table().version)(environment.raw(), out)
    })?;
    if !runtime::stable_version(&version) {
        return Err(
            "Среда выбрала предварительный канал Edge вместо установленного WebView2 Runtime."
                .into(),
        );
    }
    let env7 = environment
        .query::<ffi::Environment7>(&ffi::ENVIRONMENT7)
        .ok_or("WebView2 Runtime не поддерживает проверку отдельного профиля сайта.")?;
    let folder = com::string(30_000, |out| unsafe {
        (env7.table().user_data_folder)(env7.raw(), out)
    })?;
    if !runtime::same_profile(Path::new(&folder), &state.runtime.profile) {
        return Err("Параметры Windows перенаправили профиль WebView2. Сайт не открыт, чтобы не смешивать cookies поставщиков.".into());
    }
    state.view.runtime_version = version;
    state.environment = Some(environment.clone());
    let callback = Callback::parts(
        Rc::downgrade(owner),
        state.runtime.clone(),
        Kind::Controller,
    );
    com::checked(
        unsafe {
            (environment.table().create_controller)(environment.raw(), state.parent, callback.raw())
        },
        "Не удалось создать окно WebView2",
    )
}

fn register<T>(
    owner: &Rc<RefCell<State>>,
    state: &mut State,
    object: &Com<T>,
    kind: Kind,
    add: ffi::AddEvent,
    remove: RemoveEvent,
) -> Result<(), String> {
    let callback = Callback::parts(Rc::downgrade(owner), state.runtime.clone(), kind);
    let mut token = 0;
    com::checked(
        unsafe { add(object.raw(), callback.raw(), &mut token) },
        "Не удалось подключить событие WebView2",
    )?;
    let retained =
        unsafe { Com::<Unknown>::retain(object.raw()) }.expect("registered object is live");
    state.registrations.push(Registration {
        object: retained,
        remove,
        token,
    });
    Ok(())
}
fn controller(owner: &Rc<RefCell<State>>, state: &mut State, raw: Raw) -> Result<(), String> {
    let controller =
        unsafe { Com::<ffi::Controller>::retain(raw) }.ok_or("WebView2 не создал контроллер.")?;
    state.controller = Some(controller.clone());
    let setup = || -> Result<Com<ffi::WebView>, String> {
        let core = unsafe {
            com::receive::<ffi::WebView>(|out| (controller.table().core)(controller.raw(), out))
        }?;
        let settings = unsafe {
            com::receive::<ffi::Settings>(|out| (core.table().settings)(core.raw(), out))
        }?;
        for (call, value) in [
            (settings.table().script, 1),
            (settings.table().messages, 1),
            (settings.table().dialogs, 1),
            (settings.table().status, 0),
            (settings.table().devtools, 0),
            (settings.table().context_menu, 0),
            (settings.table().host_objects, 0),
        ] {
            com::checked(
                unsafe { call(settings.raw(), value) },
                "Не удалось ограничить доступ страницы",
            )?;
        }
        Ok(core)
    };
    let result = (|| -> Result<(), String> {
        let core = setup()?;
        let mut browser_process_id = 0;
        com::checked(
            unsafe { (core.table().browser_process_id)(core.raw(), &mut browser_process_id) },
            "Не удалось определить процесс встроенного браузера",
        )?;
        if browser_process_id == 0 {
            return Err("WebView2 не подтвердил процесс встроенного браузера.".into());
        }
        state.view.browser_process_id = browser_process_id;
        let core2 = core
            .query::<ffi::WebView2>(&ffi::WEBVIEW2)
            .ok_or("WebView2 Runtime не поддерживает проверку HTTP-ответов.")?;
        let core4 = core
            .query::<ffi::WebView4>(&ffi::WEBVIEW4)
            .ok_or("WebView2 Runtime не поддерживает контроль скачиваний.")?;
        let core18 = core
            .query::<ffi::WebView18>(&ffi::WEBVIEW18)
            .ok_or("Установленный WebView2 Runtime не поддерживает блокировку внешних протоколов. Обновите Runtime вручную или используйте внешний браузер.")?;
        let table = core.table();
        for (kind, add, remove) in [
            (Kind::Starting, table.add_starting, table.remove_starting),
            (Kind::Completed, table.add_completed, table.remove_completed),
            (Kind::Source, table.add_source, table.remove_source),
            (Kind::History, table.add_history, table.remove_history),
            (Kind::Title, table.add_title, table.remove_title),
            (
                Kind::Permission,
                table.add_permission,
                table.remove_permission,
            ),
            (
                Kind::ProcessFailed,
                table.add_process_failed,
                table.remove_process_failed,
            ),
            (
                Kind::NewWindow,
                table.add_new_window,
                table.remove_new_window,
            ),
            (Kind::Message, table.add_message, table.remove_message),
        ] {
            register(owner, state, &core, kind, add, remove)?;
        }
        register(
            owner,
            state,
            &core2,
            Kind::Response,
            core2.table().add_response,
            core2.table().remove_response,
        )?;
        register(
            owner,
            state,
            &core4,
            Kind::Download,
            core4.table().add_download,
            core4.table().remove_download,
        )?;
        register(
            owner,
            state,
            &core18,
            Kind::ExternalScheme,
            core18.table().add_external_scheme,
            core18.table().remove_external_scheme,
        )?;
        com::checked(
            unsafe { (controller.table().bounds)(controller.raw(), state.bounds) },
            "Не удалось расположить сайт",
        )?;
        com::checked(
            unsafe { (controller.table().visible)(controller.raw(), 1) },
            "Не удалось показать сайт",
        )?;
        state.core = Some(core.clone());
        state.view.phase = Phase::Ready;
        state.changed();
        com::checked(
            unsafe { (core.table().navigate)(core.raw(), wide(&state.initial_url).as_ptr()) },
            "Не удалось открыть выбранную страницу",
        )
    })();
    if result.is_err() {
        state.registrations.clear();
        unsafe { (controller.table().close)(controller.raw()) };
        state.controller = None;
        state.core = None;
    }
    result
}

fn source(core: &Com<ffi::WebView>) -> Result<String, String> {
    com::string(policy::URL_LIMIT, |out| unsafe {
        (core.table().source)(core.raw(), out)
    })
}
fn history(state: &mut State, core: &Com<ffi::WebView>) {
    let (mut back, mut forward) = (0, 0);
    state.view.can_back =
        unsafe { (core.table().can_back)(core.raw(), &mut back) } >= 0 && back != 0;
    state.view.can_forward =
        unsafe { (core.table().can_forward)(core.raw(), &mut forward) } >= 0 && forward != 0;
}
fn http_error(status: Option<u16>) -> String {
    match status {
    Some(401|403)=>"Сайт ожидает вход или проверку посетителя. Завершите их в окне сайта и повторите чтение.".into(),
    Some(429)=>"Сайт ограничил частоту запросов. Повторите загрузку позже.".into(),
    Some(503)=>"Сайт временно недоступен или ожидает проверку посетителя. Материал пока не готов.".into(),
    Some(code)=>format!("Загрузка страницы не подтверждена (HTTP {code}). Материал не передан."),
    None=>"WebView2 не подтвердил HTTP-статус этой страницы. Материал не передан.".into(),
}
}

unsafe extern "system" fn event(raw: Raw, _sender: Raw, args: Raw) -> Hr {
    guarded(raw, |handler, _owner, state| {
        if state.view.phase != Phase::Ready {
            return Ok(());
        }
        let Some(core) = state.core.clone() else {
            return Ok(());
        };
        match handler.kind {
            Kind::Starting => starting(state, args),
            Kind::Completed => completed(state, &core, args),
            Kind::Source => {
                let url = source(&core)?;
                if url != state.view.url {
                    let canonical = state.policy.material(&url).ok();
                    let same_material =
                        canonical.is_some() && canonical == state.view.canonical_url;
                    state.invalidate();
                    state.view.generation += 1;
                    state.view.url = url;
                    state.view.canonical_url = canonical;
                    if !same_material {
                        state.view.capture_ready = false;
                    }
                    state.changed();
                }
                Ok(())
            }
            Kind::History => {
                history(state, &core);
                state.changed();
                Ok(())
            }
            Kind::Title => {
                state.view.title =
                    com::string(2048, |out| unsafe { (core.table().title)(core.raw(), out) })?
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(512)
                        .collect();
                state.changed();
                Ok(())
            }
            Kind::Permission => {
                if let Some(args) = unsafe { Com::<ffi::Permission>::retain(args) } {
                    com::checked(
                        unsafe { (args.table().state)(args.raw(), 2) },
                        "Не удалось отклонить разрешение страницы",
                    )?;
                }
                Ok(())
            }
            Kind::NewWindow => {
                if let Some(args) = unsafe { Com::<ffi::NewWindow>::retain(args) } {
                    com::checked(
                        unsafe { (args.table().handled)(args.raw(), 1) },
                        "Не удалось ограничить новое окно сайта",
                    )?;
                    let url = com::string(policy::URL_LIMIT, |out| unsafe {
                        (args.table().uri)(args.raw(), out)
                    })?;
                    state.emit(Event::PopupBlocked(url));
                }
                Ok(())
            }
            Kind::Download => {
                if let Some(args) = unsafe { Com::<ffi::Download>::retain(args) } {
                    com::checked(
                        unsafe { (args.table().cancel)(args.raw(), 1) },
                        "Не удалось остановить скачивание страницы",
                    )?;
                }
                state.emit(Event::Failed("Для передачи композиции используйте чтение материала; прямое скачивание страницы не запускается.".into()));
                Ok(())
            }
            Kind::ExternalScheme => {
                let args = unsafe { Com::<ffi::ExternalScheme>::retain(args) }
                    .ok_or("Нет параметров внешнего протокола.")?;
                // This covers requests from child frames too. Never delegate
                // a website's URI scheme to an installed Windows application.
                com::checked(
                    unsafe { (args.table().cancel)(args.raw(), 1) },
                    "Не удалось остановить внешний протокол страницы",
                )?;
                let url = com::string(policy::URL_LIMIT, |out| unsafe {
                    (args.table().uri)(args.raw(), out)
                })
                .unwrap_or_else(|_| "Внешний протокол".into());
                state.emit(Event::PopupBlocked(url));
                Ok(())
            }
            Kind::ProcessFailed => {
                let args = unsafe { Com::<ffi::ProcessFailed>::retain(args) }
                    .ok_or("WebView2 не сообщил вид отказа процесса. Нажмите «Повторить».")?;
                let mut kind = -1;
                com::checked(
                    unsafe { (args.table().kind)(args.raw(), &mut kind) },
                    "Не удалось определить вид отказа WebView2",
                )?;
                let failure = process::Failure::from_raw(kind);
                state.view.last_process_failure = Some(kind);
                if failure.automatic() {
                    // GPU/utility failures do not invalidate the document or
                    // require recreation. The Runtime restarts those services.
                    state.view.automatic_recoveries =
                        state.view.automatic_recoveries.saturating_add(1);
                    state.emit(Event::Recovering(failure.message().into()));
                    state.changed();
                    Ok(())
                } else {
                    Err(failure.message().into())
                }
            }
            Kind::Response => response(state, args),
            Kind::Message => message(state, &core, args),
            _ => Ok(()),
        }
    })
}
fn starting(state: &mut State, raw: Raw) -> Result<(), String> {
    let args = unsafe { Com::<ffi::Starting>::retain(raw) }.ok_or("Нет параметров навигации.")?;
    if state.cache.status().pending {
        // The page itself can request navigation while native controls are
        // disabled. Keep the selected host alive and its epoch stable until
        // the real cleanup callback; cancellation does not invalidate it.
        return com::checked(
            unsafe { (args.table().cancel)(args.raw(), 1) },
            "Не удалось отложить переход до окончания очистки кэша",
        );
    }
    let url = com::string(policy::URL_LIMIT, |out| unsafe {
        (args.table().uri)(args.raw(), out)
    });
    if !url.as_ref().is_ok_and(|url| state.policy.allowed(url)) {
        com::checked(
            unsafe { (args.table().cancel)(args.raw(), 1) },
            "Не удалось отклонить адрес вне сайта",
        )?;
        state.emit(Event::PopupBlocked(
            url.unwrap_or_else(|_| "Недопустимый адрес".into()),
        ));
        return Ok(());
    }
    let url = url?;
    let mut navigation = 0;
    com::checked(
        unsafe { (args.table().navigation_id)(args.raw(), &mut navigation) },
        "Не получен идентификатор навигации",
    )?;
    state.invalidate();
    if state.view.navigation_id != Some(navigation) {
        state.view.generation += 1;
        state.first_navigation_url = state
            .policy
            .material(&url)
            .or_else(|_| state.policy.canonical_transport(&url))?;
    }
    state.view.navigation_id = Some(navigation);
    state.view.url = url;
    state.view.canonical_url = state.policy.material(&state.view.url).ok();
    state.view.navigating = true;
    state.view.capture_ready = false;
    state.view.http_status = None;
    state.view.error = None;
    state.changed();
    Ok(())
}
fn completed(state: &mut State, core: &Com<ffi::WebView>, raw: Raw) -> Result<(), String> {
    let args = unsafe { Com::<ffi::Completed>::retain(raw) }.ok_or("Нет результата навигации.")?;
    let (mut navigation, mut success, mut code) = (0, 0, 0);
    com::checked(
        unsafe { (args.table().navigation_id)(args.raw(), &mut navigation) },
        "Не подтверждён идентификатор навигации",
    )?;
    if state.view.navigation_id != Some(navigation) || !state.view.navigating {
        return Ok(());
    }
    com::checked(
        unsafe { (args.table().success)(args.raw(), &mut success) },
        "Не подтверждён результат навигации",
    )?;
    let status = args
        .query::<ffi::Completed2>(&ffi::COMPLETED2)
        .filter(|args| unsafe { (args.table().http_status)(args.raw(), &mut code) } >= 0)
        .and_then(|_| u16::try_from(code).ok())
        .filter(|code| (100..=599).contains(code));
    let url = source(core)?;
    state.policy.canonical_transport(&url)?;
    state.view.url = url;
    state.view.canonical_url = state.policy.material(&state.view.url).ok();
    state.view.navigating = false;
    state.view.http_status = status;
    let valid = success != 0 && status.is_some_and(|code| (200..300).contains(&code));
    state.view.capture_ready = valid && state.view.canonical_url.is_some();
    state.view.error = (!valid).then(|| http_error(status));
    history(state, core);
    state.changed();
    Ok(())
}

unsafe extern "system" fn script(raw: Raw, hr: Hr, json: *const u16) -> Hr {
    guarded(raw, |handler, _owner, state| {
        let request = match handler.kind {
            Kind::Html(id) | Kind::SequenceStarted(id) => id,
            _ => return Ok(()),
        };
        let Some(pending) = &state.pending else {
            return Ok(());
        };
        if pending.identity().request_id != request || !state.matches(pending.identity()) {
            return Ok(());
        }
        com::checked(hr, "Браузер не завершил чтение материала")?;
        if matches!(handler.kind, Kind::SequenceStarted(_)) {
            let result = unsafe { com::text(json, 32) }?;
            return if result == "true" {
                Ok(())
            } else {
                Err("Страница не разрешила ограниченное чтение .sequence.".into())
            };
        }
        let Some(Pending::Html(id)) = &state.pending else {
            return Ok(());
        };
        let text = unsafe { com::text(json, capture::HTML_JSON_LIMIT) }?;
        let (observed, html) = capture::html(&text, &id.token)?;
        let core = state.core.clone().ok_or("Окно сайта закрыто.")?;
        if observed != id.observed_url
            || source(&core)? != id.observed_url
            || state.policy.material(&observed)? != id.final_url
        {
            return Err("Страница изменилась во время чтения. Материал не передан.".into());
        }
        let Some(Pending::Html(id)) = state.pending.take() else {
            return Ok(());
        };
        state.view.capture_pending = false;
        state.view.error = None;
        state.emit(Event::Captured(Capture {
            provider: id.provider,
            generation: id.generation,
            request_id: id.request_id,
            navigation_id: id.navigation_id,
            initial_url: id.initial_url,
            final_url: id.final_url,
            observed_url: id.observed_url,
            http_status: id.http_status,
            html,
        }));
        state.changed();
        Ok(())
    })
}

fn response(state: &mut State, raw: Raw) -> Result<(), String> {
    let Some(Pending::Sequence(sequence)) = &state.pending else {
        return Ok(());
    };
    if !state.matches(&sequence.identity) {
        return Ok(());
    }
    let token = sequence.identity.token.clone();
    let expected = sequence.transport_url.clone();
    let args =
        unsafe { Com::<ffi::ResponseEvent>::retain(raw) }.ok_or("Нет HTTP-ответа браузера.")?;
    let request =
        unsafe { com::receive::<ffi::Request>(|out| (args.table().request)(args.raw(), out)) }?;
    let url = com::string(policy::URL_LIMIT, |out| unsafe {
        (request.table().uri)(request.raw(), out)
    })?;
    if url != expected {
        return Ok(());
    };
    let method = com::string(16, |out| unsafe {
        (request.table().method)(request.raw(), out)
    })?;
    if method != "GET" {
        return Ok(());
    };
    let headers = unsafe {
        com::receive::<ffi::RequestHeaders>(|out| (request.table().headers)(request.raw(), out))
    }?;
    let actual = com::string(128, |out| unsafe {
        (headers.table().get)(headers.raw(), wide("X-Pianino-Capture").as_ptr(), out)
    });
    if actual.as_deref() != Ok(token.as_str()) {
        return Ok(());
    }
    let response =
        unsafe { com::receive::<ffi::Response>(|out| (args.table().response)(args.raw(), out)) }?;
    let mut status = 0;
    com::checked(
        unsafe { (response.table().status)(response.raw(), &mut status) },
        "Не подтверждён HTTP-ответ .sequence",
    )?;
    let status = u16::try_from(status).map_err(|_| "Некорректный HTTP-ответ .sequence.")?;
    if !(200..300).contains(&status) {
        return Err(http_error(Some(status)));
    }
    let Some(Pending::Sequence(sequence)) = &mut state.pending else {
        return Ok(());
    };
    if sequence.native_status.replace(status).is_some() {
        return Err(
            "Браузер вернул повторный ответ вместо единственного выбранного .sequence.".into(),
        );
    }
    state.finish_sequence();
    Ok(())
}
fn message(state: &mut State, core: &Com<ffi::WebView>, raw: Raw) -> Result<(), String> {
    let Some(Pending::Sequence(sequence)) = &state.pending else {
        return Ok(());
    };
    if !state.matches(&sequence.identity) {
        return Ok(());
    }
    let token = sequence.identity.token.clone();
    let expected_source = sequence.identity.observed_url.clone();
    let args = unsafe { Com::<ffi::Message>::retain(raw) }.ok_or("Нет данных ответа страницы.")?;
    let observed = com::string(policy::URL_LIMIT, |out| unsafe {
        (args.table().source)(args.raw(), out)
    })?;
    if observed != expected_source || source(core)? != expected_source {
        return Ok(());
    };
    let Ok(text) = com::string(capture::MESSAGE_LIMIT, |out| unsafe {
        (args.table().json)(args.raw(), out)
    }) else {
        return Ok(());
    };
    let Some(message) = capture::message(&text, &token)? else {
        return Ok(());
    };
    let Some(Pending::Sequence(sequence)) = &mut state.pending else {
        return Ok(());
    };
    match message {
        capture::Message::Begin { url, status } => {
            if sequence.script_status.is_some()
                || sequence.transport_url != url
                || !(200..300).contains(&status)
            {
                return Err("Источник .sequence изменился во время запроса.".into());
            }
            sequence.script_status = Some(status);
        }
        capture::Message::Chunk { index, bytes } => {
            if sequence.script_status.is_none()
                || sequence.complete
                || index != sequence.next_chunk
                || bytes.len() > capture::SEQUENCE_LIMIT - sequence.bytes.len()
            {
                return Err(
                    "Нарушен порядок или предел частей .sequence. Материал не передан.".into(),
                );
            }
            sequence.bytes.extend_from_slice(&bytes);
            sequence.next_chunk += 1;
            let reply = wide(&capture::ack(&token, index));
            com::checked(
                unsafe { (core.table().post_json)(core.raw(), reply.as_ptr()) },
                "Не удалось подтвердить часть .sequence",
            )?;
        }
        capture::Message::Done { bytes, chunks } => {
            if sequence.script_status.is_none()
                || sequence.complete
                || bytes != sequence.bytes.len()
                || chunks != sequence.next_chunk
                || bytes == 0
            {
                return Err("Браузер не подтвердил полный .sequence.".into());
            }
            sequence.complete = true;
        }
        capture::Message::Failed(error) => return Err(error),
    }
    state.finish_sequence();
    Ok(())
}
