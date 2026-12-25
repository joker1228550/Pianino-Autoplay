use pianino_output::{DeviceClock, Engine, Output, Sink, Source, StartGate, State};
use pianino_preview::{Preview, bank::Bank};

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

struct Ramp {
    cursor: u64,
    length: u64,
}

impl Source for Ramp {
    fn duration(&self) -> u64 {
        self.length
    }

    fn begin(&mut self) {}

    fn rewind(&mut self) {
        self.cursor = 0;
    }

    fn fill(&mut self, dst: &mut [i16]) -> usize {
        for s in dst.iter_mut() {
            self.cursor += 1;
            assert!(self.cursor <= self.length);
            *s = self.cursor as i16;
        }
        dst.len()
    }
}

#[derive(Default)]
struct Pipe {
    slots: usize,
    clock: Option<DeviceClock>,
    queue: VecDeque<i16>,
    played: Vec<i16>,
    running: bool,
    starts: usize,
    submits: usize,
    resets: usize,
    invalid_padding: bool,
    lose_submit: bool,
    fail_on: &'static str,
    cancel: Option<Rc<StartGate>>,
    reset_hook: Option<Box<dyn FnOnce()>>,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Pipe>>);

impl Fake {
    fn new(slots: usize) -> Self {
        let sink = Self::default();
        sink.0.borrow_mut().slots = slots;
        sink
    }

    fn consume(&self, count: usize) {
        let mut p = self.0.borrow_mut();
        if p.running {
            for _ in 0..count {
                let Some(v) = p.queue.pop_front() else { break };
                p.played.push(v);
            }
        }
    }

    fn fault(&self, operation: &'static str) -> Result<(), String> {
        if self.0.borrow().fail_on == operation {
            Err(operation.to_owned())
        } else {
            Ok(())
        }
    }
}

impl Sink for Fake {
    fn capacity(&self) -> usize {
        self.0.borrow().slots
    }

    fn clock(&self) -> Result<Option<DeviceClock>, String> {
        self.fault("clock")?;
        Ok(self.0.borrow().clock)
    }

    fn padding(&self) -> Result<usize, String> {
        self.fault("padding")?;
        let p = self.0.borrow();
        Ok(if p.invalid_padding {
            usize::MAX
        } else {
            p.queue.len()
        })
    }

    fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
        self.fault("submit")?;
        let mut p = self.0.borrow_mut();
        assert!(pcm.len() + p.queue.len() <= p.slots);
        assert!(!pcm.is_empty());
        p.submits += 1;
        if !p.lose_submit {
            p.queue.extend(pcm);
        }
        if let Some(gate) = p.cancel.take() {
            gate.cancel();
        }
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        self.fault("start")?;
        let mut p = self.0.borrow_mut();
        assert!(!p.queue.is_empty());
        p.starts += 1;
        p.running = true;
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        self.fault("pause")?;
        self.0.borrow_mut().running = false;
        Ok(())
    }

    fn reset(&mut self) -> Result<(), String> {
        self.0.borrow_mut().resets += 1;
        self.fault("reset")?;
        let mut p = self.0.borrow_mut();
        p.running = false;
        p.queue.clear();
        let hook = p.reset_hook.take();
        drop(p);
        if let Some(hook) = hook {
            hook();
        }
        Ok(())
    }
}

fn example(length: u64, slots: usize) -> (Fake, Engine<Ramp, Fake>) {
    let device = Fake::new(slots);
    let source = Ramp { cursor: 0, length };
    let player = Engine::new(source, device.clone()).unwrap();
    (device, player)
}

#[test]
fn pause_in_fill_and_drain_preserves_all_pcm_and_finishes_only_once() {
    let (d, mut p) = example(23, 7);
    p.play().unwrap();
    assert_eq!(p.status().position, 0);
    assert_eq!(p.status().queued, 7);
    for expected in [3, 6, 9, 12, 15, 18, 21] {
        d.consume(3);
        p.pause().unwrap();
        let frozen = p.status();
        assert_eq!(frozen.position, expected);
        assert_eq!(frozen.state, State::Paused);
        d.consume(999);
        assert!(!p.pump().unwrap());
        assert_eq!(p.status(), frozen);
        p.play().unwrap();
        assert!(!p.pump().unwrap());
    }
    d.consume(20);
    p.pause().unwrap();
    assert_eq!(p.status().queued, 0);
    assert!(!p.pump().unwrap());
    p.play().unwrap();
    assert!(p.pump().unwrap());
    assert_eq!(p.status().state, State::Finished);
    assert_eq!(p.status().position, 23);
    assert!(!p.pump().unwrap());
    assert_eq!(d.0.borrow().played, (1_i16..=23).collect::<Vec<_>>());
    p.play().unwrap();
    assert_eq!(p.status().position, 0);
    assert_eq!(d.0.borrow().queue.front(), Some(&1));
}

#[test]
fn stop_is_terminal_for_the_cancelled_session_even_in_drain() {
    for length in [2, 5, 17] {
        let (d, mut p) = example(length, 5);
        p.play().unwrap();
        d.consume(1);
        p.stop().unwrap();
        d.consume(100);
        assert!(!p.pump().unwrap());
        assert_eq!(p.status().state, State::Stopped);
        assert_eq!(p.status().position, 0);
        assert_eq!(p.status().queued, 0);
        assert_eq!(d.0.borrow().played, [1]);
        p.play().unwrap();
        p.pause().unwrap();
        p.stop().unwrap();
        assert!(d.0.borrow().queue.is_empty());
    }
}

#[test]
fn invalidated_open_and_cancellation_inside_priming_never_start_the_device() {
    let gate = Rc::new(StartGate::default());
    let cancelled = gate.request();
    gate.cancel();
    let superseded = gate.request();
    let latest = gate.request();
    let (d, mut p) = example(32, 8);
    assert!(!p.play_guarded(&gate, cancelled).unwrap());
    assert!(!p.play_guarded(&gate, superseded).unwrap());
    d.0.borrow_mut().cancel = Some(gate.clone());
    assert!(!p.play_guarded(&gate, latest).unwrap());
    assert_eq!(d.0.borrow().starts, 0);
    assert!(d.0.borrow().queue.is_empty());
    let valid = gate.request();
    assert!(p.play_guarded(&gate, valid).unwrap());
    assert!(!p.play_guarded(&gate, latest).unwrap());
    assert!(d.0.borrow().running);
    drop(p);
    assert!(!d.0.borrow().running);
}

#[test]
fn bad_padding_or_failed_device_never_delivers_success_or_restarts() {
    for op in ["padding", "submit", "pause", "start", "reset", "overflow"] {
        let (d, mut p) = example(9, 3);
        if op != "padding" {
            d.0.borrow_mut().fail_on = op;
        }
        let result = if matches!(op, "pause" | "reset" | "overflow") {
            p.play().unwrap();
            match op {
                "pause" => p.pause(),
                "reset" => p.stop(),
                _ => {
                    d.0.borrow_mut().invalid_padding = true;
                    p.pump().map(|_| ())
                }
            }
        } else if op == "padding" {
            p.play().unwrap();
            d.0.borrow_mut().fail_on = op;
            p.pump().map(|_| ())
        } else {
            p.play()
        };
        assert!(result.is_err(), "{op}");
        assert_eq!(p.status().state, State::Failed);
        assert!(!p.pump().unwrap());
        assert!(p.play().is_err());
    }
}

#[test]
fn priming_that_loses_frames_never_starts_an_empty_device() {
    let (d, mut p) = example(100, 1024);
    d.0.borrow_mut().lose_submit = true;
    assert!(p.play().is_err());
    assert_eq!(p.status().state, State::Failed);
    assert_eq!(p.status().position, 0);
    assert_eq!(d.0.borrow().starts, 0);
    assert!(!p.pump().unwrap());
}

#[test]
fn frozen_queue_loss_or_growth_never_advances_the_clock_or_playlist() {
    for length in [7, 30] {
        for fault in ["lost", "extra", "padding", "resize"] {
            let (d, mut p) = example(length, 7);
            p.play().unwrap();
            d.consume(2);
            p.pause().unwrap();
            {
                let mut device = d.0.borrow_mut();
                match fault {
                    "lost" => device.queue.clear(),
                    "extra" => device.queue.push_back(99),
                    "padding" => device.fail_on = "padding",
                    _ => device.slots = 2,
                }
            }
            assert!(p.play().is_err());
            assert_eq!(p.status().position, 2);
            assert_eq!(p.status().state, State::Failed);
            assert_eq!(p.status().queued, 0);
            assert!(!p.pump().unwrap());
            assert!(p.play().is_err());
            assert_eq!(d.0.borrow().starts, 1);
            assert_eq!(d.0.borrow().played, [1, 2]);
            assert!(d.0.borrow().queue.is_empty());
        }
    }
}

#[test]
fn capacity_changes_before_priming_or_during_play_require_a_fresh_endpoint() {
    for running in [false, true] {
        let (d, mut p) = example(40, 8);
        if running {
            p.play().unwrap();
            d.consume(8);
        }
        d.0.borrow_mut().slots = 1;
        if running {
            assert!(p.pump().is_err());
        } else {
            assert!(p.play().is_err());
        }
        assert_eq!(p.status().state, State::Failed);
        assert!(!p.pump().unwrap());
        assert!(!d.0.borrow().running);
        assert_eq!(d.0.borrow().starts, usize::from(running));
    }
}

#[test]
fn bounded_prefill_and_smooth_muting_leave_the_musical_clock_intact() {
    let (d, mut p) = example(9000, 12_000);
    assert!(p.set_volume(101).is_err());
    p.play().unwrap();
    assert_eq!(p.status().queued, 2048);
    p.set_volume(0).unwrap();
    d.consume(2048);
    assert!(!p.pump().unwrap());
    d.consume(2048);
    p.pause().unwrap();
    assert_eq!(p.status().position, 4096);
    let pipe = d.0.borrow();
    assert!(pipe.played[2048] > 0 && pipe.played[2048] < 2049);
    assert!(pipe.played[2300..].iter().all(|s| *s == 0));
}

#[test]
fn endpoints_must_be_empty_and_bounded() {
    for slots in [0, usize::MAX] {
        let device = Fake::new(slots);
        let source = Ramp {
            cursor: 0,
            length: 1,
        };
        assert!(Engine::new(source, device).is_err());
    }
    let device = Fake::new(4);
    device.0.borrow_mut().queue.push_back(3);
    assert!(
        Engine::new(
            Ramp {
                cursor: 0,
                length: 1
            },
            device
        )
        .is_err()
    );
}

// A miniature synthetic bank matching the 66-region PNPIANO1 contract.
fn piano() -> Bank {
    let mut bytes = b"PNPIANO1".to_vec();
    bytes.extend(44_100_i32.to_le_bytes());
    bytes.extend(66_i32.to_le_bytes());
    bytes.extend(0.6_f64.to_le_bytes());
    for (lo, hi) in [(1, 80), (81, 127)] {
        for region in 0..33_i32 {
            let first = 21 + region * 88 / 33;
            let last = 20 + (region + 1) * 88 / 33;
            for v in [first, last, first, lo, hi, 1, 5, 6] {
                bytes.extend(v.to_le_bytes());
            }
            bytes.extend(0.0_f64.to_le_bytes());
            bytes.extend(1.0_f64.to_le_bytes());
            for sample in [500_i16, 1400, 700, -1200, -400, 0] {
                bytes.extend(sample.to_le_bytes());
            }
        }
    }
    Bank::decode(&bytes).unwrap()
}

#[test]
fn real_midi_and_preview_match_uninterrupted_pcm_across_uneven_device_periods() {
    let bank = piano();
    let song = pianino_midi::parse(include_bytes!("../../../fixtures/neon-etude.mid")).unwrap();
    let mut original = Preview::prepare(&song, &bank).unwrap();
    let mut expected = vec![0; original.status().duration as usize];
    original.play();
    assert_eq!(original.render(&mut expected), expected.len());
    let device = Fake::new(997);
    let actual = Preview::prepare(&song, &bank).unwrap();
    let mut out = Output::new(actual, device.clone()).unwrap();
    out.play().unwrap();
    for i in 0..5000 {
        device.consume([317, 211, 449][i % 3]);
        if i % 53 == 10 {
            out.pause().unwrap();
            device.consume(2000);
            assert!(!out.pump().unwrap());
            out.play().unwrap();
        }
        if out.pump().unwrap() {
            break;
        }
    }
    assert_eq!(out.status().state, State::Finished);
    assert_eq!(device.0.borrow().played, expected);
    assert!(!out.pump().unwrap());
}

#[test]
fn practice_pause_discards_queued_keys_and_restores_only_unheard_backing() {
    let bank = piano();
    let song = pianino_midi::parse(include_bytes!("../../../fixtures/neon-etude.mid")).unwrap();
    let part = pianino_preview::practice::split(&song, "easy").unwrap();
    let mut reference = Preview::prepare(&part.backing, &bank).unwrap();
    reference.play();
    let mut pcm = vec![0; 16_384];
    reference.render(&mut pcm);
    let (mut keys, rx) = pianino_preview::live::channel(&part.assigned);
    let live = Preview::prepare_at(&song, &bank, 100, Some(rx)).unwrap();
    let device = Fake::new(1024);
    let mut out = Output::new(live, device.clone()).unwrap();
    out.play().unwrap();
    keys.note(64, true);
    device.consume(1024);
    out.pump().unwrap();
    device.consume(150);
    keys.silence();
    out.pause_session().unwrap();
    let cursor = 1174;
    assert_eq!(out.status().position, cursor as u64);
    assert_eq!(out.status().queued, 0);
    assert_eq!(keys.committed(), 2048);
    assert!(!device.0.borrow().running);
    assert_ne!(&device.0.borrow().played[1024..], &pcm[1024..cursor]);
    device.consume(4000);
    assert_eq!(device.0.borrow().played.len(), cursor);
    out.play().unwrap();
    for _ in 0..12 {
        device.consume(997);
        out.pump().unwrap();
    }
    let d = device.0.borrow();
    assert_eq!(&d.played[cursor..], &pcm[cursor..d.played.len()]);
}

#[test]
fn pause_on_an_empty_device_queue_cannot_resume_a_held_monitor_voice() {
    let bank = piano();
    let song = pianino_midi::parse(include_bytes!("../../../fixtures/dettato.mid")).unwrap();
    let (mut keys, rx) = pianino_preview::live::channel(&vec![true; song.notes.len()]);
    let live = Preview::prepare_at(&song, &bank, 100, Some(rx)).unwrap();
    let device = Fake::new(256);
    let mut out = Output::new(live, device.clone()).unwrap();
    out.play().unwrap();
    device.consume(256);
    keys.note(64, true);
    out.pump().unwrap();
    device.consume(256);
    assert_ne!(device.0.borrow().played[256], 0);
    out.pause_session().unwrap();
    assert_eq!(out.status().position, 512);
    assert_eq!(out.status().queued, 0);
    out.play().unwrap();
    device.consume(256);
    assert!(device.0.borrow().played[512..].iter().all(|&s| s == 0));
}

#[test]
fn cue_is_silent_then_plays_the_exact_suffix_with_bends_and_pedal_tails() {
    use pianino_preview::Tone;
    let bank = std::env::var_os("PIANINO_LOOP_BANK")
        .map(|p| Bank::decode(&std::fs::read(p).unwrap()).unwrap())
        .unwrap_or_else(piano);
    let song = pianino_midi::parse(include_bytes!("../../../fixtures/p06-dusk.mid")).unwrap();
    for tone in [Tone::Classic, Tone::Expressive] {
        let plan = || Preview::prepare_tone(&song, &bank, 100, None, None, tone).unwrap();
        let mut original = plan();
        let frames = original.status().duration;
        let mut pcm = vec![0; frames as usize];
        original.play();
        assert_eq!(original.render(&mut pcm), pcm.len());
        for from in [44_100, 72_765, 220_500, 440_999, frames - 8_024, frames - 1] {
            let device = Fake::new(997);
            let mut out = Output::new(plan(), device.clone()).unwrap();
            assert!(out.cue(frames).is_err());
            out.cue(from).unwrap();
            assert!(device.0.borrow().queue.is_empty());
            assert_eq!(device.0.borrow().starts, 0);
            assert_eq!(out.status().position, from);
            let gate = StartGate::default();
            let id = gate.request();
            assert!(out.play_guarded(&gate, id).unwrap());
            assert!(out.cue(3).is_err());
            device.consume(79);
            out.pause_session().unwrap();
            out.play().unwrap();
            for _ in 0..1000 {
                device.consume(643);
                if out.pump().unwrap() {
                    break;
                }
            }
            assert_eq!(out.status().state, State::Finished);
            assert_eq!(device.0.borrow().played.as_slice(), &pcm[from as usize..]);
        }
    }
}

#[test]
fn repeat_recues_only_a_drained_offline_output_and_never_a_failed_reset() {
    let bank = piano();
    let song = pianino_midi::parse(include_bytes!("../../../fixtures/neon-etude.mid")).unwrap();
    let preview = Preview::prepare_range(&song, &bank, 100, None, 100..1800).unwrap();
    let device = Fake::new(509);
    let mut out = Output::new(preview, device.clone()).unwrap();
    assert!(out.recue_finished(0).is_err());
    out.play().unwrap();
    assert!(out.recue_finished(0).is_err());
    out.pause().unwrap();
    assert!(out.recue_finished(0).is_err());
    out.stop().unwrap();
    assert!(out.recue_finished(0).is_err());
    out.play().unwrap();
    for _ in 0..5 {
        device.consume(509);
        if out.pump().unwrap() {
            break;
        }
    }
    assert_eq!(out.status().state, State::Finished);
    let drained = out.status();
    let gate = StartGate::new();
    assert!(
        out.play_guarded_while(&gate, gate.request(), || true)
            .is_err()
    );
    assert_eq!(out.status(), drained);
    assert!(out.recue_finished(drained.duration).is_err());
    assert_eq!(out.status(), drained);
    let starts = device.0.borrow().starts;
    out.recue_finished(137).unwrap();
    assert_eq!(out.status().state, State::Paused);
    assert_eq!(out.status().position, 137);
    assert!(device.0.borrow().queue.is_empty());
    assert_eq!(device.0.borrow().starts, starts);
    out.play().unwrap();
    device.0.borrow_mut().fail_on = "reset";
    let mut failed = false;
    for _ in 0..5 {
        device.consume(509);
        if out.pump().is_err() {
            failed = true;
            break;
        }
    }
    assert!(failed);
    assert_eq!(out.status().state, State::Failed);
    assert!(out.recue_finished(137).is_err());

    let (_input, rx) = pianino_preview::live::channel(&vec![false; song.notes.len()]);
    let monitored = Preview::prepare_range(&song, &bank, 100, Some(rx), 100..1800).unwrap();
    let device = Fake::new(509);
    let mut out = Output::new(monitored, device.clone()).unwrap();
    out.play().unwrap();
    for _ in 0..5 {
        device.consume(509);
        if out.pump().unwrap() {
            break;
        }
    }
    assert_eq!(out.status().state, State::Finished);
    assert!(out.recue_finished(0).is_err());
    let gate = StartGate::new();
    assert!(
        out.play_guarded_while(&gate, gate.request(), || true)
            .is_err()
    );
}

#[test]
fn broken_clock_during_drain_cannot_signal_a_completed_song() {
    for fault in ["clock", "lost", "backward", "rate", "zero"] {
        let (device, mut player) = example(4, 8);
        let mut sample = DeviceClock {
            position: 300,
            frequency: 44_100,
        };
        device.0.borrow_mut().clock = Some(sample);
        player.play().unwrap();
        device.consume(4);
        match fault {
            "clock" => device.0.borrow_mut().fail_on = fault,
            "backward" => sample.position -= 1,
            "rate" => sample.frequency = 48_000,
            "zero" => sample.frequency = 0,
            _ => {}
        }
        device.0.borrow_mut().clock = (fault != "lost").then_some(sample);
        assert!(player.pump().is_err());
        assert_eq!(player.status().state, State::Failed);
        assert_eq!(player.status().position, 0);
        assert!(!device.0.borrow().running);
        assert!(!player.pump().unwrap());
        assert!(player.play().is_err());
        assert_eq!(device.0.borrow().starts, 1);
    }
}

#[test]
fn changed_clock_during_pause_requires_explicit_reopen() {
    let (device, mut player) = example(12, 8);
    device.0.borrow_mut().clock = Some(DeviceClock {
        position: 0,
        frequency: 44_100,
    });
    player.play().unwrap();
    device.consume(2);
    device.0.borrow_mut().clock.as_mut().unwrap().position = 2;
    player.pause().unwrap();
    device.0.borrow_mut().clock.as_mut().unwrap().position = 3;
    assert!(player.play().is_err());
    assert_eq!(player.status().position, 2);
    assert_eq!(player.status().state, State::Failed);
    assert_eq!(device.0.borrow().starts, 1);
    assert!(device.0.borrow().queue.is_empty());
}

type Interrupt = Rc<RefCell<Option<Rc<StartGate>>>>;

struct Interruptible {
    samples: Ramp,
    interrupt: Interrupt,
}

impl Source for Interruptible {
    fn duration(&self) -> u64 {
        self.samples.duration()
    }

    fn begin(&mut self) {}

    fn rewind(&mut self) {
        self.samples.rewind();
    }

    fn fill(&mut self, dst: &mut [i16]) -> usize {
        let n = self.samples.fill(dst);
        if let Some(gate) = self.interrupt.borrow_mut().take() {
            gate.cancel();
        }
        n
    }
}

#[test]
fn cancelled_render_never_submits_and_inflight_submit_cannot_queue_more() {
    let gate = Rc::new(StartGate::default());
    let interrupt = Rc::new(RefCell::new(None));
    let source = Interruptible {
        samples: Ramp {
            cursor: 0,
            length: 8192,
        },
        interrupt: interrupt.clone(),
    };
    let sink = Fake::new(2048);
    let mut out = Engine::new(source, sink.clone()).unwrap();
    for cycle in 0..1000 {
        let id = gate.request();
        let initial = cycle % 4 < 2;
        let at_submit = cycle % 2 == 1;
        if !initial {
            assert!(out.play_guarded(&gate, id).unwrap());
            sink.consume(2048);
        }
        let before = sink.0.borrow().submits;
        if at_submit {
            sink.0.borrow_mut().cancel = Some(gate.clone());
        } else {
            *interrupt.borrow_mut() = Some(gate.clone());
        }
        if initial {
            assert!(!out.play_guarded(&gate, id).unwrap());
        } else {
            assert!(!out.pump_guarded(&gate, id).unwrap());
            out.stop().unwrap();
        }
        assert!(!gate.is_current(id));
        assert!(!out.pump_guarded(&gate, id).unwrap());
        assert_eq!(out.status().state, State::Stopped);
        let device = sink.0.borrow();
        assert_eq!(device.submits - before, usize::from(at_submit));
        assert!(device.queue.is_empty() && !device.running);
    }
    assert_eq!(sink.0.borrow().starts, 500);
}

#[test]
fn stop_during_final_device_reset_never_reports_natural_completion() {
    use std::sync::atomic::{AtomicBool, Ordering};

    // The driver may return after Stop, a replacement generation, or
    // independent cancellation. The old generation owns only its cleanup.
    for mode in 0..3 {
        let gate = Rc::new(StartGate::new());
        let cancel = Rc::new(AtomicBool::new(false));
        let id = gate.request();
        let (device, mut player) = example(9, 16);
        assert!(player.play_cancellable(&gate, id, &cancel).unwrap());
        device.consume(9);
        let g = gate.clone();
        let c = cancel.clone();
        device.0.borrow_mut().reset_hook = Some(Box::new(move || match mode {
            0 => g.cancel(),
            1 => {
                g.request();
            }
            _ => c.store(true, Ordering::Release),
        }));
        assert!(!player.pump_cancellable(&gate, id, &cancel).unwrap());
        assert_ne!(player.status().state, State::Finished);
        assert!(!player.pump_cancellable(&gate, id, &cancel).unwrap());
        assert!(!device.0.borrow().running);
        assert!(device.0.borrow().queue.is_empty());
        player.stop().unwrap();
        assert_eq!(player.status().state, State::Stopped);
        assert_eq!(player.status().position, 0);
        assert_eq!(player.status().queued, 0);
        let next = gate.request();
        cancel.store(false, Ordering::Release);
        assert!(player.play_cancellable(&gate, next, &cancel).unwrap());
        device.consume(9);
        assert!(player.pump_cancellable(&gate, next, &cancel).unwrap());
        assert_eq!(player.status().state, State::Finished);
        assert!(!player.pump_cancellable(&gate, next, &cancel).unwrap());
    }
}

#[path = "transport/dense_stop.rs"]
mod dense_stop;

#[test]
fn failed_terminal_reset_is_retried_on_drop_without_reopening_the_output() {
    for operation in ["stop", "drain"] {
        let (device, mut player) = example(9, 16);
        player.play().unwrap();
        if operation == "drain" {
            device.consume(9);
        }
        device.0.borrow_mut().fail_on = "reset";
        let result = if operation == "stop" {
            player.stop()
        } else {
            player.pump().map(|_| ())
        };
        assert_eq!(result.unwrap_err(), "reset");
        assert_eq!(player.status().state, State::Failed);
        assert_eq!(device.0.borrow().resets, 1);
        assert!(device.0.borrow().running);
        assert!(!player.pump().unwrap());
        assert!(player.play().is_err());
        device.0.borrow_mut().fail_on = "";
        drop(player);
        let pipe = device.0.borrow();
        assert_eq!(pipe.resets, 2);
        assert_eq!(pipe.starts, 1);
        assert!(!pipe.running);
        assert!(pipe.queue.is_empty());
    }
}

#[test]
fn confirmed_cleanup_is_not_retried_just_because_the_transport_failed() {
    let (device, mut player) = example(9, 16);
    player.play().unwrap();
    device.0.borrow_mut().fail_on = "reset";
    assert!(player.stop().is_err());
    device.0.borrow_mut().fail_on = "";
    player.stop().unwrap();
    assert_eq!(player.status().state, State::Failed);
    assert!(!player.pump().unwrap());
    assert!(player.play().is_err());
    drop(player);
    let pipe = device.0.borrow();
    assert_eq!(pipe.resets, 2);
    assert_eq!(pipe.starts, 1);
    assert!(!pipe.running && pipe.queue.is_empty());
}

#[test]
fn failed_cleanup_after_another_device_fault_keeps_its_reset_obligation() {
    let (device, mut player) = example(9, 16);
    player.play().unwrap();
    {
        let mut pipe = device.0.borrow_mut();
        pipe.invalid_padding = true;
        pipe.fail_on = "reset";
    }
    assert_eq!(player.pump().unwrap_err(), "inconsistent output padding");
    assert_eq!(player.status().state, State::Failed);
    assert_eq!(device.0.borrow().resets, 1);
    assert_eq!(device.0.borrow().queue.len(), 9);
    device.0.borrow_mut().fail_on = "";
    drop(player);
    let pipe = device.0.borrow();
    assert_eq!(pipe.resets, 2);
    assert!(!pipe.running && pipe.queue.is_empty());
}

#[test]
fn persistent_reset_failure_has_one_bounded_drop_retry() {
    let (device, mut player) = example(9, 16);
    player.play().unwrap();
    device.0.borrow_mut().fail_on = "reset";
    assert!(player.stop().is_err());
    drop(player);
    let pipe = device.0.borrow();
    assert_eq!(pipe.resets, 2);
    assert_eq!(pipe.starts, 1);
    // The fixture deliberately refuses cleanup. Do not claim it succeeded.
    assert!(pipe.running && !pipe.queue.is_empty());
}

#[path = "transport/bounded_padding.rs"]
mod bounded_padding;

#[path = "transport/source_health.rs"]
mod source_health;
