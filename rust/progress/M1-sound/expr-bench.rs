#![forbid(unsafe_code)]
use pianino_preview::{Preview, Tone, bank::Bank};
use std::{hint::black_box, time::Instant};

fn stress() -> pianino_midi::Song {
    let mut t = Vec::new();
    for i in 0..96 {
        t.extend([0, 144, 21 + i % 88, 45]);
    }
    for i in 0..500u32 {
        t.extend([0x83, 57, 224, (i % 128) as u8, 32 + ((i * 3) % 64) as u8]);
    }
    for i in 0..96 {
        t.extend([0, 128, 21 + i % 88, 0]);
    }
    t.extend([0, 255, 47, 0]);
    let mut b = b"MThd\0\0\0\x06\0\0\0\x01\x56\x22MTrk".to_vec();
    b.extend((t.len() as u32).to_be_bytes());
    b.extend(t);
    pianino_midi::parse(&b).unwrap()
}
fn main() {
    let bank =
        Bank::decode(&std::fs::read(std::env::var_os("PIANINO_LOOP_BANK").unwrap()).unwrap())
            .unwrap();
    for (name, song, gain) in [
        (
            "Dusk",
            pianino_midi::parse(&std::fs::read("fixtures/p06-dusk.mid").unwrap()).unwrap(),
            1.0,
        ),
        ("96-note chord", stress(), 0.1),
    ] {
        for tone in [Tone::Classic, Tone::Expressive] {
            let mut blocks = Vec::with_capacity(40_000);
            let mut times = Vec::new();
            let mut frames = 0;
            for k in 0..6 {
                let mut p = Preview::prepare_tone(&song, &bank, 100, None, None, tone).unwrap();
                frames = p.status().duration;
                p.set_gain(gain);
                p.play();
                let mut pcm = [0; 128];
                let start = Instant::now();
                loop {
                    let block = Instant::now();
                    let n = p.render(&mut pcm);
                    black_box(&pcm);
                    if n == 0 {
                        break;
                    }
                    if k != 0 {
                        blocks.push(block.elapsed().as_nanos() as u64);
                    }
                }
                let duration = start.elapsed().as_micros();
                if k != 0 {
                    times.push(duration);
                }
                assert_eq!(p.clipped(), 0);
            }
            blocks.sort_unstable();
            times.sort_unstable();
            println!(
                "{name} {tone:?} frames={frames} duration={:.3}s blocks={} median_full={:.3}ms p50/p99/max_block={:.3}/{:.3}/{:.3}us",
                frames as f64 / 44_100.,
                blocks.len(),
                times[2] as f64 / 1000.,
                blocks[blocks.len() / 2] as f64 / 1000.,
                blocks[blocks.len() * 99 / 100] as f64 / 1000.,
                blocks.last().copied().unwrap() as f64 / 1000.
            );
        }
    }
}
