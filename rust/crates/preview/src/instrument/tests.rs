use super::*;
use crate::{Preview, State, bank::test_bank};
use pianino_midi::{Edit, Project};

mod bank_selection;
mod controllers;
mod stereo;

// 22,050 PPQ at 120 BPM gives one tick per 44,100 Hz sample frame.
fn bytes(events: &[(u32, &[u8])], end: u32) -> Vec<u8> {
    let mut body = Vec::new();
    let mut previous = 0;
    for &(tick, data) in events.iter().chain([(end, &[255, 47, 0][..])].iter()) {
        let delta = tick - previous;
        for shift in [21, 14, 7] {
            if delta >= (1 << shift) {
                body.push(128 | ((delta >> shift) as u8 & 127));
            }
        }
        body.push(delta as u8 & 127);
        body.extend(data);
        previous = tick;
    }
    let mut out = b"MThd\0\0\0\x06\0\0\0\x01\x56\x22MTrk".to_vec();
    out.extend((body.len() as u32).to_be_bytes());
    out.extend(body);
    out
}

fn song(events: &[(u32, &[u8])], end: u32) -> Song {
    pianino_midi::parse(&bytes(events, end)).unwrap()
}

fn one(program: u8, pitch: u8, channel: u8, end: u32) -> Song {
    song(
        &[
            (0, &[0xc0 | channel, program]),
            (0, &[0x90 | channel, pitch, 100]),
            (end, &[0x80 | channel, pitch, 0]),
        ],
        end,
    )
}

fn plan<'a>(song: &Song, bank: &'a bank::Bank, tone: Tone) -> Preview<'a> {
    Preview::prepare_tone(song, bank, 100, None, None, tone).unwrap()
}

fn render(preview: &mut Preview<'_>, stereo: bool) -> Vec<i16> {
    let channels = if stereo { 2 } else { 1 };
    let mut pcm = vec![0; preview.status().duration as usize * channels];
    preview.play();
    for block in pcm.chunks_mut(257 * channels) {
        let frames = if stereo {
            preview.render_stereo(block).unwrap()
        } else {
            preview.render(block)
        };
        assert_eq!(frames, block.len() / channels);
        assert!(preview.status().active <= crate::MAX_VOICES);
    }
    assert_eq!(preview.status().state, State::Finished);
    assert_eq!(preview.clipped(), 0);
    pcm
}

fn quantize(value: f32) -> i16 {
    (value * 0.65 * 32767.).round() as i16
}

#[test]
fn all_eight_piano_programs_preserve_existing_pcm_and_immutable_source() {
    let bank = test_bank();
    let base = song(&[(0, &[144, 69, 100]), (2000, &[128, 69, 0])], 2000);
    for tone in [Tone::Classic, Tone::Expressive] {
        let expected = render(&mut plan(&base, &bank, tone), false);
        for program in 0..8 {
            let source = one(program, 69, 0, 2000);
            let original = source.clone();
            let mut p = plan(&source, &bank, tone);
            assert_eq!(p.plan[0].release, RELEASE);
            assert_eq!(render(&mut p, false), expected, "program {program}");
            assert_eq!(source, original);
        }
    }
}

#[test]
fn fifteen_legacy_families_match_independent_pinned_formula_samples() {
    // PianoPcmRenderer.cs SHA256 1439b74ad75714619bb25164f1a2de51d1712e5a1a9602b37b0f017519a351e4.
    // Direct scalar translation of its recurrent oscillator at voice ID 1,
    // pitch 69, velocity 100, frames [100,1000,6000]. The legacy regression
    // allows one PCM unit for absolute-phase versus recurrent-phase seek.
    let expected = [
        [-199, -2272, -2449],
        [-142, -1819, -4654],
        [-172, -2075, -3144],
        [-104, -1309, -4294],
        [-26, -2406, -3018],
        [-19, -1751, -4187],
        [-72, -2912, -2533],
        [-56, -2289, -3051],
        [-29, -1245, -5175],
        [-188, -2313, -3038],
        [-11, -1111, -5367],
        [-220, -2635, -815],
        [-197, -2349, -2829],
        [-235, -2673, -1773],
        [-208, -2494, -2799],
    ];
    let bank = test_bank();
    for (index, row) in expected.iter().enumerate() {
        let source = one((index as u8 + 1) * 8, 69, 0, 8000);
        let mut p = plan(&source, &bank, Tone::Classic);
        assert_eq!(p.plan[0].release, 5292);
        assert_eq!(p.duration, 13_292);
        for (frame, &expected) in [100, 1000, 6000].into_iter().zip(row) {
            let actual = i32::from(quantize(p.plan[0].voice.sample(frame as f64, frame)));
            assert!(
                (actual - expected).abs() <= 1,
                "family {}, frame {frame}: {actual} != {expected}",
                index + 1
            );
        }
    }
}

#[test]
fn drums_match_pinned_scalar_noise_filter_and_keep_source_seed_after_filtering() {
    let expected = [
        [806, -819, 3073, 3476, -851, -118],
        [2528, -5076, -3610, 746, -493, 0],
        [-1236, -4731, 3076, 1772, 0, 0],
        [-5458, 1589, 4662, 2213, 1638, -754],
        [724, -2044, 6868, 3534, 567, 0],
    ];
    let bank = test_bank();
    for ((pitch, lifetime), row) in [(36, 13230), (38, 9702), (42, 4410), (46, 28665), (45, 9702)]
        .into_iter()
        .zip(expected)
    {
        let source = one(0, pitch, 9, 0); // Valid zero-duration percussion hit.
        let mut p = plan(&source, &bank, Tone::Expressive);
        assert_eq!(p.duration, lifetime);
        assert_eq!(p.plan[0].release, 0);
        for (frame, expected) in [0, 1, 101, 1000, 5000, 10000].into_iter().zip(row) {
            let actual = i32::from(quantize(p.plan[0].voice.sample(frame as f64, frame)));
            assert!(
                (actual - expected).abs() <= 1,
                "drum {pitch}, frame {frame}: {actual} != {expected}"
            );
        }
    }
    let data = bytes(
        &[
            (0, &[153, 36, 100]),
            (0, &[153, 38, 100]),
            (1, &[137, 36, 0]),
            (1, &[137, 38, 0]),
        ],
        1,
    );
    let mut project = Project::new(&data).unwrap();
    let mut original = plan(project.song(), &bank, Tone::Classic);
    let expected = original.plan[1].voice.sample(101., 101);
    project
        .set(&[(
            project.ids()[0],
            Edit {
                excluded: true,
                ..Edit::default()
            },
        )])
        .unwrap();
    let mut filtered = plan(project.song(), &bank, Tone::Classic);
    assert_eq!(filtered.plan[0].voice.sample(101., 101), expected);
    assert_eq!(project.bytes(), data);
}

#[test]
fn mixed_synth_and_drums_seek_pause_and_replay_are_sample_exact() {
    let bank = test_bank();
    let source = song(
        &[
            (0, &[192, 40]),
            (0, &[144, 69, 65]),
            (50, &[153, 46, 65]),
            (51, &[137, 46, 0]),
            (700, &[224, 127, 127]),
            (1500, &[176, 10, 7]),
            (1800, &[144, 69, 0]),
            (2500, &[153, 38, 65]),
            (2501, &[137, 38, 0]),
        ],
        2501,
    );
    for stereo in [false, true] {
        let channels = if stereo { 2 } else { 1 };
        let mut p = plan(&source, &bank, Tone::Expressive);
        let pcm = render(&mut p, stereo);
        for at in [10_000, 50, 700, 0, 2501, 1500, 1800, 101] {
            p.seek(at).unwrap();
            p.play();
            let mut block = vec![0; 113 * channels];
            if stereo {
                p.render_stereo(&mut block).unwrap();
            } else {
                p.render(&mut block);
            }
            assert_eq!(block, pcm[at as usize * channels..][..block.len()]);
            p.pause();
            let before = p.status();
            assert!(p.seek(p.duration).is_err());
            assert_eq!(p.status(), before);
            if stereo {
                assert_eq!(p.render_stereo(&mut block).unwrap(), 0);
            } else {
                assert_eq!(p.render(&mut block), 0);
            }
            assert!(block.iter().all(|&v| v == 0));
            assert_eq!(p.status(), before);
        }
        p.stop();
        assert_eq!(render(&mut p, stereo), pcm);
    }
}

#[test]
fn window_keeps_eligible_drum_tails_and_slowing_does_not_stretch_the_noise_clock() {
    let bank = test_bank();
    let source = one(0, 46, 9, 1);
    for speed in [50, 70, 85, 100] {
        let mut full = Preview::prepare_queue(&source, &bank, speed, Tone::Expressive).unwrap();
        let pcm = render(&mut full, true);
        let range = 1000..7000;
        let origin = crate::scaled_frame(range.start, speed) as usize;
        let mut window =
            Preview::prepare_tone(&source, &bank, speed, None, Some(range), Tone::Expressive)
                .unwrap();
        assert_eq!(window.window.held, [0]);
        window.play();
        let mut block = [0; 400];
        assert_eq!(window.render_stereo(&mut block).unwrap(), 200);
        assert_eq!(block, pcm[origin * 2..origin * 2 + block.len()]);
        window.seek(300).unwrap();
        window.play();
        window.render_stereo(&mut block).unwrap();
        assert_eq!(block, pcm[(origin + 300) * 2..][..block.len()]);
    }
    let mut expired = Preview::prepare_tone(
        &source,
        &bank,
        50,
        None,
        Some(20_000..21_000),
        Tone::Expressive,
    )
    .unwrap();
    assert!(render(&mut expired, false).iter().all(|&v| v == 0));
}
