//! Read-only investigation: all transports, the scheduler, the ledger and
//! their error conversions come from the unchanged production dependency.
//! Only external key/audio/clock responses are deterministic fixtures.
#[cfg(test)]
mod tests {
    use pianino_assist::majestic::{self, Key, Layout, Tempo};
    use pianino_neon::acapella::{
        audio::Timeline,
        input::{Edge, InputBackend, Ledger},
        launch::{Config, Stage},
        midi_only::{State as MidiState, Transport},
        operation::OperationError,
        performance::{Clock, Performance, VocalPort},
        scheduler::KeyPlan,
        voice_key::{PhysicalKey, VoiceKey},
    };
    use pianino_output::{State as AudioState, Status};
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        sync::atomic::{AtomicBool, Ordering},
    };

    const NOTE: PhysicalKey = PhysicalKey(30);
    const VOICE: PhysicalKey = PhysicalKey(0x42);
    const INTERACT: PhysicalKey = PhysicalKey(0x12);

    #[derive(Default)]
    struct Observed {
        focus: Cell<bool>,
        stop: AtomicBool,
        cancel_on_down: Cell<Option<PhysicalKey>>,
        fault_on_down: Cell<bool>,
        fault_on_read: Cell<bool>,
        fault_on_up: Cell<bool>,
        endpoint_fault: Cell<bool>,
        edges: RefCell<Vec<(PhysicalKey, Edge)>>,
        held: RefCell<Vec<PhysicalKey>>,
    }
    impl Observed {
        fn new() -> Rc<Self> {
            Rc::new(Self {
                focus: Cell::new(true),
                ..Self::default()
            })
        }
        fn stopped(&self) -> bool {
            self.stop.load(Ordering::Acquire)
        }
        fn cancel(&self) {
            self.stop.store(true, Ordering::Release);
        }
    }

    #[derive(Clone)]
    struct Backend(Rc<Observed>);
    impl InputBackend for Backend {
        fn target_current(&self) -> bool {
            // Matches BrokerInput's legacy conjunction. The retained target
            // stays focused; only the coordinator/helper eligibility changes.
            self.0.focus.get() && !self.0.stopped()
        }
        fn check_target(&self) -> Result<(), OperationError> {
            if !self.0.focus.get() {
                return Err(OperationError::Fault("fixture actual focus lost".into()));
            }
            OperationError::check_stop(&self.0.stop)
        }
        fn already_down(&self, _: PhysicalKey) -> Result<bool, String> {
            if self.0.fault_on_read.replace(false) {
                self.0.cancel();
                return Err("fixture physical read fault".into());
            }
            Ok(false)
        }
        fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
            self.send_cancellable(key, edge).map_err(String::from)
        }
        fn send_cancellable(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), OperationError> {
            if edge == Edge::Down {
                OperationError::check_stop(&self.0.stop)?;
                if self.0.fault_on_down.replace(false) {
                    self.0.cancel();
                    return Err(OperationError::Fault("fixture missing Down ACK".into()));
                }
                self.0.edges.borrow_mut().push((key, edge));
                self.0.held.borrow_mut().push(key);
                if self.0.cancel_on_down.get() == Some(key) {
                    self.0.cancel_on_down.set(None);
                    self.0.cancel();
                }
                Ok(())
            } else {
                if self.0.fault_on_up.get() {
                    return Err(OperationError::Fault("fixture missing Up ACK".into()));
                }
                self.0.edges.borrow_mut().push((key, edge));
                self.0.held.borrow_mut().retain(|&held| held != key);
                Ok(())
            }
        }
    }

    fn layout() -> Layout {
        let mut layout = [None; 128];
        layout[60] = Some(Key {
            code: 30,
            shift: false,
        });
        layout
    }
    fn midi() -> (Transport<Backend>, Rc<Observed>) {
        // Original one-note exercise: C4 at100ms, release at200ms.
        const MIDI: &[u8] = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk\0\0\0\x0c\x60\x90\x3c\x40\x60\x80\x3c\0\0\xff\x2f\0";
        let project = pianino_midi::Project::open(MIDI).unwrap();
        let review = majestic::prepare(&project, &layout(), Tempo::Keep).unwrap();
        let plan = KeyPlan::prepare_midi_only(&review, &layout()).unwrap();
        let observed = Observed::new();
        let ledger =
            Ledger::new_music_only(Backend(Rc::clone(&observed)), 1, &layout(), &[]).unwrap();
        let mut transport = Transport::new(ledger, plan.driver(50).unwrap()).unwrap();
        transport.start(0, true).unwrap();
        (transport, observed)
    }

    #[test]
    fn midi_stop_inside_clock_callback_is_not_a_focus_fault() {
        let (mut transport, observed) = midi();
        assert!(!observed.stopped(), "the live loop just admitted this call");
        let result = transport.tick(|| {
            observed.cancel();
            100_000_000
        });
        assert!(observed.focus.get());
        assert!(observed.edges.borrow().is_empty());
        assert!(transport.cleanup_confirmed());
        eprintln!(
            "MIDI_CANCEL_CALLBACK result={result:?} state={:?}",
            transport.state()
        );
        assert_ne!(
            transport.state(),
            MidiState::Faulted,
            "explicit cancellation with unchanged focus was classified as a fault"
        );
    }

    #[test]
    fn midi_positive_down_ack_then_stop_retains_and_releases_owned_key_without_fault() {
        let (mut transport, observed) = midi();
        observed.cancel_on_down.set(Some(NOTE));
        let result = transport.tick(|| 100_000_000);
        assert_eq!(
            *observed.edges.borrow(),
            [(NOTE, Edge::Down), (NOTE, Edge::Up)]
        );
        assert!(observed.focus.get() && observed.held.borrow().is_empty());
        assert!(transport.cleanup_confirmed());
        eprintln!(
            "MIDI_CANCEL_AFTER_ACK result={result:?} state={:?} delivered={}",
            transport.state(),
            transport.stats().delivered
        );
        assert_ne!(
            transport.state(),
            MidiState::Faulted,
            "the typed post-ACK Cancelled was flattened into Faulted"
        );
    }

    #[test]
    fn midi_real_focus_read_and_down_ack_faults_survive_a_concurrent_stop() {
        let (mut transport, observed) = midi();
        observed.focus.set(false);
        observed.cancel();
        assert!(transport.tick(|| 100_000_000).is_err());
        assert_eq!(transport.state(), MidiState::Faulted);
        for fault_on_read in [true, false] {
            let (mut transport, observed) = midi();
            observed.fault_on_read.set(fault_on_read);
            observed.fault_on_down.set(!fault_on_read);
            let result = transport.tick(|| 100_000_000);
            let expected = if fault_on_read {
                "fixture physical read fault"
            } else {
                "fixture missing Down ACK"
            };
            assert_eq!(result, Err(expected.into()));
            assert!(observed.stopped() && observed.focus.get());
            assert!(observed.edges.borrow().is_empty());
            assert_eq!(transport.state(), MidiState::Faulted);
        }
    }

    #[test]
    fn midi_missing_up_ack_after_accepted_down_cannot_confirm_cleanup() {
        let (mut transport, observed) = midi();
        observed.cancel_on_down.set(Some(NOTE));
        observed.fault_on_up.set(true);
        let result = transport.tick(|| 100_000_000);
        assert!(result.is_err());
        assert_eq!(*observed.edges.borrow(), [(NOTE, Edge::Down)]);
        assert_eq!(*observed.held.borrow(), [NOTE]);
        assert!(!transport.cleanup_confirmed());
        assert_eq!(transport.stop(), Err("fixture missing Up ACK".into()));
        observed.fault_on_up.set(false);
        transport.stop().unwrap();
        assert_eq!(
            *observed.edges.borrow(),
            [(NOTE, Edge::Down), (NOTE, Edge::Up)]
        );
        assert!(transport.cleanup_confirmed() && observed.held.borrow().is_empty());
    }

    #[test]
    fn transport_command_read_fault_cannot_be_erased_by_its_post_read_stop() {
        use pianino_neon::acapella::midi_only::{MidiCommands, MidiControls};
        let observed = Observed::new();
        observed.fault_on_read.set(true);
        let mut controls = MidiControls::default();
        let result = controls.sample(
            &Backend(Rc::clone(&observed)),
            MidiCommands::from_shortcuts([0x71, 0, 0]),
        );
        assert!(observed.stopped() && observed.focus.get());
        assert_eq!(
            result,
            Err("fixture physical read fault".into()),
            "MIDI command sampling erased an already returned read fault"
        );
    }

    #[test]
    fn vocal_command_read_fault_cannot_be_erased_by_its_post_read_stop() {
        use pianino_neon::acapella::{launch::TransportKeys, live_input::Controls};
        let observed = Observed::new();
        observed.fault_on_read.set(true);
        let mut controls = Controls::default();
        let keys = TransportKeys {
            start: Some(PhysicalKey(0x3c)),
            pause: None,
            stop: None,
        };
        let result = controls.sample(&Backend(Rc::clone(&observed)), keys);
        assert!(observed.stopped() && observed.focus.get());
        assert_eq!(
            result,
            Err("fixture physical read fault".into()),
            "P09 command sampling erased an already returned read fault"
        );
    }

    #[test]
    fn manual_note_read_fault_is_not_replaced_by_a_false_focus_fault() {
        use pianino_neon::{acapella::live_input::Notes, keys::Mapping};
        let observed = Observed::new();
        observed.fault_on_read.set(true);
        let mut notes = Notes::new(Mapping::Virtual);
        let result = notes.sample(&Backend(Rc::clone(&observed)));
        assert!(observed.stopped() && observed.focus.get());
        assert_eq!(
            result,
            Err("fixture physical read fault".into()),
            "manual note sampling replaced the first fault after explicit Stop"
        );
    }

    #[derive(Clone)]
    struct Time(Rc<Cell<u64>>);
    impl Clock for Time {
        fn now_ms(&self) -> u64 {
            self.0.get()
        }
    }

    struct Audio {
        observed: Rc<Observed>,
        state: AudioState,
        timeline: Timeline,
    }
    impl VocalPort for Audio {
        fn session(&self) -> u64 {
            1
        }
        fn current(&self) -> bool {
            self.state != AudioState::Stopped
        }
        fn status(&self) -> Status {
            Status {
                state: self.state,
                position: 0,
                duration: self.timeline.duration(),
                queued: 0,
            }
        }
        fn timeline(&self) -> Timeline {
            self.timeline
        }
        fn clock_frame(&self) -> Result<u64, String> {
            Ok(0)
        }
        fn set_fence(&mut self, _: u64) -> Result<(), String> {
            Ok(())
        }
        fn at_fence(&self) -> bool {
            false
        }
        fn quiet_health(&mut self) -> Result<(), String> {
            if self.observed.endpoint_fault.get() {
                self.observed.cancel();
                Err("fixture endpoint fault".into())
            } else {
                Ok(())
            }
        }
        fn start(&mut self) -> Result<bool, String> {
            self.state = AudioState::Playing;
            Ok(true)
        }
        fn pause(&mut self) -> Result<(), String> {
            self.state = AudioState::Paused;
            Ok(())
        }
        fn resume(&mut self) -> Result<bool, String> {
            self.state = AudioState::Playing;
            Ok(true)
        }
        fn begin_seek(&mut self, _: u64, _: u64) -> Result<(), String> {
            Ok(())
        }
        fn poll_seek(&mut self) -> Result<bool, String> {
            Ok(true)
        }
        fn pump(&mut self) -> Result<bool, String> {
            Ok(true)
        }
        fn stop(&mut self) -> Result<(), String> {
            self.state = AudioState::Stopped;
            Ok(())
        }
    }
    fn vocal() -> (Performance<Backend, Audio, Time>, Rc<Observed>) {
        let observed = Observed::new();
        let voice = VoiceKey::validate(VOICE, INTERACT, &[]).unwrap();
        let config = Config {
            voice,
            interaction: INTERACT,
            automatic_interaction: false,
            seating_ms: 0,
        };
        let ledger = Ledger::new(
            Backend(Rc::clone(&observed)),
            1,
            voice,
            INTERACT,
            false,
            &layout(),
            &[],
        )
        .unwrap();
        let audio = Audio {
            observed: Rc::clone(&observed),
            state: AudioState::Ready,
            timeline: Timeline::new(44100, 44100, 0).unwrap(),
        };
        let performance =
            Performance::new(ledger, audio, Time(Rc::new(Cell::new(0))), config).unwrap();
        (performance, observed)
    }

    #[test]
    fn vocal_stop_between_live_guard_and_poll_is_not_target_or_audio_failure() {
        let (mut performance, observed) = vocal();
        performance.start(true).unwrap();
        assert!(!observed.stopped());
        observed.cancel();
        let result = performance.poll();
        assert!(observed.focus.get());
        assert_eq!(
            *observed.edges.borrow(),
            [(VOICE, Edge::Down), (VOICE, Edge::Up)]
        );
        assert!(performance.cleanup_confirmed() && observed.held.borrow().is_empty());
        eprintln!(
            "VOCAL_CANCEL_BEFORE_POLL result={result:?} stage={:?}",
            performance.stage()
        );
        assert_ne!(
            performance.stage(),
            Stage::Error,
            "the explicit Stop became a source/focus error"
        );
    }

    #[test]
    fn vocal_positive_voice_ack_then_stop_keeps_cancellation_distinct() {
        let (mut performance, observed) = vocal();
        observed.cancel_on_down.set(Some(VOICE));
        let result = performance.start(true);
        assert!(observed.focus.get());
        assert_eq!(
            *observed.edges.borrow(),
            [(VOICE, Edge::Down), (VOICE, Edge::Up)]
        );
        assert!(performance.cleanup_confirmed() && observed.held.borrow().is_empty());
        eprintln!(
            "VOCAL_CANCEL_AFTER_ACK result={result:?} stage={:?}",
            performance.stage()
        );
        assert_ne!(
            performance.stage(),
            Stage::Error,
            "the typed Cancelled was flattened by the voice String API"
        );
    }

    #[test]
    fn vocal_actual_endpoint_fault_remains_a_fault_when_it_also_triggers_stop() {
        let (mut performance, observed) = vocal();
        performance.start(true).unwrap();
        observed.endpoint_fault.set(true);
        assert_eq!(performance.poll(), Err("fixture endpoint fault".into()));
        assert!(observed.stopped() && observed.focus.get());
        assert_eq!(performance.stage(), Stage::Error);
        assert_eq!(
            *observed.edges.borrow(),
            [(VOICE, Edge::Down), (VOICE, Edge::Up)]
        );
        assert!(performance.cleanup_confirmed());
    }
}
