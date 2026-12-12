//! Golden bytes generated outside Cargo with the 3.18.7 reference writers.
//! midi_writer.py     c012060ddaf20ba74f40226b2564be3ee4865d60c25b21f8425777098b5cfdfd
//! dettato_worker.py  cfa1c74aeff03a908c2c281fc5054041a5994d07221a199e98ece319ccb26473
//! No interpreter, model, device or writable test directory required.
use pianino_midi::{parse, project_file::sha256};
use pianino_recognition::{
    Note,
    writer::{InstrumentNote, basic, dettato},
};
use std::fmt::Write;

fn golden(bytes: &[u8], expected: &str) {
    let mut actual = String::new();
    for b in sha256(bytes) {
        write!(actual, "{b:02x}").unwrap();
    }
    assert_eq!(actual, expected);
}

fn note(start: f64, end: f64, pitch: u8, velocity: u8) -> Note {
    Note {
        start: start / 9600.,
        end: end / 9600.,
        pitch,
        velocity,
    }
}

fn instrument(program: u8, note: Note) -> InstrumentNote<'static> {
    InstrumentNote {
        program,
        note,
        drum: false,
        name: None,
    }
}

#[test]
fn existing_model_outputs_round_trip_exactly_without_touching_the_files() {
    for (bytes, duration) in [
        (
            include_bytes!("../../../fixtures/basic-pitch.mid").as_slice(),
            10.0,
        ),
        (
            include_bytes!("../../../fixtures/dettato.mid").as_slice(),
            8.0,
        ),
    ] {
        let song = parse(bytes).unwrap();
        let notes: Vec<_> = song
            .notes
            .iter()
            .map(|n| note(n.start_tick as f64, n.end_tick as f64, n.pitch, n.velocity))
            .collect();
        let encoded = if song.format == 0 {
            basic(&notes, duration).unwrap()
        } else {
            let oboe: Vec<_> = notes
                .iter()
                .map(|&n| InstrumentNote {
                    name: Some("oboe"),
                    ..instrument(68, n)
                })
                .collect();
            dettato(&oboe, duration).unwrap().transcription
        };
        assert_eq!(encoded, bytes);
    }
}

#[test]
fn smf0_ties_minimum_tick_stable_events_and_four_byte_silence() {
    // 10.5/9600 rounds slightly high in binary64. The two exact half ties
    // 11.5 and 12.5 must both become tick 12. At that tick release comes first.
    let notes = [
        note(10.5, 11.5, 60, 81),
        note(12.5, 12.6, 60, 80),
        note(10.5, 11.5, 59, 127),
        note(10.5, 11.5, 60, 1),
        note(127., 128., 127, 127),
        note(16512., 16513., 0, 1),
    ];
    let bytes = basic(&notes, 1800.).unwrap();
    golden(
        &bytes,
        "82e59a3b2ede5ed54f760280ee7a297e7d52e16c34a66755154f635efc691aca",
    );
    let song = parse(&bytes).unwrap();
    assert_eq!((song.format, song.track_count, song.ppq), (0, 1, 4800));
    assert_eq!(song.tempo_map.changes().collect::<Vec<_>>(), [(0, 500_000)]);
    assert_eq!(song.duration_ticks, 17_280_000);
    assert_eq!(song.duration_us, 1_800_000_000);
    assert_eq!(song.notes[1].velocity, 1);
    assert_eq!(song.notes[2].end_tick, 12);
    assert_eq!(song.notes[3].start_tick, 12);
    assert_eq!(song.notes[3].end_tick, 13);
}

#[test]
fn smf1_second_port_preserves_full_tracks_and_only_piano_unions_overlaps() {
    let mut rows: Vec<_> = (0..16)
        .rev()
        .map(|p| {
            let start = f64::from(p) * 10.;
            instrument(p, note(start, start + 7., 60 + p, 80 + p))
        })
        .collect();
    rows.extend([
        instrument(0, note(3., 15., 60, 92)),
        instrument(15, note(14., 21., 60, 105)),
        instrument(8, note(21., 28., 60, 21)),
        InstrumentNote {
            drum: true,
            name: Some("Ударные"),
            ..instrument(117, note(0., 15., 38, 81))
        },
        InstrumentNote {
            drum: true,
            ..instrument(48, note(15., 20., 38, 90))
        },
    ]);
    let snapshot = rows.clone();
    let out = dettato(&rows, 2.).unwrap();
    assert_eq!(out.channel_masks, [0xffff, 1]);
    assert_eq!((out.melodic_notes, out.merged_unisons), (19, 2));
    golden(
        &out.transcription,
        "560e1d46ac5882c226b9c29101faf3c7a25e89be2f7f5c79284a5a24d1b5e4d9",
    );
    golden(
        out.studio.as_deref().unwrap(),
        "f0845cb5be53f80bfec1bbf178c7334a1a765f414378e0c78696bc4f1998c53c",
    );
    let full = parse(&out.transcription).unwrap();
    assert_eq!(
        (full.format, full.track_count, full.notes.len()),
        (1, 18, 21)
    );
    assert_eq!(
        full.notes
            .iter()
            .filter(|n| n.port == 1 && n.channel == 0)
            .count(),
        2
    );
    let piano = out.studio_song().unwrap().unwrap();
    assert_eq!((piano.notes.len(), piano.duration_ticks), (17, 19_200));
    assert!(piano.notes.iter().all(|n| n.port == 0 && n.channel == 0));
    let unison: Vec<_> = piano
        .notes
        .iter()
        .filter(|n| n.pitch == 60)
        .map(|n| (n.start_tick, n.end_tick, n.velocity))
        .collect();
    assert_eq!(unison, [(0, 21, 105), (21, 28, 21)]);
    assert_eq!(rows, snapshot);
}

#[test]
fn drum_only_still_exports_and_fifteen_melodic_programs_fit_one_port() {
    let mut rows = vec![
        InstrumentNote {
            drum: true,
            ..instrument(127, note(0., 15., 38, 81))
        },
        InstrumentNote {
            drum: true,
            ..instrument(0, note(15., 20., 38, 90))
        },
    ];
    let out = dettato(&rows, 2.).unwrap();
    golden(
        &out.transcription,
        "8e374c3e694e3e4ce1827ed14f6ff92b17a4bc6a4417ad918c00067156de6670",
    );
    assert_eq!(out.channel_masks, [1 << 9]);
    assert!(out.studio.is_none() && out.studio_song().unwrap().is_none());
    assert_eq!(parse(&out.transcription).unwrap().notes.len(), 2);
    rows.extend((0..15).map(|p| instrument(p, note(0., 127., p, 81))));
    let out = dettato(&rows, 2.).unwrap();
    assert!(out.studio.is_none());
    assert_eq!(out.channel_masks, [0xffff]);
    assert_eq!(out.studio_song().unwrap().unwrap().notes.len(), 15);
    assert_eq!(parse(&out.transcription).unwrap().notes.len(), 17);
}

#[test]
fn full_gm_range_and_byte_limited_track_names() {
    let mut rows: Vec<_> = (0..128)
        .rev()
        .map(|p| instrument(p, note(0., 127.5, p, p % 127 + 1)))
        .collect();
    rows.push(InstrumentNote {
        drum: true,
        ..instrument(0, note(0., 55., 36, 85))
    });
    let out = dettato(&rows, 1800.).unwrap();
    golden(
        &out.transcription,
        "8c235d856c5d780dc3449de4c9411a6066742bfc7b3d4aa6cfdd0fd95d22e1f6",
    );
    let song = parse(&out.transcription).unwrap();
    assert_eq!(song.track_count, 130);
    assert_eq!(
        out.channel_masks,
        [
            0xffff, 0xfdff, 0xfdff, 0xfdff, 0xfdff, 0xfdff, 0xfdff, 0xfdff, 0xff
        ]
    );
    assert!(
        song.notes
            .iter()
            .any(|n| (n.port, n.channel, n.pitch) == (8, 7, 127))
    );
    let label = format!("a{}", "ж".repeat(130));
    let row = InstrumentNote {
        name: Some(&label),
        ..instrument(127, note(0., 127.5, 0, 127))
    };
    let out = dettato(&[row], 2.).unwrap();
    golden(
        &out.transcription,
        "5d920a4656ef5b984ffa8fc8117ea02c270ad73f6895fc9813cd94767f73da85",
    );
}

#[test]
fn empty_silence_invalid_notes_duration_limits_and_final_subtick() {
    assert_eq!(
        parse(&basic(&[], 2.).unwrap()).unwrap().duration_ticks,
        19200
    );
    assert!(dettato(&[], 2.).unwrap().studio_song().unwrap().is_none());
    let n = note(0., 1., 60, 80);
    for bad in [f64::NAN, f64::INFINITY, -0.1, 1800.01] {
        assert!(basic(&[n], bad).is_err());
        assert!(dettato(&[instrument(0, n)], bad).is_err());
    }
    for bad in [
        Note {
            start: f64::NAN,
            ..n
        },
        Note {
            end: f64::INFINITY,
            ..n
        },
        Note { start: -1., ..n },
        Note { end: 0., ..n },
        Note { pitch: 128, ..n },
        Note { velocity: 0, ..n },
        Note { velocity: 128, ..n },
    ] {
        assert!(basic(&[bad], 1.).is_err());
        assert!(dettato(&[instrument(0, bad)], 1.).is_err());
    }
    assert!(dettato(&[instrument(128, n)], 1.).is_err());
    assert!(dettato(&[instrument(0, n)], 0.).is_err());
    let tiny = note(9599.9, 9600., 60, 80);
    assert!(dettato(&[instrument(0, tiny)], 1.).is_err());
    assert_eq!(
        parse(&basic(&[tiny], 1.).unwrap()).unwrap().duration_ticks,
        9601
    );
    assert!(basic(&vec![n; 100_001], 1.).is_err());
    assert!(dettato(&vec![instrument(1, n); 200_001], 1.).is_err());
}

#[test]
fn full_note_limits_at_thirty_minutes_match_reference_and_import() {
    // Synthetic model outputs. This measures MIDI handling, not inference.
    let rows = |count: u32, stride: u32, length: u32| {
        (0..count).map(move |i| {
            let start = i * stride;
            note(
                f64::from(start),
                f64::from(start + length),
                (i % 128) as u8,
                (i % 127 + 1) as u8,
            )
        })
    };
    let basic_notes = rows(100_000, 160, 157).collect::<Vec<_>>();
    let bytes = basic(&basic_notes, 1800.).unwrap();
    golden(
        &bytes,
        "946c4f6ac8c8f6eee517ef1d9774a81a25f65be6826bece4af0348d80a4218eb",
    );
    assert_eq!(parse(&bytes).unwrap().notes.len(), 100_000);
    let tracks = rows(200_000, 80, 79)
        .map(|n| instrument(n.pitch % 16, n))
        .collect::<Vec<_>>();
    let out = dettato(&tracks, 1800.).unwrap();
    golden(
        &out.transcription,
        "e1d0dba23944b87222428331ca17e8f976baadc3d6db09261f9484d2ff519bb4",
    );
    golden(
        out.studio.as_deref().unwrap(),
        "bfbd22aeab48c6872017d2a61c36c81466d6fe99c5fd20d8ae54b5a7440a2eba",
    );
    assert_eq!(out.merged_unisons, 0);
    assert_eq!(parse(&out.transcription).unwrap().notes.len(), 200_000);
    let piano = out.studio_song().unwrap().unwrap();
    assert_eq!(piano.notes.len(), 200_000);
    assert_eq!(piano.duration_us, 1_800_000_000);
}
