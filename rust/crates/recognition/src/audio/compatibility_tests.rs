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
