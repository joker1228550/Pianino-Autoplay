//! A background decoder may publish a terminal error between the owner's
//! initial health poll and rendering/device observations. These deterministic
//! barriers model that publication without depending on thread timing.
use super::{Engine, Fake, Sink, Source, State};
use pianino_output::DeviceClock;
use std::{cell::Cell, rc::Rc};

const SOURCE_FAILED: &str = "background source failed";

#[derive(Default)]
struct Health {
    failed: Cell<bool>,
    fail_on_fill: Cell<bool>,
    fail_on_clock: Cell<bool>,
    fail_on_padding: Cell<bool>,
    cancelled: Cell<usize>,
    filled: Cell<usize>,
}

struct BackgroundSource {
    health: Rc<Health>,
    frames: u64,
    position: u64,
}

impl Source for BackgroundSource {
    fn cancel_pending(&mut self) {
        self.health.cancelled.set(self.health.cancelled.get() + 1);
    }

    fn check_health(&self) -> Result<(), String> {
        if self.health.failed.get() {
            Err(SOURCE_FAILED.into())
        } else {
            Ok(())
        }
    }

    fn duration(&self) -> u64 {
        self.frames
    }

    fn begin(&mut self) {}

    fn rewind(&mut self) {
        self.position = 0;
    }

    fn fill(&mut self, dst: &mut [i16]) -> usize {
        for sample in dst.iter_mut() {
            self.position += 1;
            *sample = self.position as i16;
        }
        self.health.filled.set(self.health.filled.get() + 1);
        if self.health.fail_on_fill.replace(false) {
            self.health.failed.set(true);
        }
        dst.len()
    }
}

#[derive(Clone)]
struct ObservedSink {
    device: Fake,
    health: Rc<Health>,
}

impl Sink for ObservedSink {
    fn capacity(&self) -> usize {
        self.device.capacity()
    }

    fn padding(&self) -> Result<usize, String> {
        let value = self.device.padding()?;
        if self.health.fail_on_padding.replace(false) {
            self.health.failed.set(true);
        }
        Ok(value)
    }

    fn clock(&self) -> Result<Option<DeviceClock>, String> {
        let value = self.device.clock()?;
        if self.health.fail_on_clock.replace(false) {
            self.health.failed.set(true);
        }
        Ok(value)
    }

    fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
        self.device.submit(pcm)
    }

    fn start(&mut self) -> Result<(), String> {
        self.device.start()
    }

    fn pause(&mut self) -> Result<(), String> {
        self.device.pause()
    }

    fn reset(&mut self) -> Result<(), String> {
        self.device.reset()
    }
}

fn fixture(frames: u64) -> (Fake, Rc<Health>, Engine<BackgroundSource, ObservedSink>) {
    let device = Fake::new(1024);
    let health = Rc::new(Health::default());
    let source = BackgroundSource {
        health: Rc::clone(&health),
        frames,
        position: 0,
    };
    let sink = ObservedSink {
        device: device.clone(),
        health: Rc::clone(&health),
    };
    (device, health, Engine::new(source, sink).unwrap())
}

#[test]
fn source_fault_during_render_cannot_submit_new_pcm_or_start() {
    for running in [false, true] {
        let (device, health, mut player) = fixture(4096);
        if running {
            player.play().unwrap();
            device.consume(1024);
        }
        let submits = device.0.borrow().submits;
        let fills = health.filled.get();
        health.fail_on_fill.set(true);
        let result = if running {
            player.pump().map(|_| ())
        } else {
            player.play()
        };
        assert_eq!(result.unwrap_err(), SOURCE_FAILED);
        assert_eq!(health.filled.get(), fills + 1);
        assert_eq!(player.status().state, State::Failed);
        assert_eq!(health.cancelled.get(), 1);
        assert!(!player.pump().unwrap());
        assert!(player.play().is_err());
        let pipe = device.0.borrow();
        assert_eq!(pipe.submits, submits);
        assert_eq!(pipe.starts, usize::from(running));
        assert_eq!(pipe.resets, 1);
        assert!(!pipe.running && pipe.queue.is_empty());
    }
}

#[test]
fn source_fault_during_clock_check_cannot_start_or_resume() {
    for resume in [false, true] {
        let (device, health, mut player) = fixture(4096);
        if resume {
            player.play().unwrap();
            player.pause().unwrap();
        }
        health.fail_on_clock.set(true);
        assert_eq!(player.play().unwrap_err(), SOURCE_FAILED);
        assert_eq!(player.status().state, State::Failed);
        assert_eq!(health.cancelled.get(), 1);
        let pipe = device.0.borrow();
        assert_eq!(pipe.starts, usize::from(resume));
        assert_eq!(pipe.resets, 1);
        assert!(!pipe.running && pipe.queue.is_empty());
    }
}

#[test]
fn source_fault_at_final_padding_cannot_report_completion() {
    let (device, health, mut player) = fixture(512);
    player.play().unwrap();
    device.consume(512);
    health.fail_on_padding.set(true);
    assert_eq!(player.pump().unwrap_err(), SOURCE_FAILED);
    assert_eq!(player.status().state, State::Failed);
    assert_eq!(health.cancelled.get(), 1);
    assert!(!player.pump().unwrap());
    let pipe = device.0.borrow();
    assert_eq!(pipe.starts, 1);
    assert_eq!(pipe.resets, 1);
    assert!(!pipe.running && pipe.queue.is_empty());
}

#[test]
fn healthy_background_source_keeps_exact_pcm_pause_and_single_completion() {
    let (device, health, mut player) = fixture(4096);
    player.play().unwrap();
    device.consume(777);
    player.pause().unwrap();
    player.play().unwrap();
    for _ in 0..16 {
        device.consume(311);
        if player.pump().unwrap() {
            break;
        }
    }
    assert_eq!(player.status().state, State::Finished);
    assert_eq!(health.cancelled.get(), 0);
    assert!(!player.pump().unwrap());
    let pipe = device.0.borrow();
    assert_eq!(pipe.played, (1..=4096).collect::<Vec<i16>>());
    assert_eq!(pipe.starts, 2);
    assert_eq!(pipe.resets, 1);
}
