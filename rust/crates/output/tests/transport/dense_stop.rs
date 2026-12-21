//! Actual 44.1 kHz Preview render at 96 simultaneous piano voices.
//! Only the endpoint is simulated. The owner and canceller are separate threads.
use super::piano;
use pianino_output::{Engine, Sink, Source, StartGate, State};
use pianino_preview::{MAX_VOICES, Preview, RATE};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

const FRAMES: usize = 512;
const CAPACITY: usize = 4 * FRAMES;
const VOICES: usize = 96;

fn chord() -> Vec<u8> {
    let mut track = Vec::new();
    for channel in 0..2_u8 {
        for pitch in 24..72_u8 {
            track.extend([0, 0x90 | channel, pitch, 80]);
        }
    }
    // All 96 attacks are at zero; all releases are at 960 ticks (1 s).
    let mut first = true;
    for channel in 0..2_u8 {
        for pitch in 24..72_u8 {
            if first {
                track.extend([0x87, 0x40]);
                first = false;
            } else {
                track.push(0);
            }
            track.extend([0x80 | channel, pitch, 0]);
        }
    }
    track.extend([0, 0xff, 0x2f, 0]);
    let mut midi = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
    midi.extend((track.len() as u32).to_be_bytes());
    midi.extend(track);
    midi
}

struct Probe {
    gate: Arc<StartGate>,
    id: Cell<u64>,
    request: mpsc::SyncSender<()>,
    response: mpsc::Receiver<(Instant, u128)>,
    remaining: Cell<usize>,
    at_submit: Cell<bool>,
    stamp: Cell<Option<(Instant, u128)>>,
    rendered: Cell<usize>,
    max_active: Cell<usize>,
    nonzero: Cell<bool>,
    queued: Cell<usize>,
    submits: Cell<usize>,
    stale: Cell<usize>,
    running: Cell<bool>,
}

impl Probe {
    fn hit(&self, at_submit: bool) {
        if at_submit != self.at_submit.get() || self.remaining.get() == 0 {
            return;
        }
        self.remaining.set(self.remaining.get() - 1);
        if self.remaining.get() == 0 {
            self.request.send(()).unwrap();
            let stamp = self
                .response
                .recv_timeout(Duration::from_secs(10))
                .unwrap();
            assert!(!self.gate.is_current(self.id.get()));
            self.stamp.set(Some(stamp));
        }
    }

    fn rendered(&self, active: usize, pcm: &[i16], count: usize, channels: usize) {
        assert_eq!(count, FRAMES);
        assert_eq!(active, VOICES);
        self.max_active.set(self.max_active.get().max(active));
        self.rendered.set(self.rendered.get() + count);
        self.nonzero
            .set(self.nonzero.get() || pcm[..count * channels].iter().any(|&x| x != 0));
    }
}

struct Render<'a>(Preview<'a>, Rc<Probe>);

impl Source for Render<'_> {
    fn duration(&self) -> u64 {
        self.0.status().duration
    }

    fn begin(&mut self) {
        self.0.play();
    }

    fn rewind(&mut self) {
        self.0.stop();
        assert_eq!(self.0.status().active, 0);
    }

    fn fill(&mut self, pcm: &mut [i16]) -> usize {
        self.1.hit(false);
        let count = self.0.render(pcm);
        self.1.rendered(self.0.status().active, pcm, count, 1);
        count
    }

    fn try_fill_stereo(&mut self, pcm: &mut [i16]) -> Result<usize, String> {
        self.1.hit(false);
        let count = self.0.render_stereo(pcm).map_err(String::from)?;
        self.1.rendered(self.0.status().active, pcm, count, 2);
        Ok(count)
    }
}

struct Device(Rc<Probe>, usize);

impl Sink for Device {
    fn channels(&self) -> usize {
        self.1
    }

    fn capacity(&self) -> usize {
        CAPACITY
    }

    fn padding(&self) -> Result<usize, String> {
        Ok(self.0.queued.get())
    }

    fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
        let p = &self.0;
        assert_eq!(pcm.len(), FRAMES * self.1);
        if !p.gate.is_current(p.id.get()) {
            p.stale.set(p.stale.get() + 1);
        }
        p.hit(true);
        p.submits.set(p.submits.get() + 1);
        p.queued.set(p.queued.get() + FRAMES);
        assert!(p.queued.get() <= CAPACITY);
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        assert!(!self.0.running.replace(true));
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        self.0.running.set(false);
        Ok(())
    }

    fn reset(&mut self) -> Result<(), String> {
        self.0.running.set(false);
        self.0.queued.set(0);
        Ok(())
    }
}

fn exercise(cycles: usize) -> Vec<String> {
    assert_eq!(RATE, 44_100);
    assert_eq!(MAX_VOICES, VOICES);
    let song = pianino_midi::parse(&chord()).unwrap();
    assert_eq!(song.notes.len(), VOICES);
    let bank = piano();
    let gate = Arc::new(StartGate::new());
    let control = gate.clone();
    let (signal, requests) = mpsc::sync_channel(0);
    let (responses, reply) = mpsc::sync_channel(0);
    let thread = std::thread::spawn(move || {
        while requests.recv().is_ok() {
            let start = Instant::now();
            control.cancel();
            responses.send((start, start.elapsed().as_nanos())).unwrap();
        }
    });
    let p = Rc::new(Probe {
        gate: gate.clone(),
        id: Cell::new(0),
        request: signal,
        response: reply,
        remaining: Cell::new(0),
        at_submit: Cell::new(false),
        stamp: Cell::new(None),
        rendered: Cell::new(0),
        max_active: Cell::new(0),
        nonzero: Cell::new(false),
        queued: Cell::new(0),
        submits: Cell::new(0),
        stale: Cell::new(0),
        running: Cell::new(false),
    });
    let make = |channels| {
        let preview = Preview::prepare(&song, &bank).unwrap();
        assert_eq!(preview.shortened(), (0, 0));
        Engine::new(Render(preview, p.clone()), Device(p.clone(), channels)).unwrap()
    };
    let mut outputs = [make(1), make(2)];
    let mut rows = Vec::new();
    for n in 0..cycles {
        let mode = n % 4;
        let chunk = n / 4 % 4 + 1;
        let channels = n / 16 % 2 + 1;
        let initial = mode < 2;
        let at_submit = mode % 2 == 1;
        let out = &mut outputs[channels - 1];
        assert_eq!(p.queued.get(), 0);
        assert!(!p.running.get());
        assert_eq!(p.remaining.get(), 0);
        let id = gate.request();
        p.id.set(id);
        p.stale.set(0);
        p.max_active.set(0);
        p.nonzero.set(false);
        if !initial {
            assert!(out.play_guarded(&gate, id).unwrap());
            assert!(p.running.get());
            assert_eq!(p.queued.replace(0), CAPACITY);
        }
        let before = p.submits.get();
        let rendered = p.rendered.get();
        p.at_submit.set(at_submit);
        p.remaining.set(chunk);
        if initial {
            assert!(!out.play_guarded(&gate, id).unwrap());
        } else {
            assert!(!out.pump_guarded(&gate, id).unwrap());
            out.stop().unwrap();
        }
        let (stamp, cancel_ns) = p.stamp.take().unwrap();
        let cleanup_ns = stamp.elapsed().as_nanos();
        let submitted = p.submits.get() - before;
        let rendered = p.rendered.get() - rendered;
        assert_eq!(submitted, chunk - usize::from(!at_submit));
        assert_eq!(rendered, chunk * FRAMES);
        assert_eq!(p.stale.get(), 0);
        assert_eq!(p.max_active.get(), VOICES);
        assert!(p.nonzero.get());
        assert!(!p.running.get());
        assert_eq!(p.queued.get(), 0);
        assert_eq!(out.status().state, State::Stopped);
        assert_eq!(out.status().queued, 0);
        assert_eq!(out.status().position, 0);
        assert!(!out.pump_guarded(&gate, id).unwrap());
        rows.push(format!(
            "{mode},{chunk},{channels},{cancel_ns},{cleanup_ns},{rendered},{submitted},{},{},{}",
            p.max_active.get(),
            p.stale.get(),
            p.queued.get()
        ));
    }
    drop(outputs);
    drop(p);
    thread.join().unwrap();
    rows
}

#[test]
fn dense_stop_all_phases_and_channels() {
    assert_eq!(exercise(32).len(), 32);
}

#[test]
#[ignore = "1,000 real dense render/cancel measurements; explicit release CI"]
fn dense_stop_measurement() {
    let rows = exercise(1000);
    let path = std::env::var_os("PIANINO_DENSE_STOP_CSV").expect("private CSV destination");
    std::fs::write(path, rows.join("\n")).unwrap();
    assert_eq!(rows.len(), 1000);
}
