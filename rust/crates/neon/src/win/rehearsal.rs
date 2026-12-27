//! Explicit local MIDI sessions. Device confirmation is separate from the
//! take. No background listener, output MIDI device, or keyboard injection.
use super::*;
use crate::midi_in::{self, Event, Input, Port};
use pianino_midi::{Song, project_file, take::Take};
use pianino_neon::{rehearsal_monitor, rehearsal_take};
use pianino_preview::RATE;
use std::time::{Duration, Instant};
const TIMER: usize = 3;
const COUNT: Duration = Duration::from_secs(3);
const MAX_TIME: u64 = 4 * 3600 * RATE as u64;
// Read-only --ci diagnostics have their own message. The legacy shared
// 0x8153 channel reserves 80..99 for the Sound panel.
pub(super) const CI_METRIC: u32 = 0x81b0;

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
    pub focus: Option<usize>,
    pub comparison_duration: u64,
    pub elapsed: u64,
    pub matched: usize,
    pub expected: usize,
    pub monitor_state: rehearsal_monitor::Monitor,
    devices: Vec<Port>,
    input: Option<Input>,
    driver: Option<Instant>,
    origin: Option<Instant>,
    player: Option<Player>,
    pub(super) path: PathBuf,
    sha: [u8; 32],
    test: bool,
    discard: bool,
    revision: u64,
    comparison_second: u64,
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
    pub(crate) fn accessibility_revision(&self) -> u64 {
        self.revision
    }

    fn advance_ui(&mut self) {
        self.revision = self.revision.wrapping_add(1).max(1);
    }

    fn ui_state(&self) -> (usize, bool, bool, usize, bool) {
        (
            self.step,
            self.verified,
            self.count != 0,
            self.listening,
            self.paused,
        )
    }

    pub(crate) fn comparison_position(&self) -> u64 {
        self.player.as_ref().map_or(0, |player| player.read().1)
    }

    pub(super) fn input_active(&self) -> bool {
        self.input.is_some()
    }

    /// A monitor/count-in owns the input before a take exists. An A/B
    /// request keeps ownership while its worker opens or remains paused.
    /// Neither session may be hidden by an unrelated modal workflow.
    pub(super) fn owns_session(&self) -> bool {
        matches!(self.step, 2 | 3) || self.listening != 0
    }

    fn scan(&mut self) {
        self.port = 0;
        self.ports.clear();
        self.devices.clear();
        self.notice.clear();
        self.monitor_state.clear();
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
        self.monitor_state.clear();
        self.step = 2;
        Ok(())
    }
    fn start(&mut self) -> Result<(), String> {
        if !self.verified {
            return Err("Сначала сыграйте контрольную ноту на выбранном канале".into());
        }
        if self.origin.is_none() {
            self.monitor_state.clear();
            self.last = None;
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
        self.monitor_state.clear();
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
            if self.origin.is_some() || !self.monitor_state.accept(self.channel, data)? {
                return Ok(false);
            }
            if on {
                self.verified = true;
                self.notice.clear();
            }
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
    fn poll(&mut self) -> Result<bool, String> {
        let mut change = self.advance(Instant::now())?;
        for _ in 0..midi_in::BUFFER_EVENTS {
            let Some(input) = &mut self.input else { break };
            match input.poll()? {
                Some(Event::Started(t)) => self.driver = Some(t),
                Some(Event::Data { ms, bytes }) => change |= self.accept(ms, bytes)?,
                None => break,
            }
        }
        if let Some(p) = &self.player {
            let (state, position) = p.read();
            if self.paused != p.requested_pause() {
                self.paused = p.requested_pause();
                change = true;
            }
            if position / u64::from(RATE) != self.comparison_second {
                self.comparison_second = position / u64::from(RATE);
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
        self.comparison_duration = 0;
        self.comparison_second = 0;
    }
    fn setup(&mut self) {
        self.stop_listening();
        self.input = None;
        self.origin = None;
        self.count = 0;
        self.step = 1;
        self.last = None;
        self.monitor_state.clear();
        self.take = None;
        self.discard = false;
        self.verified = false;
        self.saved = false;
        self.restored = false;
        self.focus = None;
    }
    fn drain_input(&mut self) -> Result<(), String> {
        let Some(input) = &self.input else {
            return Ok(());
        };
        input.stop_accepting();
        if self.step != 3 {
            return Ok(());
        }
        // The queue is now closed to callbacks. Keep every already accepted
        // packet, including an unconsumed clock anchor, before sealing.
        for _ in 0..midi_in::BUFFER_EVENTS + 2 {
            match self.input.as_mut().unwrap().poll()? {
                Some(Event::Started(at)) => self.driver = Some(at),
                Some(Event::Data { ms, bytes }) => {
                    self.accept(ms, bytes)?;
                }
                None => return Ok(()),
            }
        }
        Err("Не удалось завершить очередь MIDI".into())
    }

    fn finish(&mut self, song: &Song, mut reason: Option<String>) {
        if let Err(error) = self.drain_input() {
            reason.get_or_insert(error);
        }
        self.input = None;
        self.monitor_state.clear();
        self.verified = false;
        self.count = 0;
        let origin = self.origin.take();
        let Some(take) = self.take.as_mut() else {
            self.last = None;
            self.step = 1;
            self.notice = reason.unwrap_or_default();
            return;
        };
        if let Some(start) = origin {
            self.elapsed = self.elapsed.max(frames(start.elapsed())).min(MAX_TIME);
        }
        take.finish(self.elapsed, reason.is_some());
        self.matched = matched(song, take);
        self.step = 4;
        self.notice = reason.unwrap_or_default();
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
        let file = rehearsal_take::next_path(&self.path)?;
        t.save(&file)?;
        self.saved = true;
        self.notice = format!(
            "Сохранено  {}",
            file.file_name().unwrap_or_default().to_string_lossy()
        );
        Ok(())
    }
    fn restore_ready(&self) -> Result<(), String> {
        if !matches!(self.step, 1 | 4) || self.origin.is_some() || self.input.is_some() {
            return Err("Завершите запись перед выбором сохранённого дубля".into());
        }
        if self.unsaved() {
            return Err("Сначала сохраните дубль или отмените его".into());
        }
        if self.listening != 0 {
            // A system picker takes focus. Keep the normal focus-loss Stop
            // rather than silently stopping/resuming an A/B Player on Cancel.
            return Err("Остановите прослушивание перед выбором дубля".into());
        }
        Ok(())
    }
    fn request_restore(&mut self) -> Result<(), String> {
        // Discard requires consecutive Back/Escape commands. An intervening
        // file request, including its refusal, cannot confirm an earlier one.
        self.discard = false;
        self.restore_ready()
    }
    fn restore(&mut self, song: &Song, path: Option<&Path>) -> Result<(), String> {
        let Some(path) = path else { return Ok(()) };
        self.restore_ready()?;
        // Decode before touching the previous take or comparison transport.
        // Cancel, a missing file, and a foreign/corrupt recording retain them.
        let take = rehearsal_take::read(path, self.sha)?;
        let matches = matched(song, &take);
        self.stop_listening();
        self.matched = matches;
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
        self.advance_ui();
        Ok(())
    }
    fn listen(
        &mut self,
        mode: usize,
        song: &Song,
        bank: &std::sync::Arc<Bank>,
        volume: u8,
    ) -> Result<(), String> {
        self.listen_options(mode, song, bank, volume, self.dynamics, self.sustain)
    }

    fn audition_option(
        &mut self,
        dynamics: bool,
        sustain: bool,
        song: &Song,
        bank: &std::sync::Arc<Bank>,
        volume: u8,
    ) -> Result<(), String> {
        // A comparison option changes the projection, never the recorded
        // events. Prepare it before committing either the setting or owner.
        if self.listening != 0 {
            self.listen_options(self.listening, song, bank, volume, dynamics, sustain)?;
        }
        self.dynamics = dynamics;
        self.sustain = sustain;
        Ok(())
    }

    fn listen_options(
        &mut self,
        mode: usize,
        song: &Song,
        bank: &std::sync::Arc<Bank>,
        volume: u8,
        dynamics: bool,
        sustain: bool,
    ) -> Result<(), String> {
        if !matches!(mode, 1 | 2) {
            return Err("Выберите оригинал или дубль".into());
        }
        let recorded = self
            .take
            .as_ref()
            .ok_or("Нет дубля")?
            .song(dynamics, sustain)?;
        if mode == 2 && recorded.notes.is_empty() {
            return Err("Нет нот для прослушивания".into());
        }
        // Both sides use the source's absolute 44.1 kHz timeline. Keep the
        // longer side, including its release tail, as silence on the shorter
        // side so an A/B switch never jumps back when a take ends early.
        let source_duration = Preview::prepare(song, bank)?.status().duration;
        let take_duration = if recorded.notes.is_empty() {
            self.take.as_ref().map_or(0, Take::duration_frames)
        } else {
            Preview::prepare(&recorded, bank)?.status().duration
        };
        // Turning the pedal off can shorten the take. Retain the active
        // comparison horizon, including a cursor already inside that tail.
        // Explicit Stop ends this horizon; the next audition starts fresh.
        let duration = source_duration
            .max(take_duration)
            .max(self.comparison_duration);
        let selected = if mode == 1 { song.clone() } else { recorded };
        let mut player = Player::new(selected, bank.clone(), self.test, duration, None)?;
        player.set_volume(volume);
        // Preparation may fail or take time. Read the previous owner only
        // after it succeeds, and stop it only after the new cue is validated.
        let (position, paused) = self.player.as_ref().map_or((0, false), |previous| {
            let paused = previous.requested_pause();
            let (phase, frame) = previous.read();
            if matches!(phase, Phase::Opening | Phase::Playing | Phase::Paused) {
                (frame, paused)
            } else {
                (0, false)
            }
        });
        player.cue(position)?;
        self.stop_listening();
        player.start_at(position, paused)?;
        self.player = Some(player);
        self.listening = mode;
        self.paused = paused;
        self.comparison_duration = duration;
        Ok(())
    }
}

fn schedule(hwnd: Handle, p: &mut Panel, song: &Song) {
    // SAFETY: this timer belongs to the current window only. Playback and
    // MIDI timestamps both come from their own clocks, not timer frequency.
    unsafe {
        if p.step == 3
            || (p.step == 2 && (p.input.is_some() || p.origin.is_some()))
            || p.listening != 0
        {
            if SetTimer(hwnd, TIMER, 16, 0) == 0 {
                p.stop_listening();
                let msg = "Не удалось включить таймер MIDI".to_owned();
                if p.step == 4 {
                    p.notice = msg;
                } else {
                    p.finish(song, Some(msg));
                }
            }
        } else {
            KillTimer(hwnd, TIMER);
        }
    }
}
pub(super) fn tick(hwnd: Handle, app: &mut App) {
    let p = &mut app.midi;
    let song = app.book.project.original();
    let before = p.ui_state();
    match p.poll() {
        Ok(false) => return,
        Err(e) => p.finish(song, Some(e)),
        _ => {}
    }
    if before != p.ui_state() {
        p.advance_ui();
    }
    if !matches!(p.step, 2 | 3) {
        schedule(hwnd, p, song);
    }
    invalidate(hwnd);
}

pub(super) fn interrupt(hwnd: Handle, app: &mut App, why: &str) {
    let p = &mut app.midi;
    let before = p.ui_state();
    p.stop_listening();
    let song = app.book.project.original();
    if matches!(p.step, 2 | 3) {
        p.finish(song, Some(why.into()));
    }
    if before != p.ui_state() {
        p.advance_ui();
    }
    schedule(hwnd, p, song);
    invalidate(hwnd);
}

pub(super) fn guard_close(hwnd: Handle, app: &mut App) -> bool {
    interrupt(hwnd, app, "Запись остановлена при закрытии");
    if app.midi.unsaved() && !app.ci {
        app.midi.notice = format!(
            "{}     ·     Esc дважды   Отказаться",
            app.keys.caption(sc::MIDI, 0x53, "Сохранить дубль")
        );
        return true;
    }
    false
}

pub(super) fn available(app: &App) -> bool {
    !app.book.is_home()
        && source::available(app)
        && !app.book.open
        && !app.calibration.active()
        && app.pressed.is_none()
        && app.midi.step == 0
        && !(app.player.midi_output().is_some() && app.player.read().0.busy())
}

pub(super) fn open(hwnd: Handle, app: &mut App) {
    if app.player.midi_output().is_some() && app.player.read().0.busy() {
        app.hud_error = Some("Остановите MIDI-выход перед приёмом с клавиатуры".into());
        invalidate(hwnd);
        return;
    }
    if !available(app) {
        return;
    }
    let m = &mut app.midi;
    m.setup();
    m.advance_ui();
    m.scan();
    m.sha = project_file::sha256(app.book.project.bytes());
    m.expected = app.book.project.original().notes.len();
    app.hover = None;
    app.shifts = 0;
    app.layer.hide();
    invalidate(hwnd);
}

fn command_inner(
    p: &mut Panel,
    key: usize,
    song: &Song,
    bank: &std::sync::Arc<Bank>,
    volume: u8,
) -> Result<(), String> {
    let abandon = std::mem::take(&mut p.discard);
    p.notice.clear();
    p.advance_ui();
    p.focus = Some(key);
    match (p.step, key) {
        (1, 27) => p.step = 0,
        (1, 0x74) => p.scan(),
        (1, 0x25 | 0x27) if !p.ports.is_empty() => {
            let n = p.ports.len();
            p.port = (p.port + if key == 0x27 { 1 } else { n - 1 }) % n;
        }
        (1, 0x26 | 0x28) => p.channel = (p.channel + if key == 0x26 { 1 } else { 16 }) % 17,
        (1 | 4, 0x44 | 0x50) => {
            let dynamics = p.dynamics ^ (key == 0x44);
            let sustain = p.sustain ^ (key == 0x50);
            p.audition_option(dynamics, sustain, song, bank, volume)?;
        }
        (1, 13) => p.monitor()?,
        (2, 13) => p.start()?,
        (2, 27 | 0x73) => p.setup(),
        (3, 0x73 | 27) => p.finish(song, None),
        (4, 0x41 | 0x42) => p.listen(if key == 0x41 { 1 } else { 2 }, song, bank, volume)?,
        (4, sc::PAUSE) => {
            if let Some(player) = &mut p.player {
                player.action(1);
                p.paused = player.requested_pause();
            }
        }
        (4, sc::STOP) => p.stop_listening(),
        (4, 0x53) => p.save()?,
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

pub(super) fn keyboard(hwnd: Handle, app: &mut App, key: usize, backwards: bool) {
    if key == 9 {
        let controls: Vec<_> = app_layout(hwnd, app)
            .accessible_rehearsal(app)
            .into_iter()
            .filter_map(|(key, _, _, enabled)| enabled.then_some(key))
            .collect();
        if !controls.is_empty() {
            let index = app
                .midi
                .focus
                .and_then(|key| controls.iter().position(|k| *k == key));
            let next = index.map_or(if backwards { controls.len() - 1 } else { 0 }, |at| {
                (at + if backwards { controls.len() - 1 } else { 1 }) % controls.len()
            });
            app.midi.focus = Some(controls[next]);
        }
        invalidate(hwnd);
        return;
    }
    let key = if key == 13 {
        app.midi
            .focus
            .filter(|focused| {
                app_layout(hwnd, app)
                    .accessible_rehearsal(app)
                    .iter()
                    .any(|(key, _, _, enabled)| key == focused && *enabled)
            })
            .unwrap_or(key)
    } else {
        key
    };
    command(hwnd, app, key);
}

pub(super) fn command(hwnd: Handle, app: &mut App, key: usize) {
    if matches!(app.midi.step, 1 | 4) && key == 0x52 {
        let result = app.midi.request_restore().and_then(|()| {
            let path = document::pick_take(hwnd, app.ci, &app.midi.path)?;
            if path.is_some() && project_file::sha256(app.book.project.bytes()) != app.midi.sha {
                return Err("Исходная композиция изменилась. Откройте репетицию снова".into());
            }
            app.midi
                .restore(app.book.project.original(), path.as_deref())
        });
        if let Err(error) = result {
            app.midi.notice = error;
        }
        schedule(hwnd, &mut app.midi, app.book.project.original());
        invalidate(hwnd);
        return;
    }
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
    invalidate(hwnd);
    if p.step == 0 {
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
    let before = p.ui_state();
    let ok = match p.accept(ms as u32, [a, b, c]) {
        Ok(ok) => ok,
        Err(why) => {
            interrupt(hwnd, app, &why);
            false
        }
    };
    if before != app.midi.ui_state() {
        app.midi.advance_ui();
    }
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
            77 => isize::from(!self.notice.is_empty()),
            // Read-only --ci content check, not an alternate restore path.
            78 => take.and_then(|take| take.smf().ok()).map_or(0, |bytes| {
                i64::from_le_bytes(project_file::sha256(&bytes)[..8].try_into().unwrap()) as isize
            }),
            79 => i64::from_le_bytes(
                project_file::sha256(self.notice.as_bytes())[..8]
                    .try_into()
                    .unwrap(),
            ) as isize,
            80 => self.comparison_position() as isize,
            81 => self.comparison_duration as isize,
            82 => self.player.as_ref().is_some_and(Player::requested_pause) as isize,
            83 => self.monitor_state.pedal().map_or(-1, isize::from),
            84 => (0..128)
                .filter(|&pitch| self.monitor_state.held(pitch))
                .count() as isize,
            85 => (0..128)
                .filter(|&pitch| self.monitor_state.sounding(pitch))
                .count() as isize,
            _ => -1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    struct Directory(PathBuf);
    impl Directory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "pianino-rehearsal-selection-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn recorded(hash: [u8; 32], pitch: u8) -> Take {
        let mut take = Take::start(hash, 7, 1).unwrap();
        take.push(7, 4410, [0x90, pitch, 79]).unwrap();
        take.push(7, 8820, [0xb0, 64, 127]).unwrap();
        take.finish(13230, true);
        take
    }

    fn bank() -> std::sync::Arc<Bank> {
        let mut bytes = b"PNPIANO1".to_vec();
        bytes.extend(44_100_i32.to_le_bytes());
        bytes.extend(66_i32.to_le_bytes());
        bytes.extend(0.6_f64.to_le_bytes());
        for (low, high) in [(1, 80), (81, 127)] {
            for region in 0..33_i32 {
                let first = 21 + region * 88 / 33;
                let last = 20 + (region + 1) * 88 / 33;
                for n in [first, last, first, low, high, -1, -1, 2] {
                    bytes.extend(n.to_le_bytes());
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
    fn monitor_and_count_in_keep_ownership_until_stop_cancels_pending_recording() {
        let source = include_bytes!("../../../../fixtures/neon-etude.mid");
        let song = pianino_midi::parse(source).unwrap();
        let bank = bank();
        for count_in in [false, true] {
            let mut panel = Panel {
                step: 1,
                channel: 3,
                test: true,
                ..Panel::default()
            };
            panel.scan();
            assert!(!panel.owns_session());
            command_inner(&mut panel, 13, &song, &bank, 65).unwrap();
            assert!(panel.owns_session());
            assert!(panel.accept(0, [0x92, 60, 83]).unwrap());
            assert!(panel.accept(1, [0xb2, 64, 127]).unwrap());
            assert!(panel.verified && panel.take.is_none());
            if count_in {
                command_inner(&mut panel, 13, &song, &bank, 65).unwrap();
                assert_eq!(panel.count, 3);
                assert!(panel.origin.is_some() && panel.take.is_none());
            }
            assert!(panel.owns_session());
            let after_count_in = panel.origin.unwrap_or_else(Instant::now) + COUNT;
            command_inner(&mut panel, sc::STOP, &song, &bank, 65).unwrap();
            assert!(!panel.owns_session());
            assert_eq!((panel.step, panel.count), (1, 0));
            assert!(panel.input.is_none() && panel.origin.is_none() && panel.take.is_none());
            assert!(!panel.verified && panel.last.is_none());
            assert_eq!(panel.monitor_state.pedal(), None);
            assert!(!panel.monitor_state.held(60) && !panel.monitor_state.sounding(60));
            // A timer queued before Stop must not arm a hidden recording.
            assert!(!panel.advance(after_count_in).unwrap());
            assert_eq!(panel.step, 1);
            assert!(panel.take.is_none());
        }
    }

    #[test]
    fn recording_and_ready_or_pending_ab_own_the_session_until_stop() {
        let source = include_bytes!("../../../../fixtures/neon-etude.mid");
        let song = pianino_midi::parse(source).unwrap();
        let bank = bank();
        let mut panel = Panel {
            step: 1,
            test: true,
            sha: project_file::sha256(source),
            ..Panel::default()
        };
        panel.scan();
        command_inner(&mut panel, 13, &song, &bank, 65).unwrap();
        panel.accept(0, [0x90, 60, 83]).unwrap();
        command_inner(&mut panel, 13, &song, &bank, 65).unwrap();
        panel.advance(panel.origin.unwrap()).unwrap();
        assert!(panel.owns_session());
        assert_eq!(panel.step, 3);
        panel.accept(0, [0x90, 64, 91]).unwrap();
        panel.accept(100, [0x80, 64, 31]).unwrap();
        command_inner(&mut panel, sc::STOP, &song, &bank, 65).unwrap();
        assert!(!panel.owns_session());
        assert_eq!(panel.step, 4);
        let take = panel.take.as_ref().unwrap();
        assert!(!take.interrupted() && !take.recording());
        assert_eq!(take.attacks(), 1);
        let bytes = take.smf().unwrap();
        for mode in [1, 2] {
            for paused in [false, true] {
                panel.player = Some(crate::runtime::idle_player_fixture());
                panel.listening = mode;
                assert_eq!(panel.player.as_ref().unwrap().read().0, Phase::Ready);
                assert!(panel.owns_session());
                panel
                    .player
                    .as_mut()
                    .unwrap()
                    .start_at(12345, paused)
                    .unwrap();
                let player = panel.player.as_ref().unwrap();
                assert_eq!(player.read().0, Phase::Opening);
                assert_eq!(player.requested_pause(), paused);
                assert!(panel.owns_session());
                command_inner(&mut panel, sc::STOP, &song, &bank, 65).unwrap();
                assert!(!panel.owns_session());
                assert!(panel.player.is_none());
                assert_eq!(panel.comparison_position(), 0);
                assert_eq!(panel.take.as_ref().unwrap().smf().unwrap(), bytes);
            }
        }
        panel.saved = true;
        assert!(!panel.owns_session());
    }

    #[test]
    fn rejected_comparison_preserves_the_pending_pause_and_recorded_material() {
        let source = include_bytes!("../../../../fixtures/neon-etude.mid");
        let mut song = pianino_midi::parse(source).unwrap();
        let hash = project_file::sha256(source);
        let take = recorded(hash, 60);
        let bytes = take.smf().unwrap();
        let mut previous = crate::runtime::idle_player_fixture();
        previous.start_at(12_345, true).unwrap();
        let before = previous.read();
        let mut panel = Panel {
            step: 4,
            take: Some(take),
            player: Some(previous),
            listening: 2,
            paused: true,
            saved: true,
            comparison_duration: 441_000,
            ..Panel::default()
        };
        song.notes.clear();
        assert!(panel.listen(1, &song, &bank(), 65).is_err());
        let previous = panel.player.as_ref().unwrap();
        assert_eq!(previous.read(), before);
        assert!(previous.requested_pause());
        assert_eq!(panel.take.as_ref().unwrap().smf().unwrap(), bytes);
        assert_eq!(panel.listening, 2);
        assert!(panel.paused && panel.saved);
        assert_eq!(panel.comparison_duration, 441_000);
    }

    #[test]
    fn shorter_take_keeps_the_source_timeline_and_paused_ab_position() {
        let source = include_bytes!("../../../../fixtures/neon-etude.mid");
        let song = pianino_midi::parse(source).unwrap();
        let hash = project_file::sha256(source);
        let take = recorded(hash, 60);
        let original_take = take.smf().unwrap();
        let bank = bank();
        let source_duration = Preview::prepare(&song, &bank).unwrap().status().duration;
        let take_duration = Preview::prepare(&take.song(true, true).unwrap(), &bank)
            .unwrap()
            .status()
            .duration;
        assert!(source_duration > take_duration);
        let position = take_duration + 441;
        let mut previous = crate::runtime::idle_player_fixture();
        previous.start_at(position, true).unwrap();
        let mut panel = Panel {
            step: 4,
            take: Some(take),
            player: Some(previous),
            listening: 1,
            paused: true,
            saved: true,
            dynamics: true,
            sustain: true,
            test: true,
            ..Panel::default()
        };
        for mode in [2, 1, 2] {
            panel.listen(mode, &song, &bank, 41).unwrap();
            let player = panel.player.as_ref().unwrap();
            let until = Instant::now() + Duration::from_secs(5);
            while player.read().0 == Phase::Opening && Instant::now() < until {
                std::thread::yield_now();
            }
            assert_eq!(player.read(), (Phase::Paused, position));
            assert!(player.requested_pause());
            assert_eq!(player.volume(), 41);
            assert_eq!(panel.listening, mode);
            assert!(panel.owns_session());
            assert_eq!(panel.comparison_duration, source_duration);
            assert_eq!(panel.take.as_ref().unwrap().smf().unwrap(), original_take);
        }
        panel.stop_listening();
        assert!(!panel.owns_session());
        assert_eq!(panel.comparison_position(), 0);
        assert!(panel.player.is_none());
    }

    #[test]
    fn audition_options_keep_the_paused_cursor_even_after_the_pedal_tail_shortens() {
        let source = include_bytes!("../../../../fixtures/neon-etude.mid");
        let song = pianino_midi::parse(source).unwrap();
        let bank = bank();
        let source_duration = Preview::prepare(&song, &bank).unwrap().status().duration;
        let mut take = Take::start(project_file::sha256(source), 7, 1).unwrap();
        take.push(7, 0, [0x90, 60, 79]).unwrap();
        take.push(7, 441, [0xb0, 64, 127]).unwrap();
        take.push(7, 882, [0x80, 60, 31]).unwrap();
        take.finish(source_duration + 3 * u64::from(RATE), false);
        let bytes = take.smf().unwrap();
        let duration = Preview::prepare(&take.song(true, true).unwrap(), &bank)
            .unwrap()
            .status()
            .duration;
        let short_duration = Preview::prepare(&take.song(true, false).unwrap(), &bank)
            .unwrap()
            .status()
            .duration;
        // The MIDI End-of-Track preserves the full recorded timeline with
        // either pedal option. Only the sustained note's release tail is
        // shorter here; place the paused cursor strictly inside that tail.
        assert!(source_duration < short_duration && short_duration + 1 < duration);
        let cursor = short_duration + (duration - short_duration) / 2;
        assert!(short_duration < cursor && cursor < duration);
        let mut previous = Player::new(song.clone(), bank.clone(), true, duration, None).unwrap();
        previous.start_at(cursor, true).unwrap();
        let mut panel = Panel {
            step: 4,
            take: Some(take),
            player: Some(previous),
            listening: 2,
            paused: true,
            saved: true,
            dynamics: true,
            sustain: true,
            comparison_duration: duration,
            test: true,
            ..Panel::default()
        };
        for (key, dynamics, sustain) in [
            (0x50, true, false),
            (0x44, false, false),
            (0x50, false, true),
            (0x44, true, true),
        ] {
            command_inner(&mut panel, key, &song, &bank, 41).unwrap();
            let player = panel.player.as_ref().unwrap();
            let until = Instant::now() + Duration::from_secs(5);
            while player.read().0 == Phase::Opening && Instant::now() < until {
                std::thread::yield_now();
            }
            assert_eq!(player.read(), (Phase::Paused, cursor));
            assert_eq!(player.volume(), 41);
            assert!(player.requested_pause() && panel.paused && panel.saved);
            assert_eq!(panel.listening, 2);
            assert_eq!((panel.dynamics, panel.sustain), (dynamics, sustain));
            assert_eq!(panel.comparison_duration, duration);
            assert_eq!(panel.take.as_ref().unwrap().smf().unwrap(), bytes);
        }
        panel.stop_listening();
        command_inner(&mut panel, 0x50, &song, &bank, 41).unwrap();
        panel.listen(2, &song, &bank, 41).unwrap();
        assert_eq!(
            panel.comparison_duration,
            source_duration.max(short_duration)
        );
        assert!(!panel.paused);
    }

    #[test]
    fn refused_audition_option_keeps_the_setting_take_and_previous_comparison() {
        let source = include_bytes!("../../../../fixtures/neon-etude.mid");
        let mut song = pianino_midi::parse(source).unwrap();
        song.notes.clear();
        let take = recorded(project_file::sha256(source), 60);
        let bytes = take.smf().unwrap();
        let mut previous = crate::runtime::idle_player_fixture();
        previous.start_at(12345, true).unwrap();
        let before = previous.read();
        let mut panel = Panel {
            step: 4,
            take: Some(take),
            player: Some(previous),
            listening: 1,
            paused: true,
            saved: true,
            dynamics: true,
            sustain: true,
            comparison_duration: 441_000,
            ..Panel::default()
        };
        for key in [0x44, 0x50] {
            assert!(command_inner(&mut panel, key, &song, &bank(), 65).is_err());
            let player = panel.player.as_ref().unwrap();
            assert_eq!(player.read(), before);
            assert!(player.requested_pause());
            assert!(panel.dynamics && panel.sustain && panel.paused && panel.saved);
            assert_eq!(panel.listening, 1);
            assert_eq!(panel.comparison_duration, 441_000);
            assert_eq!(panel.take.as_ref().unwrap().smf().unwrap(), bytes);
        }
    }

    #[test]
    fn audition_options_in_setup_do_not_start_input_or_audio() {
        let source = include_bytes!("../../../../fixtures/neon-etude.mid");
        let song = pianino_midi::parse(source).unwrap();
        let mut panel = Panel {
            step: 1,
            dynamics: true,
            sustain: true,
            ..Panel::default()
        };
        for key in [0x44, 0x50] {
            command_inner(&mut panel, key, &song, &bank(), 65).unwrap();
            assert!(panel.input.is_none() && panel.player.is_none() && panel.take.is_none());
            assert_eq!(panel.listening, 0);
            assert_eq!(panel.step, 1);
        }
        assert!(!panel.dynamics && !panel.sustain);
    }

    #[test]
    fn cancel_and_invalid_selection_preserve_the_previous_take_and_player() {
        let dir = Directory::new();
        let source = include_bytes!("../../../../fixtures/neon-etude.mid");
        let song = pianino_midi::parse(source).unwrap();
        let hash = project_file::sha256(source);
        let take = recorded(hash, 60);
        let bytes = take.smf().unwrap();
        let mut player = crate::runtime::idle_player_fixture();
        player.cue(12345).unwrap();
        player.set_volume(41);
        player.rehearse = true;
        let mut panel = Panel {
            step: 4,
            take: Some(take),
            player: Some(player),
            saved: true,
            restored: true,
            elapsed: 13230,
            matched: 1,
            sha: hash,
            notice: "Previous retained result".into(),
            ..Panel::default()
        };
        let state = |panel: &Panel| {
            let player = panel.player.as_ref().unwrap();
            (
                panel.take.as_ref().unwrap().smf().unwrap(),
                player.read(),
                player.volume(),
                player.rehearse,
                panel.elapsed,
                panel.matched,
                panel.step,
                panel.saved,
                panel.restored,
                panel.notice.clone(),
            )
        };
        let before = state(&panel);
        panel.restore(&song, None).unwrap();
        assert_eq!(state(&panel), before);

        let selected = dir.0.join("Выбранный дубль.mid");
        for raw in [
            b"corrupt take".to_vec(),
            recorded([9; 32], 62).smf().unwrap(),
        ] {
            std::fs::write(&selected, &raw).unwrap();
            assert!(panel.restore(&song, Some(&selected)).is_err());
            assert_eq!(state(&panel), before);
            assert_eq!(std::fs::read(&selected).unwrap(), raw);
        }
        std::fs::remove_file(&selected).unwrap();
        assert!(panel.restore(&song, Some(&selected)).is_err());
        assert_eq!(state(&panel), before);
        assert_eq!(panel.take.as_ref().unwrap().smf().unwrap(), bytes);
    }

    #[test]
    fn explicit_take_open_refuses_unsaved_recording_or_active_comparison() {
        let source = include_bytes!("../../../../fixtures/neon-etude.mid");
        let hash = project_file::sha256(source);
        let mut panel = Panel {
            step: 4,
            take: Some(recorded(hash, 60)),
            sha: hash,
            ..Panel::default()
        };
        let bytes = panel.take.as_ref().unwrap().smf().unwrap();
        assert!(
            panel
                .restore_ready()
                .unwrap_err()
                .contains("Сначала сохраните")
        );
        panel.saved = true;
        panel.listening = 2;
        panel.player = Some(crate::runtime::idle_player_fixture());
        let previous = panel.player.as_ref().unwrap().read();
        assert!(
            panel
                .restore_ready()
                .unwrap_err()
                .contains("Остановите прослушивание")
        );
        assert_eq!(panel.player.as_ref().unwrap().read(), previous);
        assert_eq!(panel.take.as_ref().unwrap().smf().unwrap(), bytes);
        assert_eq!(panel.listening, 2);
        panel.listening = 0;
        panel.restore_ready().unwrap();
        panel.step = 3;
        assert!(
            panel
                .restore_ready()
                .unwrap_err()
                .contains("Завершите запись")
        );
    }

    #[test]
    fn refused_file_request_cancels_a_previous_discard_confirmation() {
        let source = include_bytes!("../../../../fixtures/neon-etude.mid");
        let song = pianino_midi::parse(source).unwrap();
        let take = recorded(project_file::sha256(source), 60);
        let bytes = take.smf().unwrap();
        let mut panel = Panel {
            step: 4,
            take: Some(take),
            discard: true,
            ..Panel::default()
        };
        assert!(panel.request_restore().is_err());
        assert!(!panel.discard);
        command_inner(&mut panel, 27, &song, &bank(), 65).unwrap();
        assert_eq!(panel.step, 4);
        assert!(panel.discard);
        assert_eq!(panel.take.as_ref().unwrap().smf().unwrap(), bytes);
        assert!(panel.notice.contains("Ещё раз Esc"));
    }

    #[test]
    fn selected_older_take_replaces_only_the_comparison_after_successful_decode() {
        let dir = Directory::new();
        let source = include_bytes!("../../../../fixtures/neon-etude.mid");
        let song = pianino_midi::parse(source).unwrap();
        let hash = project_file::sha256(source);
        let path = dir.0.join("Перенесённый старый дубль.midi");
        let older = recorded(hash, 60);
        older.save(&path).unwrap();
        let expected = older.smf().unwrap();
        let mut panel = Panel {
            step: 4,
            take: Some(recorded(hash, 67)),
            saved: true,
            sha: hash,
            ..Panel::default()
        };
        panel.restore(&song, Some(&path)).unwrap();
        assert_eq!(panel.take.as_ref().unwrap().smf().unwrap(), expected);
        assert!(panel.saved && panel.restored);
        assert_eq!(panel.listening, 0);
        assert!(panel.player.is_none() && panel.input.is_none());
        assert_eq!(panel.elapsed, older.duration_frames());
        assert_eq!(panel.step, 4);
        assert_eq!(std::fs::read(path).unwrap(), expected);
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
    fn pedal_verification_cannot_authorize_recording_or_leak_into_the_take() {
        let mut panel = Panel {
            step: 2,
            channel: 3,
            test: true,
            ..Panel::default()
        };
        assert!(!panel.accept(0, [0x91, 60, 80]).unwrap());
        assert!(!panel.accept(0, [0xb1, 64, 127]).unwrap());
        assert!(panel.accept(0, [0xb2, 64, 63]).unwrap());
        assert_eq!(panel.monitor_state.pedal(), Some(false));
        assert!(panel.accept(0, [0xb2, 64, 64]).unwrap());
        assert_eq!(panel.monitor_state.pedal(), Some(true));
        assert!(!panel.verified && panel.take.is_none());
        assert!(panel.start().is_err());
        assert!(panel.accept(0, [0x92, 60, 80]).unwrap());
        assert!(panel.verified && panel.monitor_state.held(60));
        assert_eq!(panel.last, Some((60, 80, 3)));
        assert!(panel.accept(1, [0x92, 60, 0]).unwrap());
        assert!(!panel.monitor_state.held(60) && panel.monitor_state.sounding(60));
        assert!(panel.take.is_none());
        panel.start().unwrap();
        assert_eq!(panel.monitor_state.pedal(), None);
        assert!(!panel.monitor_state.sounding(60));
        assert_eq!(panel.last, None);
        assert!(!panel.accept(2, [0x92, 67, 83]).unwrap());
        panel.advance(panel.origin.unwrap()).unwrap();
        let take = panel.take.as_ref().unwrap();
        assert_eq!(take.attacks(), 0);
        assert!(take.events().is_empty() && !take.pedal());
        assert!(!panel.accept(10, [0x82, 60, 31]).unwrap());
        assert!(panel.accept(10, [0x92, 64, 91]).unwrap());
        let take = panel.take.as_ref().unwrap();
        assert_eq!(take.events().len(), 1);
        assert_eq!(take.events()[0].data, [0x92, 64, 91]);
        assert!(!take.pedal());
    }

    #[test]
    fn disconnect_and_another_same_named_input_require_fresh_note_and_pedal_state() {
        let source = include_bytes!("../../../../fixtures/neon-etude.mid");
        let song = pianino_midi::parse(source).unwrap();
        let mut panel = Panel {
            test: true,
            ..Panel::default()
        };
        panel.scan();
        assert_eq!(panel.ports.len(), 2);
        assert_eq!(panel.ports[0], panel.ports[1]);
        panel.monitor().unwrap();
        panel.accept(0, [0x90, 60, 80]).unwrap();
        panel.accept(1, [0xb0, 64, 127]).unwrap();
        panel.accept(2, [0x80, 60, 31]).unwrap();
        assert!(panel.verified && panel.monitor_state.sounding(60));
        panel.finish(&song, Some("MIDI-вход отключён".into()));
        assert_eq!(panel.step, 1);
        assert_eq!(panel.last, None);
        assert!(!panel.verified && panel.take.is_none());
        assert_eq!(panel.monitor_state.pedal(), None);
        assert!(!panel.monitor_state.sounding(60));
        assert!(panel.start().is_err());
        command_inner(&mut panel, 0x27, &song, &bank(), 65).unwrap();
        assert_eq!(panel.port, 1);
        panel.monitor().unwrap();
        assert!(!panel.verified && panel.last.is_none());
        assert!(!panel.accept(0, [0x80, 60, 31]).unwrap());
        assert!(panel.start().is_err());
        panel.accept(0, [0x90, 67, 83]).unwrap();
        assert!(panel.verified);
        panel.setup();
        assert!(panel.input.is_none() && panel.take.is_none());
        assert!(!panel.verified && panel.last.is_none());
        assert_eq!(panel.monitor_state.pedal(), None);
        assert!(!panel.monitor_state.sounding(67));
    }

    #[test]
    fn focus_interruption_keeps_the_complete_accepted_midi_prefix_before_release() {
        let source = include_bytes!("../../../../fixtures/neon-etude.mid");
        let song = pianino_midi::parse(source).unwrap();
        let anchor = Instant::now() - Duration::from_secs(1);
        let packets = [
            (50, [0x92, 60, 83]),
            (50, [0x92, 64, 79]),
            (200, [0xb2, 64, 127]),
            (400, [0x82, 60, 31]),
        ];
        let mut panel = Panel {
            step: 3,
            channel: 3,
            port: 1,
            origin: Some(anchor),
            input: Some(midi_in::queued_input_fixture(anchor, &packets, false)),
            take: Some(Take::start(project_file::sha256(source), 1, 4).unwrap()),
            ..Panel::default()
        };
        panel.finish(&song, Some("Окно потеряло фокус".into()));
        let take = panel.take.as_ref().unwrap();
        let actual: Vec<_> = take.events().iter().filter(|e| !e.synthetic).collect();
        assert_eq!(actual.len(), packets.len());
        for (event, (ms, data)) in actual.into_iter().zip(packets) {
            assert_eq!(event.frame, frames(Duration::from_millis(u64::from(ms))));
            assert_eq!(event.data, data);
        }
        assert_eq!(take.attacks(), 2);
        assert!(take.interrupted());
        assert!(!take.recording() && !take.held(60) && !take.held(64) && !take.pedal());
        assert!(panel.input.is_none());
        assert_eq!(panel.step, 4);
        assert_eq!(panel.notice, "Окно потеряло фокус");
    }

    #[test]
    fn normal_stop_drains_the_full_queue_and_does_not_hide_an_existing_disconnect() {
        let source = include_bytes!("../../../../fixtures/neon-etude.mid");
        let song = pianino_midi::parse(source).unwrap();
        let anchor = Instant::now() - Duration::from_secs(3);
        let packets: Vec<_> = (0..midi_in::BUFFER_EVENTS)
            .map(|index| {
                (
                    index as u32,
                    if index % 2 == 0 {
                        [0x90, 60, 83]
                    } else {
                        [0x80, 60, 31]
                    },
                )
            })
            .collect();
        for disconnected in [false, true] {
            let mut panel = Panel {
                step: 3,
                origin: Some(anchor),
                input: Some(midi_in::queued_input_fixture(
                    anchor,
                    &packets,
                    disconnected,
                )),
                take: Some(Take::start(project_file::sha256(source), 0, 1).unwrap()),
                ..Panel::default()
            };
            command_inner(&mut panel, 0x73, &song, &bank(), 65).unwrap();
            let take = panel.take.as_ref().unwrap();
            assert_eq!(take.events().len(), packets.len());
            assert_eq!(take.attacks(), midi_in::BUFFER_EVENTS / 2);
            assert_eq!(take.interrupted(), disconnected);
            assert_eq!(
                panel.notice,
                if disconnected {
                    "MIDI-вход отключён"
                } else {
                    ""
                }
            );
            assert!(panel.input.is_none());
            assert_eq!(panel.step, 4);
        }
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
}
