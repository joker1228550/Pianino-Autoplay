//! The exact user-supplied MIDI is a permanent integration fixture.
//! Original MP3 remains an optional local fixture until it can be transferred.

use pianino_midi::project_file::sha256;
use pianino_neon::acapella::audio::Timeline;
use pianino_preview::RATE;

const MIDI: &[u8] = include_bytes!("../../../fixtures/p09/user/muse-butterflies.mid");

#[test]
fn original_muse_midi_parses_and_shares_absolute_vocal_timeline() {
    assert_eq!(MIDI.len(), 39_910);
    assert_eq!(
        sha256(MIDI),
        [
            0x25, 0x11, 0xae, 0x1d, 0xd5, 0x96, 0x26, 0xc5, 0x5b, 0xa9, 0x84, 0x7a, 0xab, 0xf3,
            0x10, 0x99, 0x3c, 0xc8, 0x54, 0x5c, 0x96, 0x52, 0x28, 0xcf, 0x8c, 0x7c, 0x9b, 0x46,
            0xa3, 0xb8, 0xca, 0xe5,
        ]
    );
    let song = pianino_midi::parse(MIDI).unwrap();
    assert_eq!(song.format, 0);
    assert_eq!(song.ppq, 384);
    assert_eq!(song.track_count, 1);
    assert_eq!(song.notes.len(), 4974);
    assert_eq!(song.duration_ticks, 228_864);
    let midi_frames = song
        .tempo_map
        .tick_to_frame(song.duration_ticks, RATE)
        .unwrap();
    // Independently measured from the supplied MP3 with FFmpeg. Native
    // Media Foundation gapless frame count still needs a direct comparison.
    let reference_vocal_frames = 13_280_256;
    let t = Timeline::from_midi(&song, reference_vocal_frames, 0).unwrap();
    assert_eq!(t.duration(), midi_frames);
    assert_eq!(
        t.vocal_position(reference_vocal_frames - 1),
        Some(reference_vocal_frames - 1)
    );
    assert_eq!(t.vocal_position(reference_vocal_frames), None);
    assert_eq!(t.midi_position(midi_frames - 1), Some(midi_frames - 1));
}

#[cfg(windows)]
#[test]
fn pinned_native_mp3_preparation_and_backward_seek() {
    use pianino_neon::acapella::{
        audio::{VocalRead, analysis::PreparedVocal},
        binding::{Binding, Settings, SongIdentity},
    };
    use std::{path::Path, sync::atomic::AtomicBool};

    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/p09/synthetic.mp3"
    ));
    let stop = AtomicBool::new(false);
    let binding = Binding::attach(
        SongIdentity {
            id: 1,
            digest: [1; 32],
        },
        path.to_path_buf(),
        Settings::default(),
        &stop,
    )
    .unwrap();
    let mut reader = match PreparedVocal::open(binding, &stop) {
        Ok(reader) => reader,
        Err(error) if error.contains("системная библиотека недоступна") =>
        {
            eprintln!("P09_PINNED_MP3=UNAVAILABLE {error}");
            return;
        }
        Err(error) => panic!("{error}"),
    };
    assert!(reader.frames() >= 4000);
    let mut first = [0; 137];
    let mut second = [0; 137];
    reader.read_at(1000, &mut first, &stop).unwrap();
    reader.read_at(2000, &mut second, &stop).unwrap();
    reader.read_at(1000, &mut second, &stop).unwrap();
    assert_eq!(first, second);
    eprintln!("P09_PINNED_MP3=DECODED frames={}", reader.frames());
}

#[cfg(windows)]
#[test]
fn optional_owner_mp3_decodes_without_output_or_key_injection() {
    use pianino_midi::project_file::sha256_reader;
    use pianino_neon::acapella::audio::{MediaReader, stream::analyze};
    use std::{fs::File, path::Path, sync::atomic::AtomicBool};

    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/p09/user/muse-butterflies-vocals.mp3"
    ));
    if !path.is_file() {
        eprintln!("P09_OWNER_MP3=NOT_PROVIDED");
        return;
    }
    let stop = AtomicBool::new(false);
    let file = File::open(path).unwrap();
    assert_eq!(file.metadata().unwrap().len(), 12_366_143);
    let digest = sha256_reader(file, &stop).unwrap();
    assert_eq!(
        digest,
        [
            0x1a, 0x34, 0xb9, 0x37, 0x6d, 0xef, 0x03, 0x84, 0x7e, 0x75, 0x8e, 0x8b, 0x8f, 0xf7,
            0x0d, 0x9d, 0xfd, 0x4e, 0x68, 0x41, 0xe8, 0x6a, 0xde, 0x10, 0xb0, 0xbd, 0x8b, 0x49,
            0x30, 0x75, 0x99, 0x99,
        ]
    );
    let mut decoder = MediaReader::open(path, &stop).unwrap();
    let result = analyze(&mut decoder, &stop).unwrap();
    assert!(result.frames.abs_diff(13_280_256) <= u64::from(RATE));
    assert!(result.peak > 0 && result.square_sum > 0);
    eprintln!("P09_OWNER_MP3=DECODED {result:?}");
}
