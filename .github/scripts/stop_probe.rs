//! CI experiment. Insert a deterministic rendezvous inside render or submit.
//! All samples use a simulated sink. This does not time WASAPI, UI or hardware.
use pianino_output::{Engine, Sink, Source, StartGate, State};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

struct Probe {
    gate: Arc<StartGate>,
    id: Cell<u64>,
    signal: mpsc::SyncSender<()>,
    reply: mpsc::Receiver<(Instant, u128)>,
    remaining: Cell<usize>,
    at_submit: Cell<bool>,
    stamp: Cell<Option<(Instant, u128)>>,
    stale: Cell<usize>,
    queued: Cell<usize>,
    running: Cell<bool>,
}

impl Probe {
    fn hit(&self, at_submit: bool) {
        if at_submit != self.at_submit.get() || self.remaining.get() == 0 {
            return;
        }
        self.remaining.set(self.remaining.get() - 1);
        if self.remaining.get() == 0 {
            self.signal.send(()).unwrap();
            let timing = self.reply.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(!self.gate.is_current(self.id.get()));
            self.stamp.set(Some(timing));
        }
    }
}

struct Render(Rc<Probe>);
impl Source for Render {
    fn duration(&self) -> u64 {
        8192
    }
    fn begin(&mut self) {}
    fn rewind(&mut self) {}
    fn fill(&mut self, dst: &mut [i16]) -> usize {
        dst.fill(1000);
        self.0.hit(false);
        dst.len()
    }
}

struct Device(Rc<Probe>);
impl Sink for Device {
    fn capacity(&self) -> usize {
        2048
    }
    fn padding(&self) -> Result<usize, String> {
        Ok(self.0.queued.get())
    }
    fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
        let p = &self.0;
        if !p.gate.is_current(p.id.get()) {
            p.stale.set(p.stale.get() + 1);
        }
        assert_eq!(pcm.len(), 512);
        p.hit(true);
        p.queued.set(p.queued.get() + pcm.len());
        assert!(p.queued.get() <= self.capacity());
        Ok(())
    }
    fn start(&mut self) -> Result<(), String> {
        self.0.running.set(true);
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

#[test]
fn cross_thread_stop() {
    let gate = Arc::new(StartGate::default());
    let control = gate.clone();
    let (signal, requests) = mpsc::sync_channel(0);
    let (responses, reply) = mpsc::sync_channel(0);
    let sender = std::thread::spawn(move || {
        while requests.recv().is_ok() {
            let start = Instant::now();
            control.cancel();
            let ns = start.elapsed().as_nanos();
            responses.send((start, ns)).unwrap();
        }
    });
    let p = Rc::new(Probe {
        gate: gate.clone(),
        id: Cell::new(0),
        signal,
        reply,
        remaining: Cell::new(0),
        at_submit: Cell::new(false),
        stamp: Cell::new(None),
        stale: Cell::new(0),
        queued: Cell::new(0),
        running: Cell::new(false),
    });
    let mut out = Engine::new(Render(p.clone()), Device(p.clone())).unwrap();
    let mut rows = Vec::new();
    for n in 0..1100 {
        let mode = n % 4;
        let chunk = n / 4 % 4 + 1;
        let id = gate.request();
        p.id.set(id);
        p.stale.set(0);
        if mode >= 2 {
            assert!(out.play_guarded(&gate, id).unwrap());
            assert!(p.running.get());
            assert_eq!(p.queued.replace(0), 2048);
        }
        p.at_submit.set(mode % 2 == 1);
        p.remaining.set(chunk);
        if mode < 2 {
            assert!(!out.play_guarded(&gate, id).unwrap());
        } else {
            assert!(!out.pump_guarded(&gate, id).unwrap());
            out.stop().unwrap();
        }
        let (start, cancel) = p.stamp.take().unwrap();
        let elapsed = start.elapsed().as_nanos();
        assert_eq!(out.status().state, State::Stopped);
        assert!(!p.running.get() && p.queued.get() == 0);
        let stale = p.stale.get();
        assert_eq!(stale, 0); // EXPECTATION
        if n >= 100 {
            rows.push(format!("{mode},{chunk},{cancel},{elapsed},{stale}"));
        }
    }
    drop(out);
    drop(p);
    sender.join().unwrap();
    assert_eq!(rows.len(), 1000);
    std::fs::write(std::env::var("STOP_FILE").unwrap(), rows.join("\n")).unwrap();
}
