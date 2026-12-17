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

#[cfg(windows)]
mod format_matrix {
    use super::*;
    use pianino_neon::acapella::{
        audio::{VocalRead, analysis::PreparedVocal},
        binding::{Binding, Settings, SongIdentity},
    };
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::atomic::{AtomicBool, Ordering},
        time::{SystemTime, UNIX_EPOCH},
    };

    // Missing optional OS codecs are explicit evidence of an open
    // compatibility requirement, never a successful decode. All other
    // failures (including incorrect PCM, EOF or cancellation) fail CI.
    fn probe(path: &Path, label: &str, expected: u64, tolerance: u64) -> bool {
        let stop = AtomicBool::new(false);
        let binding = Binding::attach(
            SongIdentity {
                id: 1,
                digest: [2; 32],
            },
            path.to_path_buf(),
            Settings::default(),
            &stop,
        )
        .unwrap();
        let mut reader = match PreparedVocal::open(binding, &stop) {
            Ok(reader) => reader,
            Err(error)
                if error.contains("системная библиотека недоступна")
                    || error.contains("0xC00D36C4")
                    || error.contains("0xC00D5212")
                    || error.contains("0xC00D36B4") =>
            {
                eprintln!("P09_FORMAT_PROBE {label}=UNAVAILABLE {error}");
                return false;
            }
            Err(error) => panic!("{label}: {error}"),
        };
        let frames = reader.frames();
        assert!(frames.abs_diff(expected) <= tolerance, "{label}: {frames}");
        assert!(frames > 274 && frames <= 2 * u64::from(RATE));
        let mut block = [0; 137];
        let mut first = [0; 137];
        reader.read_at(0, &mut first, &stop).unwrap();
        let mut at = 0;
        let mut nonzero = false;
        while at < frames {
            let n = reader.read_at(at, &mut block, &stop).unwrap();
            assert_eq!(n as u64, (frames - at).min(block.len() as u64));
            nonzero |= block[..n].iter().any(|&s| s != 0);
            assert!(block[n..].iter().all(|&s| s == 0));
            at += n as u64;
        }
        assert!(nonzero, "{label}: silent fixture");
        assert_eq!(reader.read_at(frames, &mut block, &stop).unwrap(), 0);
        reader.read_at(0, &mut block, &stop).unwrap();
        assert_eq!(block, first, "{label}: backward seek changed PCM");
        stop.store(true, Ordering::Release);
        assert!(reader.read_at(0, &mut block, &stop).is_err());
        assert_eq!(block, [0; 137]);
        eprintln!("P09_FORMAT_PROBE {label}=DECODED frames={frames}");
        true
    }

    #[test]
    fn native_flac_and_ogg_vorbis_matrix() {
        let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/p09"));
        for (name, digest, expected, tolerance) in [
            (
                "stereo-22050.ogg",
                [
                    0x49, 0x5f, 0x8b, 0xdc, 0x26, 0x38, 0x6c, 0xf9, 0xfa, 0xc5, 0x82, 0x66, 0x27,
                    0x47, 0x35, 0xf9, 0x66, 0x99, 0xdb, 0x04, 0xbc, 0x52, 0x02, 0xc3, 0xcc, 0xa4,
                    0xba, 0xfe, 0xce, 0xd8, 0x4a, 0x33,
                ],
                48510,
                0,
            ),
            (
                "synthetic.flac",
                [
                    0x64, 0x9d, 0xfe, 0x67, 0x05, 0x54, 0x1e, 0x18, 0x46, 0x16, 0x3f, 0x1b, 0xfa,
                    0xf8, 0xaf, 0x6a, 0x93, 0x69, 0x35, 0xa9, 0x90, 0x5d, 0x48, 0xe4, 0xe0, 0x43,
                    0xac, 0x0c, 0xf4, 0x53, 0x10, 0x61,
                ],
                1764,
                0,
            ),
            (
                "synthetic.ogg",
                [
                    0xef, 0xcf, 0x0e, 0x54, 0x4a, 0xd0, 0xe4, 0x25, 0x62, 0xa1, 0x17, 0x9b, 0x15,
                    0x3c, 0x76, 0x87, 0x3e, 0x0f, 0xd9, 0xc4, 0xb6, 0xd6, 0xa1, 0x9b, 0x91, 0x00,
                    0x71, 0xe4, 0x9c, 0xf6, 0xb9, 0xf8,
                ],
                3528,
                0,
            ),
        ] {
            let path = root.join(name);
            assert_eq!(sha256(&fs::read(&path).unwrap()), digest);
            let decoded = probe(&path, name, expected, tolerance);
            if name.ends_with(".ogg") {
                assert!(decoded, "native Vorbis is mandatory");
            }
        }
    }

    struct FixtureDir(PathBuf);

    impl Drop for FixtureDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn native_wav_rate_and_channel_matrix() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("p09-rates-{}-{stamp}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let root = FixtureDir(root);
        for (rate, channels) in [(22050u32, 1u16), (44100, 2), (48000, 2), (96000, 1)] {
            let stride = channels * 2;
            let frames = rate / 10;
            let size = frames * u32::from(stride);
            let mut wav = Vec::new();
            wav.extend(b"RIFF");
            wav.extend((36 + size).to_le_bytes());
            wav.extend(b"WAVEfmt ");
            wav.extend(16u32.to_le_bytes());
            wav.extend(1u16.to_le_bytes());
            wav.extend(channels.to_le_bytes());
            wav.extend(rate.to_le_bytes());
            wav.extend((rate * u32::from(stride)).to_le_bytes());
            wav.extend(stride.to_le_bytes());
            wav.extend(16u16.to_le_bytes());
            wav.extend(b"data");
            wav.extend(size.to_le_bytes());
            for i in 0..frames {
                let sample = (i % 101) as i16 * 20 - 1000;
                for _ in 0..channels {
                    wav.extend(sample.to_le_bytes());
                }
            }
            let label = format!("wav-{rate}-{channels}");
            let path = root.0.join(format!("{label}.wav"));
            fs::write(&path, &wav).unwrap();
            assert!(
                probe(&path, &label, 4410, 0),
                "{label}: native WAV unavailable"
            );
            assert_eq!(fs::read(path).unwrap(), wav);
        }
    }
}
