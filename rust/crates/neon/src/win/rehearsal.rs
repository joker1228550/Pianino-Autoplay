//! Explicit local MIDI sessions. Device confirmation is separate from the
//! take. No background listener, output MIDI device, or keyboard injection.
use super::*;
use crate::diagnostics::faults::{Fault, Operation, Reason};
use crate::midi_in::{self, Event, Input, Port};
use pianino_midi::{
    Song, project_file,
    take::{Take, files},
};
use pianino_preview::RATE;
use std::time::{Duration, Instant};
const TIMER: usize = 3;
const COUNT: Duration = Duration::from_secs(3);
const MAX_TIME: u64 = 4 * 3600 * RATE as u64;
pub(crate) const INPUT_CLOSING: &str =
    "MIDI-вход закрывается. Дождитесь завершения перед новым подключением.";

#[derive(Default)]
pub struct Panel {
    pub step: usize,
    pub ports: Vec<String>,
    pub port: usize,
    pub channel: u8,
    pub dynamics: bool,
    pub sustain: bool,
    pub verified: bool,
    pub count: u8,
    pub take: Option<Take>,
    pub last: Option<(u8, u8, u8)>,
    pub notice: String,
    pub saved: bool,
    pub restored: bool,
    pub listening: usize,
    pub paused: bool,
    pub elapsed: u64,
    pub matched: usize,
    pub expected: usize,
    devices: Vec<Port>,
    input: Option<Input>,
    driver: Option<Instant>,
    origin: Option<Instant>,
    player: Option<Player>,
    pub(super) path: PathBuf,
    sha: [u8; 32],
    test: bool,
    discard: bool,
    input_failure: Option<Fault>,
    close_window_after_input: bool,
    // Search is a reversible visit, not a new shortcut editor. Keep this
    // optional owner off App's native stack, including its undo history.
    return_search: Option<Box<sc::Editor>>,
    visit: u64,
}
fn frames(d: Duration) -> u64 {
    ((d.as_micros() * u128::from(RATE) + 500_000) / 1_000_000).min(u128::from(u64::MAX)) as u64
}
// Compare on the original MIDI clock, rather than the current training
// tempo or its simplified assignment. Never reuse a reference attack.
fn matched(song: &Song, take: &Take) -> usize {
    let mut notes: [Vec<u64>; 128] = std::array::from_fn(|_| Vec::new());
    for n in &song.notes {
        if let Some(frame) = song.tempo_map.tick_to_frame(n.start_tick, RATE) {
            notes[usize::from(n.pitch)].push(frame);
        }
    }
    let window = 130 * u64::from(RATE) / 1000;
    let mut index = [0; 128];
    let mut hits = 0;
    for event in take.events() {
        let [status, key, vel] = event.data;
        if status & 0xf0 != 0x90 || vel == 0 {
            continue;
        }
        let j = usize::from(key);
        let lane = &notes[j];
        let i = &mut index[j];
        while lane.get(*i).is_some_and(|&t| t + window < event.frame) {
            *i += 1
        }
        if lane
            .get(*i)
            .is_some_and(|&t| t.abs_diff(event.frame) <= window)
        {
            *i += 1;
            hits += 1;
        }
    }
    hits
}

impl Panel {
    pub(super) fn input_active(&self) -> bool {
        self.input.is_some()
    }

    pub(crate) fn input_closing(&self) -> bool {
        self.input.as_ref().is_some_and(Input::stopping)
    }

    fn input_failed(&mut self, failure: &midi_in::Failure) {
        self.input_failure = Some(Fault {
            operation: Operation::MidiInput,
            reason: match failure {
                midi_in::Failure::Input(_) => Reason::InputStream,
                midi_in::Failure::Panicked => Reason::WorkerPanic,
            },
        });
    }

    pub(crate) fn returns_to_search(&self) -> bool {
        self.return_search.is_some()
    }

    pub(super) fn accessibility_owner(&self) -> u64 {
        self.visit
    }

    pub(super) fn back_available(&self, owner: u64) -> bool {
        self.step == 1 && self.visit == owner && !self.input_active()
    }

    fn retain_search(&mut self, editor: &mut Option<sc::Editor>) -> bool {
        if self.step != 1 || self.return_search.is_some() || editor.is_none() {
            return false;
        }
        self.return_search = editor.take().map(Box::new);
        true
    }

    fn returned_search(&mut self) -> Option<sc::Editor> {
        if self.step != 0 {
            return None;
        }
        self.return_search.take().map(|editor| *editor)
    }

    fn open_page(&mut self, project: &pianino_midi::Project) {
        self.visit = self.visit.wrapping_add(1);
        self.setup();
        self.scan();
        self.sha = project_file::sha256(project.bytes());
        self.expected = project.original().notes.len();
    }

    fn scan(&mut self) {
        self.port = 0;
        self.ports.clear();
        self.devices.clear();
        self.notice.clear();
        if self.test {
            self.ports = vec!["Studio Keys".to_owned(); 2];
            return;
        }
        match midi_in::ports() {
            Ok(ports) => {
                self.ports = ports.iter().map(|p| p.name.clone()).collect();
                self.devices = ports;
            }
            Err(e) => self.notice = e,
        }
    }
    fn monitor(&mut self) -> Result<(), String> {
        if self.input_active() {
            return Err(INPUT_CLOSING.into());
        }
        if self.ports.get(self.port).is_none() {
            return Err("Подключите клавиатуру и нажмите «Обновить»".into());
        }
        if !self.test {
            let p = self.devices.get(self.port).ok_or("Выберите вход снова")?;
            self.input = Some(Input::open(p)?);
        }
        self.driver = None;
        self.verified = false;
        self.last = None;
        self.step = 2;
        Ok(())
    }
    fn start(&mut self) -> Result<(), String> {
        if self.input_closing() {
            return Err(INPUT_CLOSING.into());
        }
        if !self.verified {
            return Err("Сначала сыграйте контрольную ноту на выбранном канале".into());
        }
        if self.origin.is_none() {
            self.origin = Some(Instant::now() + COUNT);
            self.count = 3;
        }
        Ok(())
    }
    fn arm(&mut self) -> Result<(), String> {
        let mask = if self.channel == 0 {
            u16::MAX
        } else {
            1 << (self.channel - 1)
        };
        self.take = Some(Take::start(self.sha, self.port as u64, mask)?);
        self.count = 0;
        self.last = None;
        self.elapsed = 0;
        self.step = 3;
        self.matched = 0;
        self.saved = false;
        self.restored = false;
        self.notice.clear();
        Ok(())
    }
    fn advance(&mut self, now: Instant) -> Result<bool, String> {
        let Some(start) = self.origin else {
            return Ok(false);
        };
        if self.step == 2 {
            if now < start {
                let n = (start - now).as_millis().div_ceil(1000).max(1) as u8;
                let change = n != self.count;
                self.count = n;
                return Ok(change);
            }
            self.arm()?;
            return Ok(true);
        }
        let elapsed = frames(now.saturating_duration_since(start));
        if elapsed >= MAX_TIME {
            return Err("Достигнут предел длительности записи".into());
        }
        let redraw = elapsed / u64::from(RATE) != self.elapsed / u64::from(RATE);
        self.elapsed = self.elapsed.max(elapsed);
        Ok(redraw)
    }
    fn accept(&mut self, ms: u32, data: [u8; 3]) -> Result<bool, String> {
        let [status, key, velocity] = data;
        let channel = (status & 15) + 1;
        if self.channel != 0 && channel != self.channel {
            return Ok(false);
        }
        let on = status & 0xf0 == 0x90 && velocity > 0;
        if self.step == 2 {
            if self.origin.is_some() || !on {
                return Ok(false);
            }
            self.verified = true;
            self.notice.clear();
        } else if self.step == 3 {
            // WinMM counts milliseconds from midiInStart. A queued note
            // from the monitor/count-in must never land at frame zero.
            let timestamp = Duration::from_millis(u64::from(ms));
            let relative = if self.test {
                timestamp
            } else {
                let anchor = self.driver.ok_or("MIDI-вход ещё не готов")?;
                let start = self.origin.ok_or("Нет начала дубля")?;
                let Some(d) = (anchor + timestamp).checked_duration_since(start) else {
                    return Ok(false);
                };
                d
            };
            let frame = frames(relative);
            let take = self.take.as_mut().ok_or("Нет дорожки дубля")?;
            if !take.push(self.port as u64, frame, data)? {
                return Ok(false);
            }
            self.elapsed = self.elapsed.max(frame);
        } else {
            return Ok(false);
        }
        if on {
            self.last = Some((key, velocity, channel));
        }
        Ok(true)
    }
    fn drain_input(&mut self) -> Result<bool, String> {
        let mut change = false;
        // One start anchor and at most the bounded callback queue. Stop
        // revokes its route first, so this also drains the complete prefix
        // accepted immediately before focus loss or ordinary window close.
        for _ in 0..2050 {
            let Some(input) = &mut self.input else { break };
            let event = match input.poll() {
                Ok(event) => event,
                Err(failure) => {
                    self.input_failed(&failure);
                    return Err(failure.message().into());
                }
            };
            match event {
                Some(Event::Started(t)) => self.driver = Some(t),
                Some(Event::Data { ms, bytes }) => change |= self.accept(ms, bytes)?,
                None => break,
            }
        }
        Ok(change)
    }

    fn poll_input_closed(&mut self) -> bool {
        if !self.input_closing() {
            return false;
        }
        let Some(result) = self.input.as_mut().and_then(Input::poll_closed) else {
            return false;
        };
        self.input = None;
        if let Err(failure) = result {
            self.input_failed(&failure);
            self.append_notice(failure.message());
        }
        true
    }

    fn append_notice(&mut self, message: &str) {
        if self.notice.is_empty() {
            self.notice = message.into();
        } else if !self.notice.contains(message) {
            self.notice.push_str(" · ");
            self.notice.push_str(message);
        }
    }

    fn request_window_close(&mut self, ordinary: bool) -> bool {
        let pending = self.input_active();
        if ordinary {
            self.close_window_after_input = pending;
        }
        pending
    }

    fn window_close_ready(&mut self) -> bool {
        !self.input_active() && std::mem::take(&mut self.close_window_after_input)
    }

    fn drain_on_shutdown(&mut self, song: &Song) {
        if matches!(self.step, 2 | 3) {
            self.finish(song, Some("Запись остановлена при закрытии".into()));
        }
        if let Some(mut input) = self.input.take()
            && let Some(Err(failure)) = input.stop_and_join()
        {
            self.input_failed(&failure);
            self.append_notice(failure.message());
        }
        self.close_window_after_input = false;
    }

    fn timer_failed(&mut self, song: &Song) {
        self.stop_listening();
        let message = "Не удалось включить таймер MIDI";
        if self.step == 4 {
            self.append_notice(message);
        } else {
            self.finish(song, Some(message.into()));
        }
    }

    fn poll(&mut self) -> Result<bool, String> {
        let mut change = if self.input_closing() {
            self.poll_input_closed()
        } else {
            self.advance(Instant::now())? | self.drain_input()?
        };
        if let Some(p) = &self.player {
            let state = p.read().0;
            if self.paused != (state == Phase::Paused) {
                self.paused = state == Phase::Paused;
                change = true;
            }
            if !state.busy() {
                self.stop_listening();
                if state == Phase::Error {
                    self.notice = "Проверьте устройство вывода Windows".into();
                }
                return Ok(true);
            }
        }
        Ok(change)
    }
    fn stop_listening(&mut self) {
        if let Some(mut p) = self.player.take() {
            p.action(2)
        }
        self.listening = 0;
        self.paused = false;
    }
    fn setup(&mut self) {
        self.stop_listening();
        if let Some(input) = &mut self.input {
            input.stop();
        }
        self.origin = None;
        self.count = 0;
        self.step = 1;
        self.last = None;
        self.take = None;
        self.discard = false;
        self.verified = false;
        self.saved = false;
        self.restored = false;
    }
    fn finish(&mut self, song: &Song, reason: Option<String>) {
        if let Some(input) = &mut self.input {
            input.stop();
        }
        let failure = self.drain_input().err();
        self.verified = false;
        self.count = 0;
        let origin = self.origin.take();
        let Some(take) = self.take.as_mut() else {
            self.step = 1;
            self.notice = reason.unwrap_or_default();
            if let Some(failure) = failure {
                self.append_notice(&failure);
            }
            return;
        };
        if let Some(start) = origin {
            self.elapsed = self.elapsed.max(frames(start.elapsed())).min(MAX_TIME);
        }
        take.finish(self.elapsed, reason.is_some() || failure.is_some());
        self.matched = matched(song, take);
        self.step = 4;
        self.notice = reason.unwrap_or_default();
        if let Some(failure) = failure {
            self.append_notice(&failure);
        }
    }
    fn unsaved(&self) -> bool {
        self.step == 4 && !self.saved && self.take.as_ref().is_some_and(|t| t.attacks() != 0)
    }
    fn save(&mut self) -> Result<(), String> {
        if self.saved {
            return Ok(());
        }
        let t = self.take.as_ref().ok_or("Нет дубля")?;
        if t.attacks() == 0 {
            return Err("В дубле нет нот".into());
        }
        let file = files::save_next(&self.path, t)?;
        self.saved = true;
        self.notice = format!(
            "Сохранено  {}",
            file.file_name().unwrap_or_default().to_string_lossy()
        );
        Ok(())
    }
    fn restore(&mut self, song: &Song) -> Result<(), String> {
        if self.unsaved() {
            return Err("Сначала сохраните дубль или отмените его".into());
        }
        let (path, take) = files::load_latest(&self.path, self.sha)?;
        self.matched = matched(song, &take);
        self.elapsed = take.duration_frames();
        self.take = Some(take);
        self.last = None;
        self.saved = true;
        self.restored = true;
        self.step = 4;
        self.notice = format!(
            "Открыт  {}",
            path.file_name().unwrap_or_default().to_string_lossy()
        );
        Ok(())
    }
    fn listen(
        &mut self,
        mode: usize,
        song: &Song,
        bank: &std::sync::Arc<Bank>,
        volume: u8,
    ) -> Result<(), String> {
        self.stop_listening();
        let song = if mode == 1 {
            song.clone()
        } else {
            self.take
                .as_ref()
                .ok_or("Нет дубля")?
                .song(self.dynamics, self.sustain)?
        };
        if song.notes.is_empty() {
            return Err("Нет нот для прослушивания".into());
        }
        let duration = Preview::prepare(&song, bank)?.status().duration;
        let mut player = Player::new(song, bank.clone(), self.test, duration, None)?;
        player.set_volume(volume);
        player.action(0);
        self.player = Some(player);
        self.listening = mode;
        Ok(())
    }
}

fn schedule(hwnd: Handle, p: &mut Panel, song: &Song) {
    // SAFETY: this timer belongs to the current window only. Playback and
    // MIDI timestamps both come from their own clocks, not timer frequency.
    unsafe {
        if p.input_active()
            || p.step == 3
            || (p.step == 2 && (p.input.is_some() || p.origin.is_some()))
            || p.listening != 0
        {
            if SetTimer(hwnd, TIMER, 16, 0) == 0 {
                p.timer_failed(song);
            }
        } else {
            KillTimer(hwnd, TIMER);
        }
    }
}
pub(super) fn tick(hwnd: Handle, app: &mut App) {
    let p = &mut app.midi;
    let song = app.book.project.original();
    match p.poll() {
        Ok(false) => return,
        Err(e) => p.finish(song, Some(e)),
        _ => {}
    }
    if !matches!(p.step, 2 | 3) {
        schedule(hwnd, p, song);
    }
    report_input_failure(app);
    invalidate(hwnd);
}

pub(super) fn interrupt(hwnd: Handle, app: &mut App, why: &str) {
    let p = &mut app.midi;
    p.stop_listening();
    let song = app.book.project.original();
    if matches!(p.step, 2 | 3) {
        p.finish(song, Some(why.into()));
    }
    schedule(hwnd, p, song);
    report_input_failure(app);
    invalidate(hwnd);
}

fn report_input_failure(app: &mut App) {
    if let Some(fault) = app.midi.input_failure.take() {
        if let Some(logger) = app.diagnostic.as_mut() {
            logger.record_failure(fault);
        }
        app.hud_error = Some(app.midi.notice.clone());
    }
}

pub(super) fn busy(app: &App) -> bool {
    app.midi.input_active()
}

/// Poll from ordinary owner-thread messages too. A failed timer must keep
/// the input owned without preventing a later explicit retry or close.
pub(super) fn poll_completed(app: &mut App) -> bool {
    let changed = app.midi.poll_input_closed();
    report_input_failure(app);
    changed
}

pub(super) fn window_close_ready(app: &mut App) -> bool {
    app.midi.window_close_ready()
}

pub(super) fn drain_on_shutdown(app: &mut App) {
    app.midi.drain_on_shutdown(app.book.project.original());
    report_input_failure(app);
}

pub(super) fn guard_close(hwnd: Handle, app: &mut App) -> bool {
    poll_completed(app);
    interrupt(hwnd, app, "Запись остановлена при закрытии");
    if app.midi.unsaved() && !app.ci {
        app.midi.close_window_after_input = false;
        app.midi.notice = format!(
            "{}     ·     Esc дважды   Отказаться",
            app.keys.caption(sc::MIDI, 0x53, "Сохранить дубль")
        );
        return true;
    }
    if app.midi.request_window_close(!update_owner::closing()) {
        app.midi.append_notice(INPUT_CLOSING);
        return true;
    }
    false
}

pub(super) fn open(hwnd: Handle, app: &mut App) {
    poll_completed(app);
    if app.midi.input_active() || app.midi.unsaved() {
        app.midi.notice = if app.midi.input_active() {
            INPUT_CLOSING.into()
        } else {
            "Сначала сохраните дубль или отмените его".into()
        };
        invalidate(hwnd);
        return;
    }
    if app.player.midi_output().is_some() && app.player.read().0.busy() {
        app.hud_error = Some("Остановите MIDI-выход перед приёмом с клавиатуры".into());
        invalidate(hwnd);
        return;
    }
    if !source::available(app) || app.book.open || app.calibration.active() || app.pressed.is_some()
    {
        return;
    }
    app.midi.open_page(&app.book.project);
    app.hover = None;
    app.shifts = 0;
    app.layer.hide();
    invalidate(hwnd);
}

/// The search result shares this admission check with paint, UIA and Enter.
/// Merely visiting the input page never stops, cues or starts the main player.
pub(crate) fn search_requirement(app: &App) -> Option<&'static str> {
    let Some(editor) = app.preferences.as_ref() else {
        return Some("Выберите команду MIDI-репетиции в поиске");
    };
    if let Err(reason) = editor.rehearsal_request(&app.keys) {
        return Some(reason);
    }
    if app.loading.active() || app.pending.is_some() {
        return Some("Дождитесь завершения подготовки композиции");
    }
    if app.book.is_home() {
        return Some("Сначала откройте композицию в Студии");
    }
    if app.state.busy()
        || app.player.read().0.busy()
        || app
            .audition
            .as_ref()
            .is_some_and(|(_, player)| player.read().0.busy())
    {
        return Some("Сначала остановите текущее исполнение");
    }
    if !source::available(app)
        || app.book.open
        || app.calibration.active()
        || app.pressed.is_some()
        || app.midi.step != 0
        || app.midi.return_search.is_some()
        || app.game.open
        || app.sound.open
        || app.music.is_some()
        || app.data.is_some()
        || app.catalog.is_some()
        || app.import.is_some()
        || app.history.panel.is_some()
        || app.appearance.panel.is_some()
        || app.piano_edit.is_some()
    {
        return Some("Закройте текущую панель и вернитесь в Студию");
    }
    None
}

pub(super) fn open_from_search(hwnd: Handle, app: &mut App) {
    if let Some(reason) = search_requirement(app) {
        if let Some(editor) = app.preferences.as_mut() {
            editor.notice = reason.into();
        }
        invalidate(hwnd);
        return;
    }
    // open() may refuse. Do not take the editor until the ordinary route has
    // actually reached its input page, and never invoke its monitor command.
    open(hwnd, app);
    if !app.midi.retain_search(&mut app.preferences)
        && let Some(editor) = app.preferences.as_mut()
    {
        editor.notice = "Не удалось открыть MIDI-репетицию. Поиск сохранён.".into();
    }
    invalidate(hwnd);
}

fn command_inner(
    p: &mut Panel,
    key: usize,
    song: &Song,
    bank: &std::sync::Arc<Bank>,
    volume: u8,
) -> Result<(), String> {
    if p.close_window_after_input {
        return Err("Окно закрывается после завершения MIDI-входа".into());
    }
    let abandon = std::mem::take(&mut p.discard);
    p.notice.clear();
    match (p.step, key) {
        (1, 27) if p.input_active() => return Err(INPUT_CLOSING.into()),
        (1, 27) => p.step = 0,
        (1, 0x74) => p.scan(),
        (1, 0x25 | 0x27) if !p.ports.is_empty() => {
            let n = p.ports.len();
            p.port = (p.port + if key == 0x27 { 1 } else { n - 1 }) % n;
        }
        (1, 0x26 | 0x28) => p.channel = (p.channel + if key == 0x26 { 1 } else { 16 }) % 17,
        (1 | 4, 0x44 | 0x50) => {
            p.stop_listening();
            if key == 0x44 {
                p.dynamics = !p.dynamics
            } else {
                p.sustain = !p.sustain
            }
        }
        (1, 13) => p.monitor()?,
        (2, 13) => p.start()?,
        (2, 27 | 0x73) => p.setup(),
        (3, 0x73 | 27) => {
            // Drain messages already accepted by the driver before sealing.
            let error = p.poll().err();
            p.finish(song, error)
        }
        (4, 0x41 | 0x42) => p.listen(if key == 0x41 { 1 } else { 2 }, song, bank, volume)?,
        (4, sc::PAUSE) => {
            if let Some(player) = &mut p.player {
                player.action(1)
            }
        }
        (4, sc::STOP) => p.stop_listening(),
        (4, 0x53) => p.save()?,
        (1 | 4, 0x52) => {
            p.stop_listening();
            p.restore(song)?;
        }
        (4, 27) if p.unsaved() && !abandon => {
            p.stop_listening();
            p.discard = true;
            p.notice = "Ещё раз Esc — отказаться от дубля. «Сохранить» — записать в файл".into();
        }
        (4, 27) => p.setup(),
        _ => {}
    }
    Ok(())
}
pub(super) fn command(hwnd: Handle, app: &mut App, key: usize) {
    poll_completed(app);
    if app.midi.step == 1
        && key == 13
        && app.player.midi_output().is_some()
        && app.player.read().0.busy()
    {
        app.midi.notice = "Остановите MIDI-выход перед открытием MIDI-входа".into();
        invalidate(hwnd);
        return;
    }
    let p = &mut app.midi;
    let song = app.book.project.original();
    if let Err(e) = command_inner(p, key, song, &app.bank, app.player.volume()) {
        p.notice = e;
    }
    schedule(hwnd, p, song);
    report_input_failure(app);
    invalidate(hwnd);
    if app.midi.step == 0 {
        if let Some(editor) = app.midi.returned_search()
            && app.preferences.is_none()
        {
            app.preferences = Some(editor);
            app.workspace.focus = None;
            app.workspace.hover = None;
            accessibility::product_focus();
        }
        sync_layer(hwnd, app);
    }
}

// Private --ci messages drive the same monitor, take, save and replay paths.
// They are disabled in interactive runs, including with a physical port open.
pub(super) fn fixture(hwnd: Handle, app: &mut App, word: usize, ms: isize) -> isize {
    let p = &mut app.midi;
    if !p.test || !matches!(p.step, 2 | 3) || !(0..=14_400_000).contains(&ms) {
        return 0;
    }
    if word == 0 {
        if p.step == 3 {
            p.elapsed = p.elapsed.max(frames(Duration::from_millis(ms as u64)));
        }
        interrupt(hwnd, app, "MIDI-вход отключён");
        return 1;
    }
    let [a, b, c, _] = (word as u32).to_le_bytes();
    let ok = match p.accept(ms as u32, [a, b, c]) {
        Ok(ok) => ok,
        Err(why) => {
            interrupt(hwnd, app, &why);
            false
        }
    };
    invalidate(hwnd);
    isize::from(ok)
}
impl Panel {
    pub(super) fn new(path: PathBuf, test: bool) -> Self {
        Self {
            path,
            test,
            dynamics: true,
            sustain: true,
            ..Default::default()
        }
    }
    pub(super) fn metric(&self, key: usize) -> isize {
        let take = self.take.as_ref();
        match key {
            60 => self.step as isize,
            61 => self.port as isize,
            62 => self.channel as isize,
            63 => self.verified as isize,
            64 => take.map_or(0, Take::attacks) as isize,
            65 | 70 => (0..128)
                .filter(|&note| {
                    take.is_some_and(|t| {
                        if key == 65 {
                            t.sounding(note)
                        } else {
                            t.held(note)
                        }
                    })
                })
                .count() as isize,
            66 => take.is_some_and(Take::pedal) as isize,
            67 => take.is_some_and(Take::interrupted) as isize,
            68 => self.saved as isize,
            69 => self.listening as isize,
            71 => self.dynamics as isize,
            72 => self.sustain as isize,
            73 => take.map_or(0, |t| t.events().len()) as isize,
            74 => self.restored as isize,
            75 => self.count as isize,
            76 => self.player.as_ref().map_or(-1, |p| p.read().0 as isize),
            _ => -1,
        }
    }
}

#[cfg(test)]
mod lifetime_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_FOLDER: AtomicUsize = AtomicUsize::new(0);

    pub(super) struct TakeFolder(pub(super) PathBuf);
    impl TakeFolder {
        pub(super) fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "pianino-rehearsal-takes-{}-{}",
                std::process::id(),
                NEXT_FOLDER.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for TakeFolder {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn recorded(source: [u8; 32], velocity: u8) -> Take {
        let mut take = Take::start(source, 4, 1).unwrap();
        take.push(4, 100, [0x90, 60, velocity]).unwrap();
        take.push(4, 4_410, [0x80, 60, 0]).unwrap();
        take.finish(4_410, false);
        take
    }

    pub(super) fn bank() -> std::sync::Arc<Bank> {
        let mut bytes = b"PNPIANO1".to_vec();
        bytes.extend(44_100_i32.to_le_bytes());
        bytes.extend(66_i32.to_le_bytes());
        bytes.extend(0.6_f64.to_le_bytes());
        for (low, high) in [(1, 80), (81, 127)] {
            for region in 0..33_i32 {
                let first = 21 + region * 88 / 33;
                let last = 20 + (region + 1) * 88 / 33;
                for value in [first, last, first, low, high, -1, -1, 2] {
                    bytes.extend(value.to_le_bytes());
                }
                bytes.extend(0_f64.to_le_bytes());
                bytes.extend(1_f64.to_le_bytes());
                bytes.extend(100_i16.to_le_bytes());
                bytes.extend((-100_i16).to_le_bytes());
            }
        }
        std::sync::Arc::new(Bank::decode(&bytes).unwrap())
    }

    #[test]
    fn search_visit_returns_the_same_editor_and_never_arms_the_input_or_take() {
        let project =
            pianino_midi::Project::new(include_bytes!("../../../../fixtures/neon-etude.mid"))
                .unwrap();
        let source = project.bytes().to_vec();
        let active = sc::Bindings::default();
        let mut editor = sc::Editor::new(active);
        editor.replace(sc::Bindings::empty());
        editor.replace(active);
        editor.find();
        assert!(editor.replace_query("дубль"));
        editor.cycle(false);
        let matches = editor.matches.clone();
        let query_allocation = editor.query.as_ptr();
        let mut preferences = Some(editor);
        let mut panel = Panel::new(PathBuf::from("search-source.mid"), true);
        assert!(!panel.retain_search(&mut preferences));
        assert!(preferences.is_some(), "a refused open retains the editor");

        panel.open_page(&project);
        let owner = panel.accessibility_owner();
        assert!(panel.retain_search(&mut preferences));
        assert!(preferences.is_none());
        assert!(panel.returns_to_search());
        assert!(panel.back_available(owner));
        assert!(panel.returned_search().is_none());
        assert_eq!(panel.step, 1);
        assert!(!panel.verified);
        assert_eq!((panel.count, panel.listening), (0, 0));
        assert!(panel.input.is_none() && panel.origin.is_none() && panel.player.is_none());
        assert!(panel.take.is_none());
        assert_eq!(project.bytes(), source);

        command_inner(&mut panel, 27, project.original(), &bank(), 65).unwrap();
        assert!(!panel.back_available(owner));
        let mut returned = panel.returned_search().unwrap();
        assert_eq!(returned.query.as_ptr(), query_allocation);
        assert_eq!(returned.query, "дубль");
        assert_eq!(returned.cursor, 1);
        assert_eq!(returned.matches, matches);
        assert_eq!(returned.focus, sc::Control::Find);
        assert_eq!(returned.draft, active);
        assert!(returned.can_undo());
        assert!(returned.listening.is_none());
        returned.undo();
        assert_eq!(returned.draft, sc::Bindings::empty());
        assert_eq!(project.bytes(), source);
        assert!(
            panel.returned_search().is_none(),
            "return ownership is consumed once"
        );

        panel.open_page(&project);
        assert!(
            !panel.returns_to_search(),
            "ordinary visits keep their Studio return"
        );
        assert!(
            !panel.back_available(owner),
            "an old Back cannot close a new visit"
        );
        let current = panel.accessibility_owner();
        assert!(panel.back_available(current));
        panel.step = 2;
        assert!(
            !panel.back_available(current),
            "stage1 Back never closes input verification"
        );
    }

    #[test]
    fn input_clock_excludes_count_in_and_preserves_chord() {
        let start = Instant::now();
        let mut p = Panel {
            step: 2,
            channel: 3,
            driver: Some(start),
            origin: Some(start + COUNT),
            ..Panel::default()
        };
        assert!(!p.accept(2998, [0x92, 62, 100]).unwrap());
        p.advance(start + COUNT).unwrap();
        assert!(!p.accept(2999, [0x92, 62, 100]).unwrap());
        for pitch in [60, 64, 67] {
            assert!(p.accept(3480, [0x92, pitch, 64]).unwrap());
        }
        let take = p.take.unwrap();
        assert!(take.events().iter().all(|e| e.frame == 21168));
        assert_eq!(take.attacks(), 3);
    }
    #[test]
    fn reference_note_is_used_only_once() {
        let song =
            pianino_midi::parse(include_bytes!("../../../../fixtures/neon-etude.mid")).unwrap();
        let mut take = Take::start([0; 32], 8, 1).unwrap();
        let n = &song.notes[0];
        let frame = song.tempo_map.tick_to_frame(n.start_tick, RATE).unwrap();
        for _ in 0..2 {
            take.push(8, frame, [0x90, n.pitch, 80]).unwrap();
        }
        take.finish(frame + 100, false);
        assert_eq!(matched(&song, &take), 1);
    }

    #[test]
    fn saved_take_reopens_after_earlier_files_are_removed_and_save_appends() {
        let folder = TakeFolder::new();
        let base = folder.0.join("Моя партия.mid");
        let project =
            pianino_midi::Project::new(include_bytes!("../../../../fixtures/neon-etude.mid"))
                .unwrap();
        std::fs::write(&base, project.bytes()).unwrap();
        let mut panel = Panel::new(base.clone(), true);
        panel.open_page(&project);
        panel.take = Some(recorded(panel.sha, 50));
        panel.step = 4;
        panel.save().unwrap();
        assert!(panel.saved);

        let later = recorded(panel.sha, 80);
        later.save(&base.with_extension("take-3.mid")).unwrap();
        std::fs::remove_file(base.with_extension("take.mid")).unwrap();
        panel.restore(project.original()).unwrap();
        assert!(panel.saved && panel.restored);
        assert_eq!(
            panel.take.as_ref().unwrap().smf().unwrap(),
            later.smf().unwrap()
        );
        assert_eq!(panel.step, 4);
        assert!(panel.input.is_none() && panel.player.is_none());

        let next = recorded(panel.sha, 110);
        panel.take = Some(next);
        panel.saved = false;
        panel.restored = false;
        let expected = panel.take.as_ref().unwrap().smf().unwrap();
        assert!(
            panel.restore(project.original()).is_err(),
            "unsaved result remains protected"
        );
        assert_eq!(panel.take.as_ref().unwrap().smf().unwrap(), expected);
        panel.save().unwrap();
        assert_eq!(
            std::fs::read(base.with_extension("take-4.mid")).unwrap(),
            expected
        );
        panel.restore(project.original()).unwrap();
        assert_eq!(panel.take.as_ref().unwrap().smf().unwrap(), expected);
        assert_eq!(std::fs::read(base).unwrap(), project.bytes());
    }

    #[test]
    fn refused_latest_take_does_not_replace_the_visible_result() {
        let folder = TakeFolder::new();
        let base = folder.0.join("Источник.mid");
        let project =
            pianino_midi::Project::new(include_bytes!("../../../../fixtures/neon-etude.mid"))
                .unwrap();
        let mut panel = Panel::new(base.clone(), true);
        panel.open_page(&project);
        panel.take = Some(recorded(panel.sha, 50));
        panel.step = 4;
        panel.save().unwrap();
        panel.restore(project.original()).unwrap();
        let bytes = panel.take.as_ref().unwrap().smf().unwrap();
        let state = (
            panel.step,
            panel.elapsed,
            panel.matched,
            panel.saved,
            panel.restored,
        );
        let latest = base.with_extension("take-7.mid");
        recorded([2; 32], 80).save(&latest).unwrap();
        assert_eq!(
            panel.restore(project.original()).unwrap_err(),
            "Этот дубль записан для другой композиции"
        );
        assert_eq!(panel.take.as_ref().unwrap().smf().unwrap(), bytes);
        assert_eq!(
            (
                panel.step,
                panel.elapsed,
                panel.matched,
                panel.saved,
                panel.restored
            ),
            state
        );
        std::fs::write(&latest, b"damaged take").unwrap();
        assert!(panel.restore(project.original()).is_err());
        assert_eq!(panel.take.as_ref().unwrap().smf().unwrap(), bytes);
        assert_eq!(
            (
                panel.step,
                panel.elapsed,
                panel.matched,
                panel.saved,
                panel.restored
            ),
            state
        );
        assert!(panel.input.is_none() && panel.player.is_none());
    }
}
