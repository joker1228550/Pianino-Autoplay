use crate::{Bank, MAX_VOICES, Preview, RELEASE, Tone, bank::test_bank, live, scaled_frame};
use pianino_midi::{Edit, Project, Song, parse};

// 22,050 PPQ at 120 BPM. One tick per frame, no ambiguous sample boundaries.
fn score(events: &[(u32, [u8; 3])], end: u32) -> Vec<u8> {
    let mut body = Vec::new();
    let mut previous = 0;
    for &(tick, data) in events.iter().chain([(end, [255, 47, 0])].iter()) {
        let dt = tick - previous;
        for shift in [21, 14, 7] {
            if dt >= (1 << shift) {
                body.push(128 | ((dt >> shift) as u8 & 127));
            }
        }
        body.push(dt as u8 & 127);
        body.extend(data);
        previous = tick;
    }
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x56\x22MTrk".to_vec();
    bytes.extend((body.len() as u32).to_be_bytes());
    bytes.extend(body);
    bytes
}

fn expressive<'a>(song: &Song, bank: &'a Bank) -> Preview<'a> {
    Preview::prepare_tone(song, bank, 100, None, None, Tone::Expressive).unwrap()
}

fn render(p: &mut Preview<'_>) -> Vec<i16> {
    let mut pcm = vec![0; p.status().duration as usize];
    p.play();
    for chunk in pcm.chunks_mut(233) {
        assert_eq!(p.render(chunk), chunk.len());
    }
    assert_eq!(p.clipped(), 0);
    pcm
}

fn quantize(v: f32) -> i16 {
    (v * 0.65 * 32767.).round() as i16
}

#[test]
fn queue_scales_pedal_and_note_edges_once_and_cues_the_same_pcm_at_every_tempo() {
    let bank = test_bank();
    let song = parse(&score(
        &[
            (101, [144, 60, 91]),
            (131, [176, 64, 127]),
            (293, [128, 60, 0]),
            (521, [176, 64, 0]),
        ],
        521,
    ))
    .unwrap();
    for speed in (50..=150).step_by(5) {
        let round = |n: u64| (n as f64 * 100. / f64::from(speed)).round() as u64;
        for tone in [Tone::Classic, Tone::Expressive] {
            let mut p = Preview::prepare_queue(&song, &bank, speed, tone).unwrap();
            assert!(!p.monitoring() && !p.window.limited);
            let off = round(if tone == Tone::Classic { 293 } else { 521 });
            assert_eq!((p.plan[0].start, p.plan[0].off), (round(101), off));
            assert_eq!(p.status().duration, off + RELEASE);
            let pcm = render(&mut p);
            let start = round(101) as usize;
            assert!(pcm[..start].iter().all(|&v| v == 0));
            assert_ne!(pcm[start], 0);
            for source in [0, 101, 192, 333, 947] {
                let anchor = scaled_frame(source, speed);
                p.seek(anchor).unwrap();
                p.play();
                let mut block = [0; 89];
                assert_eq!(p.render(&mut block), block.len());
                let i = round(source) as usize;
                assert_eq!(block, pcm[i..i + block.len()]);
            }
            if matches!(speed, 50 | 70 | 85 | 100) {
                let mut old = Preview::prepare_tone(&song, &bank, speed, None, None, tone).unwrap();
                assert_eq!(render(&mut old), pcm);
            }
        }
    }
}

#[test]
fn pedal_threshold_retrigger_and_exact_unisons_follow_the_original_release_order() {
    let bank = test_bank();
    let bytes = score(
        &[
            (0, [144, 21, 80]),
            (0, [144, 21, 81]),
            (16, [176, 64, 63]),
            (16, [128, 21, 4]),
            (16, [176, 64, 64]),
            (16, [144, 21, 0]),
            (17, [176, 64, 127]),
            (30, [144, 21, 80]),
            (50, [128, 21, 0]),
            (70_000, [176, 64, 63]),
        ],
        70_000,
    );
    let mut project = Project::new(&bytes).unwrap();
    let original = project.song().clone();
    let mut old = Preview::prepare(&original, &bank).unwrap();
    let mut p = expressive(&original, &bank);
    assert_eq!(Tone::default(), Tone::Classic);
    assert_eq!(old.status().duration, 70_000);
    assert_eq!(p.status().duration, 70_000 + RELEASE);
    assert_eq!(
        p.plan.iter().map(|n| n.off).collect::<Vec<_>>(),
        [16, 70_000, 70_000]
    );
    let piano = render(&mut p);
    let classic = render(&mut old);
    assert!(classic[30_000..].iter().all(|n| *n == 0));
    let velocity =
        |v: u8, t| bank.voice(21, v).unwrap().sample(t) * (0.5 + 0.5 * f32::from(v) / 127.);
    for t in 30_000..30_016 {
        let hard = velocity(81, t);
        let soft = velocity(80, t - 30);
        let got = piano[t as usize];
        assert_eq!(got, quantize(hard + soft));
        assert_ne!(got, quantize(soft));
        assert_ne!(got, quantize(hard));
    }
    assert_ne!(piano[70_000 + RELEASE as usize / 2], 0);
    assert_eq!(piano.last(), Some(&0));
    assert_eq!(project.song(), &original);

    // Removing the first identical attack must not transfer its pedal state.
    project
        .set(&[(
            project.ids()[0],
            Edit {
                excluded: true,
                ..Edit::default()
            },
        )])
        .unwrap();
    assert_eq!(expressive(project.song(), &bank).plan[0].off, 70_000);
    assert_eq!(project.bytes(), bytes);
    assert_eq!(project.original(), &original);
}

#[test]
fn volume_and_expression_are_multiplicative_and_local_to_port_and_channel() {
    // Port 0/channel 1 and port 1/channel 0 continue unaffected.
    // CC11 uses running status. CC121 restores expression and lifts pedal.
    let data = [
        0, 144, 21, 127, 0, 145, 21, 127, 0, 255, 33, 1, 1, 0, 144, 21, 127, 0, 255, 33, 1, 0, 4,
        176, 7, 63, 4, 11, 31, 4, 11, 0, 0, 64, 127, 4, 128, 21, 0, 0, 129, 21, 0, 0, 255, 33, 1,
        1, 0, 128, 21, 0, 0, 255, 33, 1, 0, 4, 176, 121, 0, 0, 255, 47, 0,
    ];
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x56\x22MTrk".to_vec();
    bytes.extend((data.len() as u32).to_be_bytes());
    bytes.extend(data);
    let song = parse(&bytes).unwrap();
    let bank = test_bank();
    let mut p = expressive(&song, &bank);
    assert_eq!(
        p.plan.iter().map(|n| n.off).collect::<Vec<_>>(),
        [20, 16, 16]
    );
    let voice = bank.voice(21, 127).unwrap();
    let mut pcm = [0; 21];
    p.play();
    p.render(&mut pcm);
    for (t, gain) in [
        (0, 1.),
        (4, 63. / 127.),
        (8, 63. * 31. / (127. * 127.)),
        (12, 0.),
        (16, 0.),
        (20, 63. / 127.),
    ] {
        let sample = voice.sample(t);
        let envelope = (RELEASE - t.saturating_sub(16)) as f32 / RELEASE as f32;
        let other = sample * envelope * envelope;
        assert_eq!(pcm[t as usize], quantize(sample * gain + other + other));
    }
    let mut muted = expressive(&song, &bank);
    muted.set_gain(f32::NAN);
    muted.play();
    muted.render(&mut pcm);
    assert_eq!(pcm, [0; 21]);
}

#[test]
fn bend_is_continuous_during_hold_and_release_and_rpn_is_channel_scoped() {
    let bank = test_bank();
    let song = parse(&score(
        &[
            (0, [144, 21, 127]),
            (0, [177, 101, 0]),
            (0, [177, 100, 0]),
            (0, [177, 6, 24]),
            (5, [224, 127, 127]), // Default +2, not the other channel's +24
            (11, [176, 101, 0]),
            (11, [176, 100, 0]),
            (11, [176, 6, 12]),
            (23, [176, 38, 50]),
            (25, [176, 99, 1]),
            (25, [176, 6, 0]), // NRPN
            (33, [224, 0, 0]),
            (39, [176, 101, 127]),
            (39, [176, 100, 127]),
            (39, [176, 38, 0]),
            (42, [144, 21, 0]),
            (45, [224, 0, 64]), // center after note-off
        ],
        45,
    ))
    .unwrap();
    let mut p = expressive(&song, &bank);
    let mut got = [0; 60];
    p.play();
    p.render(&mut got);
    let voice = bank.voice(21, 127).unwrap();
    let mut phase = 0.;
    for (t, &sample) in got.iter().enumerate() {
        let bend: f64 = match t {
            5..11 => 2.,
            11..23 => 12.,
            23..33 => 12.5,
            33..45 => -12.5,
            _ => 0.,
        };
        let env = (RELEASE - t.saturating_sub(42) as u64) as f32 / RELEASE as f32;
        let expected = quantize(voice.sample_at(phase) * env * env);
        assert_eq!(sample, expected, "frame {t}");
        phase += (bend / 12.).exp2();
    }
}

#[test]
fn seek_and_slow_windows_rebuild_automation_at_the_exact_sample() {
    let bank = test_bank();
    let song = parse(&score(
        &[
            (0, [176, 64, 64]),
            (30, [224, 11, 97]),
            (35, [144, 21, 97]),
            (190, [144, 21, 0]),
            (275, [176, 7, 81]),
            (500, [224, 13, 112]),
            (1201, [176, 11, 47]),
            (1425, [224, 83, 5]),
            (1590, [144, 21, 81]),
            (2103, [144, 21, 0]),
            (2288, [224, 0, 64]),
            (3000, [176, 11, 120]),
        ],
        4000,
    ))
    .unwrap();
    // An unlifted pedal releases at EOT. Choose a range whose origin
    // rescales exactly at each speed to isolate the controller checks.
    let range = 1190..3570;
    for speed in [50, 70, 85, 100] {
        let scale = |f| scaled_frame(f, speed);
        let mut p =
            Preview::prepare_tone(&song, &bank, speed, None, None, Tone::Expressive).unwrap();
        let full = render(&mut p);
        assert_eq!(p.status().duration, scale(4000) + RELEASE);
        for t in [0, 35, 500, 1190, 1590, 2288, 3570, 4000, 5620] {
            let at = scale(t);
            p.seek(at).unwrap();
            let mut out = [5; 881];
            assert_eq!(p.render(&mut out), 0);
            assert_eq!(out, [0; 881]);
            p.play();
            assert_eq!(p.render(&mut out), out.len());
            assert_eq!(out, full[at as usize..][..out.len()]);
            p.stop();
        }
        let (_, rx) = live::channel(&[false, false]);
        let mut w = Preview::prepare_tone(
            &song,
            &bank,
            speed,
            Some(rx),
            Some(range.clone()),
            Tone::Expressive,
        )
        .unwrap();
        let cut = render(&mut w);
        assert_eq!(w.window.held, [0]);
        let n = cut.len() - 220; // final 5 ms fade belongs to the window
        let origin = scale(range.start) as usize;
        assert_eq!(cut[..n], full[origin..origin + n]);
        assert_eq!(cut.last(), Some(&0));
        w.seek(312).unwrap();
        w.play();
        let mut segment = [0; 993];
        w.render(&mut segment);
        assert_eq!(segment, cut[312..312 + segment.len()]);
    }
}

#[test]
fn pedal_held_notes_consume_the_voice_budget_before_playback() {
    let mut events = vec![(0, [176, 64, 127])];
    for i in 0..=MAX_VOICES as u32 {
        let t = i * (RELEASE as u32 + 100);
        events.push((t, [144, 21, 41]));
        events.push((t + 50, [128, 21, 0]));
    }
    let song = parse(&score(&events, events.last().unwrap().0)).unwrap();
    let bank = test_bank();
    assert!(Preview::prepare(&song, &bank).is_ok());
    let error = Preview::prepare_tone(&song, &bank, 100, None, None, Tone::Expressive);
    assert!(error.err().unwrap().contains("96 simultaneous voices"));
}
