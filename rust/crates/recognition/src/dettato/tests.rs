use super::{transcriber as tr, *};
use std::sync::atomic::Ordering;

#[test]
fn partition_source_exactly_once_even_on_a_one_sample_tail() {
    for count in [1, OWNED - 1, OWNED, OWNED + 1, 2 * OWNED + 1, RATE * 1800] {
        let chunks = chunks(count).unwrap();
        let mut pos = 0;
        for c in chunks {
            assert_eq!(c.core.start, pos);
            assert_eq!(c.core.len(), OWNED.min(count - pos));
            assert_eq!(c.context.start, pos.saturating_sub(CONTEXT));
            pos = c.core.end;
            assert_eq!(c.context.end, count.min(pos + CONTEXT));
        }
        assert_eq!(pos, count);
    }
    assert_eq!(chunks(RATE * 1800).unwrap().len(), 113);
    assert!(chunks(0).is_err() && chunks(RATE * 1800 + 1).is_err());
    assert!(drum_warning(None).unwrap().contains("неизвестна"));
    assert!(drum_warning(Some(39999)).unwrap().contains("40 кГц"));
    assert!(drum_warning(Some(40000)).is_none());
}

fn track(program: u8, drum: bool, notes: Vec<[f64; 4]>) -> Track {
    Track {
        program,
        drum,
        notes,
        name: None,
    }
}

#[test]
fn worker_reference_midi_with_sustain_reattack_duplicate_instruments_and_drums() {
    let result = stitch(RATE * 37, &AtomicBool::new(false), |c| {
        Ok(match c.core.start / OWNED {
            0 => vec![track(
                0,
                false,
                vec![
                    [1., 21., 60., 50.],
                    [15.98, 16.1, 61., 70.],
                    [15.99, 16.02, 62., 60.],
                ],
            )],
            1 => vec![
                track(
                    0,
                    false,
                    vec![
                        [0., 24., 60., 40.],
                        [4., 5., 61., 90.],
                        [4.1, 4.7, 62., 65.],
                        [1., 8., 64., 70.],
                    ],
                ),
                track(1, false, vec![[4., 6., 61., 89.]]),
                track(9, true, vec![[4., 4.1, 61., 70.]]),
            ],
            _ => vec![track(
                0,
                false,
                vec![[0., 11., 60., 30.], [8.4, 10., 63., 102.5]],
            )],
        })
    })
    .unwrap();
    assert_eq!(
        (result.continuations, result.duplicates, result.notes.len()),
        (2, 1, 7)
    );
    assert_eq!(
        result.notes[0].note,
        Note {
            start: 1.,
            end: 37.,
            pitch: 60,
            velocity: 50
        }
    );
    assert_eq!(result.notes[1].note.velocity, 90);
    assert_eq!(result.notes[6].note.velocity, 102);
    // Original 3.18.7 TrackStitcher + midi_tracks_bytes with these exact rows.
    let bytes = result.midi().unwrap().unwrap().transcription;
    let hash = pianino_midi::project_file::sha256(&bytes)
        .iter()
        .map(|n| format!("{n:02x}"))
        .collect::<String>();
    assert_eq!(
        hash,
        "40665e8b9c15294e1cbf800b7c603707f548de674bc595be7a78b1742405e722"
    );
}

#[test]
fn invalid_rows_limits_and_cancellation_never_publish_partial_songs() {
    let cancel = AtomicBool::new(false);
    let run = |rows: Vec<_>| stitch(RATE, &cancel, |_| Ok(vec![track(0, false, rows.clone())]));
    assert!(
        run(vec![[0., 0.00001, 60., 80.]])
            .unwrap()
            .midi()
            .unwrap()
            .is_none()
    );
    for row in [
        [0., 1., 60.5, 80.],
        [0., 1., 60., 128.],
        [f64::NAN, 1., 60., 80.],
    ] {
        assert!(run(vec![row]).is_err());
    }
    assert_eq!(
        run(vec![[0., 0.3, 60., 80.]; LIMIT]).unwrap().notes.len(),
        LIMIT
    );
    assert!(run(vec![[0., 0.3, 60., 80.]; LIMIT + 1]).is_err());
    let error = stitch(OWNED * 2, &cancel, |_| {
        cancel.store(true, Ordering::Release);
        Ok(vec![])
    })
    .unwrap_err();
    assert_eq!(error, crate::CANCELLED);
}

#[test]
fn padded_windows_and_independent_hann_means_follow_numpy_reference() {
    let pcm: Vec<_> = (1..=101_000).map(|n| n as f32).collect();
    let mut starts = Vec::new();
    let maps = tr::average(&pcm, &AtomicBool::new(false), |s, x, out| {
        starts.push(s);
        assert_eq!(x.len(), 128000);
        for (i, &v) in x.iter().enumerate() {
            assert_eq!(
                v,
                (i + s)
                    .checked_sub(64000)
                    .and_then(|j| pcm.get(j).copied())
                    .unwrap_or(0.)
            );
        }
        out.fill([[(s / 32000 + 1) as f32 / 8.; 88]; 6]);
        Ok(())
    })
    .unwrap();
    assert_eq!(starts, [0, 32000, 64000, 96000, 128000, 160000]);
    assert_eq!((maps.all.len(), maps.alternate.len()), (316, 316));
    // np.hanning(402)[1:-1], weighted sums and division in float32.
    for (i, a, b) in [
        (0, 0.16700071, 0.12501535),
        (99, 0.24951132, 0.24902454),
        (100, 0.25049633, 0.2509755),
        (200, 0.37549636, 0.37501535),
        (315, 0.5169438, 0.5299466),
    ] {
        assert!((maps.all[i][0][0] - a).abs() < 1e-7);
        assert!((maps.alternate[i][5][87] - b).abs() < 1e-7);
    }
}

#[test]
fn tiny_input_rounding_incomplete_maps_and_interruption() {
    let c = AtomicBool::new(false);
    for (n, expected) in [(1, 1), (320, 1), (321, 2), (2240, 8)] {
        let maps = tr::average(&vec![0.; n], &c, |_, _, out| {
            out.fill([[1.; 88]; 6]);
            Ok(())
        })
        .unwrap();
        assert_eq!(maps.all.len(), expected);
        assert_eq!(maps.alternate.last().unwrap()[1][40], 1.);
    }
    assert!(tr::average(&[0.], &c, |_, _, _| Ok(())).is_err());
    assert!(tr::average(&[f32::NAN], &c, |_, _, _| unreachable!()).is_err());
    let error = tr::average(&[0.], &c, |_, _, _| {
        c.store(true, Ordering::Release);
        Ok(())
    })
    .err();
    assert_eq!(error.as_deref(), Some(crate::CANCELLED));
}

#[test]
fn onset_plateau_offset_next_attack_low_run_and_separate_voices() {
    let mut maps = vec![[[0.; 88]; 6]; 18];
    for f in &mut maps {
        f[1][0] = 1.;
        f[4][87] = 1.;
    }
    maps[1][0][0] = 0.75;
    maps[2][0][0] = 0.75;
    maps[4][0][0] = 0.5;
    maps[5][2][0] = 0.5;
    maps[7][0][0] = 0.5;
    maps[12][0][0] = 0.75;
    maps[14][1][0] = 0.;
    maps[15][1][0] = 0.;
    maps[0][3][87] = 0.875;
    let th = tr::Thresholds {
        onset: 0.5,
        second_onset: Some(0.8),
        offset: 0.5,
        frame: 0.4,
        low_frames: 2,
        suppression: 3,
    };
    let notes = tr::candidates(&maps, &th, &AtomicBool::new(false)).unwrap();
    assert_eq!(notes.len(), 4);
    for (n, (a, b, p, v)) in notes.iter().zip([
        (-0.01, 0.35, 108, 2),
        (0.03, 0.10, 21, 1),
        (0.14, 0.24, 21, 1),
        (0.24, 0.27, 21, 1),
    ]) {
        assert!((n.start - a).abs() < 1e-9 && (n.end - b).abs() < 1e-9);
        assert_eq!((n.pitch, n.slot), (p, v));
    }
}

#[test]
fn dense_stitch_boundary_near_misses_and_duplicate_owners_are_exact() {
    let count = 100_000;
    let result = stitch(RATE * 32, &AtomicBool::new(false), |c| {
        if c.core.start == 0 {
            Ok(vec![track(0, false, vec![[15.98, 16.01, 60., 80.]; count])])
        } else {
            let mut rows = vec![[0.5, 5., 60., 100.]; count - 2];
            rows.extend([[4., 5., 60., 127.], [0., 8., 60., 60.]]);
            Ok(vec![track(0, false, rows)])
        }
    })
    .unwrap();
    assert_eq!(result.notes.len(), count);
    assert_eq!(result.duplicates, 1);
    assert_eq!(result.continuations, 1);
    assert!(
        result.notes[..count - 1]
            .iter()
            .all(|row| row.note.end == 16.01 && row.note.velocity == 80)
    );
    let last = &result.notes[count - 1].note;
    assert_eq!((last.start, last.end, last.velocity), (15.98, 20., 127));
}
