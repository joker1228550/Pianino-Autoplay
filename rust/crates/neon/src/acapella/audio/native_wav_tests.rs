//! Independent old f32 range reader oracle for all native WAV layouts.
use super::super::test_fs::TestDir;
use super::{
    analysis::{Report, analyze_vocal, analyze_wav_tracked},
    *,
};
use std::{
    fs,
    io::{BufWriter, Write},
    path::PathBuf,
};

struct Reference {
    source: SourceWav,
    samples: Box<[f32; BLOCK]>,
    scratch: Box<[u8; BLOCK * 8]>,
}

impl Reference {
    fn open(path: &Path, stop: &AtomicBool) -> Self {
        Self {
            source: SourceWav::open(path, stop).unwrap(),
            samples: Box::new([0.; BLOCK]),
            scratch: Box::new([0; BLOCK * 8]),
        }
    }
}

impl VocalRead for Reference {
    fn frames(&self) -> u64 {
        self.source.frames() as u64
    }

    fn read_at(&mut self, start: u64, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
        dst.fill(0);
        if start > self.frames() || dst.len() > BLOCK {
            return Err("invalid reference range".into());
        }
        let count = (self.frames() - start).min(dst.len() as u64) as usize;
        if count != 0 {
            self.source.read_block_into(
                start as usize,
                &mut self.samples[..count],
                self.scratch.as_mut_slice(),
                stop,
            )?;
            for (out, &v) in dst.iter_mut().zip(&self.samples[..count]) {
                *out = (v * 32768.).round().clamp(-32768., 32767.) as i16;
            }
        }
        Ok(count)
    }
}

fn header(tag: u16, channels: u16, rate: u32, frames: usize, extensible: bool) -> Vec<u8> {
    let bytes = if tag == 1 { 2u16 } else { 4 };
    let stride = bytes * channels;
    let size = frames as u32 * u32::from(stride);
    let fmt_len = if extensible { 40u32 } else { 16 };
    let mut out = b"RIFF".to_vec();
    out.extend((size + 20 + fmt_len).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(fmt_len.to_le_bytes());
    out.extend((if extensible { 0xfffeu16 } else { tag }).to_le_bytes());
    out.extend(channels.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * u32::from(stride)).to_le_bytes());
    out.extend(stride.to_le_bytes());
    out.extend((bytes * 8).to_le_bytes());
    if extensible {
        out.extend(22u16.to_le_bytes());
        out.extend((bytes * 8).to_le_bytes());
        out.extend((if channels == 1 { 4u32 } else { 3 }).to_le_bytes());
        out.extend(tag.to_le_bytes());
        out.extend([0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]);
    }
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    out
}

fn compare_file(path: &Path, stop: &AtomicBool) -> Report {
    let mut before = Reference::open(path, stop);
    let mut after = WavVocal::open(path, stop).unwrap();
    assert_eq!(before.frames(), after.frames());
    assert!(after.native_rate());
    let reference = analyze_vocal(&mut before, stop).unwrap();
    let report = analyze_wav_tracked(&mut after, stop, None).unwrap();
    assert_eq!(report, reference);
    let mut a = [0; BLOCK];
    let mut b = [0; BLOCK];
    let frames = before.frames();
    for at in [0, 1, 137, 4095, 65535, frames - 1, frames, frames / 2, 0] {
        if at <= frames {
            assert_eq!(
                before.read_at(at, &mut a, stop).unwrap(),
                after.read_at(at, &mut b, stop).unwrap()
            );
            assert_eq!(a, b);
        }
    }
    report
}

#[test]
fn native_pcm16_all_mono_values_and_stereo_ties_match_reference() {
    let stop = AtomicBool::new(false);
    let root = TestDir::new("native-pcm-exact");
    let frames = 131_073;
    for channels in [1u16, 2] {
        for extensible in [false, true] {
            let mut bytes = header(1, channels, 44100, frames, extensible);
            for i in 0..frames {
                let left = i as i16;
                bytes.extend(left.to_le_bytes());
                if channels == 2 {
                    // Include the two extremes and both signs of half ties.
                    let right = match i % 7 {
                        0 => i16::MIN,
                        1 => i16::MAX,
                        2 => left.saturating_add(1),
                        3 => left.saturating_sub(1),
                        _ => (i as i32 * 113 + 17) as i16,
                    };
                    bytes.extend(right.to_le_bytes());
                }
            }
            let path = root.file(&format!("pcm-{channels}-{extensible}.wav"), &bytes);
            let report = compare_file(&path, &stop);
            assert_eq!(report.analysis().frames, frames as u64);
            let mut a = Reference::open(&path, &stop);
            let mut b = WavVocal::open(&path, &stop).unwrap();
            let mut expected = [0; BLOCK];
            let mut actual = [0; BLOCK];
            for at in (0..frames).step_by(BLOCK) {
                assert_eq!(
                    a.read_at(at as u64, &mut expected, &stop).unwrap(),
                    b.read_at(at as u64, &mut actual, &stop).unwrap()
                );
                assert_eq!(expected, actual);
            }
            assert_eq!(fs::read(path).unwrap(), bytes);
        }
    }
}

#[test]
fn float_wave_exact_rounding_clipping_and_invalid_tail_never_publish() {
    let stop = AtomicBool::new(false);
    let root = TestDir::new("native-float-exact");
    let values = [
        -0.,
        0.,
        0.5 / 32768.,
        -0.5 / 32768.,
        1.5 / 32768.,
        -1.5 / 32768.,
        -1.,
        1.,
        2.,
        -2.,
        f32::MAX,
        -f32::MAX,
        f32::MIN_POSITIVE,
        -f32::MIN_POSITIVE,
    ];
    let frames = 70_003;
    for channels in [1u16, 2] {
        for extensible in [false, true] {
            let mut bytes = header(3, channels, 44100, frames, extensible);
            for i in 0..frames {
                for ch in 0..channels {
                    bytes
                        .extend(values[(i * 3 + usize::from(ch) * 7) % values.len()].to_le_bytes());
                }
            }
            let path = root.file(&format!("float-{channels}-{extensible}.wav"), &bytes);
            compare_file(&path, &stop);
            assert_eq!(fs::read(path).unwrap(), bytes);
            bytes.truncate(bytes.len() - 4);
            bytes.extend(f32::NAN.to_le_bytes());
            let damaged = root.file(&format!("bad-{channels}-{extensible}.wav"), &bytes);
            let mut reader = WavVocal::open(&damaged, &stop).unwrap();
            assert!(analyze_wav_tracked(&mut reader, &stop, None).is_err());
            let mut out = [99; 4];
            assert!(reader.read_at(frames as u64 - 2, &mut out, &stop).is_err());
            assert_eq!(out, [0; 4]);
            let mut source = SourceWav::open(&damaged, &stop).unwrap();
            let mut batch = vec![99; SourceWav::PCM16_BATCH];
            let mut scratch = vec![0; batch.len() * 8];
            let at = frames - batch.len();
            assert!(
                source
                    .read_pcm16_into(at, &mut batch, &mut scratch, &stop)
                    .is_err()
            );
            assert!(batch.iter().all(|&v| v == 0));
        }
    }
}

#[test]
fn native_batches_refuse_short_scratch_out_of_range_mutation_and_cancellation() {
    let stop = AtomicBool::new(false);
    let root = TestDir::new("native-batch-guard");
    let mut bytes = header(1, 1, 44100, 32, false);
    bytes.extend([1; 64]);
    let path = root.file("guard.wav", &bytes);
    let mut reader = SourceWav::open(&path, &stop).unwrap();
    let mut output = [99; 16];
    assert!(
        reader
            .read_pcm16_into(0, &mut output, &mut [0; 31], &stop)
            .is_err()
    );
    assert_eq!(output, [0; 16]);
    output.fill(99);
    assert!(
        reader
            .read_pcm16_into(17, &mut output, &mut [0; 32], &stop)
            .is_err()
    );
    assert_eq!(output, [0; 16]);
    stop.store(true, Ordering::Release);
    output.fill(99);
    assert!(
        reader
            .read_pcm16_into(0, &mut output, &mut [0; 32], &stop)
            .is_err()
    );
    assert_eq!(output, [0; 16]);
    stop.store(false, Ordering::Release);
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(48)
        .unwrap();
    output.fill(99);
    assert!(
        reader
            .read_pcm16_into(0, &mut output, &mut [0; 32], &stop)
            .is_err()
    );
    assert_eq!(output, [0; 16]);
}

fn long_fixture(root: &TestDir, seconds: usize) -> PathBuf {
    // Create one genuine stereo RIFF file without a full in-memory image.
    // TestDir owns the file and removes it after both paths release it.
    let path = root.file(
        "long-native.wav",
        &header(1, 2, 44100, seconds * 44100, false),
    );
    let mut file = BufWriter::new(fs::OpenOptions::new().append(true).open(&path).unwrap());
    let mut block = Vec::with_capacity(4 * 44100);
    for i in 0..44100usize {
        block.extend(((i * 97) as i16).to_le_bytes());
        block.extend(((i * 337 + 1) as i16).to_le_bytes());
    }
    for _ in 0..seconds {
        file.write_all(&block).unwrap();
    }
    file.flush().unwrap();
    path
}

#[test]
#[ignore = "actual paired 30-minute native WAV preflight measurement"]
fn measured_native_wav_full_scan_1800s() {
    use std::time::Instant;
    let stop = AtomicBool::new(false);
    let root = TestDir::new("native-long");
    let path = long_fixture(&root, 1800);
    let before = || {
        let start = Instant::now();
        let report = analyze_vocal(&mut Reference::open(&path, &stop), &stop).unwrap();
        (report, start.elapsed().as_secs_f64() * 1000.)
    };
    let after = || {
        let start = Instant::now();
        let report =
            analyze_wav_tracked(&mut WavVocal::open(&path, &stop).unwrap(), &stop, None).unwrap();
        (report, start.elapsed().as_secs_f64() * 1000.)
    };
    let reference = before().0;
    assert_eq!(reference.analysis().frames, 79_380_000);
    assert_eq!(after().0, reference);
    let mut a = Vec::new();
    let mut b = Vec::new();
    for pair in 0..5 {
        let (old, new) = if pair % 2 == 0 {
            let old = before();
            let new = after();
            (old, new)
        } else {
            let new = after();
            let old = before();
            (old, new)
        };
        assert_eq!(old.0, reference);
        assert_eq!(new.0, reference);
        a.push(old.1);
        b.push(new.1);
        println!(
            "PN_NATIVE_WAV_PAIR pair={pair} old_ms={:.6} new_ms={:.6}",
            old.1, new.1
        );
    }
    a.sort_by(f64::total_cmp);
    b.sort_by(f64::total_cmp);
    println!(
        "PN_NATIVE_WAV_RESULT frames=79380000 pairs=5 old_median_ms={:.6} new_median_ms={:.6} peak={} square_sum={} bins={} bytes={}",
        a[2],
        b[2],
        reference.analysis().peak,
        reference.analysis().square_sum,
        reference.bins().len(),
        fs::metadata(&path).unwrap().len()
    );
}
