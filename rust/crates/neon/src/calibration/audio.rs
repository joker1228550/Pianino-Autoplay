//! The reaction cue uses the same stereo source format as Studio playback.
//! Its timestamp describes stream start, never physical loudspeaker latency.
use pianino_output::Sink;
use pianino_preview::RATE;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

const CHANNELS: usize = 2;
const FRAMES: usize = RATE as usize / 50;

/// Retain the original 20 ms cue and amplitude in both channels. Sink
/// capacity counts frames; interleaving doubles samples, never duration.
pub(crate) fn click(
    stream: &mut impl Sink,
    volume: u8,
    cancelled: &AtomicBool,
) -> Result<Instant, String> {
    if cancelled.load(Ordering::Acquire) {
        return Err("Тест отменён".into());
    }
    if stream.channels() != CHANNELS || stream.capacity() == 0 {
        return Err("Неверный стереоформат калибровки".into());
    }
    let mut pcm = [0_i16; FRAMES * CHANNELS];
    let frames = FRAMES.min(stream.capacity());
    for (i, pair) in pcm[..frames * CHANNELS]
        .chunks_exact_mut(CHANNELS)
        .enumerate()
    {
        let t = i as f32 / frames as f32;
        let wave = (std::f32::consts::TAU * 880. * i as f32 / RATE as f32).sin();
        let sample = (80. * volume as f32 * wave * (1. - t).powi(2)) as i16;
        pair.fill(sample);
    }
    stream.reset()?;
    stream.submit(&pcm[..frames * CHANNELS])?;
    if cancelled.load(Ordering::Acquire) {
        return Err("Тест отменён".into());
    }
    stream.start()?;
    Ok(Instant::now())
}

#[cfg(test)]
mod tests;
