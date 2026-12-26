//! Explicit, finite test of the selected primary render endpoint.
//! No microphone capture, game target, key input or monitor fallback.
use super::{BLOCK, Route, Timeline, VocalRead, output::VocalOutput};
use pianino_output::{OperationError, Sink, StartGate};
use pianino_preview::RATE;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub const TEST_FRAMES: u64 = RATE as u64;
const AMPLITUDE: f64 = 4096.0;
const FADE: u64 = RATE as u64 / 100;

pub struct TestSignal;

impl VocalRead for TestSignal {
    fn frames(&self) -> u64 {
        TEST_FRAMES
    }

    fn read_at(&mut self, start: u64, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
        self.read_at_typed(start, dst, stop).map_err(Into::into)
    }

    fn read_at_typed(
        &mut self,
        start: u64,
        dst: &mut [i16],
        stop: &AtomicBool,
    ) -> Result<usize, OperationError> {
        dst.fill(0);
        OperationError::check_stop(stop)?;
        if start > TEST_FRAMES || dst.len() > BLOCK {
            return Err("Диапазон тестового сигнала неверен.".into());
        }
        let count = (TEST_FRAMES - start).min(dst.len() as u64) as usize;
        for (i, sample) in dst[..count].iter_mut().enumerate() {
            let frame = start + i as u64;
            let envelope = frame.min(TEST_FRAMES - 1 - frame).min(FADE) as f64 / FADE as f64;
            let phase = std::f64::consts::TAU * 440.0 * frame as f64 / f64::from(RATE);
            *sample = (phase.sin() * AMPLITUDE * envelope).round() as i16;
        }
        if stop.load(Ordering::Acquire) {
            dst.fill(0);
            return Err(OperationError::Cancelled);
        }
        Ok(count)
    }
}

/// The caller obtains separate explicit approval before calling this.
/// The exact configured cable ID is the sole endpoint passed to open.
pub fn prepare<S: Sink>(
    route: &Route,
    cancel: Arc<AtomicBool>,
    open: impl FnOnce(&str) -> Result<S, String>,
) -> Result<VocalOutput<TestSignal, S>, String> {
    prepare_typed(route, cancel, open).map_err(Into::into)
}

pub fn prepare_typed<S: Sink>(
    route: &Route,
    cancel: Arc<AtomicBool>,
    open: impl FnOnce(&str) -> Result<S, String>,
) -> Result<VocalOutput<TestSignal, S>, OperationError> {
    OperationError::check_stop(&cancel)?;
    let gate = Arc::new(StartGate::new());
    let session = gate.request();
    let sink = open(route.vocal())?;
    let timeline = Timeline::new(TEST_FRAMES, TEST_FRAMES, 0)?;
    VocalOutput::prepare_with_faults_typed(
        TestSignal,
        timeline,
        sink,
        None,
        gate,
        session,
        cancel,
        super::fault::FaultLog::default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Unopened;
    impl Sink for Unopened {
        fn capacity(&self) -> usize {
            unreachable!()
        }
        fn padding(&self) -> Result<usize, String> {
            unreachable!()
        }
        fn submit(&mut self, _: &[i16]) -> Result<(), String> {
            unreachable!()
        }
        fn start(&mut self) -> Result<(), String> {
            unreachable!()
        }
        fn pause(&mut self) -> Result<(), String> {
            unreachable!()
        }
        fn reset(&mut self) -> Result<(), String> {
            unreachable!()
        }
    }

    #[test]
    fn test_output_cancel_and_actual_open_fault_keep_different_outcomes() {
        let route = Route::new("explicit cable".into(), None).unwrap();
        let stop = Arc::new(AtomicBool::new(true));
        assert_eq!(
            prepare_typed::<Unopened>(&route, stop.clone(), |_| panic!("cancelled open")).err(),
            Some(OperationError::Cancelled)
        );
        stop.store(false, Ordering::Release);
        let result = prepare_typed::<Unopened>(&route, stop.clone(), |id| {
            assert_eq!(id, "explicit cable");
            stop.store(true, Ordering::Release);
            Err("selected endpoint disconnected".into())
        });
        assert_eq!(
            result.err(),
            Some(OperationError::Fault(
                "selected endpoint disconnected".into()
            ))
        );
        let mut dst = [99; 8];
        assert_eq!(
            TestSignal.read_at_typed(0, &mut dst, &stop),
            Err(OperationError::Cancelled)
        );
        assert_eq!(dst, [0; 8]);
    }

    #[test]
    fn test_tone_is_bounded_faded_and_cancellable() {
        let mut tone = TestSignal;
        let stop = AtomicBool::new(false);
        let mut block = [0; BLOCK];
        let mut peak = 0;
        let mut at = 0;
        while at < TEST_FRAMES {
            let n = tone.read_at(at, &mut block, &stop).unwrap();
            assert!(n > 0);
            if at == 0 {
                assert_eq!(block[0], 0);
            }
            if at + n as u64 == TEST_FRAMES {
                assert_eq!(block[n - 1], 0);
                assert!(block[n..].iter().all(|&s| s == 0));
            }
            peak = peak.max(block[..n].iter().map(|s| s.unsigned_abs()).max().unwrap());
            at += n as u64;
        }
        assert_eq!(at, TEST_FRAMES);
        assert!(peak > 4000 && peak <= 4096);
        assert_eq!(tone.read_at(at, &mut block, &stop).unwrap(), 0);
        stop.store(true, Ordering::Release);
        assert!(tone.read_at(0, &mut block, &stop).is_err());
        assert_eq!(block, [0; BLOCK]);
    }
}
