//! Independent A/B of per-packet padding and the conservative owner bound.
//! Uses the actual Preview and Engine, not a physical audio endpoint.
use super::piano;
use pianino_output::{Engine, Sink, State, Status};
use pianino_preview::{Preview, bank::Bank};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

#[derive(Default)]
struct Wire {
    pending: VecDeque<i16>,
    played: Vec<i16>,
    running: bool,
    reads: usize,
    attempts: usize,
    accepted: usize,
    max_upper: usize,
    starts: usize,
    resets: usize,
    fail_at: Option<usize>,
}

#[derive(Clone)]
struct Device {
    wire: Rc<RefCell<Wire>>,
    capacity: usize,
    channels: usize,
    bounded: bool,
}

impl Device {
    fn new(capacity: usize, channels: usize, bounded: bool) -> Self {
        Self {
            wire: Rc::new(RefCell::new(Wire::default())),
            capacity,
            channels,
            bounded,
        }
    }

    fn drain(&self, frames: usize) {
        let mut w = self.wire.borrow_mut();
        if w.running {
            let count = (frames * self.channels).min(w.pending.len());
            for _ in 0..count {
                let sample = w.pending.pop_front().unwrap();
                w.played.push(sample);
            }
        }
    }

    fn write(&mut self, pcm: &[i16], upper: usize) -> Result<(), String> {
        // Model genuine independent consumption between observation and
        // submission, including between multiple writes in one feed pass.
        self.drain(17);
        let mut w = self.wire.borrow_mut();
        assert_eq!(pcm.len() % self.channels, 0);
        assert!(w.pending.len() / self.channels <= upper);
        assert!(upper + pcm.len() / self.channels <= self.capacity);
        assert!(upper + pcm.len() / self.channels <= 2048);
        w.max_upper = w.max_upper.max(upper + pcm.len() / self.channels);
        w.attempts += 1;
        if w.fail_at == Some(w.attempts) {
            return Err("fixture acquisition failed".into());
        }
        w.pending.extend(pcm);
        w.accepted += 1;
        Ok(())
    }
}

impl Sink for Device {
    fn channels(&self) -> usize {
        self.channels
    }

    fn capacity(&self) -> usize {
        self.capacity
    }

    fn padding(&self) -> Result<usize, String> {
        let mut w = self.wire.borrow_mut();
        w.reads += 1;
        Ok(w.pending.len() / self.channels)
    }

    fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
        let padding = self.padding()?;
        self.write(pcm, padding)
    }

    fn submit_bounded(&mut self, pcm: &[i16], queued_upper: usize) -> Result<(), String> {
        if self.bounded {
            self.write(pcm, queued_upper)
        } else {
            self.submit(pcm)
        }
    }

    fn start(&mut self) -> Result<(), String> {
        let mut w = self.wire.borrow_mut();
        assert!(!w.running && !w.pending.is_empty());
        w.starts += 1;
        w.running = true;
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        self.wire.borrow_mut().running = false;
        Ok(())
    }

    fn reset(&mut self) -> Result<(), String> {
        let mut w = self.wire.borrow_mut();
        w.running = false;
        w.pending.clear();
        w.resets += 1;
        Ok(())
    }
}

struct Receipt {
    pcm: Vec<i16>,
    states: Vec<Status>,
    reads: usize,
    accepted: usize,
    starts: usize,
    resets: usize,
    max_upper: usize,
}

fn run(song: &pianino_midi::Song, bank: &Bank, device: Device) -> Receipt {
    let preview = Preview::prepare(song, bank).unwrap();
    let mut out = Engine::new(preview, device.clone()).unwrap();
    let mut states = vec![out.status()];
    out.play().unwrap();
    states.push(out.status());
    for step in 0..20_000 {
        device.drain([317, 211, 449, 1001][step % 4]);
        if step % 53 == 10 {
            out.pause().unwrap();
            states.push(out.status());
            device.drain(9999);
            assert!(!out.pump().unwrap());
            out.play().unwrap();
            states.push(out.status());
        }
        let done = out.pump().unwrap();
        states.push(out.status());
        if done {
            break;
        }
    }
    assert_eq!(out.status().state, State::Finished);
    assert!(!out.pump().unwrap());
    drop(out);
    let w = device.wire.borrow();
    assert!(w.pending.is_empty() && !w.running);
    assert_eq!(w.accepted, w.attempts);
    Receipt {
        pcm: w.played.clone(),
        states,
        reads: w.reads,
        accepted: w.accepted,
        starts: w.starts,
        resets: w.resets,
        max_upper: w.max_upper,
    }
}

#[test]
fn bounded_batch_removes_one_query_per_packet_and_preserves_exact_pcm() {
    let bank = piano();
    let song = pianino_midi::parse(include_bytes!("../../../../fixtures/neon-etude.mid")).unwrap();
    for channels in [1, 2] {
        let mut reference = Preview::prepare(&song, &bank).unwrap();
        let frames = reference.status().duration as usize;
        let mut expected = vec![0; frames * channels];
        reference.play();
        let count = if channels == 1 {
            reference.render(&mut expected)
        } else {
            reference.render_stereo(&mut expected).unwrap()
        };
        assert_eq!(count, frames);
        assert!(expected.iter().any(|&v| v != 0));
        for capacity in [193, 512, 997, 2048, 8192] {
            let a = run(&song, &bank, Device::new(capacity, channels, false));
            let b = run(&song, &bank, Device::new(capacity, channels, true));
            assert_eq!(a.pcm, expected);
            assert_eq!(b.pcm, expected);
            assert_eq!(a.states, b.states);
            assert_eq!(a.accepted, b.accepted);
            assert_eq!(a.starts, b.starts);
            assert_eq!(a.resets, b.resets);
            assert_eq!(a.reads - b.reads, b.accepted);
            assert!(b.accepted > 0 && b.max_upper <= capacity.min(2048));
            println!(
                "PADDING_AB channels={channels} capacity={capacity} frames={frames} packets={} reads_before={} reads_after={} pcm_exact=true",
                b.accepted, a.reads, b.reads
            );
        }
    }
}

#[test]
fn failed_bounded_acquisition_does_not_retry_or_complete() {
    let bank = piano();
    let song = pianino_midi::parse(include_bytes!("../../../../fixtures/neon-etude.mid")).unwrap();
    for channels in [1, 2] {
        for during_play in [false, true] {
            let device = Device::new(2048, channels, true);
            let mut out = Engine::new(Preview::prepare(&song, &bank).unwrap(), device.clone())
                .unwrap();
            if during_play {
                out.play().unwrap();
                device.drain(2048);
            }
            let before = device.wire.borrow().attempts;
            device.wire.borrow_mut().fail_at = Some(before + 2);
            let result = if during_play {
                out.pump().map(|_| ())
            } else {
                out.play()
            };
            assert_eq!(result.unwrap_err(), "fixture acquisition failed");
            assert_eq!(out.status().state, State::Failed);
            assert!(!out.pump().unwrap());
            assert!(out.play().is_err());
            let w = device.wire.borrow();
            assert_eq!(w.attempts, before + 2);
            assert_eq!(w.accepted, before + 1);
            assert_eq!(w.starts, usize::from(during_play));
            assert_eq!(w.resets, 1);
            assert!(!w.running && w.pending.is_empty());
        }
    }
}
