//! Assemble the real session from the immutable prepared score, its
//! saved vocal binding, explicit route and current physical commands.
//! Preparing/arming opens no game input and submits no PCM.

use super::{
    audio::{
        MAX_PERFORMANCE_FRAMES, Route, Timeline, VocalRead,
        fault::{Fault, FaultLog, Faults},
        output::VocalOutput,
    },
    binding::{Binding, SongIdentity},
    continuous_cue::ContinuousCuePlan,
    input::{InputBackend, Ledger},
    launch::{Config, TransportKeys},
    manual_sync::ManualPlan,
    operation::OperationError,
    performance::{Clock, Performance},
    profile::{Mode, Profile},
    scheduler::{Driver, KeyPlan, UnplacedPlan},
    voice_key::PhysicalKey,
};
use crate::keys::Mapping;
use pianino_assist::majestic::{Layout, PrepareError, Review};
use pianino_output::{Sink, StartGate};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

fn cancel_reader(reader: &mut impl VocalRead, faults: &FaultLog) -> OperationError {
    reader.cancel_pending();
    let finished =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| reader.finish_pending()))
            .unwrap_or_else(|_| Err("Авария при завершении декодера.".into()));
    for fault in reader.faults().iter() {
        faults.record(fault);
    }
    match finished {
        Ok(()) => OperationError::Cancelled,
        Err(error) => {
            faults.record(Fault::Decoder);
            OperationError::Fault(error)
        }
    }
}

fn finish_recovery(reason: OperationError, finished: Result<(), String>) -> OperationError {
    match (reason, finished) {
        (OperationError::Cancelled, Err(error)) => OperationError::Fault(error),
        (reason, _) => reason,
    }
}

enum Execution {
    Automatic(Box<Driver>),
    Continuous,
    Chords(ManualPlan),
}

pub struct Plan {
    config: Config,
    commands: TransportKeys,
    layout: Layout,
    route: Route,
    timeline: Timeline,
    execution: Execution,
    continuous_cue: Option<ContinuousCuePlan>,
    shortcuts: Vec<PhysicalKey>,
    volume: u8,
}

impl Plan {
    /// The caller supplies the exact current library identity and Review
    /// from that same immutable project snapshot. Never silently substitute
    /// a different composition, mode, audio device or slowed piano part.
    pub fn prepare(
        expected: SongIdentity,
        binding: &Binding,
        profile: &Profile,
        review: &Review,
        mapping: Mapping,
        vocal_frames: u64,
        occupied: &[PhysicalKey],
    ) -> Result<Self, &'static str> {
        Self::prepare_cancellable(
            expected,
            binding,
            profile,
            review,
            mapping,
            vocal_frames,
            occupied,
            &AtomicBool::new(false),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare_cancellable(
        expected: SongIdentity,
        binding: &Binding,
        profile: &Profile,
        review: &Review,
        mapping: Mapping,
        vocal_frames: u64,
        occupied: &[PhysicalKey],
        stop: &AtomicBool,
    ) -> Result<Self, &'static str> {
        Self::prepare_typed(
            expected,
            binding,
            profile,
            review,
            mapping,
            vocal_frames,
            occupied,
            stop,
        )
        .map_err(PrepareError::message)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare_typed(
        expected: SongIdentity,
        binding: &Binding,
        profile: &Profile,
        review: &Review,
        mapping: Mapping,
        vocal_frames: u64,
        occupied: &[PhysicalKey],
        stop: &AtomicBool,
    ) -> Result<Self, PrepareError> {
        Self::prepare_with_automatic_typed(
            expected,
            binding,
            profile,
            review,
            mapping,
            vocal_frames,
            occupied,
            stop,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_with_automatic_typed(
        expected: SongIdentity,
        binding: &Binding,
        profile: &Profile,
        review: &Review,
        mapping: Mapping,
        vocal_frames: u64,
        occupied: &[PhysicalKey],
        stop: &AtomicBool,
        automatic: Option<UnplacedPlan>,
    ) -> Result<Self, PrepareError> {
        PrepareError::check_stop(stop)?;
        if automatic.is_some() && profile.mode != Mode::Automatic {
            return Err("Не согласован подготовленный режим MIDI.".into());
        }
        if binding.song() != expected || !binding.settings.enabled {
            return Err("Нет включённой привязки для текущей композиции.".into());
        }
        if binding.needs_relink() {
            return Err("После переноса выберите соответствующий аудиофайл через «Найти».".into());
        }
        if binding.settings.volume > 100 || review.report.speed != 100 {
            return Err("Проверьте громкость и сохранение исходного темпа.".into());
        }
        profile.validate(occupied)?;
        let route = profile.route()?;
        let layout = mapping.preparation();
        let offset = binding.settings.offset_ms;
        let (timeline, execution, continuous_cue) = match profile.mode {
            Mode::Automatic => {
                let plan = match automatic {
                    Some(plan) => {
                        plan.place_vocal_typed(vocal_frames, offset, profile.correction_ms, stop)?
                    }
                    None => KeyPlan::prepare_typed(
                        review,
                        &layout,
                        vocal_frames,
                        offset,
                        profile.correction_ms,
                        stop,
                    )?,
                };
                let timeline = plan.timeline();
                (
                    timeline,
                    Execution::Automatic(Box::new(plan.driver(profile.max_late_ms)?)),
                    None,
                )
            }
            Mode::Continuous | Mode::Chords => {
                let corrected = offset
                    .checked_sub(profile.correction_ms)
                    .ok_or("Слишком большое смещение вокала.")?;
                let timeline = Timeline::from_midi(&review.song, vocal_frames, corrected)?;
                if profile.mode == Mode::Chords {
                    (
                        timeline,
                        Execution::Chords(ManualPlan::prepare_typed(
                            &review.song,
                            mapping,
                            timeline,
                            stop,
                        )?),
                        None,
                    )
                } else {
                    // The guidance index is a prepared resource, not a
                    // second post-arm job. Its validation runs exactly once.
                    let cue =
                        ContinuousCuePlan::prepare_typed(&review.song, mapping, timeline, stop)?;
                    (timeline, Execution::Continuous, Some(cue))
                }
            }
        };
        // Reject a very large offset or malformed file rather than hold
        // an open microphone indefinitely. Same 24-hour limit as the
        // prepared physical event plan, including both track tails.
        if timeline.duration() > MAX_PERFORMANCE_FRAMES {
            return Err("Общая длительность выступления превышает 24 часа.".into());
        }
        PrepareError::check_stop(stop)?;
        let mut shortcuts = occupied.to_vec();
        shortcuts.extend(profile.commands.active());
        Ok(Self {
            config: profile.config,
            commands: profile.commands,
            layout,
            route,
            timeline,
            execution,
            continuous_cue,
            shortcuts,
            volume: binding.settings.volume,
        })
    }

    pub fn timeline(&self) -> Timeline {
        self.timeline
    }

    pub fn commands(&self) -> TransportKeys {
        self.commands
    }

    pub fn config(&self) -> Config {
        self.config
    }

    pub fn route(&self) -> &Route {
        &self.route
    }

    /// Run on the output owner thread. Open both exact IDs, prepare real
    /// samples including a positively delayed vocal, but do not start
    /// either device. A later explicit user command binds the target.
    pub fn arm<R: VocalRead, S: Sink>(
        self,
        reader: R,
        gate: Arc<StartGate>,
        session: u64,
        cancel: Arc<AtomicBool>,
        open: impl FnMut(&str) -> Result<S, String>,
    ) -> Result<Armed<R, S>, String> {
        self.arm_with_faults(reader, gate, session, cancel, open, FaultLog::default())
    }

    pub fn arm_with_faults<R: VocalRead, S: Sink>(
        self,
        reader: R,
        gate: Arc<StartGate>,
        session: u64,
        cancel: Arc<AtomicBool>,
        open: impl FnMut(&str) -> Result<S, String>,
        faults: FaultLog,
    ) -> Result<Armed<R, S>, String> {
        self.arm_with_faults_cancellable(reader, gate, session, cancel, open, faults)
            .map_err(Into::into)
    }

    pub fn arm_with_faults_cancellable<R: VocalRead, S: Sink>(
        self,
        mut reader: R,
        gate: Arc<StartGate>,
        session: u64,
        cancel: Arc<AtomicBool>,
        mut open: impl FnMut(&str) -> Result<S, String>,
        faults: FaultLog,
    ) -> Result<Armed<R, S>, OperationError> {
        let live = || gate.is_current(session) && !cancel.load(Ordering::Acquire);
        if !live() {
            return Err(cancel_reader(&mut reader, &faults));
        }
        if reader.frames() != self.timeline.vocal_frames() {
            faults.record(Fault::SourceInvariant);
            return Err("Подготовка отменена или длительность дорожки изменилась.".into());
        }
        if !live() {
            return Err(cancel_reader(&mut reader, &faults));
        }
        let cable = open(self.route.vocal()).inspect_err(|_| faults.record(Fault::CableOpen))?;
        if !live() {
            return Err(cancel_reader(&mut reader, &faults));
        }
        let monitor = self
            .route
            .monitor()
            .map(&mut open)
            .transpose()
            .inspect_err(|_| faults.record(Fault::MonitorOpen))?;
        if !live() {
            return Err(cancel_reader(&mut reader, &faults));
        }
        let mut output = VocalOutput::prepare_with_faults_typed(
            reader,
            self.timeline,
            cable,
            monitor,
            gate,
            session,
            cancel,
            faults,
        )?;
        output.set_volume(self.volume)?;
        Ok(Armed { plan: self, output })
    }
}

/// All sound resources belong to one idle session. Dropping it resets
/// both outputs. It cannot emit a voice edge until a target is bound and
/// the existing Performance receives an explicit, authorized Start.
pub struct Armed<R: VocalRead, S: Sink> {
    plan: Plan,
    output: VocalOutput<R, S>,
}

impl<R: VocalRead, S: Sink> Armed<R, S> {
    pub fn timeline(&self) -> Timeline {
        self.plan.timeline()
    }

    pub fn commands(&self) -> TransportKeys {
        self.plan.commands()
    }

    pub fn config(&self) -> Config {
        self.plan.config()
    }

    pub fn session(&self) -> u64 {
        self.output.session()
    }

    /// Transfer the already prepared read-only guidance to the native
    /// worker before it exposes the fresh Start command.
    pub fn take_continuous_cue(&mut self) -> Option<ContinuousCuePlan> {
        self.plan.continuous_cue.take()
    }

    pub fn check_health(&mut self) -> Result<(), String> {
        self.check_health_cancellable().map_err(Into::into)
    }

    pub fn check_health_cancellable(&mut self) -> Result<(), OperationError> {
        self.output.check_quiet_health_typed().map_err(Into::into)
    }

    pub fn audio_faults(&self) -> Faults {
        self.output.faults()
    }

    pub fn stop(&mut self) -> Result<(), String> {
        self.output.stop()
    }

    pub fn finish_source(&mut self) -> Result<(), String> {
        self.output.finish_source()
    }

    pub fn bind<B: InputBackend, C: Clock>(
        self,
        target: B,
        clock: C,
    ) -> Result<Performance<B, VocalOutput<R, S>, C>, String> {
        self.bind_with_recovery(target, clock, |reason, stop| match stop() {
            Ok(()) => reason,
            Err(error) => format!("{reason}; очистка: {error}"),
        })
    }

    pub fn bind_cancellable<B: InputBackend, C: Clock>(
        self,
        target: B,
        clock: C,
    ) -> Result<Performance<B, VocalOutput<R, S>, C>, OperationError> {
        self.bind_with_recovery_cancellable(target, clock, |reason, stop| match stop() {
            Ok(()) => reason,
            Err(error) => match reason {
                OperationError::Cancelled => OperationError::Fault(error),
                OperationError::Fault(reason) => {
                    OperationError::Fault(format!("{reason}; очистка: {error}"))
                }
            },
        })
    }

    /// Keep the last actual owner alive on every bind failure. The live
    /// caller retries a failed Reset before it reports terminal cleanup;
    /// a rejected target cannot consume the armed output via an early ?.
    pub(super) fn bind_with_recovery<B: InputBackend, C: Clock>(
        self,
        target: B,
        clock: C,
        recover: impl FnOnce(String, &mut dyn FnMut() -> Result<(), String>) -> String,
    ) -> Result<Performance<B, VocalOutput<R, S>, C>, String> {
        self.bind_with_recovery_cancellable(target, clock, |error, stop| {
            OperationError::Fault(recover(error.into(), stop))
        })
        .map_err(Into::into)
    }

    pub(super) fn bind_with_recovery_cancellable<B: InputBackend, C: Clock>(
        mut self,
        target: B,
        clock: C,
        recover: impl FnOnce(OperationError, &mut dyn FnMut() -> Result<(), String>) -> OperationError,
    ) -> Result<Performance<B, VocalOutput<R, S>, C>, OperationError> {
        let config = self.plan.config;
        let session = self.output.session();
        let keys = match Ledger::new_cancellable(
            target,
            session,
            config.voice,
            config.interaction,
            config.automatic_interaction,
            &self.plan.layout,
            &self.plan.shortcuts,
        ) {
            Ok(keys) => keys,
            Err(error) => {
                let reason = recover(error, &mut || self.stop());
                return Err(finish_recovery(reason, self.finish_source()));
            }
        };
        if let Err(error) = Performance::<B, VocalOutput<R, S>, C>::validate_prepared_cancellable(
            &keys,
            &self.output,
            config,
        ) {
            let reason = recover(error, &mut || self.stop());
            return Err(finish_recovery(reason, self.finish_source()));
        }
        let mut performance = Performance::from_prepared(keys, self.output, clock, config);
        let installed = match self.plan.execution {
            Execution::Automatic(driver) => performance.install_driver(*driver).map_err(Into::into),
            Execution::Continuous => performance.install_manual_continuous().map_err(Into::into),
            Execution::Chords(plan) => performance.install_manual_synchronized_cancellable(plan),
        };
        if let Err(error) = installed {
            let reason = recover(error, &mut || performance.stop(session));
            return Err(finish_recovery(reason, performance.finish_source(session)));
        }
        Ok(performance)
    }
}

#[cfg(windows)]
pub type WindowsArmed =
    Armed<super::audio::prefetch::PrefetchedVocal, pianino_output::wasapi::Wasapi>;

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
pub fn arm_windows(
    expected: SongIdentity,
    binding: Binding,
    profile: &Profile,
    review: &Review,
    mapping: Mapping,
    gate: Arc<StartGate>,
    session: u64,
    cancel: Arc<AtomicBool>,
    scan: Arc<super::audio::analysis::ScanProgress>,
    faults: FaultLog,
) -> Result<WindowsArmed, String> {
    arm_windows_cancellable(
        expected, binding, profile, review, mapping, gate, session, cancel, scan, faults,
    )
    .map_err(Into::into)
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
pub fn arm_windows_cancellable(
    expected: SongIdentity,
    binding: Binding,
    profile: &Profile,
    review: &Review,
    mapping: Mapping,
    gate: Arc<StartGate>,
    session: u64,
    cancel: Arc<AtomicBool>,
    scan: Arc<super::audio::analysis::ScanProgress>,
    faults: FaultLog,
) -> Result<WindowsArmed, OperationError> {
    // Verify cheap metadata before decoding a potentially large file.
    if binding.song() != expected || !binding.settings.enabled {
        return Err("Нет включённой привязки для текущей композиции.".into());
    }
    if binding.needs_relink() {
        return Err("После переноса выберите соответствующий аудиофайл через «Найти».".into());
    }
    profile.validate(&[])?;
    let route = profile.route()?;
    if review.report.speed != 100 {
        return Err("Нужен исходный темп и актуальная сессия.".into());
    }
    if !gate.is_current(session) || cancel.load(Ordering::Acquire) {
        return Err(OperationError::Cancelled);
    }
    // Refuse missing saved endpoints before hashing/decoding a long track.
    // Plan::arm still opens the exact IDs after preparation; enumeration
    // does not replace the final device health checks.
    let active = pianino_output::wasapi::Wasapi::active_endpoint_ids()
        .inspect_err(|_| faults.record(Fault::EndpointEnumeration))?;
    if !active.iter().any(|id| id == route.vocal()) {
        faults.record(Fault::CableUnavailable);
    }
    if route
        .monitor()
        .is_some_and(|monitor| !active.iter().any(|id| id == monitor))
    {
        faults.record(Fault::MonitorUnavailable);
    }
    route.check_active(&active)?;
    if cancel.load(Ordering::Acquire) || !gate.is_current(session) {
        return Err(OperationError::Cancelled);
    }
    let captured = binding.clone();
    let observed = Arc::clone(&scan);
    // The physical deadline/seek index needs only the immutable reviewed
    // score. Build it on this owner while the existing PCM producer
    // independently performs the full verified vocal scan and read-ahead.
    let (mut reader, automatic) = super::audio::prefetch::PrefetchedVocal::prepare_alongside_typed(
        move |stop| {
            super::audio::analysis::Preparation::tracked(stop, &observed).open_typed(captured)
        },
        &cancel,
        faults.clone(),
        || {
            if profile.mode == Mode::Automatic {
                KeyPlan::prepare_unplaced_typed(review, &mapping.preparation(), &cancel)
                    .map(Some)
                    .map_err(|error| match error {
                        PrepareError::Cancelled => pianino_output::OperationError::Cancelled,
                        PrepareError::Fault(error) => {
                            pianino_output::OperationError::Fault(error.into())
                        }
                    })
            } else {
                Ok(None)
            }
        },
    )?;
    // The full PCM scan and initial read-ahead have succeeded. Do not
    // keep showing a stale scan while planning MIDI or opening devices.
    scan.clear();
    let prepared = Plan::prepare_with_automatic_typed(
        expected,
        &binding,
        profile,
        review,
        mapping,
        reader.frames(),
        &[],
        &cancel,
        automatic,
    );
    let plan = match prepared {
        Ok(plan) => plan,
        Err(PrepareError::Cancelled) => return Err(cancel_reader(&mut reader, &faults)),
        Err(error) => return Err(error.into()),
    };
    plan.arm_with_faults_cancellable(
        reader,
        gate,
        session,
        cancel,
        pianino_output::wasapi::Wasapi::open_endpoint,
        faults,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::{binding::Settings, input::Edge, launch::Stage, test_fs::TestDir};
    use pianino_assist::majestic::{self, Tempo};
    use pianino_midi::Project;
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    // A single legal note at 100% tempo, independent of a recorded song.
    const MIDI: &[u8] = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\x80MTrk\x00\x00\x00\x0d\x00\x90\x3c\x40\x83\x00\x80\x3c\x00\x00\xff\x2f\x00";

    struct Fixture {
        _dir: TestDir,
        binding: Binding,
        profile: Profile,
        review: Review,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = TestDir::new("plan");
            let file = dir.file("vocal.wav", b"identity only");
            let song = SongIdentity {
                id: 1,
                digest: [7; 32],
            };
            let binding = Binding::attach(
                song,
                file,
                Settings {
                    enabled: true,
                    ..Settings::default()
                },
                &AtomicBool::new(false),
            )
            .unwrap();
            let project = Project::open(MIDI).unwrap();
            let review =
                majestic::prepare(&project, &Mapping::Virtual.preparation(), Tempo::Keep).unwrap();
            let profile = Profile {
                vocal: Some("cable".into()),
                monitor: Some("monitor".into()),
                ..Profile::default()
            };
            Self {
                _dir: dir,
                binding,
                profile,
                review,
            }
        }

        fn plan(&self) -> Result<Plan, &'static str> {
            Plan::prepare(
                self.binding.song(),
                &self.binding,
                &self.profile,
                &self.review,
                Mapping::Virtual,
                44_100,
                &[],
            )
        }
    }

    struct Reader;

    #[test]
    fn imported_pending_audio_cannot_arm_even_with_a_known_duration() {
        let mut f = Fixture::new();
        f.binding =
            Binding::from_portable(f.binding.song(), &f.binding.portable().unwrap()).unwrap();
        assert!(f.plan().err().unwrap().contains("Найти"));
    }

    impl VocalRead for Reader {
        fn frames(&self) -> u64 {
            44_100
        }
        fn read_at(&mut self, _: u64, dst: &mut [i16], _: &AtomicBool) -> Result<usize, String> {
            dst.fill(123);
            Ok(dst.len())
        }
    }

    #[derive(Clone, Default)]
    struct Device(Rc<Cell<usize>>);
    impl Sink for Device {
        fn capacity(&self) -> usize {
            256
        }
        fn padding(&self) -> Result<usize, String> {
            Ok(self.0.get())
        }
        fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
            self.0.set(self.0.get() + pcm.len());
            Ok(())
        }
        fn start(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn pause(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn reset(&mut self) -> Result<(), String> {
            self.0.set(0);
            Ok(())
        }
    }

    #[derive(Clone, Default)]
    struct Backend(Rc<RefCell<Vec<(PhysicalKey, Edge)>>>);
    impl InputBackend for Backend {
        fn target_current(&self) -> bool {
            true
        }
        fn already_down(&self, _: PhysicalKey) -> Result<bool, String> {
            Ok(false)
        }
        fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
            self.0.borrow_mut().push((key, edge));
            Ok(())
        }
    }
    struct Time;
    impl Clock for Time {
        fn now_ms(&self) -> u64 {
            0
        }
    }

    #[test]
    fn disabled_commands_do_not_reserve_shortcuts_in_prepared_session() {
        let mut fixture = Fixture::new();
        fixture.profile.commands = TransportKeys {
            start: None,
            pause: Some(PhysicalKey(0x3d)),
            stop: None,
        };
        let occupied = [PhysicalKey(0x3c), PhysicalKey(0x40)];
        let plan = Plan::prepare(
            fixture.binding.song(),
            &fixture.binding,
            &fixture.profile,
            &fixture.review,
            Mapping::Virtual,
            44_100,
            &occupied,
        )
        .unwrap();
        assert_eq!(
            plan.shortcuts,
            [PhysicalKey(0x3c), PhysicalKey(0x40), PhysicalKey(0x3d)]
        );
        assert_eq!(plan.commands(), fixture.profile.commands);
        fixture.profile.commands.pause = None;
        assert!(fixture.plan().unwrap().shortcuts.is_empty());
    }

    #[test]
    fn all_modes_share_one_prepared_route_and_cannot_send_before_explicit_start() {
        let mut fixture = Fixture::new();
        for mode in [Mode::Automatic, Mode::Continuous, Mode::Chords] {
            fixture.profile.mode = mode;
            let plan = fixture.plan().unwrap();
            let gate = Arc::new(StartGate::new());
            let session = gate.request();
            let cancel = Arc::new(AtomicBool::new(false));
            let cable = Device::default();
            let monitor = Device::default();
            let mut opened = Vec::new();
            let mut armed = plan
                .arm(Reader, gate, session, cancel, |id| {
                    opened.push(id.to_owned());
                    match id {
                        "cable" => Ok(cable.clone()),
                        "monitor" => Ok(monitor.clone()),
                        _ => panic!("fallback"),
                    }
                })
                .unwrap();
            assert_eq!(opened, ["cable", "monitor"]);
            armed.check_health().unwrap();
            assert_eq!(armed.commands().stop, Some(PhysicalKey(0x40)));
            let backend = Backend::default();
            let mut performance = armed.bind(backend.clone(), Time).unwrap();
            assert!(backend.0.borrow().is_empty());
            assert_eq!(cable.0.get(), 0);
            assert_eq!(monitor.0.get(), 0);
            assert!(performance.start(false).is_err());
            assert!(backend.0.borrow().is_empty());
            performance.start(true).unwrap();
            assert_eq!(performance.stage(), Stage::VoiceDelay);
            assert_eq!(*backend.0.borrow(), [(PhysicalKey(0x38), Edge::Down)]);
            performance.stop(session).unwrap();
            assert!(performance.cleanup_confirmed());
            assert_eq!(
                backend.0.borrow().last(),
                Some(&(PhysicalKey(0x38), Edge::Up))
            );
        }
    }

    // The following fixtures compose the real Plan, prefetch, output
    // Engine, scheduler and ledger. Only device consumption, clock and
    // target delivery are simulated; no Windows input or audio is opened.
    struct MatrixReader(u64);

    impl VocalRead for MatrixReader {
        fn frames(&self) -> u64 {
            self.0
        }

        fn read_at(&mut self, _: u64, dst: &mut [i16], _: &AtomicBool) -> Result<usize, String> {
            dst.fill(123);
            Ok(dst.len())
        }
    }

    #[derive(Default)]
    struct MatrixDevice {
        queued: usize,
        running: bool,
        accepted: Vec<i16>,
        fail_reset: bool,
        resets: usize,
    }

    #[derive(Clone, Default)]
    struct MatrixSink(Rc<RefCell<MatrixDevice>>);

    impl MatrixSink {
        fn drain(&self) {
            let mut device = self.0.borrow_mut();
            if device.running {
                device.queued = device.queued.saturating_sub(220);
            }
        }
    }

    impl Sink for MatrixSink {
        fn capacity(&self) -> usize {
            256
        }

        fn padding(&self) -> Result<usize, String> {
            Ok(self.0.borrow().queued)
        }

        fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
            let mut device = self.0.borrow_mut();
            assert!(device.queued + pcm.len() <= self.capacity());
            device.queued += pcm.len();
            device.accepted.extend(pcm);
            Ok(())
        }

        fn start(&mut self) -> Result<(), String> {
            self.0.borrow_mut().running = true;
            Ok(())
        }

        fn pause(&mut self) -> Result<(), String> {
            self.0.borrow_mut().running = false;
            Ok(())
        }

        fn reset(&mut self) -> Result<(), String> {
            let mut device = self.0.borrow_mut();
            device.resets += 1;
            if device.fail_reset {
                return Err("fixture reset failed".into());
            }
            device.running = false;
            device.queued = 0;
            Ok(())
        }
    }

    #[derive(Clone)]
    struct MatrixTarget {
        focused: Rc<Cell<bool>>,
        events: Backend,
    }

    impl InputBackend for MatrixTarget {
        fn target_current(&self) -> bool {
            self.focused.get()
        }

        fn already_down(&self, _: PhysicalKey) -> Result<bool, String> {
            Ok(false)
        }

        fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
            assert!(edge == Edge::Up || self.focused.get());
            self.events.send(key, edge)
        }
    }

    #[derive(Clone, Default)]
    struct MatrixTime(Rc<Cell<u64>>);

    impl Clock for MatrixTime {
        fn now_ms(&self) -> u64 {
            self.0.get()
        }
    }

    type MatrixPerformance = Performance<
        MatrixTarget,
        VocalOutput<super::super::audio::prefetch::PrefetchedVocal, MatrixSink>,
        MatrixTime,
    >;

    struct Matrix {
        performance: MatrixPerformance,
        gate: Arc<StartGate>,
        session: u64,
        clock: MatrixTime,
        target: MatrixTarget,
        cable: MatrixSink,
        monitor: MatrixSink,
        timeline: Timeline,
    }

    impl Matrix {
        fn new(mode: Mode, offset_ms: i64, frames: u64) -> Self {
            let mut fixture = Fixture::new();
            fixture.profile.mode = mode;
            fixture.binding.settings.offset_ms = offset_ms;
            let plan = Plan::prepare(
                fixture.binding.song(),
                &fixture.binding,
                &fixture.profile,
                &fixture.review,
                Mapping::Virtual,
                frames,
                &[],
            )
            .unwrap();
            let timeline = plan.timeline();
            let gate = Arc::new(StartGate::new());
            let session = gate.request();
            let cancel = Arc::new(AtomicBool::new(false));
            let reader = super::super::audio::prefetch::PrefetchedVocal::prepare(
                move |_| Ok(MatrixReader(frames)),
                &cancel,
            )
            .unwrap();
            let cable = MatrixSink::default();
            let monitor = MatrixSink::default();
            let armed = plan
                .arm(reader, Arc::clone(&gate), session, cancel, |id| match id {
                    "cable" => Ok(cable.clone()),
                    "monitor" => Ok(monitor.clone()),
                    _ => panic!("unexpected endpoint"),
                })
                .unwrap();
            let clock = MatrixTime::default();
            let target = MatrixTarget {
                focused: Rc::new(Cell::new(true)),
                events: Backend::default(),
            };
            let performance = armed.bind(target.clone(), clock.clone()).unwrap();
            Self {
                performance,
                gate,
                session,
                clock,
                target,
                cable,
                monitor,
                timeline,
            }
        }

        fn poll_at(&mut self, ms: u64) {
            self.clock.0.set(ms);
            self.performance.poll().unwrap();
        }

        fn start(&mut self) {
            self.performance.start(true).unwrap();
            self.poll_at(999);
            assert_eq!(self.performance.stage(), Stage::VoiceDelay);
            assert_eq!(
                *self.target.events.0.borrow(),
                [(PhysicalKey(0x38), Edge::Down)]
            );
            assert!(self.cable.0.borrow().accepted.is_empty());
            self.poll_at(1000);
            assert_eq!(self.performance.stage(), Stage::Interacting);
            self.poll_at(1030);
            assert_eq!(self.performance.stage(), Stage::SeatingDelay);
            self.poll_at(1279);
            assert!(self.cable.0.borrow().accepted.is_empty());
            self.poll_at(1280);
            assert_eq!(self.performance.stage(), Stage::Playing);
            self.poll_at(1280);
        }

        fn step(&mut self) {
            self.cable.drain();
            self.monitor.drain();
            self.poll_at(self.clock.now_ms() + 5);
        }

        fn assert_clean(&self) {
            assert!(self.performance.cleanup_confirmed());
            assert!(!self.performance.voice_held());
            assert_eq!(self.cable.0.borrow().queued, 0);
            assert_eq!(self.monitor.0.borrow().queued, 0);
            assert!(!self.cable.0.borrow().running);
            assert!(!self.monitor.0.borrow().running);
            let mut held = Vec::new();
            for &(key, edge) in self.target.events.0.borrow().iter() {
                match edge {
                    Edge::Down => {
                        assert!(!held.contains(&key));
                        held.push(key);
                    }
                    Edge::Up => {
                        let index = held.iter().position(|&k| k == key).unwrap();
                        held.swap_remove(index);
                    }
                }
            }
            assert!(held.is_empty());
        }
    }

    #[test]
    fn bind_failure_retains_the_armed_owner_for_reset_retry() {
        for focus in [false, true] {
            let fixture = Fixture::new();
            let plan = fixture.plan().unwrap();
            let gate = Arc::new(StartGate::new());
            let session = gate.request();
            let cable = MatrixSink::default();
            let monitor = MatrixSink::default();
            let armed = plan
                .arm(
                    Reader,
                    Arc::clone(&gate),
                    session,
                    Arc::new(AtomicBool::new(false)),
                    |id| match id {
                        "cable" => Ok(cable.clone()),
                        "monitor" => Ok(monitor.clone()),
                        _ => panic!("unexpected endpoint"),
                    },
                )
                .unwrap();
            let target = MatrixTarget {
                focused: Rc::new(Cell::new(focus)),
                events: Backend::default(),
            };
            if focus {
                // Also exercise cancellation after the Start observation
                // but before constructing the performance owner.
                gate.cancel();
            }
            cable.0.borrow_mut().fail_reset = true;
            let result =
                armed.bind_with_recovery(target.clone(), MatrixTime::default(), |error, stop| {
                    assert!(stop().is_err());
                    assert_eq!(monitor.0.borrow().resets, 1);
                    cable.0.borrow_mut().fail_reset = false;
                    stop().unwrap();
                    error
                });
            assert!(result.is_err());
            assert!(target.events.0.borrow().is_empty());
            assert_eq!(cable.0.borrow().resets, 2);
            assert_eq!(monitor.0.borrow().resets, 1);
            assert!(cable.0.borrow().accepted.is_empty());
        }
    }

    #[test]
    fn integrated_modes_render_both_tails_and_complete_without_stuck_keys() {
        for mode in [Mode::Automatic, Mode::Continuous, Mode::Chords] {
            for (offset, frames) in [(100, 8000), (-100, 30_000)] {
                // Each fixture fits the bounded decoder prefill. Playback
                // progression is deterministic, not a throughput benchmark.
                let mut m = Matrix::new(mode, offset, frames);
                m.start();
                for _ in 0..500 {
                    if m.performance.cleanup_confirmed() {
                        break;
                    }
                    if m.performance.waiting_for_chord() {
                        let notes: Vec<_> = m.performance.manual_chord().collect();
                        assert!(!notes.is_empty());
                        for (pitch, _) in notes {
                            m.performance
                                .manual_note(m.session, pitch, true, false)
                                .unwrap();
                            m.performance
                                .manual_note(m.session, pitch, false, false)
                                .unwrap();
                        }
                    }
                    m.step();
                }
                assert_eq!(m.performance.stage(), Stage::Completed, "{mode:?}");
                assert_eq!(m.performance.frame(), m.timeline.duration());
                assert!(m.performance.midi_done());
                m.assert_clean();
                let cable = m.cable.0.borrow();
                let monitor = m.monitor.0.borrow();
                assert_eq!(cable.accepted, monitor.accepted);
                assert_eq!(cable.accepted.len() as u64, m.timeline.duration());
                for (frame, &pcm) in cable.accepted.iter().enumerate() {
                    assert_eq!(
                        pcm,
                        if m.timeline.vocal_position(frame as u64).is_some() {
                            123
                        } else {
                            0
                        }
                    );
                }
                if mode != Mode::Automatic {
                    assert_eq!(
                        *m.target.events.0.borrow(),
                        [
                            (PhysicalKey(0x38), Edge::Down),
                            (PhysicalKey(0x12), Edge::Down),
                            (PhysicalKey(0x12), Edge::Up),
                            (PhysicalKey(0x38), Edge::Up),
                        ]
                    );
                }
            }
        }
    }

    #[test]
    fn integrated_modes_pause_cancel_and_focus_loss_never_submit_after_cleanup() {
        for mode in [Mode::Automatic, Mode::Continuous, Mode::Chords] {
            // Test cancellation before E, during E, and at a paused
            // transport with both devices prepared.
            for phase in 0..3 {
                let mut m = Matrix::new(mode, 0, 8000);
                match phase {
                    0 => {
                        m.performance.start(true).unwrap();
                        m.poll_at(999);
                    }
                    1 => {
                        m.performance.start(true).unwrap();
                        m.poll_at(1000);
                    }
                    _ => {
                        m.start();
                        m.performance.toggle_pause(m.session).unwrap();
                        assert_eq!(m.performance.stage(), Stage::Paused);
                        assert!(m.performance.voice_held());
                    }
                }
                if phase == 1 {
                    m.target.focused.set(false);
                } else {
                    m.gate.cancel();
                }
                assert!(m.performance.poll().is_err());
                m.assert_clean();
                let submitted = m.cable.0.borrow().accepted.len();
                let edges = m.target.events.0.borrow().len();
                m.poll_at(10_000);
                m.performance.stop(m.session).unwrap();
                assert_eq!(m.cable.0.borrow().accepted.len(), submitted);
                assert_eq!(m.target.events.0.borrow().len(), edges);
                assert!(m.performance.start(true).is_err());
            }
        }
    }

    #[test]
    fn stale_identity_disabled_track_changed_tempo_and_shortcut_conflict_are_rejected() {
        let mut fixture = Fixture::new();
        let wrong = SongIdentity {
            id: 2,
            digest: [7; 32],
        };
        assert!(
            Plan::prepare(
                wrong,
                &fixture.binding,
                &fixture.profile,
                &fixture.review,
                Mapping::Virtual,
                44_100,
                &[]
            )
            .is_err()
        );
        fixture.binding.settings.enabled = false;
        assert!(fixture.plan().is_err());
        fixture.binding.settings.enabled = true;
        fixture.review.report.speed = 80;
        assert!(fixture.plan().is_err());
        fixture.review.report.speed = 100;
        assert!(
            Plan::prepare(
                fixture.binding.song(),
                &fixture.binding,
                &fixture.profile,
                &fixture.review,
                Mapping::Virtual,
                44_100,
                &[PhysicalKey(0x40)]
            )
            .is_err()
        );
    }

    #[test]
    fn all_modes_refuse_cancelled_preparation_and_only_continuous_owns_guidance() {
        let mut fixture = Fixture::new();
        let stop = AtomicBool::new(false);
        for mode in [Mode::Automatic, Mode::Continuous, Mode::Chords] {
            fixture.profile.mode = mode;
            stop.store(true, Ordering::Release);
            assert!(matches!(
                Plan::prepare_cancellable(
                    fixture.binding.song(),
                    &fixture.binding,
                    &fixture.profile,
                    &fixture.review,
                    Mapping::Virtual,
                    44_100,
                    &[],
                    &stop,
                ),
                Err("Подготовка музыкальной партии отменена.")
            ));
            stop.store(false, Ordering::Release);
            let plan = fixture.plan().unwrap();
            assert_eq!(plan.continuous_cue.is_some(), mode == Mode::Continuous);
            if let Some(cue) = &plan.continuous_cue {
                assert_eq!(cue.at(0).keys().collect::<Vec<_>>(), [60]);
            }
            let gate = Arc::new(StartGate::new());
            let session = gate.request();
            let mut armed = plan
                .arm(
                    Reader,
                    gate,
                    session,
                    Arc::new(AtomicBool::new(false)),
                    |_| Ok(Device::default()),
                )
                .unwrap();
            assert_eq!(
                armed.take_continuous_cue().is_some(),
                mode == Mode::Continuous
            );
            assert!(armed.take_continuous_cue().is_none());
            armed.stop().unwrap();
        }
    }

    #[test]
    fn cancelled_arming_never_calls_device_factory() {
        let fixture = Fixture::new();
        let plan = fixture.plan().unwrap();
        let gate = Arc::new(StartGate::new());
        let session = gate.request();
        gate.cancel();
        let faults = FaultLog::default();
        let result = plan.arm_with_faults::<Reader, Device>(
            Reader,
            gate,
            session,
            Arc::new(AtomicBool::new(false)),
            |_| panic!("cancelled device open"),
            faults.clone(),
        );
        assert!(result.is_err());
        assert!(faults.snapshot().is_empty());
    }

    #[test]
    fn typed_endpoint_open_fault_is_not_replaced_by_the_stop_it_triggers() {
        let fixture = Fixture::new();
        for fail_monitor in [false, true] {
            let gate = Arc::new(StartGate::new());
            let session = gate.request();
            let cancel = Arc::new(AtomicBool::new(false));
            let faults = FaultLog::default();
            let result = fixture.plan().unwrap().arm_with_faults_cancellable(
                Reader,
                gate,
                session,
                Arc::clone(&cancel),
                |id| {
                    if (id == "monitor") == fail_monitor {
                        cancel.store(true, Ordering::Release);
                        Err("endpoint open failed before Stop".into())
                    } else {
                        Ok(Device::default())
                    }
                },
                faults.clone(),
            );
            assert_eq!(
                result.err(),
                Some(OperationError::Fault(
                    "endpoint open failed before Stop".into()
                ))
            );
            assert_eq!(
                faults.snapshot().iter().collect::<Vec<_>>(),
                [if fail_monitor {
                    Fault::MonitorOpen
                } else {
                    Fault::CableOpen
                }]
            );
        }
    }

    #[test]
    fn changed_source_duration_is_a_fault_even_when_observation_also_sets_stop() {
        struct ChangedReader(Arc<AtomicBool>);
        impl VocalRead for ChangedReader {
            fn frames(&self) -> u64 {
                self.0.store(true, Ordering::Release);
                44_099
            }
            fn read_at(&mut self, _: u64, _: &mut [i16], _: &AtomicBool) -> Result<usize, String> {
                panic!("invalid duration must not decode")
            }
        }
        let fixture = Fixture::new();
        let gate = Arc::new(StartGate::new());
        let session = gate.request();
        let cancel = Arc::new(AtomicBool::new(false));
        let faults = FaultLog::default();
        let result = fixture
            .plan()
            .unwrap()
            .arm_with_faults_cancellable::<_, Device>(
                ChangedReader(Arc::clone(&cancel)),
                gate,
                session,
                Arc::clone(&cancel),
                |_| panic!("invalid duration must not open endpoints"),
                faults.clone(),
            );
        assert!(matches!(result, Err(OperationError::Fault(_))));
        assert!(cancel.load(Ordering::Acquire));
        assert_eq!(
            faults.snapshot().iter().collect::<Vec<_>>(),
            [Fault::SourceInvariant]
        );
    }

    #[test]
    fn typed_bind_preserves_exact_cancellation_or_target_fault_while_retaining_cleanup_owner() {
        for focus in [false, true] {
            let fixture = Fixture::new();
            let gate = Arc::new(StartGate::new());
            let session = gate.request();
            let cable = MatrixSink::default();
            let monitor = MatrixSink::default();
            let armed = fixture
                .plan()
                .unwrap()
                .arm(
                    Reader,
                    Arc::clone(&gate),
                    session,
                    Arc::new(AtomicBool::new(false)),
                    |id| {
                        Ok(if id == "cable" {
                            cable.clone()
                        } else {
                            monitor.clone()
                        })
                    },
                )
                .unwrap();
            gate.cancel();
            let target = MatrixTarget {
                focused: Rc::new(Cell::new(focus)),
                events: Backend::default(),
            };
            let result = armed.bind_with_recovery_cancellable(
                target.clone(),
                MatrixTime::default(),
                |error, stop| {
                    assert_eq!(matches!(error, OperationError::Cancelled), focus);
                    stop().unwrap();
                    assert_eq!(cable.0.borrow().resets, 1);
                    assert_eq!(monitor.0.borrow().resets, 1);
                    error
                },
            );
            assert_eq!(matches!(result, Err(OperationError::Cancelled)), focus);
            assert!(result.is_err());
            assert!(target.events.0.borrow().is_empty());
            assert!(cable.0.borrow().accepted.is_empty());
            assert_eq!(cable.0.borrow().resets, 1);
        }
    }

    #[test]
    fn cancellation_during_monitor_open_cannot_prepare_the_output_or_publish_an_owner() {
        let fixture = Fixture::new();
        let gate = Arc::new(StartGate::new());
        let session = gate.request();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut opened = Vec::new();
        let result = fixture.plan().unwrap().arm(
            Reader,
            Arc::clone(&gate),
            session,
            Arc::clone(&cancel),
            |id| {
                opened.push(id.to_owned());
                if id == "monitor" {
                    cancel.store(true, Ordering::Release);
                }
                Ok(Device::default())
            },
        );
        assert!(result.is_err());
        assert_eq!(opened, ["cable", "monitor"]);
        assert!(cancel.load(Ordering::Acquire));
    }

    #[test]
    fn failed_explicit_endpoint_open_keeps_typed_observation_without_an_armed_output() {
        let fixture = Fixture::new();
        for fail_monitor in [false, true] {
            let gate = Arc::new(StartGate::new());
            let session = gate.request();
            let faults = FaultLog::default();
            let result = fixture.plan().unwrap().arm_with_faults(
                Reader,
                gate,
                session,
                Arc::new(AtomicBool::new(false)),
                |id| {
                    if (id == "monitor") == fail_monitor {
                        Err("fixture private endpoint identifier".into())
                    } else {
                        Ok(Device::default())
                    }
                },
                faults.clone(),
            );
            assert!(result.is_err());
            assert_eq!(
                faults.snapshot().iter().collect::<Vec<_>>(),
                [if fail_monitor {
                    Fault::MonitorOpen
                } else {
                    Fault::CableOpen
                }]
            );
        }
    }
}
