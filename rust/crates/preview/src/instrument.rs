//! The recorded piano remains unchanged. Other families and drums use the
//! pinned 3.18.7 PianoPcmRenderer formulas (1439b74a… in sources.sha256).
//! Tables are built before playback; voices never allocate while rendering.
use crate::{BankSelection, RATE, RELEASE, Tone, bank};
use pianino_midi::{ControlMessage, Note, Song};
use std::{collections::BTreeMap, f64::consts::TAU, sync::Arc};

const TABLE: usize = 2048;
const SYNTH_RELEASE: u64 = RATE as u64 * 120 / 1000;
// Explicit local CC67 response; MIDI does not prescribe an attenuation curve.
const SOFT_GAIN: f64 = 0.7;

/// Exact MIDI route and patch that needs an unavailable local bank. Bank
/// selection is committed by Program Change; silent channels do not block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BankIssue {
    pub port: u8,
    /// Zero-based MIDI channel, as in the archived event.
    pub channel: u8,
    pub bank_msb: u8,
    pub bank_lsb: u8,
    /// Zero-based MIDI program (0–127).
    pub program: u8,
}

impl std::fmt::Display for BankIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Нет локального банка MIDI {}:{}; порт {}, канал {}, программа {} (0–127)",
            self.bank_msb,
            self.bank_lsb,
            self.port,
            u16::from(self.channel) + 1,
            self.program
        )
    }
}

pub(super) fn bank_issue(song: &Song) -> Option<BankIssue> {
    let builder = Builder::new(song);
    song.notes.iter().find_map(|note| {
        let setup = builder.setup(note);
        (setup.bank != [0, 0]).then_some(BankIssue {
            port: note.port,
            channel: note.channel,
            bank_msb: setup.bank[0],
            bank_lsb: setup.bank[1],
            program: setup.program,
        })
    })
}

#[derive(Clone, Copy, Default)]
struct Setup {
    program: u8,
    bank: [u8; 2],
    soft: bool,
}

#[derive(Default)]
struct Channel {
    pending_bank: [u8; 2],
    setup: Setup,
    changes: Vec<((u64, u32), Setup)>,
}

pub(super) struct Builder {
    channels: BTreeMap<(u8, u8), Channel>,
    waves: BTreeMap<(u8, u8), Arc<[f32; TABLE]>>,
}

impl Builder {
    pub(super) fn new(song: &Song) -> Self {
        Self::new_checked(song, || Ok(())).expect("infallible control scan")
    }

    pub(super) fn new_checked(
        song: &Song,
        check: impl Fn() -> Result<(), &'static str>,
    ) -> Result<Self, &'static str> {
        let mut channels = BTreeMap::<_, Channel>::new();
        for control in song.controls() {
            check()?;
            use ControlMessage::{Change, Program};
            if !matches!(control.message, Change(0 | 32 | 67 | 121, _) | Program(_)) {
                continue;
            }
            let channel = channels.entry((control.port, control.channel)).or_default();
            match control.message {
                Change(0, value) => channel.pending_bank[0] = value,
                Change(32, value) => channel.pending_bank[1] = value,
                Program(value) => {
                    channel.setup.program = value;
                    channel.setup.bank = channel.pending_bank;
                }
                Change(67, value) => channel.setup.soft = value >= 64,
                Change(121, _) => channel.setup.soft = false,
                _ => unreachable!(),
            }
            channel
                .changes
                .push(((control.tick, control.prior_attacks), channel.setup));
        }
        Ok(Self {
            channels,
            waves: BTreeMap::new(),
        })
    }

    fn setup(&self, note: &Note) -> Setup {
        self.channels
            .get(&(note.port, note.channel))
            .and_then(|channel| {
                let end = channel
                    .changes
                    .partition_point(|(key, _)| *key <= (note.start_tick, note.attack_order));
                end.checked_sub(1).map(|index| channel.changes[index].1)
            })
            .unwrap_or_default()
    }

    /// Exact lifetime of a validated voice without building any oscillator
    /// table or retaining sample data. The renderer uses the same constants.
    pub(super) fn timing(
        &self,
        note: &Note,
        bank: &bank::Bank,
    ) -> Result<VoiceTiming, &'static str> {
        let setup = self.setup(note);
        if setup.bank != [0, 0] {
            return Err("Для выбранного в MIDI банка нет локального звукового набора");
        }
        if note.channel == 9 {
            return Ok(VoiceTiming::Percussion(Drum::frames_for(note.pitch)));
        }
        if setup.program / 8 == 0 {
            bank.voice(note.pitch, note.velocity)
                .ok_or("invalid piano note")?;
            Ok(VoiceTiming::Release(RELEASE))
        } else {
            Ok(VoiceTiming::Release(SYNTH_RELEASE))
        }
    }

    pub(super) fn voice<'a>(
        &mut self,
        note: &Note,
        bank: &'a bank::Bank,
        tone: Tone,
        selection: BankSelection,
    ) -> Result<Voice<'a>, &'static str> {
        let setup = self.setup(note);
        if setup.bank != [0, 0] && selection == BankSelection::Requested {
            return Err("Для выбранного в MIDI банка нет локального звукового набора");
        }
        let soft = if tone == Tone::Expressive && setup.soft {
            SOFT_GAIN
        } else {
            1.
        };
        if note.channel == 9 {
            return Ok(Voice::Drum(Drum::new(note, soft)));
        }
        let family = setup.program / 8;
        if family == 0 {
            let mut voice = bank
                .voice(note.pitch, note.velocity)
                .ok_or("invalid piano note")?;
            if tone == Tone::Expressive {
                voice.shape_velocity(note.velocity);
            }
            return Ok(Voice::Piano(voice, soft as f32));
        }
        let frequency = 440. * ((f64::from(note.pitch) - 69.) / 12.).exp2();
        let wave = self
            .waves
            .entry((family, note.pitch))
            .or_insert_with(|| {
                let harmonics = ((f64::from(RATE) * 0.48 / frequency) as usize).clamp(1, 8);
                let weights: Vec<_> = (1..=harmonics).map(|h| weight(family, h)).collect();
                let normalizer: f64 = weights.iter().sum();
                Arc::new(std::array::from_fn(|i| {
                    (weights
                        .iter()
                        .enumerate()
                        .map(|(h, w)| (i as f64 * (TAU / TABLE as f64) * (h + 1) as f64).sin() * w)
                        .sum::<f64>()
                        / normalizer) as f32
                }))
            })
            .clone();
        Ok(Voice::Synth(Synth {
            wave,
            step: frequency * TABLE as f64 / f64::from(RATE),
            attack: f64::from(RATE)
                * match family {
                    5 | 6 | 11 => 0.025,
                    7..=9 => 0.010,
                    _ => 0.003,
                },
            decay: -match family {
                2 | 5..=11 => 0.07,
                1 | 14 => 2.4 + frequency / 1800.,
                3 | 4 | 13 => 1.2 + frequency / 1400.,
                _ => 0.65 + frequency / 1700.,
            } / f64::from(RATE),
            amplitude: amplitude(note.velocity) * soft,
        }))
    }
}

fn amplitude(velocity: u8) -> f64 {
    // The common mixer already applies its historical 0.65 master headroom.
    // Compensate here only for the new legacy synth/drum path.
    0.32 * (f64::from(velocity) / 127.).powf(1.55) / f64::from(0.65f32)
}

fn weight(family: u8, harmonic: usize) -> f64 {
    let h = harmonic as f64;
    match family {
        1 => match harmonic {
            1 => 1.,
            3 | 7 => 0.25,
            _ => 0.03,
        },
        2 => {
            if matches!(harmonic, 1 | 2 | 4) {
                1. / h
            } else {
                0.06 / h
            }
        }
        3 => (if harmonic.is_multiple_of(2) { 0.7 } else { 1. }) / h.powf(1.45),
        4 => 1. / h.powf(2.8),
        5 => 1. / h.powf(1.1),
        6 => (if harmonic.is_multiple_of(2) { 0.65 } else { 1. }) / h.powf(1.65),
        7 => 1. / h.powf(0.9),
        8 => {
            if harmonic.is_multiple_of(2) {
                0.
            } else {
                1. / h
            }
        }
        9 => {
            if harmonic == 1 {
                1.
            } else {
                0.22 / h.powi(2)
            }
        }
        10 => {
            if harmonic.is_multiple_of(2) {
                0.03 / h
            } else {
                1. / h
            }
        }
        11 => 1. / h.powf(3.3),
        12 => match harmonic {
            1 => 1.,
            5 => 0.6,
            _ => 0.04,
        },
        13 => (if harmonic.is_multiple_of(3) { 0.8 } else { 1. }) / h.powf(1.25),
        14 => {
            if harmonic == 1 {
                1.
            } else {
                0.4 / h.sqrt()
            }
        }
        15 => {
            if harmonic == 1 {
                1.
            } else {
                0.7 / h
            }
        }
        _ => unreachable!(),
    }
}

#[derive(Clone, Copy)]
pub(super) enum VoiceTiming {
    Release(u64),
    Percussion(u64),
}

impl VoiceTiming {
    pub(super) fn end(self, start: u64, off: u64) -> u64 {
        match self {
            Self::Release(frames) => off + frames,
            Self::Percussion(frames) => start + frames,
        }
    }
}

pub(super) enum Voice<'a> {
    Piano(bank::Voice<'a>, f32),
    Synth(Synth),
    Drum(Drum),
}

impl Voice<'_> {
    pub(super) fn release(&self) -> u64 {
        match self {
            Self::Piano(..) => RELEASE,
            Self::Synth(..) => SYNTH_RELEASE,
            Self::Drum(..) => 0,
        }
    }

    pub(super) fn end(&self, start: u64, off: u64) -> u64 {
        let timing = if let Self::Drum(drum) = self {
            VoiceTiming::Percussion(drum.frames())
        } else {
            VoiceTiming::Release(self.release())
        };
        timing.end(start, off)
    }

    pub(super) fn percussion(&self) -> bool {
        matches!(self, Self::Drum(_))
    }

    pub(super) fn seek(&mut self, age: u64) {
        if let Self::Drum(drum) = self {
            drum.seek(age);
        }
    }

    pub(super) fn sample(&mut self, phase: f64, age: u64) -> f32 {
        match self {
            Self::Piano(voice, soft) => voice.sample_at(phase) * *soft,
            Self::Synth(voice) => {
                let phase = phase * voice.step % TABLE as f64;
                let i = phase as usize;
                let fraction = phase - i as f64;
                let wave = f64::from(voice.wave[i]) * (1. - fraction)
                    + f64::from(voice.wave[(i + 1) % TABLE]) * fraction;
                (wave
                    * voice.amplitude
                    * (voice.decay * age as f64).exp()
                    * (age as f64 / voice.attack).min(1.)) as f32
            }
            Self::Drum(drum) => drum.sample(age),
        }
    }
}

pub(super) struct Synth {
    wave: Arc<[f32; TABLE]>,
    step: f64,
    attack: f64,
    decay: f64,
    amplitude: f64,
}

pub(super) struct Drum {
    pitch: u8,
    seed: u32,
    noise: u32,
    filtered: f64,
    next: u64,
    amplitude: f64,
}

impl Drum {
    fn new(note: &Note, soft: f64) -> Self {
        let seed = note
            .attack_order
            .wrapping_add(1)
            .wrapping_mul(747_796_405)
            .wrapping_add(u32::from(note.pitch).wrapping_mul(2_891_336_453))
            | 1;
        Self {
            pitch: note.pitch,
            seed,
            noise: seed,
            filtered: 0.,
            next: 0,
            amplitude: amplitude(note.velocity) * soft,
        }
    }

    fn frames(&self) -> u64 {
        Self::frames_for(self.pitch)
    }

    fn frames_for(pitch: u8) -> u64 {
        u64::from(RATE)
            * match pitch {
                46 | 49 | 51 | 57 => 650,
                42 | 44 => 100,
                35 | 36 => 300,
                _ => 220,
            }
            / 1000
    }

    fn advance(&mut self) -> f64 {
        self.noise ^= self.noise << 13;
        self.noise ^= self.noise >> 17;
        self.noise ^= self.noise << 5;
        let value = f64::from(self.noise) / f64::from(u32::MAX) * 2. - 1.;
        self.filtered += 0.12 * (value - self.filtered);
        self.next += 1;
        value
    }

    fn seek(&mut self, age: u64) {
        let age = age.min(self.frames());
        if age < self.next {
            self.noise = self.seed;
            self.filtered = 0.;
            self.next = 0;
        }
        while self.next < age {
            self.advance();
        }
    }

    fn sample(&mut self, age: u64) -> f32 {
        if age >= self.frames() {
            return 0.;
        }
        self.seek(age);
        let t = age as f64 / f64::from(RATE);
        let noise = self.advance();
        let value = match self.pitch {
            35 | 36 => {
                (TAU * (52. * t + 4. * (1. - (-35. * t).exp()))).sin() * (-18. * t).exp()
                    + 0.18 * noise * (-160. * t).exp()
            }
            37..=40 => (0.8 * noise + 0.35 * (TAU * 185. * t).sin()) * (-22. * t).exp(),
            42 | 44 | 46 | 49 | 51 | 52 | 55 | 57 | 59 => {
                (noise - self.filtered)
                    * (-(if matches!(self.pitch, 42 | 44) {
                        48.
                    } else {
                        8.
                    }) * t)
                        .exp()
            }
            pitch => {
                let frequency = 85. * ((f64::from(pitch) - 41.) / 18.).exp2();
                (0.72 * (TAU * frequency * t).sin() + 0.3 * noise) * (-20. * t).exp()
            }
        };
        (value * self.amplitude) as f32
    }
}

#[cfg(test)]
mod tests;
