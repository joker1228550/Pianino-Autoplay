//! Explicit, finite test of the selected primary render endpoint.
//! No microphone capture, game target, key input or monitor fallback.
use super::{BLOCK, Route, Timeline, VocalRead, output::VocalOutput};
use pianino_output::{Sink, StartGate};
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
        dst.fill(0);
        if start > TEST_FRAMES || dst.len() > BLOCK || stop.load(Ordering::Acquire) {
            return Err("Тестовый сигнал отменён или диапазон неверен.".into());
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
            return Err("Тестовый сигнал отменён.".into());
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
    if cancel.load(Ordering::Acquire) {
        return Err("Тестовый сигнал отменён.".into());
    }
    let gate = Arc::new(StartGate::new());
    let session = gate.request();
    let sink = open(route.vocal())?;
    let timeline = Timeline::new(TEST_FRAMES, TEST_FRAMES, 0)?;
    VocalOutput::prepare(TestSignal, timeline, sink, None, gate, session, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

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
