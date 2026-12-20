use super::*;
use std::sync::atomic::AtomicBool;

#[test]
fn pan_endpoints_center_and_quadrants_share_one_stereo_seek_timeline() {
    let bank = test_bank();
    let source = song(
        &[
            (0, &[176, 10, 0]),
            (0, &[144, 69, 100]),
            (200, &[176, 10, 64]),
            (400, &[176, 10, 127]),
            (600, &[176, 10, 32]),
            (800, &[176, 10, 96]),
            (1000, &[128, 69, 0]),
        ],
        1000,
    );
    let mut p = plan(&source, &bank, Tone::Expressive);
    let before = p.status();
    let mut odd = [123; 3];
    assert!(p.render_stereo(&mut odd).is_err());
    assert_eq!(odd, [123; 3]);
    assert_eq!(p.status(), before);
    let pcm = render(&mut p, true);
    let mono = render(&mut plan(&source, &bank, Tone::Expressive), false);
    assert_eq!(
        mono,
        render(
            &mut plan(&one(0, 69, 0, 1000), &bank, Tone::Expressive),
            false
        )
    );
    assert!(pcm[..400].chunks_exact(2).all(|s| s[1] == 0));
    assert!(pcm[800..1200].chunks_exact(2).all(|s| s[0] == 0));
    for frame in 200..400 {
        assert_eq!(pcm[frame * 2], mono[frame]);
        assert_eq!(pcm[frame * 2 + 1], mono[frame]);
    }
    let energy = |from: usize, to: usize, side: usize| {
        pcm[from * 2..to * 2]
            .chunks_exact(2)
            .map(|v| f64::from(v[side]).powi(2))
            .sum::<f64>()
    };
    assert!(energy(600, 800, 0) > energy(600, 800, 1));
    assert!(energy(800, 1000, 0) < energy(800, 1000, 1));
    for at in [199, 200, 399, 400, 600, 799, 800] {
        p.seek(at).unwrap();
        p.play();
        let mut block = [0; 114];
        p.render_stereo(&mut block).unwrap();
        assert_eq!(block, pcm[at as usize * 2..][..block.len()]);
    }
}

#[test]
fn stereo_export_header_payload_and_publish_are_the_same_prepared_pcm() {
    let bank = test_bank();
    let source = song(
        &[
            (0, &[192, 40]),
            (0, &[176, 10, 127]),
            (0, &[144, 69, 100]),
            (1000, &[128, 69, 0]),
        ],
        1000,
    );
    let pcm = render(&mut plan(&source, &bank, Tone::Expressive), true);
    let root = std::env::temp_dir().join(format!("pianino-r-stereo-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let destination = root.join("new.wav");
    let cancel = AtomicBool::new(false);
    crate::wav::export_stereo(
        &destination,
        plan(&source, &bank, Tone::Expressive),
        &cancel,
    )
    .unwrap();
    let encoded = std::fs::read(&destination).unwrap();
    assert_eq!(&encoded[..4], b"RIFF");
    assert_eq!(u16::from_le_bytes(encoded[22..24].try_into().unwrap()), 2);
    assert_eq!(
        u32::from_le_bytes(encoded[28..32].try_into().unwrap()),
        RATE * 4
    );
    assert_eq!(u16::from_le_bytes(encoded[32..34].try_into().unwrap()), 4);
    assert_eq!(
        u32::from_le_bytes(encoded[40..44].try_into().unwrap()) as usize,
        pcm.len() * 2
    );
    assert_eq!(
        encoded[44..],
        pcm.iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect::<Vec<_>>()
    );
    assert!(
        crate::wav::export_stereo(
            &destination,
            plan(&source, &bank, Tone::Expressive),
            &cancel
        )
        .is_err()
    );
    assert_eq!(std::fs::read(&destination).unwrap(), encoded);
    let stopped = root.join("cancelled.wav");
    let cancel = AtomicBool::new(true);
    assert_eq!(
        crate::wav::export_stereo(&stopped, plan(&source, &bank, Tone::Expressive), &cancel),
        Err(crate::wav::CANCELLED.into())
    );
    assert!(!stopped.exists() && !root.join("cancelled.wav.partial").exists());
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn centered_stereo_duplicates_existing_pcm_and_level_matching_includes_both_channels() {
    let bank = test_bank();
    let source = one(8, 69, 0, 1000);
    for tone in [Tone::Classic, Tone::Expressive] {
        let mono = render(&mut plan(&source, &bank, tone), false);
        let stereo = render(&mut plan(&source, &bank, tone), true);
        assert!(stereo.chunks_exact(2).zip(mono).all(|(s, m)| s == [m, m]));
    }
    let panned = song(
        &[
            (0, &[192, 8]),
            (0, &[176, 10, 0]),
            (0, &[144, 69, 100]),
            (1000, &[128, 69, 0]),
        ],
        1000,
    );
    let cancel = AtomicBool::new(false);
    let gains = crate::wav::match_levels_stereo(
        plan(&source, &bank, Tone::Classic),
        plan(&panned, &bank, Tone::Expressive),
        &cancel,
    )
    .unwrap();
    assert!(gains.iter().all(|&gain| (0.0..=1.0).contains(&gain)));
    let mut levels = Vec::new();
    for (index, song) in [&source, &panned].into_iter().enumerate() {
        let mut p = plan(
            song,
            &bank,
            if index == 0 {
                Tone::Classic
            } else {
                Tone::Expressive
            },
        );
        p.set_gain(gains[index]);
        let pcm = render(&mut p, true);
        levels.push(
            (pcm.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>() / pcm.len() as f64).sqrt(),
        );
    }
    assert!((levels[0] - levels[1]).abs() < 1.);
}
