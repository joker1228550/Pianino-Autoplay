use pianino_assist::majestic::{Tempo, prepare};
use pianino_midi::{
    Edit, Project,
    project_file::{export_original, load, save},
};
use std::{fs, path::Path};
#[allow(dead_code)]
#[path = "../../crates/neon/src/keys.rs"]
mod keys;
fn main() {
    let tmp = std::env::args().nth(2).unwrap();
    let dir = Path::new(&tmp);
    fs::create_dir_all(dir).unwrap();
    let layout = keys::Mapping::Virtual.preparation();
    let bank =
        pianino_preview::bank::Bank::decode(&fs::read(std::env::args().nth(1).unwrap()).unwrap())
            .unwrap();
    println!(
        "id,sha256,version,attacks,events,max_error_us,keep,tempo,added,merged,after_us,game_notes,second_same,project_exact"
    );
    for arg in std::env::args().skip(3) {
        let path = Path::new(&arg);
        let file = path.file_stem().unwrap().to_str().unwrap();
        let b = fs::read(path).unwrap();
        let digest = pianino_midi::project_file::sha256(&b)
            .map(|v| format!("{v:02x}"))
            .concat();
        assert_eq!(digest, &file[4..]);
        let mut p = Project::open(&b).unwrap_or_else(|e| panic!("{file}: {e}"));
        let s = p.sheet().unwrap();
        let mut delta = 0.0f64;
        assert_eq!(s.notes.len(), p.original().notes.len());
        for (n, a) in p.original().notes.iter().zip(&s.notes) {
            delta = delta
                .max((n.start_us as f64 - a.start_ms * 1000.).abs())
                .max((n.end_us as f64 - (a.start_ms + a.duration_ms) * 1000.).abs());
            assert_eq!((n.pitch, n.velocity), (a.pitch, a.velocity));
        }
        assert!(delta < 10.00001);
        pianino_preview::Preview::prepare(p.original(), &bank).unwrap();
        let (version, count, events) = (s.version, s.notes.len(), s.events.len());
        let kept = prepare(&p, &layout, Tempo::Keep).unwrap_or_else(|e| panic!("{file}: {e}"));
        let ok = kept.report.playable();
        let id = p.ids()[0];
        let v = p.song().notes[0].velocity;
        p.set(&[(
            id,
            Edit {
                velocity: Some(if v > 1 { v - 1 } else { 2 }),
                ..Edit::default()
            },
        )])
        .unwrap();
        let name = dir.join(format!("{file}.pianino"));
        save(&name, &p, "test.autoplay", None).unwrap();
        let mut q = load(&name).unwrap().project;
        assert_eq!(p.edits(), q.edits());
        assert_eq!(p.sheet(), q.sheet());
        assert_eq!(q.bytes(), b);
        q.reset().unwrap();
        assert_eq!(q.song(), p.original());
        let copy = name.with_extension("original.txt");
        export_original(&copy, &q).unwrap();
        assert_eq!(fs::read(&copy).unwrap(), b);
        fs::remove_file(name).unwrap();
        fs::remove_file(copy).unwrap();
        let game =
            prepare(&q, &layout, Tempo::AllowSlower).unwrap_or_else(|e| panic!("game {file}: {e}"));
        let r = &game.report;
        assert!(r.playable());
        let data = game.midi().unwrap();
        let again = Project::new(data).unwrap();
        pianino_preview::Preview::prepare(again.song(), &bank).unwrap();
        let second =
            prepare(&again, &layout, Tempo::Keep).unwrap_or_else(|e| panic!("second {file}: {e}"));
        let same = second.midi() == Ok(data);
        assert!(same);
        println!(
            "{},{},{version},{count},{events},{delta:.4},{ok},{},{},{},{},{},{same},true",
            &file[..3],
            &file[4..],
            r.speed,
            r.added,
            r.merged,
            r.after.late_us,
            game.song.notes.len()
        );
    }
}
