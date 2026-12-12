use pianino_midi::{
    Edit, Project,
    legacy_stream::uses_archive_clock,
    notation::{MAX_BYTES, compact_text, compile, project_text},
};

fn pitches(text: &str) -> Vec<u8> {
    compile(text)
        .unwrap()
        .song()
        .notes
        .iter()
        .map(|n| n.pitch)
        .collect()
}

#[test]
fn virtual_piano_alphabet_uses_the_existing_song_document_layout() {
    assert_eq!(
        pitches("1234567890"),
        [36, 38, 40, 41, 43, 45, 47, 48, 50, 52]
    );
    assert_eq!(
        pitches("!\"#¤%&/()="),
        [37, 39, 41, 42, 44, 46, 48, 49, 51, 53]
    );
    assert_eq!(pitches("@$^*"), pitches("\"¤&("));
    assert_eq!(pitches("qQ mMN"), [53, 54, 96, 96, 96]);
    assert_eq!(pitches("~~~1 ~1 +m"), [0, 24, 108]);
    let all = Project::new(include_bytes!("../../../fixtures/t10-wide.mid")).unwrap();
    let text = project_text(&all).unwrap();
    assert_eq!(pitches(&text), (36..=96).collect::<Vec<u8>>());
    assert!(compile("+++m").is_err());
    assert!(compile("~~~~1").is_err());
}

#[test]
fn spaces_line_breaks_and_comments_never_advance_the_clock() {
    let text = "\u{feff}q [w\n e] ; аккорд 🎵\r\n {r-t}\r|<bpm=60>y -<12.5> u";
    let p = compile(text).unwrap();
    assert!(uses_archive_clock(&p));
    assert_eq!(
        p.song()
            .notes
            .iter()
            .map(|n| n.start_us)
            .collect::<Vec<_>>(),
        [0, 250_000, 250_000, 500_000, 750_000, 875_000, 1_387_500]
    );
    assert_eq!(p.song().duration_us, 1_887_500);
    assert_eq!(p.song().notes[0].end_us, 200_000);
    assert_eq!(p.song().notes[3].end_us, 600_000);
    assert!(p.song().notes.iter().all(|n| n.velocity == 100));
    assert_eq!(
        p.bytes(),
        compile("q[we]{r-t}<bpm=60>y-<12.5>u").unwrap().bytes()
    );
}

#[test]
fn exact_holds_velocity_leading_and_trailing_silence_survive_nested_unisons() {
    let p = compile("-<0.24>[qq]<45.26,900,127;501,1> q<30.5,93,53> q<1000,25>").unwrap();
    let n = &p.song().notes;
    assert_eq!(
        n.iter()
            .map(|n| (n.start_us, n.end_us, n.velocity))
            .collect::<Vec<_>>(),
        [
            (240, 900_240, 127),
            (240, 501_240, 1),
            (45_500, 138_500, 53),
            (76_000, 101_000, 100)
        ]
    );
    assert_eq!(p.song().duration_us, 1_076_000);
    assert_eq!(p.catalog().unwrap().voices.len(), 1);
    let text = project_text(&p).unwrap();
    assert_eq!(compile(&text).unwrap().bytes(), p.bytes());
    let dense = compile(&format!("[{}]", "q".repeat(15))).unwrap();
    assert!(dense.song().notes.iter().all(|n| n.channel != 9));
    assert_eq!(dense.song().notes.len(), 15);
    let e = compile(&format!("[{}]", "q".repeat(16))).unwrap_err();
    assert_eq!((e.start, e.end), (16, 17));
    assert!(e.message.contains("15"));
}

#[test]
fn projection_uses_current_edits_and_keeps_the_midi_archive_untouched() {
    let original = include_bytes!("../../../fixtures/t08-majestic.mid");
    let mut p = Project::new(original).unwrap();
    let i = p.song().notes.iter().position(|n| n.channel != 9).unwrap();
    let id = p.ids()[i];
    p.set(&[(
        id,
        Edit {
            velocity: Some(87),
            ..Edit::default()
        },
    )])
    .unwrap();
    let text = project_text(&p).unwrap();
    assert!(text.contains("Ударные"));
    let projected = compile(&text).unwrap();
    let source: Vec<_> = p.song().notes.iter().filter(|n| n.channel != 9).collect();
    assert_eq!(projected.song().notes.len(), source.len());
    for (a, b) in source.iter().zip(&projected.song().notes) {
        assert_eq!(
            (a.pitch, a.velocity, a.start_us, a.end_us),
            (b.pitch, b.velocity, b.start_us, b.end_us)
        );
    }
    let short = compile(&compact_text(&p).unwrap()).unwrap();
    assert!(short.song().notes.iter().all(|n| n.velocity == 100));
    assert!(
        short
            .song()
            .notes
            .iter()
            .zip(&projected.song().notes)
            .all(|(a, b)| (a.pitch, a.start_us) == (b.pitch, b.start_us))
    );
    assert_eq!(p.bytes(), original);
    assert!(p.can_undo());
}

#[test]
fn malformed_drafts_report_utf8_byte_ranges_across_mixed_line_endings() {
    let prefix = "; Текст 👩‍🎤\r\nq\r; e\u{301}\n";
    for (bad, part) in [
        ("[q", "["),
        ("q] ", "]"),
        ("{q", "{"),
        ("q}", "}"),
        ("[q[e]]", "["),
        ("[]", "[]"),
        ("[q-e]", "-"),
        ("q🎵", "🎵"),
        ("qю", "ю"),
        ("<bpm=1001>q", "1001"),
        ("<bpm=-2>", "-2"),
        ("q<0.001>", "0.001"),
        ("q<1.1234>", "1.1234"),
        ("q<250,80,128>", "128"),
        ("q<250,80,0>", "0"),
        ("q<250", "<"),
        ("q<0>", "0"),
        ("q<500,18446744073709551615>", "18446744073709551615"),
    ] {
        let text = format!("{prefix}{bad}");
        let error = compile(&text).unwrap_err();
        assert_eq!(&text[error.start..error.end], part, "{bad}");
        assert!(error.message.contains("Строка 4"), "{error:?}");
    }
    for bad in [
        "",
        "; только текст",
        "----",
        "q<250,1,90;2,90>",
        "[qwe]<15,1;2>",
        "-<250,90>q",
        "<bpm=0>q",
        "-<86400000>q",
        "[q]{[w]",
    ] {
        assert!(compile(bad).is_err(), "{bad}");
    }
    let mut huge = " ".repeat(MAX_BYTES - 1);
    huge.push('🎵');
    let e = compile(&huge).unwrap_err();
    assert_eq!(&huge[e.start..e.end], "🎵");
}

#[test]
fn long_text_preserves_a_rational_beat_and_locates_the_last_error() {
    let n = 100_000;
    let mut text = format!("<bpm=137>{}", "q".repeat(n));
    let p = compile(&text).unwrap();
    assert_eq!(p.song().notes.len(), n);
    let last = &p.song().notes[n - 1];
    let expected = 30_000_000. * (n - 1) as f64 / 137.;
    assert!((last.start_us as f64 - expected).abs() <= 10.);
    let start = text.len();
    text.push_str("[qe");
    let error = compile(&text).unwrap_err();
    assert_eq!((error.start, error.end), (start, start + 1));
}
