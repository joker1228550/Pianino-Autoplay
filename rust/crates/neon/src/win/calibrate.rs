//! The UI records a response to a submitted frame or a started render stream.
//! Neither timestamp is a physical photon or loudspeaker measurement.
pub(crate) mod exercise;
use super::*;
use crate::calibration::{Config, MIN_TRIALS, Method, Profile, audio::click, has_profiles};
use pianino_output::Sink;
use pianino_preview::RATE;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

const PERIOD: Duration = Duration::from_millis(600);
const WINDOW: Duration = Duration::from_millis(290);
const TIMER: usize = 2;
type OutputKey = (String, u32);

#[repr(C)]
struct Monitor {
    bytes: u32,
    screen: Rect,
    work: Rect,
    flags: u32,
    device: [u8; 32],
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Input {
    handle: Handle,
    kind: u32,
}
#[link(name = "user32")]
unsafe extern "system" {
    fn MonitorFromWindow(hwnd: Handle, flags: u32) -> Handle;
    fn GetMonitorInfoA(monitor: Handle, info: *mut Monitor) -> i32;
    fn GetRawInputDeviceList(list: *mut Input, count: *mut u32, size: u32) -> u32;
    fn GetRawInputDeviceInfoW(device: Handle, cmd: u32, data: *mut u16, len: *mut u32) -> u32;
}
fn display(hwnd: Handle) -> String {
    let mut m = Monitor {
        bytes: size_of::<Monitor>() as u32,
        screen: Rect::default(),
        work: Rect::default(),
        flags: 0,
        device: [0; 32],
    };
    // SAFETY: MONITORINFOEXA is caller-owned with the correct size.
    unsafe {
        if GetMonitorInfoA(MonitorFromWindow(hwnd, 2), &mut m) == 0 {
            return String::new();
        }
        let n = m
            .device
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(m.device.len());
        format!(
            "{}-{}x{}-{}",
            String::from_utf8_lossy(&m.device[..n]),
            m.screen.r - m.screen.l,
            m.screen.b - m.screen.t,
            GetDpiForWindow(hwnd)
        )
    }
}

// WM_KEYDOWN identifies the keyboard group, not a particular physical keyboard.
// Bind to the attached keyboard set. Never record input from other applications.
fn keyboards() -> String {
    let mut devices = [Input::default(); 128];
    let mut n = devices.len() as u32;
    // SAFETY: both lists have caller-owned fixed capacities in items / UTF-16 units.
    unsafe {
        let count =
            GetRawInputDeviceList(devices.as_mut_ptr(), &mut n, size_of::<Input>() as u32) as usize;
        let Some(devices) = devices.get(..count) else {
            return String::new();
        };
        let mut ids = Vec::new();
        for d in devices.iter().filter(|d| d.kind == 1) {
            let mut name = [0u16; 1024];
            let mut len = name.len() as u32;
            let returned =
                GetRawInputDeviceInfoW(d.handle, 0x20000007, name.as_mut_ptr(), &mut len) as usize;
            let Some(name) = name.get(..returned) else {
                return String::new();
            };
            if name.is_empty() {
                return String::new();
            }
            // Omit raw keyboard paths and serials from profiles and logs.
            let hash = name.iter().fold(0xcbf29ce484222325u64, |h, &unit| {
                (h ^ u64::from(unit)).wrapping_mul(0x100000001b3)
            });
            ids.push(format!("{hash:016x}"));
        }
        ids.sort();
        ids.join("-")
    }
}
fn environment(hwnd: Handle, app: &App, output: OutputKey) -> Config {
    Config {
        input: "WM_KEYDOWN-group".into(),
        device: if app.ci {
            "message-fixture".into()
        } else {
            keyboards()
        },
        layout: format!("{:?}-physical-v1", app.keyboard),
        display: display(hwnd),
        output: output.0,
        buffer: output.1,
        rate: RATE,
    }
}

enum Reply {
    Output(OutputKey),
    Sound(Instant),
    Error(String),
}
struct Worker {
    route: crate::runtime::Route,
    request: Sender<()>,
    result: Receiver<Reply>,
    cancelled: Arc<AtomicBool>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}
impl Worker {
    fn new(pulses: bool, volume: u8) -> Result<Self, String> {
        Self::with_output(pulses, volume, |route| {
            let stream = crate::runtime::output_route::open_stereo(&route)?;
            let key = stream.profile_key();
            Ok((stream, key))
        })
    }

    fn with_output<S: Sink + 'static>(
        pulses: bool,
        volume: u8,
        open: impl FnOnce(crate::runtime::Route) -> Result<(S, OutputKey), String> + Send + 'static,
    ) -> Result<Self, String> {
        // Capture endpoint and profile together. Worker-local session state
        // would incorrectly select the worker's unrelated default route.
        let route = crate::runtime::selected_route();
        let captured = route.clone();
        let (tx, result) = mpsc::channel();
        let (request, rx) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let guard = cancelled.clone();
        std::thread::Builder::new()
            .name("Neon calibration".into())
            .spawn(move || {
                let run = || -> Result<(), String> {
                    let (mut stream, key) = open(captured)?;
                    if tx.send(Reply::Output(key)).is_err() || !pulses {
                        return Ok(());
                    }
                    while rx.recv().is_ok() {
                        if tx
                            .send(Reply::Sound(click(&mut stream, volume, &guard)?))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(())
                };
                if let Err(err) = run() {
                    let _ = tx.send(Reply::Error(err));
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            route,
            request,
            result,
            cancelled,
        })
    }

    fn is_current(&self) -> bool {
        self.route == crate::runtime::selected_route()
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Step {
    #[default]
    Closed,
    Screen,
    Sound,
    Review,
    Error,
    Skill,
}
#[derive(Default)]
pub struct Panel {
    pub step: Step,
    pub exercise: exercise::Page,
    /// An explicitly accepted skill is independent of any current song or
    /// scoring take. A first assessment must not require a prepared Assist.
    pub selected_skill: Option<pianino_assist::fixed::Skill>,
    assessment_devices: Option<String>,
    pub saved: Option<Profile>,
    pub draft: Option<Profile>,
    pub message: String,
    pub flash: bool,
    pub samples: Vec<i64>,
    screen: Vec<i64>,
    worker: Option<Worker>,
    config: Option<Config>,
    checking: bool,
    pending: bool,
    tick: Option<Instant>,
    next: Option<Instant>,
    early: Option<Instant>,
    tapped: bool,
    tries: u8,
    stale: bool,
    verify_run: bool,
    frozen: Option<Config>,
}
impl Panel {
    pub fn active(&self) -> bool {
        self.step != Step::Closed
    }
    pub fn status(&self) -> String {
        if self.active() {
            "Калибровка".into()
        } else if let Some(p) = &self.saved {
            format!("{:+.1} мс", p.offset_us() as f64 / 1000.).replace('.', ",")
        } else if self.stale {
            "Нужен тест".into()
        } else {
            "Калибровка".into()
        }
    }
    pub fn checking(&self) -> bool {
        self.checking
    }
    pub fn metric(&self, key: usize) -> isize {
        match key {
            50 => self.step as isize,
            51 => self.samples.len() as isize,
            52 => isize::from(self.tick.is_some_and(|t| t.elapsed() <= WINDOW) && !self.tapped),
            53 => isize::from(
                self.draft
                    .as_ref()
                    .is_some_and(|p| p.method == Method::Sound),
            ),
            54 => isize::from(self.saved.is_some()),
            55 => self.saved.as_ref().map_or(0, |p| p.offset_us() as isize),
            56 => self.draft.as_ref().map_or(0, |p| p.offset_us() as isize),
            _ => -1,
        }
    }
    fn accept(&mut self, when: Instant) -> Result<(), String> {
        let Some(tick) = self.tick else { return Ok(()) };
        let diff = if when >= tick {
            when.duration_since(tick).as_micros() as i64
        } else {
            -(tick.duration_since(when).as_micros() as i64)
        };
        if self.tapped || diff.unsigned_abs() > WINDOW.as_micros() as u64 {
            return Ok(());
        }
        self.tapped = true;
        self.samples.push(diff);
        if self.samples.len() == MIN_TRIALS {
            self.flash = false;
            self.tick = None;
            self.tries = 0;
            if self.step == Step::Screen {
                self.screen = std::mem::take(&mut self.samples);
                self.step = Step::Sound;
                self.next = Some(Instant::now() + PERIOD * 2);
            } else {
                self.next = None;
                self.draft = Some(Profile::draft(
                    self.config.clone().ok_or("Устройство недоступно")?,
                    &self.screen,
                    &self.samples,
                    Method::Screen,
                )?);
                self.worker = None;
                self.step = Step::Review;
            }
        }
        Ok(())
    }
    fn delivered(&mut self, when: Instant) -> Result<(), String> {
        self.tick = Some(when);
        self.pending = false;
        self.tapped = false;
        if let Some(tap) = self.early.take() {
            self.accept(tap)?;
        }
        Ok(())
    }
    fn fail(&mut self, msg: String) {
        self.exercise = exercise::Page::Ready;
        self.step = Step::Error;
        self.message = msg;
        self.next = None;
        self.tick = None;
        self.pending = false;
        self.worker = None;
        self.checking = false;
    }
}

fn schedule(hwnd: Handle, p: &mut Panel) {
    // SAFETY: dedicated timer on this window's UI thread. No timer on the
    // review page, after cancel, or on the idle studio after initialization.
    unsafe {
        if p.next.is_some()
            || p.worker.is_some()
            || matches!(p.exercise, exercise::Page::Playing(..))
        {
            if SetTimer(hwnd, TIMER, 15, 0) == 0 {
                p.fail("Не удалось запустить таймер".to_owned());
            }
        } else {
            KillTimer(hwnd, TIMER);
        }
    }
}
fn restore(hwnd: Handle, app: &mut App, key: OutputKey) {
    let config = environment(hwnd, app, key);
    let p = &mut app.calibration;
    p.saved = Profile::load(&config).ok().flatten();
    p.config = Some(config);
    p.stale = p.saved.is_none() && has_profiles();
}
pub(super) fn reload(hwnd: Handle, app: &mut App) {
    let ci = app.ci;
    let p = &mut app.calibration;
    if p.active() {
        return;
    }
    p.worker = None;
    p.saved = None;
    p.config = None;
    p.stale = has_profiles();
    if ci {
        restore(hwnd, app, ("timed-fixture".into(), 2048));
    } else if p.stale {
        p.worker = Worker::new(false, 0).ok();
    }
    schedule(hwnd, &mut app.calibration);
    invalidate(hwnd);
}
pub(super) fn snapshot(app: &mut App) {
    let p = &mut app.calibration;
    p.verify_run = !app.ci;
    p.frozen = p.saved.as_ref().map(|s| s.config.clone());
    if let Some(t) = app.practice.as_mut() {
        let (offset, id) = p
            .saved
            .as_ref()
            .map_or((0, 0), |saved| (saved.offset_us(), saved.identity()));
        t.calibrate(offset, id);
    }
}
pub(super) fn validate(app: &mut App, phase: Phase) {
    if phase != Phase::Playing || !app.calibration.verify_run {
        return;
    }
    let Some(actual) = app.player.output_key() else {
        return;
    };
    let p = &mut app.calibration;
    p.verify_run = false;
    if p.frozen.take().is_some_and(|config| {
        config.output != actual.0
            || config.buffer != actual.1
            || p.config.as_ref() != Some(&config)
            || config.device != keyboards()
    }) {
        if let Some(t) = &mut app.practice {
            t.calibrate(0, 0);
        }
        if p.saved
            .as_ref()
            .is_some_and(|s| s.config.output != actual.0 || s.config.buffer != actual.1)
        {
            p.saved = None;
            p.stale = true;
        }
    }
}

fn begin(hwnd: Handle, app: &mut App) {
    if !source::available(app) || app.book.open || app.pressed.is_some() {
        return;
    }
    let prev = std::mem::take(&mut app.calibration);
    let mut p = Panel {
        selected_skill: prev.selected_skill,
        saved: prev.saved,
        config: prev.config,
        stale: prev.stale,
        step: Step::Screen,
        ..Default::default()
    };
    let volume = app.player.volume();
    if app.ci {
        p.next = Some(Instant::now() + PERIOD);
    } else if volume == 0 {
        p.fail("Добавьте громкость в студии, чтобы услышать сигнал.".into());
    } else {
        match Worker::new(true, volume) {
            Ok(worker) => p.worker = Some(worker),
            Err(err) => p.fail(err),
        }
    }
    app.calibration = p;
    app.hover = None;
    schedule(hwnd, &mut app.calibration);
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

fn close(hwnd: Handle, app: &mut App) {
    let p = std::mem::take(&mut app.calibration);
    app.calibration = Panel {
        selected_skill: p.selected_skill,
        saved: p.saved,
        config: p.config,
        stale: p.stale,
        ..Default::default()
    };
    schedule(hwnd, &mut app.calibration);
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

fn save(hwnd: Handle, app: &mut App, key: OutputKey) -> Result<(), String> {
    let current = environment(hwnd, app, key);
    let p = &mut app.calibration;
    let draft = p.draft.as_ref().ok_or("Нет результатов теста")?;
    if current != draft.config {
        return Err("Изменилось устройство. Пройдите тест ещё раз.".to_owned());
    }
    draft.save()?;
    p.saved = p.draft.take();
    p.stale = false;
    close(hwnd, app);
    Ok(())
}

pub(super) fn command(hwnd: Handle, app: &mut App, key: usize) {
    if !app.calibration.active() {
        begin(hwnd, app);
        return;
    }
    if key == 27 || key == sc::STOP {
        close(hwnd, app);
        return;
    }
    if app.calibration.step == Step::Skill {
        exercise::command(hwnd, app, key);
        return;
    }
    if key == 9 && matches!(app.calibration.step, Step::Screen | Step::Error) {
        exercise::open(hwnd, app);
        return;
    }
    let now = Instant::now();
    let p = &mut app.calibration;
    if p.checking {
        return;
    }
    match p.step {
        Step::Screen | Step::Sound if key == 32 => {
            if p.pending || p.tries > 0 && p.next.is_some_and(|n| now < n && n - now <= WINDOW) {
                p.early.get_or_insert(now);
            } else if let Err(msg) = p.accept(now) {
                p.fail(msg);
            }
        }
        Step::Review if key == 13 => {
            if app.ci {
                if let Err(msg) = save(hwnd, app, ("timed-fixture".into(), 2048)) {
                    app.calibration.fail(msg)
                }
            } else {
                match Worker::new(false, 0) {
                    Ok(worker) => {
                        p.worker = Some(worker);
                        p.checking = true;
                    }
                    Err(err) => p.fail(err),
                }
            }
        }
        Step::Review if matches!(key, 0x25 | 0x27 | 9) => {
            if let Some(d) = &mut p.draft {
                d.method = if key == 0x25 || (key == 9 && d.method == Method::Sound) {
                    Method::Screen
                } else {
                    Method::Sound
                };
            }
        }
        Step::Review | Step::Error if key == 0x52 => {
            close(hwnd, app);
            begin(hwnd, app);
        }
        _ => return,
    }
    schedule(hwnd, &mut app.calibration);
    invalidate(hwnd);
}

// WM_PRINTCLIENT and timer messages cannot manufacture visual responses.
// Mark the first completed client paint after a cue was requested.
pub(super) fn painted(hwnd: Handle, app: &mut App) {
    let p = &mut app.calibration;
    if p.step == Step::Screen && p.pending {
        if let Err(msg) = p.delivered(Instant::now()) {
            p.fail(msg);
        }
        if p.tapped || p.step != Step::Screen {
            invalidate(hwnd);
        }
    }
}

fn poll(hwnd: Handle, app: &mut App) -> Result<bool, String> {
    let mut redraw = false;
    if let Some(w) = &app.calibration.worker {
        if !w.is_current() {
            return Err("Изменился аудиовыход или профиль буфера. Пройдите тест ещё раз.".into());
        }
        match w.result.try_recv() {
            Ok(Reply::Output(key)) => {
                if app.calibration.checking {
                    save(hwnd, app, key)?;
                    return Ok(true);
                }
                restore(hwnd, app, key);
                let p = &mut app.calibration;
                if p.active() {
                    if p.config
                        .as_ref()
                        .is_none_or(|c| c.device.is_empty() || c.display.is_empty())
                    {
                        return Err(
                            "Проверьте клавиатуру и экран. Устройство недоступно.".to_owned()
                        );
                    }
                    p.next = Some(Instant::now() + PERIOD);
                } else {
                    p.worker = None;
                }
                redraw = true;
            }
            Ok(Reply::Sound(when)) => {
                app.calibration.delivered(when)?;
                redraw = true;
            }
            Ok(Reply::Error(msg)) => return Err(msg),
            Err(TryRecvError::Disconnected) => return Err("Аудиовыход закрылся".to_owned()),
            Err(TryRecvError::Empty) => (),
        }
    }
    let now = Instant::now();
    let p = &mut app.calibration;
    if p.flash
        && p.tick
            .is_some_and(|t| now.saturating_duration_since(t) > Duration::from_millis(140))
    {
        p.flash = false;
        redraw = true;
    }
    if let Some(next) = p.next.filter(|&n| now >= n) {
        if p.pending || now - next > WINDOW {
            return Err("Показ сигнала задержался. Повторите тест.".to_owned());
        }
        if p.tries >= MIN_TRIALS as u8 * 3 {
            return Err("Слишком мало ответов. Повторите тест в ритме сигналов.".into());
        }
        p.tries += 1;
        p.next = Some(next + PERIOD);
        p.tick = None;
        p.pending = true;
        if p.step == Step::Screen {
            p.flash = true;
            redraw = true;
        } else if let Some(w) = &p.worker {
            w.request.send(()).map_err(|_| "Аудиовыход закрылся")?;
        } else if app.ci {
            p.delivered(now)?;
            redraw = true;
        } else {
            return Err("Проверьте аудиовыход".into());
        }
    }
    Ok(redraw)
}
pub(super) fn timer(hwnd: Handle, app: &mut App) {
    if app.calibration.step == Step::Skill {
        exercise::update(hwnd, app);
        return;
    }
    match poll(hwnd, app) {
        Err(msg) if app.calibration.active() => app.calibration.fail(msg),
        Err(_) => app.calibration.worker = None,
        Ok(false) => return,
        Ok(true) => (),
    }
    if app.calibration.next.is_none() {
        schedule(hwnd, &mut app.calibration);
    }
    invalidate(hwnd);
}
pub(super) fn changed(hwnd: Handle, app: &mut App) {
    if app.calibration.active() {
        close(hwnd, app)
    }
    reload(hwnd, app);
}
pub(super) fn moved(hwnd: Handle, app: &mut App) {
    if app
        .calibration
        .config
        .as_ref()
        .is_some_and(|c| c.display != display(hwnd))
    {
        changed(hwnd, app);
    }
}

#[cfg(test)]
mod calibration_route_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_cue_accepts_at_most_one_response_in_its_window() {
        let now = Instant::now();
        let mut panel = Panel {
            step: Step::Screen,
            ..Default::default()
        };
        panel.delivered(now).unwrap();
        panel
            .accept(now + WINDOW + Duration::from_millis(1))
            .unwrap();
        assert!(panel.samples.is_empty());
        panel.accept(now + Duration::from_millis(54)).unwrap();
        panel.accept(now + Duration::from_millis(93)).unwrap();
        assert_eq!(panel.samples, [54_000]);
        panel.early = Some(now + PERIOD - Duration::from_millis(23));
        panel.delivered(now + PERIOD).unwrap();
        assert_eq!(panel.samples, [54_000, -23_000]);
    }

    #[test]
    fn screen_and_sound_taps_are_never_combined() {
        let mut panel = Panel {
            step: Step::Screen,
            config: Some(Config {
                input: "keyboard".into(),
                device: "fixture".into(),
                display: "D1".into(),
                layout: "v1".into(),
                output: "test".into(),
                rate: RATE,
                buffer: 2048,
            }),
            ..Default::default()
        };
        for delay in [35, 170] {
            for _ in 0..MIN_TRIALS {
                let tick = Instant::now();
                panel.delivered(tick).unwrap();
                panel.accept(tick + Duration::from_millis(delay)).unwrap();
            }
        }
        assert!(panel.step == Step::Review);
        let draft = panel.draft.unwrap();
        assert_eq!(draft.screen.median_us, 35000);
        assert_eq!(draft.sound.median_us, 170000);
        assert_eq!(draft.offset_us(), 35000);
        assert!(panel.saved.is_none());
    }
}
