#![forbid(unsafe_code)]
//! Deterministic source preview. The piano plan borrows the decoded bank.
//! No device access, input hooks, network, or file operations in the mixer.

pub mod archive;
pub mod bank;
mod budget;
pub mod compare;
mod document;
mod expression;
mod instrument;
pub mod live;
pub mod practice;
mod queue_timing;
pub use queue_timing::{QueueTiming, QueueTimingError, queue_timing, queue_timing_typed};
pub mod wav;
mod window;
pub use document::{DocumentTiming, document_timing};
pub use instrument::BankIssue;
pub use window::range_duration;

/// Inspect only sounding source routes before showing an audition/export
/// error. Import and immutable source storage remain unaffected.
pub fn bank_issue(song: &pianino_midi::Song) -> Option<BankIssue> {
    instrument::bank_issue(song)
}

use bank::{Bank, Voice};
use pianino_midi::Song;
use std::ops::Range;

pub const RATE: u32 = 44_100;
pub const RELEASE: u64 = 26_460;
pub const MAX_VOICES: usize = 96;
// C1-continuous at the knee, approaching 0.995 without a hard stop.
fn bounded_peak(level: f32) -> f32 {
    let over = level.abs() - 0.90;
    if over <= 0. {
        level
    } else {
        (0.90 + 0.095 * (over / (0.095 + over))).copysign(level)
    }
}

const SONG_LIMIT: u64 = RATE as u64 * 60 * 60 * 4;
/// Upper bound for an internally rendered one-shot percussion voice.
pub const MAX_TAIL: u64 = RATE as u64 * 650 / 1000;

/// A rendering choice only. Existing entry points always select Classic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Classic,
    Expressive,
}

/// Local rendering only. Requested preserves the MIDI bank selection and
/// refuses unavailable banks. Builtin is an explicit substitute using the
/// same program in the bundled bank; source events and MIDI output stay intact.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BankSelection {
    #[default]
    Requested,
    Builtin,
}

/// Scale absolute musical positions exactly once, with halves rounded up.
/// Invalid speeds are rejected by the preflight before playback.
pub fn scaled_frame(frame: u64, speed: u8) -> u64 {
    let divisor = u64::from(speed.max(1));
    (frame.saturating_mul(100).saturating_add(divisor / 2)) / divisor
}

/// Queue playback has its own tempo choices. Practice keeps its four presets.
pub fn valid_queue_speed(speed: u8) -> bool {
    (50..=150).contains(&speed) && speed.is_multiple_of(5)
}

fn validate_voice(n: &pianino_midi::Note) -> Result<(), &'static str> {
    if n.pitch > 127 || !(1..=127).contains(&n.velocity) || n.channel > 15 || n.port > 127 {
        return Err("invalid MIDI voice");
    }
    Ok(())
}

fn validate_edges(
    n: &pianino_midi::Note,
    start: u64,
    key_up: u64,
    previous: u64,
    duration_ticks: u64,
) -> Result<(), &'static str> {
    if key_up < start
        || key_up == start && n.channel != 9
        || start < previous
        || n.end_tick > duration_ticks
    {
        return Err("invalid or sub-frame note");
    }
    Ok(())
}

fn checked_scaled_frame(frame: u64, speed: u8) -> Result<u64, &'static str> {
    let frame = scaled_frame(frame, speed);
    if frame <= SONG_LIMIT {
        Ok(frame)
    } else {
        Err("preview exceeds four hours")
    }
}

struct Event<'a> {
    start: u64,
    off: u64,
    end: u64,
    natural_end: u64,
    release: u64,
    pitch: u8,
    route: u16,
    pedalled: bool,
    voice: instrument::Voice<'a>,
    curve: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ready,
    Playing,
    Paused,
    Stopped,
    Finished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    pub position: u64,
    pub duration: u64,
    pub active: usize,
}

pub struct Preview<'a> {
    plan: Vec<Event<'a>>,
    window: window::Window,
    monitor: Option<live::Monitor<'a>>,
    active: Vec<usize>,
    next: usize,
    duration: u64,
    position: u64,
    state: State,
    guard_peaks: bool,
    clipped: u64,
    shortened: (usize, usize),
    gain: f32,
    curves: Vec<expression::Curve>,
}

impl<'a> Preview<'a> {
    /// Foreground preparation. Charge release tails against the voice budget.
    pub fn prepare(song: &Song, bank: &'a Bank) -> Result<Self, &'static str> {
        Self::prepare_at(song, bank, 100, None)
    }

    pub fn prepare_at(
        song: &Song,
        bank: &'a Bank,
        speed: u8,
        receiver: Option<live::Receiver>,
    ) -> Result<Self, &'static str> {
        Self::prepare_tone(song, bank, speed, receiver, None, Tone::Classic)
    }

    /// Compile the same immutable source for audition, practice or export.
    /// Range bounds are absolute unscaled positions, as in prepare_range.
    pub fn prepare_tone(
        song: &Song,
        bank: &'a Bank,
        speed: u8,
        receiver: Option<live::Receiver>,
        range: Option<Range<u64>>,
        tone: Tone,
    ) -> Result<Self, &'static str> {
        Self::prepare_selected_bank(
            song,
            bank,
            speed,
            receiver,
            range,
            tone,
            BankSelection::Requested,
        )
    }

    /// The caller must obtain an explicit bank choice before using Builtin.
    /// The choice belongs to this prepared rendering, never to the source.
    pub fn prepare_selected_bank(
        song: &Song,
        bank: &'a Bank,
        speed: u8,
        receiver: Option<live::Receiver>,
        range: Option<Range<u64>>,
        tone: Tone,
        selection: BankSelection,
    ) -> Result<Self, &'static str> {
        if let Some(range) = range {
            let full = Self::compile(song, bank, 100, None, tone, selection)?;
            return full.in_window(bank, speed, receiver, range);
        }
        if !matches!(speed, 50 | 70 | 85 | 100) {
            return Err("invalid practice speed");
        }
        Self::compile(song, bank, speed, receiver, tone, selection).map(Self::indexed)
    }

    /// Compile the whole song without a practice window or live input.
    /// The sample rate and release envelope are independent of musical tempo.
    pub fn prepare_queue(
        song: &Song,
        bank: &'a Bank,
        speed: u8,
        tone: Tone,
    ) -> Result<Self, &'static str> {
        Self::prepare_queue_selected_bank(song, bank, speed, tone, BankSelection::Requested)
    }

    pub fn prepare_queue_selected_bank(
        song: &Song,
        bank: &'a Bank,
        speed: u8,
        tone: Tone,
        selection: BankSelection,
    ) -> Result<Self, &'static str> {
        if !valid_queue_speed(speed) {
            return Err("invalid queue speed");
        }
        Self::compile(song, bank, speed, None, tone, selection).map(Self::indexed)
    }

    fn compile(
        song: &Song,
        bank: &'a Bank,
        speed: u8,
        receiver: Option<live::Receiver>,
        tone: Tone,
        selection: BankSelection,
    ) -> Result<Self, &'static str> {
        let frame = |tick| {
            song.tempo_map
                .tick_to_frame(tick, RATE)
                .ok_or("preview exceeds four hours")
                .and_then(|v| checked_scaled_frame(v, speed))
        };
        let mut duration = frame(song.duration_ticks)?;
        if song.notes.is_empty() || song.notes.len() > pianino_midi::MAX_NOTES {
            return Err("invalid note count");
        }
        let mut plan = Vec::with_capacity(song.notes.len());
        let mut instruments = instrument::Builder::new(song);
        let automation = (tone == Tone::Expressive)
            .then(|| expression::Builder::prepare(song, frame))
            .transpose()?;
        let mut previous = 0;
        for n in &song.notes {
            validate_voice(n)?;
            let start = frame(n.start_tick)?;
            let key_up = frame(n.end_tick)?;
            validate_edges(n, start, key_up, previous, song.duration_ticks)?;
            let (curve, release) = automation
                .as_ref()
                .map_or((0, n.end_tick), |a| a.resolve(n));
            let off = if release == n.end_tick || n.channel == 9 {
                key_up
            } else {
                frame(release)?
            };
            previous = start;
            let voice = instruments.voice(n, bank, tone, selection)?;
            let end = voice.end(start, off);
            duration = duration.max(end);
            let release = voice.release();
            plan.push(Event {
                start,
                off,
                end,
                natural_end: end,
                release,
                pitch: n.pitch,
                route: u16::from(n.port) * 16 + u16::from(n.channel),
                pedalled: n.channel != 9 && off > key_up,
                voice,
                curve,
            });
        }
        let shortened = budget::fit(&mut plan, &[], 0, duration)?;
        let monitor = receiver
            .map(|input| live::Monitor::new(input, &plan, bank, 0))
            .transpose()?;
        Ok(Self {
            window: window::Window::default(),
            monitor,
            plan,
            active: Vec::with_capacity(MAX_VOICES),
            next: 0,
            duration,
            position: 0,
            state: State::Ready,
            guard_peaks: false,
            clipped: 0,
            shortened,
            gain: 1.0,
            curves: automation.map_or_else(Vec::new, expression::Builder::finish),
        })
    }

    /// Preserve the time line (including the last release) when practising
    /// only one part of a preflighted song.
    pub fn pad_to(&mut self, frames: u64) -> Result<(), &'static str> {
        if frames > SONG_LIMIT + MAX_TAIL || self.state != State::Ready || self.window.limited {
            return Err("invalid practice length");
        }
        self.duration = self.duration.max(frames);
        Ok(())
    }

    pub fn status(&self) -> Status {
        Status {
            state: self.state,
            position: self.position,
            duration: self.duration,
            active: self.active.len(),
        }
    }

    pub fn monitoring(&self) -> bool {
        self.monitor.is_some()
    }

    /// Render-only adjustments in this preview, in order: release tails
    /// shortened, then older voices of a re-struck pitch ended early.
    pub fn shortened(&self) -> (usize, usize) {
        self.shortened
    }

    /// Real-time playback cannot scan future samples. Keep matched WAV pairs
    /// on their original linear path. The guard has no block or seek history.
    pub fn protect_peaks(&mut self) {
        self.guard_peaks = true;
    }

    pub fn clipped(&self) -> u64 {
        self.clipped
    }

    /// Static, pre-quantization attenuation for matched listening. The live
    /// device's independent volume ramp remains in the output adapter.
    pub fn set_gain(&mut self, gain: f32) {
        self.gain = if gain.is_nan() {
            0.0
        } else {
            gain.clamp(0.0, 1.0)
        };
    }

    pub fn play(&mut self) {
        if self.state == State::Finished {
            self.stop();
        }
        if matches!(self.state, State::Ready | State::Stopped) {
            self.active.extend_from_slice(&self.window.held);
            for &i in &self.active {
                let event = &mut self.plan[i];
                event
                    .voice
                    .seek(self.window.origin + self.position - event.start);
            }
        }
        self.state = State::Playing;
    }

    pub fn pause(&mut self) {
        if self.state == State::Playing {
            self.state = State::Paused;
        }
    }

    pub fn stop(&mut self) {
        if let Some(monitor) = &mut self.monitor {
            monitor.clear();
        }
        self.active.clear();
        self.position = 0;
        self.next = self.window.first;
        self.state = State::Stopped;
    }

    /// Control thread only. No modification at all on an invalid seek.
    /// At the exact boundary, new attacks are consumed in render, once.
    pub fn seek(&mut self, frame: u64) -> Result<(), &'static str> {
        if frame >= self.duration {
            return Err("frame outside preview");
        }
        if let Some(monitor) = &mut self.monitor {
            monitor.clear();
            monitor.begin_block(frame, frame);
        }
        self.position = frame;
        let absolute = self.window.origin + frame;
        self.next = self.plan.partition_point(|e| e.start < absolute);
        self.active.clear();
        self.active.extend(
            self.window
                .held
                .iter()
                .copied()
                .filter(|&i| self.plan[i].end > absolute),
        );
        // Skip fully expired blocks without touching their event/voice data.
        // Keep the original mixing order, including across long sustained notes.
        let first = self.window.first;
        let blocks = (self.next - first).div_ceil(window::SEEK_BLOCK);
        for (block, &end) in self.window.ends[..blocks].iter().enumerate() {
            if end <= absolute {
                continue;
            }
            let start = first + block * window::SEEK_BLOCK;
            for index in start..self.next.min(start + window::SEEK_BLOCK) {
                let e = &self.plan[index];
                if e.end > absolute && self.monitor.as_ref().is_none_or(|m| !m.human(index)) {
                    self.active.push(index);
                }
            }
        }
        for &i in &self.active {
            let event = &mut self.plan[i];
            event.voice.seek(absolute - event.start);
        }
        if self.state != State::Playing {
            self.state = State::Paused;
        }
        Ok(())
    }

    /// Fill mono PCM and return the number of advancing song frames.
    /// Pending attacks and post-release voices are half-open intervals.
    pub fn render(&mut self, output: &mut [i16]) -> usize {
        self.render_with(output, false, |_| {})
    }

    /// Interleaved left/right PCM from the same immutable plan. Return song
    /// frames, not sample count. An odd destination is rejected unchanged.
    pub fn render_stereo(&mut self, output: &mut [i16]) -> Result<usize, &'static str> {
        if !output.len().is_multiple_of(2) {
            return Err("stereo output requires complete frames");
        }
        Ok(self.render_with(output, true, |_| {}))
    }

    /// Keep offline peak/RMS analysis on the exact pre-quantization path.
    pub(crate) fn render_measure(
        &mut self,
        output: &mut [i16],
        sum_sq: &mut f64,
        peak: &mut f32,
    ) -> usize {
        self.render_with(output, false, |level| {
            *sum_sq += f64::from(level) * f64::from(level);
            *peak = peak.max(level.abs());
        })
    }

    pub(crate) fn render_measure_stereo(
        &mut self,
        output: &mut [i16],
        sum_sq: &mut f64,
        peak: &mut f32,
    ) -> usize {
        assert!(output.len().is_multiple_of(2));
        self.render_with(output, true, |level| {
            *sum_sq += f64::from(level) * f64::from(level);
            *peak = peak.max(level.abs());
        })
    }

    fn render_with(
        &mut self,
        output: &mut [i16],
        stereo: bool,
        mut measure: impl FnMut(f32),
    ) -> usize {
        if self.state != State::Playing {
            output.fill(0);
            return 0;
        }
        let channels = if stereo { 2 } else { 1 };
        let n = (self.duration - self.position).min((output.len() / channels) as u64) as usize;
        if let Some(monitor) = &mut self.monitor {
            monitor.begin_block(self.position, self.position + n as u64);
        }
        // Keep voice order stable and update the active set only at boundaries.
        // No allocation or per-frame scan of the pending event queue.
        let mut scratch = [0.0f32; 512];
        let mut right = [0.0f32; 512];
        let mut monitor_samples = [0.0f32; 512];
        let mut offset = 0;
        while offset < n {
            let at = self.window.origin + self.position;
            self.active.retain(|i| self.plan[*i].end > at);
            while self.next < self.plan.len() && self.plan[self.next].start == at {
                if self.monitor.as_ref().is_none_or(|m| !m.human(self.next)) {
                    self.active.push(self.next);
                }
                self.next += 1;
            }
            let mut end = at + (n - offset).min(scratch.len()) as u64;
            if let Some(event) = self.plan.get(self.next) {
                end = end.min(event.start);
            }
            for &id in &self.active {
                end = end.min(self.plan[id].end);
            }
            let count = (end - at) as usize;
            let samples = &mut scratch[..count];
            samples.fill(0.0);
            if stereo {
                right[..count].fill(0.);
            }
            for &id in &self.active {
                let e = &mut self.plan[id];
                if let Some(curve) = self.curves.get(e.curve) {
                    curve.mix(e, at, samples, stereo.then_some(&mut right[..count]));
                    continue;
                }
                for (i, sum) in samples.iter_mut().enumerate() {
                    let t = at + i as u64;
                    let env = e.envelope(t);
                    let value = e.voice.sample((t - e.start) as f64, t - e.start) * env * env;
                    *sum += value;
                    if stereo {
                        right[i] += value;
                    }
                }
            }
            if let Some(monitor) = &mut self.monitor {
                if stereo {
                    monitor_samples[..count].fill(0.);
                    monitor.mix(self.position, &mut monitor_samples[..count]);
                    for i in 0..count {
                        samples[i] += monitor_samples[i];
                        right[i] += monitor_samples[i];
                    }
                } else {
                    monitor.mix(self.position, samples);
                }
            }
            if self.window.limited {
                window::fade(samples, self.position, self.duration);
                if stereo {
                    window::fade(&mut right[..count], self.position, self.duration);
                }
            }
            for i in 0..count {
                for (channel, sum) in [samples[i], right[i]]
                    .into_iter()
                    .take(channels)
                    .enumerate()
                {
                    let level = sum * 0.65 * self.gain;
                    let level = if self.guard_peaks {
                        bounded_peak(level)
                    } else {
                        level
                    };
                    measure(level);
                    let pcm = (level * 32767.0).round();
                    if !(-32768.0..=32767.0).contains(&pcm) {
                        self.clipped += 1;
                    }
                    output[(offset + i) * channels + channel] = pcm as i16;
                }
            }
            self.position = end - self.window.origin;
            offset += count;
        }
        output[n * channels..].fill(0);
        if self.position == self.duration {
            if let Some(monitor) = &mut self.monitor {
                monitor.clear();
            }
            self.active.clear();
            self.state = State::Finished;
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Song {
        pianino_midi::parse(include_bytes!("../../../fixtures/dettato.mid")).unwrap()
    }

    #[test]
    fn queue_tempos_are_separate_from_practice_and_keep_the_same_score_limits() {
        let bank = bank::test_bank();
        let mut song = example();
        for speed in 0..=u8::MAX {
            let queue = Preview::prepare_queue(&song, &bank, speed, Tone::Classic);
            let allowed = (50..=150).step_by(5).any(|v| v == speed);
            assert_eq!(queue.is_ok(), allowed, "queue {speed}");
            let practice = Preview::prepare_tone(&song, &bank, speed, None, None, Tone::Classic);
            assert_eq!(practice.is_ok(), matches!(speed, 50 | 70 | 85 | 100));
            assert_eq!(
                range_duration(&(1..10), 10, speed).is_ok(),
                practice.is_ok()
            );
        }
        song.duration_ticks = u64::MAX;
        assert!(Preview::prepare_queue(&song, &bank, 50, Tone::Classic).is_err());
        let mut song = example();
        song.notes = vec![song.notes[0].clone(); MAX_VOICES + 1];
        assert!(Preview::prepare_queue(&song, &bank, 150, Tone::Expressive).is_err());
        song.notes.truncate(1);
        song.notes[0].channel = 9;
        assert!(Preview::prepare_queue(&song, &bank, 125, Tone::Classic).is_ok());
    }

    #[test]
    fn pause_resume_seek_stop_and_natural_finish_are_sample_exact() {
        let bank = bank::test_bank();
        let song = example();
        let mut preview = Preview::prepare(&song, &bank).unwrap();
        let mut full = vec![0; preview.duration as usize];
        preview.play();
        assert_eq!(preview.render(&mut full), full.len());
        assert_eq!(preview.status().state, State::Finished);
        assert!(full[..22_215].iter().all(|&n| n == 0));
        // This fixture names oboe and selects program 68. Its legacy synth
        // begins at zero phase with an attack ramp, unlike a piano sample.
        assert!(matches!(preview.plan[0].voice, instrument::Voice::Synth(_)));
        assert_eq!(full[22_215], 0);
        assert!(full[22_216..22_247].iter().any(|&n| n != 0));
        let mut block = [9; 123];
        assert_eq!(preview.render(&mut block), 0);
        assert_eq!(block, [0; 123]);
        preview.play();
        let mut split = vec![0; full.len()];
        for part in split.chunks_mut(997) {
            if preview.position == 22_931 {
                preview.pause();
                let paused = preview.status();
                assert!(paused.active > 0);
                assert_eq!(preview.render(&mut block), 0);
                assert_eq!(block, [0; 123]);
                assert_eq!(preview.status(), paused);
                preview.play();
            }
            assert_eq!(preview.render(part), part.len());
        }
        assert_eq!(split, full);
        for pos in [22_215, 26_999, 45_000, 122_334, 300_002] {
            preview.seek(pos).unwrap();
            let before = preview.status();
            assert!(preview.seek(u64::MAX).is_err());
            assert_eq!(before, preview.status());
            preview.play();
            preview.render(&mut block);
            let start = pos as usize;
            assert_eq!(block, full[start..start + block.len()]);
            preview.stop();
            assert_eq!(preview.status().active, 0);
            assert_eq!(preview.status().position, 0);
            assert_eq!(preview.render(&mut block), 0);
            assert_eq!(block, [0; 123]);
        }
    }

    #[test]
    fn live_peak_protection_is_linear_until_the_knee_and_preserves_sign() {
        for i in -9000..=9000 {
            let x = i as f32 / 10_000.;
            assert_eq!(bounded_peak(x).to_bits(), x.to_bits());
        }
        let mut prev = 0.9;
        for i in 9001..=100000 {
            let x = i as f32 / 10_000.;
            let y = bounded_peak(x);
            assert!(y >= prev && y < 0.996);
            assert_eq!(bounded_peak(-x), -y);
            prev = y;
        }
        let bank = bank::test_bank();
        let mut song = example();
        song.notes = vec![song.notes[0].clone(); MAX_VOICES];
        let mut p = Preview::prepare(&song, &bank).unwrap();
        let mut pcm = vec![0; p.status().duration as usize];
        p.protect_peaks();
        p.play();
        p.render(&mut pcm);
        assert_eq!(p.clipped(), 0);
        assert!(pcm.iter().all(|s| s.unsigned_abs() < 32610));
        assert!(pcm.iter().any(|s| s.unsigned_abs() > 30000));
    }

    #[test]
    fn rejects_invalid_and_overfull_charts_before_start() {
        let bank = bank::test_bank();
        let mut song = example();
        let note = song.notes[0].clone();
        song.notes = vec![note; MAX_VOICES];
        assert!(Preview::prepare(&song, &bank).is_ok());
        song.notes.push(song.notes[0].clone());
        assert!(Preview::prepare(&song, &bank).is_err());
        song.notes.truncate(1);
        song.notes[0].channel = 9;
        assert!(Preview::prepare(&song, &bank).is_ok());
        song.notes[0].channel = 0;
        song.notes[0].end_tick = song.notes[0].start_tick;
        assert!(Preview::prepare(&song, &bank).is_err());
    }
}
