use super::*;
use pianino_preview::{Tone, bank::Bank};
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

#[derive(Default)]
struct Wire {
    capacity: usize,
    queue: VecDeque<[i16; 2]>,
    played: Vec<[i16; 2]>,
    running: bool,
}

#[derive(Clone)]
struct StereoSink(Rc<RefCell<Wire>>);

impl StereoSink {
    fn new(capacity: usize) -> Self {
        Self(Rc::new(RefCell::new(Wire {
            capacity,
            ..Wire::default()
        })))
    }
    fn drain(&self, frames: usize) {
        let mut wire = self.0.borrow_mut();
        if wire.running {
            for _ in 0..frames {
                let Some(frame) = wire.queue.pop_front() else {
                    break;
                };
                wire.played.push(frame);
            }
        }
    }
}

impl Sink for StereoSink {
    fn channels(&self) -> usize {
        2
    }
    fn capacity(&self) -> usize {
        self.0.borrow().capacity
    }
    fn padding(&self) -> Result<usize, String> {
        Ok(self.0.borrow().queue.len())
    }
    fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
        let mut wire = self.0.borrow_mut();
        if !pcm.len().is_multiple_of(2) || wire.queue.len() + pcm.len() / 2 > wire.capacity {
            return Err("invalid stereo capacity".into());
        }
        wire.queue
            .extend(pcm.chunks_exact(2).map(|pair| [pair[0], pair[1]]));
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
        let mut wire = self.0.borrow_mut();
        wire.running = false;
        wire.queue.clear();
        Ok(())
    }
}

struct Mono {
    cursor: usize,
    length: usize,
}
impl Source for Mono {
    fn duration(&self) -> u64 {
        self.length as u64
    }
    fn begin(&mut self) {}
    fn rewind(&mut self) {
        self.cursor = 0;
    }
    fn fill(&mut self, dst: &mut [i16]) -> usize {
        let count = dst.len().min(self.length - self.cursor);
        for sample in &mut dst[..count] {
            self.cursor += 1;
            *sample = self.cursor as i16;
        }
        count
    }
}

struct Opposite(Mono);
impl Source for Opposite {
    fn duration(&self) -> u64 {
        self.0.duration()
    }
    fn begin(&mut self) {}
    fn rewind(&mut self) {
        self.0.rewind();
    }
    fn fill(&mut self, _: &mut [i16]) -> usize {
        panic!("stereo sink requested mono source");
    }
    fn try_fill_stereo(&mut self, dst: &mut [i16]) -> Result<usize, String> {
        let frames = dst.len() / 2;
        assert!(self.0.cursor + frames <= self.0.length);
        self.0.cursor += frames;
        for pair in dst.chunks_exact_mut(2) {
            pair.copy_from_slice(&[10_000, -10_000]);
        }
        Ok(frames)
    }
}

#[test]
fn mono_sources_duplicate_once_and_stereo_capacity_is_always_in_frames() {
    let mut sink = StereoSink::new(7);
    assert!(sink.submit_observed(&[1, 2, 3], 0).is_err());
    assert_eq!(sink.padding().unwrap(), 0);
    sink.submit_observed(&[1; 14], 0).unwrap();
    assert_eq!(sink.padding().unwrap(), 7);
    assert!(sink.submit_observed(&[1; 2], 7).is_err());
    assert!(sink.submit_observed(&[], 8).is_err());
    sink.reset().unwrap();
    let mut source = Mono {
        cursor: 0,
        length: 23,
    };
    assert!(source.try_fill_stereo(&mut [9; 3]).is_err());
    assert_eq!(source.cursor, 0);
    let mut out = Engine::new(source, sink.clone()).unwrap();
    out.play().unwrap();
    assert_eq!(out.status().queued, 7);
    while out.status().state != State::Finished {
        sink.drain(3);
        out.pump().unwrap();
        assert!(out.status().queued <= 7);
    }
    assert_eq!(out.status().position, 23);
    assert_eq!(out.source.cursor, 23);
    assert_eq!(
        sink.0.borrow().played,
        (1..=23).map(|n| [n, n]).collect::<Vec<_>>()
    );
}

#[test]
fn volume_ramp_advances_once_per_stereo_frame_and_pause_preserves_queued_pairs() {
    let sink = StereoSink::new(17);
    let mut out = Engine::new(
        Opposite(Mono {
            cursor: 0,
            length: 600,
        }),
        sink.clone(),
    )
    .unwrap();
    out.play().unwrap();
    out.set_volume(0).unwrap();
    sink.drain(7);
    out.pause().unwrap();
    let paused = out.status();
    assert_eq!((paused.position, paused.queued), (7, 10));
    sink.drain(1000);
    assert!(!out.pump().unwrap());
    assert_eq!(out.status(), paused);
    out.play().unwrap();
    while out.status().state != State::Finished {
        sink.drain(13);
        out.pump().unwrap();
    }
    assert_eq!(out.status().position, 600);
    let wire = sink.0.borrow();
    assert_eq!(wire.played.len(), 600);
    assert!(wire.played.iter().all(|pair| pair[1] == -pair[0]));
    assert!(wire.played[..17].iter().all(|pair| pair[0] == 10_000));
    let ramp = &wire.played[17..17 + RAMP];
    assert!(ramp[0][0] < 10_000 && ramp[0][0] > 9900);
    assert!(ramp.windows(2).all(|pair| pair[0][0] >= pair[1][0]));
    assert_eq!(ramp.last().unwrap(), &[0, 0]);
    assert!(wire.played[17 + RAMP..].iter().all(|pair| *pair == [0, 0]));
}

fn bank() -> Bank {
    let mut bytes = b"PNPIANO1".to_vec();
    bytes.extend(44_100_i32.to_le_bytes());
    bytes.extend(66_i32.to_le_bytes());
    bytes.extend(0.6_f64.to_le_bytes());
    for (low, high) in [(1, 80), (81, 127)] {
        for region in 0..33_i32 {
            let first = 21 + region * 88 / 33;
            let last = 20 + (region + 1) * 88 / 33;
            for n in [first, last, first, low, high, 1, 5, 6] {
                bytes.extend(n.to_le_bytes());
            }
            bytes.extend(0_f64.to_le_bytes());
            bytes.extend(1_f64.to_le_bytes());
            for sample in [500_i16, 1400, 700, -1200, -400, 0] {
                bytes.extend(sample.to_le_bytes());
            }
        }
    }
    Bank::decode(&bytes).unwrap()
}

#[test]
fn actual_preview_stereo_survives_cue_pause_and_recue_without_mono_fold_or_time_shift() {
    let bank = bank();
    let body = [
        0, 192, 40, 0, 176, 10, 0, 0, 144, 69, 100, 131, 116, 176, 10, 127, 131, 116, 128, 69, 0,
        0, 255, 47, 0,
    ];
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x56\x22MTrk".to_vec();
    bytes.extend((body.len() as u32).to_be_bytes());
    bytes.extend(body);
    let song = pianino_midi::parse(&bytes).unwrap();
    let fresh = || Preview::prepare_tone(&song, &bank, 100, None, None, Tone::Expressive).unwrap();
    let mut reference = fresh();
    let mut pcm = vec![0; reference.status().duration as usize * 2];
    reference.play();
    reference.render_stereo(&mut pcm).unwrap();
    let sink = StereoSink::new(997);
    let mut out = Output::new(fresh(), sink.clone()).unwrap();
    out.cue(450).unwrap();
    assert_eq!(out.status().position, 450);
    assert_eq!(sink.padding().unwrap(), 0);
    out.play().unwrap();
    sink.drain(123);
    out.pause().unwrap();
    assert_eq!(out.status().position, 573);
    let paused = out.status();
    sink.drain(9999);
    assert!(!out.pump().unwrap());
    assert_eq!(out.status(), paused);
    out.play().unwrap();
    while out.status().state != State::Finished {
        sink.drain(211);
        out.pump().unwrap();
    }
    let expected: Vec<[i16; 2]> = pcm[900..].chunks_exact(2).map(|v| [v[0], v[1]]).collect();
    assert_eq!(sink.0.borrow().played, expected);
    assert_eq!(out.status().position, reference.status().duration);
    assert!(expected[..50].iter().all(|v| v[1] == 0));
    assert!(expected[50..].iter().all(|v| v[0] == 0));
    out.recue_finished(450).unwrap();
    assert_eq!(out.status().queued, 0);
    out.play().unwrap();
    assert_eq!(sink.0.borrow().queue.front(), Some(&expected[0]));
    out.stop().unwrap();
    assert_eq!(sink.padding().unwrap(), 0);
}
