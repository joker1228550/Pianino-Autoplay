//! Local Windows preview. Only this window consumes keyboard and mouse input.
//! The window is owned by this UI thread. No application references cross the ABI.
pub(crate) mod accessibility;
mod appearance;
mod assist_settings;
mod audio_diagnostics;
mod browser;
mod browser_window;
pub(crate) mod calibrate;
pub(crate) mod catalog;
mod clipboard;
pub(crate) mod data;
mod desktop_settings;
mod diagnostic_export;
mod document;
pub(crate) mod game;
mod help;
mod home;
mod ime;
pub(crate) mod import;
mod keyboard_timing_settings;
mod legacy_timing;
mod lesson;
pub(crate) mod manual;
mod midi_import_settings;
mod modal_owner;
mod model_manager;
pub(crate) mod music;
mod native_checkboxes;
pub(crate) mod navigation;
mod notice_bridge;
pub(crate) mod notifications;
pub(crate) mod piano_edit;
pub(crate) mod playback;
mod playback_settings;
pub(crate) mod playlist;
mod preparation_settings;
mod recognition;
pub(crate) mod rehearsal;
mod settings_lifetime;
pub(crate) mod shortcuts;
pub(crate) mod sound;
mod source;
mod update_owner;
mod updates;
pub(crate) mod versions;
pub(crate) mod workspace;
mod writing;
use super::{
    canvas,
    hud::Placement,
    keys, layer,
    model::{Chart, Keys},
    runtime::{Phase, Player},
    training::Training,
};
use crate::shortcuts as sc;
use pianino_preview::{Preview, bank::Bank};
use std::{
    cell::RefCell,
    fs::File,
    io::Read,
    mem::size_of,
    path::{Path, PathBuf},
    ptr::null,
};

type Handle = usize;
#[derive(Default, Clone, Copy)]
#[repr(C)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

#[repr(C)]
struct Class {
    size: u32,
    style: u32,
    proc: extern "system" fn(Handle, u32, usize, isize) -> isize,
    cls: i32,
    extra: i32,
    module: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: *const u16,
    name: *const u16,
    small: Handle,
}

#[derive(Default)]
#[repr(C)]
struct Msg {
    hwnd: Handle,
    msg: u32,
    wp: usize,
    lp: isize,
    time: u32,
    x: i32,
    y: i32,
    private: u32,
}

#[repr(C)]
struct WindowPos {
    hwnd: Handle,
    after: Handle,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    flags: u32,
}

#[repr(C)]
struct Paint {
    dc: Handle,
    erase: i32,
    rect: Rect,
    restore: i32,
    update: i32,
    reserved: [u8; 32],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
    fn GetModuleHandleW(name: *const u16) -> Handle;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn SetProcessDpiAwarenessContext(ctx: isize) -> i32;
    fn GetDpiForWindow(hwnd: Handle) -> u32;
    fn RegisterClassExW(c: *const Class) -> u16;
    fn LoadCursorW(module: Handle, resource: usize) -> Handle;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        param: usize,
    ) -> Handle;
    fn IsWindowVisible(hwnd: Handle) -> i32;
    fn ShowWindow(hwnd: Handle, cmd: i32) -> i32;
    fn PostThreadMessageW(thread: u32, msg: u32, wp: usize, lp: isize) -> i32;
    fn GetMessageW(msg: *mut Msg, hwnd: Handle, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn SendMessageW(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize;
    fn SetWindowTextW(hwnd: Handle, title: *const u16) -> i32;
    fn DefWindowProcW(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize;
    fn BeginPaint(hwnd: Handle, paint: *mut Paint) -> Handle;
    fn EndPaint(hwnd: Handle, paint: *const Paint) -> i32;
    fn ClientToScreen(hwnd: Handle, point: *mut [i32; 2]) -> i32;
    fn GetClientRect(hwnd: Handle, r: *mut Rect) -> i32;
    fn InvalidateRect(hwnd: Handle, r: *const Rect, erase: i32) -> i32;
    fn SetTimer(hwnd: Handle, id: usize, ms: u32, callback: usize) -> usize;
    fn KillTimer(hwnd: Handle, id: usize) -> i32;
    fn GetKeyState(key: i32) -> i16;
    fn PostQuitMessage(code: i32);
    fn SetCapture(hwnd: Handle) -> Handle;
    fn ReleaseCapture() -> i32;
    fn SetWindowPos(hwnd: Handle, after: Handle, x: i32, y: i32, w: i32, h: i32, flags: u32)
    -> i32;
    fn MessageBoxW(hwnd: Handle, text: *const u16, title: *const u16, flags: u32) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn AddFontResourceExW(path: *const u16, flags: u32, unused: usize) -> i32;
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn report(s: &str) {
    // A failed final handoff returns a nonzero process exit to the retained
    // owner. The application is already destroyed; do not create a new modal
    // error window which would keep the owner waiting for this process.
    if std::env::args_os().any(|a| a == "--ci") {
        // The isolated CI owner retains stderr even when startup fails before
        // a window exists. It must not lose the reason or wait on a modal box.
        eprintln!("{s}");
        return;
    }
    if update_owner::closed_failure() {
        return;
    }
    // SAFETY: NUL-terminated strings remain valid until the dialog returns.
    unsafe {
        MessageBoxW(0, wide(s).as_ptr(), wide("Pianino Studio").as_ptr(), 0x10);
    }
}

pub struct App {
    pub learning_page: bool,
    pub settings_page: Option<pianino_neon::studio_navigation::SettingsPage>,
    pub import_page: bool,
    pub workspace: workspace::State,
    pub notifications: notifications::Service,
    notice_observer: notice_bridge::Observer,
    updates_warning: Option<String>,
    pub player: Player,
    pub calibration: calibrate::Panel,
    pub midi: rehearsal::Panel,
    pub sound: sound::Panel,
    pub game: game::Panel,
    pub book: crate::notes::Book,
    pub loading: document::Loading,
    bank: std::sync::Arc<Bank>,
    pending: Option<source::Take>,
    pub audition: Option<(u8, Player)>,
    pub source_audition: source::AuditionState,
    pub practice: Option<Training>,
    pub(crate) assist_preferences: crate::assist_preferences::State,
    saved_review_visit: Option<lesson::ReturnView>,
    pub manual: Option<manual::Visit>,
    focused: bool,
    layer: layer::Layer,
    pub placement: Placement,
    pub overlay: canvas::overlay::Storage,
    pub hud_error: Option<String>,
    hud_layer_error: crate::hud::LayerError,
    pub import: Option<import::Panel>,
    pub catalog: Option<catalog::Panel>,
    pub catalog_download: Option<crate::catalog_download::Runner>,
    pub catalog_library_revision: u64,
    pub data: Option<data::Panel>,
    pub countdown: u8,
    pub cache: canvas::Cache,
    pub chart: Chart,
    pub title: String,
    pub keys: sc::Bindings,
    pub preferences: Option<sc::Editor>,
    pub(crate) command_search: shortcuts::navigation::Owner,
    pub(crate) desktop: desktop_settings::State,
    pub appearance: crate::appearance_settings::State,
    pub piano_edit: Option<piano_edit::Panel>,
    pub binding_error: Option<String>,
    trial: Option<crate::trial_receipt::Challenge>,
    pub history: versions::History,
    pub music: Option<music::Panel>,
    cover_lane: music::covers::CoverLane,
    row_information_lane: crate::library_rows::ReaderLane,
    pub quick_music: music::quick::State,
    pub(crate) music_link: Option<(crate::library::Id, [u8; 32])>,
    last_import: Option<crate::bundle::Summary>,
    pub keyboard: keys::Mapping,
    shifts: u8,
    pub duration: u64,
    pub ci: bool,
    pub measure_full_scan: bool,
    painted_text_bytes: usize,
    text_input_start: Option<std::time::Instant>,
    text_paint_ns: isize,
    polling: bool,
    pub hover: Option<usize>,
    pub focus: Option<usize>,
    pub state: Phase,
    pub frame: u64,
    pub scrub_frame: Option<u64>,
    diagnostic: Option<crate::diagnostics::Logger>,
    pub pressed: Option<usize>,
}
thread_local! { static APP:RefCell<Option<App>>=const {RefCell::new(None)}; }

// Foreground belongs to the desktop, not to one Rust test thread. Only
// fixtures that activate a native host acquire this guard; DIB and pure
// tests stay parallel. Keep it until their windows have been destroyed.
#[cfg(test)]
pub(crate) static NATIVE_HWND_TEST_GUARD: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn read_file(p: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let f = File::open(p).map_err(|e| format!("Не удалось открыть файл. {e}"))?;
    if !f
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= limit as u64)
    {
        return Err("Недопустимый размер файла".into());
    }
    let mut bytes = Vec::new();
    f.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err("Файл изменён во время чтения".into());
    }
    Ok(bytes)
}

fn open_bank(requested: &Path, default: &Path, ci: bool) -> Result<Bank, String> {
    // The Neon prototype labels the stock bank explicitly. Never substitute
    // an unrelated sample file or a different bank without a user's choice.
    let fixture = std::env::var("PIANINO_CI_BANK_FIXTURE").ok();
    let read = |path: &Path| -> Result<Bank, String> {
        let bytes = read_file(path, 28_681_288).map_err(|e| {
            format!(
                "Не удалось прочитать звуковой банк:\n{}\n{e}",
                path.display()
            )
        })?;
        pianino_neon::bank_input::decode(&bytes, ci, fixture.as_deref()).map_err(String::from)
    };
    match read(requested) {
        Ok(bank) => Ok(bank),
        Err(reason) if requested != default && !ci && default.is_file() => {
            let text = wide(&format!(
                "{reason}\n\nИспользовать штатный bank.bin рядом с программой?"
            ));
            // SAFETY: both strings live for the modal prompt, before the
            // main window or any audio thread has started. Default is No.
            if unsafe { MessageBoxW(0, text.as_ptr(), wide("Звучание").as_ptr(), 0x124) } == 6
            {
                read(default)
            } else {
                Err("Банк не выбран. Воспроизведение не запущено".into())
            }
        }
        Err(reason) => Err(format!(
            "{reason}\nУкажите штатный банк или поместите bank.bin рядом с программой."
        )),
    }
}

fn open() -> Result<(App, Option<document::Startup>), String> {
    let mut args = std::env::args_os().skip(1).peekable();
    let ci = args.peek().is_some_and(|a| a == "--ci");
    if ci {
        args.next();
    }
    let mut assist_preferences = crate::assist_preferences::State::new(ci);
    // Read the saved choice without scheduling any work. The ordinary channel
    // has no trusted source or setup owner; the page reloads this same profile.
    let updates_warning = updates::defaults(ci).err();
    let stored = sc::location()
        .ok_or("Папка настроек Windows недоступна")
        .and_then(|path| sc::load(&path));
    let binding_error = stored.as_ref().err().map(|e| e.to_string());
    let mut keys = stored.unwrap_or_default();
    if args.peek().is_some_and(|a| a == "--extended-keys") {
        args.next();
        keys = sc::Bindings::extended();
    }
    if args.peek().is_some_and(|a| a == "--keys") {
        args.next();
        keys.override_transport(
            Keys::parse(&args.next().ok_or("Укажите клавиши")?.to_string_lossy())?.0,
        );
    }
    let keyboard = if args.peek().is_some_and(|a| a == "--layout") {
        args.next();
        match args.next().and_then(|v| v.into_string().ok()).as_deref() {
            Some("studio") => keys::Mapping::Studio,
            Some("virtual") => keys::Mapping::Virtual,
            _ => return Err("Выберите раскладку virtual или studio".into()),
        }
    } else {
        keys::Mapping::Virtual
    };
    let part = if args.peek().is_some_and(|a| a == "--part") {
        args.next();
        Some(
            args.next()
                .ok_or("Укажите уровень")?
                .to_string_lossy()
                .into_owned(),
        )
    } else {
        None
    };
    let speed = if part.is_some() && args.peek().is_some_and(|a| a == "--speed") {
        args.next();
        args.next()
            .and_then(|s| s.to_string_lossy().parse::<u8>().ok())
            .filter(|n| matches!(n, 50 | 70 | 85 | 100))
            .ok_or("Выберите скорость 50, 70, 85 или 100%")?
    } else {
        100
    };
    let fixed = part.is_some() && args.next_if(|a| a == "--fixed").is_some();
    let mut skill = if args.next_if(|a| a == "--skill-profile").is_some() {
        if part.is_none() || keyboard != keys::Mapping::Virtual {
            return Err("Профиль 3.18.7 доступен для Assist с раскладкой Virtual Piano".into());
        }
        let path = args.next().ok_or("Укажите файл профиля навыков")?;
        let (skill, raw) = calibrate::exercise::load_skill(Path::new(&path))?;
        assist_preferences.stage_profile(crate::assist_preferences::Profile::read(raw)?);
        Some(skill)
    } else {
        None
    };
    let quiet = part.is_some() && args.peek().is_some_and(|a| a == "--quiet");
    if quiet {
        args.next();
    }
    let base = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .ok_or("Нет каталога")?
        .to_owned();
    let new_score = args.next_if(|a| a == "--new").is_some();
    let demo = args.next_if(|a| a == "--demo").is_some();
    let first = args.next().map(PathBuf::from);
    let second = args.next().map(PathBuf::from);
    if args.next().is_some() {
        return Err("Ожидается банк и одна партия".into());
    }
    let (bank_path, midi_path) = match (first, second) {
        (Some(bank), Some(path)) => (bank, Some(path)),
        (Some(path), None)
            if !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("bin")) =>
        {
            (base.join("bank.bin"), Some(path))
        }
        (bank, None) => (bank.unwrap_or_else(|| base.join("bank.bin")), None),
        (None, Some(_)) => return Err("Не указан файл".into()),
    };
    document::validate_startup(midi_path.as_deref(), part.is_some(), new_score, demo)?;
    if part
        .as_deref()
        .is_some_and(|level| !matches!(level, "beginner" | "easy" | "medium" | "hard" | "expert"))
    {
        return Err("Выберите уровень beginner, easy, medium, hard или expert".into());
    }
    // Only the tiny empty/demo document is built before creating the window.
    // An explicit file is read once by the same cancellable worker as Open.
    let startup = midi_path.map(|path| document::Startup {
        path,
        training: part.as_ref().map(|level| source::StartupTraining {
            level: level.clone(),
            speed,
            hints: !quiet,
            fixed,
            keyboard,
            skill: skill.take(),
        }),
    });
    let (midi_path, book) = document::startup(
        None,
        &base,
        part.is_some() && startup.is_none(),
        new_score,
        demo,
    )?;
    let title = document::title(&midi_path, &book);
    let song = if part.is_some() && startup.is_none() {
        game::piano(book.project.song()).into_owned()
    } else {
        book.project.song().clone()
    };
    let bank = std::sync::Arc::new(open_bank(&bank_path, &base.join("bank.bin"), ci)?);
    let duration = if book.is_home() {
        0
    } else {
        pianino_preview::document_timing(&song, &bank, pianino_preview::Tone::Classic)?.frames
    };
    let mut chart = Chart::new(&song);
    let mut practice = part
        .as_deref()
        .filter(|_| startup.is_none())
        .map(|name| {
            crate::training::setup::Options {
                level: name.into(),
                speed,
                hints: !quiet,
                fixed,
                keyboard,
                skill: skill.clone(),
            }
            .prepare(&song, &chart, duration, &book.project)
        })
        .transpose()?;
    if let Some(t) = &mut practice {
        t.attach_history(&title, ci, book.project.bytes());
        t.bind_review_project(&book.project)?;
    }
    let mask = practice.as_ref().map(|p| p.session.assigned().to_vec());
    let desktop = desktop_settings::State::new(ci);
    crate::runtime::select_route(crate::runtime::Route {
        endpoint: desktop.initial.preview.endpoint.clone(),
        profile: desktop.initial.preview.buffer_profile,
    });
    let mut player = Player::new(song, bank.clone(), ci, duration, mask)?;
    player.set_volume(desktop.initial.preview.volume);
    let duration = match practice.as_mut() {
        Some(t) => t.apply(&mut chart, &mut player)?,
        None => duration,
    };
    for font in [
        "Manrope-Regular",
        "Manrope-SemiBold",
        "Manrope-Bold",
        "Unbounded-Medium",
    ] {
        let path = base.join("fonts").join(format!("{font}.ttf"));
        if path.is_file() {
            // SAFETY: load only packaged local fonts, private to this process.
            unsafe {
                AddFontResourceExW(wide(&path.to_string_lossy()).as_ptr(), 16, 0);
            }
        }
    }
    Ok((
        App {
            learning_page: false,
            settings_page: None,
            import_page: false,
            loading: if startup.is_some() {
                document::Loading::for_startup()
            } else {
                document::Loading::default()
            },
            notifications: notifications::Service::new(ci),
            notice_observer: notice_bridge::Observer::default(),
            updates_warning,
            calibration: calibrate::Panel::default(),
            sound: sound::Panel::new(midi_path.clone()),
            game: game::Panel::new(midi_path.clone()),
            midi: rehearsal::Panel::new(midi_path, ci),
            book,
            bank,
            pending: None,
            audition: None,
            source_audition: source::AuditionState::default(),
            player,
            practice,
            hud_error: desktop
                .warning
                .clone()
                .or_else(|| assist_preferences.warning.clone()),
            assist_preferences,
            saved_review_visit: None,
            manual: None,
            workspace: workspace::State::default(),
            focused: false,
            layer: layer::Layer::default(),
            placement: Placement::from_stored(desktop.initial.hud),
            overlay: canvas::overlay::Storage::default(),
            hud_layer_error: crate::hud::LayerError::default(),
            import: None,
            catalog: None,
            catalog_download: None,
            catalog_library_revision: 0,
            data: None,
            countdown: 0,
            cache: canvas::Cache::default(),
            duration,
            chart,
            title,
            keys,
            preferences: None,
            command_search: shortcuts::navigation::Owner::default(),
            desktop,
            appearance: crate::appearance_settings::State::new(),
            piano_edit: None,
            trial: std::env::var("PIANINO_TRIAL")
                .ok()
                .and_then(|input| crate::trial_receipt::Challenge::parse(&input)),
            binding_error,
            history: versions::History::new(ci),
            music: None,
            cover_lane: music::covers::CoverLane::default(),
            row_information_lane: crate::library_rows::ReaderLane::default(),
            quick_music: music::quick::State::new(ci),
            music_link: None,
            last_import: None,
            keyboard,
            shifts: 0,
            ci,
            painted_text_bytes: 0,
            text_input_start: None,
            text_paint_ns: 0,
            measure_full_scan: ci && std::env::var_os("PIANINO_MEASURE_FULL_SCAN").is_some(),
            polling: false,
            hover: None,
            focus: None,
            pressed: None,
            scrub_frame: None,
            state: Phase::Ready,
            frame: 0,
            diagnostic: diagnostic_logger(ci),
        },
        startup,
    ))
}

fn diagnostic_logger(ci: bool) -> Option<crate::diagnostics::Logger> {
    let directory = if ci {
        PathBuf::from(std::env::var_os("PIANINO_DIAGNOSTICS_DIR")?)
    } else {
        sc::location()?.parent()?.join("Diagnostics/runtime")
    };
    crate::diagnostics::Logger::start(directory)
}

fn diagnostic_snapshot(hwnd: Handle, app: &App) -> crate::diagnostics::Snapshot {
    let (queue_phase, queue_items) = app.music.as_ref().map_or((255, u16::MAX), |panel| {
        (
            panel.deck.phase as u8,
            panel.deck.queue.items.len().min(10_000) as u16,
        )
    });
    // SAFETY: the borrowed UI window is owned by the current thread.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let flags = u16::from(app.focused)
        | (u16::from(app.book.is_home()) << 1)
        | (u16::from(app.book.text.is_some()) << 2)
        | (u16::from(app.binding_error.is_some()) << 3)
        | (u16::from(app.hud_error.is_some()) << 4)
        | (u16::from(app.history.warning.is_some()) << 5)
        | (u16::from(app.game.error) << 6)
        | (u16::from(app.sound.error) << 7)
        | (u16::from(app.music.as_ref().is_some_and(|m| m.error || m.deck.error)) << 8);
    let mode = if app.manual.is_some() {
        2
    } else if app.practice.is_some() {
        1
    } else if app.game.open {
        3
    } else if app.book.text.is_some() {
        4
    } else {
        0
    };
    crate::diagnostics::Snapshot {
        phase: app.player.read().0 as u8,
        mode,
        dpi: u16::try_from(dpi)
            .ok()
            .filter(|d| (48..=768).contains(d))
            .unwrap_or(0),
        backend: if app.ci {
            1
        } else if app.player.output_key().is_some() {
            2
        } else {
            0
        },
        buffer_frames: app.player.output_key().map_or(0, |key| key.1),
        volume: app.player.volume(),
        midi: if app.midi.step == 3 {
            3
        } else if app.midi.verified {
            2
        } else if app.midi.step == 2 {
            1
        } else if app.midi.step > 3 {
            4
        } else {
            0
        },
        queue_phase,
        queue_items,
        flags,
        speed: app.player.diagnostic_speed(),
    }
}

fn observe_diagnostics(hwnd: Handle, app: &mut App) {
    if app.diagnostic.is_some() {
        let snapshot = diagnostic_snapshot(hwnd, app);
        if let Some(logger) = app.diagnostic.as_mut() {
            logger.observe(snapshot);
            if let Some(fault) = logger.take_recovered_failure() {
                // The disk owner validated the previous journal. Only closed
                // enums reach this one-time notice; no load or playback starts.
                notice_bridge::emit(
                    hwnd,
                    app,
                    pianino_neon::notifications::Event::new(
                        pianino_neon::notifications::Category::Errors,
                        "Сохранённая ошибка",
                        fault.restart_message(),
                    ),
                );
            }
        }
    }
}

fn mark_diagnostics(
    hwnd: Handle,
    finding: crate::diagnostics::Finding,
    comment: Option<String>,
) -> bool {
    APP.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return false;
        };
        let Some(app) = slot.as_mut() else {
            return false;
        };
        let snapshot = diagnostic_snapshot(hwnd, app);
        app.diagnostic
            .as_mut()
            .is_some_and(|logger| logger.mark(snapshot, finding, comment))
    })
}

fn manual_diagnostics_boundary(
    hwnd: Handle,
    start: bool,
    routes: crate::diagnostics::Routes,
) -> bool {
    APP.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return false;
        };
        let Some(app) = slot.as_mut() else {
            return false;
        };
        let snapshot = diagnostic_snapshot(hwnd, app);
        app.diagnostic
            .as_mut()
            .is_some_and(|logger| logger.manual_boundary(start, snapshot, routes))
    })
}

fn manual_diagnostics_status() -> Option<crate::diagnostics::Status> {
    APP.with(|slot| {
        let slot = slot.try_borrow().ok()?;
        Some(slot.as_ref()?.diagnostic.as_ref()?.status())
    })
}

fn finish_diagnostics(hwnd: Handle, kind: crate::diagnostics::Kind) {
    APP.with(|slot| {
        if let Some(app) = slot.borrow_mut().as_mut() {
            finish_app_diagnostics(hwnd, app, kind);
        }
    });
}

fn finish_app_diagnostics(hwnd: Handle, app: &mut App, kind: crate::diagnostics::Kind) {
    // Only after the message callback/pump has unwound. Retain late worker
    // faults before the final snapshot and join the journal as well as the
    // product workers. AppOwner repeats this idempotently on an early exit.
    document::drain_on_shutdown(app);
    sound::drain_on_shutdown(app);
    workspace::export::drain_on_shutdown(app);
    versions::drain_on_shutdown(app);
    rehearsal::drain_on_shutdown(app);
    calibrate::drain_on_shutdown(app);
    catalog::drain_on_shutdown(app);
    source::drain_on_shutdown(app);
    playlist::drain_on_shutdown(app);
    let snapshot = diagnostic_snapshot(hwnd, app);
    if let Some(logger) = app.diagnostic.take() {
        let _ = logger.finish(kind, snapshot);
    }
}

fn invalidate(hwnd: Handle) {
    // SAFETY: this handle belongs to the current UI thread.
    unsafe {
        InvalidateRect(hwnd, null(), 0);
    }
}

impl App {
    pub(crate) fn audition_busy(&self) -> bool {
        source::busy(self)
    }
    pub(crate) fn audition_kind(&self) -> Option<u8> {
        self.source_audition
            .which()
            .or_else(|| self.audition.as_ref().map(|(which, _)| *which))
    }
    pub(crate) fn audition_waiting(&self) -> bool {
        self.source_audition.waiting()
    }
    pub fn staged(&self) -> bool {
        self.pending.is_some()
    }
}

fn updates_activity(owner: Handle, app: &App) -> crate::updates::Activity {
    let busy = !modal_owner::close_guard()
        || notice_bridge::performing(app)
        || app.loading.active()
        || app.quick_music.import.is_some()
        || app.staged()
        || app.pressed.is_some()
        || app.calibration.active()
        || app.calibration.busy()
        || app.game.loading()
        || app
            .game
            .acapella
            .as_ref()
            .is_some_and(|panel| panel.blocks_update())
        || sound::busy(app)
        || workspace::export::busy(app)
        || rehearsal::busy(app)
        || source::busy(app)
        || playlist::busy(app)
        || app.import.as_ref().is_some_and(|panel| panel.busy())
        || recognition::busy(owner)
        || model_manager::busy()
        || diagnostic_export::busy()
        || help::busy(owner)
        || audio_diagnostics::busy(owner)
        || browser_window::busy(owner)
        || app.history.busy()
        || app
            .practice
            .as_ref()
            .is_some_and(|training| training.active || training.history_busy())
        || app.data.as_ref().is_some_and(|panel| panel.busy())
        || app.music.as_ref().is_some_and(|panel| {
            panel.busy()
                || panel.accessibility_writing()
                || panel.legacy.as_ref().is_some_and(|legacy| legacy.busy())
                || panel
                    .transfer
                    .as_ref()
                    .is_some_and(|transfer| transfer.busy())
                || panel
                    .art
                    .editor
                    .as_ref()
                    .is_some_and(|editor| editor.saving)
        })
        || app
            .catalog
            .as_ref()
            .is_some_and(|panel| panel.polls() || panel.writing() || !panel.queue_idle())
        || app
            .catalog_download
            .as_ref()
            .is_some_and(|runner| runner.polls())
        || catalog::transfer::busy(owner);
    if busy {
        crate::updates::Activity::Busy
    } else {
        crate::updates::Activity::Idle
    }
}

fn open_updates(owner: Handle, app: &App) -> Result<(), String> {
    if app
        .preferences
        .as_ref()
        .is_some_and(|panel| panel.draft != app.keys)
    {
        return Err("Сначала сохраните или отмените изменения клавиш".into());
    }
    updates::open(
        owner,
        app.ci,
        app.appearance.applied.text_scale,
        updates_activity(owner, app),
        update_owner::state(),
    )
}

fn sync_updates(owner: Handle) {
    // Do not keep an APP borrow while a native page updates its child controls.
    // This also runs after child-window messages, not only playback refreshes.
    let activity = APP.with(|slot| {
        slot.try_borrow()
            .ok()?
            .as_ref()
            .map(|app| updates_activity(owner, app))
    });
    if let Some(activity) = activity {
        updates::sync(activity, update_owner::state());
    }
}

fn window_title(app: &App) -> Vec<u16> {
    if app.ci {
        wide(&format!("Pianino Studio | M1 | {:?}", app.state))
    } else if std::env::var_os("PIANINO_MUSIC_PROFILE").is_some() {
        wide("Pianino Studio · Музыкальная копия · Закройте окно для возврата")
    } else if std::env::var_os("PIANINO_DRAFT_PROFILE").is_some() {
        wide("Pianino Studio · Отдельный профиль · Закройте окно для возврата")
    } else if std::env::var_os("PIANINO_COPY").is_some() {
        wide("Pianino Studio · Отдельная копия · Закройте окно для возврата")
    } else if app.state == Phase::Error
        && let Some(error) = app.player.error()
    {
        wide(&format!("Pianino Studio · {error}"))
    } else if app.state == Phase::Error && crate::runtime::selected_output().is_some() {
        wide("Pianino Studio · Проверьте аудиовыход в разделе «Звучание»")
    } else {
        wide("Pianino Studio R2 · Горячие клавиши в разделе «Управление»")
    }
}
fn caption(hwnd: Handle, app: &App) {
    let title = window_title(app);
    // SAFETY: UI thread owns the window and the temporary UTF-16 string.
    unsafe {
        SetWindowTextW(hwnd, title.as_ptr());
    }
}

fn sync_layer(hwnd: Handle, app: &mut App) {
    if app.book.is_home()
        || app.workspace.learning
        || app.settings_page.is_some()
        || app.import_page
        || app.import.is_some()
        || app.desktop.hud_choosing
        || app.data.is_some()
        || app.preferences.is_some()
        || app.history.panel.is_some()
        || app.music.is_some()
        || app.midi.step != 0
        || app.sound.open
        || app.game.open
        || app.book.open
        || app.calibration.active()
        || !app.placement.visible()
        || app.practice.as_ref().is_some_and(|t| t.panel().is_some())
    {
        app.layer.hide();
        return;
    }
    // SAFETY: hwnd is the local owner, on the same UI thread.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let options = app.placement.settings();
    let keys = canvas::overlay::keyboard(app);
    let whites = (keys.first..=keys.last)
        .filter(|p| !matches!(p % 12, 1 | 3 | 6 | 8 | 10))
        .count();
    let Some(bounds) = layer::viewport(hwnd).and_then(|r| options.bounds(r, dpi, whites)) else {
        app.layer.hide();
        return;
    };
    // The click-through popup can cover its own editor. Keep the exact
    // preview geometry while leaving the owner's controls readable.
    let mut toolbar = 0;
    if app.placement.editing() {
        let mut origin = [0, 0];
        let mut rect = Rect::default();
        // SAFETY: both output buffers live throughout these same-thread calls.
        if unsafe { GetClientRect(hwnd, &mut rect) != 0 && ClientToScreen(hwnd, &mut origin) != 0 }
        {
            let layout = canvas::Layout::new(rect.r, rect.b, dpi);
            toolbar = (origin[1] + layout.hud_toolbar_bottom(true) - bounds[1]).clamp(0, bounds[3]);
        }
    }
    let mut layer = std::mem::take(&mut app.layer);
    let result = layer.show(hwnd, bounds, options.opacity(), |dc, buf| {
        canvas::overlay::paint(dc, buf, bounds, app);
        for pixel in &mut buf[..(toolbar * bounds[2]) as usize] {
            // Scale A and each premultiplied colour equally.
            *pixel = (*pixel >> 3) & 0x1f1f1f1f;
        }
    });
    if let Err(reason) = result {
        layer.hide();
        app.hud_layer_error.failed(&mut app.hud_error, reason);
        app.placement.cancel();
        app.placement.active = false;
        invalidate(hwnd);
    } else if app.hud_layer_error.redrawn(&mut app.hud_error) {
        // A successful overlay redraw only clears its own previous failure.
        // Preference read/write errors remain visible until an explicit action.
        invalidate(hwnd);
    }
    app.layer = layer;
}

const HISTORY_READY: u32 = 0x815c;

pub(crate) fn history_waker(ci: bool) -> impl Fn() + Send + 'static {
    // SAFETY: capture the ID on the thread that owns the message loop.
    let owner = unsafe { GetCurrentThreadId() };
    let muted = ci && std::env::var_os("PIANINO_TEST_HISTORY_POLL_ONLY").is_some();
    move || {
        if !muted {
            // SAFETY: no HWND or borrowed data crosses threads. Queue failure
            // or a modal loop consuming the hint leaves timer 1 as fallback.
            unsafe {
                PostThreadMessageW(owner, HISTORY_READY, 0, 0);
            }
        }
    }
}

fn poll_history(hwnd: Handle, app: &mut App) -> bool {
    app.practice.as_mut().is_some_and(|t| {
        let before = t.history_status;
        let pending = t.poll_history();
        let reviews_changed = t.reviews.poll();
        if reviews_changed {
            t.history_focus = None;
        }
        if t.history_status != before || reviews_changed {
            invalidate(hwnd);
        }
        pending || t.reviews.busy()
    })
}

fn refresh(hwnd: Handle, app: &mut App) {
    refresh_view(hwnd, app, false);
}

// A press and release may both land inside a single audio buffer. The
// rendered key state changes even if the transport cursor did not move.
fn refresh_view(hwnd: Handle, app: &mut App, input_changed: bool) {
    lesson::discard_replaced_visit(app);
    let seconds = app.player.tick(std::time::Instant::now());
    let (mut state, mut frame) = app.player.read();
    if let Some(v) = &mut app.manual {
        if !matches!(state, Phase::Playing) {
            v.guide.release();
        }
        frame = v.frame(state, app.duration);
    }
    calibrate::validate(app, state);
    if state == Phase::Ready && app.practice.as_ref().is_some_and(|t| t.restored) {
        state = Phase::Finished;
        frame = app.duration;
    }
    if let Some(t) = &mut app.practice {
        if let Err(reason) = t.sync(&mut app.player, &mut app.chart, state, frame) {
            t.cancel(&mut app.player);
            t.notice = Some(reason);
            app.player.action(2);
            invalidate(hwnd);
        }
    }
    if state == Phase::Finished {
        let next = app
            .practice
            .as_mut()
            // A returned historical view must stay idle even if the moved
            // live desk retained a pending tempo-ladder step.
            .filter(|t| !t.reviews.opened())
            .and_then(|t| t.desk.as_mut())
            .and_then(|d| {
                let speed = d.ladder.next.take()?;
                d.speed = speed;
                Some(speed)
            });
        if next.is_some() && lesson::start(app) {
            refresh(hwnd, app);
            return;
        }
    }
    let history_pending = poll_history(hwnd, app);
    let hud_changed = app.placement.session(
        (app.manual.is_some() || app.practice.is_some())
            && state.busy()
            && state != Phase::Stopping,
    );
    let changed = input_changed
        || hud_changed
        || seconds != app.countdown
        || state != app.state
        || frame != app.frame;
    app.countdown = seconds;
    if state != app.state {
        app.state = state;
        caption(hwnd, app);
        invalidate(hwnd);
    }
    // A second pause command may arrive before the UI sees the first reply.
    let source_poll = source::watch(hwnd, app);
    let poll = app.player.needs_poll(state) || source_poll || history_pending;
    if poll != app.polling {
        // SAFETY: one timer per window, dispatched on the owner thread.
        unsafe {
            if poll {
                app.polling = SetTimer(hwnd, 1, 16, 0) != 0;
            } else {
                KillTimer(hwnd, 1);
                app.polling = false;
            }
        }
    }
    if changed {
        app.frame = frame;
        invalidate(hwnd);
        if hud_changed || app.placement.visible() {
            sync_layer(hwnd, app);
        }
    }
}

enum Setup {
    Play,
    SwitchMode,
    Speed(u8),
}

fn prepare(hwnd: Handle, app: &mut App, setup: Setup) -> bool {
    calibrate::snapshot(app);
    let Some(t) = &mut app.practice else {
        return true;
    };
    let result = match setup {
        Setup::SwitchMode if t.session.fixed_song() => t.adaptive(app.keyboard, t.session.speed()),
        Setup::SwitchMode => t.fixed(app.keyboard, t.session.speed()),
        Setup::Play if t.session.fixed_song() => t.fixed(app.keyboard, t.session.speed()),
        Setup::Speed(speed) if t.session.fixed_song() => t.fixed(app.keyboard, speed),
        Setup::Play => t.adaptive(app.keyboard, t.session.speed()),
        Setup::Speed(speed) => t.adaptive(app.keyboard, speed),
    }
    .and_then(|()| t.apply(&mut app.chart, &mut app.player));
    match result {
        Ok(duration) => {
            app.duration = duration;
            app.frame = 0;
            t.active = matches!(setup, Setup::Play);
        }
        Err(reason) => {
            t.notice = Some(reason);
            invalidate(hwnd);
            return false;
        }
    }
    invalidate(hwnd);
    sync_layer(hwnd, app);
    true
}

fn action(hwnd: Handle, app: &mut App, k: usize) {
    if playlist::busy(app)
        && (k == 0 || k == 1 && matches!(app.player.read().0, Phase::Paused | Phase::CountPaused))
    {
        app.hud_error = Some("Дождитесь завершения очереди прослушивания перед запуском.".into());
        invalidate(hwnd);
        return;
    }
    if app.workspace.export.is_some()
        && (k == 0 || k == 1 && matches!(app.player.read().0, Phase::Paused | Phase::CountPaused))
    {
        app.hud_error = Some("Завершите экспорт перед запуском исполнения.".into());
        invalidate(hwnd);
        return;
    }
    if k == 2 {
        source::stop(app);
    }
    if source::busy(app)
        && (k == 0 || k == 1 && matches!(app.player.read().0, Phase::Paused | Phase::CountPaused))
    {
        app.hud_error = Some("Дождитесь завершения прослушивания источника перед запуском.".into());
        invalidate(hwnd);
        return;
    }
    // A hidden, cancelled calibration still owns its endpoint. Consult the
    // actual player phase before any pending take, setup, or output starts;
    // Stop and an ordinary pause remain available during this drain.
    if sound::blocks_transport(app, k, app.player.read().0) {
        app.hud_error = Some("Дождитесь завершения прослушивания звучания перед запуском.".into());
        invalidate(hwnd);
        return;
    }
    if app.calibration.blocks_transport(k, app.player.read().0) {
        app.hud_error = Some("Дождитесь завершения проверки аудиовыхода перед запуском.".into());
        invalidate(hwnd);
        return;
    }
    app.workspace.focus = None;
    app.workspace.more = false;
    if k == 2 {
        recognition::stop_audition(hwnd);
    }
    if k >= 3 || app.book.is_home() {
        return;
    }
    refresh(hwnd, app);
    if k == 0 || k == 1 && matches!(app.state, Phase::Paused | Phase::CountPaused) {
        recognition::stop_audition(hwnd);
    }
    if k == 0 && app.player.midi_output().is_some() && app.midi.input_active() {
        app.hud_error = Some("Завершите приём MIDI перед запуском MIDI-выхода".into());
        invalidate(hwnd);
        return;
    }
    if let Some(v) = &mut app.manual {
        match k {
            0 if !app.state.busy() || app.state == Phase::Stopping => v.restart(),
            1 | 2 => v.guide.release(),
            _ => return,
        }
        app.player.action(k);
        refresh_view(hwnd, app, true);
        return;
    }
    if k == 0 && !app.state.busy() && lesson::running(app) {
        lesson::start(app);
        refresh(hwnd, app);
        invalidate(hwnd);
        sync_layer(hwnd, app);
        return;
    }
    if k == 0
        && !app.state.busy()
        && let Some(take) = app.pending.take()
    {
        take.activate(app);
    }
    if app.practice.is_some() {
        if k == 0 && lesson::running(app) {
            return;
        }
        if k == 0
            && (!app.state.busy() || app.state == Phase::Stopping)
            && !prepare(hwnd, app, Setup::Play)
        {
            return;
        }
        if let Some(t) = &mut app.practice {
            if k == 2 && app.state.busy() {
                t.cancel(&mut app.player);
            }
            if k == 1 && app.state == Phase::Playing {
                t.release(&mut app.player);
            }
        }
    }
    if k == 0 && (!app.state.busy() || app.state == Phase::Stopping) && app.practice.is_none() {
        if let Err(reason) = playback::configure(app.ci, &mut app.player) {
            app.hud_error = Some(reason.into());
            invalidate(hwnd);
            return;
        }
        app.hud_error = None;
    }
    app.player.action(k);
    refresh(hwnd, app);
}

// The keyboard is sampled against the worker's current played frame, not
// against the last WM_TIMER or paint. The same refresh commits the visible
// window before scoring, so a late timer cannot change an announced attack.
fn note_down(hwnd: Handle, app: &mut App, note: u8, repeated: bool) {
    if repeated || !app.player.accepts_input() {
        return;
    }
    let (phase, frame) = app.player.read();
    calibrate::validate(app, phase);
    let Some(t) = &mut app.practice else {
        return;
    };
    if !t.focused || !t.active || phase != Phase::Playing || !t.held.edge(note, true, false) {
        return;
    }
    // Publish the note before painting the overlay. Repainting the DIB can
    // take several milliseconds and must never delay the attack.
    let result = t
        .sync(&mut app.player, &mut app.chart, phase, frame)
        .and_then(|()| t.press(&mut app.player, note, frame));
    if let Err(reason) = result {
        t.cancel(&mut app.player);
        t.notice = Some(reason);
        app.player.action(2);
    }
    refresh_view(hwnd, app, true);
}

fn pause_practice(hwnd: Handle, app: &mut App) {
    if let Some(v) = &mut app.manual {
        v.guide.release();
        app.player.pause_for_focus();
        refresh_view(hwnd, app, true);
    }
    if let Some(t) = &mut app.practice {
        t.release(&mut app.player);
        app.player.pause_for_focus();
        refresh(hwnd, app);
    }
}
fn shift_mask(lp: isize) -> u8 {
    if (lp >> 16) & 255 == 54 { 2 } else { 1 }
}
fn switch_keyboard(hwnd: Handle, app: &mut App) {
    if app.state.busy()
        || app.placement.editing()
        || app.practice.as_ref().is_some_and(|t| t.panel().is_some())
    {
        return;
    }
    let recheck = app.game.active.is_some();
    if recheck && let Err(e) = game::reset(app) {
        app.hud_error = Some(e.into());
        invalidate(hwnd);
        return;
    }
    app.keyboard = match app.keyboard {
        keys::Mapping::Studio => keys::Mapping::Virtual,
        keys::Mapping::Virtual => keys::Mapping::Studio,
    };
    app.overlay = canvas::overlay::Storage::default();
    calibrate::reload(hwnd, app);
    if recheck {
        game::open(hwnd, app);
    }
    invalidate(hwnd);
    sync_layer(hwnd, app);
}
fn client_layout(hwnd: Handle) -> canvas::Layout {
    let mut rect = Rect::default();
    // SAFETY: all message-specific pointers below are used only during this call.
    let dpi = unsafe {
        GetClientRect(hwnd, &mut rect);
        GetDpiForWindow(hwnd)
    };
    canvas::Layout::new(rect.r, rect.b, dpi)
}
fn app_layout(hwnd: Handle, app: &App) -> canvas::Layout {
    client_layout(hwnd).with_app(app)
}
fn route(hwnd: Handle, msg: u32, wp: usize, lp: isize, app: &mut App) -> Option<isize> {
    playlist::poll_completed(app);
    if msg == 0x10 && playlist::busy(app) {
        if update_owner::closing() {
            return Some(0);
        }
        playlist::cancel_for_window_close(hwnd, app);
    }
    workspace::export::poll_completed(hwnd, app);
    if msg == 0x10 && workspace::export::guard_close(hwnd, app) {
        return Some(0);
    }
    source::poll_completed(hwnd, app);
    if app.ci && msg == 0x8152 && (750..=753).contains(&wp) {
        return Some(source::metric(app, wp));
    }
    if msg == 0x10 && source::busy(app) {
        if update_owner::closing() {
            return Some(0);
        }
        source::stop(app);
    }
    if calibrate::poll_completed(hwnd, app) {
        invalidate(hwnd);
    }
    if rehearsal::poll_completed(app) {
        invalidate(hwnd);
    }
    if workspace::fragment::captured_route(hwnd, app, msg, wp, lp) {
        return Some(0);
    }
    // Stop the performance before any unrelated modal/editor close guard
    // can consume the window close. Update-owner refusal must never be
    // converted into an ordinary deferred application exit.
    if msg == 0x10
        && let Some(panel) = &mut app.game.acapella
        && panel.request_window_close(!update_owner::closing())
    {
        invalidate(hwnd);
        return Some(0);
    }
    if msg == 0x10
        && app
            .quick_music
            .request_import_close(!update_owner::closing())
    {
        invalidate(hwnd);
        return Some(0);
    }
    if msg == 0x10 && calibrate::guard_close(hwnd, app) {
        return Some(0);
    }
    if msg == 0x8169 {
        return Some(if app.ci && lp >= 0 {
            app.player.midi_probe(wp, lp as usize)
        } else {
            -1
        });
    }
    if msg == 0x816a {
        return Some(if app.ci {
            match wp {
                18 => isize::from(app.book.dirty()),
                19 => app.book.project.revision() as isize,
                20 => workspace::fragment::selected(app).map_or(-1, |r| r.start as isize),
                21 => workspace::fragment::selected(app).map_or(-1, |r| r.end as isize),
                22 => isize::from(workspace::fragment::captured(app)),
                23 => workspace::fragment::preview(app).map_or(-1, |r| r.start as isize),
                24 => workspace::fragment::preview(app).map_or(-1, |r| r.end as isize),
                25 => app
                    .practice
                    .as_ref()
                    .and_then(|t| t.desk.as_ref()?.selected_note(&t.original))
                    .map_or(-1, |index| index as isize),
                26 => app
                    .practice
                    .as_ref()
                    .and_then(|t| t.session.assigned().get(lp as usize))
                    .map_or(-1, |human| isize::from(*human)),
                27 => app
                    .practice
                    .as_ref()
                    .map_or(-1, |t| t.reviews.owner as isize),
                28 | 29 => app.practice.as_ref().map_or(-1, |_| {
                    let part = if wp == 28 {
                        crate::score_parts::Part::Human
                    } else {
                        crate::score_parts::Part::Program
                    };
                    isize::from(workspace::parts::view(app).shown(part))
                }),
                30..=39 => workspace::learning::review::desk(app).map_or(-2, |(d, t)| {
                    let event = d
                        .review_events(&app.book.project, &t.session)
                        .get(d.review_cursor);
                    let range = d.review_range(&app.book.project, &t.session);
                    match wp {
                        30 => {
                            if d.selected < d.problems.len() {
                                d.selected as isize
                            } else {
                                -1
                            }
                        }
                        31 => d.review_cursor as isize,
                        32 => d.review_events(&app.book.project, &t.session).len() as isize,
                        33 => range.map_or(-1, |r| r.start as isize),
                        34 => range.map_or(-1, |r| r.end as isize),
                        35 => d.problems.len() as isize,
                        36 => event.map_or(-1, |e| e.id as isize),
                        37 => event
                            .and_then(|e| e.expected_frame)
                            .map_or(-1, |f| f as isize),
                        38 => event
                            .and_then(|e| e.actual_frame)
                            .map_or(-1, |f| f as isize),
                        39 => event
                            .and_then(|e| e.error_ms)
                            .map_or(isize::MIN, |ms| (ms * 1000.).round() as isize),
                        _ => -1,
                    }
                }),
                40..=46 => app
                    .practice
                    .as_ref()
                    .and_then(|t| t.session.events().get(lp as usize))
                    .map_or(-1, |e| match wp {
                        40 => e.id as isize,
                        41 => e.expected_frame.map_or(-1, |f| f as isize),
                        42 => e.actual_frame.map_or(-1, |f| f as isize),
                        43 => e.expected_pitch.map_or(-1, isize::from),
                        44 => e.actual_pitch.map_or(-1, isize::from),
                        45 => e
                            .error_ms
                            .map_or(isize::MIN, |ms| (ms * 1000.).round() as isize),
                        46 => e.grade as isize,
                        _ => -1,
                    }),
                47 => app
                    .practice
                    .as_ref()
                    .and_then(|t| t.session.applied_offset_us())
                    .map_or(isize::MIN, |offset| offset as isize),
                48 => app
                    .practice
                    .as_ref()
                    .map_or(-1, |t| isize::from(t.session.has_measured_skill())),
                49 => app
                    .practice
                    .as_ref()
                    .and_then(|t| t.session.applied_timing())
                    .map_or(isize::MIN, |(_, identity)| identity as isize),
                _ => app
                    .practice
                    .as_ref()
                    .map_or(-1, |training| training.review_metric(wp)),
            }
        } else {
            -1
        });
    }
    if pianino_neon::studio_navigation::owns_workspace_input(msg) {
        let shell = app_layout(hwnd, app);
        let shell_pointer = matches!(msg, 0x200..=0x202)
            && !app
                .piano_edit
                .as_ref()
                .is_some_and(|panel| panel.captured())
            && shell
                .workspace_hit(app, lp as i16 as i32, (lp >> 16) as i16 as i32)
                .is_some_and(|action| {
                    matches!(
                        action,
                        workspace::Action::Menu
                            | workspace::Action::Navigate(_)
                            | workspace::Action::Sound
                            | workspace::Action::Controls
                            | workspace::Action::Notifications
                    )
                });
        if shell.workspace_drawer_open(app) || shell_pointer {
            // The painted shell owns its targets even when an inline editor
            // is retained underneath it. Keep UIA keyboard focus on the same
            // current scene, then let the drawer consume body input before
            // Appearance/PianoEdit can mutate or close a covered editor.
            if let Some(result) = accessibility::route(hwnd, app, msg, wp, lp) {
                return Some(result);
            }
            if workspace::route(hwnd, app, &shell, msg, wp, lp) {
                return Some(0);
            }
        }
    }
    if let Some(result) = appearance::route(hwnd, app, msg, wp, lp) {
        return Some(result);
    }
    if let Some(result) = accessibility::route(hwnd, app, msg, wp, lp) {
        return Some(result);
    }
    if let Some(result) = piano_edit::route(hwnd, app, msg, wp, lp) {
        return Some(result);
    }
    if msg == recognition::TRANSFER {
        recognition::receive(hwnd, app);
        return Some(0);
    }
    if msg == browser_window::TRANSFER {
        browser_window::receive(hwnd, app);
        return Some(0);
    }
    if let Some(result) = document::loading_route(hwnd, app, msg, wp, lp) {
        return Some(result);
    }
    if help::route(hwnd, app, msg, wp, lp) {
        return Some(0);
    }
    let layout = app_layout(hwnd, app);
    if workspace::route(hwnd, app, &layout, msg, wp, lp) {
        return Some(0);
    }
    if app.scrub_frame.is_some() && playback::scrub(hwnd, app, &layout, msg, lp) {
        return Some(0);
    }
    if let Some(result) = notice_bridge::route(hwnd, msg, wp, lp, app, &layout) {
        return Some(result);
    }
    if navigation::route(hwnd, app, &layout, msg, wp, lp) {
        return Some(0);
    }
    if msg == 0x10
        && (!modal_owner::close_guard()
            || !diagnostic_export::close_guard()
            || !data::close_guard(hwnd, app)
            || !recognition::close_guard(hwnd)
            || !model_manager::close_guard()
            || !help::close_guard(hwnd)
            || !audio_diagnostics::close_guard(hwnd)
            || !browser_window::close_guard(hwnd))
    {
        return Some(0);
    }
    if app.data.is_some() && shortcuts::modal_stop(hwnd, app, msg, wp, lp) {
        return Some(0);
    }
    if let Some(result) = data::route(hwnd, app, &layout, msg, wp, lp) {
        return Some(result);
    }
    if let Some(result) = catalog::route(hwnd, app, &layout, msg, wp, lp) {
        return Some(result);
    }
    if app.catalog.is_some()
        && matches!(
            msg,
            0x100
                ..=0x109
                    | ime::START
                    | ime::END
                    | ime::UPDATE
                    | ime::CHARACTER
                    | ime::LAYOUT_CHANGED
        )
    {
        // Unconsumed composition/system keys belong to Windows, never the
        // hidden score editor or the permanent studio shortcuts.
        return None;
    }
    if msg == 0x8158 && app.ci {
        return Some(isize::from(app.cache.submitted(&layout).is_some()));
    }
    if msg == versions::CI_CONTROL && app.ci {
        return Some(versions::ci_control(app, wp, lp));
    }
    if msg == 0x8152 && app.ci {
        match wp {
            1190..=1192 => return Some(music::resume::metric(app, wp)),
            760..=779 => return Some(legacy_timing::editor_metric(app, wp, lp)),
            740..=759 => return Some(playback::metric(app, wp, lp)),
            730..=737 => return Some(accessibility::ci_callback_metric(wp)),
            710..=725 => return Some(desktop_settings::metric(app, wp, lp)),
            970..=978 => return Some(desktop_settings::metric(app, wp, lp)),
            979 => return Some(app.state as isize),
            981 => return Some(isize::from(app.practice.is_some())),
            982 | 983 => return Some(app.sound.metric(wp, app.player.volume())),
            984..=990 | 1004..=1008 => return Some(accessibility::ci_lifetime_metric(wp)),
            980 => {
                return Some(
                    layer::viewport(hwnd)
                        .and_then(|v| usize::try_from(lp).ok().and_then(|i| v.get(i).copied()))
                        .map_or(-1, |v| v as isize),
                );
            }
            0 => return Some(app.player.read().1 as isize),
            410..=412 => return Some(app.practice.as_ref()?.clear_times[wp - 410] as isize),
            400..=405 => return Some(calibrate::exercise::metric(app, wp)),
            286 => return Some(app.music_link.map_or(0, |s| s.0 as isize)),
            315 => return Some(isize::from(app.book.is_home())),
            316 => return Some(app.duration as isize),
            317 => return Some(isize::from(app.import.is_some())),
            318..=323 => {
                let p = app.import.as_ref()?;
                return Some(match wp {
                    318 => p.busy() as isize,
                    319 => p.ready() as isize,
                    320 => p.failed as isize,
                    321 => p.done as isize,
                    322 => p.repeat as isize,
                    _ => p.tab as isize,
                });
            }
            _ => {}
        }
    }
    if let Some(value) = import::route(hwnd, app, &layout, msg, wp, lp) {
        return Some(value);
    }
    if msg == 0x8152 && app.ci && (210..=229).contains(&wp) {
        return Some(playlist::metric(app, wp));
    }
    if msg == 0x113 && wp == music::quick::TIMER {
        music::quick::tick(hwnd, app);
        return Some(0);
    }
    if msg == 0x8152 && app.ci && (790..=797).contains(&wp) {
        return Some(music::quick::metric(app, wp, lp));
    }
    if msg == 0x113 && wp == playlist::TIMER {
        playlist::tick(hwnd, app);
        return Some(0);
    }
    if msg == 0x8152
        && app.ci
        && ((190..=200).contains(&wp)
            || (230..=237).contains(&wp)
            || (240..=285).contains(&wp)
            || (287..=314).contains(&wp)
            || (600..=639).contains(&wp))
    {
        return Some(music::metric(app, wp));
    }
    if app.ci && msg == 0x8159 && wp == 1 {
        return Some(music::covers::force(hwnd, app, &layout));
    }
    if msg == 0x113 && wp == music::covers::TIMER {
        music::covers::tick(hwnd, app, &layout);
        return Some(0);
    }
    if msg == 0x113 && wp == music::rows::TIMER {
        music::rows::tick(hwnd, app, &layout);
        return Some(0);
    }
    if msg == 0x113 && wp == music::TIMER {
        music::tick(hwnd, app);
        music::covers::sync(hwnd, app, &layout);
        music::rows::sync(hwnd, app, &layout);
        return Some(0);
    }
    if app.music.is_some() {
        let consumed = music::route(hwnd, app, &layout, msg, wp, lp);
        if matches!(
            msg,
            0x05 | 0x100 | 0x102 | 0x201 | 0x20a | 0x233 | ime::CHARACTER | ime::UPDATE
        ) {
            music::covers::sync(hwnd, app, &layout);
            music::rows::sync(hwnd, app, &layout);
        }
        if consumed {
            return Some(0);
        }
        if matches!(
            msg,
            ime::START | ime::END | ime::UPDATE | ime::LAYOUT_CHANGED | 0x104
        ) {
            return None;
        }
    }
    if msg == 0x8152 && app.ci && (180..=189).contains(&wp) {
        return Some(app.history.metric(wp));
    }
    if msg == 0x113 && wp == versions::TIMER {
        versions::tick(hwnd, app);
        return Some(0);
    }
    if app.history.panel.is_some() {
        if versions::route(hwnd, app, &layout, msg, wp, lp) {
            return Some(0);
        }
        if matches!(
            msg,
            ime::START | ime::END | ime::UPDATE | ime::LAYOUT_CHANGED | 0x104
        ) {
            // Never let a modal name composition reach the underlying score.
            return None;
        }
    }
    if msg == 0x8152 && app.ci && (160..=179).contains(&wp) {
        return Some(writing::metric(app, wp));
    }
    if app.ci && msg == 0x102 && app.book.text.is_some() {
        app.text_input_start = Some(std::time::Instant::now());
        app.text_paint_ns = 0;
    }
    if app.book.text.is_some() && writing::route(hwnd, app, &layout, msg, wp, lp) {
        return Some(0);
    }
    if msg == 0x8152 && app.ci && wp >= 140 {
        return Some(manual::metric(app, wp, lp as u8));
    }
    if msg == 0x8152 && app.ci && wp >= 120 {
        return Some(shortcuts::metric(app, wp, lp as usize));
    }
    if shortcuts::panel(hwnd, app, &layout, msg, wp, lp) {
        return Some(0);
    }
    if app.book.is_home()
        && app.book.text.is_none()
        // The empty document remains Home while an assessment or another
        // workspace is open. Its hidden controls must not consume that input.
        && navigation::visible(app)
        && !workspace::learning_visible(app)
        && app.music.is_none()
        && app.history.panel.is_none()
        && app.preferences.is_none()
        && home::route(hwnd, app, &layout, msg, wp, lp)
    {
        return Some(0);
    }
    if game::acapella::tracks_route(hwnd, app, msg, wp, lp) {
        return Some(0);
    }
    if app.game.acapella.is_some() && matches!(msg, 0x100 | 0x104) {
        // P09 shares the focused-window shortcut dispatcher, with its own
        // scope. Alt/system keys remain consumed by the modal panel; no
        // client binding becomes a foreground-game transport command.
        if msg == 0x100 || (wp == 0x79 && lp & (1 << 29) == 0) {
            shortcuts::key(hwnd, app, wp, lp);
        }
        return Some(0);
    }
    if msg == 0x100 && app.sound.open && app.sound.picker.is_some() {
        if matches!(wp, 9 | 13 | 27 | 0x25..=0x28 | 0x52)
            && (!matches!(wp, 13 | 0x52) || lp & (1 << 30) == 0)
        {
            accessibility::product_focus();
            sound::keyboard(hwnd, app, wp);
        }
        return Some(0);
    }
    if music::quick::route(hwnd, app, &layout, msg, wp, lp) {
        return Some(0);
    }
    if msg == 0x100 || (msg == 0x104 && wp == 0x79 && lp & (1 << 29) == 0) {
        return shortcuts::key(hwnd, app, wp, lp);
    }
    if app.ci && msg == 0x8157 {
        let Some(drop) = document::local_drop(wp) else {
            return Some(-1);
        };
        app.hud_error = None;
        route(hwnd, 0x233, drop, 0, app);
        return Some(isize::from(app.hud_error.is_none()));
    }
    if msg == 0x233 {
        document::request(hwnd, app, Some(wp));
        return Some(0);
    }
    if app.calibration.active() && matches!(msg, 0x08 | 0x10) {
        calibrate::command(hwnd, app, 27);
    }
    if msg == 0x8153 && app.ci && wp >= 100 {
        return Some(game::metric(app, wp));
    }
    if app.game.open {
        match msg {
            0x20a if app.game.inspecting => {
                game::command(hwnd, app, if ((wp >> 16) as i16) > 0 { 0x26 } else { 0x28 });
                return Some(0);
            }
            0x08 | 0x05 if msg == 0x08 || wp == 1 => {
                game::interrupt(app);
                invalidate(hwnd)
            }
            0x200..=0x202 => {
                if msg == 0x201 {
                    let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
                    if let Some(frame) = layout.game_wave_seek(app, x, y) {
                        game::seek_vocal(hwnd, app, frame);
                    } else if let Some(k) = layout.game_hit(app, x, y) {
                        game::explicit_review_action(hwnd, app, k)
                    }
                }
                return Some(0);
            }
            _ => {}
        }
    }
    if msg == 0x8153 && app.ci && wp >= 80 {
        return Some(app.sound.metric(wp, app.player.volume()));
    }
    if app.sound.open {
        match msg {
            0x10 if sound::closing(hwnd, app) => return Some(0),
            0x08 | 0x05 if msg == 0x08 || wp == 1 => sound::pause(hwnd, app),
            0x200..=0x202 => {
                if msg == 0x201
                    && let Some(key) =
                        layout.sound_hit(app, lp as i16 as i32, (lp >> 16) as i16 as i32)
                {
                    accessibility::product_focus();
                    sound::command(hwnd, app, key);
                }
                return Some(0);
            }
            _ => {}
        }
    }
    if app.midi.step != 0 {
        match msg {
            0x10 if rehearsal::guard_close(hwnd, app) => return Some(0),
            0x08 | 0x218 if msg == 0x08 || wp == 4 => {
                rehearsal::interrupt(hwnd, app, "Окно потеряло фокус")
            }
            0x05 if wp == 1 => rehearsal::interrupt(hwnd, app, "Окно свёрнуто"),
            0x219 if wp == 7 => {
                rehearsal::interrupt(hwnd, app, "Изменилось подключение MIDI. Проверьте порт")
            }
            0x200..=0x202 => {
                if msg == 0x201
                    && let Some(key) =
                        layout.rehearsal_hit(app, (lp as i16) as i32, ((lp >> 16) as i16) as i32)
                {
                    rehearsal::command(hwnd, app, key);
                }
                return Some(0);
            }
            _ => {}
        }
    }
    if playback::scrub(hwnd, app, &layout, msg, lp) {
        return Some(0);
    }
    match msg {
        0x8153 if app.ci => return Some(app.midi.metric(wp)),
        0x8154 if app.ci => return Some(rehearsal::fixture(hwnd, app, wp, lp)),
        0x10 => {
            if versions::close(hwnd, app) {
                return Some(0);
            }
            // A hidden L05 session still owns a live Player and the queue
            // cursor. Persist it only after every close guard has accepted.
            playlist::shutdown_window(hwnd, app);
            return None;
        }
        0x20a if app.book.selecting() || app.book.rack.is_some() => {
            source::handle(hwnd, app, if ((wp >> 16) as i16) > 0 { 0x21 } else { 0x22 });
            return Some(0);
        }
        0x8152 if app.ci && wp == 57 => {
            return Some(
                app.practice
                    .as_ref()?
                    .session
                    .applied_offset_us()
                    .unwrap_or(i64::MIN) as isize,
            );
        }
        0x8152 if app.ci && (50..=56).contains(&wp) => return Some(app.calibration.metric(wp)),
        0x8152 if app.ci && wp == 59 => return Some(isize::from(app.book.streams)),
        0x8152 if app.ci && wp == 58 => {
            return Some(
                app.audition
                    .as_ref()
                    .map_or(-1, |(_, p)| p.read().0 as isize),
            );
        }
        0x8152 if app.ci && wp == 88 => {
            return Some(
                app.audition
                    .as_ref()
                    .and_then(|(_, p)| p.selection_end())
                    .map_or(-1, |f| f as isize),
            );
        }
        0x8152 if app.ci && wp == 44 => {
            return Some(
                app.audition
                    .as_ref()
                    .and_then(|(_, p)| p.selection_start())
                    .map_or(-1, |f| f as isize),
            );
        }
        0x8151 if app.ci => return Some(isize::from(app.layer.snapshot().is_some())),
        // Read-only telemetry for the owned --ci window test, never an
        // injection path, clock override or replacement for WM_KEYDOWN.
        0x8152 if app.ci && wp == 43 => {
            return Some(app.audition.as_ref().map_or(0, |(i, _)| isize::from(*i)));
        }
        0x8152 if app.ci && wp >= 30 => return Some(app.book.metric(wp)),
        0x8152 if app.ci => {
            let t = app.practice.as_ref()?;
            let score = t.session.score();
            return Some(match wp {
                1 => score.results.hits() as isize,
                2 => score.results.wrong as isize,
                3 => score.points as isize,
                4 => isize::from(t.focused),
                5 => isize::from(t.session.speed()),
                6 => isize::from(t.held.contains(lp as u8)),
                7 => score.results.miss as isize,
                8 => t.session.total() as isize,
                9 => t.session.level() as isize,
                10 => t.session.offer().map_or(-1, |v| v as isize),
                11 => t.session.ceiling() as isize,
                12 => t.desk.as_ref().map_or(0, |d| d.page as isize + 1),
                13 => t.desk.as_ref().map_or(0, |d| d.problems.len() as isize),
                14 => t.desk.as_ref().map_or(0, |d| d.range().start as isize),
                15 => t.desk.as_ref().map_or(0, |d| d.range().end as isize),
                16 => t.desk.as_ref().map_or(0, |d| d.ladder.passes as isize),
                17 => t.desk.as_ref().map_or(0, |d| d.part as isize),
                18 => t.desk.as_ref().map_or(0, |d| d.speed as isize),
                19 => t
                    .desk
                    .as_ref()
                    .map_or(0, |d| isize::from(d.target.unwrap_or(0))),
                20 => t.session.events().len() as isize,
                21 => t.desk.as_ref().map_or(0, |d| {
                    d.problems.get(lp as usize).and_then(|p| p.bar).unwrap_or(0) as isize
                }),
                22 => t
                    .desk
                    .as_ref()
                    .map_or(0, |d| isize::from(d.error.is_some())),
                23 => t.desk.as_ref().map_or(0, |d| isize::from(d.count)),
                24 => t.desk.as_ref().map_or(0, |d| {
                    isize::from(d.right.get(lp as usize).copied().unwrap_or(false))
                }),
                28 => isize::from(t.clear_token.is_some()),
                29 => isize::from(t.session.fixed_song()),
                // Report the accepted frame separately from the probe's wake-up frame.
                27 => t
                    .session
                    .events()
                    .get(lp as usize)
                    .and_then(|e| e.actual_frame)
                    .map_or(-1, |f| f as isize),
                25 => t
                    .session
                    .events()
                    .iter()
                    .filter_map(|x| x.error_ms)
                    .filter(|&m| m < -40.)
                    .count() as isize,
                26 => t
                    .session
                    .events()
                    .iter()
                    .filter_map(|x| x.error_ms)
                    .filter(|&m| m > 40.)
                    .count() as isize,
                _ => -1,
            });
        }
        0x07 => {
            app.focused = true;
            if let Some(t) = &mut app.practice {
                t.focused = true;
            }
            return None;
        }
        0x0f => {
            // SAFETY: BeginPaint initializes PAINTSTRUCT and is balanced even for an empty clip.
            unsafe {
                let mut paint: Paint = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut paint);
                if !canvas::paint_tiles(dc, &layout, app, paint.rect) {
                    canvas::paint(dc, &layout, app);
                }
                EndPaint(hwnd, &paint);
            }
            if app.ci {
                if let Some(t) = &mut app.practice {
                    t.confirm_painted();
                }
                if let Some(start) = app.text_input_start.take() {
                    app.text_paint_ns = start.elapsed().as_nanos().min(i32::MAX as u128) as isize;
                }
                app.painted_text_bytes = app.book.text.as_ref().map_or(0, |e| e.pad.text().len());
            }
            calibrate::painted(hwnd, app);
        }
        0x317 | 0x318 => canvas::paint(wp, &layout, app),
        0x14 => return Some(1),
        0x03 | 0x05 => {
            if msg == 0x03 {
                calibrate::moved(hwnd, app);
            }
            if msg == 0x05 && wp == 1 && app.manual.is_some() {
                pause_practice(hwnd, app);
            }
            if msg == 0x05 && wp == 1 && app.calibration.active() {
                calibrate::command(hwnd, app, 27);
            }
            if msg == 0x05 {
                invalidate(hwnd);
            }
            if app.placement.visible() {
                sync_layer(hwnd, app);
            }
        }
        0x08 => {
            app.focused = false;
            app.shifts = 0;
            recognition::pause_audition(hwnd);
            source::stop(app);
            if let Some(t) = &mut app.practice {
                t.focused = false;
            }
            pause_practice(hwnd, app);
            if app.placement.editing() && !app.desktop.hud_choosing {
                app.placement.cancel();
                sync_layer(hwnd, app);
                invalidate(hwnd);
            }
            return None;
        }
        0x101 | 0x105 => {
            if calibrate::exercise::edge(app, lp, false, false) {
                return Some(0);
            }
            if wp == 16 {
                app.shifts &= !shift_mask(lp);
            }
            if let Some(v) = &mut app.manual {
                let pitch = app.keyboard.held(lp, v.guide.held())?;
                if v.guide.up(pitch) {
                    app.player.note(pitch, false);
                    refresh_view(hwnd, app, true);
                    return Some(0);
                }
            }
            if let Some(t) = &mut app.practice {
                let note = app.keyboard.held(lp, &t.held)?;
                // Even after Shift, Alt, HUD editing or a phase change the
                // key-up belongs to the original physical note.
                if t.held.edge(note, false, false) {
                    app.player.note(note, false);
                    refresh_view(hwnd, app, true);
                    return Some(0);
                }
            }
            return None;
        }
        0x219 if wp == 7 => {
            calibrate::changed(hwnd, app);
            return None;
        }
        0x7e => {
            calibrate::changed(hwnd, app);
            app.cache = canvas::Cache::default();
            sync_layer(hwnd, app);
            invalidate(hwnd);
        }
        0x2e0 if lp != 0 => {
            app.cache = canvas::Cache::default();
            // SAFETY: WM_DPICHANGED supplies a suggested window rectangle.
            unsafe {
                let r = *(lp as *const Rect);
                SetWindowPos(hwnd, 0, r.l, r.t, r.r - r.l, r.b - r.t, 0x14);
            }
            calibrate::moved(hwnd, app);
            sync_layer(hwnd, app);
            invalidate(hwnd);
        }
        0x24 if lp != 0 => {
            // SAFETY: WM_GETMINMAXINFO points to five consecutive POINTs.
            unsafe {
                let info = &mut *(lp as *mut [i32; 10]);
                info[6] = 880;
                info[7] = 554;
                if app.ci {
                    // A headless runner may have a 1024-wide desktop. Allow its
                    // own test window to extend beyond that virtual screen.
                    info[8] = info[8].max(2048);
                    info[9] = info[9].max(1400);
                }
            }
        }
        0x113 if wp == 1 => refresh(hwnd, app),
        0x113 if wp == 2 => calibrate::timer(hwnd, app),
        0x113 if wp == 3 => rehearsal::tick(hwnd, app),
        0x113 if wp == 4 => sound::tick(hwnd, app),
        0x113 if wp == 5 => game::tick(hwnd, app),
        0x200..=0x202 => {
            let x = (lp as i16) as i32;
            let y = ((lp >> 16) as i16) as i32;
            if app.calibration.active() {
                if msg == 0x201
                    && let Some(key) = layout.calibration_hit(app, x, y)
                {
                    accessibility::product_focus();
                    app.focus = None;
                    calibrate::command(hwnd, app, key);
                }
                return Some(0);
            }
            if msg == 0x201
                && !app.book.open
                && app.manual.is_none()
                && app.pressed.is_none()
                && app.practice.as_ref().is_none_or(|t| t.panel().is_none())
                && let Some(k) = layout.tools_hit(app, x, y).or_else(|| {
                    if app.placement.editing() {
                        layout.hud_hit(x, y, true)
                    } else {
                        None
                    }
                })
            {
                shortcuts::tool(hwnd, app, k);
                return Some(0);
            }
            if app.placement.editing() && y < layout.hud_toolbar_bottom(true) {
                return Some(0);
            }
            if source::available(app) && app.pressed.is_none() {
                if msg == 0x201
                    && !app.book.open
                    && app.practice.is_none()
                    && layout.versions_hit(x, y)
                {
                    versions::open(hwnd, app);
                    return Some(0);
                }
                if msg == 0x201
                    && !app.book.open
                    && app.practice.is_none()
                    && layout.music_entry_hit(x, y)
                {
                    music::open(hwnd, app);
                    return Some(0);
                }
                if msg == 0x201 && layout.performance_hit(app, x, y) {
                    game::open_setup(hwnd, app);
                    return Some(0);
                }
                if msg == 0x201 && layout.assist_hit(app, x, y) {
                    game::toggle_assist(hwnd, app);
                    return Some(0);
                }
                if msg == 0x201 && !app.book.open && layout.compose_hit(app, x, y) {
                    document::create(hwnd, app);
                    return Some(0);
                }
                if msg == 0x201 && !app.book.open && layout.game_open(app, x, y) {
                    game::open(hwnd, app);
                    return Some(0);
                }
                if msg == 0x201 && !app.book.open && layout.sound_open(x, y) {
                    sound::open(hwnd, app);
                    return Some(0);
                }
                if msg == 0x201 && !app.book.open && layout.rehearsal_open(x, y) {
                    rehearsal::open(hwnd, app);
                    return Some(0);
                }
                if msg == 0x201 && !app.book.open && layout.calibration_open(x, y) {
                    calibrate::command(hwnd, app, 0x75);
                    return Some(0);
                }
                if msg == 0x200 && app.book.open {
                    let hit = layout.note_hit(app, x, y).map(|k| k + 4);
                    if hit != app.hover {
                        app.hover = hit;
                        invalidate(hwnd);
                    }
                    return Some(0);
                }
                if msg == 0x201
                    && let Some(k) = layout.note_hit(app, x, y)
                {
                    source::handle(hwnd, app, k);
                    return Some(0);
                }
                if app.book.open {
                    return Some(0);
                }
            }
            if app.manual.is_none() && layout.mapping_hit(x, y) && msg == 0x201 {
                switch_keyboard(hwnd, app);
                return Some(0);
            }
            let panel = app.practice.as_ref().is_some_and(|t| t.panel().is_some());
            let hit = if app.manual.is_some() {
                layout.manual_hit(x, y).or_else(|| layout.hit(x, y))
            } else {
                layout
                    .lesson_hit(app, x, y)
                    .map(|n| n + 4)
                    .or_else(|| if panel { None } else { layout.hit(x, y) })
            };
            let previous = app.hover;
            app.hover = hit;
            if msg == 0x201 {
                app.focus = None;
                app.pressed = hit;
                if hit.is_some() {
                    unsafe {
                        SetCapture(hwnd);
                    }
                }
            }
            if app.pressed == Some(3) {
                app.player.set_volume(layout.volume_at(x));
                invalidate(hwnd);
            }
            if msg == 0x202 {
                let press = app.pressed.take();
                if press.is_some() {
                    unsafe {
                        ReleaseCapture();
                    }
                }
                if let Some(k) = press.filter(|v| Some(*v) == hit) {
                    if app.manual.is_some() {
                        manual::button(hwnd, app, k)
                    } else if k >= 4 {
                        lesson::click(hwnd, app, k - 4)
                    } else {
                        action(hwnd, app, k)
                    }
                }
            }
            if previous != hit || msg != 0x200 {
                invalidate(hwnd);
            }
        }
        0x215 => app.pressed = None,
        0x218 if wp == 4 => {
            if app.calibration.active() {
                calibrate::command(hwnd, app, 27);
            }
            action(hwnd, app, 2)
        }
        _ => return None,
    }
    Some(0)
}

// The CI runner's memory DC is not a reliable cross-process print target.
// Allocate a separate DIB in the owning thread and dispatch the real
// WM_PRINTCLIENT there. Export its destination, not the renderer's cache.
fn ci_direct_client(hwnd: Handle) -> Option<()> {
    let enabled = APP.with(|slot| {
        slot.try_borrow()
            .ok()
            .is_some_and(|a| a.as_ref().is_some_and(|app| app.ci))
    });
    if !enabled {
        return None;
    }
    let mut rect = Rect::default();
    // SAFETY: the HWND belongs to this thread and rect is writable.
    if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
        return None;
    }
    let size = [rect.r - rect.l, rect.b - rect.t];
    let mut target = layer::Dib::new(size).ok()?;
    target.pixels_mut().fill(0x00ff00);
    // SAFETY: the target DC remains live on this thread through synchronous
    // dispatch. No APP borrow is held while the real handler runs.
    unsafe {
        SendMessageW(hwnd, 0x0318, target.context(), 4);
    }
    let mut after = Rect::default();
    // SAFETY: as above. Reject a size transition during capture.
    if unsafe { GetClientRect(hwnd, &mut after) } == 0
        || [after.r - after.l, after.b - after.t] != size
        || target.pixels_mut().last().copied()? & 0x00ff_ffff == 0x00ff00
    {
        return None;
    }
    // Pair the destination with the exact source of this WM_PRINTCLIENT
    // while still inside the owner-thread request. A second cross-process
    // query can run after an animation timer has repainted the cache.
    target.write_frame("PIANINO_DIRECT_CLIENT_FRAME")?;
    APP.with(|slot| {
        let borrowed = slot.try_borrow().ok()?;
        let app = borrowed.as_ref()?;
        app.cache.submitted(&app_layout(hwnd, app))
    })
}

extern "system" fn window_proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    if msg == modal_owner::WAKE {
        return 0;
    }
    // UIA queries read the published immutable scene, never an APP borrow.
    if let Some(result) = accessibility::get_object(hwnd, msg, wp, lp) {
        return result;
    }
    if msg == 0x815a && wp == 0 && lp == 0 {
        return isize::from(ci_direct_client(hwnd).is_some());
    }
    if matches!(msg, update_owner::METRIC | update_owner::CHANNEL_METRIC) {
        let ci = APP.with(|slot| {
            slot.try_borrow()
                .ok()
                .is_some_and(|slot| slot.as_ref().is_some_and(|app| app.ci))
        });
        return if !ci {
            -1
        } else if msg == update_owner::CHANNEL_METRIC {
            update_owner::channel_metric(wp)
        } else {
            update_owner::metric(wp)
        };
    }
    if msg == updates::OWNER_COMMAND || (msg == 0x113 && wp == update_owner::TIMER) {
        if msg == updates::OWNER_COMMAND && (wp != 0 || lp != 0) {
            return 0;
        }
        let activity = APP.with(|slot| {
            slot.try_borrow()
                .ok()
                .and_then(|slot| slot.as_ref().map(|app| updates_activity(hwnd, app)))
                .unwrap_or(crate::updates::Activity::Busy)
        });
        // Poll/dispatch outside APP's mutable route borrow. Page destruction
        // and native focus changes can synchronously re-enter this procedure.
        if msg == updates::OWNER_COMMAND {
            update_owner::request(hwnd, activity);
        } else {
            update_owner::poll(hwnd, activity);
        }
        sync_updates(hwnd);
        return 0;
    }
    // CI delivers a scalar UTF-16 unit through the actual WM_IME_CHAR
    // application route. Do not recursively SendMessageW: Windows may
    // synchronously re-enter the IME conversion path during a remote query.
    // Production WM_IME_CHAR delivery and DefWindowProc stay unchanged.
    let ci_character = msg == 0x815b;
    if ci_character && (lp != 1 || wp > u16::MAX as usize) {
        return 0;
    }
    let msg = if ci_character { ime::CHARACTER } else { msg };
    // The compact layout changes every column. Windows must not preserve
    // pixels from the previous client when shrinking across a display edge.
    if msg == 0x46 && lp != 0 {
        // SAFETY: WM_WINDOWPOSCHANGING provides a writable WINDOWPOS only
        // for this call. End its borrow before entering DefWindowProcW.
        unsafe {
            let pos = &mut *(lp as *mut WindowPos);
            if pos.flags & 0x0001 == 0 {
                pos.flags |= 0x0100; // SWP_NOCOPYBITS unless SWP_NOSIZE
            }
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
    }
    if msg == 2 {
        modal_owner::owner_destroyed(hwnd);
        update_owner::destroyed();
        accessibility::closing(hwnd);
        // SAFETY: only the top-level window owns this message loop.
        unsafe {
            PostQuitMessage(0);
        }
        return 0;
    }
    let mut deferred = None;
    let mut catalog_link = None;
    let mut accessible_frame = None;
    let mut close_routed = false;
    let reply = APP.with(|slot| {
        let mut guard = slot.try_borrow_mut().ok()?;
        let app = guard.as_mut()?;
        if ci_character && !app.ci {
            return Some(0);
        }
        let was_modal = app.history.panel.is_some()
            || app.music.is_some()
            || app.catalog.is_some()
            || app.data.is_some();
        if msg == 0x10 {
            close_routed = true;
        }
        let reply = route(hwnd, msg, wp, lp, app);
        // Reap before dispatch, but admit a prepared audition only after
        // this message has applied Stop, focus loss, editing or close intent.
        source::watch(hwnd, app);
        sound::watch(hwnd, app);
        playlist::after_message(hwnd, app);
        shortcuts::navigation::poll(hwnd, app);
        if !was_modal
            && matches!(
                msg,
                0x100 | 0x102 | 0x104 | 0x10f | 0x286 | 0x201 | 0x202 | 0x20a
            )
        {
            versions::edited(hwnd, app);
        }
        observe_diagnostics(hwnd, app);
        if !matches!(
            msg,
            0x0f | 0x14 | 0x317 | 0x318 | 0x200 | 0x8152 | 0x8153 | 0x8158
        ) {
            notice_bridge::observe(hwnd, app);
        }
        deferred = app.notifications.take_deferred();
        catalog_link = app.catalog.as_mut().and_then(catalog::Panel::take_link);
        accessible_frame = Some(accessibility::capture_dispatch(hwnd, app, msg, wp));
        if ci_character {
            Some(isize::from(reply.is_some()))
        } else {
            reply
        }
    });
    if msg == 0x10 {
        update_owner::close_result(hwnd, close_routed && reply.is_none());
        if !close_routed {
            // Ordinary and updater-requested closes must both pass all
            // close guards, including a reentrant native dialog callback.
            return 0;
        }
    }
    sync_updates(hwnd);
    if let Some(frame) = accessible_frame {
        accessibility::publish(hwnd, frame);
    }
    if let Some(deferred) = deferred {
        deferred.flush();
    }
    if let Some(link) = catalog_link {
        catalog::flush_link(hwnd, link);
    }
    if ci_character {
        // Never pass a synthetic test request to the operating system's
        // IME handler. A failed borrow or unconsumed character is rejected.
        return reply.unwrap_or(0);
    }
    // The timer has polled and joined completed P09 work. Resume an
    // ordinary user's close exactly once, outside every App/COM borrow.
    // Run the entire WM_CLOSE route again (including dirty-save and
    // modal guards); never bypass it or reuse an updater permit.
    if msg == 0x113 && wp == game::TIMER && !update_owner::closing() {
        let ready = APP.with(|slot| {
            slot.try_borrow_mut().ok().is_some_and(|mut owner| {
                owner
                    .as_mut()
                    .and_then(|app| app.game.acapella.as_mut())
                    .is_some_and(game::acapella::Panel::take_window_close)
            })
        });
        if ready {
            return window_proc(hwnd, 0x10, 0, 0);
        }
    }
    // A transfer retains its worker until the final index/report is known.
    // Replay an ordinary close only after join, outside all App/UIA borrows,
    // so unsaved-project and updater guards still make the final decision.
    if msg == 0x113 && wp == music::TIMER && !update_owner::closing() {
        let ready = APP.with(|slot| {
            slot.try_borrow_mut().ok().is_some_and(|mut owner| {
                owner
                    .as_mut()
                    .and_then(|app| app.music.as_mut())
                    .and_then(|panel| panel.transfer.as_mut())
                    .is_some_and(music::Transfer::take_window_close)
            })
        });
        if ready {
            return window_proc(hwnd, 0x10, 0, 0);
        }
    }
    if msg == 0x113 && wp == versions::TIMER && !update_owner::closing() {
        let ready = APP.with(|slot| {
            slot.try_borrow_mut().ok().is_some_and(|mut owner| {
                owner
                    .as_mut()
                    .is_some_and(|app| app.history.take_window_close())
            })
        });
        if ready {
            return window_proc(hwnd, 0x10, 0, 0);
        }
    }
    // MIDI cancellation revokes admission immediately but retains the port
    // owner until its worker actually exits. A completed ordinary close
    // resumes through every normal guard, outside the App and UIA borrows.
    // Check all dispatched messages so a failed MIDI timer cannot consume
    // the next explicit user close or leave its completed intent stranded.
    if !update_owner::closing() {
        let ready = APP.with(|slot| {
            slot.try_borrow_mut()
                .ok()
                .is_some_and(|mut owner| owner.as_mut().is_some_and(catalog::window_close_ready))
        });
        if ready {
            return window_proc(hwnd, 0x10, 0, 0);
        }
        let ready = APP.with(|slot| {
            slot.try_borrow_mut()
                .ok()
                .is_some_and(|mut owner| owner.as_mut().is_some_and(calibrate::window_close_ready))
        });
        if ready {
            return window_proc(hwnd, 0x10, 0, 0);
        }
        let ready = APP.with(|slot| {
            slot.try_borrow_mut()
                .ok()
                .is_some_and(|mut owner| owner.as_mut().is_some_and(rehearsal::window_close_ready))
        });
        if ready {
            return window_proc(hwnd, 0x10, 0, 0);
        }
    }
    reply.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wp, lp) })
}

pub fn launch() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--recognition-queue") {
        return recognition::launch(&args[1..]);
    }
    // A failed STA initialization disables only the optional browser. The
    // ordinary music, library and local-player startup remains independent.
    let _browser_apartment = browser::Apartment::enter().ok();
    let _lease = import::copy_lease()?;
    let (app, startup) = match open() {
        Ok(app) => app,
        Err(error) => {
            let ci = std::env::args_os().any(|arg| arg == "--ci");
            if let Some(logger) = diagnostic_logger(ci) {
                let _ = logger.finish(
                    crate::diagnostics::Kind::StartupFailed,
                    crate::diagnostics::Snapshot::default(),
                );
            }
            return Err(error);
        }
    };
    let title = window_title(&app);
    APP.with(|slot| slot.replace(Some(app)));
    // Every return after APP installation takes the same shutdown path,
    // including GetMessage failure and an unexpected WM_DESTROY. Joining
    // maintenance happens after the message callback/pump has unwound.
    struct AppOwner {
        cleaned: bool,
    }
    impl AppOwner {
        fn cleanup(&mut self) {
            if self.cleaned {
                return;
            }
            self.cleaned = true;
            accessibility::shutdown();
            preparation_settings::close_all();
            game::assist::close_all();
            assist_settings::close_all();
            midi_import_settings::close_all();
            keyboard_timing_settings::close_all();
            playback_settings::close_all();
            updates::close_all();
            legacy_timing::close_all();
            catalog::transfer::close_all();
            diagnostic_export::close_all();
            help::close_all();
            audio_diagnostics::close_all();
            model_manager::shutdown();
            recognition::shutdown();
            browser_window::close_all();
            let owned = APP.with(|slot| slot.replace(None));
            if let Some(mut app) = owned {
                data::drain_on_shutdown(&mut app);
                music::legacy::drain_on_shutdown(&mut app);
                music::drain_on_shutdown(&mut app);
                if let Some(t) = &mut app.practice {
                    t.close_history();
                }
                // Normally finish_diagnostics already consumed the logger.
                // If an unexpected owner exit bypassed it, retain every late
                // fault and join the journal before App is dropped. There is
                // no live window requirement for this fallback snapshot.
                finish_app_diagnostics(0, &mut app, crate::diagnostics::Kind::LoopFailed);
                // Complete critical persistence drains before dropping App.
                // Device-worker teardown remains bounded by its own Drop;
                // Setup separately waits for actual Studio/Job termination.
                drop(app);
            }
        }
    }
    impl Drop for AppOwner {
        fn drop(&mut self) {
            self.cleanup();
            // Startup failures, GetMessage failure and ordinary Drop never
            // send Commit. Explicit normal shutdown below is the only path.
            update_owner::abort();
        }
    }
    let mut owner = AppOwner { cleaned: false };
    let class_name = wide("Pianino.Neon.Preview.M1");
    // SAFETY: class, title and MSG live through the entire owner-thread pump.
    unsafe {
        SetProcessDpiAwarenessContext(-4);
        let module = GetModuleHandleW(null());
        let class = Class {
            size: size_of::<Class>() as u32,
            style: 3 | 8, // CS_DBLCLKS delivers WM_LBUTTONDBLCLK for rows.
            proc: window_proc,
            cls: 0,
            extra: 0,
            module,
            icon: 0,
            cursor: LoadCursorW(0, 32512),
            background: 0,
            menu: null(),
            name: class_name.as_ptr(),
            small: 0,
        };
        if RegisterClassExW(&class) == 0 {
            finish_diagnostics(0, crate::diagnostics::Kind::StartupFailed);
            return Err("Не удалось зарегистрировать окно".into());
        }
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            0x00cf0000,
            i32::MIN,
            0,
            1160,
            730,
            0,
            0,
            module,
            0,
        );
        if hwnd == 0 {
            finish_diagnostics(0, crate::diagnostics::Kind::StartupFailed);
            return Err("Не удалось создать окно".into());
        }
        document::enable(hwnd);
        update_owner::initialize(hwnd);
        let accessible_frame = APP.with(|slot| {
            slot.borrow()
                .as_ref()
                .map(|app| accessibility::initial_frame(hwnd, app))
        });
        if let Some(frame) = accessible_frame {
            accessibility::attach(hwnd, frame);
        }
        ShowWindow(hwnd, 5);
        APP.with(|slot| {
            if let Some(app) = slot.borrow_mut().as_mut() {
                calibrate::reload(hwnd, app);
                if let Some(request) = startup {
                    document::start_loading(hwnd, app, request);
                }
                observe_diagnostics(hwnd, app);
            }
        });
        let mut m = Msg::default();
        loop {
            // UIA events/disconnection may call COM. Emit only after all
            // message callbacks and mutable APP borrows have unwound.
            game::assist::drain();
            modal_owner::drain();
            updates::drain();
            assist_settings::drain();
            shortcuts::drain(hwnd);
            diagnostic_export::drain();
            audio_diagnostics::drain();
            recognition::drain();
            model_manager::drain();
            midi_import_settings::drain();
            keyboard_timing_settings::drain();
            preparation_settings::drain();
            accessibility::flush();
            match GetMessageW(&mut m, 0, 0, 0) {
                0 => break,
                -1 => {
                    finish_diagnostics(hwnd, crate::diagnostics::Kind::LoopFailed);
                    return Err("Ошибка обработки сообщений".into());
                }
                _ if m.hwnd == 0 && m.msg == HISTORY_READY => {
                    // Drain only the in-process result channel. Never
                    // treat the thread message itself as consent to clear.
                    APP.with(|slot| {
                        if let Some(app) = slot.borrow_mut().as_mut() {
                            poll_history(hwnd, app);
                        }
                    });
                }
                _ => {
                    if !game::assist::dialog_message(&mut m)
                        && !assist_settings::dialog_message(&mut m)
                        && !catalog::transfer::dialog_message(&mut m)
                        && !legacy_timing::dialog_message(&mut m)
                        && !updates::dialog_message(&mut m)
                        && !playback_settings::dialog_message(&mut m)
                        && !keyboard_timing_settings::dialog_message(&mut m)
                        && !midi_import_settings::dialog_message(&mut m)
                        && !preparation_settings::dialog_message(&mut m)
                        && !model_manager::dialog_message(&mut m)
                        && !diagnostic_export::dialog_message(&mut m)
                        && !help::dialog_message(&mut m)
                        && !audio_diagnostics::translate(&mut m)
                        && !recognition::translate(&mut m)
                        && !browser_window::translate(&mut m)
                    {
                        TranslateMessage(&m);
                        DispatchMessageW(&m);
                    }
                }
            }
            sync_updates(hwnd);
        }
        finish_diagnostics(0, crate::diagnostics::Kind::Closed);
    }
    owner.cleanup();
    update_owner::finish_after_shutdown()?;
    Ok(())
}
