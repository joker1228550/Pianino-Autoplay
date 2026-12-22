//! Expanded Basic Pitch source-rate acceptance. Legacy paths are exact;
//! new rates reuse the native rational converter without changing model pins.
use super::*;
use std::f64::consts::TAU;

fn wav(rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
    let mut result = b"RIFF".to_vec();
    let bytes = samples.len() as u32 * 2;
    result.extend((36 + bytes).to_le_bytes());
    result.extend(b"WAVEfmt ");
    result.extend(16u32.to_le_bytes());
    result.extend(1u16.to_le_bytes());
    result.extend(channels.to_le_bytes());
    result.extend(rate.to_le_bytes());
    result.extend((rate * u32::from(channels) * 2).to_le_bytes());
    result.extend((channels * 2).to_le_bytes());
    result.extend(16u16.to_le_bytes());
    result.extend(b"data");
    result.extend(bytes.to_le_bytes());
    for x in samples {
        result.extend(x.to_le_bytes());
    }
    result
}

fn tone(rate: u32, frequency: f64, seconds: f64) -> Vec<i16> {
    (0..(f64::from(rate) * seconds) as usize)
        .map(|n| (16000. * (TAU * frequency * n as f64 / f64::from(rate)).sin()).round() as i16)
        .collect()
}

#[test]
fn compatible_old_rates_are_bit_exact_for_mono_and_stereo() {
    let stop = AtomicBool::new(false);
    for rate in [22050, 44100] {
        for channels in [1, 2] {
            let pcm = tone(rate, 721., 0.31);
            let interleaved: Vec<_> = pcm
                .iter()
                .flat_map(|&x| [x, -x / 3].into_iter().take(channels as usize))
                .collect();
            let bytes = wav(rate, channels, &interleaved);
            let a = read_wav_bytes(&bytes, &stop).unwrap();
            let b = read_compatible_wav_bytes(&bytes, &stop).unwrap();
            assert!(
                a.iter()
                    .map(|x| x.to_bits())
                    .eq(b.iter().map(|x| x.to_bits()))
            );
        }
    }
}

#[test]
fn expanded_rates_are_finite_bounded_and_match_the_absolute_sample_clock() {
    let stop = AtomicBool::new(false);
    for rate in [8000, 11025, 16000, 24000, 32000, 48000, 96000, 192000] {
        let pcm = tone(rate, 1000., 0.25);
        let bytes = wav(rate, 1, &pcm);
        assert!(read_wav_bytes(&bytes, &stop).is_err());
        let output = read_compatible_wav_bytes(&bytes, &stop).unwrap();
        let expected = (pcm.len() as f64 * 22050. / f64::from(rate)).round_ties_even() as usize;
        assert_eq!(output.len(), expected);
        let center = &output[1000..output.len() - 1000];
        let rms = (center.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / center.len() as f64)
            .sqrt();
        assert!(
            (rms - 16000. / 32768. / 2f64.sqrt()).abs() < 0.004,
            "{rate}: {rms}"
        );
        assert!(output.iter().all(|x| x.is_finite()));
    }
}

#[test]
fn downsampling_rejects_out_of_band_signal_and_cancellation_refuses_output() {
    let stop = AtomicBool::new(false);
    let bytes = wav(48000, 1, &tone(48000, 15000., 0.25));
    let output = read_compatible_wav_bytes(&bytes, &stop).unwrap();
    assert!(
        output[1000..output.len() - 1000]
            .iter()
            .all(|x| x.abs() < 0.0002)
    );
    assert_eq!(
        read_compatible_wav_bytes(&bytes, &AtomicBool::new(true)).unwrap_err(),
        CANCELLED
    );
    assert!(read_compatible_wav_bytes(&bytes[..bytes.len() - 1], &stop).is_err());
}

fn float_wav(rate: u32, channels: u16, samples: &[f32]) -> Vec<u8> {
    let mut result = wav(rate, channels, &[]);
    result[20..22].copy_from_slice(&3u16.to_le_bytes());
    result[28..32].copy_from_slice(&(rate * u32::from(channels) * 4).to_le_bytes());
    result[32..34].copy_from_slice(&(channels * 4).to_le_bytes());
    result[34..36].copy_from_slice(&32u16.to_le_bytes());
    result[40..44].copy_from_slice(&((samples.len() * 4) as u32).to_le_bytes());
    result[4..8].copy_from_slice(&((36 + samples.len() * 4) as u32).to_le_bytes());
    result.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    result
}

#[test]
fn fast_admission_matches_the_real_converter_for_normal_and_extreme_audio() {
    let stop = AtomicBool::new(false);
    for rate in [8000, 22050, 44100, 48000, 96000, 192000] {
        for channels in [1, 2] {
            let samples: Vec<_> = (0..257 * channels)
                .map(|i| (i as f32 % 27. - 13.) / 13.)
                .collect();
            let normal = float_wav(rate, channels as u16, &samples);
            let expected = read_compatible_wav_bytes(&normal, &stop).map(|p| p.len());
            assert_eq!(validate_compatible_wav_bytes(&normal, &stop), expected);
            let extreme: Vec<_> = samples.iter().map(|&s| s * f32::MAX).collect();
            let extreme = float_wav(rate, channels as u16, &extreme);
            assert_eq!(
                validate_compatible_wav_bytes(&extreme, &stop),
                read_compatible_wav_bytes(&extreme, &stop).map(|p| p.len())
            );
        }
    }
    for len in [1, 2, 31, 33, 34, 65, 66, 4095, 4096, 4097] {
        let bytes = wav(44100, 1, &vec![i16::MIN; len]);
        assert_eq!(
            validate_compatible_wav_bytes(&bytes, &stop).unwrap(),
            read_compatible_wav_bytes(&bytes, &stop).unwrap().len()
        );
    }
}

#[test]
fn admission_and_native_validation_reject_nonfinite_tail_and_preserve_stereo_extremes() {
    let stop = AtomicBool::new(false);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut pcm = vec![0.0; 2 * 4097];
        *pcm.last_mut().unwrap() = bad;
        let bytes = float_wav(48000, 2, &pcm);
        assert!(validate_compatible_wav_bytes(&bytes, &stop).is_err());
        let mut source = SourceBytes::open(&bytes, &stop).unwrap();
        assert!(source.validate(&stop).is_err());
    }
    let bytes = float_wav(48000, 2, &[f32::MAX, -f32::MAX, -0., 0.]);
    let mut source = SourceBytes::open(&bytes, &stop).unwrap();
    source.validate(&stop).unwrap();
    assert_eq!(
        validate_compatible_wav_bytes(&bytes, &stop),
        read_compatible_wav_bytes(&bytes, &stop).map(|p| p.len())
    );
    assert_eq!(
        validate_compatible_wav_bytes(&bytes, &AtomicBool::new(true)).unwrap_err(),
        CANCELLED
    );
}

#[test]
#[ignore = "explicit native component benchmark; no whole-program speed claim"]
fn measured_input_admission() {
    use std::{hint::black_box, time::Instant};
    let stop = AtomicBool::new(false);
    let duration = 30.;
    for rate in [22050, 44100, 48000, 96000] {
        let bytes = wav(rate, 1, &tone(rate, 440., duration));
        let mut old = Vec::new();
        let mut new = Vec::new();
        let expected = read_compatible_wav_bytes(&bytes, &stop).unwrap().len();
        for trial in 0..3 {
            for fast in [trial % 2 == 0, trial % 2 != 0] {
                let now = Instant::now();
                let count = if fast {
                    validate_compatible_wav_bytes(black_box(&bytes), &stop).unwrap()
                } else {
                    let pcm = read_compatible_wav_bytes(black_box(&bytes), &stop).unwrap();
                    black_box(&pcm);
                    pcm.len()
                };
                let ns = now.elapsed().as_nanos();
                assert_eq!(count, expected);
                if fast {
                    new.push(ns);
                } else {
                    old.push(ns);
                }
            }
        }
        old.sort_unstable();
        new.sort_unstable();
        println!(
            "PN_ADMISSION rate={rate} seconds={duration} frames={expected} legacy_ns={} bounded_ns={} avoided_pcm_bytes={} same_count=true",
            old[1],
            new[1],
            expected * 4
        );
    }
}
