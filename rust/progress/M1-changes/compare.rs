use pianino_assist::majestic::{Profile, Tempo, prepare_with_profile};
use pianino_midi::{Project, project_file::sha256};
use std::collections::BTreeMap;
#[path = "../../crates/neon/src/keys.rs"]
mod keys;
fn main() {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let catalog = std::fs::read_to_string("progress/M1-sheets/catalog.csv").unwrap();
    let mut inputs = catalog.lines().skip(1);
    for (i, path) in std::env::args().skip(1).enumerate() {
        let bytes = std::fs::read(&path).unwrap();
        let expected = inputs.next().unwrap().split(',').nth(1).unwrap();
        let checksum = sha256(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        assert_eq!(checksum, expected);
        let p = Project::open(&bytes).unwrap();
        for layout in [keys::Mapping::Virtual, keys::Mapping::Studio] {
            for mode in [Profile::Preparation, Profile::Reliable] {
                for tempo in [Tempo::Keep, Tempo::AllowSlower] {
                    let r = prepare_with_profile(&p, &layout.preparation(), tempo, mode).unwrap();
                    assert_eq!(p.bytes(), bytes);
                    #[cfg(current)]
                    for j in 0..r.song.notes.len() {
                        let why = r.repeat_reason(j);
                        assert!(
                            !why.is_empty()
                                && why.chars().count() <= 68
                                && !why.contains("не найдена")
                        );
                        assert_eq!(why.contains("Автоповтор"), r.generated[j]);
                        *counts.entry(why).or_default() += 1;
                    }
                    let digest = r.midi().ok().map(sha256);
                    let data = sha256(
                        format!("{:?} {:?} {:?}", r.song.notes, r.sources, r.generated).as_bytes(),
                    );
                    println!(
                        "{i} {layout:?} {mode:?} {tempo:?} {} {:?} {digest:?} {data:?}",
                        r.report.playable(),
                        r.report
                    );
                }
            }
        }
    }
    assert!(inputs.next().is_none());
    for (k, v) in counts {
        eprintln!("{v} {k}");
    }
}
