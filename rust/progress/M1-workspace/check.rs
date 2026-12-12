//! M1.27 legacy preset verification. Do not treat keyboard events as the unshifted stream.
//! Compile using check.py, no new dependency or runtime file for Neon.
use pianino_assist::majestic::{Key, Tempo, prepare};
use pianino_midi::{
    Project,
    legacy_stream::{Stream, encode_tracks},
    mix::Mix,
    project_file::{decode_layers, save_layers},
};
use std::{fs, path::PathBuf};

fn list(s: &str) -> Vec<u8> {
    s.split_whitespace().map(|p| p.parse().unwrap()).collect()
}
fn main() {
    let reference = include_str!("reference.csv");
    let folder = PathBuf::from(std::env::args_os().nth(1).unwrap());
    let keys = std::array::from_fn(|i| {
        (36..=96).contains(&i).then_some(Key {
            code: i as u8,
            shift: false,
        })
    });
    let mut total = 0;
    for name in ["t05-streams", "t05-profile"] {
        let raw = fs::read(folder.join(format!("{name}.autoplay"))).unwrap();
        let root = Project::open(&raw).unwrap();
        let ws = root.sheet().unwrap().workspace.as_ref().unwrap();
        let midi = Project::new(&encode_tracks(&root, Stream::MidiEvents).unwrap()).unwrap();
        let archive = encode_tracks(&root, Stream::SourceData).unwrap();
        let mut p = Project::new(&archive).unwrap();
        let preset = &ws.track_presets[0];
        assert_eq!(preset.name, "Октавой ниже");
        assert_eq!(ws.bookmarks[0].name, "Вступление");
        assert_eq!(p.original().notes.len(), 24);
        let saved = Mix::from_workspace(p.catalog().unwrap(), &preset.tracks).unwrap();
        let mut blocked = preset.tracks.clone();
        blocked[0].enabled = false;
        assert!(Mix::from_workspace(p.catalog().unwrap(), &blocked).is_err());
        blocked[0].enabled = true;
        blocked[0].id = 9999;
        assert!(Mix::from_workspace(p.catalog().unwrap(), &blocked).is_err());
        let file = folder.join(format!("{name}.pianino"));
        let mut digest = None;
        for line in reference.lines().skip(1) {
            let f = line.split(',').collect::<Vec<_>>();
            if f[0] != name {
                continue;
            }
            let shift = f[1].parse::<i8>().unwrap();
            assert_eq!(f[1], f[3]);
            let mut tracks = preset.tracks.clone();
            tracks[0].octave_offset = shift;
            let mut plan = p.mix().clone();
            plan.current = Mix::from_workspace(p.catalog().unwrap(), &tracks).unwrap();
            if shift == -1 {
                assert_eq!(plan.current, saved);
            }
            assert_eq!(p.set_mix(plan).unwrap(), f[2] == "1");
            let original = p
                .original()
                .notes
                .iter()
                .map(|n| n.pitch)
                .collect::<Vec<_>>();
            assert_eq!(original, list(f[7]));
            let r = prepare(&p, &keys, Tempo::Keep).unwrap();
            // ApplyTracks returns the keyboard projection before Majestic
            // generates repeated attacks for sustained notes. Compare both
            // the projection and all authored attacks after preparation.
            let grouped =
                pianino_assist::majestic::projection::group_only(p.song(), &keys, 100).unwrap();
            let playing = grouped.notes.iter().map(|n| n.pitch).collect::<Vec<_>>();
            let authored = r
                .song
                .notes
                .iter()
                .zip(&r.generated)
                .filter_map(|(n, &extra)| (!extra).then_some(n.pitch))
                .collect::<Vec<_>>();
            println!(
                "{name} {shift} {} {} {} {}",
                playing.len(),
                r.report.added,
                playing == list(f[8]),
                playing == authored
            );
            assert_eq!(authored, playing);
            assert_eq!(playing, list(f[8]), "{name}, shift={shift}");
            let hash = save_layers(&file, &root, [Some(&midi), Some(&p)], 2, name, digest).unwrap();
            if f[2] != "1" {
                assert_eq!(digest, Some(hash))
            }
            digest = Some(hash);
            let (loaded, [events, layer], active) =
                decode_layers(&fs::read(&file).unwrap()).unwrap();
            assert_eq!(loaded.project.bytes(), raw);
            assert_eq!(events.unwrap().bytes(), midi.bytes());
            assert_eq!(active, 2);
            let state = loaded.project.sheet().unwrap().workspace.as_ref().unwrap();
            assert_eq!(state, ws);
            for (ms, reference) in [
                state.range_start_ms,
                state.range_end_ms,
                state.bookmarks[0].position_ms,
            ]
            .into_iter()
            .zip(&f[4..7])
            {
                assert_eq!(
                    (ms * 1000.).round() as u64,
                    reference.parse::<u64>().unwrap()
                );
            }
            p = layer.unwrap();
            assert_eq!(p.bytes(), archive);
            total += 1;
        }
    }
    assert_eq!(total, 42);
    println!("{total} reference projections and layered project round trips match");

    // All combinations of the two octaves, including each solo voice.

    let root = Project::open(&fs::read(folder.join("two.autoplay")).unwrap()).unwrap();
    let ws = root.sheet().unwrap().workspace.as_ref().unwrap();
    let archive = encode_tracks(&root, Stream::SourceData).unwrap();
    let mut p = Project::new(&archive).unwrap();
    let mut passed = 0;
    for line in include_str!("two.csv").lines().skip(1) {
        let f = line.split(',').collect::<Vec<_>>();
        let mut tracks = ws.track_presets[0].tracks.clone();
        for row in &mut tracks {
            let octave = f[usize::from(row.id == 13)].parse::<i8>().unwrap();
            row.enabled = octave != 4;
            row.octave_offset = if row.enabled { octave } else { 0 };
        }
        let mut plan = p.mix().clone();
        plan.current = Mix::from_workspace(p.catalog().unwrap(), &tracks).unwrap();
        p.set_mix(plan).unwrap();
        let grouped =
            pianino_assist::majestic::projection::group_only(p.song(), &keys, 100).unwrap();
        let playing = grouped.notes.iter().map(|n| n.pitch).collect::<Vec<_>>();
        assert_eq!(playing, list(f[2]), "Two-track preset {line}");
        assert_eq!(p.bytes(), archive);
        passed += 1;
    }
    assert_eq!(passed, 63);
    println!("{passed} two-track and solo projections match");
}
