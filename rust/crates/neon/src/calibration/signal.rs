//! Reproducible P04 software loop test. Inject a known delay into a PCM
//! stream with a nonzero baseline. Measure both buffers independently.
//! No assumption about an actual audio device, monitor or human response.
use std::fmt::Write;

fn marker() -> [i16; 127] {
    // One period of a seven-bit maximum-length sequence.
    let mut register = 1_u8;
    std::array::from_fn(|_| {
        let tap = (register ^ (register >> 1)) & 1;
        register = (register >> 1) | (tap << 6);
        if register & 1 == 0 { -10_000 } else { 10_000 }
    })
}

/// A unique strong normalized correlation, independent of gain and polarity.
/// Reject silence, truncated probes and a second strong peak, e.g. an echo.
fn locate(capture: &[i16]) -> Option<usize> {
    let reference = marker();
    let mut found = None;
    for (frame, samples) in capture.windows(reference.len()).enumerate() {
        let mut dot = 0_i64;
        let mut energy = 0_i64;
        for (&sample, &target) in samples.iter().zip(&reference) {
            dot += i64::from(sample) * i64::from(target.signum());
            energy += i64::from(sample).pow(2);
        }
        // Normalized magnitude >= 0.90. Bounds for PCM16 and 127 samples
        // fit the products in i64. No floating-point decisions at the edge.
        if energy != 0 && 100 * dot * dot >= 81 * energy * reference.len() as i64 {
            if found.is_some() {
                return None;
            }
            found = Some(frame);
        }
    }
    found
}

#[test]
fn t28_measure_inserted_48_ms_in_pcm() {
    let mut report = String::from(
        "method,rate_hz,insert_us,baseline_frames,total_frames,delta_frames,delta_us\n",
    );
    for (rate, expected) in [(48_000_u64, 2304), (44_100, 2117)] {
        let delay = ((48_000 * rate + 500_000) / 1_000_000) as usize;
        let mut pcm = vec![0; 4000];
        let marker = marker();
        pcm[317..317 + marker.len()].copy_from_slice(&marker);
        let baseline = locate(&pcm).unwrap();
        // Shift the stream, attenuate, invert phase and add low-level noise.
        pcm.rotate_right(delay);
        for (n, sample) in pcm.iter_mut().enumerate() {
            *sample = -*sample / 3 + (n * 67 % 201) as i16 - 100;
        }
        let total = locate(&pcm).unwrap();
        let measured = total.checked_sub(baseline).unwrap();
        assert_eq!(baseline, 317);
        assert_eq!(measured, expected);
        let us = (measured as u64 * 1_000_000 + rate / 2) / rate;
        assert!(us.abs_diff(48_000) <= 500_000_u64.div_ceil(rate));
        writeln!(
            report,
            "software-loop,{rate},48000,{baseline},{total},{measured},{us}"
        )
        .unwrap();
    }
    print!("{report}");
    if let Some(path) = std::env::var_os("PIANINO_CALIBRATION_REPORT") {
        std::fs::write(path, report).unwrap();
    }
}

#[test]
fn t28_no_result_for_silence_truncation_noise_or_ambiguous_echo() {
    let probe = marker();
    assert_eq!(locate(&[0; 250]), None);
    assert_eq!(locate(&[128; 250]), None);
    assert_eq!(locate(&probe[..100]), None);
    assert_eq!(locate(&probe.repeat(2)), None);
}
