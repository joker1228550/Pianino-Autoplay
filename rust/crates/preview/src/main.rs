#![forbid(unsafe_code)]
//! Offline verification harness only. No installation or audio device required.

use pianino_preview::{Preview, RATE, bank::Bank};
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let f = File::open(path)?;
    let meta = f.metadata()?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err("not a supported regular file".into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    f.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err("file grew while reading".into());
    }
    Ok(bytes)
}

fn header(out: &mut impl Write, frames: u64) -> io::Result<()> {
    let size = frames
        .checked_mul(2)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|&n| n <= u32::MAX - 36)
        .ok_or(io::ErrorKind::InvalidInput)?;
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + size).to_le_bytes())?;
    out.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0")?;
    out.write_all(&RATE.to_le_bytes())?;
    out.write_all(&(2 * RATE).to_le_bytes())?;
    out.write_all(b"\x02\0\x10\0data")?;
    out.write_all(&size.to_le_bytes())
}

fn run() -> Result<()> {
    let paths = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    let (bank_path, input, output, stem) = match paths.as_slice() {
        [bank, input, out] => (bank, input, out, None),
        [mode, level, bank, input, out]
            if mode == Path::new("--part") || mode == Path::new("--guide") =>
        {
            (
                bank,
                input,
                out,
                Some((
                    mode == Path::new("--guide"),
                    level.to_str().ok_or("invalid level")?,
                )),
            )
        }
        _ => return Err(
            "usage: pianino-probe [--part|--guide level] <bank.bin> <input.mid> <new-output.wav>"
                .into(),
        ),
    };
    if output.try_exists()? {
        return Err("destination already exists".into());
    }
    let song = pianino_midi::parse(&read_bounded(input, pianino_midi::MAX_FILE_BYTES)?)?;
    let bank = Bank::decode(&read_bounded(bank_path, 28_681_288)?)?;
    let (song, original_duration) = if let Some((guide, level)) = stem {
        let len = Preview::prepare(&song, &bank)?.status().duration;
        let p = pianino_preview::practice::split(&song, level)?;
        (if guide { p.guide } else { p.backing }, len)
    } else {
        (song, 0)
    };
    let mut preview = Preview::prepare(&song, &bank)?;
    preview.pad_to(original_duration)?;
    let frames = preview.status().duration;
    let mut name = output.as_os_str().to_owned();
    name.push(".partial");
    let tmp = PathBuf::from(name);
    let mut out = BufWriter::new(File::create_new(&tmp)?);
    let result = (|| -> Result<()> {
        header(&mut out, frames)?;
        let mut block = [0i16; 512];
        let mut bytes = [0u8; 1024];
        let mut written = 0u64;
        let mut mix_time = Duration::ZERO;
        let mut peak = 0u16;
        preview.play();
        while written < frames {
            let before = Instant::now();
            let n = preview.render(&mut block);
            mix_time += before.elapsed();
            if n == 0 {
                return Err("unexpected stop".into());
            }
            for (sample, pair) in block[..n].iter().zip(bytes.chunks_exact_mut(2)) {
                peak = peak.max(sample.unsigned_abs());
                pair.copy_from_slice(&sample.to_le_bytes());
            }
            out.write_all(&bytes[..n * 2])?;
            written += n as u64;
        }
        if preview.clipped() != 0 {
            return Err(format!("{} clipped frames", preview.clipped()).into());
        }
        out.flush()?;
        out.get_ref().sync_all()?;
        drop(out);
        // Atomic, create-if-absent publication on the same filesystem.
        fs::hard_link(&tmp, output)?;
        println!(
            "notes={} frames={} sample_rate={} peak={} clipped={} mix_us={}",
            song.notes.len(),
            written,
            RATE,
            peak,
            preview.clipped(),
            mix_time.as_micros()
        );
        Ok(())
    })();
    let cleanup = fs::remove_file(&tmp);
    result?;
    cleanup?;
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[test]
fn wave_header_mono_pcm16() {
    let mut h = Vec::new();
    header(&mut h, 44100).unwrap();
    assert_eq!(h.len(), 44);
    assert_eq!(&h[..4], b"RIFF");
    assert_eq!(&h[4..8], &88236u32.to_le_bytes());
    assert_eq!(&h[24..28], &44100u32.to_le_bytes());
    assert_eq!(&h[40..], &88200u32.to_le_bytes());
    assert!(header(&mut h, u64::MAX).is_err());
}
