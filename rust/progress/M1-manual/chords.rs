//! Play every note through the actual guide. Ordered sets provide an independent
//! oracle for onsets and accepted pitches, without reusing the guide's bitsets.
use pianino_assist::majestic::{Tempo, prepare};
use pianino_midi::{Project, project_file::sha256};
use pianino_preview::RATE;
use std::{
    collections::{BTreeMap, BTreeSet},
    hint::black_box,
    path::PathBuf,
};
#[path = "../../crates/neon/src/keys.rs"]
mod keys;
#[path = "../../crates/neon/src/manual.rs"]
mod manual;
use keys::Mapping;
use manual::Guide;

fn replay(id: &str, doc: &Project, m: Mapping) {
    let layout = m.preparation();
    let draft = prepare(doc, &layout, Tempo::Keep).unwrap();
    let s = &draft.song;
    let mut g = Guide::new(s, m).unwrap();
    let mut score = BTreeMap::<u64, BTreeSet<u8>>::new();
    for n in &s.notes {
        score.entry(n.start_us).or_default().insert(n.pitch);
    }
    let steps = score.len();
    let total = score.values().map(BTreeSet::len).sum::<usize>();
    let end = s.tempo_map.tick_to_frame(s.duration_ticks, RATE).unwrap();
    let key = |p: u8| layout[p as usize].unwrap();
    let scan = |p: u8| isize::from(key(p).code) << 16;
    let mut hits = 0;
    let mut extra = 0;
    let (mut chords, mut peak, mut mixed, mut shared, mut shifted) = (0, 0, 0, 0, 0);
    let mut paired = 0;
    for (i, (&time, notes)) in score.iter().enumerate() {
        let n = notes.len();
        let frame = g.frame(end);
        assert!(frame.abs_diff(time * u64::from(RATE) / 1_000_000) <= 1);
        assert_eq!(g.progress(), (i, steps));
        assert_eq!(g.counts(), (hits, total, extra));
        assert!(g.chord().eq(notes.iter().map(|&p| (p, false))));
        let shifted_here = notes.iter().filter(|&&p| key(p).shift).count();
        let codes: BTreeSet<_> = notes.iter().map(|&p| scan(p)).collect();
        peak = peak.max(n);
        mixed += usize::from(shifted_here > 0 && shifted_here < n);
        shared += usize::from(codes.len() < n);
        paired += n - codes.len();
        shifted += shifted_here;

        if let Some(p) = (36..=96).find(|&p| layout[p as usize].is_some() && !notes.contains(&p)) {
            assert!(g.down(p, false));
            assert_eq!(g.extra(), Some(p));
            assert!(!g.down(p, true));
            assert!(g.up(p));
            extra += 1;
            assert_eq!(g.counts(), (hits, total, extra));
            assert_eq!(g.progress(), (i, steps));
            assert!(g.chord().all(|(_, ok)| !ok));
        }
        let mut order: Vec<_> = notes.iter().copied().collect();
        if i % 2 == 0 {
            order.reverse();
        }
        let mut accepted = BTreeSet::new();
        let mut held = BTreeMap::new();
        let up = |g: &mut Guide, p: u8| {
            // Key-up carries the physical scan only. Shift can already be up.
            assert_eq!(m.held(scan(p), g.held()), Some(p));
            assert!(g.up(p));
            assert_eq!(m.held(scan(p), g.held()), None);
            assert!(!g.up(p));
        };
        for p in order {
            if let Some(old) = held.insert(scan(p), p) {
                assert_ne!(key(p).shift, key(old).shift);
                assert_eq!(m.held(scan(p), g.held()), Some(old));
                up(&mut g, old);
            }
            assert_eq!(m.pitch(scan(p), key(p).shift), Some(p));
            assert!(g.down(p, false));
            assert!(!g.down(p, true));
            assert!(!g.down(p, false));
            accepted.insert(p);
            hits += 1;
            assert_eq!(g.extra(), None);
            assert_eq!(g.counts(), (hits, total, extra));
            if accepted.len() == n {
                break;
            }
            if accepted.len() == 1 {
                chords += 1;
                if chords == 1 {
                    // Model 11 minutes of 16 ms UI polling, no wall-clock sleep.
                    for _ in 0..41_250 {
                        let view = black_box(&g);
                        assert_eq!(view.frame(end), frame);
                        assert_eq!(view.counts(), (hits, total, extra));
                        assert_eq!(view.progress(), (i, steps));
                    }
                }
                g.release();
                assert!((36..=96).all(|p| !g.held().contains(p)));
                assert!(!g.up(p));
                assert!(!g.down(p, true));
                assert!(
                    g.chord()
                        .eq(notes.iter().map(|&k| (k, accepted.contains(&k))))
                );
                assert!(g.down(p, false)); // fresh re-strike, no double credit
                assert_eq!(g.counts(), (hits, total, extra));
            }
            assert_eq!(g.frame(end), frame);
            assert_eq!(g.progress(), (i, steps));
            assert!(
                g.chord()
                    .eq(notes.iter().map(|&k| (k, accepted.contains(&k))))
            );
        }
        assert_eq!(g.progress(), (i + 1, steps));
        for &p in held.values() {
            up(&mut g, p);
        }
        assert!((36..=96).all(|p| !g.held().contains(p)));
    }
    assert!(chords > 0 && g.done());
    assert_eq!(g.frame(end), end);
    assert!(!g.down(60, false));
    assert_eq!(g.counts(), (total, total, extra));
    g.restart();
    assert_eq!(g.progress(), (0, steps));
    assert_eq!(g.counts(), (0, total, 0));
    assert!(
        g.chord().eq(score
            .first_key_value()
            .unwrap()
            .1
            .iter()
            .map(|&p| (p, false)))
    );
    println!(
        "{id},{m:?},{steps},{},{hits},{chords},{peak},{mixed},{shared},{paired},{shifted},{extra}",
        s.notes.len()
    );
}
fn main() {
    let folder = PathBuf::from(std::env::args_os().nth(1).expect("playlist directory"));
    println!(
        "id,layout,steps,attacks,hits,chords_paused,peak,mixed_shift,shared_scan_chords,shared_scan_pairs,shifted_hits,extras"
    );
    let manifest = include_str!("../M1-sheets/catalog.csv");
    assert_eq!(manifest.lines().count(), 129);
    for row in manifest.lines().skip(1) {
        let mut fields = row.split(',');
        let id = fields.next().unwrap();
        let digest = fields.next().unwrap();
        let bytes = std::fs::read(folder.join(format!("{id}-{digest}.txt"))).unwrap();
        assert_eq!(
            sha256(&bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
            digest
        );
        let doc = Project::open(&bytes).unwrap();
        for m in [Mapping::Virtual, Mapping::Studio] {
            replay(id, &doc, m);
        }
    }
}
