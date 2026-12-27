use super::*;
use std::sync::{Arc, atomic::Ordering};

struct Recording {
    channels: usize,
    capacity: usize,
    calls: Vec<&'static str>,
    pcm: Vec<i16>,
    failure: Option<&'static str>,
    cancel_on_submit: Option<Arc<AtomicBool>>,
}
impl Recording {
    fn new(capacity: usize) -> Self {
        Self {
            channels: 2,
            capacity,
            calls: Vec::new(),
            pcm: Vec::new(),
            failure: None,
            cancel_on_submit: None,
        }
    }
    fn record(&mut self, name: &'static str) -> Result<(), String> {
        self.calls.push(name);
        if self.failure == Some(name) {
            return Err(format!("failed {name}"));
        }
        Ok(())
    }
}
impl Sink for Recording {
    fn channels(&self) -> usize {
        self.channels
    }
    fn capacity(&self) -> usize {
        self.capacity
    }
    fn padding(&self) -> Result<usize, String> {
        Ok(0)
    }
    fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
        self.record("submit")?;
        assert!(pcm.len().is_multiple_of(self.channels));
        assert!(pcm.len() / self.channels <= self.capacity);
        self.pcm.extend_from_slice(pcm);
        if let Some(cancel) = &self.cancel_on_submit {
            cancel.store(true, Ordering::Release);
        }
        Ok(())
    }
    fn start(&mut self) -> Result<(), String> {
        self.record("start")
    }
    fn pause(&mut self) -> Result<(), String> {
        panic!("a calibration cue must not pause")
    }
    fn reset(&mut self) -> Result<(), String> {
        self.record("reset")
    }
}

#[test]
fn stereo_cue_retains_twenty_ms_and_each_original_mono_sample() {
    // Frozen mono-cue formula from the earlier implementation. Only channel
    // interleaving may change; truncating the cue still counts source frames.
    let original = |frames: usize, volume: u8| {
        (0..frames)
            .map(|i| {
                let t = i as f32 / frames as f32;
                let wave = (std::f32::consts::TAU * 880. * i as f32 / RATE as f32).sin();
                (80. * volume as f32 * wave * (1. - t).powi(2)) as i16
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(FRAMES, 882);
    assert_eq!(FRAMES * 1_000 / RATE as usize, 20);
    for capacity in [1, 127, 256, 881, 882, 2_048] {
        for volume in [0, 1, 65, 100] {
            let mut stream = Recording::new(capacity);
            let before = Instant::now();
            let started = click(&mut stream, volume, &AtomicBool::new(false)).unwrap();
            assert!((before..=Instant::now()).contains(&started));
            assert_eq!(stream.calls, ["reset", "submit", "start"]);
            let frames = capacity.min(882);
            assert_eq!(stream.pcm.len(), 2 * frames);
            let mono = original(frames, volume);
            for (pair, sample) in stream.pcm.chunks_exact(2).zip(mono) {
                assert_eq!(pair, [sample, sample]);
            }
        }
    }
}

#[test]
fn incompatible_width_or_empty_buffer_cannot_emit_a_cue() {
    for (channels, capacity) in [(0, 882), (1, 882), (4, 882), (2, 0)] {
        let mut stream = Recording::new(capacity);
        stream.channels = channels;
        assert!(click(&mut stream, 65, &AtomicBool::new(false)).is_err());
        assert!(stream.calls.is_empty());
        assert!(stream.pcm.is_empty());
    }
}

#[test]
fn cancellation_and_sink_failures_cannot_report_a_started_cue() {
    let mut stream = Recording::new(882);
    assert!(click(&mut stream, 65, &AtomicBool::new(true)).is_err());
    assert!(stream.calls.is_empty());

    let cancel = Arc::new(AtomicBool::new(false));
    stream.cancel_on_submit = Some(cancel.clone());
    assert_eq!(
        click(&mut stream, 65, &cancel),
        Err(OperationError::Cancelled)
    );
    assert_eq!(stream.calls, ["reset", "submit"]);
    for (failure, expected) in [
        ("reset", vec!["reset"]),
        ("submit", vec!["reset", "submit"]),
        ("start", vec!["reset", "submit", "start"]),
    ] {
        let mut stream = Recording::new(882);
        stream.failure = Some(failure);
        assert_eq!(
            click(&mut stream, 65, &AtomicBool::new(false)),
            Err(OperationError::Fault(format!("failed {failure}")))
        );
        assert_eq!(stream.calls, expected);
    }
}
