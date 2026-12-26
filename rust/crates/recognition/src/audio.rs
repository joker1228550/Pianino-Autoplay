//! Local, little-endian RIFF/WAVE input for Basic Pitch. Decode in bounded
//! blocks and keep only the final 22,050 Hz mono PCM. No loudness adjustment.
use crate::operation::OperationError;
use crate::{CANCELLED, SAMPLE_RATE};
use std::{
    f64::consts::PI,
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    ops::Range,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

const LIMIT: u64 = 512 * 1024 * 1024;
const SECONDS: usize = 1800;
const BLOCK: usize = 4096;
const RADIUS: usize = 33;
const INVALID: &str = "Нарушена структура файла RIFF/WAVE";
const FORMAT: &str = "Нужен WAV PCM16 или float32, моно или стерео, 22 050 или 44 100 Гц";
const SAMPLE: &str = "WAV содержит недопустимое значение звука";
const READ: &str = "Не удалось прочитать WAV";
const LENGTH: &str = "Для Basic Pitch выберите запись длительностью до 30 минут";

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Format {
    rate: usize,
    channels: usize,
    sample_bytes: usize,
}

impl Format {
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        Self::parse_kind(bytes, false)
    }

    fn parse_kind(bytes: &[u8], native: bool) -> Result<Self, String> {
        if !matches!(bytes.len(), 16 | 18 | 40) {
            return Err(FORMAT.into());
        }
        let word = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let channels = usize::from(word(2));
        let rate = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        let bytes_per_second = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        let rate_ok = if native {
            (8000..=192_000).contains(&rate)
        } else {
            matches!(rate, 22_050 | 44_100)
        };
        if !(1..=2).contains(&channels) || !rate_ok {
            return Err(if native {
                "Нужен WAV PCM16 или float32, моно или стерео, 8–192 кГц".into()
            } else {
                FORMAT.into()
            });
        }
        let tag = match (word(0), bytes.len()) {
            (0xfffe, 40) => {
                // WAVEFORMATEXTENSIBLE: valid bits, speaker mask, subtype GUID.
                let mask = u32::from_le_bytes(bytes[20..24].try_into().unwrap());
                if word(16) != 22
                    || word(18) != word(14)
                    || !(mask == 0
                        || (channels == 1 && mask.count_ones() == 1)
                        || (channels == 2 && mask == 3))
                    || bytes[26..] != [0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]
                {
                    return Err(FORMAT.into());
                }
                word(24)
            }
            (tag, 16) => tag,
            (tag, 18) if word(16) == 0 => tag,
            _ => return Err(FORMAT.into()),
        };
        let sample_bytes = match (tag, word(14)) {
            (1, 16) => 2,
            (3, 32) => 4,
            _ => return Err(FORMAT.into()),
        };
        let stride = channels * sample_bytes;
        if usize::from(word(12)) != stride || bytes_per_second != stride * rate {
            return Err(INVALID.into());
        }
        Ok(Self {
            rate,
            channels,
            sample_bytes,
        })
    }

    fn stride(self) -> usize {
        self.channels * self.sample_bytes
    }

    fn frames(self, length: usize, seconds: usize) -> Result<usize, String> {
        if length == 0 || length % self.stride() != 0 {
            return Err(INVALID.into());
        }
        let frames = length / self.stride();
        if frames > seconds * self.rate {
            return Err(if seconds == SECONDS {
                LENGTH.into()
            } else {
                "Исходная запись длиннее трёх часов".into()
            });
        }
        Ok(frames)
    }

    /// The original native-rate float fold followed by PCM16 rounding.
    /// Integer WAV never needs a float round trip: both original PCM16
    /// channels and their half-sum are exactly representable in f32.
    fn pcm16(self, bytes: &[u8], dst: &mut [i16], stop: &AtomicBool) -> Result<(), OperationError> {
        if bytes.len() != dst.len() * self.stride() {
            return Err(INVALID.into());
        }
        for (index, output) in dst.chunks_mut(BLOCK).enumerate() {
            OperationError::check_stop(stop)?;
            let first = index * BLOCK * self.stride();
            let input = &bytes[first..first + output.len() * self.stride()];
            match (self.sample_bytes, self.channels) {
                (2, 1) => {
                    for (out, word) in output.iter_mut().zip(input.chunks_exact(2)) {
                        *out = i16::from_le_bytes(word.try_into().unwrap());
                    }
                }
                (2, 2) => {
                    for (out, frame) in output.iter_mut().zip(input.chunks_exact(4)) {
                        let sum = i32::from(i16::from_le_bytes([frame[0], frame[1]]))
                            + i32::from(i16::from_le_bytes([frame[2], frame[3]]));
                        // The old f32::round is ties away from zero.
                        *out = ((sum + sum.signum()) / 2) as i16;
                    }
                }
                (4, channels @ (1 | 2)) => {
                    for (out, frame) in output.iter_mut().zip(input.chunks_exact(self.stride())) {
                        let left = f32::from_le_bytes(frame[..4].try_into().unwrap());
                        let folded = if channels == 1 {
                            left
                        } else {
                            let right = f32::from_le_bytes(frame[4..8].try_into().unwrap());
                            (0.5 * (f64::from(left) + f64::from(right))) as f32
                        };
                        if !folded.is_finite() {
                            return Err(SAMPLE.into());
                        }
                        *out = (folded * 32768.).round().clamp(-32768., 32767.) as i16;
                    }
                }
                _ => return Err(FORMAT.into()),
            }
        }
        OperationError::check_stop(stop)
    }

    fn block(self, input: &mut impl Read, buf: &mut [u8], dst: &mut [f32]) -> Result<(), String> {
        let bytes = &mut buf[..dst.len() * self.stride()];
        input.read_exact(bytes).map_err(|_| READ)?;
        let sample = |p: &[u8]| {
            if self.sample_bytes == 2 {
                f32::from(i16::from_le_bytes([p[0], p[1]])) / 32768.
            } else {
                f32::from_le_bytes([p[0], p[1], p[2], p[3]])
            }
        };
        for (frame, out) in bytes.chunks_exact(self.stride()).zip(dst) {
            let left = sample(frame);
            *out = if self.channels == 1 {
                left
            } else {
                let right = sample(&frame[self.sample_bytes..]);
                (0.5 * (f64::from(left) + f64::from(right))) as f32
            };
            if !out.is_finite() {
                return Err(SAMPLE.into());
            }
        }
        Ok(())
    }
}

fn take<const N: usize>(reader: &mut impl Read) -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    reader.read_exact(&mut bytes).map_err(|_| READ)?;
    Ok(bytes)
}

// Validate the entire directory, including chunks *after* data, before
// reserving sample memory. Never read an arbitrary chunk into a Vec.
fn directory(
    input: &mut (impl Read + Seek),
    size: u64,
    cancel: &AtomicBool,
) -> Result<(Format, usize), String> {
    directory_kind(input, size, false, cancel)
}

fn directory_kind(
    input: &mut (impl Read + Seek),
    size: u64,
    native: bool,
    cancel: &AtomicBool,
) -> Result<(Format, usize), String> {
    let directory = directory_bounded(input, size, native, SECONDS, cancel)?;
    Ok((directory.format, directory.frames))
}

struct Directory {
    format: Format,
    frames: usize,
    format_bytes: Range<usize>,
    data_bytes: Range<usize>,
}

fn directory_bounded(
    input: &mut (impl Read + Seek),
    size: u64,
    native: bool,
    seconds: usize,
    cancel: &AtomicBool,
) -> Result<Directory, String> {
    directory_bounded_typed(input, size, native, seconds, cancel).map_err(Into::into)
}

fn directory_bounded_typed(
    input: &mut (impl Read + Seek),
    size: u64,
    native: bool,
    seconds: usize,
    cancel: &AtomicBool,
) -> Result<Directory, OperationError> {
    OperationError::check_stop(cancel)?;
    if size > LIMIT {
        return Err("Размер WAV превышает 512 МиБ".into());
    }
    let header = take::<12>(input)?;
    if &header[..4] != b"RIFF"
        || &header[8..] != b"WAVE"
        || u64::from(u32::from_le_bytes(header[4..8].try_into().unwrap())) + 8 != size
    {
        return Err(INVALID.into());
    }
    let mut offset = 12;
    let mut format = None;
    let mut format_bytes = None;
    let mut data = None;
    let mut fact = None;
    // Bound metadata work even on a file containing only empty chunks.
    for _ in 0..65_536 {
        if offset == size {
            break;
        }
        OperationError::check_stop(cancel)?;
        if size - offset < 8 {
            return Err(INVALID.into());
        }
        let id = take::<4>(input)?;
        let length = u32::from_le_bytes(take(input)?);
        offset += 8;
        let end = offset + u64::from(length);
        if end + u64::from(length & 1) > size || !id.iter().all(|c| (32..=126).contains(c)) {
            return Err(INVALID.into());
        }
        match &id {
            b"fmt " => {
                if format.is_some() || length > 40 {
                    return Err(INVALID.into());
                }
                let mut bytes = [0; 40];
                let buf = &mut bytes[..length as usize];
                input.read_exact(buf).map_err(|_| READ)?;
                format = Some(if native {
                    Format::parse_kind(buf, true)?
                } else {
                    Format::parse(buf)?
                });
                format_bytes = Some(offset as usize..end as usize);
            }
            b"data" => {
                if data.is_some() || format.is_none() {
                    return Err(INVALID.into());
                }
                data = Some((offset, length as usize));
            }
            b"fact" => {
                if fact.is_some() || length < 4 {
                    return Err(INVALID.into());
                }
                fact = Some(u32::from_le_bytes(take(input)?) as usize);
            }
            b"LIST" if length < 4 || &take::<4>(input)? == b"wavl" => return Err(INVALID.into()),
            b"RIFF" | b"RF64" => return Err(INVALID.into()),
            _ => {}
        }
        // Unknown RIFF metadata is length delimited, with a pad on odd sizes.
        offset = end + u64::from(length & 1);
        input.seek(SeekFrom::Start(offset)).map_err(|_| READ)?;
    }
    if offset != size {
        return Err(INVALID.into());
    }
    let format = format.ok_or(INVALID)?;
    let (start, length) = data.ok_or(INVALID)?;
    let frames = format.frames(length, seconds)?;
    if fact.is_some_and(|n| n != frames) {
        return Err(INVALID.into());
    }
    input.seek(SeekFrom::Start(start)).map_err(|_| READ)?;
    Ok(Directory {
        format,
        frames,
        format_bytes: format_bytes.ok_or(INVALID)?,
        data_bytes: start as usize..start as usize + length,
    })
}

/// Structural source layout for a bounded excerpt. This shares every RIFF and
/// format rule with the decoders, including chunks after the selected audio.
/// Only the source duration differs: up to three hours; selected audio must
/// still pass the ordinary 30-minute decoder. This does not decode PCM.
pub struct SelectionLayout {
    pub rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub frame_bytes: usize,
    pub format: Range<usize>,
    pub data: Range<usize>,
}

pub fn selection_layout(bytes: &[u8], cancel: &AtomicBool) -> Result<SelectionLayout, String> {
    selection_layout_reader(&mut std::io::Cursor::new(bytes), bytes.len() as u64, cancel)
}

/// Shared structural admission for in-memory and stable file-backed ranges.
/// The selected PCM is independently checked; the original need not fit RAM.
pub fn selection_layout_reader(
    input: &mut (impl Read + Seek),
    size: u64,
    cancel: &AtomicBool,
) -> Result<SelectionLayout, String> {
    check(cancel)?;
    input.seek(SeekFrom::Start(0)).map_err(|_| READ)?;
    let directory = directory_bounded(input, size, true, 10_800, cancel)?;
    Ok(SelectionLayout {
        rate: directory.format.rate as u32,
        channels: directory.format.channels as u16,
        frames: directory.frames as u64,
        frame_bytes: directory.format.stride(),
        format: directory.format_bytes,
        data: directory.data_bytes,
    })
}

/// Validate the complete original-rate PCM source without retaining its
/// encoded image, allocating decoded PCM, folding stereo or resampling.
/// Structural admission covers chunks after data and a three-hour source;
/// the selected analysis range retains its separate 30-minute limit.
/// The caller must supply a stable file and independently verify its hash.
pub fn validate_native_source(
    input: &mut (impl Read + Seek),
    size: u64,
    stop: &AtomicBool,
) -> Result<SelectionLayout, String> {
    check(stop)?;
    input.seek(SeekFrom::Start(0)).map_err(|_| READ)?;
    let d = directory_bounded(input, size, true, 10_800, stop)?;
    // Every PCM16 bit pattern is finite. Float32 needs all channels checked,
    // including unselected audio and the last frame, not just the mono fold.
    if d.format.sample_bytes == 4 {
        let mut scratch = [0u8; 64 * 1024];
        let mut left = d.data_bytes.len();
        while left != 0 {
            check(stop)?;
            let count = left.min(scratch.len());
            input.read_exact(&mut scratch[..count]).map_err(|_| READ)?;
            for word in scratch[..count].chunks_exact(4) {
                if !f32::from_le_bytes(word.try_into().unwrap()).is_finite() {
                    return Err(SAMPLE.into());
                }
            }
            left -= count;
        }
    }
    check(stop)?;
    Ok(SelectionLayout {
        rate: d.format.rate as u32,
        channels: d.format.channels as u16,
        frames: d.frames as u64,
        frame_bytes: d.format.stride(),
        format: d.format_bytes,
        data: d.data_bytes,
    })
}

// The legacy 2:1 converter has a Kaiser-windowed sinc response. For
// even source positions its measured support is -32..=33. Compute the
// kernel from the window parameters, independently of any source file.
fn kernel() -> [f32; 2 * RADIUS] {
    fn i0(x: f64) -> f64 {
        let mut term = 1.;
        let mut sum = 1.;
        for k in 1..=32 {
            term *= x * x / (4. * f64::from(k * k));
            sum += term;
            if term < f64::EPSILON * sum {
                break;
            }
        }
        sum
    }
    let omega = PI * 0.97 / 2.;
    let mut taps = [0.; 2 * RADIUS];
    for (i, tap) in taps.iter_mut().enumerate() {
        let n = (i + 1).abs_diff(RADIUS) as f64;
        let window = i0(9. * (1. - (n / RADIUS as f64).powi(2)).sqrt());
        let phase = omega * n;
        *tap = if n == 0. {
            window
        } else {
            window * phase.sin() / phase
        };
    }
    let dc = taps.iter().sum::<f64>();
    taps.map(|x| (x / dc) as f32)
}

// Split the dot product into eight ordered, single-rounding sums. The
// reduction tree matters for model thresholds on quiet attacks.
fn filtered(samples: &[f32], taps: &[f32; 2 * RADIUS]) -> f32 {
    let mut lanes = [0f32; 8];
    for (i, &tap) in taps.iter().enumerate() {
        lanes[i % 8] = samples[i].mul_add(tap, lanes[i % 8]);
    }
    for step in [4, 2, 1] {
        for i in 0..step {
            lanes[i] += lanes[i + step];
        }
    }
    lanes[0]
}

// Reflect about the first sample on the left and the final sample boundary
// on the right. Repeat the same extension even on sub-kernel inputs.
fn mirror(index: usize, frames: usize) -> usize {
    let period = 2 * frames - 1;
    let i = index % period;
    if i < frames { i } else { period - i }
}

fn decimate(
    input: &mut impl Read,
    format: Format,
    frames: usize,
    cancel: &AtomicBool,
) -> Result<Vec<f32>, String> {
    check(cancel)?;
    let step = format.rate / SAMPLE_RATE;
    let mut output = Vec::new();
    output
        .try_reserve_exact(frames.div_ceil(step))
        .map_err(|_| "Недостаточно памяти для WAV")?;
    let mut buf = vec![0; BLOCK * format.stride()];
    if step == 1 {
        for start in (0..frames).step_by(BLOCK) {
            check(cancel)?;
            output.resize((start + BLOCK).min(frames), 0.);
            format.block(input, &mut buf, &mut output[start..])?;
        }
    } else {
        let taps = kernel();
        // Carry the filter history and lookahead between reads. The
        // centre of output k is input 2*k, with no extra group delay.
        let halo = 2 * RADIUS;
        let mut win = vec![0f32; halo + BLOCK];
        let head = frames.min(RADIUS);
        format.block(input, &mut buf, &mut win[RADIUS..RADIUS + head])?;
        for distance in 1..RADIUS {
            win[RADIUS - distance] = win[RADIUS + mirror(distance, frames)];
        }
        for i in head..RADIUS {
            win[RADIUS + i] = win[RADIUS + mirror(i, frames)];
        }
        let mut unread = frames - head;
        for start in (0..frames).step_by(BLOCK) {
            check(cancel)?;
            let count = BLOCK.min(frames - start);
            let read = count.min(unread);
            format.block(input, &mut buf, &mut win[halo..halo + read])?;
            unread -= read;
            for i in read..count {
                let reflected = mirror(start + RADIUS + i, frames);
                win[halo + i] = win[reflected + RADIUS - start];
            }
            for local in (0..count).step_by(2) {
                let value = filtered(&win[local + 1..=local + halo], &taps);
                if !value.is_finite() {
                    return Err(SAMPLE.into());
                }
                output.push(value);
            }
            win.copy_within(count..count + halo, 0);
        }
    }
    check(cancel)?;
    Ok(output)
}

/// Preserve mono 22.05 kHz samples, average stereo channels and decimate
/// 44.1 kHz at even frame positions. No automatic trimming or normalization.
/// Decode the exact confirmed input image, without reopening a user path.
pub fn read_wav_bytes(bytes: &[u8], cancel: &AtomicBool) -> Result<Vec<f32>, String> {
    let mut input = std::io::Cursor::new(bytes);
    let (format, frames) = directory(&mut input, bytes.len() as u64, cancel)?;
    decimate(&mut input, format, frames, cancel)
}

pub fn read_wav(path: &Path, cancel: &AtomicBool) -> Result<Vec<f32>, String> {
    check(cancel)?;
    if !fs::metadata(path).map_err(|_| READ)?.is_file() {
        return Err("Выберите обычный файл WAV".into());
    }
    let mut input = File::open(path).map_err(|_| READ)?;
    let info = input.metadata().map_err(|_| READ)?;
    if !info.is_file() {
        return Err(READ.into());
    }
    let (format, frames) = directory(&mut input, info.len(), cancel)?;
    let result = decimate(&mut input, format, frames, cancel)?;
    if input.metadata().map_err(|_| READ)?.len() != info.len() {
        return Err("Размер WAV изменился во время чтения".into());
    }
    Ok(result)
}

/// Expanded source-rate adapter for Basic Pitch. Existing 22.05/44.1 kHz
/// inputs use the original decoder, bit for bit. Previously unsupported
/// rates use the same bounded rational-clock sinc kernel as native playback.
/// This is a new source compatibility route, not a new model or an
/// assertion of legacy byte parity for previously unsupported rates.
fn compatible_decode(
    input: &mut (impl Read + Seek),
    size: u64,
    stop: &AtomicBool,
) -> Result<Vec<f32>, String> {
    let directory = directory_bounded(input, size, true, SECONDS, stop)?;
    let format = directory.format;
    let frames = directory.frames;
    if matches!(format.rate, 22_050 | 44_100) {
        return decimate(input, format, frames, stop);
    }

    use crate::dettato::resample::RangeRate;
    let rate = RangeRate::new(format.rate as u32, SAMPLE_RATE as u32, frames, stop)?;
    let count = rate.frames();
    if count > SAMPLE_RATE * SECONDS {
        return Err(LENGTH.into());
    }
    let mut output = Vec::new();
    output
        .try_reserve_exact(count)
        .map_err(|_| "Недостаточно памяти для WAV")?;
    output.resize(count, 0.);
    let start = directory.data_bytes.start as u64;
    for (i, block) in output.chunks_mut(RangeRate::BLOCK).enumerate() {
        check(stop)?;
        let first = i * RangeRate::BLOCK;
        let window = rate.source_window(first, block.len())?;
        let samples = source_range(input, format, frames, start, window, stop)?;
        rate.render(first, &samples, block, stop)?;
    }
    check(stop)?;
    Ok(output)
}

pub fn read_compatible_wav_bytes(bytes: &[u8], stop: &AtomicBool) -> Result<Vec<f32>, String> {
    compatible_decode(&mut std::io::Cursor::new(bytes), bytes.len() as u64, stop)
}

/// The same decoder and sample clock for a caller-owned, verified WAV image.
/// The caller must ensure that successive reads belong to that image.
pub fn read_compatible_wav_reader(
    input: &mut (impl Read + Seek),
    size: u64,
    stop: &AtomicBool,
) -> Result<Vec<f32>, String> {
    input.seek(SeekFrom::Start(0)).map_err(|_| READ)?;
    compatible_decode(input, size, stop)
}

/// Read-only queue admission: prove the same finite output and frame count
/// without retaining the model-rate PCM or evaluating each filter tap when
/// the source amplitude is safely bounded. Actual inference still uses
/// read_compatible_wav_bytes, with exactly the previous arithmetic.
pub fn validate_compatible_wav_bytes(bytes: &[u8], stop: &AtomicBool) -> Result<usize, String> {
    let source = SourceBytes::open(bytes, stop)?;
    let peak = source.peak_bound(stop)?;
    let frames = source.frames();
    let rate = source.rate();
    if let Some(count) = compatible_frame_bound(rate, frames, peak, stop)? {
        return Ok(count);
    }
    Ok(read_compatible_wav_bytes(bytes, stop)?.len())
}

/// Identical admission proof for a stable bounded reader. The source
/// is already a complete canonical WAV (or a virtual canonical range).
/// Only exceptional amplitudes require the existing full converter.
pub fn validate_compatible_wav_reader(
    input: &mut (impl Read + Seek),
    size: u64,
    stop: &AtomicBool,
) -> Result<usize, String> {
    input.seek(SeekFrom::Start(0)).map_err(|_| READ)?;
    let directory = directory_bounded(input, size, true, SECONDS, stop)?;
    let peak = reader_peak(input, &directory, stop)?;
    if let Some(count) =
        compatible_frame_bound(directory.format.rate as u32, directory.frames, peak, stop)?
    {
        return Ok(count);
    }
    input.seek(SeekFrom::Start(0)).map_err(|_| READ)?;
    Ok(compatible_decode(input, size, stop)?.len())
}

/// Native Dettato admission keeps the selected source rate and frame count.
pub fn validate_selected_wav_reader(
    input: &mut (impl Read + Seek),
    size: u64,
    stop: &AtomicBool,
) -> Result<usize, String> {
    input.seek(SeekFrom::Start(0)).map_err(|_| READ)?;
    let directory = directory_bounded(input, size, true, SECONDS, stop)?;
    reader_peak(input, &directory, stop)?;
    Ok(directory.frames)
}

fn reader_peak(
    input: &mut impl Read,
    directory: &Directory,
    stop: &AtomicBool,
) -> Result<f32, String> {
    check(stop)?;
    if directory.format.sample_bytes == 2 {
        return Ok(1.);
    }
    let mut peak = 0f32;
    let mut remaining = directory.data_bytes.len();
    let mut scratch = [0u8; 64 * 1024];
    while remaining != 0 {
        check(stop)?;
        let count = remaining.min(scratch.len());
        input.read_exact(&mut scratch[..count]).map_err(|_| READ)?;
        for word in scratch[..count].chunks_exact(4) {
            let value = f32::from_le_bytes(word.try_into().unwrap());
            if !value.is_finite() {
                return Err(SAMPLE.into());
            }
            peak = peak.max(value.abs());
        }
        remaining -= count;
    }
    check(stop)?;
    Ok(peak)
}

fn compatible_frame_bound(
    rate: u32,
    frames: usize,
    peak: f32,
    stop: &AtomicBool,
) -> Result<Option<usize>, String> {
    if rate == SAMPLE_RATE as u32 {
        return Ok(Some(frames));
    }
    // This deliberately loose bound leaves over 10^12 of f32 headroom:
    // peak <= 1e16, abs(tap) <= 1e6, at most 4096 taps. The 66-tap
    // legacy FMA reduction and the native f64 sum both remain finite.
    // Outside that bound use the exact existing converter, not clipping.
    const PEAK_LIMIT: f32 = 1e16;
    const TAP_LIMIT: f32 = 1e6;
    if rate == 44_100 {
        if peak <= PEAK_LIMIT
            && kernel()
                .iter()
                .all(|v| v.is_finite() && v.abs() <= TAP_LIMIT)
        {
            check(stop)?;
            return Ok(Some(frames.div_ceil(2)));
        }
    } else {
        let plan =
            crate::dettato::resample::RangeRate::new(rate, SAMPLE_RATE as u32, frames, stop)?;
        if peak <= PEAK_LIMIT && plan.taps_bounded(TAP_LIMIT) {
            check(stop)?;
            return Ok(Some(plan.frames()));
        }
    }
    Ok(None)
}

pub fn read_compatible_wav(path: &Path, stop: &AtomicBool) -> Result<Vec<f32>, String> {
    check(stop)?;
    let mut input = File::open(path).map_err(|_| READ)?;
    let before = input.metadata().map_err(|_| READ)?;
    if !before.is_file() {
        return Err("Выберите обычный файл WAV".into());
    }
    let result = compatible_decode(&mut input, before.len(), stop)?;
    let after = input.metadata().map_err(|_| READ)?;
    if before.len() != after.len()
        || before.modified().map_err(|_| READ)? != after.modified().map_err(|_| READ)?
    {
        return Err("WAV изменился во время чтения".into());
    }
    Ok(result)
}

#[path = "audio/assessment.rs"]
mod assessment;
pub use assessment::{ActivityWindow, AudioAssessment, assess, assess_reader};

#[cfg(test)]
#[path = "audio/compatibility_tests.rs"]
mod compatibility_tests;

/** Original-rate, seekable WAV reader for the segmented Dettato path.
 * The Basic Pitch decoder and its exact legacy resampler are unchanged.
 * File length and modification time are checked across reads; this is
 * not a cryptographic snapshot or a durable checkpoint identity.
 */
pub struct SourceWav {
    input: File,
    format: Format,
    frames: usize,
    start: u64,
    size: u64,
    modified: std::time::SystemTime,
}

impl SourceWav {
    /// At most 512 KiB of encoded native PCM per guarded batch.
    /// Playback may still request the original smaller 4096-frame block.
    pub const PCM16_BATCH: usize = 65_536;

    pub fn open(path: &Path, stop: &AtomicBool) -> Result<Self, String> {
        Self::open_typed(path, stop).map_err(Into::into)
    }

    /// The source checkpoint reports cancellation without classifying an
    /// existing I/O or format error by a later token or its message.
    pub fn open_typed(path: &Path, stop: &AtomicBool) -> Result<Self, OperationError> {
        OperationError::check_stop(stop)?;
        if !fs::metadata(path).map_err(|_| READ)?.is_file() {
            return Err("Выберите обычный файл WAV".into());
        }
        let mut input = File::open(path).map_err(|_| READ)?;
        let info = input.metadata().map_err(|_| READ)?;
        if !info.is_file() {
            return Err(READ.into());
        }
        let size = info.len();
        let modified = info.modified().map_err(|_| READ)?;
        let Directory { format, frames, .. } =
            directory_bounded_typed(&mut input, size, true, SECONDS, stop)?;
        let start = input.stream_position().map_err(|_| READ)?;
        let result = Self {
            input,
            format,
            frames,
            start,
            size,
            modified,
        };
        result.unchanged()?;
        OperationError::check_stop(stop)?;
        Ok(result)
    }

    pub fn rate(&self) -> u32 {
        self.format.rate as u32
    }

    pub fn frames(&self) -> usize {
        self.frames
    }

    fn unchanged(&self) -> Result<(), String> {
        let info = self.input.metadata().map_err(|_| READ)?;
        if info.len() != self.size || info.modified().map_err(|_| READ)? != self.modified {
            return Err("WAV изменился во время чтения".into());
        }
        Ok(())
    }

    /// Read one bounded native-rate block using caller-owned storage.
    /// Same validated Format::block as read_range; leave the segmented
    /// recognition and legacy Basic Pitch paths unchanged. No allocation.
    pub fn read_block_into(
        &mut self,
        start: usize,
        dst: &mut [f32],
        scratch: &mut [u8],
        stop: &AtomicBool,
    ) -> Result<(), String> {
        self.read_block_into_typed(start, dst, scratch, stop)
            .map_err(Into::into)
    }

    pub fn read_block_into_typed(
        &mut self,
        start: usize,
        dst: &mut [f32],
        scratch: &mut [u8],
        stop: &AtomicBool,
    ) -> Result<(), OperationError> {
        dst.fill(0.);
        let result = (|| {
            OperationError::check_stop(stop)?;
            if dst.is_empty()
                || dst.len() > BLOCK
                || start
                    .checked_add(dst.len())
                    .is_none_or(|end| end > self.frames)
                || scratch.len() < dst.len() * self.format.stride()
            {
                return Err(INVALID.into());
            }
            self.unchanged()?;
            let offset = self.start + (start * self.format.stride()) as u64;
            self.input.seek(SeekFrom::Start(offset)).map_err(|_| READ)?;
            self.format.block(&mut self.input, scratch, dst)?;
            self.unchanged()?;
            OperationError::check_stop(stop)
        })();
        if result.is_err() {
            dst.fill(0.);
        }
        result
    }

    /// Native-rate mono PCM16, including the exact existing stereo fold
    /// and float clipping. No resampling, normalization or allocation.
    /// The entire destination is cleared on any read, range, identity,
    /// finite-value or cancellation failure.
    pub fn read_pcm16_into(
        &mut self,
        start: usize,
        dst: &mut [i16],
        scratch: &mut [u8],
        stop: &AtomicBool,
    ) -> Result<(), String> {
        self.read_pcm16_into_typed(start, dst, scratch, stop)
            .map_err(Into::into)
    }

    pub fn read_pcm16_into_typed(
        &mut self,
        start: usize,
        dst: &mut [i16],
        scratch: &mut [u8],
        stop: &AtomicBool,
    ) -> Result<(), OperationError> {
        dst.fill(0);
        let result = (|| {
            OperationError::check_stop(stop)?;
            if dst.is_empty()
                || dst.len() > Self::PCM16_BATCH
                || start
                    .checked_add(dst.len())
                    .is_none_or(|end| end > self.frames)
                || scratch.len() < dst.len() * self.format.stride()
            {
                return Err(INVALID.into());
            }
            self.unchanged()?;
            let offset = self.start + (start * self.format.stride()) as u64;
            self.input.seek(SeekFrom::Start(offset)).map_err(|_| READ)?;
            let bytes = &mut scratch[..dst.len() * self.format.stride()];
            // Bound cancellation latency during a batched file read, even
            // though the file metadata is checked once around the batch.
            for block in bytes.chunks_mut(BLOCK * self.format.stride()) {
                OperationError::check_stop(stop)?;
                self.input.read_exact(block).map_err(|_| READ)?;
            }
            self.format.pcm16(bytes, dst, stop)?;
            self.unchanged()?;
            OperationError::check_stop(stop)
        })();
        if result.is_err() {
            dst.fill(0);
        }
        result
    }

    /// Read real source frames only, with no extra padding, automatic
    /// gain or downsampling. The caller supplies overlapping ranges.
    pub fn read_range(
        &mut self,
        range: Range<usize>,
        stop: &AtomicBool,
    ) -> Result<Vec<f32>, String> {
        check(stop)?;
        self.unchanged()?;
        let pcm = source_range(
            &mut self.input,
            self.format,
            self.frames,
            self.start,
            range,
            stop,
        )?;
        self.unchanged()?;
        check(stop)?;
        Ok(pcm)
    }
}

#[cfg(test)]
#[path = "audio/cancellation_tests.rs"]
mod cancellation_tests;

/// Native-rate ranges from a caller-owned, already verified queue image.
/// No resampling or complete decoded recording allocation.
pub struct SourceReader<R> {
    input: R,
    format: Format,
    frames: usize,
    start: u64,
}

/// Preserve the existing in-memory API and exact byte validation.
pub type SourceBytes<'a> = SourceReader<std::io::Cursor<&'a [u8]>>;

impl<R: Read + Seek> SourceReader<R> {
    pub fn open_reader(mut input: R, size: u64, stop: &AtomicBool) -> Result<Self, String> {
        input.seek(SeekFrom::Start(0)).map_err(|_| READ)?;
        let (format, frames) = directory_kind(&mut input, size, true, stop)?;
        let start = input.stream_position().map_err(|_| READ)?;
        Ok(Self {
            input,
            format,
            frames,
            start,
        })
    }

    pub fn rate(&self) -> u32 {
        self.format.rate as u32
    }

    pub fn frames(&self) -> usize {
        self.frames
    }

    pub fn read_range(
        &mut self,
        range: Range<usize>,
        stop: &AtomicBool,
    ) -> Result<Vec<f32>, String> {
        source_range(
            &mut self.input,
            self.format,
            self.frames,
            self.start,
            range,
            stop,
        )
    }
}

impl<'a> SourceReader<std::io::Cursor<&'a [u8]>> {
    pub fn open(bytes: &'a [u8], stop: &AtomicBool) -> Result<Self, String> {
        Self::open_reader(std::io::Cursor::new(bytes), bytes.len() as u64, stop)
    }

    /// A PCM16 bit pattern is always finite. Float32 must be inspected
    /// before the stereo fold, including the final sample and signed zero.
    /// A bound on each channel is also a bound on the existing f64 average.
    fn peak_bound(&self, stop: &AtomicBool) -> Result<f32, String> {
        check(stop)?;
        if self.format.sample_bytes == 2 {
            return Ok(1.0);
        }
        let first = self.start as usize;
        let end = first + self.frames * self.format.stride();
        let bytes = self.input.get_ref().get(first..end).ok_or(INVALID)?;
        let mut peak = 0f32;
        for block in bytes.chunks(BLOCK * self.format.stride()) {
            check(stop)?;
            for word in block.chunks_exact(4) {
                let value = f32::from_le_bytes(word.try_into().unwrap());
                if !value.is_finite() {
                    return Err(SAMPLE.into());
                }
                peak = peak.max(value.abs());
            }
        }
        check(stop)?;
        Ok(peak)
    }

    pub fn validate(&mut self, stop: &AtomicBool) -> Result<(), String> {
        self.peak_bound(stop).map(|_| ())
    }
}

fn source_range(
    input: &mut (impl Read + Seek),
    format: Format,
    frames: usize,
    start: u64,
    range: Range<usize>,
    stop: &AtomicBool,
) -> Result<Vec<f32>, String> {
    check(stop)?;
    if range.start >= range.end || range.end > frames || range.len() > 25 * format.rate {
        return Err(INVALID.into());
    }
    let offset = start + (range.start * format.stride()) as u64;
    input.seek(SeekFrom::Start(offset)).map_err(|_| READ)?;
    let mut pcm = Vec::new();
    pcm.try_reserve_exact(range.len())
        .map_err(|_| "Недостаточно памяти для WAV")?;
    pcm.resize(range.len(), 0.);
    let mut buffer = vec![0; BLOCK * format.stride()];
    for dst in pcm.chunks_mut(BLOCK) {
        check(stop)?;
        format.block(input, &mut buffer, dst)?;
    }
    check(stop)?;
    Ok(pcm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    pub(super) fn chunk(id: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
        let mut dst = id.to_vec();
        dst.extend((bytes.len() as u32).to_le_bytes());
        dst.extend(bytes);
        if bytes.len() % 2 != 0 {
            dst.push(0);
        }
        dst
    }
    pub(super) fn riff(body: &[Vec<u8>]) -> Vec<u8> {
        let mut bytes = b"RIFF\0\0\0\0WAVE".to_vec();
        for block in body {
            bytes.extend(block);
        }
        let size = bytes.len() as u32 - 8;
        bytes[4..8].copy_from_slice(&size.to_le_bytes());
        bytes
    }
    pub(super) fn fmt(tag: u16, ch: u16, rate: u32) -> Vec<u8> {
        let bits = if tag == 1 { 16u16 } else { 32 };
        let stride = bits / 8 * ch;
        let mut data = tag.to_le_bytes().to_vec();
        data.extend(ch.to_le_bytes());
        data.extend(rate.to_le_bytes());
        data.extend((rate * u32::from(stride)).to_le_bytes());
        data.extend(stride.to_le_bytes());
        data.extend(bits.to_le_bytes());
        data
    }
    fn decode(bytes: &[u8]) -> Result<Vec<f32>, String> {
        let cancel = AtomicBool::new(false);
        let mut r = Cursor::new(bytes);
        let (kind, frames) = directory(&mut r, bytes.len() as u64, &cancel)?;
        decimate(&mut r, kind, frames, &cancel)
    }
    fn floats(pcm: &[f32]) -> Vec<f32> {
        let data = pcm.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<_>>();
        decode(&riff(&[
            chunk(b"fmt ", &fmt(3, 1, 44100)),
            chunk(b"data", &data),
        ]))
        .unwrap()
    }

    #[test]
    fn local_pcm16_preserves_signed_values_and_skips_padded_metadata() {
        let data = [i16::MIN, -16384, -1, 0, 1, i16::MAX];
        let samples = data
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect::<Vec<_>>();
        let bytes = riff(&[
            chunk(b"JUNK", b"abc"),
            chunk(b"fmt ", &fmt(1, 1, 22050)),
            chunk(b"data", &samples),
            chunk(b"LIST", b"INFO"),
        ]);
        let path = std::env::temp_dir().join(format!(
            "pianino-wave-{}-{}.wav",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        {
            use std::io::Write;
            File::create_new(&path).unwrap().write_all(&bytes).unwrap();
        }
        let result = read_wav(&path, &AtomicBool::new(false));
        fs::remove_file(&path).unwrap();
        assert_eq!(result.unwrap(), data.map(|x| f32::from(x) / 32768.));
        assert_eq!(
            read_wav(&path, &AtomicBool::new(true)).unwrap_err(),
            CANCELLED
        );
        assert!(read_wav(&std::env::temp_dir(), &AtomicBool::new(false)).is_err());
    }

    #[test]
    fn stereo_mix_and_extensible_float_use_the_real_frame_count() {
        let data = [1f32, -1., 0.5, 0., -0.75, -0.25]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>();
        let mut ext = fmt(0xfffe, 2, 22050);
        ext.extend([
            22, 0, 32, 0, 3, 0, 0, 0, 3, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113,
        ]);
        let mut basic = fmt(3, 2, 22050);
        basic.extend([0, 0]);
        for header in [&ext, &basic] {
            let bytes = riff(&[
                chunk(b"fmt ", header),
                chunk(b"fact", &3u32.to_le_bytes()),
                chunk(b"data", &data),
            ]);
            assert_eq!(decode(&bytes).unwrap(), [0., 0.25, -0.5]);
        }
        for offset in [16, 18, 20, 24, 39] {
            let mut invalid = ext.clone();
            invalid[offset] ^= 1;
            assert!(Format::parse(&invalid).is_err());
        }
        let stereo = [16384i16, -8192]
            .repeat(BLOCK + 1)
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect::<Vec<_>>();
        let out = decode(&riff(&[
            chunk(b"fmt ", &fmt(1, 2, 44100)),
            chunk(b"data", &stereo),
        ]))
        .unwrap();
        assert!(out.iter().all(|v| (v - 0.125).abs() < 1e-7));
    }

    #[test]
    fn source_reader_keeps_native_rate_and_reads_exact_overlapping_ranges() {
        let data = [1f32, -1., 0.5, 0., -0.75, -0.25, 1., 0.5]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>();
        let bytes = riff(&[
            chunk(b"fmt ", &fmt(3, 2, 48000)),
            chunk(b"data", &data),
            chunk(b"JUNK", b"tail"),
        ]);
        let stop = AtomicBool::new(false);
        assert!(read_wav_bytes(&bytes, &stop).is_err());
        let path = std::env::temp_dir().join(format!(
            "pianino-native-wave-{}-{}.wav",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::write(&path, &bytes).unwrap();
        let mut memory = SourceBytes::open(&bytes, &stop).unwrap();
        assert_eq!((memory.rate(), memory.frames()), (48000, 4));
        memory.validate(&stop).unwrap();
        assert_eq!(memory.read_range(1..4, &stop).unwrap(), [0.25, -0.5, 0.75]);
        let mut source = SourceWav::open(&path, &stop).unwrap();
        assert_eq!((source.rate(), source.frames()), (48000, 4));
        assert_eq!(source.read_range(0..3, &stop).unwrap(), [0., 0.25, -0.5]);
        assert_eq!(source.read_range(1..4, &stop).unwrap(), [0.25, -0.5, 0.75]);
        let mut block = [99.; 3];
        let mut scratch = [0; 24];
        source
            .read_block_into(1, &mut block, &mut scratch, &stop)
            .unwrap();
        assert_eq!(block, [0.25, -0.5, 0.75]);
        source
            .read_block_into(0, &mut block, &mut scratch, &stop)
            .unwrap();
        assert_eq!(block, [0., 0.25, -0.5]);
        assert!(
            source
                .read_block_into(2, &mut block, &mut scratch, &stop)
                .is_err()
        );
        assert_eq!(block, [0.; 3]);
        assert!(
            source
                .read_block_into(0, &mut block, &mut scratch[..1], &stop)
                .is_err()
        );
        assert_eq!(block, [0.; 3]);
        assert!(source.read_range(0..5, &stop).is_err());
        stop.store(true, Ordering::Release);
        assert_eq!(source.read_range(0..1, &stop).unwrap_err(), CANCELLED);
        block.fill(99.);
        assert_eq!(
            source
                .read_block_into(0, &mut block, &mut scratch, &stop)
                .unwrap_err(),
            CANCELLED
        );
        assert_eq!(block, [0.; 3]);
        drop(source);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn reject_junk_inconsistent_format_duplicate_or_truncated_chunks() {
        let format = chunk(b"fmt ", &fmt(1, 1, 22050));
        let data = chunk(b"data", &[0, 0]);
        let bytes = riff(&[format.clone(), data.clone()]);
        for n in 0..bytes.len() {
            assert!(decode(&bytes[..n]).is_err());
        }
        for at in [0, 4, 8, 12, 16, 20, 22, 24, 28, 32, 34, 36, 40] {
            let mut tmp = bytes.clone();
            tmp[at] ^= 0x80;
            assert!(decode(&tmp).is_err(), "byte offset {at}");
        }
        for extra in [
            chunk(b"data", &[0, 0]),
            format.clone(),
            chunk(b"fact", &[7, 0, 0, 0]),
            chunk(b"LIST", b"wavl"),
            vec![0],
            chunk(b"junk", b"abc")[..11].to_vec(),
            b"JUNK\xff\xff\xff\xff".to_vec(),
        ] {
            assert!(decode(&riff(&[format.clone(), data.clone(), extra])).is_err());
        }
        for bad in [fmt(1, 3, 22050), fmt(1, 1, 48000), fmt(6, 1, 22050)] {
            assert!(decode(&riff(&[chunk(b"fmt ", &bad), data.clone()])).is_err());
        }
        assert!(decode(&riff(&[data, format.clone()])).is_err());
        assert!(decode(&riff(&[format.clone(), chunk(b"data", &[])])).is_err());
        assert!(decode(&riff(&[format, chunk(b"data", &[0])])).is_err());
        for invalid in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            let bytes = riff(&[
                chunk(b"fmt ", &fmt(3, 1, 22050)),
                chunk(b"data", &invalid.to_le_bytes()),
            ]);
            assert_eq!(decode(&bytes).unwrap_err(), SAMPLE);
        }
    }

    #[test]
    fn native_source_admission_covers_long_original_and_every_float_channel() {
        let stop = AtomicBool::new(false);
        let mut samples = vec![0u8; 65536 + 16];
        samples[4..8].copy_from_slice(&f32::MAX.to_le_bytes());
        let bytes = riff(&[chunk(b"fmt ", &fmt(3, 2, 48000)), chunk(b"data", &samples)]);
        let expected = selection_layout(&bytes, &stop).unwrap();
        let mut input = std::io::Cursor::new(&bytes);
        let actual = validate_native_source(&mut input, bytes.len() as u64, &stop).unwrap();
        assert_eq!(
            (actual.rate, actual.frames, actual.frame_bytes, actual.data),
            (
                expected.rate,
                expected.frames,
                expected.frame_bytes,
                expected.data
            )
        );
        let last = samples.len() - 4;
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            samples[last..].copy_from_slice(&bad.to_le_bytes());
            let bytes = riff(&[chunk(b"fmt ", &fmt(3, 2, 48000)), chunk(b"data", &samples)]);
            assert!(
                validate_native_source(
                    &mut std::io::Cursor::new(&bytes),
                    bytes.len() as u64,
                    &stop
                )
                .is_err()
            );
        }
        let bytes = riff(&[chunk(b"fmt ", &fmt(1, 1, 8000)), chunk(b"data", &[0, 0])]);
        assert!(
            validate_native_source(
                &mut std::io::Cursor::new(&bytes),
                bytes.len() as u64 - 1,
                &stop
            )
            .is_err()
        );
        assert_eq!(
            validate_native_source(
                &mut std::io::Cursor::new(&bytes),
                bytes.len() as u64,
                &AtomicBool::new(true)
            )
            .err()
            .unwrap(),
            CANCELLED
        );
    }

    #[test]
    fn preflight_limits_and_cancellation_do_not_require_a_large_buffer() {
        let cancel = AtomicBool::new(false);
        assert!(directory(&mut Cursor::new(&[]), LIMIT + 1, &cancel).is_err());
        for rate in [22050, 44100] {
            let format = Format::parse(&fmt(1, 2, rate)).unwrap();
            let count = SECONDS * format.rate;
            assert_eq!(format.frames(4 * count, SECONDS).unwrap(), count);
            assert_eq!(format.frames(4 * (count + 1), SECONDS).unwrap_err(), LENGTH);
            struct Abort<'a>(&'a AtomicBool);
            impl Read for Abort<'_> {
                fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                    assert!(!self.0.swap(true, Ordering::Release));
                    buf.fill(0);
                    Ok(buf.len())
                }
            }
            cancel.store(false, Ordering::Release);
            assert_eq!(
                decimate(&mut Abort(&cancel), format, 2 * BLOCK, &cancel).unwrap_err(),
                CANCELLED
            );
        }
    }

    #[test]
    fn impulse_has_no_shift_or_discontinuity_across_read_boundaries() {
        let taps = kernel();
        for len in [
            1,
            2,
            3,
            RADIUS - 1,
            RADIUS + 1,
            BLOCK - 1,
            BLOCK,
            BLOCK + 1,
            BLOCK + RADIUS - 1,
            2 * BLOCK + 17,
        ] {
            let y = floats(&vec![0.625; len]);
            assert_eq!(y.len(), len.div_ceil(2));
            assert!(y.iter().all(|x| (x - 0.625).abs() < 1e-7));
        }
        for index in [BLOCK - 2, BLOCK - 1, BLOCK, BLOCK + 1, 2 * BLOCK - 2] {
            let mut input = vec![0.; 2 * BLOCK + 2 * RADIUS + 1];
            input[index] = 1.;
            let out = floats(&input);
            for (i, &y) in out.iter().enumerate() {
                let at = (index + RADIUS - 1).wrapping_sub(2 * i);
                let expected = taps.get(at).copied().unwrap_or(0.);
                assert_eq!(y, expected, "frame {i}, impulse {index}");
            }
        }
    }

    #[test]
    fn reference_ramps_keep_even_and_odd_edges_across_the_last_block() {
        // Independent ramp probes, ffmpeg 7.1.6 x86-64, mono f32le,
        // 44100 -> 22050 Hz. Shorter clips still retain ceil(n/2) samples
        // in Rust even when the reference process never flushed a frame.
        for (n, last) in [
            (64, 0.621_209_26),
            (65, 0.639_226_44),
            (4096, 0.941_209_2),
            (4097, 0.959_226_5),
            (4101, 0.197_501_75),
        ] {
            let input = (0..n).map(|i| (i % 100) as f32 / 100.).collect::<Vec<_>>();
            let out = floats(&input);
            assert_eq!(out.len(), input.len().div_ceil(2));
            assert!((out[0] - 0.003_348_546_6).abs() < 0.000_000_1);
            assert!((out.last().unwrap() - last).abs() < 0.000_000_1);
        }
    }

    #[test]
    fn reference_passband_transition_and_alias_rejection() {
        // Gains measured independently with impulses at odd and even offsets
        // through the 44.1 -> 22.05 kHz reference path. Its transition band
        // starts below the new Nyquist frequency and extends above it.
        for (hz, gain) in [
            (440, 1.000009),
            (4186, 1.000009),
            (8000, 1.000025),
            (9000, 0.998857),
            (9800, 0.922502),
            (10000, 0.862264),
            (11100, 0.264310),
            (12000, 0.015205),
            (13000, 0.),
            (17000, 0.),
            (20000, 0.),
        ] {
            let wave = |i: usize| (0.7 * (2. * PI * hz as f64 * i as f64 / 44100.).sin()) as f32;
            let out = floats(&(0..(4 * BLOCK + 1)).map(wave).collect::<Vec<_>>());
            let peak = (RADIUS..out.len() - RADIUS)
                .map(|i| (out[i] - gain * wave(2 * i)).abs())
                .fold(0f32, f32::max);
            let tolerance = if hz >= 13000 { 0.000_03 } else { 0.000_002 };
            assert!(peak < tolerance, "{hz} Hz error {peak}");
        }
    }
}
