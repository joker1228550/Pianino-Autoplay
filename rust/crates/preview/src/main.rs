#![forbid(unsafe_code)]
//! Offline verification harness only. No installation or audio device required.

use pianino_preview::{
    Preview, RATE, Tone,
    bank::Bank,
    compare,
    wav::{self, header},
};
use std::error::Error;
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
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

enum Mode<'a> {
    Full,
    Stem { guide: bool, level: &'a str },
    Matched(Tone),
}

fn run() -> Result<()> {
    let paths = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    if let [mode, choice, bank, input] = paths.as_slice()
        && (mode == Path::new("--archive-audit") || mode == Path::new("--archive-audit-headroom"))
    {
        let tone = match choice.to_str() {
            Some("classic") => Tone::Classic,
            Some("expressive") => Tone::Expressive,
            _ => return Err("expected classic or expressive".into()),
        };
        let data = read_bounded(input, pianino_midi::MAX_FILE_BYTES)?;
        let song = pianino_midi::parse(&data)?;
        let bank = Bank::decode(&read_bounded(bank, 28_681_288)?)?;
        if mode == Path::new("--archive-audit-headroom") {
            let cancel = AtomicBool::new(false);
            let report = pianino_preview::archive::audit_headroom(&song, &bank, tone, &cancel)?;
            println!("{}", report.json());
        } else {
            let report = pianino_preview::archive::audit(&song, &bank, tone)?;
            println!("{}", report.json());
        }
        return Ok(());
    }
    if let [mode, choice, bank, input, output] = paths.as_slice()
        && mode == Path::new("--archive-export-headroom")
    {
        let tone = match choice.to_str() {
            Some("classic") => Tone::Classic,
            Some("expressive") => Tone::Expressive,
            _ => return Err("expected classic or expressive".into()),
        };
        let data = read_bounded(input, pianino_midi::MAX_FILE_BYTES)?;
        let song = pianino_midi::parse(&data)?;
        let bank = Bank::decode(&read_bounded(bank, 28_681_288)?)?;
        let cancel = AtomicBool::new(false);
        let report =
            pianino_preview::archive::export_headroom(&song, &bank, tone, output, &cancel)?;
        println!("{}", report.json());
        return Ok(());
    }
    let (bank_path, input, output, mode) = match paths.as_slice() {
        [bank, input, out] => (bank, input, out, Mode::Full),
        [mode, choice, bank, input, out] if mode == Path::new("--matched") => {
            let tone = match choice.to_str() {
                Some("classic") => Tone::Classic,
                Some("expressive") => Tone::Expressive,
                _ => return Err("expected classic or expressive".into()),
            };
            (bank, input, out, Mode::Matched(tone))
        }
        [mode, level, bank, input, out]
            if mode == Path::new("--part") || mode == Path::new("--guide") =>
        {
            (
                bank,
                input,
                out,
                Mode::Stem {
                    guide: mode == Path::new("--guide"),
                    level: level.to_str().ok_or("invalid level")?,
                },
            )
        }
        _ => return Err(
            "usage: pianino-probe [--part|--guide level | --matched classic|expressive] <bank.bin> <input.mid> <new-output.wav>; or pianino-probe --archive-audit|--archive-audit-headroom classic|expressive <bank.bin> <input.mid>; or pianino-probe --archive-export-headroom classic|expressive <bank.bin> <input.mid> <new-output.wav>"
                .into(),
        ),
    };
    if output.try_exists()? {
        return Err("destination already exists".into());
    }
    let song = pianino_midi::parse(&read_bounded(input, pianino_midi::MAX_FILE_BYTES)?)?;
    let bank = Bank::decode(&read_bounded(bank_path, 28_681_288)?)?;
    if let Mode::Matched(tone) = mode {
        // No tags, mode-specific names or duration differences inside the
        // blind pair. The operator supplies separate anonymous file names.
        let cancel = AtomicBool::new(false);
        let levels = compare::analyze(&song, &bank, &cancel)?;
        let mut preview = compare::plan(&song, &bank, levels, tone)?;
        preview.pad_to(levels.longest())?;
        wav::export(output, preview, &cancel)?;
        println!(
            "notes={} frames={} sample_rate={} clipped=0",
            song.notes.len(),
            levels.longest(),
            RATE
        );
        return Ok(());
    }
    let (song, original_duration) = if let Mode::Stem { guide, level } = mode {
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
