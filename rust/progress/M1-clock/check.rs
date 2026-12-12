//! Verify the actual two Studio mappings on the same 98 Full MIDI streams
//! as M1.24. Extract and build through the accompanying check.py.
#[path = "../../crates/neon/src/keys.rs"]
#[allow(dead_code)]
mod keys;
use keys::Mapping;
use pianino_assist::majestic::{Tempo, prepare};
use pianino_midi::{
    Project,
    legacy_stream::{Stream, encode_tracks, uses_archive_clock},
};
use std::{fs, io::Write, path::PathBuf};

#[test]
fn full_midi_layers() {
    let dir = PathBuf::from(std::env::var_os("PIANINO_NUMBERED_INPUT").unwrap());
    let mut rows = fs::File::create(dir.join("clock.csv")).unwrap();
    writeln!(rows,"sample,arrangement,mapping,attacks,prepared,automatic,original_tempo_fits,exportable,tempo_percent,restored,repeated_bytes_equal").unwrap();
    let mut docs = 0;
    let mut trials = 0;
    let mut playable = 0;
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
                let initial = prepare(&part, &map, Tempo::Keep).unwrap();
                let fits = initial.report.playable();
                let r = if fits {
                    initial
                } else {
                    assert!(initial.midi().is_err());
                    prepare(&part, &map, Tempo::AllowSlower).unwrap()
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
                let mut restored = 0;
                let mut same = false;
                if r.report.playable() {
                    playable += 1;
                    let out = r.midi().unwrap();
                    assert!(out.windows(7).any(|v| v == b"\x7dPNMS02"));
                    let copy = Project::new(out).unwrap();
                    let again = prepare(&copy, &map, Tempo::Keep).unwrap();
                    restored = again.report.restored;
                    assert_eq!(restored, r.report.added, "{i} {mode} {layout:?}");
                    same = again.midi() == Ok(out);
                    exact += usize::from(same);
                } else {
                    assert!(r.midi().is_err());
                }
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
    println!(
        "documents={docs}, trials={trials}, playable={playable}, byte-identical={exact}, generated={repeats}"
    );
    assert_eq!(playable, exact);
}
