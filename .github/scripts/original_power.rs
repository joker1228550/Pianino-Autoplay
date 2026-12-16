    fn capture(tag: &str, values: &[f32]) {
        assert!(!values.is_empty() && values.iter().all(|x| x.is_finite()));
        println!("READBACK {tag} {} {}", 4*values.len(), f32s(values));
    }

    fn spectrum(s: &Spectrum, pcm: &[f32], stop: &AtomicBool, tag: &str) -> Vec<f32> {
        let fft = &s.fft;
        let roots = digest(fft.numeric_roots().iter().flat_map(|(x,y)|
            x.to_le_bytes().into_iter().chain(y.to_le_bytes())));
        let filters = &s.bands.filters;
        let weights = digest(filters.iter().enumerate().flat_map(|(k,row)|
            row.iter().flat_map(move |(bin,w)| (k as u32).to_le_bytes().into_iter()
                .chain((*bin as u32).to_le_bytes()).chain(w.to_le_bytes()))));
        println!("TABLE {tag} {roots} {weights}");
        capture(&format!("{tag}_window"),fft.numeric_window(false));
        let mut scratch = fft.scratch();
        let mut raw = vec![0.; fft.bins()];
        let mut frame = vec![0.; filters.len()];
        let mut energy = Vec::new();
        let mut components = Vec::new();
        let mut bands = Vec::new();
        for t in 0..pcm.len()/HOP {
            fft.centered_power(pcm,t*HOP,&mut scratch,&mut raw,stop).unwrap();
            energy.extend_from_slice(&raw);
            for &(re,im) in &scratch[..fft.bins()] {
                components.extend_from_slice(&[re as f32, im as f32]);
            }
            s.bands.apply(&raw,&mut frame).unwrap();
            bands.extend_from_slice(&frame);
        }
        capture(&format!("{tag}_complex"), &components);
        capture(&format!("{tag}_energy"), &energy);
        capture(&format!("{tag}_bands"), &bands);
        bands
    }

    #[test]
    fn original_grouper_window_2628() {
        use crate::{audio::SourceWav, dettato::{chunks_at_rate, grouper::Audio, resample}};
        let stop = &AtomicBool::new(false);
        let file = std::path::PathBuf::from(std::env::var_os("ORIGINAL_WAV").unwrap());
        let mut wav = SourceWav::open(&file,stop).unwrap();
        let first = chunks_at_rate(wav.frames(),wav.rate() as usize).unwrap().remove(0);
        let raw = wav.read_range(first.context,stop).unwrap();
        let tuned = resample::pitched(&raw,wav.rate(),stop).unwrap();
        let audio = Audio::new(&tuned.pcm,stop).unwrap();
        // The scheduled first job starts at zero with 0.5 s left padding.
        let samples = audio.slice(-0.5,408_000,stop).unwrap();
        capture("pcm", &samples);
        let cfg = Config::default();
        assert_eq!(cfg.n_fft,2048);
        assert_eq!(cfg.extra_nffts,[512]);
        let mut stock = Vec::<f32>::new();
        for (mode,long,short) in [("stock",false,false),("long",true,false),
                                   ("short",false,true),("both",true,true)] {
            let mut plan=Plan::new(&cfg).unwrap();
            if long { plan.long.fft=Fft::new_with::<Roots>(2048).unwrap(); }
            if short { plan.short[0].fft=Fft::new_with::<Roots>(512).unwrap(); }
            let bands = spectrum(&plan.long,&samples,stop,&format!("{mode}_2048"));
            let small = spectrum(&plan.short[0],&samples,stop,&format!("{mode}_512"));
            // For finite nonnegative f32 powers the bit pattern is monotonic.
            // Store indexed signed distances only, never the power or PCM.
            if mode == "stock" {
                stock.clone_from(&bands);
            }
            if mode == "long" {
                assert_eq!(stock.len(),bands.len());
                let mut deltas = Vec::new();
                let mut negative_zeros = 0usize;
                for (index,(&before,&common)) in stock.iter().zip(&bands).enumerate() {
                    assert!(before.is_finite() && before >= 0.);
                    assert!(common.is_finite() && common >= 0.);
                    if before.is_sign_negative() || common.is_sign_negative() {
                        // Empty filter sums may produce -0. Require identical
                        // encodings rather than folding a change into zero.
                        assert_eq!(before.to_bits(), (-0.0f32).to_bits());
                        assert_eq!(common.to_bits(), before.to_bits());
                        assert!(plan.long.bands.filters[index % 425].is_empty());
                        negative_zeros += 1;
                        continue;
                    }
                    let steps = i64::from(before.to_bits())-i64::from(common.to_bits());
                    if steps != 0 {
                        deltas.push((index,steps));
                    }
                }
                let empty = plan.long.bands.filters.iter().filter(|v| v.is_empty()).count();
                assert_eq!(negative_zeros,empty*samples.len()/HOP);
                println!("EMPTY_FILTERS {empty} {negative_zeros}");
                assert!(deltas.len()<=4096);
                println!("BAND_STEPS {} {:?}",stock.len(),deltas);
            }
            let a = plan.compute_validated(&samples,stop).unwrap();
            let b = plan.compute_validated_with::<portable::AllPortable>(&samples,stop).unwrap();
            assert_eq!(&bands[..],a.extended_power());
            assert_eq!(&bands[..],b.extended_power());
            let tail = a.log_power().len()-small.len();
            assert!(small.iter().zip(&a.log_power()[tail..])
                .all(|(&v,&log)| NativeMath::ln(v+EPS)==log));
            capture(&format!("{mode}_native_log"),a.log_power());
            capture(&format!("{mode}_portable_log"),b.log_power());
            let native=plan.compute_grouper(&samples,stop).unwrap();
            capture(&format!("{mode}_native"),native.log_power());
            let pre = a.into_grouper_with::<portable::AllPortable>(stop).unwrap();
            capture(&format!("{mode}_pcen_only"),pre.log_power());
            let post = b.into_grouper(stop).unwrap();
            capture(&format!("{mode}_log_only"),post.log_power());
            let full = plan.compute_validated_with::<portable::AllPortable>(&samples,stop)
                .unwrap().into_grouper_with::<portable::AllPortable>(stop).unwrap();
            capture(&format!("{mode}_portable"),full.log_power());
        }
    }
}
