//! The UI never owns COM objects. Shutdown briefly waits for worker cleanup.
use crate::hud::CountIn;
use pianino_midi::Song;
use pianino_output::{Output, Sink, StartGate, State};
use pianino_preview::{
    BankSelection, Preview, RATE, Tone, bank::Bank, live, scaled_frame, valid_queue_speed,
};
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{
        AtomicBool, AtomicU8, AtomicU64,
        Ordering::{AcqRel, Acquire, Release},
    },
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
mod midi;
pub(crate) mod output_route;
#[cfg(windows)]
pub use midi::MidiTarget;
pub use output_route::Route;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[repr(u8)]
pub enum Phase {
    Ready,
    Opening,
    Playing,
    Paused,
    Stopped,
    Finished,
    Error,
    Stopping,
    CountIn,
    CountPaused,
}
impl Phase {
    pub fn busy(self) -> bool {
        matches!(
            self,
            Self::Opening
                | Self::Playing
                | Self::Paused
                | Self::Stopping
                | Self::CountIn
                | Self::CountPaused
        )
    }
}

struct Run {
    id: u64,
    // Only Studio playback exposes an absolute source position. Queue and
    // audition callers already account for their own anchors.
    studio_origin: u64,
    snapshot: AtomicU64,
    toggles: AtomicU64,
    applied: AtomicU64,
    output: OnceLock<(String, u32)>,
    output_summary: OnceLock<String>,
    error: OnceLock<String>,
    #[cfg(any(windows, test))]
    trace: OnceLock<Arc<midi::Trace>>,
    manual_end: Option<Arc<live::ManualEnd>>,
    repeat: bool,
    bounds: Range<u64>,
    // Bit zero authorizes another completion publication. Stop clears it in
    // the same atomic word as the count, so a late worker cannot increment
    // the visible count after Stop returns. Upper bits count drained passes.
    progress: AtomicU64,
}
impl Run {
    fn new(id: u64, studio_origin: u64) -> Self {
        Self {
            id,
            studio_origin,
            snapshot: AtomicU64::new(Phase::Opening as u64),
            toggles: AtomicU64::new(0),
            applied: AtomicU64::new(0),
            output: OnceLock::new(),
            output_summary: OnceLock::new(),
            error: OnceLock::new(),
            #[cfg(any(windows, test))]
            trace: OnceLock::new(),
            manual_end: None,
            repeat: false,
            bounds: 0..0,
            progress: AtomicU64::new(1),
        }
    }

    fn publish(&self, phase: Phase, frame: u64) {
        self.snapshot.store((frame << 8) | phase as u64, Release);
    }

    fn disarm(&self) {
        self.progress.fetch_and(!1, AcqRel);
    }

    fn complete_pass(&self) -> bool {
        self.progress
            .fetch_update(AcqRel, Acquire, |old| {
                (old & 1 != 0).then(|| {
                    let completed = (old >> 1).saturating_add(1).min(u64::MAX >> 1);
                    (completed << 1) | u64::from(self.repeat)
                })
            })
            .is_ok()
    }
    fn read(&self) -> (Phase, u64) {
        let word = self.snapshot.load(Acquire);
        let phase = match word as u8 {
            0 => Phase::Ready,
            1 => Phase::Opening,
            2 => Phase::Playing,
            3 => Phase::Paused,
            4 => Phase::Stopped,
            5 => Phase::Finished,
            7 => Phase::Stopping,
            _ => Phase::Error,
        };
        let elapsed = word >> 8;
        let position = match phase {
            Phase::Opening | Phase::Playing | Phase::Paused | Phase::Finished => {
                self.studio_origin + elapsed
            }
            _ => elapsed,
        };
        (phase, position)
    }
}

/// The configured switch is separate from the last captured playback run.
/// Bounds are original 44.1 kHz source frames, with an exclusive end. A new
/// explicit Start changes run_id; successful repeats only advance completed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RepeatSnapshot {
    pub enabled: bool,
    pub run_id: u64,
    pub completed: u64,
    pub armed: bool,
    pub start: u64,
    pub end: u64,
}

/// Immutable request. A later toggle must not affect an opening device.
#[derive(Clone, Copy)]
struct Sound {
    tone: Tone,
    bank: BankSelection,
    gain: f32,
    anchor: u64,
}
impl Default for Sound {
    fn default() -> Self {
        Self {
            tone: Tone::Classic,
            bank: BankSelection::Requested,
            gain: 1.,
            anchor: 0,
        }
    }
}

// Commands capture the selected endpoint and buffer policy on the owner thread. An explicit
// (possibly disconnected) endpoint must never silently resolve to default.
thread_local! {
    static SESSION_OUTPUT: RefCell<Route> = const { RefCell::new(Route {
        endpoint: None, profile: pianino_output::latency::BufferProfile::Stable,
    }) };
}

pub fn selected_output() -> Option<String> {
    SESSION_OUTPUT.with_borrow(|route| route.endpoint.clone())
}

pub fn selected_route() -> Route {
    SESSION_OUTPUT.with_borrow(Clone::clone)
}

pub fn select_route(route: Route) {
    SESSION_OUTPUT.set(route);
}

struct Job {
    route: Route,
    #[cfg(windows)]
    midi_output: Option<MidiTarget>,
    sound: Sound,
    length: u64,
    run: Arc<Run>,
    speed: u8,
    queue: bool,
    monitor: Option<live::Receiver>,
    range: Option<Range<u64>>,
}

/// Only commands arriving before a device is opened use this slot. A newer
/// request replaces a cancelled one regardless of how long the old open takes.
/// The mixer never acquires this lock.
#[derive(Default)]
struct Mailbox {
    pending: Mutex<Option<Job>>,
    closing: AtomicBool,
}
impl Mailbox {
    fn request(&self, run: Job) {
        let mut slot = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        *slot = Some(run);
    }

    fn take(&self) -> Option<Job> {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }
}

pub struct Player {
    pub audition_output: Option<Route>,
    #[cfg(windows)]
    midi_output: Option<MidiTarget>,
    #[cfg(windows)]
    simulation: bool,
    sound: Sound,
    studio_cue: u64,
    pub rehearse: bool,
    manual: bool,
    count: Option<CountIn>,
    assigned: Option<Vec<bool>>,
    duration: u64,
    range: Option<Range<u64>>,
    speed: u8,
    queue: bool,
    repeat: bool,
    input: Option<live::Input>,
    idle: Phase,
    gate: Arc<StartGate>,
    run: Option<Arc<Run>>,
    worker: Option<JoinHandle<()>>,
    mailbox: Arc<Mailbox>,
    volume: Arc<AtomicU8>,
}

impl Player {
    pub fn new(
        song: Song,
        bank: Arc<Bank>,
        simulation: bool,
        duration: u64,
        assigned: Option<Vec<bool>>,
    ) -> Result<Self, String> {
        if assigned
            .as_ref()
            .is_some_and(|a| a.len() != song.notes.len())
        {
            return Err("Размер партии не совпадает с MIDI".into());
        }
        let mailbox = Arc::new(Mailbox::default());
        let requests = mailbox.clone();
        let gate = Arc::new(StartGate::default());
        let volume = Arc::new(AtomicU8::new(65));
        let check = gate.clone();
        let level = volume.clone();
        let handle = thread::Builder::new()
            .name("Neon audio".into())
            .spawn(move || {
                while !requests.closing.load(Acquire) {
                    let Some(Job {
                        route,
                        #[cfg(windows)]
                        midi_output,
                        sound,
                        length,
                        run,
                        speed,
                        queue,
                        monitor,
                        range,
                    }) = requests.take()
                    else {
                        thread::park();
                        continue;
                    };
                    if !check.is_current(run.id) {
                        run.disarm();
                        run.publish(Phase::Stopped, 0);
                        continue;
                    }
                    #[cfg(windows)]
                    if let Some(target) = midi_output {
                        let result = midi::play(
                            &song,
                            &target,
                            speed,
                            sound.anchor,
                            &run,
                            &check,
                            &level,
                            simulation,
                        );
                        run.disarm();
                        if let Err(error) = result {
                            let _ = run.error.set(error);
                            run.publish(Phase::Error, 0);
                        } else if !check.is_current(run.id) {
                            run.publish(Phase::Stopped, 0);
                        }
                        continue;
                    }
                    let full = range.is_none();
                    let prepared = if let Some(end) = &run.manual_end {
                        monitor
                            .ok_or("missing live input")
                            .and_then(|rx| Preview::manual(&bank, rx, end.clone(), sound.tone))
                    } else {
                        if queue {
                            Preview::prepare_queue_selected_bank(
                                &song, &bank, speed, sound.tone, sound.bank,
                            )
                        } else {
                            Preview::prepare_selected_bank(
                                &song, &bank, speed, monitor, range, sound.tone, sound.bank,
                            )
                        }
                        .and_then(|mut preview| {
                            if full {
                                preview.pad_to(scaled_frame(length, speed))?;
                            }
                            if sound.anchor >= preview.status().duration {
                                return Err("invalid audition position");
                            }
                            Ok(preview)
                        })
                    };
                    let result = prepared
                        .map_err(|error| {
                            (sound.bank == BankSelection::Requested)
                                .then(|| pianino_preview::bank_issue(&song))
                                .flatten()
                                .map_or_else(|| error.to_string(), |issue| issue.to_string())
                        })
                        .and_then(|mut preview| {
                            preview.set_gain(sound.gain);
                            preview.protect_peaks();
                            if !check.is_current(run.id) {
                                return Ok(());
                            }
                            if simulation {
                                drive(
                                    preview,
                                    sound.anchor,
                                    TimedSink::new(),
                                    &run,
                                    &check,
                                    &level,
                                )
                            } else {
                                #[cfg(windows)]
                                {
                                    let opened = output_route::open_stereo(&route);
                                    if !check.is_current(run.id) {
                                        return Ok(());
                                    }
                                    let stream = opened?;
                                    // Publish from the actual stream before Playing. A
                                    // different device never inherits an old correction.
                                    let _ = run.output.set(stream.profile_key());
                                    let _ = run.output_summary.set(stream.buffer_summary());
                                    drive(preview, sound.anchor, stream, &run, &check, &level)
                                }
                                #[cfg(not(windows))]
                                {
                                    let _ = route;
                                    Err("Native audio output requires Windows".into())
                                }
                            }
                        });
                    // A failure to flush an active stream is observable even
                    // after cancellation. A previous run never owns the new UI.
                    run.disarm();
                    if let Err(error) = result {
                        let _ = run.error.set(error);
                        run.publish(Phase::Error, 0);
                    } else if !check.is_current(run.id) {
                        run.publish(Phase::Stopped, 0);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            audition_output: None,
            #[cfg(windows)]
            midi_output: None,
            #[cfg(windows)]
            simulation,
            sound: Sound::default(),
            studio_cue: 0,
            assigned,
            duration,
            range: None,
            speed: 100,
            queue: false,
            repeat: false,
            input: None,
            rehearse: false,
            manual: false,
            count: None,
            idle: Phase::Ready,
            worker: Some(handle),
            mailbox,
            gate,
            volume,
            run: None,
        })
    }

    pub fn output_key(&self) -> Option<&(String, u32)> {
        self.run.as_ref()?.output.get()
    }

    pub fn output_summary(&self) -> Option<&str> {
        self.run.as_ref()?.output_summary.get().map(String::as_str)
    }

    pub fn error(&self) -> Option<&str> {
        self.run.as_ref()?.error.get().map(String::as_str)
    }

    #[cfg(windows)]
    pub fn midi_output(&self) -> Option<&MidiTarget> {
        self.midi_output.as_ref()
    }

    #[cfg(windows)]
    pub fn set_midi_output(&mut self, target: Option<MidiTarget>) -> Result<(), &'static str> {
        if self.read().0.busy()
            || self.assigned.is_some()
            || self.manual
            || self.queue
            || self.range.is_some()
            || self.rehearse
            || self.audition_output.is_some()
        {
            return Err("Остановите обычное воспроизведение перед выбором MIDI-выхода");
        }
        if let Some(value) = &target {
            if value.source_port > 127
                || !value.port.stable_identity()
                || value.channels.mask() & !value.port.available_channels() != 0
                || value.port.is_diagnostic() != self.simulation
            {
                return Err("Выбранный MIDI-выход или его каналы недоступны");
            }
        }
        self.midi_output = target;
        Ok(())
    }

    #[cfg(windows)]
    pub(crate) fn midi_probe(&self, command: usize, index: usize) -> isize {
        if !self.simulation {
            return -1;
        }
        self.run
            .as_ref()
            .and_then(|run| run.trace.get())
            .map_or(-1, |trace| trace.metric(command, index))
    }

    /// Repeat ordinary local listening, including a captured audition range.
    /// Count-in belongs to the explicit Start, not to each subsequent pass.
    /// An already cancelled opening may be replaced without waiting for its
    /// worker; this changes only the configuration for the next generation.
    pub fn set_repeat(&mut self, enabled: bool) -> Result<(), &'static str> {
        let phase = self.read().0;
        let cancelled = phase == Phase::Stopping
            && self
                .run
                .as_ref()
                .is_some_and(|r| !self.gate.is_current(r.id));
        if phase.busy() && !cancelled {
            return Err("Сначала остановите прослушивание");
        }
        if self.queue || self.manual || self.assigned.is_some() || self.speed != 100 {
            return Err("Повтор доступен только для прослушивания в студии");
        }
        let bounds = self.repeat_bounds();
        if enabled && bounds.start >= bounds.end {
            return Err("Нет участка для повторного прослушивания");
        }
        self.repeat = enabled;
        Ok(())
    }

    fn repeat_bounds(&self) -> Range<u64> {
        if self.queue || self.manual || self.assigned.is_some() || self.speed != 100 {
            return 0..0;
        }
        match &self.range {
            Some(range) => range.start.saturating_add(self.sound.anchor)..range.end,
            None => self.studio_cue.max(self.sound.anchor)..self.duration,
        }
    }

    /// enabled is the next-Start configuration. The remaining fields describe
    /// the last Run, even after Stop; armed becomes false as soon as its gate
    /// is cancelled. Before enqueue (also during count-in), run_id is zero and
    /// bounds describe the pending configuration. Unsupported playback modes
    /// report empty bounds. No read starts an output.
    pub fn repeat_snapshot(&self) -> RepeatSnapshot {
        if let Some(run) = &self.run
            && self.count.is_none()
        {
            let phase = run.read().0;
            let progress = run.progress.load(Acquire);
            return RepeatSnapshot {
                enabled: self.repeat,
                run_id: run.id,
                completed: progress >> 1,
                armed: run.repeat
                    && progress & 1 != 0
                    && matches!(phase, Phase::Opening | Phase::Playing | Phase::Paused)
                    && !self.worker.as_ref().is_some_and(JoinHandle::is_finished)
                    && self.gate.is_current(run.id),
                start: run.bounds.start,
                end: run.bounds.end,
            };
        }
        let bounds = self.repeat_bounds();
        RepeatSnapshot {
            enabled: self.repeat,
            run_id: 0,
            completed: 0,
            armed: false,
            start: bounds.start,
            end: bounds.end,
        }
    }

    /// Studio returns its absolute cursor. A queue, excerpt or A/B comparison
    /// reports only frames played since its own cue at the configured speed.
    pub fn read(&self) -> (Phase, u64) {
        if let Some(c) = &self.count {
            return (
                if c.paused() {
                    Phase::CountPaused
                } else {
                    Phase::CountIn
                },
                self.studio_cue,
            );
        }
        let Some(run) = &self.run else {
            return (self.idle, self.studio_cue);
        };
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            return (Phase::Error, 0);
        }
        let (phase, frame) = run.read();
        if !self.gate.is_current(run.id) {
            if phase.busy() {
                return (Phase::Stopping, frame);
            }
            if phase == Phase::Finished {
                return (Phase::Stopped, 0);
            }
        }
        (phase, frame)
    }

    /// A UI snapshot can be stale even if a new toggle has already been
    /// consumed. Load its acknowledgement before rechecking the phase.
    pub fn needs_poll(&self, phase: Phase) -> bool {
        if phase == Phase::Paused {
            return self.run.as_ref().is_some_and(|r| {
                r.applied.load(Acquire) != r.toggles.load(Acquire) || self.read().0 != Phase::Paused
            });
        }
        phase.busy() && phase != Phase::CountPaused
    }

    pub fn set_sound(&mut self, tone: Tone, gain: f32, anchor: u64, length: u64) {
        self.sound = Sound {
            tone,
            gain,
            anchor,
            bank: self.sound.bank,
        };
        self.duration = length;
        self.studio_cue = 0;
    }

    /// A temporary exercise uses the source's selected tone and loudness
    /// compensation while keeping its own range and transport position.
    pub(crate) fn sound_settings(&self) -> (Tone, f32) {
        (self.sound.tone, self.sound.gain)
    }

    /// A temporary Learning player keeps the user's current audible choice.
    /// Copy values only: its own score, range, cursor and output routing stay
    /// independent, and no worker receives a command until explicit Start.
    pub(crate) fn inherit_listening(&mut self, source: &Self) -> Result<(), &'static str> {
        if self.read().0.busy() {
            return Err("Остановите прослушивание перед изменением звучания упражнения");
        }
        let (tone, gain) = source.sound_settings();
        self.sound.tone = tone;
        self.sound.gain = gain;
        self.sound.bank = source.sound.bank;
        self.set_volume(source.volume());
        Ok(())
    }

    /// A bank substitute belongs only to this idle player. New documents
    /// create a new player with Requested, and a dispatched job owns its copy.
    pub fn set_bank_selection(&mut self, selection: BankSelection) -> Result<(), &'static str> {
        if self.read().0.busy() {
            return Err("Остановите прослушивание перед сменой банка");
        }
        self.sound.bank = selection;
        Ok(())
    }

    pub fn bank_selection(&self) -> BankSelection {
        self.sound.bank
    }

    /// Position an idle Studio document without asking the worker to open an
    /// endpoint. Only the first explicit start consumes this source frame.
    pub(crate) fn cue(&mut self, frame: u64) -> Result<(), &'static str> {
        if self.read().0 != Phase::Ready
            || self.assigned.is_some()
            || self.manual
            || self.queue
            || self.range.is_some()
            || self.sound.anchor != 0
            || self.speed != 100
        {
            return Err("Для возврата к позиции откройте партию в студии");
        }
        if frame >= self.duration {
            return Err("Позиция за пределами композиции");
        }
        self.studio_cue = frame;
        Ok(())
    }

    /// Start a fresh local comparison at its absolute source position. The
    /// requested pause is part of the first job, before any endpoint can play.
    pub(crate) fn start_at(&mut self, frame: u64, paused: bool) -> Result<(), &'static str> {
        if self.rehearse {
            return Err("Для сравнения нужен отдельный проигрыватель без отсчёта");
        }
        self.cue(frame)?;
        self.enqueue_with_pause(paused);
        self.wake();
        Ok(())
    }

    /// Read the latest user request, including a pause/resume which the audio
    /// owner has not acknowledged yet. Painted Phase alone can still be stale.
    pub(crate) fn requested_pause(&self) -> bool {
        self.run
            .as_ref()
            .is_some_and(|run| run.toggles.load(Acquire) & 1 != 0)
    }

    pub(crate) fn can_seek(&self) -> bool {
        self.duration != 0
            && self.assigned.is_none()
            && !self.manual
            && !self.queue
            && self.range.is_none()
            && self.sound.anchor == 0
            && self.speed == 100
            && self.audition_output.is_none()
            && !matches!(self.read().0, Phase::Stopping | Phase::Error)
    }

    /// The owner worker flushes the old generation before taking the new one.
    pub(crate) fn seek(&mut self, frame: u64) -> Result<(), &'static str> {
        if !self.can_seek() || frame >= self.duration {
            return Err("Перемотка недоступна в этом режиме или позиции");
        }
        let phase = self.read().0;
        self.studio_cue = frame;
        match phase {
            Phase::Opening | Phase::Playing | Phase::Paused => {
                let paused = self
                    .run
                    .as_ref()
                    .is_some_and(|r| r.toggles.load(Acquire) & 1 != 0);
                self.enqueue_with_pause(paused);
                self.wake();
            }
            Phase::CountIn | Phase::CountPaused => {}
            _ => {
                self.run = None;
                self.idle = Phase::Ready;
            }
        }
        Ok(())
    }

    /// Configure a fresh, full-song player. Both position and duration are
    /// original 44.1 kHz frames. Playback starts only on a later action(0).
    pub fn queue_start(&mut self, speed: u8, position: u64) -> Result<(), &'static str> {
        if self.read().0 != Phase::Ready
            || self.studio_cue != 0
            || self.rehearse
            || self.manual
            || self.repeat
            || self.assigned.is_some()
            || self.range.is_some()
        {
            return Err("Для очереди нужен отдельный проигрыватель");
        }
        if !valid_queue_speed(speed) {
            return Err("Выберите скорость от 50 до 150 % с шагом 5 %");
        }
        let anchor = scaled_frame(position, speed);
        if position >= self.duration || anchor >= scaled_frame(self.duration, speed) {
            return Err("Позиция за пределами композиции");
        }
        self.speed = speed;
        self.sound.anchor = anchor;
        self.queue = true;
        Ok(())
    }

    pub fn diagnostic_speed(&self) -> u8 {
        self.speed
    }

    pub fn volume(&self) -> u8 {
        self.volume.load(Acquire)
    }
    pub fn set_volume(&self, level: u8) {
        self.volume.store(level.min(100), Release);
    }

    pub fn configure(&mut self, speed: u8, assigned: Vec<bool>) -> Result<(), &'static str> {
        let phase = self.read().0;
        if (phase.busy() && phase != Phase::Stopping)
            || self.repeat
            || !matches!(speed, 50 | 70 | 85 | 100)
            || self
                .assigned
                .as_ref()
                .is_none_or(|v| v.len() != assigned.len())
        {
            return Err("Нельзя изменить партию или скорость");
        }
        self.run = None;
        self.idle = Phase::Ready;
        self.speed = speed;
        self.range = None;
        self.assigned = Some(assigned);
        self.input = None;
        Ok(())
    }

    /// A range always refers to original song frames. Never derive the next
    /// start from the current cursor or from a previous speed conversion.
    pub fn configure_range(
        &mut self,
        speed: u8,
        assigned: Vec<bool>,
        range: Option<Range<u64>>,
    ) -> Result<(), &'static str> {
        if let Some(selection) = &range {
            pianino_preview::range_duration(selection, self.duration, speed)?;
        }
        self.configure(speed, assigned)?;
        self.range = range;
        Ok(())
    }

    /// Local audition has no live mask and the excerpt has its own origin.
    pub fn audition(&mut self, range: Range<u64>) -> Result<(), &'static str> {
        if self.read().0 != Phase::Ready
            || self.studio_cue != 0
            || self.assigned.is_some()
            || self.manual
            || self.rehearse
            || self.queue
        {
            return Err("Для сравнения нужен отдельный проигрыватель");
        }
        pianino_preview::range_duration(&range, self.duration, self.speed)?;
        self.sound.anchor = 0;
        self.range = Some(range);
        Ok(())
    }

    pub fn selection_end(&self) -> Option<u64> {
        self.range.as_ref().map(|r| r.end)
    }
    pub fn selection_start(&self) -> Option<u64> {
        self.range.as_ref().map(|r| r.start)
    }
    pub fn committed(&self) -> u64 {
        self.input.as_ref().map_or(0, live::Input::committed)
    }

    /// Select an independent, live-only audio clock before the first start.
    pub fn manual(&mut self) -> Result<(), &'static str> {
        if self.read().0 != Phase::Ready
            || self.assigned.is_some()
            || self.queue
            || self.repeat
            || self.studio_cue != 0
        {
            return Err("Для ручной игры нужен отдельный проигрыватель");
        }
        self.manual = true;
        Ok(())
    }

    /// Post *after* the final note. The mixer schedules the release in the
    /// first block containing that note and the worker drains the tail.
    pub fn finish_manual(&mut self) {
        if self.accepts_input()
            && let Some(end) = self.run.as_ref().and_then(|r| r.manual_end.as_ref())
        {
            end.request();
            self.wake();
        }
    }

    pub fn accepts_input(&self) -> bool {
        self.read().0 == Phase::Playing
            && self.run.as_ref().is_some_and(|r| {
                let requested = r.toggles.load(Acquire);
                requested & 1 == 0
                    && requested == r.applied.load(Acquire)
                    && r.manual_end.as_ref().is_none_or(|end| !end.requested())
            })
    }

    pub fn reassign(&mut self, first: usize, human: &[bool]) -> bool {
        self.accepts_input()
            && self
                .input
                .as_mut()
                .is_some_and(|input| input.reassign(first, human))
    }

    pub fn note(&mut self, pitch: u8, down: bool) {
        if down && !self.accepts_input() {
            return;
        }
        if let Some(input) = &mut self.input {
            input.note(pitch, down);
        }
    }

    pub fn silence(&mut self) {
        if let Some(input) = &mut self.input {
            input.silence();
        }
    }

    /// An odd requested toggle count means paused. Setting the bit is
    /// idempotent even during a pending toggle or device initialization.
    pub fn pause_for_focus(&mut self) {
        self.silence();
        if let Some(c) = &mut self.count {
            if !c.paused() {
                c.toggle(Instant::now());
            }
        } else if let Some(run) = &self.run {
            run.toggles.fetch_or(1, AcqRel);
            self.wake();
        }
    }

    fn enqueue(&mut self) {
        self.enqueue_with_pause(false);
    }

    fn enqueue_with_pause(&mut self, paused: bool) {
        if let Some(run) = &self.run {
            run.disarm();
        }
        let bounds = self.repeat_bounds();
        let cue = std::mem::take(&mut self.studio_cue);
        let mut run = Run::new(self.gate.request(), cue);
        run.toggles.store(u64::from(paused), Release);
        run.repeat = self.repeat;
        run.bounds = bounds;
        let mut sound = self.sound;
        if cue != 0 {
            sound.anchor = cue;
        }
        // A new generation gets independent keys, cursor and initial mask.
        let mask = if self.manual {
            run.manual_end = Some(Arc::new(live::ManualEnd::default()));
            sound.anchor = 0;
            Some(&[][..])
        } else {
            self.assigned.as_deref()
        };
        let run = Arc::new(run);
        let (input, monitor) = mask.map(live::channel).unzip();
        self.input = input;
        self.mailbox.request(Job {
            route: self.audition_output.clone().unwrap_or_else(selected_route),
            #[cfg(windows)]
            midi_output: self.midi_output.clone(),
            sound,
            length: self.duration,
            run: run.clone(),
            speed: self.speed,
            queue: self.queue,
            range: self.range.clone(),
            monitor,
        });
        self.run = Some(run);
    }

    // The transport owns the single count-in shared by studio and HUD.
    // The UI timer samples elapsed time, never adds it.
    pub fn tick(&mut self, now: Instant) -> u8 {
        if let Some(c) = &self.count {
            let left = c.seconds(now);
            if left != 0 || c.paused() {
                return left.max(1);
            }
            self.count = None;
            self.enqueue();
            self.wake();
        }
        0
    }

    pub fn action(&mut self, key: usize) {
        self.command(key, Instant::now());
    }

    fn command(&mut self, key: usize, now: Instant) {
        if self.duration == 0 && !self.manual && key != 2 {
            return;
        }
        if let Some(c) = &mut self.count {
            match key {
                1 => c.toggle(now),
                2 => {
                    self.gate.cancel();
                    if let Some(run) = &self.run {
                        run.disarm();
                    }
                    self.count = None;
                    self.run = None;
                    self.studio_cue = 0;
                    self.idle = Phase::Stopped;
                }
                _ => {}
            }
            return;
        }
        let (phase, _) = self.read();
        match key {
            0 if !phase.busy() || phase == Phase::Stopping => {
                if self.rehearse {
                    self.count = Some(CountIn::start(now));
                    return;
                }
                self.enqueue();
            }
            1 if matches!(phase, Phase::Playing | Phase::Paused) => {
                self.silence();
                if let Some(run) = &self.run {
                    run.toggles.fetch_add(1, AcqRel);
                }
            }
            2 if phase == Phase::Ready && self.studio_cue != 0 => {
                self.studio_cue = 0;
                return;
            }
            2 => {
                self.silence();
                self.gate.cancel();
                if let Some(run) = &self.run {
                    run.disarm();
                }
            }
            _ => return,
        }
        self.wake();
    }

    fn wake(&self) {
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.gate.cancel();
        if let Some(run) = &self.run {
            run.disarm();
        }
        self.mailbox.closing.store(true, Release);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            // The window has already left its message loop. Give the device
            // owner a chance to reset and release COM even when paused.
            let until = Instant::now() + Duration::from_millis(350);
            while !worker.is_finished() && Instant::now() < until {
                thread::sleep(Duration::from_millis(1));
            }
            if worker.is_finished() {
                let _ = worker.join();
            }
        }
    }
}

fn drive<S: Sink>(
    preview: Preview<'_>,
    anchor: u64,
    sink: S,
    run: &Run,
    gate: &StartGate,
    volume: &AtomicU8,
) -> Result<(), String> {
    let interval = sink.poll_interval();
    drive_wait(preview, anchor, sink, run, gate, volume, |paused| {
        if paused {
            thread::park();
        } else {
            thread::park_timeout(interval);
        }
    })
}

/// The same wait boundary is used for a late open and between passes. Tests
/// control the device and UI commands here without sleeps or audio hardware.
fn wait_for_play(
    run: &Run,
    gate: &StartGate,
    frame: u64,
    wait: &mut impl FnMut(bool),
) -> Option<u64> {
    while gate.is_current(run.id) {
        let pending = run.toggles.load(Acquire);
        if pending & 1 == 0 {
            return Some(pending);
        }
        run.publish(Phase::Paused, frame);
        run.applied.store(pending, Release);
        wait(true);
    }
    None
}

fn play_requested<S: Sink>(
    out: &mut Output<'_, S>,
    anchor: u64,
    run: &Run,
    gate: &StartGate,
    wait: &mut impl FnMut(bool),
) -> Result<Option<u64>, String> {
    loop {
        let frame = out.status().position.saturating_sub(anchor);
        let Some(pending) = wait_for_play(run, gate, frame, wait) else {
            return Ok(None);
        };
        let started = if run.repeat {
            out.play_guarded_while(gate, run.id, || run.toggles.load(Acquire) == pending)?
        } else {
            out.play_guarded(gate, run.id)?
        };
        if started {
            return Ok(Some(pending));
        }
        if !gate.is_current(run.id) {
            return Ok(None);
        }
        // Pause changed while starting. The output kept either the pre-start
        // cue or (if the endpoint already started) its played cursor and queued
        // suffix. Only an explicit resume can supply a new even token.
    }
}

fn drive_wait<S: Sink>(
    preview: Preview<'_>,
    anchor: u64,
    sink: S,
    run: &Run,
    gate: &StartGate,
    volume: &AtomicU8,
    mut wait: impl FnMut(bool),
) -> Result<(), String> {
    let mut out = Output::new(preview, sink)?;
    out.set_volume(volume.load(Acquire))?;
    if anchor != 0 {
        out.cue(anchor)?;
    }
    // Focus can be lost before WASAPI has opened. In that case never
    // start the endpoint, even briefly, until an explicit resume.
    let Some(mut toggles) = play_requested(&mut out, anchor, run, gate, &mut wait)? else {
        return out.stop();
    };
    while gate.is_current(run.id) {
        out.set_volume(volume.load(Acquire))?;
        let mut pending = run.toggles.load(Acquire);
        // There is no remaining step to resume after the final chord.
        // Focus loss during its short tail flushes the queue immediately.
        let played = out.status().position;
        if run
            .manual_end
            .as_ref()
            .is_some_and(|end| end.drained(played) || (pending & 1 != 0 && end.requested()))
        {
            out.stop()?;
            run.publish(Phase::Finished, played);
            return Ok(());
        }
        // Coalesce paired commands that arrived before the next device poll.
        if (toggles ^ pending) & 1 != 0 && gate.is_current(run.id) {
            if out.status().state == State::Playing {
                out.pause_session()?;
            } else {
                let Some(acknowledged) = play_requested(&mut out, anchor, run, gate, &mut wait)?
                else {
                    break;
                };
                pending = acknowledged;
            }
        }
        toggles = pending;
        if !gate.is_current(run.id) {
            break;
        }
        let done = out.pump_guarded(gate, run.id)?;
        if !gate.is_current(run.id) {
            break;
        }
        if done {
            // A pass exists only after the full PCM tail drained and reset
            // succeeded. Stop, a failed reset and a replaced generation never
            // arrive here. The immutable run owns all subsequent passes.
            if !run.complete_pass() {
                break;
            }
            if run.repeat {
                out.recue_finished(anchor)?;
                let Some(pending) = play_requested(&mut out, anchor, run, gate, &mut wait)? else {
                    break;
                };
                toggles = pending;
                run.publish(Phase::Playing, 0);
                run.applied.store(toggles, Release);
                continue;
            }
        }
        let s = out.status();
        let phase = match s.state {
            State::Playing => Phase::Playing,
            State::Paused => Phase::Paused,
            State::Finished => Phase::Finished,
            _ => return Err("invalid transport state".into()),
        };
        run.publish(phase, s.position.saturating_sub(anchor));
        run.applied.store(toggles, Release);
        if done {
            return Ok(());
        }
        wait(phase == Phase::Paused);
    }
    out.stop()
}

// Used only by --ci. The normal program never silently switches to a simulated device.
struct TimedSink {
    frames: Cell<usize>,
    start: Cell<Option<Instant>>,
    accounted: Cell<u64>,
}
impl TimedSink {
    fn new() -> Self {
        Self {
            frames: Cell::new(0),
            start: Cell::new(None),
            accounted: Cell::new(0),
        }
    }
}
impl Sink for TimedSink {
    fn capacity(&self) -> usize {
        2048
    }
    fn padding(&self) -> Result<usize, String> {
        if let Some(start) = self.start.get() {
            let now = (start.elapsed().as_nanos() * u128::from(RATE) / 1_000_000_000) as u64;
            let delta = now.saturating_sub(self.accounted.replace(now));
            self.frames
                .set(self.frames.get().saturating_sub(delta as usize));
        }
        Ok(self.frames.get())
    }
    fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
        let n = self.frames.get() + pcm.len();
        if n > self.capacity() {
            return Err("queue overflow".into());
        }
        self.frames.set(n);
        Ok(())
    }
    fn start(&mut self) -> Result<(), String> {
        self.accounted.set(0);
        self.start.set(Some(Instant::now()));
        Ok(())
    }
    fn pause(&mut self) -> Result<(), String> {
        self.padding()?;
        self.start.set(None);
        Ok(())
    }
    fn reset(&mut self) -> Result<(), String> {
        self.frames.set(0);
        self.start.set(None);
        Ok(())
    }
}

#[cfg(test)]
mod repeat_tests;

#[cfg(test)]
pub(crate) fn idle_player_fixture() -> Player {
    tests::fixture()
}

#[cfg(test)]
pub(crate) fn training_player_fixture(duration: u64, assigned: Vec<bool>) -> Player {
    // Training opens a player with an existing part mask. Keep that real
    // constructor contract while leaving the fixture's worker unscheduled.
    let mut player = tests::fixture();
    player.duration = duration;
    player.assigned = Some(assigned);
    player
}

#[cfg(test)]
pub(crate) struct TrainingRunFixture(Job);

#[cfg(test)]
impl TrainingRunFixture {
    pub(crate) fn publish(&self, phase: Phase, frame: u64) {
        self.0.run.publish(phase, frame);
    }
}

#[cfg(test)]
pub(crate) fn training_run_fixture(player: &mut Player) -> TrainingRunFixture {
    assert!(
        player.worker.is_none(),
        "only the unscheduled test player is controlled"
    );
    player.action(0);
    TrainingRunFixture(player.mailbox.take().expect("actual dispatched player job"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A controllable, not-yet-scheduled worker makes the affected
    /// interleavings deterministic without sleeps or a sound device.
    pub(super) fn fixture() -> Player {
        Player {
            audition_output: None,
            #[cfg(windows)]
            midi_output: None,
            #[cfg(windows)]
            simulation: true,
            sound: Sound::default(),
            studio_cue: 0,
            assigned: None,
            duration: 10 * u64::from(RATE),
            range: None,
            speed: 100,
            queue: false,
            repeat: false,
            input: None,
            gate: Arc::new(StartGate::new()),
            run: None,
            rehearse: false,
            manual: false,
            count: None,
            idle: Phase::Ready,
            worker: None,
            mailbox: Arc::new(Mailbox::default()),
            volume: Arc::new(AtomicU8::new(65)),
        }
    }

    #[test]
    fn explicit_bank_choice_is_idle_local_and_captured_without_starting_playback() {
        let mut player = fixture();
        assert_eq!(player.bank_selection(), BankSelection::Requested);
        player.set_bank_selection(BankSelection::Builtin).unwrap();
        player.set_sound(Tone::Expressive, 0.8, 0, player.duration);
        assert_eq!(player.bank_selection(), BankSelection::Builtin);
        assert!(player.run.is_none() && player.mailbox.take().is_none());
        player.action(0);
        let job = player.mailbox.take().unwrap();
        assert_eq!(job.sound.bank, BankSelection::Builtin);
        assert!(player.set_bank_selection(BankSelection::Requested).is_err());
        assert_eq!(job.sound.bank, BankSelection::Builtin);
        assert_eq!(fixture().bank_selection(), BankSelection::Requested);
    }

    #[test]
    fn temporary_learning_inherits_audible_choices_without_source_or_transport_authority() {
        let mut source = fixture();
        source.set_sound(Tone::Expressive, 0.73, 0, source.duration);
        source.set_bank_selection(BankSelection::Builtin).unwrap();
        source.set_volume(28);
        source.rehearse = true;
        source.cue(123_456).unwrap();
        let source_position = source.read();
        let source_route = Route {
            endpoint: Some("source-audition".into()),
            profile: pianino_output::latency::BufferProfile::Stable,
        };
        source.audition_output = Some(source_route.clone());

        let mut exercise = fixture();
        exercise.duration = 987_654;
        exercise.assigned = Some(vec![true, false]);
        exercise
            .configure_range(70, vec![true, false], Some(2_000..80_000))
            .unwrap();
        exercise.sound.anchor = 2_000;
        let exercise_route = Route {
            endpoint: Some("exercise-audition".into()),
            profile: pianino_output::latency::BufferProfile::LowLatency,
        };
        exercise.audition_output = Some(exercise_route.clone());
        exercise.inherit_listening(&source).unwrap();

        assert_eq!(exercise.sound_settings(), (Tone::Expressive, 0.73));
        assert_eq!(exercise.bank_selection(), BankSelection::Builtin);
        assert_eq!(exercise.volume(), 28);
        assert_eq!(exercise.duration, 987_654);
        assert_eq!(exercise.range, Some(2_000..80_000));
        assert_eq!(exercise.sound.anchor, 2_000);
        assert_eq!(exercise.speed, 70);
        assert_eq!(exercise.assigned, Some(vec![true, false]));
        assert_eq!(exercise.read(), (Phase::Ready, 0));
        assert!(!exercise.rehearse, "count-in belongs to the new exercise");
        assert_eq!(exercise.audition_output, Some(exercise_route.clone()));
        assert!(exercise.run.is_none() && exercise.mailbox.take().is_none());
        assert_eq!(source.read(), source_position);
        assert!(source.rehearse);
        assert_eq!(source.audition_output, Some(source_route));
        assert!(source.run.is_none() && source.mailbox.take().is_none());

        // The first dispatched job owns the admitted values. Changing a
        // different listening session later cannot relabel its actual audio.
        exercise.action(0);
        let job = exercise.mailbox.take().unwrap();
        source.set_sound(Tone::Classic, 1., 0, source.duration);
        source.set_bank_selection(BankSelection::Requested).unwrap();
        source.set_volume(90);
        assert_eq!(job.sound.tone, Tone::Expressive);
        assert_eq!(job.sound.gain, 0.73);
        assert_eq!(job.sound.bank, BankSelection::Builtin);
        assert_eq!(job.route, exercise_route);
        assert_eq!(exercise.volume(), 28, "the volume atomics are not shared");
        assert!(exercise.inherit_listening(&source).is_err());
        assert_eq!(exercise.sound_settings(), (Tone::Expressive, 0.73));
        assert_eq!(exercise.bank_selection(), BankSelection::Builtin);
        assert_eq!(exercise.volume(), 28);
    }

    #[test]
    fn endpoint_selection_is_captured_before_open_and_audition_is_private() {
        use pianino_output::latency::BufferProfile;
        let first = Route {
            endpoint: Some("A".into()),
            profile: BufferProfile::LowLatency,
        };
        select_route(first.clone());
        let mut p = fixture();
        p.action(0);
        let later = Route {
            endpoint: Some("B".into()),
            profile: BufferProfile::Stable,
        };
        select_route(later.clone());
        assert_eq!(p.mailbox.take().unwrap().route, first);
        let mut preview = fixture();
        preview.audition_output = Some(Route::default());
        preview.action(0);
        assert_eq!(preview.mailbox.take().unwrap().route, Route::default());
        assert_eq!(selected_route(), later);
        select_route(Route::default());
    }

    #[test]
    fn studio_seek_replaces_pending_work_without_unpausing_or_starting_idle() {
        let mut p = fixture();
        let (first, later, last) = (1_000, 5_000, 10_000);
        p.seek(first).unwrap();
        assert_eq!(p.read(), (Phase::Ready, first));
        assert!(p.mailbox.take().is_none());
        p.action(0);
        let original = p.mailbox.take().unwrap();
        original.run.publish(Phase::Playing, 10);
        p.action(1); // The pending pause must survive even before the next worker poll.
        p.seek(later).unwrap();
        let paused = p.mailbox.take().unwrap();
        assert_eq!(paused.sound.anchor, later);
        assert_eq!(paused.run.toggles.load(Acquire), 1);
        assert!(!p.gate.is_current(original.run.id));
        paused.run.publish(Phase::Paused, 0);
        assert_eq!(p.read(), (Phase::Paused, later));
        p.action(1); // The opposite race: a resume has been requested but not painted.
        p.seek(last).unwrap();
        let playing = p.mailbox.take().unwrap();
        assert_eq!(playing.sound.anchor, last);
        assert_eq!(playing.run.toggles.load(Acquire), 0);
        assert!(!p.gate.is_current(paused.run.id));
        assert!(p.seek(p.duration).is_err());
        playing.run.publish(Phase::Finished, p.duration - last);
        p.seek(0).unwrap();
        assert_eq!(p.read(), (Phase::Ready, 0));
        assert!(p.mailbox.take().is_none());
    }

    #[test]
    fn comparison_start_carries_position_and_pause_before_the_worker_can_play() {
        let mut previous = fixture();
        previous.start_at(4_410, false).unwrap();
        let original = previous.mailbox.take().unwrap();
        original.run.publish(Phase::Playing, 441);
        previous.action(1);
        assert_eq!(previous.read(), (Phase::Playing, 4_851));
        assert!(previous.requested_pause());

        let mut next = fixture();
        next.start_at(previous.read().1, previous.requested_pause())
            .unwrap();
        let paused = next.mailbox.take().unwrap();
        assert_eq!(paused.sound.anchor, 4_851);
        assert_eq!(paused.run.studio_origin, 4_851);
        assert_eq!(paused.run.toggles.load(Acquire), 1);
        paused.run.publish(Phase::Paused, 0);
        assert_eq!(next.read(), (Phase::Paused, 4_851));

        next.action(1);
        assert_eq!(next.read().0, Phase::Paused);
        assert!(!next.requested_pause());
        let mut resumed = fixture();
        resumed
            .start_at(next.read().1, next.requested_pause())
            .unwrap();
        let playing = resumed.mailbox.take().unwrap();
        assert_eq!(playing.sound.anchor, 4_851);
        assert_eq!(playing.run.toggles.load(Acquire), 0);
        assert!(resumed.start_at(0, true).is_err());
        assert!(resumed.mailbox.take().is_none());

        let mut invalid = fixture();
        assert!(invalid.start_at(invalid.duration, true).is_err());
        assert_eq!(invalid.read(), (Phase::Ready, 0));
        assert!(invalid.mailbox.take().is_none());
        invalid.rehearse = true;
        assert!(invalid.start_at(0, false).is_err());
        assert!(invalid.mailbox.take().is_none());
    }

    #[test]
    fn studio_cue_stays_silent_until_play_and_is_consumed_only_once() {
        let mut p = fixture();
        let at = 141_561;
        p.set_sound(Tone::Expressive, 0.75, 0, p.duration);
        p.cue(at).unwrap();
        p.action(1);
        p.pause_for_focus();
        assert_eq!(p.read(), (Phase::Ready, at));
        assert!(p.run.is_none() && p.mailbox.take().is_none());
        assert!(!p.needs_poll(Phase::Ready) && !p.accepts_input());

        p.action(0);
        let job = p.mailbox.take().unwrap();
        assert_eq!(p.read(), (Phase::Opening, at));
        assert_eq!(job.sound.anchor, at);
        assert_eq!((job.sound.tone, job.sound.gain), (Tone::Expressive, 0.75));
        assert!(job.monitor.is_none() && job.range.is_none() && !job.queue);
        assert!(p.cue(0).is_err());
        job.run.publish(Phase::Playing, 100);
        assert_eq!(p.read(), (Phase::Playing, at + 100));
        p.action(1);
        job.run.publish(Phase::Paused, 120);
        p.action(0);
        assert_eq!(p.read(), (Phase::Paused, at + 120));
        assert!(p.mailbox.take().is_none());
        p.action(1);
        job.run.publish(Phase::Playing, 130);
        assert_eq!(p.read(), (Phase::Playing, at + 130));
        job.run.publish(Phase::Finished, p.duration - at);
        assert_eq!(p.read(), (Phase::Finished, p.duration));
        p.action(0);
        assert_eq!(p.read(), (Phase::Opening, 0));
        assert_eq!(p.mailbox.take().unwrap().sound.anchor, 0);
    }

    #[test]
    fn studio_stop_discards_the_cue_before_play_during_count_in_and_in_flight() {
        let mut p = fixture();
        let at = 44_100;
        p.cue(at).unwrap();
        p.action(2);
        assert_eq!(p.read(), (Phase::Ready, 0));
        assert!(p.mailbox.take().is_none());
        for stop_early in [true, false] {
            let mut p = fixture();
            p.cue(at).unwrap();
            p.rehearse = true;
            let now = Instant::now();
            p.command(0, now);
            assert_eq!(p.read(), (Phase::CountIn, at));
            p.command(1, now);
            assert_eq!(p.read(), (Phase::CountPaused, at));
            if stop_early {
                p.command(2, now);
                assert_eq!(p.read(), (Phase::Stopped, 0));
                assert!(p.mailbox.take().is_none());
            } else {
                p.command(1, now);
                assert_eq!(p.tick(now + Duration::from_secs(4)), 0);
                let job = p.mailbox.take().unwrap();
                assert_eq!(job.sound.anchor, at);
                job.run.publish(Phase::Playing, 120);
                p.action(2);
                assert_eq!(p.read(), (Phase::Stopping, at + 120));
                job.run.publish(Phase::Stopped, 0);
                assert_eq!(p.read(), (Phase::Stopped, 0));
            }
            p.rehearse = false;
            p.action(0);
            assert_eq!(p.mailbox.take().unwrap().sound.anchor, 0);
        }
    }

    #[test]
    fn studio_cue_is_bounded_and_never_combined_with_another_origin() {
        let mut p = fixture();
        let at = p.duration - 1;
        p.cue(at).unwrap();
        assert!(p.cue(p.duration).is_err() && p.cue(u64::MAX).is_err());
        assert!(p.manual().is_err() && p.queue_start(100, 0).is_err());
        assert!(p.audition(0..500).is_err());
        assert_eq!(p.read(), (Phase::Ready, at));
        p.cue(0).unwrap();
        p.manual().unwrap();
        assert!(p.cue(at).is_err());
        let mut p = fixture();
        p.queue_start(100, 0).unwrap();
        assert!(p.cue(at).is_err());
        let mut p = fixture();
        p.audition(0..500).unwrap();
        assert!(p.cue(at).is_err());
        let mut p = fixture();
        p.assigned = Some(vec![true]);
        assert!(p.cue(at).is_err());
        let mut p = fixture();
        p.set_sound(Tone::Classic, 1., 10, p.duration);
        assert!(p.cue(at).is_err());
    }

    #[test]
    fn queue_cues_from_original_frames_without_count_in_or_live_input() {
        let position = 127_913;
        for speed in (50..=150).step_by(5) {
            let mut p = fixture();
            let length = p.duration;
            p.set_sound(Tone::Expressive, 1., 0, length);
            p.queue_start(55, 101).unwrap();
            p.queue_start(speed, position).unwrap();
            assert_eq!(p.read(), (Phase::Ready, 0));
            assert!(p.mailbox.take().is_none());
            assert!(p.manual().is_err() && p.audition(0..500).is_err());
            assert!(p.queue_start(75, length).is_err());
            assert!(p.queue_start(101, 0).is_err());
            p.action(0);
            assert_eq!(p.read(), (Phase::Opening, 0));
            assert!(p.queue_start(100, 0).is_err());
            let job = p.mailbox.take().unwrap();
            assert!(job.queue && job.monitor.is_none() && job.range.is_none());
            assert!(job.run.manual_end.is_none());
            assert_eq!((job.speed, job.length), (speed, length));
            assert_eq!(job.sound.anchor, scaled_frame(position, speed));
            assert_eq!(job.sound.tone, Tone::Expressive);
            job.run.publish(Phase::Playing, 42);
            assert_eq!(p.read(), (Phase::Playing, 42));
            assert!(p.queue_start(100, 0).is_err());
            job.run.publish(Phase::Finished, 100);
            assert!(p.queue_start(100, 0).is_err());
        }
    }

    #[test]
    fn queue_rejects_wrong_modes_and_invalid_or_rounded_past_end_cues_atomically() {
        let mut p = fixture();
        p.set_sound(Tone::Classic, 1., 3, 5);
        for speed in [0, 45, 49, 51, 101, 149, 151, 155, 255] {
            assert!(p.queue_start(speed, 0).is_err());
        }
        // At 150%, source frames 4 and 5 both round to output frame 3.
        for at in [4, 5, u64::MAX] {
            assert!(p.queue_start(150, at).is_err());
        }
        assert!(!p.queue);
        assert_eq!((p.speed, p.sound.anchor), (100, 3));
        p.queue_start(150, 0).unwrap();
        assert_eq!(p.sound.anchor, 0);
        let mut p = fixture();
        p.manual().unwrap();
        assert!(p.queue_start(120, 0).is_err());
        let mut p = fixture();
        p.audition(20..200).unwrap();
        assert!(p.queue_start(120, 0).is_err());
        let mut p = fixture();
        p.rehearse = true;
        assert!(p.queue_start(120, 0).is_err());
        p.rehearse = false;
        p.assigned = Some(vec![true]);
        assert!(p.queue_start(120, 0).is_err());
        assert!(p.configure(120, vec![true]).is_err());
        p.configure(85, vec![true]).unwrap();
        p.action(0);
        let job = p.mailbox.take().unwrap();
        assert!(!job.queue && job.monitor.is_some());
        assert_eq!(job.speed, 85);
    }

    #[test]
    fn excerpt_has_no_monitor_and_starts_only_once() {
        let mut player = fixture();
        player.set_sound(Tone::Expressive, 0.7, 99, 18000);
        assert!(player.audition(4000..18001).is_err());
        assert_eq!(player.selection_start(), None);
        player.audition(4400..18000).unwrap();
        player.action(0);
        assert!(player.audition(0..10).is_err());
        let job = player.mailbox.take().unwrap();
        assert_eq!(job.range, Some(4400..18000));
        assert_eq!(job.sound.anchor, 0);
        assert_eq!(job.sound.gain, 0.7);
        assert_eq!(job.sound.tone, Tone::Expressive);
        assert!(job.monitor.is_none());
        let mut player = fixture();
        player.manual().unwrap();
        assert!(player.audition(4000..18000).is_err());
    }

    #[test]
    fn manual_clock_ignores_song_anchor_and_completion_never_leaks_to_the_next_take() {
        let mut p = fixture();
        p.set_sound(Tone::Expressive, 0.8, 1234, 9999);
        p.manual().unwrap();
        p.action(0);
        let first = p.mailbox.take().unwrap();
        assert_eq!(first.sound.anchor, 0);
        assert_eq!(first.sound.tone, Tone::Expressive);
        assert_eq!(first.sound.gain, 0.8);
        assert!(first.monitor.is_some());
        assert!(p.manual().is_err());
        let end = first.run.manual_end.as_ref().unwrap();
        p.finish_manual();
        assert!(!end.requested());
        first.run.publish(Phase::Playing, u64::from(RATE) * 600);
        assert!(p.accepts_input());
        p.note(60, true);
        p.finish_manual();
        assert!(end.requested());
        assert!(!p.accepts_input());
        p.note(60, false);
        p.action(2);
        assert_eq!(p.read().0, Phase::Stopping);
        p.action(0);
        let next = p.mailbox.take().unwrap();
        assert!(!next.run.manual_end.as_ref().unwrap().requested());
        next.run.publish(Phase::Playing, 1);
        assert!(p.accepts_input());
        let mut assist = fixture();
        assist.assigned = Some(vec![true]);
        assert!(assist.manual().is_err());
    }

    #[test]
    fn cancelled_pending_open_can_be_replaced_before_worker_runs() {
        let mut p = fixture();
        p.action(2);
        assert_eq!(p.read().0, Phase::Ready);
        p.action(0);
        let first = p.run.as_ref().unwrap().clone();
        p.action(2);
        assert_eq!(p.read().0, Phase::Stopping);
        assert!(p.needs_poll(Phase::Stopping));
        p.action(0);
        let last = p.mailbox.take().unwrap().run;
        assert!(!p.gate.is_current(first.id));
        assert!(p.gate.is_current(last.id));
        assert!(p.mailbox.take().is_none());
        first.publish(Phase::Error, 0);
        assert_eq!(p.read().0, Phase::Opening);
        last.publish(Phase::Finished, 100);
        p.action(2);
        assert_eq!(p.read(), (Phase::Stopped, 0));
        p.action(0);
        p.action(2);
        p.mailbox.take().unwrap().run.publish(Phase::Stopped, 0);
        assert_eq!(p.read(), (Phase::Stopped, 0));
    }

    #[test]
    fn rapid_resume_keeps_polling_until_its_phase_is_observed() {
        let mut p = fixture();
        p.action(0);
        let run = p.mailbox.take().unwrap().run;
        run.publish(Phase::Playing, 4);
        p.action(1);
        run.publish(Phase::Paused, 8);
        run.applied.store(1, Release);
        assert!(!p.needs_poll(Phase::Paused));
        p.action(1);
        let stale = p.read().0;
        assert_eq!(stale, Phase::Paused);
        assert!(p.needs_poll(stale));
        run.publish(Phase::Playing, 8);
        run.applied.store(2, Release);
        assert!(p.needs_poll(stale));
        p.action(2);
        assert_eq!(p.read(), (Phase::Stopping, 8));
        run.publish(Phase::Error, 0);
        assert_eq!(p.read(), (Phase::Error, 0));
        assert!(!p.needs_poll(Phase::Error));
    }

    #[test]
    fn stopping_in_intro_or_on_its_pause_never_enqueues_audio() {
        for pause in [false, true] {
            let mut p = fixture();
            p.rehearse = true;
            let now = Instant::now();
            p.command(0, now);
            assert_eq!(p.tick(now), 3);
            if pause {
                p.command(1, now);
            }
            p.command(2, now + Duration::from_millis(2_999));
            p.tick(now + Duration::from_secs(100));
            assert!(p.mailbox.take().is_none());
            assert_eq!(p.read(), (Phase::Stopped, 0));
        }
    }

    #[test]
    fn paused_count_in_is_shared_and_enqueues_exactly_once() {
        let mut p = fixture();
        p.rehearse = true;
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        p.command(0, now);
        p.command(0, at(800));
        p.command(1, at(1120));
        assert_eq!(p.tick(at(10_000)), 2);
        assert!(!p.needs_poll(p.read().0));
        assert_eq!(p.read(), (Phase::CountPaused, 0));
        p.command(1, at(10_000));
        assert_eq!(p.tick(at(11_879)), 1);
        assert!(p.mailbox.take().is_none());
        assert_eq!(p.tick(at(11_880)), 0);
        assert_eq!(p.read().0, Phase::Opening);
        assert!(p.mailbox.take().is_some());
        p.tick(at(12_500));
        assert!(p.mailbox.take().is_none());
    }

    #[test]
    fn focus_loss_is_idempotent_during_open_play_pending_resume_and_intro() {
        let mut p = fixture();
        p.assigned = Some(vec![false, true]);
        assert!(p.configure(85, vec![true]).is_err());
        assert!(p.configure(60, vec![false, true]).is_err());
        p.configure(85, vec![false, true]).unwrap();
        p.action(0);
        let job = p.mailbox.take().unwrap();
        let run = job.run;
        assert_eq!(job.speed, 85);
        assert!(job.monitor.is_some());
        assert!(!p.accepts_input());
        p.pause_for_focus();
        p.pause_for_focus();
        assert_eq!(run.toggles.load(Acquire), 1);
        run.publish(Phase::Paused, 0);
        run.applied.store(1, Release);
        p.action(1);
        assert!(!p.accepts_input());
        p.pause_for_focus();
        assert_eq!(run.toggles.load(Acquire), 3);
        run.applied.store(3, Release);
        p.action(1);
        run.publish(Phase::Playing, 900);
        run.applied.store(4, Release);
        assert!(p.accepts_input());
        p.action(1);
        assert!(!p.accepts_input());
        p.pause_for_focus();
        assert_eq!(run.toggles.load(Acquire), 5);
        assert!(p.configure(70, vec![true, false]).is_err());
        p.action(2);
        p.configure(70, vec![true, false]).unwrap();
        assert_eq!(p.read(), (Phase::Ready, 0));
        assert_eq!(p.committed(), 0);
        p.rehearse = true;
        p.action(0);
        p.pause_for_focus();
        p.pause_for_focus();
        assert_eq!(p.read(), (Phase::CountPaused, 0));
        assert!(!p.accepts_input());
        p.action(2);
        assert_eq!(p.read(), (Phase::Stopped, 0));
    }

    #[test]
    fn fragment_repeats_have_fresh_count_in_and_unscaled_boundaries() {
        let mut p = fixture();
        let mask = vec![false, true];
        p.assigned = Some(mask.clone());
        p.rehearse = true;
        let range = 11_317..188_921;
        assert!(p.configure_range(70, mask.clone(), Some(0..0)).is_err());
        assert!(
            p.configure_range(70, mask.clone(), Some(0..p.duration + 1))
                .is_err()
        );
        for i in 0..20 {
            let now = Instant::now();
            let speed = [50, 70, 85, 100][i % 4];
            p.configure_range(speed, mask.clone(), Some(range.clone()))
                .unwrap();
            p.command(0, now);
            assert_eq!(p.tick(now), 3);
            assert!(p.mailbox.take().is_none());
            p.command(1, now + Duration::from_millis(1000));
            assert_eq!(p.tick(now + Duration::from_secs(6)), 2);
            assert!(p.mailbox.take().is_none());
            p.command(1, now + Duration::from_secs(6));
            assert_eq!(p.tick(now + Duration::from_secs(8)), 0);
            let job = p.mailbox.take().unwrap();
            assert_eq!(job.range.as_ref(), Some(&range));
            assert_eq!(job.speed, speed);
            assert_eq!(p.committed(), 0);
            job.run.publish(
                Phase::Finished,
                scaled_frame(range.end - range.start, speed),
            );
        }
        p.configure(100, mask).unwrap();
        assert_eq!(p.range, None);
        assert_eq!(p.read(), (Phase::Ready, 0));
    }
}
