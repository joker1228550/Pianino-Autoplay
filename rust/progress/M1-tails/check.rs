//! Verify the actual two Studio mappings on the same 98 Full MIDI streams
//! as M1.24. Extract and build through the accompanying check.py.
#[path = "../../crates/neon/src/keys.rs"]
#[allow(dead_code)]
mod keys;
use keys::Mapping;
use pianino_assist::majestic::{Profile, Tempo, prepare, prepare_with_tails, sustain};
use pianino_midi::{
    Project,
    legacy_stream::{Stream, encode_tracks, uses_archive_clock},
};
use std::{fs, io::Write, path::PathBuf};

#[test]
fn full_midi_layers() {
    let dir = PathBuf::from(std::env::var_os("PIANINO_CHECK_DIR").unwrap());
    let mut rows = fs::File::create(dir.join("clock.csv")).unwrap();
    writeln!(rows,"sample,arrangement,mapping,attacks,prepared,automatic,original_tempo_fits,exportable,tempo_percent,restored,repeated_bytes_equal").unwrap();
    let mut docs = 0;
    let mut trials = 0;
    let mut restored_total = 0;
    let mut exact = 0;
    let mut repeats = 0;
    for i in 1..=128 {
        let root = Project::open(&fs::read(dir.join(i.to_string())).unwrap()).unwrap();
        if root.sheet().unwrap().events.is_empty() {
            continue;
        }
        docs += 1;
        let bytes = encode_tracks(&root, Stream::MidiEvents).unwrap();
        let p = Project::new(&bytes).unwrap();
        assert!(uses_archive_clock(&p));
        for mode in ["all", "melody", "light"] {
            let mut part = p.clone();
            let mut mixer = p.mix().clone();
            match mode {
                "melody" => mixer.current.melody(p.catalog().unwrap()),
                "light" => mixer.current.light = true,
                _ => (),
            }
            part.set_mix(mixer).unwrap();
            for layout in [Mapping::Studio, Mapping::Virtual] {
                let map = layout.preparation();
                let initial =
                    prepare_with_tails(&part, &map, Tempo::Keep, Profile::Preparation, Some(true))
                        .unwrap();
                let fits = initial.report.playable();
                let r = if fits {
                    initial
                } else {
                    assert!(initial.midi().is_err());
                    prepare_with_tails(
                        &part,
                        &map,
                        Tempo::AllowSlower,
                        Profile::Preparation,
                        Some(true),
                    )
                    .unwrap()
                };
                if !fits {
                    println!(
                        "retry {i} {mode} {layout:?}: speed={} playable={}",
                        r.report.speed,
                        r.report.playable()
                    );
                }
                assert_eq!(part.bytes(), bytes);
                assert_eq!(r.report.original, part.song().notes.len());
                assert!(
                    r.sources
                        .iter()
                        .flat_map(|v| v.iter())
                        .all(|&j| j < r.report.original)
                );
                trials += 1;
                repeats += r.report.added;
                let out = r
                    .midi()
                    .expect("the part should fit after selecting the tempo");
                assert!(out.windows(7).any(|v| v == b"\x7dPNMS03"));
                let copy = Project::new(out).unwrap();
                // No switch on reopen. Only the authenticated file selects tails.
                let again = prepare(&copy, &map, Tempo::Keep).unwrap();
                let restored = again.report.restored;
                assert_eq!(restored, r.report.added, "{i} {mode} {layout:?}");
                restored_total += restored;
                let same = again.midi() == Ok(out);
                assert!(same, "output changed at {i} {mode} {layout:?}");
                exact += usize::from(same);
                writeln!(
                    rows,
                    "{i},{mode},{layout:?},{},{},{},{fits},{},{},{restored},{same}",
                    r.report.original,
                    r.song.notes.len(),
                    r.report.added,
                    r.report.playable(),
                    r.report.speed
                )
                .unwrap();
            }
        }
    }
    assert_eq!((docs, trials), (98, 588));
    assert_eq!(trials, exact);
    assert_eq!(repeats, restored_total);
    println!(
        "documents={docs}, trials={trials}, byte-identical={exact}, generated={repeats}, restored={restored_total}"
    );
}

fn ms(us: u64) -> u64 {
    assert_eq!(us % 1000, 0);
    us / 1000
}

// The pinned fixture format contains no commas or quoted data in a field.
// Compare every note, allowing only the earlier release required by a
// re-strike of the same pitch in the single-channel performance MIDI.
fn check_segments(expected: &str, actual: &pianino_midi::Song) -> usize {
    let tokens = expected.split_ascii_whitespace().collect::<Vec<_>>();
    assert_eq!(tokens.len(), actual.notes.len());
    let mut next = [u64::MAX; 128];
    let mut clipped = 0;
    for (token, note) in tokens.into_iter().zip(&actual.notes).rev() {
        let (pitch, segment) = token.split_once('@').unwrap();
        let (start, length) = segment.split_once('+').unwrap();
        let start = start.parse::<u64>().unwrap();
        let stop = start + length.parse::<u64>().unwrap();
        assert_eq!(note.pitch, pitch.parse::<u8>().unwrap());
        assert_eq!(ms(note.start_us), start);
        let later = &mut next[usize::from(note.pitch)];
        assert_eq!(ms(note.end_us), stop.min(*later));
        clipped += usize::from(stop > *later);
        *later = start;
    }
    clipped
}

#[test]
fn legacy_reference() {
    let dir = PathBuf::from(std::env::var_os("PIANINO_CHECK_DIR").unwrap());
    let layout = Mapping::Virtual.preparation();
    let source = fs::read_to_string(dir.join("reference.csv")).unwrap();
    let mut rows = fs::File::create(dir.join("comparison.csv")).unwrap();
    writeln!(
        rows,
        "case,plan_times_ms,review_times_ms,clipped,midi_notes"
    )
    .unwrap();
    let mut changed = 0;
    let mut cases = 0;
    for row in source.lines().skip(1) {
        let cols = row
            .split(',')
            .map(|s| s.trim_matches('"'))
            .collect::<Vec<_>>();
        assert_eq!(cols.len(), 8);
        let case = cols[0];
        let bytes = fs::read(dir.join(format!("{case}.autoplay"))).unwrap();
        let p = Project::open(&bytes).unwrap();
        let plan = sustain::plan(&p.song().notes, &layout, None, 100, None).unwrap();
        // The legacy planner groups repeat times by originating key.
        let mut expected = cols[3]
            .split_ascii_whitespace()
            .map(|s| s.parse::<u64>().unwrap())
            .collect::<Vec<_>>();
        expected.sort_unstable();
        let direct = plan.repeats.iter().map(|r| ms(r.at_us)).collect::<Vec<_>>();
        assert_eq!(plan.repeats.len().to_string(), cols[2], "{case} plan");
        assert_eq!(direct, expected, "{case} plan");
        let review = prepare(&p, &layout, Tempo::Keep).unwrap();
        let song = Project::new(review.midi().unwrap()).unwrap();
        let times = song
            .song()
            .notes
            .iter()
            .zip(&review.generated)
            .filter(|(_, generated)| **generated)
            .map(|(n, _)| ms(n.start_us).to_string())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(review.report.added.to_string(), cols[5], "{case} review");
        assert_eq!(times, cols[6], "{case} review");
        let clipped = check_segments(cols[7], song.song());
        assert_eq!(clipped, review.report.clipped, "{case} clipping");
        let result = song
            .song()
            .notes
            .iter()
            .map(|n| {
                format!(
                    "{}@{}+{}",
                    n.pitch,
                    ms(n.start_us),
                    ms(n.end_us - n.start_us)
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        let direct = direct
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(" ");
        writeln!(rows, "{case},{direct},{times},{clipped},{result}").unwrap();
        changed += clipped;
        cases += 1;
    }
    assert_eq!((cases, changed), (27, 6));
    println!("direct plans={cases}, reviews={cases}, shortened at manual re-strikes={changed}");
}
