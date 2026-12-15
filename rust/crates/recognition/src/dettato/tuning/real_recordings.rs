//! Opt-in measurement of *verified original* MusicNet excerpts and explicitly
//! derived pitch-shift controls. No neural inference or production tuning mode.
use super::*;
use crate::audio::SourceWav;
use pianino_midi::project_file::sha256;
use std::{env, fs, path::Path};

const SECONDS: usize = 8;
const RATE: u32 = 44_100;

fn digest(bytes: &[u8]) -> String {
    sha256(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[test]
#[ignore = "requires a separately verified pinned original MusicNet WAV"]
fn measured_original_recording_tuning() {
    let path = env::var_os("PIANINO_TUNING_REAL_WAV").expect("Missing opt-in source WAV path");
    let expected = env::var("PIANINO_TUNING_REAL_SHA256").expect("Missing pinned WAV hash");
    assert!(
        expected.len() == 64
            && expected
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    let bytes = fs::read(&path).expect("Cannot read pinned source");
    assert_eq!(digest(&bytes), expected, "Original source hash changed");
    let stop = AtomicBool::new(false);
    let mut source = SourceWav::open(Path::new(&path), &stop).unwrap();
    assert_eq!(source.rate(), RATE, "Changed original source clock");
    let frames = source.frames();
    assert!(
        (27 * RATE as usize..=29 * RATE as usize).contains(&frames),
        "Unexpected original recording length"
    );
    let native = native_plan(&stop).unwrap();
    let portable = Plan::<Portable>::new(&stop).unwrap();
    let length = SECONDS * RATE as usize;
    let starts = [0, 10 * RATE as usize, frames - length];
    assert!(starts[0] + length < starts[1] && starts[1] + length <= starts[2]);
    let mut windows = Vec::new();
    for start in starts {
        let original = source.read_range(start..start + length, &stop).unwrap();
        assert_eq!(original.len(), length);
        let mono = resample::convert(&original, f64::from(RATE), 16_000., &stop).unwrap();
        let mut cases = Vec::new();
        for (kind, target) in [
            ("original", 16_000u32),
            ("derived-15750", 15_750),
            ("derived-16250", 16_250),
        ] {
            let pcm = if target == 16_000 {
                mono.clone()
            } else {
                resample::convert(&mono, 16_000., f64::from(target), &stop).unwrap()
            };
            let a = native.estimate_validated(&pcm, &stop).unwrap();
            let b = portable.estimate_validated(&pcm, &stop).unwrap();
            assert_eq!(
                bits(a),
                bits(native.estimate_validated(&pcm, &stop).unwrap()),
                "Native estimator state leaked"
            );
            assert_eq!(
                bits(b),
                bits(portable.estimate_validated(&pcm, &stop).unwrap()),
                "Portable estimator state leaked"
            );
            let native_pcm = retuned(&pcm, a, &stop);
            let portable_pcm = retuned(&pcm, b, &stop);
            // Check the result is repeatable after interleaving native and portable calls.
            assert_eq!(
                hash(&portable_pcm, &stop),
                hash(&retuned(&pcm, b, &stop), &stop)
            );
            cases.push(format!(
                r#"{{"kind":"{kind}","derived":{},"target_rate":{target},"frames":{},"pcm":"{}","native":{},"portable":{},"repeatable":true}}"#,
                target != 16_000,
                pcm.len(),
                hash(&pcm, &stop),
                receipt(a, &native_pcm, &stop),
                receipt(b, &portable_pcm, &stop),
            ));
        }
        windows.push(format!(
            r#"{{"start_frame":{start},"end_frame":{},"source_pcm":"{}","mono_pcm":"{}","mono_frames":{},"cases":[{}]}}"#,
            start + length,
            hash(&original, &stop),
            hash(&mono, &stop),
            mono.len(),
            cases.join(","),
        ));
    }
    assert_eq!(
        digest(&fs::read(&path).unwrap()),
        expected,
        "Source changed during tuning study"
    );
    println!(
        r#"M1_TUNING_REAL_RECORDING {{"schema":"pianino-dettato-tuning-real-v1","source_sha256":"{expected}","rate":{RATE},"frames":{frames},"window_seconds":{SECONDS},"windows":[{}],"source_original":true,"derived_controls_distinct":true,"inference":false,"midi_identity_verified":false,"production_dispatch_changed":false,"promoted":false,"release_accepted":false}}"#,
        windows.join(",")
    );
}
