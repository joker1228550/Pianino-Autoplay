// Injected into the copied frontend module for independent tests only.
#[cfg(test)]
mod power_control {
    use super::*;
    use crate::dettato::tuning_math::{Math, Portable};
    use pianino_midi::project_file::sha256;

    struct Roots;
    impl Math for Roots {
        fn sin_cos(x: f64) -> (f64, f64) {
            Portable::sin_cos(x)
        }
    }

    fn digest(bytes: impl Iterator<Item=u8>) -> String {
        let buf = bytes.collect::<Vec<_>>();
        sha256(&buf).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn f32s(values: &[f32]) -> String {
        digest(values.iter().flat_map(|v| v.to_le_bytes()))
    }

    #[test]
    fn isolated_grouper_power() {
        let stop = AtomicBool::new(false);
        let cfg = Config::default();
        let mut common = Plan::new(&cfg).unwrap();
        let native = Plan::new(&cfg).unwrap();
        common.long.fft = Fft::new_with::<Roots>(cfg.n_fft).unwrap();
        assert_eq!(native.long.fft.numeric_window(false), common.long.fft.numeric_window(false));
        let mut state = 7919_u32;
        for kind in 0..5 {
            let samples: Vec<f32> = (0..160*160).map(|i| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                match kind {
                    0 => 0.25,
                    1 => ((i%32) as f32 - 16.) / 32.,
                    2 => if i%16==0 { 0.75 } else { 0. },
                    3 => ((state >> 8) as i32 - 8388608) as f32 / 16777216.,
                    _ => if i%2==0 { 0.25 } else { -0.25 },
                }
            }).collect();
            for (mode,plan) in [("native",&native),("common",&common)] {
                let fft = &plan.long.fft;
                let filters = &plan.long.bands.filters;
                let roots = digest(fft.numeric_roots().iter().flat_map(|(x,y)|
                    x.to_le_bytes().into_iter().chain(y.to_le_bytes())));
                let weights = digest(filters.iter().enumerate().flat_map(|(k,row)|
                    row.iter().flat_map(move |(bin,w)| (k as u32).to_le_bytes().into_iter()
                        .chain((*bin as u32).to_le_bytes()).chain(w.to_le_bytes()))));
                let features = plan.compute_grouper(&samples,&stop).unwrap();
                // Separate the HCQT logarithm from subsequent PCEN processing.
                // Only the long FFT uses the selected roots. Keep short spectra fixed.
                let default_raw = plan.compute_validated(&samples,&stop).unwrap();
                let original_log = f32s(default_raw.log_power());
                let alt = plan.compute_validated_with::<portable::AllPortable>(&samples,&stop).unwrap();
                assert_eq!(features.extended_power(),alt.extended_power());
                let alt_log = f32s(alt.log_power());
                let alt_both = alt.into_grouper_with::<portable::AllPortable>(&stop).unwrap();
                let alt_pcen = default_raw.into_grouper_with::<portable::AllPortable>(&stop).unwrap();
                let alt_hcqt = plan.compute_validated_with::<portable::AllPortable>(&samples,&stop)
                    .unwrap().into_grouper(&stop).unwrap();
                let mut short = Vec::new();
                for layer in &plan.short {
                    layer.frames(&samples,160,&stop,|_,bands| {
                        short.extend_from_slice(bands);
                        Ok(())
                    }).unwrap();
                }
                println!("POWER_MATH {kind} {mode} {} {} {} {} {} {}",
                    f32s(&short), original_log, alt_log, f32s(alt_hcqt.log_power()),
                    f32s(alt_pcen.log_power()), f32s(alt_both.log_power()));
                let mut scratch = fft.scratch();
                let mut raw = vec![0.; fft.bins()];
                let mut frame = vec![0.; filters.len()];
                let mut energy = Vec::new();
                let mut components = Vec::new();
                for t in 0..160 {
                    fft.centered_power(&samples,t*HOP,&mut scratch,&mut raw,&stop).unwrap();
                    energy.extend_from_slice(&raw);
                    for &(re,im) in &scratch[..fft.bins()] {
                        components.extend_from_slice(&[re as f32, im as f32]);
                    }
                    plan.long.bands.apply(&raw,&mut frame).unwrap();
                    let n=frame.len();
                    assert_eq!(&features.extended_power()[t*n..t*n+n],frame);
                }
                println!("POWER_CONTROL {kind} {mode} {} {} {} {} {} {} {} {}",
                    f32s(&samples), roots, f32s(fft.numeric_window(false)), weights,
                    f32s(&components), f32s(&energy), f32s(features.extended_power()),
                    f32s(features.log_power()));
            }
        }
    }
}
