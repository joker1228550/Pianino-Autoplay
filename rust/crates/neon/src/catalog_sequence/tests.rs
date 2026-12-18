use super::*;

fn varint(mut value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while value >= 128 {
        out.push((value as u8 & 127) | 128);
        value >>= 7;
    }
    out.push(value as u8);
    out
}
fn int(field: u32, value: i32) -> Vec<u8> {
    [varint(u64::from(field) << 3), varint(value as i64 as u64)].concat()
}
fn float(field: u32, value: f32) -> Vec<u8> {
    [
        varint((u64::from(field) << 3) | 5),
        value.to_le_bytes().to_vec(),
    ]
    .concat()
}
fn message(field: u32, data: Vec<u8>) -> Vec<u8> {
    [
        varint((u64::from(field) << 3) | 2),
        varint(data.len() as u64),
        data,
    ]
    .concat()
}
fn note(pitch: i32, time: f32, length: f32, instrument: i32, volume: f32) -> Vec<u8> {
    message(
        2,
        [
            int(1, pitch),
            float(2, time),
            float(3, length),
            int(4, instrument),
            float(5, volume),
        ]
        .concat(),
    )
}
fn marker(time: f32, setting: i32, instrument: i32, value: f32, blend: bool) -> Vec<u8> {
    message(
        3,
        [
            float(1, time),
            int(2, setting),
            int(3, instrument),
            float(4, value),
            int(5, i32::from(blend)),
        ]
        .concat(),
    )
}
fn sequence(bpm: i32, fields: impl IntoIterator<Item = Vec<u8>>) -> Arc<[u8]> {
    let mut bytes = message(1, int(1, bpm));
    for field in fields {
        bytes.extend(field);
    }
    bytes.into()
}
fn read(bytes: Arc<[u8]>) -> Result<Sequence, Error> {
    decode(bytes, &AtomicBool::new(false))
}
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-10, "{a:?} != {b:?}");
}

#[test]
fn official_regression_clock_and_verbatim_source() {
    // The basic fixture and its four expected times come from the pinned
    // .NET regression source, not from the Rust implementation.
    let source = sequence(120, [note(48, 0., 1., 0, 1.), note(60, 4., 2., 1, 1.)]);
    let parsed = read(Arc::clone(&source)).unwrap();
    assert!(Arc::ptr_eq(&source, &parsed.original));
    assert_eq!(parsed.base_bpm, 120);
    assert_eq!(
        parsed.notes,
        [
            Note {
                start_ms: 0.,
                duration_ms: 125.,
                pitch: 48,
                velocity: 100,
                source_index: 0,
                instrument: 0
            },
            Note {
                start_ms: 500.,
                duration_ms: 250.,
                pitch: 60,
                velocity: 100,
                source_index: 1,
                instrument: 1
            },
        ]
    );
    assert_eq!(
        parsed.events,
        [
            Event {
                time_ms: 0.,
                status: 0x90,
                data1: 48,
                data2: 100
            },
            Event {
                time_ms: 125.,
                status: 0x80,
                data1: 48,
                data2: 0
            },
            Event {
                time_ms: 500.,
                status: 0x90,
                data1: 60,
                data2: 100
            },
            Event {
                time_ms: 750.,
                status: 0x80,
                data1: 60,
                data2: 0
            },
        ]
    );
    assert_eq!(parsed.duration_ms, 750.);
    assert_eq!(parsed.stats.source_notes, 2);
    assert_eq!(
        parsed.stats.warnings(),
        [Warning::TempoMap { melodic_notes: 2 }]
    );
}

#[test]
fn step_blend_fractional_columns_and_starting_tempo_holds() {
    let step = read(sequence(
        120,
        [note(48, 2.5, 0.5, 0, 1.), marker(2., 0, 0, 240., false)],
    ))
    .unwrap();
    assert_eq!(step.notes[0].start_ms, 281.25);
    assert_eq!(step.duration_ms, 312.5);
    let blend = read(sequence(
        120,
        [note(48, 2., 1., 0, 1.), marker(2., 0, 0, 240., true)],
    ))
    .unwrap();
    near(blend.notes[0].start_ms, 125. + 15_000. / 180.);
    near(blend.duration_ms, 125. + 15_000. / 180. + 62.5);
    let held = read(sequence(
        120,
        [note(48, 0., 8., 0, 1.), marker(2., 0, 0, 240., false)],
    ))
    .unwrap();
    assert_eq!(held.notes[0].duration_ms, 1000.);
    // At a repeated marker time the last source marker wins. The next
    // marker's Blend flag then determines interpolation from that value.
    let repeated = read(sequence(
        120,
        [
            note(48, 3., 1., 0, 1.),
            marker(2., 0, 0, 180., false),
            marker(2., 0, 0, 240., false),
            marker(4., 0, 0, 120., true),
        ],
    ))
    .unwrap();
    assert_eq!(repeated.notes[0].start_ms, 312.5);
    near(repeated.notes[0].duration_ms, 15_000. / 180.);
}

#[test]
fn source_filters_default_volumes_and_typed_disclosures() {
    let annotation = message(
        2,
        [
            int(1, 54),
            float(3, 1.),
            int(4, -1),
            float(5, 1.),
            message(7, Vec::new()),
        ]
        .concat(),
    );
    let empty_instrument = message(1, message(3, int(1, 6)));
    let stacked = message(
        1,
        message(
            3,
            [
                int(1, 8),
                message(2, [float(1, 1.), message(21, vec![0xff])].concat()),
            ]
            .concat(),
        ),
    );
    let parsed = read(sequence(
        120,
        [
            note(48, 0., 1., 0, 1.),
            note(50, 0., 1., 10002, 1.),
            note(52, 0., 1., 0, 0.),
            annotation,
            note(56, 0., 0., 0, 1.),
            empty_instrument,
            note(57, 0., 1., 6, 1.),
            stacked,
            marker(0., 99, 0, 1., false),
            marker(0., 11, 0, 150., false),
        ],
    ))
    .unwrap();
    assert_eq!(parsed.notes.len(), 1);
    assert_eq!(parsed.notes[0].pitch, 50);
    assert_eq!(
        parsed.stats,
        Stats {
            source_notes: 6,
            markers: 2,
            melodic_notes: 1,
            drums: 1,
            annotations: 1,
            muted: 2,
            zero_length: 1,
            microtones: 1,
            has_stack: true,
            unsupported_markers: true
        }
    );
    assert_eq!(
        parsed.stats.warnings(),
        [
            Warning::Filtered {
                drums: 1,
                annotations: 1,
                muted: 2,
                zero_length: 1
            },
            Warning::Microtones(1),
            Warning::Stack,
            Warning::UnsupportedMarkers,
            Warning::TempoMap { melodic_notes: 1 }
        ]
    );
    assert!(
        parsed.stats.warnings()[0]
            .to_string()
            .contains("беззвучные — 2")
    );
}

#[test]
fn instrument_and_master_envelopes_round_half_to_even() {
    let settings = message(
        1,
        [
            float(4, 0.5),
            message(
                3,
                [
                    int(1, 5),
                    message(2, [float(1, 0.5), float(9, -150.)].concat()),
                ]
                .concat(),
            ),
        ]
        .concat(),
    );
    let parsed = read(sequence(
        120,
        [
            settings,
            note(48, 0., 1., 5, 1.),
            note(48, 0.5, 1., 5, 1.),
            marker(1., 1, 5, 1., true),
            marker(1., 11, 5, 150., true),
            marker(2., 8, 0, 1., true),
        ],
    ))
    .unwrap();
    assert_eq!((parsed.notes[0].pitch, parsed.notes[0].velocity), (47, 25));
    assert_eq!((parsed.notes[1].pitch, parsed.notes[1].velocity), (48, 47));
    assert_eq!(parsed.stats.microtones, 1);
    let velocity = read(sequence(
        120,
        [
            note(48, 0., 1., 0, 0.125),
            note(49, 0., 1., 0, 0.625),
            note(50, 0., 1., 0, 0.375),
            note(51, 0., 1., 0, 2.),
            note(52, 0., 1., 0, 0.0001),
        ],
    ))
    .unwrap();
    assert_eq!(
        velocity
            .notes
            .iter()
            .map(|n| n.velocity)
            .collect::<Vec<_>>(),
        [12, 62, 38, 127, 1]
    );
}

#[test]
fn each_overlapping_unison_keeps_its_release_and_channel() {
    let parsed = read(sequence(
        120,
        [
            note(48, 0., 4., 0, 1.),
            note(48, 0., 1., 1, 1.),
            note(48, 1., 1., 0, 1.),
        ],
    ))
    .unwrap();
    assert_eq!(parsed.notes.len(), 3); // No keyboard unison merging here.
    assert_eq!(
        parsed.events,
        [
            Event {
                time_ms: 0.,
                status: 0x90,
                data1: 48,
                data2: 100
            },
            Event {
                time_ms: 0.,
                status: 0x91,
                data1: 48,
                data2: 100
            },
            Event {
                time_ms: 125.,
                status: 0x81,
                data1: 48,
                data2: 0
            },
            Event {
                time_ms: 125.,
                status: 0x91,
                data1: 48,
                data2: 100
            },
            Event {
                time_ms: 250.,
                status: 0x81,
                data1: 48,
                data2: 0
            },
            Event {
                time_ms: 500.,
                status: 0x80,
                data1: 48,
                data2: 0
            },
        ]
    );
    let sixteen = read(sequence(120, (0..16).map(|_| note(48, 0., 1., 0, 1.)))).unwrap();
    assert_eq!(
        sixteen
            .events
            .iter()
            .take(16)
            .map(|e| e.status)
            .collect::<Vec<_>>(),
        (0x90..=0x9f).collect::<Vec<_>>()
    );
    assert_eq!(
        read(sequence(120, (0..17).map(|_| note(48, 0., 1., 0, 1.)))).unwrap_err(),
        Error::TooManyOverlaps
    );
    let ordered = read(sequence(
        120,
        [note(60, 4., 1., 0, 1.), note(48, 0., 1., 0, 1.)],
    ))
    .unwrap();
    assert_eq!(
        ordered
            .notes
            .iter()
            .map(|n| n.source_index)
            .collect::<Vec<_>>(),
        [1, 0]
    );
}

#[test]
fn malformed_fields_and_nonfinite_values_fail_before_publication() {
    for (bytes, kind) in [
        (vec![0x12, 0x40, 0x08], ProtoFailure::Truncated),
        (vec![0], ProtoFailure::Tag),
        (vec![0x10, 0], ProtoFailure::WrongWire),
        (vec![0x23], ProtoFailure::UnsupportedWire),
        (vec![0xff; 10], ProtoFailure::VarintOverflow),
        (
            vec![0x22, 0x80, 0x80, 0x80, 0x80, 0x08],
            ProtoFailure::Length,
        ),
    ] {
        assert!(
            matches!(read(bytes.into()), Err(Error::Protobuf { kind: actual, .. }) if actual == kind)
        );
    }
    for bad in [f32::NAN, f32::INFINITY, -1., 2_000_001.] {
        assert_eq!(
            read(sequence(120, [note(48, bad, 1., 0, 1.)])).unwrap_err(),
            Error::InvalidNote
        );
    }
    assert_eq!(
        read(sequence(9, [note(48, 0., 1., 0, 1.)])).unwrap_err(),
        Error::InvalidSettings
    );
    assert_eq!(
        read(sequence(
            120,
            [note(48, 0., 1., 0, 1.), marker(0., 0, 0, 1000., false)]
        ))
        .unwrap_err(),
        Error::InvalidTempoMarker
    );
    assert_eq!(
        read(sequence(
            120,
            [note(48, 0., 1., 0, 1.), marker(f32::NAN, 1, 0, 1., false)]
        ))
        .unwrap_err(),
        Error::InvalidMarker
    );
    assert_eq!(
        read(sequence(
            120,
            [note(48, 0., 1., 0, 1.), marker(0., 11, 0, 20_000., false)]
        ))
        .unwrap_err(),
        Error::PitchRange
    );
    assert_eq!(
        read(sequence(120, [note(48, 0., 1., 2, 1.)])).unwrap_err(),
        Error::NoMelody
    );
}

#[test]
fn provider_day_limit_is_independent_of_project_and_preview_limits() {
    assert_eq!(MAX_NOTES, 500_000);
    assert_eq!(MAX_MARKERS, 100_000);
    let day = read(sequence(10, [note(48, 0., 57_600., 0, 1.)])).unwrap();
    assert_eq!(day.duration_ms, 86_400_000.);
    assert_eq!(
        read(sequence(10, [note(48, 0., 57_601., 0, 1.)])).unwrap_err(),
        Error::TooLong
    );
    assert_eq!(
        decode(day.original, &AtomicBool::new(true)).unwrap_err(),
        Error::Cancelled
    );
    assert_eq!(read(Arc::from([])).unwrap_err(), Error::Empty);
}

#[test]
fn unknown_fields_are_skipped_and_absent_bpm_defaults_to_110() {
    let mut bytes = note(48, 0., 1., 0, 1.);
    bytes.extend(int(4, -1));
    bytes.extend([0x29, 0, 1, 2, 3, 4, 5, 6, 7]); // Unknown fixed64.
    bytes.extend(message(6, vec![0, 0xff])); // Unknown content is opaque.
    bytes.extend(float(8, 123.));
    let parsed = read(bytes.into()).unwrap();
    assert_eq!(parsed.base_bpm, 110);
    assert_eq!(parsed.notes[0].duration_ms, 15_000. / 110.);
}
