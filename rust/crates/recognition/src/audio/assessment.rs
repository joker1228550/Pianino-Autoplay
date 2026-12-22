//! Exact signal inventory of the selected native PCM. No instrument
//! classifier, inference, resampling, normalization or silence threshold.
//! Stereo channels are examined independently before the existing mono fold.
use super::{BLOCK, INVALID, READ, SAMPLE, SECONDS, check, directory_bounded};
use std::{
    io::{Read, Seek, SeekFrom},
    sync::atomic::AtomicBool,
};

const WINDOWS: u64 = 7;
const WINDOW_SECONDS: u64 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityWindow {
    pub first: u64,
    pub end: u64,
    pub signal: u64,
    pub mono: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioAssessment {
    pub rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub signal: u64,
    pub mono: u64,
    pub windows: Vec<ActivityWindow>,
}

fn geometry(rate: u32, frames: u64) -> Result<Vec<ActivityWindow>, String> {
    if !(8000..=192_000).contains(&rate) || frames == 0 || frames > SECONDS as u64 * u64::from(rate)
    {
        return Err(INVALID.into());
    }
    let width = WINDOW_SECONDS * u64::from(rate);
    let count = frames.div_ceil(width).min(WINDOWS);
    let mut result = Vec::with_capacity(count as usize);
    for i in 0..count {
        let (first, end) = if frames <= WINDOWS * width {
            (i * frames / count, (i + 1) * frames / count)
        } else {
            let first = i * (frames - width) / (count - 1);
            (first, first + width)
        };
        result.push(ActivityWindow {
            first,
            end,
            signal: 0,
            mono: 0,
        });
    }
    Ok(result)
}

impl AudioAssessment {
    pub fn encode(&self) -> String {
        let mut text = format!(
            "rate={}\nchannels={}\nframes={}\nsignal.frames={}\nmono.frames={}\nwindows={}\n",
            self.rate,
            self.channels,
            self.frames,
            self.signal,
            self.mono,
            self.windows.len()
        );
        for w in &self.windows {
            use std::fmt::Write;
            let _ = writeln!(text, "window={},{},{},{}", w.first, w.end, w.signal, w.mono);
        }
        text.push_str("classification=not-run\nactivation=none\n");
        text
    }

    pub fn decode(text: &str) -> Result<Self, String> {
        fn number(raw: &str) -> Result<u64, String> {
            let n: u64 = raw.parse().map_err(|_| INVALID)?;
            if n.to_string() != raw {
                return Err(INVALID.into());
            }
            Ok(n)
        }
        fn field(lines: &mut std::str::Lines<'_>, key: &str) -> Result<u64, String> {
            number(
                lines
                    .next()
                    .and_then(|s| s.strip_prefix(key))
                    .ok_or(INVALID)?,
            )
        }
        if text.len() > 2048 {
            return Err(INVALID.into());
        }
        let mut lines = text.lines();
        let rate = u32::try_from(field(&mut lines, "rate=")?).map_err(|_| INVALID)?;
        let channels = u16::try_from(field(&mut lines, "channels=")?).map_err(|_| INVALID)?;
        let frames = field(&mut lines, "frames=")?;
        let signal = field(&mut lines, "signal.frames=")?;
        let mono = field(&mut lines, "mono.frames=")?;
        let mut windows = geometry(rate, frames)?;
        if !(1..=2).contains(&channels)
            || signal > frames
            || mono > signal
            || channels == 1 && mono != signal
            || field(&mut lines, "windows=")? != windows.len() as u64
        {
            return Err(INVALID.into());
        }
        let mut covered = 0;
        let mut signal_sum = 0;
        let mut mono_sum = 0;
        for window in &mut windows {
            let raw = lines
                .next()
                .and_then(|s| s.strip_prefix("window="))
                .ok_or(INVALID)?;
            let mut values = raw.split(',');
            let mut next = || number(values.next().ok_or(INVALID)?);
            let first = next()?;
            let end = next()?;
            let active = next()?;
            let mixed = next()?;
            let width = window.end - window.first;
            if first != window.first
                || end != window.end
                || active > width
                || mixed > active
                || channels == 1 && active != mixed
                || values.next().is_some()
            {
                return Err(INVALID.into());
            }
            window.signal = active;
            window.mono = mixed;
            covered += width;
            signal_sum += active;
            mono_sum += mixed;
        }
        if signal_sum > signal
            || mono_sum > mono
            || signal - signal_sum > frames - covered
            || mono - mono_sum > frames - covered
            || mono - mono_sum > signal - signal_sum
            || lines.next() != Some("classification=not-run")
            || lines.next() != Some("activation=none")
            || lines.next().is_some()
        {
            return Err(INVALID.into());
        }
        let result = Self {
            rate,
            channels,
            frames,
            signal,
            mono,
            windows,
        };
        if result.encode() != text {
            return Err(INVALID.into());
        }
        Ok(result)
    }
}

pub fn assess(bytes: &[u8], stop: &AtomicBool) -> Result<AudioAssessment, String> {
    assess_reader(&mut std::io::Cursor::new(bytes), bytes.len() as u64, stop)
}

/// Same exact activity inventory, but without retaining the encoded WAV.
/// Every selected channel is checked, even outside the sampled windows.
pub fn assess_reader(
    input: &mut (impl Read + Seek),
    size: u64,
    stop: &AtomicBool,
) -> Result<AudioAssessment, String> {
    input.seek(SeekFrom::Start(0)).map_err(|_| READ)?;
    let layout = directory_bounded(input, size, true, SECONDS, stop)?;
    let format = layout.format;
    let frames = layout.frames as u64;
    let rate = format.rate as u32;
    let mut result = AudioAssessment {
        rate,
        channels: format.channels as u16,
        frames,
        signal: 0,
        mono: 0,
        windows: geometry(rate, frames)?,
    };
    let sample = |p: &[u8]| {
        if format.sample_bytes == 2 {
            f32::from(i16::from_le_bytes([p[0], p[1]])) / 32768.
        } else {
            f32::from_le_bytes([p[0], p[1], p[2], p[3]])
        }
    };
    let mut current = 0;
    let mut index = 0u64;
    let mut scratch = [0u8; BLOCK * 8];
    while index < frames {
        check(stop)?;
        let count = (frames - index).min(BLOCK as u64) as usize * format.stride();
        input.read_exact(&mut scratch[..count]).map_err(|_| READ)?;
        for frame in scratch[..count].chunks_exact(format.stride()) {
            let left = sample(frame);
            let right = if format.channels == 2 {
                sample(&frame[format.sample_bytes..])
            } else {
                left
            };
            if !left.is_finite() || !right.is_finite() {
                return Err(SAMPLE.into());
            }
            let mixed = if format.channels == 2 {
                (0.5 * (f64::from(left) + f64::from(right))) as f32
            } else {
                left
            };
            let signal = u64::from(left != 0. || right != 0.);
            let mono = u64::from(mixed != 0.);
            result.signal += signal;
            result.mono += mono;
            while result.windows.get(current).is_some_and(|w| index >= w.end) {
                current += 1;
            }
            if let Some(w) = result.windows.get_mut(current)
                && index >= w.first
            {
                w.signal += signal;
                w.mono += mono;
            }
            index += 1;
        }
    }
    check(stop)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave(rate: u32, channels: u16, samples: impl IntoIterator<Item = f32>) -> Vec<u8> {
        let pcm: Vec<_> = samples.into_iter().flat_map(f32::to_le_bytes).collect();
        let mut b = b"RIFF".to_vec();
        b.extend(((36 + pcm.len()) as u32).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(3u16.to_le_bytes());
        b.extend(channels.to_le_bytes());
        b.extend(rate.to_le_bytes());
        b.extend((rate * u32::from(channels) * 4).to_le_bytes());
        b.extend((channels * 4).to_le_bytes());
        b.extend(32u16.to_le_bytes());
        b.extend(b"data");
        b.extend((pcm.len() as u32).to_le_bytes());
        b.extend(pcm);
        b
    }

    #[test]
    fn reader_inventory_handles_short_reads_and_refuses_invalid_final_channel() {
        struct Short(std::io::Cursor<Vec<u8>>);
        impl Read for Short {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let n = buf.len().min(19);
                self.0.read(&mut buf[..n])
            }
        }
        impl Seek for Short {
            fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
                self.0.seek(pos)
            }
        }
        let stop = AtomicBool::new(false);
        let data = wave(
            8000,
            2,
            (0..16385).flat_map(|i| {
                let v = if i % 7 == 0 { 0.25 } else { 0. };
                [v, -v]
            }),
        );
        let mut short = Short(std::io::Cursor::new(data.clone()));
        let expected = assess(&data, &stop).unwrap();
        assert_eq!(
            assess_reader(&mut short, data.len() as u64, &stop).unwrap(),
            expected
        );
        assert_eq!(expected.signal, 2341);
        assert_eq!(expected.mono, 0);
        let mut bad = data.clone();
        let end = bad.len();
        bad[end - 4..].copy_from_slice(&f32::NAN.to_le_bytes());
        let mut bad = Short(std::io::Cursor::new(bad));
        assert!(assess_reader(&mut bad, data.len() as u64, &stop).is_err());
        assert!(assess_reader(&mut short, data.len() as u64, &AtomicBool::new(true)).is_err());
    }

    #[test]
    fn stereo_antiphase_is_not_silence_and_quiet_signal_is_not_thresholded() {
        let stop = AtomicBool::new(false);
        let b = wave(8000, 2, [0.0, -0.0, 0.25, -0.25, 1e-30, 1e-30, -0.25, 0.25]);
        let result = assess(&b, &stop).unwrap();
        assert_eq!((result.frames, result.signal, result.mono), (4, 3, 1));
        assert_eq!(AudioAssessment::decode(&result.encode()).unwrap(), result);
        let anti = assess(&wave(8000, 2, [0.5, -0.5]), &stop).unwrap();
        assert_eq!((anti.signal, anti.mono), (1, 0));
        let silent = assess(&wave(8000, 1, [0.0, -0.0]), &stop).unwrap();
        assert_eq!((silent.signal, silent.mono), (0, 0));
        assert!(assess(&wave(8000, 2, [0., f32::NAN]), &stop).is_err());
        assert!(assess(&b, &AtomicBool::new(true)).is_err());
    }

    #[test]
    fn distributed_windows_include_the_end_and_unsampled_signal_is_not_declared_silence() {
        let stop = AtomicBool::new(false);
        let n = 8000 * 30;
        let mut pcm = vec![0.; n];
        let windows = geometry(8000, n as u64).unwrap();
        let gap = windows[0].end as usize;
        assert!(gap < windows[1].first as usize);
        pcm[gap] = 0.3;
        pcm[n - 1] = 0.2;
        let result = assess(&wave(8000, 1, pcm), &stop).unwrap();
        assert_eq!(result.windows.len(), 7);
        assert_eq!(result.windows[0].first, 0);
        assert_eq!(result.windows[6].end, n as u64);
        assert_eq!(result.signal, 2);
        assert_eq!(result.windows.iter().map(|w| w.signal).sum::<u64>(), 1);
        assert_eq!(result.windows[6].signal, 1);
        assert_eq!(AudioAssessment::decode(&result.encode()).unwrap(), result);
        for changed in [
            result
                .encode()
                .replace("signal.frames=2", "signal.frames=0"),
            result
                .encode()
                .replace("classification=not-run", "classification=piano"),
            result.encode().replace("windows=7", "windows=8"),
            result
                .encode()
                .replace("window=0,16000,0,0", "window=0,15999,0,0"),
            result.encode() + "extra=1\n",
        ] {
            assert!(AudioAssessment::decode(&changed).is_err());
        }
    }
}
