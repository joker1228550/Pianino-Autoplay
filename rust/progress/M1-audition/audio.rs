//! M1.20 • CPU-only playback of both sides of the Majestic inspector.
//! Compare with continuous renders (without a Preview window). No WAV on disk.
#[path = "../../crates/neon/src/changes.rs"]
mod changes;
#[path = "../../crates/neon/src/keys.rs"]
mod keys;
use changes::Changes;
use pianino_assist::majestic::{Tempo, prepare};
use pianino_midi::{Note, Project, Song, project_file::sha256};
use pianino_preview::{Preview, RATE, RELEASE, State, Tone, bank::Bank};
use std::ops::Range;

// At tick 1000 switch from 1 ms/tick to 0.5 ms/tick. For pitch 60 the
// expected window is [750,3350) ms. Key 52 ends at its exact left edge,
// key 72 starts at its right. Only the expressive source carries 55 in
// under CC64. Note 48 is held by hand in both versions.
fn pedal_fixture() -> Vec<u8> {
    let mut data = Vec::new();
    let mut previous = 0;
    for (tick, msg) in [
        (0u32, &[255, 81, 3, 15, 66, 64][..]),
        (0, &[144, 48, 70]),
        (50, &[145, 55, 80]),
        (100, &[177, 64, 127]),
        (200, &[146, 52, 88]),
        (350, &[225, 0, 86]),
        (530, &[129, 55, 0]),
        (750, &[130, 52, 0]),
        (1000, &[255, 81, 3, 7, 161, 32]),
        (1200, &[144, 60, 86]),
        (1500, &[177, 11, 70]),
        (2600, &[177, 64, 0]),
        (3600, &[128, 48, 0]),
        (5700, &[144, 72, 95]),
        (6000, &[128, 72, 0]),
        (6100, &[128, 60, 0]),
        (6300, &[255, 47, 0]),
    ] {
        let delta = tick - previous;
        if delta >= 128 {
            data.push(128 | (delta >> 7) as u8);
        }
        data.push((delta & 127) as u8);
        data.extend_from_slice(msg);
        previous = tick;
    }
    let mut midi = b"MThd\0\0\0\x06\0\0\0\x01\x03\xe8MTrk".to_vec();
    midi.extend((data.len() as u32).to_be_bytes());
    midi.extend(data);
    midi
}

fn render(song: &Song, bank: &Bank, tone: Tone, range: Option<Range<u64>>) -> (Vec<i16>, usize) {
    let mut p = Preview::prepare_tone(song, bank, 100, None, range.clone(), tone).unwrap();
    p.protect_peaks();
    let n = p.status().duration as usize;
    let mut pcm = vec![0; n];
    p.play();
    let held = p.status().active;
    if range.is_some() {
        let split = n / 3;
        assert_eq!(p.render(&mut pcm[..split]), split);
        p.pause();
        let mut silence = [-3; 137];
        assert_eq!(p.render(&mut silence), 0);
        assert_eq!(silence, [0; 137]);
        assert_eq!(p.status().position, split as u64);
        p.seek(split as u64).unwrap();
        p.play();
        for block in pcm[split..].chunks_mut(727) {
            assert_eq!(p.render(block), block.len());
        }
    } else {
        assert_eq!(p.render(&mut pcm), n);
    }
    assert_eq!(p.status().state, State::Finished);
    assert_eq!(p.status().active, 0);
    assert_eq!(p.clipped(), 0);
    let mut tail = [5; 1024];
    assert_eq!(p.render(&mut tail), 0);
    assert_eq!(tail, [0; 1024]);
    (pcm, held)
}

// Integrate tempo segments in integer units and round only once. Walk
// backwards tick by tick to check the production binary search.
fn frame(s: &Song, tick: u64) -> u64 {
    let mut accumulated = 0u128;
    let mut last = 0;
    let mut tempo = 500_000;
    for (at, next) in s.tempo_map.changes().take_while(|&(at, _)| at <= tick) {
        accumulated += u128::from(at - last) * u128::from(tempo);
        last = at;
        tempo = next;
    }
    accumulated += u128::from(tick - last) * u128::from(tempo);
    (accumulated * 44_100 / (u128::from(s.ppq) * 1_000_000)) as u64
}

fn check(name: &str, bytes: &[u8], bank: &Bank) {
    let p = Project::open(bytes).unwrap();
    let src = p.song();
    let r = prepare(
        &p,
        &keys::Mapping::Virtual.preparation(),
        Tempo::AllowSlower,
    )
    .unwrap();
    let mut nav = Changes::new(src, &r).unwrap();
    let mut piano = src.clone();
    piano.notes.retain(|n| n.channel != 9);
    for side in [false, true] {
        let song = if side { &r.song } else { &piano };
        for tone in [Tone::Classic, Tone::Expressive] {
            let (full, _) = render(song, bank, tone, None);
            let len = full.len() as u64;
            let mut visited = vec![false; r.song.notes.len()];
            let (
                mut clips,
                mut skipped,
                mut total,
                mut held_sum,
                mut left_changes,
                mut fade_delta,
                mut fades,
            ) = (0, 0, 0, 0, 0, 0, 0);
            for i in 0..src.notes.len() {
                nav.choose(i);
                let Some(first) = nav.output() else {
                    assert!(nav.excerpt(src, &r, side, len).is_err());
                    skipped += 1;
                    continue;
                };
                if r.sources[first][0] != i {
                    continue;
                }
                for _ in 0..nav.position().1 {
                    let j = nav.output().unwrap();
                    assert!(!std::mem::replace(&mut visited[j], true));
                    let center = r.song.notes[j].start_tick;
                    let selected = nav.excerpt(src, &r, side, len).unwrap();
                    let mut start = center;
                    while start > 0
                        && [src, &r.song]
                            .iter()
                            .all(|s| frame(s, center) - frame(s, start - 1) <= 15435)
                    {
                        start -= 1;
                    }
                    let expect = frame(song, start)..(frame(song, center) + 99225).min(len);
                    assert_eq!(selected, expect);
                    let (a, b) = (selected.start as usize, selected.end as usize);
                    let (clip, held) = render(song, bank, tone, Some(selected.clone()));
                    assert_eq!(clip.len(), b - a);
                    assert_eq!(clip.last(), Some(&0));
                    // Only our pedal fixture extends a key beyond note-off.
                    let pedal = name == "pedal" && !side && tone == Tone::Expressive;
                    let release = |n: &Note| {
                        frame(
                            song,
                            if pedal && n.pitch == 55 {
                                2600
                            } else {
                                n.end_tick
                            },
                        )
                    };
                    let old = |n: &Note| frame(song, n.start_tick) < selected.start;
                    let carries = song
                        .notes
                        .iter()
                        .filter(|n| old(n) && release(n) > selected.start)
                        .count();
                    assert_eq!(held, carries);
                    if name == "pedal" && r.song.notes[j].pitch == 60 {
                        assert_eq!((start, a, b), (750, 33075, 147735));
                        assert_eq!(held, 1 + usize::from(pedal));
                    }
                    // Continuous playback can still include a release that
                    // happened at or before the left edge. Remove just those
                    // voices and render from zero without any window or seek.
                    let mut filtered = song.clone();
                    filtered
                        .notes
                        .retain(|n| !old(n) || release(n) > selected.start);
                    let reference = render(&filtered, bank, tone, None).0;
                    let cut = clip.len() - 220;
                    assert_eq!(
                        clip[..cut]
                            .iter()
                            .zip(&reference[a..b - 220])
                            .filter(|(x, y)| x != y)
                            .count(),
                        0
                    );
                    let mut left = 0;
                    for (k, &x) in clip[..cut].iter().enumerate() {
                        if x != full[a + k] {
                            assert!((k as u64) < RELEASE);
                            left += 1;
                        }
                    }
                    if name == "pedal" && r.song.notes[j].pitch == 60 {
                        assert!(left > 0);
                    }
                    // The reference PCM was already rounded once. A second
                    // rounding after applying the ramp may differ by one LSB.
                    for k in 0..220 {
                        let sample = reference[b - 220 + k];
                        assert!(sample.unsigned_abs() < 29_490);
                        let expected = (f64::from(sample) * (219 - k) as f64 / 219.).round() as i32;
                        let delta = (i32::from(clip[cut + k]) - expected).abs();
                        assert!(delta <= 1);
                        fade_delta = fade_delta.max(delta);
                        fades += usize::from(clip[cut + k] != sample);
                    }
                    total += clip.len();
                    clips += 1;
                    held_sum += held;
                    left_changes += left;
                    nav.attack(1);
                }
            }
            assert_eq!(clips, r.song.notes.len());
            assert!(visited.into_iter().all(|v| v));
            println!(
                "{name},{},{tone:?},{},{len},{clips},{skipped},{total},{held_sum},{left_changes},0,{fades},{fade_delta},0",
                if side { "after" } else { "before" },
                r.report.speed
            );
        }
    }
}

fn main() {
    assert_eq!((RATE, RELEASE), (44_100, 26_460));
    let input = std::fs::read(std::env::var_os("PIANINO_LOOP_BANK").unwrap()).unwrap();
    let digest = sha256(&input)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    assert_eq!(
        digest,
        "32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6"
    );
    let bank = Bank::decode(&input).unwrap();
    println!(
        "fixture,side,tone,draft_pct,full_frames,clips,excluded,clip_frames,held,early_tail_differences,body_errors,fade_changes,max_fade_error_lsb,post_roll_nonzero"
    );
    for name in [
        "t08-majestic.mid",
        "t08-dense.mid",
        "t08-owned.autoplay",
        "t08-unmarked.autoplay",
        "t05-profile.autoplay",
    ] {
        check(
            name,
            &std::fs::read(format!("fixtures/{name}")).unwrap(),
            &bank,
        );
    }
    check("pedal", &pedal_fixture(), &bank);
}
