use super::*;

fn note(on: f32, off: f32, pitch: f32, slot: f32, p1: f32, p2: f32) -> [f32; 12] {
    [on, off, pitch, slot, p1, p2, 0., 0., 0., 0., 0., 0.]
}

#[test]
fn overlapping_harmonics_and_profiles_match_torch_cpu() {
    let stop = AtomicBool::new(false);
    let (frames, bins, channels) = (20, 80, 2);
    let power: Vec<_> = (0..frames)
        .flat_map(|t| (0..bins).map(move |b| ((t * 3 + b * 5) % 31 + 1) as f32 / 16.))
        .collect();
    let log: Vec<_> = (0..channels)
        .flat_map(|c| {
            (0..frames).flat_map(move |t| {
                (0..288).map(move |b| (((c * 7 + t * 3 + b * 5) % 29) as f32 - 14.) / 8.)
            })
        })
        .collect();
    let features = Spectra {
        frames,
        channels,
        bins,
        lo: -3,
        power: &power,
        log: &log,
    };
    let notes = [
        note(-0.48, -0.38, 21., 0., 0.8, 0.3),
        note(-0.46, -0.33, 33., 1., 0.2, 0.7),
        note(-0.4, -0.29, 45., 0., 0.4, 0.1),
    ];
    let dm = [
        [
            -0.05596157,
            -0.02411620,
            -0.12527628,
            -0.04418327,
            -0.10296192,
            -0.26390564,
            -0.02411620,
            -0.01541507,
            1.,
            1.,
            1.,
        ],
        [
            -0.11162007,
            -0.07977469,
            -0.17227665,
            -0.00363677,
            -0.10296192,
            -0.07823603,
            -0.05596159,
            -0.05596159,
            1.,
            1.,
            0.,
        ],
        [
            -0.06255777,
            -0.28591692,
            0.,
            0.,
            -0.06286087,
            -0.06286087,
            -0.06286087,
            -0.06286087,
            1.,
            0.,
            0.,
        ],
    ];
    let pf = [
        [
            -0.0375, 0.1125, 1.04295552, 1.02542973, -0.1375, 0.0125, 1.02542973, 1.02542973,
        ],
        [
            0.24038461,
            0.,
            1.00180507,
            1.18792164,
            0.02884615,
            -0.21153846,
            1.16972578,
            1.07911348,
        ],
        [
            0.1125, -0.1, 1.02542973, 1.03203690, 0.0125, 0.1625, 1.02542973, 1.04295552,
        ],
    ];
    let mut count = 0;
    raw(&features, &notes, &[0.1, -0.3, 0.4], 4, &stop, |i, d, p| {
        assert_eq!(d.len(), 45);
        assert_eq!(p.len(), 8);
        for (j, b) in [0, 1, 6, 13, 14, 20, 28, 41, 42, 43, 44]
            .into_iter()
            .zip(dm[i])
        {
            assert!(
                (f64::from(d[j]) - b).abs() < 2e-5,
                "{i}:{j} {} != {b}",
                d[j]
            );
        }
        for (&a, b) in p.iter().zip(pf[i]) {
            assert!((f64::from(a) - b).abs() < 2e-5);
        }
        count += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(count, 3);
}

#[test]
fn raster_uses_truncated_time_and_preserves_both_voices() {
    let stop = AtomicBool::new(false);
    let notes = [
        note(0., 0.2, 60., 0., 0.8, 0.3),
        note(0., 0.3, 60., 1., 0.2, 0.7),
        note(0.16, 0.24, 127., 0., 0.4, 0.1),
    ];
    let r = rasters(&notes, 20, 96, 12.5, &stop).unwrap();
    assert_eq!(
        r.locations,
        [
            Bounds {
                on: 6,
                off: 8,
                lane: 39
            },
            Bounds {
                on: 6,
                off: 10,
                lane: 39
            },
            Bounds {
                on: 8,
                off: 9,
                lane: 95
            }
        ]
    );
    let at = 6 * 96 + 39;
    let plane = 20 * 96;
    assert_eq!(r.values[at], 2.);
    assert_eq!(r.values[plane + at], 2.);
    assert_eq!(r.values[2 * plane + at], 1.5);
    assert_eq!(r.values[3 * plane + at], 1.);
    assert_eq!(r.values[plane + 8 * 96 + 39], 1.);
    assert_eq!(r.values[plane + 10 * 96 + 39], 0.);
    let bad = [note(0., 0.1, 128., 0., 0.8, 0.)];
    assert!(rasters(&bad, 20, 96, 12.5, &stop).is_err());
    stop.store(true, std::sync::atomic::Ordering::Release);
    assert!(rasters(&notes, 20, 96, 12.5, &stop).is_err());
}

#[test]
fn streamed_profiles_preserve_bits_callback_order_and_unused_lane_validation() {
    let stop = AtomicBool::new(false);
    for (frames, channels) in [(1, 1), (20, 2), (101, 9)] {
        let bins = 80;
        let power = vec![0.75; frames * bins];
        let mut log: Vec<_> = (0..frames * channels * frontend::BINS)
            .map(|i| ((i * 31 % 101) as f32 - 50.) / 19.)
            .collect();
        for v in log.iter_mut().step_by(13) {
            *v = -0.;
        }
        let notes = [
            note(-0.4, 0.4, 127., 1., 0.2, 0.7),
            note(-0.48, -0.38, 21., 0., 0.8, 0.3),
            note(-0.46, -0.33, 33., 1., 0.2, 0.7),
            note(-0.4, -0.29, 21., 0., 0.4, 0.1),
        ];
        let run = |stream, log: &[f32]| {
            let features = Spectra {
                frames,
                channels,
                bins,
                lo: -3,
                power: &power,
                log,
            };
            let mut values = Vec::new();
            raw_mode(
                &features,
                &notes,
                &[0.1, -0.3, 0.4],
                4,
                stream,
                &stop,
                |i, d, p| {
                    assert_eq!(i, values.len());
                    values.push(d.iter().chain(p).map(|v| v.to_bits()).collect::<Vec<_>>());
                    Ok(())
                },
            )?;
            Ok::<_, String>(values)
        };
        assert_eq!(run(false, &log).unwrap(), run(true, &log).unwrap());
        // Lane 1 has no note. Its finite input still overflows x*x.
        log[3] = f32::MAX;
        assert!(run(false, &log).is_err());
        assert!(run(true, &log).is_err());
    }
    stop.store(true, std::sync::atomic::Ordering::Release);
    let features = Spectra {
        frames: 1,
        channels: 1,
        bins: 1,
        lo: 0,
        power: &[0.],
        log: &[0.; frontend::BINS],
    };
    assert!(raw_mode(&features, &[], &[0.], 4, true, &stop, |_, _, _| Ok(())).is_err());
}
