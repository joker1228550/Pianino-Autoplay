//! Offline only. Stream the same prepared plan as playback. Never use a live
//! input, alter the bank or normalize the selected performance on export.
use crate::{Preview, RATE, State};
use pianino_midi::project_file::Sha256;
use std::{
    fs::{self, File},
    io::{self, BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

pub const CANCELLED: &str = "Операция отменена";
const PEAK_LIMIT: f64 = 0.90;
const BLOCK: usize = 1024;

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED.into());
    }
    Ok(())
}

fn length(preview: &Preview<'_>) -> Result<u64, String> {
    let status = preview.status();
    if preview.monitoring() || status.state != State::Ready || status.duration == 0 {
        return Err("Подготовьте отдельный рендер без живого ввода".into());
    }
    Ok(status.duration)
}

struct Level {
    rms: f64,
    ceiling: f64,
}

fn measure(mut preview: Preview<'_>, cancel: &AtomicBool, stereo: bool) -> Result<Level, String> {
    let frames = length(&preview)?;
    let mut block = [0; BLOCK * 2];
    let (mut energy, mut peak) = (0.0, 0.0);
    // Measure the floating point mix even if unity gain would clip PCM16.
    preview.set_gain(1.0);
    preview.play();
    while preview.status().position < frames {
        check(cancel)?;
        let count = if stereo {
            preview.render_measure_stereo(&mut block, &mut energy, &mut peak)
        } else {
            preview.render_measure(&mut block[..BLOCK], &mut energy, &mut peak)
        };
        if count == 0 {
            return Err("Расчёт громкости прерван".into());
        }
    }
    if !energy.is_finite() || !peak.is_finite() {
        return Err("Не удалось измерить громкость".into());
    }
    Ok(Level {
        rms: (energy / (frames * if stereo { 2 } else { 1 }) as f64).sqrt(),
        ceiling: PEAK_LIMIT / f64::from(peak).max(PEAK_LIMIT),
    })
}

/// Explicit offline stereo headroom from the actual pre-quantization mix.
/// Reuse the same measured 90% ceiling as matched audition, never boost.
pub fn headroom_stereo(preview: Preview<'_>, cancel: &AtomicBool) -> Result<f32, String> {
    measure(preview, cancel, true).map(|level| level.ceiling as f32)
}

/// Return linear gains for fresh [classic, expressive] previews. Match
/// ungated RMS over each complete render, tails included. Never boost either
/// side. A genuinely silent side cannot be matched, so preserve the other.
pub fn match_levels(
    classic: Preview<'_>,
    expressive: Preview<'_>,
    cancel: &AtomicBool,
) -> Result<[f32; 2], String> {
    matched(classic, expressive, cancel, false)
}

/// The same bounded measurement over both rendered channels. Use with
/// stereo audition/export so channel balance participates in the comparison.
pub fn match_levels_stereo(
    classic: Preview<'_>,
    expressive: Preview<'_>,
    cancel: &AtomicBool,
) -> Result<[f32; 2], String> {
    matched(classic, expressive, cancel, true)
}

fn matched(
    classic: Preview<'_>,
    expressive: Preview<'_>,
    cancel: &AtomicBool,
    stereo: bool,
) -> Result<[f32; 2], String> {
    let a = measure(classic, cancel, stereo)?;
    let b = measure(expressive, cancel, stereo)?;
    check(cancel)?;
    let target = (a.rms * a.ceiling).min(b.rms * b.ceiling);
    Ok([a, b].map(|level| {
        if target > 0.0 {
            (target / level.rms).min(level.ceiling) as f32
        } else {
            level.ceiling as f32
        }
    }))
}

/// Canonical mono PCM16 RIFF header shared by the desktop and offline probe.
pub fn header(out: &mut impl Write, frames: u64) -> io::Result<()> {
    header_channels(out, frames, 1)
}

pub fn header_stereo(out: &mut impl Write, frames: u64) -> io::Result<()> {
    header_channels(out, frames, 2)
}

fn header_channels(out: &mut impl Write, frames: u64, channels: u16) -> io::Result<()> {
    let size = frames
        .checked_mul(u64::from(channels) * 2)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|&n| n <= u32::MAX - 36)
        .ok_or(io::ErrorKind::InvalidInput)?;
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + size).to_le_bytes())?;
    out.write_all(b"WAVEfmt \x10\0\0\0\x01\0")?;
    out.write_all(&channels.to_le_bytes())?;
    out.write_all(&RATE.to_le_bytes())?;
    out.write_all(&(2 * u32::from(channels) * RATE).to_le_bytes())?;
    out.write_all(&(2 * channels).to_le_bytes())?;
    out.write_all(b"\x10\0data")?;
    out.write_all(&size.to_le_bytes())
}

fn explain(error: io::Error) -> String {
    match error.kind() {
        io::ErrorKind::AlreadyExists => "Файл уже существует. Выберите другое имя".into(),
        io::ErrorKind::StorageFull => "Недостаточно места для WAV".into(),
        _ => format!("Не удалось записать WAV. {error}"),
    }
}

fn render(out: &mut impl Write, preview: Preview<'_>, cancel: &AtomicBool) -> Result<(), String> {
    render_channels(out, preview, cancel, false)
}

fn render_channels(
    out: &mut impl Write,
    preview: Preview<'_>,
    cancel: &AtomicBool,
    stereo: bool,
) -> Result<(), String> {
    render_channels_checked(out, preview, cancel, stereo, None).map(|_| ())
}

#[derive(Default)]
pub(crate) struct PcmStats {
    pub(crate) peak: u16,
    pub(crate) nonzero_samples: u64,
}

fn render_channels_checked(
    out: &mut impl Write,
    mut preview: Preview<'_>,
    cancel: &AtomicBool,
    stereo: bool,
    ceiling: Option<u16>,
) -> Result<PcmStats, String> {
    let frames = length(&preview)?;
    let channels = if stereo { 2 } else { 1 };
    header_channels(out, frames, channels as u16).map_err(explain)?;
    let mut samples = [0; BLOCK * 2];
    let mut bytes = [0; BLOCK * 4];
    let mut stats = PcmStats::default();
    preview.play();
    while preview.status().position < frames {
        check(cancel)?;
        let count = if stereo {
            preview.render_stereo(&mut samples)?
        } else {
            preview.render(&mut samples[..BLOCK])
        };
        if count == 0 {
            return Err("Рендер WAV прерван".into());
        }
        if preview.clipped() != 0 {
            return Err("Перегрузка звука. Снизьте уровень рендера".into());
        }
        for (sample, pair) in samples[..count * channels]
            .iter()
            .zip(bytes.chunks_exact_mut(2))
        {
            if let Some(limit) = ceiling {
                let peak = sample.unsigned_abs();
                if peak > limit {
                    return Err("archive WAV exceeded its measured peak ceiling".into());
                }
                stats.peak = stats.peak.max(peak);
                stats.nonzero_samples += u64::from(*sample != 0);
            }
            pair.copy_from_slice(&sample.to_le_bytes());
        }
        out.write_all(&bytes[..count * channels * 2])
            .map_err(explain)?;
    }
    if ceiling.is_some()
        && (stats.nonzero_samples == 0 || preview.status().state != State::Finished)
    {
        return Err("archive WAV is silent or incomplete".into());
    }
    out.flush().map_err(explain)?;
    Ok(stats)
}

/// Publish only after every sample and the filesystem sync have succeeded.
/// The hard link is the commit point, including in a race with another writer.
/// If unsupported by the destination volume, fail without replacing anything.
fn publish(
    path: &Path,
    cancel: &AtomicBool,
    write: impl FnOnce(&mut File) -> Result<(), String>,
) -> Result<(), String> {
    publish_checked(path, cancel, false, write, |_, _| Ok(()))
}

fn publish_checked<T>(
    path: &Path,
    cancel: &AtomicBool,
    readback: bool,
    write: impl FnOnce(&mut File) -> Result<T, String>,
    verify: impl FnOnce(&mut File, &T) -> Result<(), String>,
) -> Result<T, String> {
    check(cancel)?;
    if path.try_exists().map_err(explain)? {
        return Err(explain(io::ErrorKind::AlreadyExists.into()));
    }
    let mut name = path.file_name().ok_or("Укажите имя WAV")?.to_owned();
    name.push(".partial");
    let stage = path.with_file_name(name);
    let mut options = File::options();
    options.read(readback).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&stage).map_err(explain)?;
    let result = write(&mut file).and_then(|value| {
        check(cancel)?;
        file.sync_all().map_err(explain)?;
        verify(&mut file, &value)?;
        Ok(value)
    });
    drop(file);
    let result = result.and_then(|value| {
        check(cancel)?;
        fs::hard_link(&stage, path).map_err(explain)?;
        Ok(value)
    });
    let cleanup = fs::remove_file(&stage);
    match (result, cleanup) {
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(cleanup)) => Err(format!(
            "{error}. Не удалось удалить временный файл. {cleanup}"
        )),
        (Ok(_), Err(error)) => Err(format!(
            "WAV сохранён. Не удалось удалить временный файл. {error}"
        )),
        (Ok(value), Ok(())) => Ok(value),
    }
}

/// New destination only. The caller owns the worker and its cancellation flag.
/// Use a full, freshly prepared plan to preserve the final release tail.
pub fn export(path: &Path, preview: Preview<'_>, cancel: &AtomicBool) -> Result<(), String> {
    publish(path, cancel, |file| {
        render(&mut BufWriter::new(file), preview, cancel)
    })
}

/// Explicit stereo export. Publication/cancellation and the rendered plan
/// are identical to the mono writer; channel balance is retained in the PCM.
pub fn export_stereo(path: &Path, preview: Preview<'_>, cancel: &AtomicBool) -> Result<(), String> {
    publish(path, cancel, |file| {
        render_channels(&mut BufWriter::new(file), preview, cancel, true)
    })
}

/// Digest and statistics for the complete RIFF byte stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArchivePcm {
    pub frames: u64,
    pub peak: u16,
    pub nonzero_samples: u64,
    pub sha256: [u8; 32],
}

const MAX_ARCHIVE_FRAMES: u64 = RATE as u64 * 1801;
const ARCHIVE_CEILING: u16 = 29_491;

impl ArchivePcm {
    pub fn bytes(&self) -> u64 {
        44 + self.frames * 4
    }

    pub fn lines(&self) -> String {
        use std::fmt::Write as _;
        let mut sha = String::with_capacity(64);
        for byte in self.sha256 {
            write!(&mut sha, "{byte:02x}").expect("String write");
        }
        format!(
            "wav.frames={}\nwav.bytes={}\nwav.peak={}\nwav.nonzero-samples={}\nwav.sha256={sha}\n",
            self.frames,
            self.bytes(),
            self.peak,
            self.nonzero_samples
        )
    }

    pub fn parse_lines(text: &str) -> Result<Self, &'static str> {
        const BAD: &str = "Некорректная квитанция PCM WAV";
        let mut lines = text.lines();
        let mut field = |prefix: &str| {
            lines
                .next()
                .and_then(|line| line.strip_prefix(prefix))
                .ok_or(BAD)
        };
        let frames: u64 = field("wav.frames=")?.parse().map_err(|_| BAD)?;
        let bytes: u64 = field("wav.bytes=")?.parse().map_err(|_| BAD)?;
        let peak: u16 = field("wav.peak=")?.parse().map_err(|_| BAD)?;
        let nonzero_samples: u64 = field("wav.nonzero-samples=")?.parse().map_err(|_| BAD)?;
        let hex = field("wav.sha256=")?;
        if !(1..=MAX_ARCHIVE_FRAMES).contains(&frames)
            || bytes != 44 + frames * 4
            || !(1..=ARCHIVE_CEILING).contains(&peak)
            || !(1..=frames * 2).contains(&nonzero_samples)
            || hex.len() != 64
            || !hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(BAD);
        }
        let mut sha256 = [0; 32];
        for (index, byte) in sha256.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).map_err(|_| BAD)?;
        }
        let value = Self {
            frames,
            peak,
            nonzero_samples,
            sha256,
        };
        if sha256 == [0; 32] || value.lines() != text {
            return Err(BAD);
        }
        Ok(value)
    }
}

/// Actual descriptor readback. Enforce canonical stereo PCM16/44.1 kHz,
/// exact length, non-silence and ceiling; constant memory for any duration.
pub fn inspect_archive(
    mut input: impl Read,
    frames: u64,
    cancel: &AtomicBool,
) -> Result<ArchivePcm, String> {
    check(cancel)?;
    if !(1..=MAX_ARCHIVE_FRAMES).contains(&frames) {
        return Err("Некорректная длительность WAV".into());
    }
    let mut expected = Vec::with_capacity(44);
    header_stereo(&mut expected, frames).map_err(explain)?;
    let mut header = [0; 44];
    input.read_exact(&mut header).map_err(explain)?;
    if header.as_slice() != expected {
        return Err("Некорректный заголовок WAV".into());
    }
    let mut hash = Sha256::new();
    hash.update(&header).map_err(explain)?;
    let mut remaining = frames * 4;
    let mut buffer = [0; 32 * 1024];
    let mut peak = 0;
    let mut nonzero_samples = 0;
    while remaining != 0 {
        check(cancel)?;
        let size = remaining.min(buffer.len() as u64) as usize;
        let block = &mut buffer[..size];
        input.read_exact(block).map_err(explain)?;
        hash.update(block).map_err(explain)?;
        for sample in block.chunks_exact(2) {
            let magnitude = i16::from_le_bytes([sample[0], sample[1]]).unsigned_abs();
            if magnitude > ARCHIVE_CEILING {
                return Err("PCM WAV превышает допустимый уровень".into());
            }
            peak = peak.max(magnitude);
            nonzero_samples += u64::from(magnitude != 0);
        }
        remaining -= size as u64;
    }
    let mut extra = [0];
    if input.read(&mut extra).map_err(explain)? != 0 || peak == 0 {
        return Err("WAV пуст или содержит лишние данные".into());
    }
    check(cancel)?;
    Ok(ArchivePcm {
        frames,
        peak,
        nonzero_samples,
        sha256: hash.finish(),
    })
}

struct DigestWriter<W> {
    inner: W,
    hash: Sha256,
}

impl<W: Write> Write for DigestWriter<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let count = self.inner.write(data)?;
        self.hash.update(&data[..count])?;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Hash the intended bytes while writing. Sync and independently inspect
/// staged file bytes before the existing atomic no-overwrite commit point.
pub(crate) fn export_stereo_with_ceiling(
    path: &Path,
    preview: Preview<'_>,
    cancel: &AtomicBool,
    ceiling: u16,
) -> Result<ArchivePcm, String> {
    if ceiling != ARCHIVE_CEILING {
        return Err("Некорректный предел архива WAV".into());
    }
    let frames = length(&preview)?;
    publish_checked(
        path,
        cancel,
        true,
        |file| {
            let mut out = DigestWriter {
                inner: BufWriter::new(file),
                hash: Sha256::new(),
            };
            let stats = render_channels_checked(&mut out, preview, cancel, true, Some(ceiling))?;
            Ok(ArchivePcm {
                frames,
                peak: stats.peak,
                nonzero_samples: stats.nonzero_samples,
                sha256: out.hash.finish(),
            })
        },
        |file, expected| {
            file.seek(SeekFrom::Start(0)).map_err(explain)?;
            let actual = inspect_archive(file, frames, cancel)?;
            if actual != *expected {
                return Err("Записанный PCM WAV отличается от рендера".into());
            }
            Ok(())
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        RELEASE,
        bank::{Bank, test_bank},
    };

    fn plan(bank: &Bank, voices: usize) -> Preview<'_> {
        let mut song = pianino_midi::parse(
            b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x15\x7f\x60\x80\x15\0\0\xff\x2f\0",
        )
        .unwrap();
        song.notes.resize(voices, song.notes[0].clone());
        Preview::prepare(&song, bank).unwrap()
    }

    #[test]
    fn matched_pairs_have_equal_rms_and_peak_headroom_before_quantization() {
        let bank = test_bank();
        let cancel = AtomicBool::new(false);
        for pair in [[1, 2], [16, 8]] {
            let [a, b] = pair.map(|n| plan(&bank, n));
            let gains = match_levels(a, b, &cancel).unwrap();
            let mut levels = [0.0; 2];
            for (i, voices) in pair.into_iter().enumerate() {
                assert!((0.0..=1.0).contains(&gains[i]));
                let mut preview = plan(&bank, voices);
                preview.set_gain(gains[i]);
                preview.play();
                let mut pcm = vec![0; preview.status().duration as usize];
                assert_eq!(preview.render(&mut pcm), pcm.len());
                assert_eq!(preview.clipped(), 0);
                let peak = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap();
                assert!(peak <= 29_491);
                if voices >= 8 {
                    assert!(peak >= 29_490);
                }
                let sum: f64 = pcm.iter().map(|&s| f64::from(s).powi(2)).sum();
                levels[i] = (sum / pcm.len() as f64).sqrt();
            }
            assert!(levels[0] > 0.0 && (levels[0] - levels[1]).abs() < 0.1);
        }
        cancel.store(true, Ordering::Release);
        assert_eq!(
            match_levels(plan(&bank, 1), plan(&bank, 2), &cancel).unwrap_err(),
            CANCELLED
        );
    }

    #[test]
    fn silent_comparison_keeps_the_audible_side_and_live_inputs_are_rejected() {
        let bank = test_bank();
        let cancel = AtomicBool::new(false);
        let song = pianino_midi::parse(include_bytes!("../../../fixtures/dettato.mid")).unwrap();
        let silence = Preview::prepare_range(&song, &bank, 100, None, 0..1024).unwrap();
        assert_eq!(
            match_levels(silence, plan(&bank, 1), &cancel).unwrap(),
            [1.0, 1.0]
        );
        let (_, input) = crate::live::channel(&vec![true; song.notes.len()]);
        let live = Preview::prepare_at(&song, &bank, 100, Some(input)).unwrap();
        let mut paused = plan(&bank, 1);
        paused.seek(50).unwrap();
        for invalid in [live, paused] {
            let mut out = Vec::new();
            assert!(render(&mut out, invalid, &cancel).is_err());
            assert!(out.is_empty());
        }
    }

    #[test]
    fn archive_readback_checks_exact_bytes_geometry_peak_and_receipt() {
        let cancel = AtomicBool::new(false);
        let mut bytes = Vec::new();
        header_stereo(&mut bytes, 2).unwrap();
        for value in [0_i16, -10, 29491, 42] {
            bytes.extend(value.to_le_bytes());
        }
        let receipt = inspect_archive(&bytes[..], 2, &cancel).unwrap();
        assert_eq!(
            (receipt.bytes(), receipt.peak, receipt.nonzero_samples),
            (52, 29491, 3)
        );
        assert_eq!(receipt.sha256, pianino_midi::project_file::sha256(&bytes));
        assert_eq!(ArchivePcm::parse_lines(&receipt.lines()).unwrap(), receipt);
        for bad in [
            receipt.lines().replace("wav.frames=2", "wav.frames=02"),
            receipt.lines().replace("wav.peak=29491", "wav.peak=29492"),
            receipt.lines().replace("wav.bytes=52", "wav.bytes=53"),
            receipt
                .lines()
                .replace("wav.nonzero-samples=3", "wav.nonzero-samples=5"),
            receipt.lines() + "extra\n",
        ] {
            assert!(ArchivePcm::parse_lines(&bad).is_err());
        }
        for bad in [&bytes[..51], &bytes[..44]] {
            assert!(inspect_archive(bad, 2, &cancel).is_err());
        }
        let mut bad = bytes.clone();
        bad.push(0);
        assert!(inspect_archive(&bad[..], 2, &cancel).is_err());
        let mut bad = bytes.clone();
        bad[48..50].copy_from_slice(&(-32768_i16).to_le_bytes());
        assert!(inspect_archive(&bad[..], 2, &cancel).is_err());
        let mut bad = bytes.clone();
        bad[46..48].copy_from_slice(&(-11_i16).to_le_bytes());
        assert_ne!(inspect_archive(&bad[..], 2, &cancel).unwrap(), receipt);
        cancel.store(true, Ordering::Release);
        assert_eq!(
            inspect_archive(&bytes[..], 2, &cancel).unwrap_err(),
            CANCELLED
        );
    }

    #[test]
    fn archive_readback_refuses_corruption_before_hard_link_and_cleans_owned_partial() {
        let root =
            std::env::temp_dir().join(format!("pianino-wav-readback-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("new.wav");
        let cancel = AtomicBool::new(false);
        let mut data = Vec::new();
        header_stereo(&mut data, 1).unwrap();
        data.extend([1, 0, 2, 0]);
        let expected = inspect_archive(&data[..], 1, &cancel).unwrap();
        let result = publish_checked(
            &path,
            &cancel,
            true,
            |file| {
                file.write_all(&data).map_err(explain)?;
                Ok(expected)
            },
            |file, receipt| {
                file.seek(SeekFrom::Start(44)).map_err(explain)?;
                file.write_all(&[3, 0]).map_err(explain)?;
                file.seek(SeekFrom::Start(0)).map_err(explain)?;
                let actual = inspect_archive(file, 1, &cancel)?;
                if actual != *receipt {
                    return Err("changed PCM".into());
                }
                Ok(())
            },
        );
        assert_eq!(result.unwrap_err(), "changed PCM");
        assert!(!path.exists() && !path.with_extension("wav.partial").exists());
        fs::remove_dir_all(root).unwrap();
    }

    struct Interrupt<'a> {
        file: &'a mut File,
        cancel: Option<&'a AtomicBool>,
        written: usize,
    }

    impl Write for Interrupt<'_> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            // Force a short write in the first audio block, then ENOSPC.
            if self.cancel.is_none() && self.written >= 128 {
                return Err(io::ErrorKind::StorageFull.into());
            }
            let size = if self.cancel.is_none() {
                bytes.len().min(128 - self.written)
            } else {
                bytes.len()
            };
            let count = self.file.write(&bytes[..size])?;
            self.written += count;
            if self.written > 44
                && let Some(flag) = self.cancel
            {
                flag.store(true, Ordering::Release);
            }
            Ok(count)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.file.flush()
        }
    }

    #[test]
    fn complete_tail_and_no_partial_publication_on_cancel_disk_full_clipping_or_collision() {
        let bank = test_bank();
        let cancel = AtomicBool::new(false);
        let root = std::env::temp_dir().join(format!("pianino-wav-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let first = root.join("first.wav");
        let second = root.join("second.wav");
        let stage = root.join("second.wav.partial");
        let fresh = || {
            let mut p = plan(&bank, 1);
            p.set_gain(0.5);
            p
        };
        export(&first, fresh(), &cancel).unwrap();
        let bytes = fs::read(&first).unwrap();
        let count = (22_050 + RELEASE) as usize;
        assert_eq!(bytes.len(), 44 + count * 2);
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[40..44], &(count as u32 * 2).to_le_bytes());
        let mut reference = fresh();
        reference.play();
        let mut pcm = vec![0; count];
        assert_eq!(reference.render(&mut pcm), count);
        assert_ne!(pcm[22_050 + RELEASE as usize / 2], 0);
        assert_eq!(
            &bytes[44..],
            pcm.into_iter()
                .flat_map(i16::to_le_bytes)
                .collect::<Vec<_>>()
        );

        for interrupt in [true, false] {
            cancel.store(false, Ordering::Release);
            let error = publish(&second, &cancel, |file| {
                let mut out = Interrupt {
                    file,
                    cancel: interrupt.then_some(&cancel),
                    written: 0,
                };
                let result = render(&mut out, fresh(), &cancel);
                assert!(out.written > 44 && out.written < bytes.len());
                result
            })
            .unwrap_err();
            assert_eq!(
                error,
                if interrupt {
                    CANCELLED
                } else {
                    "Недостаточно места для WAV"
                }
            );
            assert!(!second.exists() && !stage.exists());
            assert_eq!(fs::read(&first).unwrap(), bytes);
        }
        assert!(export(&second, plan(&bank, 8), &cancel).is_err());
        assert!(!second.exists() && !stage.exists());
        assert!(export(&first, plan(&bank, 1), &cancel).is_err());
        assert_eq!(fs::read(&first).unwrap(), bytes);
        fs::write(&stage, b"foreign").unwrap();
        assert!(export(&second, fresh(), &cancel).is_err());
        assert_eq!(fs::read(&stage).unwrap(), b"foreign");
        fs::remove_file(&stage).unwrap();
        let raced = publish(&second, &cancel, |file| {
            render(file, fresh(), &cancel)?;
            fs::write(&second, b"winner").map_err(explain)
        });
        assert!(raced.is_err() && !stage.exists());
        assert_eq!(fs::read(&second).unwrap(), b"winner");
        fs::remove_dir_all(root).unwrap();
    }
}
