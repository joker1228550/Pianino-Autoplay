use super::*;
use std::sync::atomic::AtomicUsize;

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "pianino-native-source-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        fs::write(&p, bytes).unwrap();
        p
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const MONO: &[u8] = include_bytes!("../../../../fixtures/p09/synthetic.ogg");
const STEREO: &[u8] = include_bytes!("../../../../fixtures/p09/stereo-22050.ogg");
fn whole() -> Selection {
    Selection {
        start_us: 0,
        end_us: None,
    }
}

#[test]
fn vorbis_preserves_native_rate_channels_original_and_exact_selected_frames() {
    let folder = Folder::new();
    let stop = AtomicBool::new(false);
    for (name, raw, rate, channels, frames) in [
        ("mono.ogg", MONO, 8000, 1, 640),
        ("stereo.ogg", STEREO, 22050, 2, 24255),
    ] {
        let path = folder.file(name, raw);
        let full = prepare(&path, whole(), &stop).unwrap();
        assert_eq!(full.original, raw);
        assert_eq!(fs::read(&path).unwrap(), raw);
        assert_eq!(full.channels, channels);
        assert_eq!(
            full.span,
            Span {
                rate,
                source_frames: frames,
                first: 0,
                end: frames
            }
        );
        let selection = Selection {
            start_us: 10001,
            end_us: Some(50001),
        };
        let selected = prepare(&path, selection, &stop).unwrap();
        let range = selection.frames(rate, frames).unwrap();
        let stride = usize::from(channels) * 4;
        assert_eq!(
            &selected.bytes[44..],
            &full.bytes[44 + range.start as usize * stride..44 + range.end as usize * stride]
        );
        if channels == 2 {
            assert!(full.bytes[44..].chunks_exact(8).any(|x| x[..4] != x[4..]));
        }
    }
}

#[test]
fn malformed_crc_truncated_tail_wrong_codec_and_cancel_never_return_prepared_audio() {
    let folder = Folder::new();
    let stop = AtomicBool::new(false);
    let path = folder.file("source.ogg", MONO);
    for raw in [MONO[..MONO.len() - 1].to_vec(), [MONO, MONO].concat(), {
        let mut v = MONO.to_vec();
        v[100] ^= 1;
        v
    }] {
        fs::write(&path, raw).unwrap();
        assert!(prepare(&path, whole(), &stop).is_err());
    }
    fs::write(&path, MONO).unwrap();
    stop.store(true, Ordering::Release);
    assert!(
        prepare(&path, whole(), &stop)
            .err()
            .expect("must refuse")
            .contains("отменена")
    );
    assert!(Codec::Mp3.verify_header(MONO).is_err());
    assert!(Codec::Flac.verify_header(MONO).is_err());
    assert_eq!(fs::read(path).unwrap(), MONO);
}

#[test]
fn bounds_and_float_bits_are_checked_without_large_allocations() {
    let request = Selection {
        start_us: 1,
        end_us: Some(125),
    };
    let samples = [-0.0, 0.125, -0.75, 1.25];
    // The interval [1us, 125us) contains no sample on the 8 kHz grid.
    assert!(Collect::new(8000, 2, request).is_err());
    let mut collector = Collect::new(8000, 2, whole()).unwrap();
    collector.push(&samples).unwrap();
    let (wav, span) = collector.finish().unwrap();
    assert_eq!(span.end, 2);
    assert_eq!(
        &wav[44..],
        &samples
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>()
    );
    let mut short = Collect::new(8000, 1, whole()).unwrap();
    short.frames = 8000 * 1800;
    assert!(short.push(&[0.]).unwrap_err().contains("30 минут"));
    let mut long = Collect::new(
        8000,
        1,
        Selection {
            start_us: 0,
            end_us: Some(1),
        },
    )
    .unwrap();
    long.frames = 8000 * 10800;
    assert!(long.push(&[0.]).unwrap_err().contains("трёх часов"));
    for sample in [f32::NAN, f32::INFINITY] {
        assert!(
            Collect::new(8000, 1, whole())
                .unwrap()
                .push(&[sample])
                .is_err()
        );
    }
    assert!(Collect::new(7999, 1, whole()).is_err());
    assert!(Collect::new(44100, 3, whole()).is_err());
}

#[test]
fn native_vorbis_cancel_clears_the_block_and_poisoned_reader() {
    let folder = Folder::new();
    let path = folder.file("source.ogg", STEREO);
    let stop = AtomicBool::new(false);
    let mut reader = crate::acapella::audio::ogg::NativeReader::open(&path, &stop).unwrap();
    let mut block = [99.; 274];
    assert_eq!(reader.read_frames(&mut block, &stop).unwrap(), 137);
    stop.store(true, Ordering::Release);
    assert!(reader.read_frames(&mut block, &stop).is_err());
    assert_eq!(block, [0.; 274]);
    stop.store(false, Ordering::Release);
    assert!(reader.read_frames(&mut block, &stop).is_err());
}

#[cfg(windows)]
#[test]
fn actual_windows_mp3_flac_keep_native_descriptor_and_selected_float_pcm() {
    let folder = Folder::new();
    let stop = AtomicBool::new(false);
    let fixtures: &[(&str, &[u8], u16)] = &[
        (
            "source.mp3",
            include_bytes!("../../../../fixtures/p09/synthetic.mp3"),
            2,
        ),
        (
            "source.flac",
            include_bytes!("../../../../fixtures/p09/synthetic.flac"),
            1,
        ),
    ];
    for &(name, raw, channels) in fixtures {
        let path = folder.file(name, raw);
        let full = prepare(&path, whole(), &stop).unwrap();
        assert_eq!(full.original, raw);
        assert_eq!(full.span.rate, 44100);
        assert_eq!(full.channels, channels);
        assert!(
            full.bytes[44..]
                .chunks_exact(4)
                .any(|p| f32::from_le_bytes(p.try_into().unwrap()) != 0.)
        );
        let request = Selection {
            start_us: 10001,
            end_us: Some(30001),
        };
        let part = prepare(&path, request, &stop).unwrap();
        let chosen = request.frames(44100, full.span.source_frames).unwrap();
        let stride = usize::from(channels) * 4;
        assert_eq!(
            &part.bytes[44..],
            &full.bytes[44 + chosen.start as usize * stride..44 + chosen.end as usize * stride]
        );
        assert_eq!(fs::read(&path).unwrap(), raw);
        if name.ends_with("flac") {
            assert_eq!(full.span.source_frames, 1764);
        }
    }
}

#[test]
fn verify_encoded_stream_matches_prepared_geometry_and_hash_without_selected_pcm() {
    let folder = Folder::new();
    let stop = AtomicBool::new(false);
    let cases: &[(&str, &[u8])] = &[
        ("mono.ogg", MONO),
        ("stereo.ogg", STEREO),
        #[cfg(windows)]
        (
            "native.mp3",
            include_bytes!("../../../../fixtures/p09/synthetic.mp3"),
        ),
        #[cfg(windows)]
        (
            "native.flac",
            include_bytes!("../../../../fixtures/p09/synthetic.flac"),
        ),
        #[cfg(windows)]
        (
            "native.m4a",
            include_bytes!("../../../../fixtures/recognition/synthetic-aac.m4a"),
        ),
        #[cfg(windows)]
        (
            "native.mp4",
            include_bytes!("../../../../fixtures/recognition/synthetic-aac.mp4"),
        ),
    ];
    for &(name, raw) in cases {
        let path = folder.file(name, raw);
        let saved = prepare(&path, whole(), &stop).unwrap();
        let info = verify_encoded_source(&path, &stop).unwrap();
        assert_eq!(
            (
                info.codec,
                info.rate,
                info.channels,
                info.frames,
                info.bytes,
                info.digest
            ),
            (
                saved.codec,
                saved.span.rate,
                saved.channels,
                saved.span.source_frames,
                raw.len() as u64,
                pianino_midi::project_file::sha256(raw)
            )
        );
        assert_eq!(fs::read(&path).unwrap(), raw);
        assert!(verify_encoded_source(&path, &AtomicBool::new(true)).is_err());
    }
    let mut broken = MONO.to_vec();
    broken.pop();
    assert!(verify_encoded_source(&folder.file("truncated.ogg", &broken), &stop).is_err());
}

#[test]
fn verified_selection_matches_exact_previous_native_pcm_and_original_digest() {
    let folder = Folder::new();
    let stop = AtomicBool::new(false);
    let cases: &[(&str, &[u8])] = &[
        ("mono.ogg", MONO),
        ("stereo.ogg", STEREO),
        #[cfg(windows)]
        (
            "native.mp3",
            include_bytes!("../../../../fixtures/p09/synthetic.mp3"),
        ),
        #[cfg(windows)]
        (
            "native.flac",
            include_bytes!("../../../../fixtures/p09/synthetic.flac"),
        ),
        #[cfg(windows)]
        (
            "native.m4a",
            include_bytes!("../../../../fixtures/recognition/synthetic-aac.m4a"),
        ),
        #[cfg(windows)]
        (
            "native.mp4",
            include_bytes!("../../../../fixtures/recognition/synthetic-aac.mp4"),
        ),
    ];
    let range = Selection {
        start_us: 10001,
        end_us: Some(30001),
    };
    for &(name, raw) in cases {
        let path = folder.file(name, raw);
        for request in [whole(), range] {
            let before = prepare(&path, request, &stop).unwrap();
            let after = prepare_verified(&path, request, &stop).unwrap();
            assert_eq!(before.bytes, after.bytes);
            assert_eq!(
                (before.span, before.codec, before.channels),
                (after.span, after.codec, after.channels)
            );
            assert_eq!(after.original_bytes, raw.len() as u64);
            assert_eq!(
                after.original_digest,
                pianino_midi::project_file::sha256(raw)
            );
            assert_eq!(fs::read(&path).unwrap(), raw);
        }
        assert!(prepare_verified(&path, range, &AtomicBool::new(true)).is_err());
    }
}

#[test]
fn forced_disk_spill_matches_native_selected_pcm_on_every_available_codec() {
    let folder = Folder::new();
    let stop = AtomicBool::new(false);
    let cases: &[(&str, &[u8])] = &[
        ("mono.ogg", MONO),
        ("stereo.ogg", STEREO),
        #[cfg(windows)]
        (
            "native.mp3",
            include_bytes!("../../../../fixtures/p09/synthetic.mp3"),
        ),
        #[cfg(windows)]
        (
            "native.flac",
            include_bytes!("../../../../fixtures/p09/synthetic.flac"),
        ),
        #[cfg(windows)]
        (
            "native.m4a",
            include_bytes!("../../../../fixtures/recognition/synthetic-aac.m4a"),
        ),
        #[cfg(windows)]
        (
            "native.mp4",
            include_bytes!("../../../../fixtures/recognition/synthetic-aac.mp4"),
        ),
    ];
    for &(name, raw) in cases {
        let path = folder.file(name, raw);
        for request in [
            whole(),
            Selection {
                start_us: 10001,
                end_us: Some(30001),
            },
        ] {
            let before = prepare(&path, request, &stop).unwrap();
            let mut after =
                prepare_verified_into(&path, request, Spool::with_limit(44), &stop).unwrap();
            assert!(after.bytes.spilled());
            assert_eq!(after.bytes.byte_len(), before.bytes.len() as u64);
            assert_eq!(
                (after.span, after.codec, after.channels),
                (before.span, before.codec, before.channels)
            );
            let mut bytes = Vec::new();
            after.bytes.read_to_end(&mut bytes).unwrap();
            assert_eq!(bytes, before.bytes);
            assert_eq!(
                after.original_digest,
                pianino_midi::project_file::sha256(raw)
            );
            assert_eq!(fs::read(&path).unwrap(), raw);
        }
    }
}

#[test]
fn long_collector_uses_real_spool_and_exact_canonical_header_without_whole_pcm() {
    let stop = AtomicBool::new(false);
    let block = [-0.125f32; BLOCK * 2];
    let mut c = Collect::new_into(48000, 2, whole(), Spool::new()).unwrap();
    for _ in 0..512 {
        c.push(&block).unwrap();
    }
    let (mut result, span) = c.finish_into(&stop).unwrap();
    assert!(result.spilled());
    assert_eq!(span.end, (BLOCK * 512) as u64);
    assert_eq!(result.byte_len(), 44 + span.end * 8);
    let size = result.byte_len();
    validate_prepared_reader(&mut result, size, 2, span, &stop).unwrap();
    result.seek(SeekFrom::End(-4)).unwrap();
    let mut last = [0u8; 4];
    result.read_exact(&mut last).unwrap();
    assert_eq!(last, (-0.125f32).to_le_bytes());
}

#[test]
fn native_vorbis_single_descriptor_matches_the_three_pass_pcm_oracle() {
    use crate::acapella::audio::ogg::NativeReader;

    let folder = Folder::new();
    let stop = AtomicBool::new(false);
    for (name, raw) in [("mono.ogg", MONO), ("stereo.ogg", STEREO)] {
        let path = folder.file(name, raw);
        for frames in [1, 137, BLOCK] {
            let mut before = NativeReader::open_reference(&path, &stop).unwrap();
            let mut after = NativeReader::open_file(File::open(&path).unwrap(), &stop).unwrap();
            assert_eq!(before.rate(), after.rate());
            assert_eq!(before.channels(), after.channels());
            let samples = frames * usize::from(after.channels());
            let mut left = vec![0.; samples];
            let mut right = vec![0.; samples];
            let mut count = 0;
            loop {
                let a = before.read_frames(&mut left, &stop).unwrap();
                let b = after.read_frames(&mut right, &stop).unwrap();
                assert_eq!(a, b);
                assert!(
                    left.iter()
                        .zip(&right)
                        .all(|(a, b)| a.to_bits() == b.to_bits())
                );
                count += a;
                if a == 0 {
                    break;
                }
            }
            assert!(count > 0);
        }
    }
}

#[cfg(unix)]
#[test]
fn same_size_and_mtime_replacement_is_refused_and_decoder_stays_on_original_inode() {
    use crate::acapella::audio::ogg::NativeReader;

    let folder = Folder::new();
    let stop = AtomicBool::new(false);
    let path = folder.file("original.ogg", STEREO);
    let lease = Lease::open(&path, &stop).unwrap();
    let admitted = lease.file.try_clone().unwrap();
    let mut before = NativeReader::open_reference(&path, &stop).unwrap();
    let moved = folder.0.join("moved.ogg");
    fs::rename(&path, &moved).unwrap();
    let replacement = folder.file("original.ogg", &vec![0; STEREO.len()]);
    File::options()
        .write(true)
        .open(&replacement)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(lease.modified))
        .unwrap();
    assert_eq!(fs::metadata(&replacement).unwrap().len(), lease.bytes);
    assert_eq!(
        fs::metadata(&replacement).unwrap().modified().unwrap(),
        lease.modified
    );
    assert_eq!(lease.check(&stop), Err(CHANGED.into()));
    let mut after = NativeReader::open_file(admitted, &stop).unwrap();
    let mut left = [0.; 274];
    let mut right = [0.; 274];
    loop {
        let a = before.read_frames(&mut left, &stop).unwrap();
        let b = after.read_frames(&mut right, &stop).unwrap();
        assert_eq!(a, b);
        assert!(
            left.iter()
                .zip(&right)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
        if a == 0 {
            break;
        }
    }
    assert_eq!(fs::read(moved).unwrap(), STEREO);
}

#[cfg(windows)]
#[test]
fn recognition_lease_refuses_distinct_object_with_same_bytes_and_time() {
    let folder = Folder::new();
    let stop = AtomicBool::new(false);
    let path = folder.file("original.ogg", STEREO);
    let other = folder.file("other.ogg", STEREO);
    let alias = folder.0.join("alias.ogg");
    fs::hard_link(&path, &alias).unwrap();
    let mut lease = Lease::open(&path, &stop).unwrap();
    File::options()
        .write(true)
        .open(&other)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(lease.modified))
        .unwrap();
    assert!(crate::file_identity::reopen_same(&lease.file, &alias, true).is_ok());
    assert!(crate::file_identity::reopen_same(&lease.file, &other, true).is_err());
    assert_eq!(
        fs::metadata(&other).unwrap().modified().unwrap(),
        lease.modified
    );
    assert_eq!(fs::metadata(&other).unwrap().len(), lease.bytes);
    // Simulate the exact resolved-path/metadata state after a parent
    // redirect, not a claim of a real junction race on this runner.
    lease.path = other.clone();
    lease.canonical = fs::canonicalize(&other).unwrap();
    assert_eq!(lease.check(&stop), Err(CHANGED.into()));
    assert_eq!(fs::read(&path).unwrap(), STEREO);
    assert_eq!(fs::read(&other).unwrap(), STEREO);
    drop(lease);
    assert!(verify_encoded_source(&other, &stop).is_ok());
}
