//! Small structural exercises made in the test, without songs or external data.
use super::*;
use crate::{Edit, Song, mix::Mixer};
use std::cell::Cell;

fn vlq(bytes: &mut Vec<u8>, value: u64) {
    assert!(value <= GAP);
    for shift in [21, 14, 7] {
        if value >= 1 << shift {
            bytes.push(0x80 | (value >> shift) as u8 & 127);
        }
    }
    bytes.push(value as u8 & 127);
}

fn event(track: &mut Vec<u8>, delta: u64, bytes: &[u8]) {
    vlq(track, delta);
    track.extend_from_slice(bytes);
}

fn meta(track: &mut Vec<u8>, delta: u64, kind: u8, data: &[u8]) {
    vlq(track, delta);
    track.extend([0xff, kind]);
    vlq(track, data.len() as u64);
    track.extend_from_slice(data);
}

fn smf(format: u16, tracks: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = b"MThd\0\0\0\x06".to_vec();
    bytes.extend(format.to_be_bytes());
    bytes.extend((tracks.len() as u16).to_be_bytes());
    bytes.extend(480u16.to_be_bytes());
    for track in tracks {
        bytes.extend(b"MTrk");
        bytes.extend((track.len() as u32).to_be_bytes());
        bytes.extend(track);
    }
    bytes
}

fn basic() -> Project {
    let mut track = Vec::new();
    event(&mut track, 0, &[0x90, 60, 64]);
    event(&mut track, 10, &[0x80, 60, 37]);
    meta(&mut track, 10, 0x2f, &[]);
    Project::new(&smf(0, &[track])).unwrap()
}

fn set(project: &mut Project, index: usize, edit: Edit) {
    let id = project.ids()[index];
    project.set(&[(id, edit)]).unwrap();
}

#[derive(Debug, PartialEq, Eq)]
struct MusicalNote {
    pitch: u8,
    velocity: u8,
    release: u8,
    track: u16,
    channel: u8,
    port: u8,
    ticks: (u64, u64),
    micros: (u64, u64),
}

fn notes(song: &Song) -> Vec<MusicalNote> {
    song.notes
        .iter()
        .map(|n| MusicalNote {
            pitch: n.pitch,
            velocity: n.velocity,
            release: n.release_velocity,
            track: n.track,
            channel: n.channel,
            port: n.port,
            ticks: (n.start_tick, n.end_tick),
            micros: (n.start_us, n.end_us),
        })
        .collect()
}

fn roundtrip(project: &Project) -> Vec<u8> {
    let snapshot = project.snapshot();
    let source = project.bytes().to_vec();
    let bytes = project.export_midi().unwrap();
    let read = Project::new(&bytes).unwrap();
    assert_eq!(notes(read.song()), notes(project.song()));
    assert_eq!(read.song().duration_ticks, project.song().duration_ticks);
    assert_eq!(read.song().duration_us, project.song().duration_us);
    assert_eq!(read.song().format, project.original().format);
    assert_eq!(read.song().track_count, project.original().track_count);
    assert_eq!(read.song().ppq, project.original().ppq);
    assert_eq!(
        read.song().tempo_map.changes().collect::<Vec<_>>(),
        project.song().tempo_map.changes().collect::<Vec<_>>()
    );
    assert_eq!(project.bytes(), source);
    assert!(snapshot.matches(project));
    bytes
}

#[derive(Debug, PartialEq, Eq)]
struct Seen {
    tick: u64,
    track: u16,
    port: u8,
    data: Vec<u8>,
}

fn events(bytes: &[u8], nonnotes: bool) -> Vec<Seen> {
    let mut out = Vec::new();
    reader::inspect_raw(bytes, |raw| {
        let data = match raw.message {
            reader::RawMessage::Channel(data) => {
                if nonnotes && matches!(data[0] & 0xf0, 0x80 | 0x90) {
                    return Ok(());
                }
                let len = if matches!(data[0] & 0xf0, 0xc0 | 0xd0) {
                    2
                } else {
                    3
                };
                data[..len].to_vec()
            }
            reader::RawMessage::Meta(0x2f, _) if nonnotes => return Ok(()),
            _ => raw.bytes.to_vec(),
        };
        out.push(Seen {
            tick: raw.tick,
            track: raw.id.track,
            port: raw.port,
            data,
        });
        Ok(())
    })
    .unwrap();
    out
}

#[test]
fn unchanged_smf_zero_and_one_keep_every_archived_byte() {
    for format in [0u16, 1] {
        let mut bytes = basic().bytes().to_vec();
        bytes[8..10].copy_from_slice(&format.to_be_bytes());
        // Legal header extension and complete, unknown chunks are archival data.
        bytes[4..8].copy_from_slice(&8u32.to_be_bytes());
        bytes.splice(14..14, [55, 66]);
        bytes.splice(16..16, *b"JUNK\0\0\0\x03abc");
        bytes.extend(b"TAIL\0\0\0\x04\x00\x80\xff\x7f");
        let project = Project::new(&bytes).unwrap();
        assert_eq!(project.export_midi().unwrap(), bytes);
    }
}

#[test]
fn applied_smf_one_preserves_tempo_metadata_sysex_and_all_channel_automation() {
    let mut conductor = Vec::new();
    meta(&mut conductor, 0, 0x51, &[7, 0xa1, 0x20]);
    meta(&mut conductor, 0, 0x58, &[3, 2, 24, 8]);
    meta(&mut conductor, 0, 0x59, &[0xff, 1]);
    meta(&mut conductor, 240, 0x51, &[9, 0x27, 0xc0]);
    meta(&mut conductor, 560, 0x2f, &[]);
    let mut part = Vec::new();
    meta(&mut part, 0, 3, b"Structural exercise");
    meta(&mut part, 0, 0x21, &[2]);
    meta(&mut part, 0, 0x20, &[3]);
    meta(&mut part, 0, 0x09, b"opaque device label");
    event(&mut part, 0, &[0xf0, 4, 0x7d, 1, 2, 0xf7]);
    event(&mut part, 0, &[0xf7, 3, 0x7d, 3, 0xf7]);
    event(&mut part, 0, &[0xc3, 5]);
    event(&mut part, 0, &[0xb3, 0, 1]);
    event(&mut part, 0, &[0xb3, 32, 2]);
    event(&mut part, 20, &[0x93, 60, 64]);
    event(&mut part, 40, &[0xa3, 60, 90]);
    event(&mut part, 0, &[0xd3, 80]);
    event(&mut part, 0, &[0xe3, 5, 64]);
    event(&mut part, 0, &[0xb3, 64, 127]);
    event(&mut part, 60, &[0x83, 60, 39]);
    event(&mut part, 280, &[0x93, 64, 70]);
    event(&mut part, 200, &[0x83, 64, 29]);
    event(&mut part, 100, &[0xb3, 64, 0]);
    meta(&mut part, 100, 0x2f, &[]);
    let mut bytes = smf(1, &[conductor, part]);
    bytes[4..8].copy_from_slice(&8u32.to_be_bytes());
    bytes.splice(14..14, [9, 8]);
    bytes.splice(16..16, *b"JUNK\0\0\0\x03xyz");
    bytes.extend(b"TAIL\0\0\0\x01!");
    let mut project = Project::new(&bytes).unwrap();
    set(
        &mut project,
        0,
        Edit {
            transpose: 2,
            velocity: Some(81),
            offset: 240,
            length: Some(180),
            ..Edit::default()
        },
    );
    set(
        &mut project,
        1,
        Edit {
            excluded: true,
            ..Edit::default()
        },
    );
    let exported = roundtrip(&project);
    assert_eq!(events(&exported, true), events(&bytes, true));
    assert_eq!(&exported[..27], &bytes[..27]);
    assert!(exported.ends_with(b"TAIL\0\0\0\x01!"));
    assert_eq!(project.song().notes[0].start_tick, 260);
    assert_eq!(project.song().notes[0].end_tick, 440);
    assert!(project.can_undo());
}

#[test]
fn quantization_offset_free_length_and_running_zero_velocity_release_are_applied() {
    let mut track = Vec::new();
    event(&mut track, 1, &[0x90, 60, 50]);
    event(&mut track, 18, &[60, 0]);
    event(&mut track, 4, &[64, 90]);
    event(&mut track, 17, &[64, 0]);
    meta(&mut track, 10, 0x2f, &[]);
    let mut project = Project::new(&smf(0, &[track])).unwrap();
    set(
        &mut project,
        0,
        Edit {
            grid: 10,
            strength: 100,
            offset: 3,
            length: Some(15),
            velocity: Some(100),
            transpose: 1,
            ..Edit::default()
        },
    );
    set(
        &mut project,
        1,
        Edit {
            grid: 10,
            strength: 100,
            free: true,
            offset: -2,
            length: Some(29),
            ..Edit::default()
        },
    );
    let bytes = roundtrip(&project);
    assert_eq!(project.song().notes[0].start_tick, 3);
    assert_eq!(project.song().notes[1].start_tick, 21);
    let notes: Vec<_> = events(&bytes, false)
        .into_iter()
        .filter(|event| event.data[0] == 0x90)
        .collect();
    assert_eq!(
        notes
            .iter()
            .map(|event| (event.tick, event.data.clone()))
            .collect::<Vec<_>>(),
        [
            (3, vec![0x90, 61, 100]),
            (18, vec![0x90, 61, 0]),
            (21, vec![0x90, 64, 90]),
            (50, vec![0x90, 64, 0])
        ]
    );
}

#[test]
fn mixer_mute_octaves_and_light_chords_preserve_drums_and_automation() {
    let mut first = Vec::new();
    event(&mut first, 0, &[0xc0, 0]);
    event(&mut first, 0, &[0xb0, 7, 90]);
    event(&mut first, 0, &[0x90, 60, 70]);
    event(&mut first, 0, &[0x90, 72, 80]);
    event(&mut first, 10, &[0x80, 60, 1]);
    event(&mut first, 0, &[0x80, 72, 2]);
    meta(&mut first, 0, 0x2f, &[]);
    let mut second = Vec::new();
    event(&mut second, 0, &[0xc1, 5]);
    event(&mut second, 0, &[0x91, 67, 60]);
    event(&mut second, 10, &[0x81, 67, 3]);
    meta(&mut second, 0, 0x2f, &[]);
    let mut drums = Vec::new();
    event(&mut drums, 0, &[0x99, 36, 110]);
    event(&mut drums, 5, &[0x89, 36, 4]);
    meta(&mut drums, 5, 0x2f, &[]);
    let bytes = smf(1, &[first, second, drums]);
    let mut project = Project::new(&bytes).unwrap();
    let mut mix = Mixer::default();
    mix.current.muted.insert(1);
    mix.current.set_octave(0, 1).unwrap();
    mix.current.light = true;
    project.set_mix(mix).unwrap();
    let exported = roundtrip(&project);
    assert_eq!(events(&bytes, true), events(&exported, true));
    assert_eq!(
        project
            .song()
            .notes
            .iter()
            .map(|n| (n.pitch, n.channel))
            .collect::<Vec<_>>(),
        [(84, 0), (36, 9)]
    );
}

#[test]
fn moved_note_endpoints_keep_source_ports_across_port_prefix_changes() {
    let mut track = Vec::new();
    event(&mut track, 0, &[0x90, 60, 60]);
    meta(&mut track, 5, 0x21, &[1]);
    event(&mut track, 0, &[0x90, 60, 80]);
    event(&mut track, 10, &[0x80, 60, 17]);
    meta(&mut track, 1, 0x21, &[0]);
    event(&mut track, 4, &[0x80, 60, 19]);
    meta(&mut track, 5, 0x2f, &[]);
    let mut project = Project::new(&smf(0, &[track])).unwrap();
    set(
        &mut project,
        0,
        Edit {
            offset: 8,
            length: Some(20),
            ..Edit::default()
        },
    );
    let bytes = roundtrip(&project);
    let prefixes: Vec<_> = events(&bytes, false)
        .into_iter()
        .filter(|event| event.data.starts_with(&[0xff, 0x21]))
        .collect();
    assert_eq!(
        prefixes
            .iter()
            .map(|e| (e.tick, *e.data.last().unwrap()))
            .collect::<Vec<_>>(),
        [(5, 1), (8, 0), (15, 1), (16, 0)]
    );
}

#[test]
fn release_on_another_track_and_extended_track_end_remain_exact() {
    let mut attack = Vec::new();
    event(&mut attack, 10, &[0x92, 65, 77]);
    meta(&mut attack, 10, 0x2f, &[]);
    let mut release = Vec::new();
    event(&mut release, 100, &[0x82, 65, 29]);
    meta(&mut release, 0, 0x2f, &[]);
    let mut project = Project::new(&smf(1, &[attack, release])).unwrap();
    set(
        &mut project,
        0,
        Edit {
            offset: 20,
            length: Some(120),
            ..Edit::default()
        },
    );
    let bytes = roundtrip(&project);
    let read = Project::new(&bytes).unwrap();
    assert_eq!(read.info(read.ids()[0]).unwrap().release.track, 1);
    let ends: Vec<_> = events(&bytes, false)
        .into_iter()
        .filter(|event| event.data == [0xff, 0x2f, 0])
        .map(|e| (e.track, e.tick))
        .collect();
    assert_eq!(ends, [(0, 30), (1, 150)]);
}

#[test]
fn same_tick_rearticulation_and_pedal_edges_keep_file_order() {
    let mut track = Vec::new();
    event(&mut track, 0, &[0x90, 60, 64]);
    event(&mut track, 10, &[0xb0, 66, 127]);
    event(&mut track, 0, &[0x80, 60, 31]);
    event(&mut track, 0, &[0xb0, 64, 127]);
    event(&mut track, 0, &[0x90, 60, 80]);
    event(&mut track, 10, &[0x80, 60, 32]);
    event(&mut track, 0, &[0xb0, 66, 0]);
    event(&mut track, 0, &[0xb0, 64, 0]);
    meta(&mut track, 0, 0x2f, &[]);
    let bytes = smf(0, &[track]);
    let mut project = Project::new(&bytes).unwrap();
    set(
        &mut project,
        0,
        Edit {
            velocity: Some(65),
            ..Edit::default()
        },
    );
    let exported = roundtrip(&project);
    let mut wanted = events(&bytes, false);
    wanted[0].data[2] = 65;
    assert_eq!(events(&exported, false), wanted);
}

#[test]
fn nested_same_key_releases_are_refused_instead_of_silently_repaired() {
    let mut track = Vec::new();
    event(&mut track, 0, &[0x90, 60, 30]);
    event(&mut track, 1, &[0x90, 60, 90]);
    event(&mut track, 9, &[0x80, 60, 11]);
    event(&mut track, 1, &[0x80, 60, 22]);
    meta(&mut track, 0, 0x2f, &[]);
    let mut project = Project::new(&smf(0, &[track])).unwrap();
    set(
        &mut project,
        0,
        Edit {
            length: Some(20),
            ..Edit::default()
        },
    );
    let before = project.snapshot();
    assert!(matches!(
        project.export_midi(),
        Err(ExportError::NoteOrder(_))
    ));
    assert!(before.matches(&project));
}

#[test]
fn transpose_collision_with_representable_fifo_lifetimes_is_kept() {
    let mut track = Vec::new();
    event(&mut track, 0, &[0x90, 60, 30]);
    event(&mut track, 1, &[0x90, 61, 90]);
    event(&mut track, 9, &[0x80, 60, 11]);
    event(&mut track, 1, &[0x80, 61, 22]);
    meta(&mut track, 0, 0x2f, &[]);
    let mut project = Project::new(&smf(0, &[track])).unwrap();
    set(
        &mut project,
        1,
        Edit {
            transpose: -1,
            ..Edit::default()
        },
    );
    roundtrip(&project);
}

#[test]
fn new_cross_track_tie_cannot_reverse_program_change_and_note() {
    let mut first = Vec::new();
    event(&mut first, 10, &[0x90, 60, 50]);
    event(&mut first, 10, &[0x80, 60, 11]);
    meta(&mut first, 0, 0x2f, &[]);
    let mut second = Vec::new();
    event(&mut second, 0, &[0xc0, 7]);
    meta(&mut second, 20, 0x2f, &[]);
    let mut project = Project::new(&smf(1, &[first, second])).unwrap();
    set(
        &mut project,
        0,
        Edit {
            offset: -10,
            ..Edit::default()
        },
    );
    assert!(matches!(
        project.export_midi(),
        Err(ExportError::SimultaneousAutomation { tick: 0, .. })
    ));
}

#[test]
fn independent_cross_track_notes_can_share_a_new_quantized_tick() {
    let mut first = Vec::new();
    event(&mut first, 10, &[0x90, 60, 50]);
    event(&mut first, 10, &[0x80, 60, 11]);
    meta(&mut first, 0, 0x2f, &[]);
    let mut second = Vec::new();
    event(&mut second, 5, &[0x90, 64, 70]);
    event(&mut second, 10, &[0x80, 64, 12]);
    meta(&mut second, 5, 0x2f, &[]);
    let mut project = Project::new(&smf(1, &[first, second])).unwrap();
    for id in project.ids().to_vec() {
        let tick = project.info(id).unwrap().edited.start_tick;
        project
            .set(&[(
                id,
                Edit {
                    offset: -(tick as i64),
                    ..Edit::default()
                },
            )])
            .unwrap();
    }
    roundtrip(&project);
}

#[test]
fn pntr_map_is_rebuilt_after_exclusion_and_note_reordering() {
    let mut track = Vec::new();
    let mut map = MAP.to_vec();
    map.extend([0, 4, 0, 4, 0, 4, 0, 9, 0, 9, 0, 9]);
    meta(&mut track, 0, 0x7f, &map);
    event(&mut track, 0, &[0xc0, 7]);
    event(&mut track, 0, &[0x90, 60, 60]);
    event(&mut track, 10, &[0x80, 60, 17]);
    event(&mut track, 10, &[0x90, 64, 80]);
    event(&mut track, 10, &[0x80, 64, 19]);
    event(&mut track, 0, &[0xb0, 64, 0]);
    meta(&mut track, 0, 0x2f, &[]);
    let mut project = Project::new(&smf(0, &[track])).unwrap();
    assert_eq!(project.catalog().unwrap().ids, [3, 8]);
    set(
        &mut project,
        0,
        Edit {
            excluded: true,
            ..Edit::default()
        },
    );
    set(
        &mut project,
        1,
        Edit {
            offset: -10,
            ..Edit::default()
        },
    );
    let bytes = roundtrip(&project);
    let exported = Project::new(&bytes).unwrap();
    assert!(exported.catalog().unwrap().mapped);
    assert_eq!(exported.catalog().unwrap().ids, [8]);
    let mut expected = MAP.to_vec();
    expected.extend([0, 4, 0, 9, 0, 9, 0, 9]);
    let mut observed = None;
    reader::inspect_raw(&bytes, |raw| {
        if let reader::RawMessage::Meta(0x7f, data) = raw.message {
            observed = Some(data.to_vec());
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(observed, Some(expected));
}

#[test]
fn empty_applied_mapped_stream_has_no_stale_voice_map_or_unpaired_release() {
    let mut track = Vec::new();
    let mut map = MAP.to_vec();
    map.extend([0, 4, 0, 4]);
    meta(&mut track, 0, 0x7f, &map);
    event(&mut track, 0, &[0x90, 60, 60]);
    event(&mut track, 10, &[0x80, 60, 17]);
    meta(&mut track, 10, 0x2f, &[]);
    let mut project = Project::new(&smf(0, &[track])).unwrap();
    set(
        &mut project,
        0,
        Edit {
            excluded: true,
            ..Edit::default()
        },
    );
    let bytes = roundtrip(&project);
    let read = Project::new(&bytes).unwrap();
    assert!(!read.catalog().unwrap().mapped);
    assert!(read.catalog().unwrap().voices.is_empty());
    assert_eq!(events(&bytes, false).len(), 1);
}

#[test]
fn moved_channel_event_restores_prefix_for_the_original_metadata() {
    let mut track = Vec::new();
    meta(&mut track, 0, 0x20, &[3]);
    meta(&mut track, 10, 5, b"label");
    event(&mut track, 10, &[0x93, 60, 64]);
    event(&mut track, 10, &[0x83, 60, 17]);
    meta(&mut track, 0, 0x2f, &[]);
    let mut project = Project::new(&smf(0, &[track])).unwrap();
    set(
        &mut project,
        0,
        Edit {
            offset: -15,
            ..Edit::default()
        },
    );
    let bytes = roundtrip(&project);
    let prefixes: Vec<_> = events(&bytes, false)
        .into_iter()
        .filter(|e| e.data == [0xff, 0x20, 1, 3])
        .map(|e| e.tick)
        .collect();
    assert_eq!(prefixes, [0, 10]);
}

#[test]
fn removed_channel_prefix_reset_is_refused_without_synthetic_channel_messages() {
    let mut track = Vec::new();
    meta(&mut track, 0, 0x20, &[3]);
    event(&mut track, 0, &[0x93, 60, 64]);
    event(&mut track, 10, &[0x83, 60, 17]);
    meta(&mut track, 10, 5, b"unscoped label");
    meta(&mut track, 0, 0x2f, &[]);
    let mut project = Project::new(&smf(0, &[track])).unwrap();
    set(
        &mut project,
        0,
        Edit {
            excluded: true,
            ..Edit::default()
        },
    );
    assert_eq!(
        project.export_midi(),
        Err(ExportError::ChannelPrefix { track: 0, tick: 20 })
    );
}

#[test]
fn moving_a_note_inside_a_split_sysex_is_refused_but_velocity_edits_are_valid() {
    let mut track = Vec::new();
    event(&mut track, 0, &[0xf0, 2, 0x7d, 1]);
    event(&mut track, 20, &[0xf7, 2, 2, 0xf7]);
    event(&mut track, 10, &[0x90, 60, 64]);
    event(&mut track, 10, &[0x80, 60, 17]);
    meta(&mut track, 0, 0x2f, &[]);
    let mut project = Project::new(&smf(0, &[track])).unwrap();
    set(
        &mut project,
        0,
        Edit {
            velocity: Some(90),
            ..Edit::default()
        },
    );
    roundtrip(&project);
    set(
        &mut project,
        0,
        Edit {
            offset: -20,
            ..Edit::default()
        },
    );
    assert_eq!(
        project.export_midi(),
        Err(ExportError::SplitSysEx { track: 0, tick: 10 })
    );
}

#[test]
fn changed_recording_receipt_is_not_claimed_to_describe_an_edited_take() {
    let mut take = crate::take::Take::start([0; 32], 7, 1).unwrap();
    take.push(7, 0, [0x90, 60, 70]).unwrap();
    take.push(7, 10, [0x80, 60, 20]).unwrap();
    take.finish(20, false);
    let bytes = take.smf().unwrap();
    let mut project = Project::new(&bytes).unwrap();
    assert_eq!(project.export_midi().unwrap(), bytes);
    set(
        &mut project,
        0,
        Edit {
            velocity: Some(80),
            ..Edit::default()
        },
    );
    assert_eq!(project.export_midi(), Err(ExportError::RecordedTake));
}

#[test]
fn long_bounded_rests_use_valid_spacers_and_preserve_exact_ticks() {
    let mut project = basic();
    set(
        &mut project,
        0,
        Edit {
            offset: GAP as i64 + 17,
            ..Edit::default()
        },
    );
    let bytes = roundtrip(&project);
    assert!(
        events(&bytes, false)
            .iter()
            .any(|e| e.tick == GAP && e.data == [0xff, 1, 0])
    );
}

#[test]
fn enormous_rest_is_rejected_before_constructing_millions_of_spacers() {
    let mut project = basic();
    set(
        &mut project,
        0,
        Edit {
            offset: (GAP * (MAX_EVENTS as u64 + 2)) as i64,
            ..Edit::default()
        },
    );
    assert_eq!(project.export_midi(), Err(ExportError::EventLimit));
}

#[test]
fn expansion_never_exceeds_the_same_source_file_size_limit() {
    let mut track = Vec::new();
    event(&mut track, 0, &[0x90, 60, 64]);
    event(&mut track, 10, &[60, 0]);
    meta(&mut track, 0, 0x2f, &[]);
    let mut source = smf(0, &[track]);
    let payload = MAX_FILE_BYTES - source.len() - 8;
    source.extend(b"JUNK");
    source.extend((payload as u32).to_be_bytes());
    source.resize(MAX_FILE_BYTES, 0);
    let mut project = Project::new(&source).unwrap();
    set(
        &mut project,
        0,
        Edit {
            velocity: Some(65),
            ..Edit::default()
        },
    );
    assert_eq!(project.export_midi(), Err(ExportError::SizeLimit));
    assert_eq!(project.bytes(), source);
}

#[test]
fn cancellation_during_collection_ordering_and_writing_has_no_partial_result() {
    let mut track = Vec::new();
    for _ in 0..400 {
        event(&mut track, 1, &[0x90, 60, 64]);
        event(&mut track, 1, &[0x80, 60, 32]);
    }
    meta(&mut track, 0, 0x2f, &[]);
    let mut project = Project::new(&smf(0, &[track])).unwrap();
    set(
        &mut project,
        0,
        Edit {
            velocity: Some(70),
            ..Edit::default()
        },
    );
    let snapshot = project.snapshot();
    for budget in [0, 1, 20, 500, 1500, 2500] {
        let count = Cell::new(0);
        let result = encode(&project, &|| {
            let current = count.get();
            count.set(current + 1);
            current >= budget
        });
        assert_eq!(result, Err(ExportError::Cancelled), "budget {budget}");
        assert!(snapshot.matches(&project));
    }
    assert_eq!(
        project.export_midi_cancellable(&AtomicBool::new(true)),
        Err(ExportError::Cancelled)
    );
    roundtrip(&project);
}
