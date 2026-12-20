//! Explicit local MIDI sessions. Device confirmation is separate from the
//! take. No background listener, output MIDI device, or keyboard injection.
use super::*;
use crate::midi_in::{self, Event, Input, Port};
use pianino_midi::{Song, project_file, take::Take};
use pianino_preview::RATE;
use std::time::{Duration, Instant};
const TIMER: usize = 3;
const COUNT: Duration = Duration::from_secs(3);
const MAX_TIME: u64 = 4 * 3600 * RATE as u64;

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
}
fn frames(d: Duration) -> u64 {
    ((d.as_micros() * u128::from(RATE) + 500_000) / 1_000_000).min(u128::from(u64::MAX)) as u64
}
fn path_for(base: &Path, number: u32) -> PathBuf {
    if number == 1 {
        base.with_extension("take.mid")
    } else {
        base.with_extension(format!("take-{number}.mid"))
    }
}
fn latest(base: &Path) -> u32 {
    (1..=999)
        .take_while(|&n| path_for(base, n).exists())
        .last()
        .unwrap_or(0)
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
    fn poll(&mut self) -> Result<bool, String> {
        let mut change = self.advance(Instant::now())?;
        for _ in 0..2048 {
            let Some(input) = &mut self.input else { break };
            match input.poll()? {
                Some(Event::Started(t)) => self.driver = Some(t),
                Some(Event::Data { ms, bytes }) => change |= self.accept(ms, bytes)?,
                None => break,
            }
        }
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
        self.input = None;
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
        self.input = None;
        self.verified = false;
        self.count = 0;
        let origin = self.origin.take();
        let Some(take) = self.take.as_mut() else {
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
        let n = latest(&self.path) + 1;
        if n > 999 {
            return Err("Нет свободного имени для дубля".into());
        }
        let file = path_for(&self.path, n);
        t.save(&file)?;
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
        let n = latest(&self.path);
        if n == 0 {
            return Err("Рядом с композицией нет сохранённого дубля".into());
        }
        let path = path_for(&self.path, n);
        let take = Take::decode(&read_file(&path, pianino_midi::MAX_FILE_BYTES)?, self.sha)?;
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
    match p.poll() {
        Ok(false) => return,
        Err(e) => p.finish(song, Some(e)),
        _ => {}
    }
    if !matches!(p.step, 2 | 3) {
        schedule(hwnd, p, song);
    }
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

pub(super) fn open(hwnd: Handle, app: &mut App) {
    if app.player.midi_output().is_some() && app.player.read().0.busy() {
        app.hud_error = Some("Остановите MIDI-выход перед приёмом с клавиатуры".into());
        invalidate(hwnd);
        return;
    }
    if !source::available(app) || app.book.open || app.calibration.active() || app.pressed.is_some()
    {
        return;
    }
    let m = &mut app.midi;
    m.setup();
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
    match (p.step, key) {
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
mod tests {
    use super::*;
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
}
