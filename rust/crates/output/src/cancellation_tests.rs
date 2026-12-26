use super::*;
use std::{cell::Cell, rc::Rc, sync::Arc};

#[derive(Clone, Copy, Default)]
enum Trigger {
    #[default]
    None,
    Cancel,
    Fault,
}

struct Reader {
    trigger: Rc<Cell<Trigger>>,
    stop: Arc<AtomicBool>,
}

impl Source for Reader {
    fn duration(&self) -> u64 {
        8
    }
    fn begin(&mut self) {}
    fn rewind(&mut self) {}
    fn fill(&mut self, dst: &mut [i16]) -> usize {
        dst.fill(7);
        dst.len()
    }
    fn try_fill_typed(&mut self, dst: &mut [i16]) -> Result<usize, OperationError> {
        match self.trigger.replace(Trigger::None) {
            Trigger::None => Ok(self.fill(dst)),
            Trigger::Cancel => {
                self.stop.store(true, Ordering::Release);
                Err(OperationError::Cancelled)
            }
            Trigger::Fault => {
                self.stop.store(true, Ordering::Release);
                Err(OperationError::Fault("read failed before Stop".into()))
            }
        }
    }
}

#[derive(Default)]
struct Device {
    queued: Cell<usize>,
    accepted: Cell<usize>,
    starts: Cell<usize>,
    resets: Cell<usize>,
    start_fault: Cell<bool>,
    reset_fault: Cell<bool>,
}

struct TestSink {
    device: Rc<Device>,
    stop: Arc<AtomicBool>,
}

impl Sink for TestSink {
    fn capacity(&self) -> usize {
        4
    }
    fn padding(&self) -> Result<usize, String> {
        Ok(self.device.queued.get())
    }
    fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
        self.device.queued.set(self.device.queued.get() + pcm.len());
        self.device
            .accepted
            .set(self.device.accepted.get() + pcm.len());
        Ok(())
    }
    fn start(&mut self) -> Result<(), String> {
        self.device.starts.set(self.device.starts.get() + 1);
        if self.device.start_fault.get() {
            self.stop.store(true, Ordering::Release);
            Err("endpoint Start failed before Stop".into())
        } else {
            Ok(())
        }
    }
    fn pause(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn reset(&mut self) -> Result<(), String> {
        self.device.resets.set(self.device.resets.get() + 1);
        if self.device.reset_fault.get() {
            Err("endpoint Reset failed".into())
        } else {
            self.device.queued.set(0);
            Ok(())
        }
    }
}

type Fixture = (
    Engine<Reader, TestSink>,
    Rc<Cell<Trigger>>,
    Rc<Device>,
    Arc<AtomicBool>,
    StartGate,
    u64,
);

fn fixture() -> Fixture {
    let trigger = Rc::new(Cell::new(Trigger::None));
    let device = Rc::new(Device::default());
    let stop = Arc::new(AtomicBool::new(false));
    let gate = StartGate::new();
    let session = gate.request();
    let engine = Engine::new(
        Reader {
            trigger: Rc::clone(&trigger),
            stop: Arc::clone(&stop),
        },
        TestSink {
            device: Rc::clone(&device),
            stop: Arc::clone(&stop),
        },
    )
    .unwrap();
    (engine, trigger, device, stop, gate, session)
}

#[test]
fn typed_source_cancellation_during_prime_resets_without_failed_state() {
    let (mut engine, trigger, device, stop, gate, session) = fixture();
    trigger.set(Trigger::Cancel);
    assert_eq!(
        engine.play_typed(&gate, session, &stop),
        Err(OperationError::Cancelled)
    );
    assert_eq!(engine.status().state, State::Stopped);
    assert_eq!(device.starts.get(), 0);
    assert_eq!(device.accepted.get(), 0);
    assert_eq!(device.resets.get(), 1);
}

#[test]
fn typed_source_cancellation_during_pump_never_completes_or_submits_suffix() {
    let (mut engine, trigger, device, stop, gate, session) = fixture();
    assert!(engine.play_typed(&gate, session, &stop).unwrap());
    assert_eq!(device.accepted.get(), 4);
    device.queued.set(0);
    trigger.set(Trigger::Cancel);
    assert_eq!(
        engine.pump_typed(&gate, session, &stop),
        Err(OperationError::Cancelled)
    );
    assert_eq!(engine.status().state, State::Stopped);
    assert_eq!(device.accepted.get(), 4);
    assert_eq!(device.resets.get(), 1);
}

#[test]
fn completed_source_fault_survives_later_stop_at_prime_and_pump() {
    for pumping in [false, true] {
        let (mut engine, trigger, device, stop, gate, session) = fixture();
        if pumping {
            engine.play_typed(&gate, session, &stop).unwrap();
            device.queued.set(0);
        }
        trigger.set(Trigger::Fault);
        let result = if pumping {
            engine.pump_typed(&gate, session, &stop)
        } else {
            engine.play_typed(&gate, session, &stop)
        };
        assert_eq!(
            result,
            Err(OperationError::Fault("read failed before Stop".into()))
        );
        assert_eq!(engine.status().state, State::Failed);
        assert_eq!(device.accepted.get(), if pumping { 4 } else { 0 });
    }
}

#[test]
fn real_endpoint_failure_survives_stop_raised_by_that_operation() {
    let (mut engine, _, device, stop, gate, session) = fixture();
    device.start_fault.set(true);
    assert_eq!(
        engine.play_typed(&gate, session, &stop),
        Err(OperationError::Fault(
            "endpoint Start failed before Stop".into()
        ))
    );
    assert_eq!(engine.status().state, State::Failed);
    assert!(stop.load(Ordering::Acquire));
    assert_eq!(device.queued.get(), 0);
}

#[test]
fn cancellation_cannot_acknowledge_a_failed_endpoint_reset() {
    let (mut engine, trigger, device, stop, gate, session) = fixture();
    trigger.set(Trigger::Cancel);
    device.reset_fault.set(true);
    assert_eq!(
        engine.play_typed(&gate, session, &stop),
        Err(OperationError::Fault("endpoint Reset failed".into()))
    );
    assert_eq!(engine.status().state, State::Failed);
    assert!(engine.reset_pending);
    device.reset_fault.set(false);
    engine.stop().unwrap();
    assert!(!engine.reset_pending);
    assert_eq!(engine.status().state, State::Failed);
}

#[test]
fn a_failed_engine_cannot_be_reclassified_by_a_later_cancelled_gate() {
    let (mut engine, trigger, _, stop, gate, session) = fixture();
    trigger.set(Trigger::Fault);
    assert_eq!(
        engine.play_typed(&gate, session, &stop),
        Err(OperationError::Fault("read failed before Stop".into()))
    );
    gate.cancel();
    assert!(matches!(
        engine.play_typed(&gate, session, &stop),
        Err(OperationError::Fault(_))
    ));
    assert!(matches!(
        engine.pump_typed(&gate, session, &stop),
        Err(OperationError::Fault(_))
    ));
    assert_eq!(engine.status().state, State::Failed);
}
