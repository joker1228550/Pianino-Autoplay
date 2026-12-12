//! Standalone release-mode CPU measurement. No audio or wall-clock playback.
use pianino_midi::{Note, parse};
use pianino_preview::{RATE, practice::Session};
use std::{hint::black_box, time::Instant};
fn main() {
    let mut s = parse(
        b"MThd\0\0\0\x06\0\0\0\x01\x01\xf4MTrk\0\0\0\x0c\0\xff\x58\x04\x04\x02\x18\x08\0\xff\x2f\0",
    )
    .unwrap();
    // One tick per ms. This is the M1.6 limit fixture with an explicit meter.
    s.duration_ticks = 14_400_000;
    s.duration_us = s.duration_ticks * 1000;
    for i in 0..250_000 {
        let t = i * 40;
        s.notes.push(Note {
            pitch: 60 + (i % 5) as u8,
            velocity: 80,
            release_velocity: 0,
            port: 0,
            track: 0,
            channel: 0,
            start_tick: t,
            end_tick: t + 100,
            start_us: t * 1000,
            end_us: (t + 100) * 1000,
        });
    }
    let mut take = Session::new(&s, "easy", 100).unwrap();
    let end = 14400 * u64::from(RATE);
    take.advance(end, end).unwrap();
    take.finish().unwrap();
    assert_eq!(take.events().len(), take.total());
    let expected = take.review(&s);
    assert_eq!(expected.len(), 3);
    println!("iteration,source_notes,bar_count,resolved_events,rank1,rank2,rank3,review_us");
    let bars = s.bar_boundaries(RATE).unwrap().len() - 1;
    for i in 1..=50 {
        let now = Instant::now();
        let found = black_box(take.review(black_box(&s)));
        let us = now.elapsed().as_micros();
        assert_eq!(found, expected);
        println!(
            "{i},{},{bars},{},{},{},{},{us}",
            s.notes.len(),
            take.events().len(),
            found[0].bar.unwrap(),
            found[1].bar.unwrap(),
            found[2].bar.unwrap()
        );
    }
}
