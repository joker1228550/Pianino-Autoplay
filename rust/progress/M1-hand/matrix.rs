use pianino_assist::majestic::{Key, Layout, Tempo, prepare};
use pianino_midi::{Edit, Project, legacy_export, project_file};
fn review(p: &Project) -> (usize, usize, usize, Vec<u8>) {
    let keys: Layout = std::array::from_fn(|pitch| {
        (36..=96).contains(&pitch).then_some(Key {
            code: pitch as u8,
            shift: false,
        })
    });
    let r = prepare(p, &keys, Tempo::Keep).unwrap();
    (
        r.report.restored,
        r.report.added,
        r.song.notes.len(),
        r.midi().unwrap().to_vec(),
    )
}
fn main() {
    let (mut n, mut kept, mut declined, mut reimports, mut genuine) = (0, 0, 0, 0, 0);
    let out = std::path::PathBuf::from(format!("round-{}", std::process::id()));
    std::fs::create_dir(&out).unwrap();
    for f in std::fs::read_dir("matrix").unwrap() {
        let path = f.unwrap().path();
        let filename = path.file_stem().unwrap().to_str().unwrap();
        let mut split = filename.split('_');
        let version = split.next().unwrap();
        let i: usize = split.next().unwrap().parse().unwrap();
        let kind = split.next().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let mut p = Project::open(&bytes).unwrap();
        assert_eq!(legacy_export::encode(&p).unwrap(), bytes);
        let edit = match kind {
            "velocity" => Edit {
                velocity: Some(81),
                ..Edit::default()
            },
            "length" => Edit {
                length: Some(50000),
                ..Edit::default()
            },
            "timing" => Edit {
                offset: if i > 0 { 1 } else { -1 },
                ..Edit::default()
            },
            "manual" => {
                let (r, a, c, _) = review(&p);
                assert_eq!((r, a, c), (5, 1, 2));
                genuine += 1;
                Edit {
                    free: true,
                    ..Edit::default()
                }
            }
            _ => unreachable!(),
        };
        p.set(&[(p.ids()[i], edit)]).unwrap();
        let (r, a, c, midi) = review(&p);
        assert_eq!((r, a, c), (0, 0, 6));
        let project = out.join(format!("{filename}.pianino"));
        project_file::save(&project, &p, "source.autoplay", None).unwrap();
        let doc = project_file::load(&project).unwrap().project;
        assert_eq!(doc.song(), p.song());
        assert_eq!(doc.bytes(), bytes);
        assert_eq!(review(&doc).3, midi);
        let file = out.join(format!("{filename}.autoplay"));
        let written = legacy_export::save(&file, &doc);
        assert_eq!(doc.bytes(), bytes);
        n += 1;
        if version == "3.1" {
            assert!(written.unwrap_err().contains(".pianino"));
            assert!(!file.exists());
            declined += 1;
            continue;
        }
        written.unwrap();
        let delivered = std::fs::read(&file).unwrap();
        let q = Project::open(&delivered).unwrap();
        assert_eq!(q.song(), p.song());
        assert_eq!(legacy_export::encode(&q).unwrap(), delivered);
        let sustain = q.sheet().unwrap().sustain.as_ref().unwrap();
        assert!(!sustain.unmarked && sustain.spans.is_empty());
        assert_eq!(q.sheet().unwrap().events, p.sheet().unwrap().events);
        let (r, a, c, mut next) = review(&q);
        assert_eq!((r, a, c), (0, 0, 6));
        assert_eq!(next, midi);
        for _ in 0..5 {
            let p = Project::new(&next).unwrap();
            let (r, a, c, again) = review(&p);
            assert_eq!((r, a, c), (0, 0, 6));
            assert_eq!(again, next);
            next = again;
            reimports += 1;
        }
        kept += 1;
    }
    println!(
        "dir={} cases={n} genuine={genuine} kept={kept} declined={declined} midi_roundtrips={reimports}",
        out.display()
    );
}
