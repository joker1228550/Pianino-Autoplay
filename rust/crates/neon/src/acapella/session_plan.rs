//! Assemble the real session from the immutable prepared score, its
//! saved vocal binding, explicit route and current physical commands.
//! Preparing/arming opens no game input and submits no PCM.

use super::{
    audio::{Route, Timeline, VocalRead, output::VocalOutput},
    binding::{Binding, SongIdentity},
    input::{InputBackend, Ledger},
    launch::{Config, TransportKeys},
    manual_sync::ManualPlan,
    performance::{Clock, Performance},
    profile::{Mode, Profile},
    scheduler::{Driver, KeyPlan},
    voice_key::PhysicalKey,
};
use crate::keys::Mapping;
use pianino_assist::majestic::{Layout, Review};
use pianino_output::{Sink, StartGate};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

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
        if binding.song() != expected || !binding.settings.enabled {
            return Err("Нет включённой привязки для текущей композиции.");
        }
        if binding.settings.volume > 100 || review.report.speed != 100 {
            return Err("Проверьте громкость и сохранение исходного темпа.");
        }
        profile.validate(occupied)?;
        let route = profile.route()?;
        let layout = mapping.preparation();
        let offset = binding.settings.offset_ms;
        let (timeline, execution) = match profile.mode {
            Mode::Automatic => {
                let plan =
                    KeyPlan::prepare(review, &layout, vocal_frames, offset, profile.correction_ms)?;
                let timeline = plan.timeline();
                (
                    timeline,
                    Execution::Automatic(Box::new(plan.driver(profile.max_late_ms)?)),
                )
            }
            Mode::Continuous | Mode::Chords => {
                let corrected = offset
                    .checked_sub(profile.correction_ms)
                    .ok_or("Слишком большое смещение вокала.")?;
                let timeline = Timeline::from_midi(&review.song, vocal_frames, corrected)?;
                let manual = ManualPlan::prepare(&review.song, mapping, timeline)?;
                let mode = if profile.mode == Mode::Chords {
                    Execution::Chords(manual)
                } else {
                    Execution::Continuous
                };
                (timeline, mode)
            }
        };
        // Reject a very large offset or malformed file rather than hold
        // an open microphone indefinitely. Same 24-hour limit as the
        // prepared physical event plan, including both track tails.
        if timeline.duration() > 24 * 3600 * u64::from(pianino_preview::RATE) {
            return Err("Общая длительность выступления превышает 24 часа.");
        }
        let mut shortcuts = occupied.to_vec();
        shortcuts.extend([
            profile.commands.start,
            profile.commands.pause,
            profile.commands.stop,
        ]);
        Ok(Self {
            config: profile.config,
            commands: profile.commands,
            layout,
            route,
            timeline,
            execution,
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
        mut open: impl FnMut(&str) -> Result<S, String>,
    ) -> Result<Armed<R, S>, String> {
        let live = || gate.is_current(session) && !cancel.load(Ordering::Acquire);
        if !live() || reader.frames() != self.timeline.vocal_frames() {
            return Err("Подготовка отменена или длительность дорожки изменилась.".into());
        }
        let cable = open(self.route.vocal())?;
        if !live() {
            return Err("Подготовка отменена.".into());
        }
        let monitor = self.route.monitor().map(&mut open).transpose()?;
        let mut output =
            VocalOutput::prepare(reader, self.timeline, cable, monitor, gate, session, cancel)?;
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

    pub fn check_health(&mut self) -> Result<(), String> {
        self.output.check_quiet_health()
    }

    pub fn stop(&mut self) -> Result<(), String> {
        self.output.stop()
    }

    pub fn bind<B: InputBackend, C: Clock>(
        self,
        target: B,
        clock: C,
    ) -> Result<Performance<B, VocalOutput<R, S>, C>, String> {
        let config = self.plan.config;
        let keys = Ledger::new(
            target,
            self.output.session(),
            config.voice,
            config.interaction,
            config.automatic_interaction,
            &self.plan.layout,
            &self.plan.shortcuts,
        )?;
        let mut performance = Performance::new(keys, self.output, clock, config)?;
        match self.plan.execution {
            Execution::Automatic(driver) => performance.install_driver(*driver)?,
            Execution::Continuous => performance.install_manual_continuous()?,
            Execution::Chords(plan) => performance.install_manual_synchronized(plan)?,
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
) -> Result<WindowsArmed, String> {
    // Verify cheap metadata before decoding a potentially large file.
    if binding.song() != expected || !binding.settings.enabled {
        return Err("Нет включённой привязки для текущей композиции.".into());
    }
    profile.validate(&[])?;
    profile.route()?;
    if review.report.speed != 100 || !gate.is_current(session) {
        return Err("Нужен исходный темп и актуальная сессия.".into());
    }
    let captured = binding.clone();
    let reader = super::audio::prefetch::PrefetchedVocal::prepare(
        move |stop| super::audio::analysis::PreparedVocal::open(captured, stop),
        &cancel,
    )?;
    let plan = Plan::prepare(
        expected,
        &binding,
        profile,
        review,
        mapping,
        reader.frames(),
        &[],
    )?;
    plan.arm(
        reader,
        gate,
        session,
        cancel,
        pianino_output::wasapi::Wasapi::open_endpoint,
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
            assert_eq!(armed.commands().stop, PhysicalKey(0x40));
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
    fn cancelled_arming_never_calls_device_factory() {
        let fixture = Fixture::new();
        let plan = fixture.plan().unwrap();
        let gate = Arc::new(StartGate::new());
        let session = gate.request();
        gate.cancel();
        let result = plan.arm::<Reader, Device>(
            Reader,
            gate,
            session,
            Arc::new(AtomicBool::new(false)),
            |_| panic!("cancelled device open"),
        );
        assert!(result.is_err());
    }
}
