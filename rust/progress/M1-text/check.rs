//! Called by check.py. Only the temporary directory is writable.
use pianino_midi::{
    Project,
    legacy_stream::{self, Stream, uses_archive_clock},
    notation::{MAX_BYTES, compact_text, compile, project_text},
    project_file::{
        decode_layers, encode_layers, save_layers, sha256,
        writing::{self, Draft},
    },
};
use std::{env, fs, io::Write, path::Path, time::Instant};

const MIDI: [&str; 9] = [
    "basic-pitch",
    "dettato",
    "neon-etude",
    "p06-dusk",
    "p06-transcribed",
    "t08-dense",
    "t08-majestic",
    "t10-chords",
    "t10-wide",
];

fn hash(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut output = String::with_capacity(64);
    for b in sha256(bytes) {
        write!(output, "{b:02x}").unwrap();
    }
    output
}

fn check(work: &Path, out: &mut fs::File, kind: &str, id: &str, p: Project) {
    let synthetic = kind == "stress";
    let original = p.bytes().to_vec();
    let timer = Instant::now();
    let text = project_text(&p).unwrap();
    let q = compile(&text).unwrap();
    if synthetic {
        eprintln!("100k projection + compile: {:?}", timer.elapsed());
    }
    assert!(uses_archive_clock(&q));
    let melodic: Vec<_> = p.song().notes.iter().filter(|n| n.channel != 9).collect();
    let drums = p.song().notes.len() - melodic.len();
    let (mut rounded, mut extended, mut worst) = (0, 0, 0);
    assert_eq!(melodic.len(), q.song().notes.len(), "{id}");
    for (a, b) in melodic.iter().zip(&q.song().notes) {
        let error = a
            .start_us
            .abs_diff(b.start_us)
            .max(a.end_us.abs_diff(b.end_us));
        worst = worst.max(error);
        rounded += usize::from(error != 0);
        extended += usize::from(!(36..=96).contains(&a.pitch));
        assert_eq!((a.pitch, a.velocity), (b.pitch, b.velocity), "{id}");
        assert!(b.channel != 9 && b.end_us > b.start_us);
        for (from, to) in [(a.start_us, b.start_us), (a.end_us, b.end_us)] {
            assert_eq!((from + 10) / 20 * 20, to, "{id}");
        }
    }
    assert!(worst <= 10);
    if kind == "sheet" {
        assert_eq!(worst, 0);
    }
    assert_eq!(
        (p.song().duration_us + 10) / 20 * 20,
        q.song().duration_us,
        "{id}"
    );
    assert_eq!(
        compile(&project_text(&q).unwrap()).unwrap().bytes(),
        q.bytes(),
        "{id}"
    );

    let compact = compact_text(&p).unwrap();
    let short = compile(&compact).unwrap();
    assert_eq!(short.song().notes.len(), melodic.len());
    for (a, b) in q.song().notes.iter().zip(&short.song().notes) {
        assert_eq!((a.pitch, a.start_us), (b.pitch, b.start_us), "{id}");
        assert_eq!(b.velocity, 100);
    }
    drop(short);

    // Save both the intact input and the generated piano performance.
    // The corpus has MidiEvents in 98 sheets and no SourceData records.
    let midi_events = legacy_stream::count(&p, Stream::MidiEvents);
    assert_eq!(legacy_stream::count(&p, Stream::SourceData), 0);
    let layer = (midi_events != 0).then(|| {
        Project::new(&legacy_stream::encode_tracks(&p, Stream::MidiEvents).unwrap()).unwrap()
    });
    let name = if kind == "sheet" {
        "Song.autoplay"
    } else {
        "Song.mid"
    };
    let source = encode_layers(&p, [layer.as_ref(), None], 0, name).unwrap();
    let active = encode_layers(&q, [None, None], 0, name).unwrap();
    let mut broken = format!("{text}\r\n; Привет 👩‍🎤 е\u{301}\n[qe");
    let open = broken.len() - 3;
    if synthetic {
        broken.push_str(&" ".repeat(MAX_BYTES - broken.len()));
    }
    let err = compile(&broken).unwrap_err();
    assert_eq!((err.start, err.end), (open, open + 1));
    let draft = Draft {
        anchor: broken.len(),
        caret: text.len(),
        top: 2,
        resume: true,
        text: broken,
    };
    let path = work.join("draft.pianino");
    let token = writing::save(&path, &source, Some(&active), &draft, None).unwrap();
    let bytes = fs::read(&path).unwrap();
    let loaded = writing::open(&bytes).unwrap().unwrap();
    assert_eq!(loaded.revision, token);
    assert_eq!(loaded.draft, draft);
    assert_eq!(loaded.source, source);
    assert_eq!(loaded.active, Some(active.as_slice()));
    let (root, extra, index) = decode_layers(loaded.source).unwrap();
    assert_eq!(root.project.bytes(), original);
    assert_eq!(p.bytes(), original);
    assert_eq!(
        extra[0].as_ref().map(Project::bytes),
        layer.as_ref().map(Project::bytes)
    );
    assert_eq!(
        decode_layers(loaded.active.unwrap())
            .unwrap()
            .0
            .project
            .bytes(),
        q.bytes()
    );
    assert_eq!(
        writing::save(
            &path,
            loaded.source,
            loaded.active,
            &loaded.draft,
            Some(loaded.revision)
        )
        .unwrap(),
        token
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    save_layers(
        &path,
        &root.project,
        [extra[0].as_ref(), extra[1].as_ref()],
        index,
        &root.name,
        Some(token),
    )
    .unwrap();
    assert_eq!(fs::read(&path).unwrap(), source);
    fs::remove_file(path).unwrap();
    writeln!(out,
        "{kind},{id},{},{},{drums},{midi_events},{rounded},{worst},{extended},{},{},{},{},{},{},{},{},{}",
        hash(&original),melodic.len(),text.len(),compact.len(),source.len(),active.len(),
        draft.text.len(),draft.anchor-draft.caret,bytes.len(),hash(&active),hash(&bytes)
    ).unwrap();
}

fn main() {
    let mut args = env::args_os().skip(1);
    let work = args.next().unwrap();
    let work = Path::new(&work);
    let fixtures = args.next().unwrap();
    let fixtures = Path::new(&fixtures);
    let mut out = fs::File::create_new(work.join("results.csv")).unwrap();
    writeln!(out,"kind,id,source_sha256,melodic,drums,midi_events,rounded,max_error_us,extended,text_bytes,compact_bytes,source_project_bytes,active_project_bytes,draft_bytes,selection_bytes,envelope_bytes,active_project_sha256,envelope_sha256").unwrap();
    if args.next().is_none() {
        for i in 1..=128 {
            let bytes = fs::read(work.join(i.to_string())).unwrap();
            check(
                work,
                &mut out,
                "sheet",
                &format!("{i:03}"),
                Project::open(&bytes).unwrap(),
            );
        }
    }
    for id in MIDI {
        let bytes = fs::read(fixtures.join(format!("{id}.mid"))).unwrap();
        check(work, &mut out, "midi", id, Project::new(&bytes).unwrap());
    }
    let raw = "q".repeat(100_000);
    let now = Instant::now();
    let p = compile(&raw).unwrap();
    eprintln!("100k compile: {:?}", now.elapsed());
    assert_eq!(p.song().notes.len(), 100_000);
    check(work, &mut out, "stress", "100k", p);
}
