use super::*;
use pianino_neon::recognition_source::Codec;

const URL: &str = "https://media.example.org/score.wav?token=hidden";
const VIDEO_ID: &str = "aB_cD-efG12";

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!(
            "pianino-link-test-{}-{}",
            std::process::id(),
            TICKET.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&base).unwrap();
        Self(fs::canonicalize(base).unwrap())
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wav() -> Vec<u8> {
    let frames = 800u32;
    let mut bytes = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    bytes.extend_from_slice(&8000u32.to_le_bytes());
    bytes.extend_from_slice(&16000u32.to_le_bytes());
    bytes.extend_from_slice(&[2, 0, 16, 0]);
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(frames * 2).to_le_bytes());
    for n in 0..frames {
        bytes.extend_from_slice(&(n as i16).to_le_bytes());
    }
    let size = (bytes.len() - 8) as u32;
    bytes[4..8].copy_from_slice(&size.to_le_bytes());
    bytes
}

fn only_target(temp: &Temp) {
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1);
}

#[test]
fn direct_formats_and_private_query_are_parsed_without_network() {
    for (ext, expected) in [
        ("WAV", Format::Wav),
        ("mp3", Format::Compressed(Codec::Mp3)),
        ("flac", Format::Compressed(Codec::Flac)),
        ("OGG", Format::Compressed(Codec::Vorbis)),
        ("M4A", Format::Compressed(Codec::M4aAac)),
        ("mp4", Format::Compressed(Codec::Mp4Aac)),
    ] {
        let Link::Direct { address, format } =
            parse(&format!("https://Media.Example.org:443/a.{ext}?key=%23x")).unwrap()
        else {
            panic!("not direct")
        };
        assert_eq!(format, expected);
        assert_eq!(address.host, "media.example.org");
        assert!(address.path.ends_with("?key=%23x"));
    }
}

#[test]
fn non_public_or_ambiguous_sources_are_rejected() {
    for url in [
        "http://media.example.org/score.wav",
        "https://127.0.0.1/a.wav",
        "https://[::1]/a.wav",
        "https://user@media.example.org/a.wav",
        "https://host.local/a.wav",
        "https://a.org:444/a.wav",
        "https://a.org/a.wav#fragment",
        "https://a.org/a%xy.wav",
        "https://a.org/a.webm",
        "https://a.org/a.mid",
        "https://a.org/watch?file=a.wav",
        "file:///C:/a.wav",
        "https://a.org/a.wav\r\nHost: x",
    ] {
        assert!(parse(url).is_err(), "{url}");
    }
}

#[test]
fn youtube_identity_accepts_single_video_and_refuses_playlist_or_ambiguous_id() {
    for url in [
        format!("https://www.youtube.com/watch?v={VIDEO_ID}&t=15"),
        format!("https://music.youtube.com/watch?v={VIDEO_ID}&si=share"),
        format!("https://youtu.be/{VIDEO_ID}?si=share"),
        format!("https://www.youtube.com/shorts/{VIDEO_ID}"),
    ] {
        assert_eq!(parse(&url).unwrap(), Link::Youtube(VIDEO_ID.into()));
    }
    for url in [
        format!("https://www.youtube.com/watch?v={VIDEO_ID}&list=PL123"),
        format!("https://www.youtube.com/watch?v={VIDEO_ID}&v={VIDEO_ID}"),
        format!("https://www.youtube.com/watch?v={VIDEO_ID}&%6cist=PL123"),
        format!("https://youtu.be/{VIDEO_ID}?v={VIDEO_ID}"),
        format!("https://youtu.be/{VIDEO_ID}/extra"),
        "https://www.youtube.com/playlist?list=PL123".into(),
        "https://www.youtube.com/watch?v=short".into(),
    ] {
        assert!(parse(&url).is_err(), "{url}");
    }
}

#[test]
fn network_status_is_not_confused_with_full_audio() {
    for status in [206, 301, 302, 303, 307, 308, 401, 403, 404, 410, 429, 503] {
        assert!(body(http::response(status, wav())).is_err());
    }
    assert!(body(http::response(200, Vec::new())).is_err());
    let bytes = wav();
    assert_eq!(body(http::response(200, bytes.clone())).unwrap(), bytes);
}

#[test]
fn full_wav_is_verified_and_published_exactly_once() {
    let temp = Temp::new();
    let target = temp.0.join("score.wav");
    let stop = AtomicBool::new(false);
    let bytes = wav();
    let receipt = download(URL, &target, &stop, |address, _| {
        assert_eq!(address.host, "media.example.org");
        Ok(http::response(200, bytes.clone()))
    })
    .unwrap();
    assert_eq!(receipt.bytes, bytes.len());
    assert_eq!(receipt.digest, sha256(&bytes));
    assert_eq!(fs::read(&target).unwrap(), bytes);
    only_target(&temp);
    assert!(download(URL, &target, &stop, |_, _| panic!("must not fetch")).is_err());
    assert_eq!(fs::read(&target).unwrap(), bytes);
}

#[test]
fn bad_pcm_wrong_extension_video_and_cancel_do_not_publish() {
    let temp = Temp::new();
    let target = temp.0.join("score.wav");
    let stop = AtomicBool::new(false);
    assert!(
        download(URL, &target, &stop, |_, _| {
            Ok(http::response(200, b"not audio".to_vec()))
        })
        .is_err()
    );
    assert!(
        download(URL, &temp.0.join("wrong.mp3"), &stop, |_, _| {
            panic!("must not fetch")
        })
        .is_err()
    );
    assert!(
        download(
            &format!("https://youtu.be/{VIDEO_ID}"),
            &target,
            &stop,
            |_, _| panic!("must not fetch")
        )
        .is_err()
    );
    assert!(
        download(URL, &target, &stop, |_, stop| {
            stop.store(true, Ordering::Release);
            Ok(http::response(200, wav()))
        })
        .is_err()
    );
    assert!(download(URL, &target, &stop, |_, _| panic!("must not fetch")).is_err());
    assert!(!target.exists());
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 0);
}

#[test]
fn late_destination_collision_does_not_replace_user_file() {
    let temp = Temp::new();
    let target = temp.0.join("score.wav");
    let stop = AtomicBool::new(false);
    assert!(
        download(URL, &target, &stop, |_, _| {
            fs::write(&target, b"existing user file").unwrap();
            Ok(http::response(200, wav()))
        })
        .is_err()
    );
    assert_eq!(fs::read(&target).unwrap(), b"existing user file");
    only_target(&temp);
}

#[test]
fn private_pipe_requires_explicit_start_and_any_later_input_revokes_it() {
    assert!(authorize(&b"S"[..]).is_ok());
    assert!(authorize(&b""[..]).is_err());
    assert!(authorize(&b"C"[..]).is_err());
    for input in [&b""[..], &b"C"[..], &b"S"[..]] {
        let stop = AtomicBool::new(false);
        watch_cancel(input, &stop);
        assert!(stop.load(Ordering::Acquire));
    }
}

#[test]
fn private_request_is_bounded_and_keeps_cancel_byte_for_the_monitor() {
    let mut packet = link_input::packet(URL).unwrap();
    packet.push(b'C');
    let mut reader = std::io::Cursor::new(packet.clone());
    assert_eq!(link_input::read_packet(&mut reader).unwrap(), URL);
    let mut marker = [0];
    reader.read_exact(&mut marker).unwrap();
    assert_eq!(marker, [b'C']);
    for invalid in [
        vec![b'S'],
        vec![b'S', 0, 0],
        vec![b'S', 1, 32],
        vec![b'X', 1, 0, b'a'],
        packet[..packet.len() - 2].to_vec(),
    ] {
        assert!(link_input::read_packet(&invalid[..]).is_err());
    }
    assert!(link_input::packet("https://youtu.be/aB_cD-efG12").is_err());
}

#[test]
fn downloaded_ogg_and_native_compressed_inputs_keep_exact_encoded_bytes() {
    let temp = Temp::new();
    let stop = AtomicBool::new(false);
    let mut cases: Vec<(&str, &[u8])> = vec![(
        "ogg",
        include_bytes!("../../../../../../fixtures/p09/stereo-22050.ogg"),
    )];
    if cfg!(windows) {
        cases.extend([
            (
                "mp3",
                &include_bytes!("../../../../../../fixtures/p09/synthetic.mp3")[..],
            ),
            (
                "flac",
                &include_bytes!("../../../../../../fixtures/p09/synthetic.flac")[..],
            ),
        ]);
    }
    for (extension, bytes) in cases {
        let target = temp.0.join(format!("score.{extension}"));
        let url = format!("https://media.example.org/score.{extension}");
        let receipt = download(&url, &target, &stop, |_, _| {
            Ok(http::response(200, bytes.to_vec()))
        })
        .unwrap();
        assert_eq!(receipt.bytes, bytes.len());
        assert_eq!(receipt.digest, sha256(bytes));
        assert_eq!(fs::read(&target).unwrap(), bytes);
    }
    let bad = temp.0.join("truncated.ogg");
    let bytes = include_bytes!("../../../../../../fixtures/p09/stereo-22050.ogg");
    assert!(
        download(
            "https://media.example.org/truncated.ogg",
            &bad,
            &stop,
            |_, _| { Ok(http::response(200, bytes[..bytes.len() - 1].to_vec())) }
        )
        .is_err()
    );
    assert!(!bad.exists());
}

#[test]
fn private_target_must_be_outside_the_actual_queue_directory() {
    let temp = Temp::new();
    let root = temp.0.join("Queue");
    fs::create_dir(&root).unwrap();
    assert!(outside_queue(&root, &root.join("score.wav")).is_err());
    assert!(outside_queue(&root, &root.join("sub").join("score.wav")).is_err());
    #[cfg(windows)]
    assert!(outside_queue(&root, &temp.0.join("queue").join("score.wav")).is_err());
    assert!(outside_queue(&root, &temp.0.join("score.wav")).is_ok());
}

#[test]
fn interrupted_stream_keeps_no_partial_publication_and_retry_uses_fresh_stage() {
    let temp = Temp::new();
    let target = temp.0.join("score.wav");
    let stop = AtomicBool::new(false);
    let bytes = wav();
    let mut reports = Vec::new();
    let result = download_stream(
        URL,
        &target,
        &stop,
        |_, stop, sink| {
            (sink.progress)(0, Some(bytes.len()));
            sink.output.write_all(&bytes[..100]).unwrap();
            stop.store(true, Ordering::Release);
            assert!(sink.output.write_all(&bytes[100..]).is_err());
            Err("connection interrupted".into())
        },
        |line| reports.push(line.to_owned()),
    );
    assert_eq!(result.unwrap_err(), CANCEL);
    assert!(!target.exists());
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 0);
    assert_eq!(
        reports,
        [format!(
            "link-progress=receive;bytes=0;total={}",
            bytes.len()
        )]
    );
    stop.store(false, Ordering::Release);
    reports.clear();
    let receipt = download_stream(
        URL,
        &target,
        &stop,
        |_, _, sink| {
            (sink.progress)(0, None);
            sink.output.write_all(&bytes).unwrap();
            (sink.progress)(bytes.len(), None);
            Ok((http::response(200, Vec::new()), bytes.len()))
        },
        |line| reports.push(line.to_owned()),
    )
    .unwrap();
    assert_eq!(receipt.digest, sha256(&bytes));
    assert_eq!(
        reports,
        [
            "link-progress=receive;bytes=0;total=unknown".to_owned(),
            format!("link-progress=receive;bytes={};total=unknown", bytes.len()),
            format!("link-progress=validate;bytes={}", bytes.len()),
            format!("link-progress=publish;bytes={}", bytes.len()),
        ]
    );
    assert_eq!(fs::read(&target).unwrap(), bytes);
    only_target(&temp);
}

#[test]
fn cancelling_at_validation_never_publishes_the_verified_download() {
    let temp = Temp::new();
    let target = temp.0.join("score.wav");
    let stop = AtomicBool::new(false);
    let bytes = wav();
    let result = download_stream(
        URL,
        &target,
        &stop,
        |_, _, sink| {
            (sink.progress)(0, Some(bytes.len()));
            sink.output.write_all(&bytes).unwrap();
            (sink.progress)(bytes.len(), Some(bytes.len()));
            Ok((http::response(200, Vec::new()), bytes.len()))
        },
        |line| {
            if line.starts_with("link-progress=validate;") {
                stop.store(true, Ordering::Release);
            }
        },
    );
    assert_eq!(result.unwrap_err(), CANCEL);
    assert!(!target.exists());
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 0);
}

#[test]
fn large_original_stream_and_long_source_are_not_a_full_analysis_request() {
    // 72 MiB of deterministic PCM16 at 8 kHz is over the previous
    // network ceiling and over 30 minutes, but below three hours.
    // Generate bounded blocks; do not hold a complete encoded image.
    let folder = Temp::new();
    let target = folder.0.join("long.wav");
    let stop = AtomicBool::new(false);
    let pcm = 72 * 1024 * 1024usize;
    let total = pcm + 44;
    let mut header = wav()[..44].to_vec();
    header[4..8].copy_from_slice(&((total - 8) as u32).to_le_bytes());
    header[24..28].copy_from_slice(&8000u32.to_le_bytes());
    header[28..32].copy_from_slice(&16000u32.to_le_bytes());
    header[40..44].copy_from_slice(&(pcm as u32).to_le_bytes());
    let chunk = [0u8; 65536];
    let mut expected = Sha256::new();
    expected.update(&header).unwrap();
    let mut progress = Vec::new();
    let result = download_stream(
        URL,
        &target,
        &stop,
        |_, _, sink| {
            (sink.progress)(0, Some(total));
            sink.output.write_all(&header).unwrap();
            let mut done = 44;
            for _ in 0..pcm / chunk.len() {
                sink.output.write_all(&chunk).unwrap();
                expected.update(&chunk).unwrap();
                done += chunk.len();
                (sink.progress)(done, Some(total));
            }
            Ok((http::response(200, Vec::new()), done))
        },
        |line| progress.push(line.to_owned()),
    )
    .unwrap();
    assert_eq!(result.bytes, total);
    assert_eq!(result.digest, expected.finish());
    assert_eq!(result.geometry.frames, (pcm / 2) as u64);
    assert_eq!(result.geometry.channels, 1);
    assert!(result.geometry.selection(None).is_err());
    assert!(
        result
            .geometry
            .selection(Some(pianino_neon::recognition_selection::Selection {
                start_us: 3_600_000_000,
                end_us: Some(3_601_000_000)
            }))
            .is_ok()
    );
    assert!(source_info(&result).contains(&format!("source.frames={}\n", pcm / 2)));
    assert_eq!(fs::metadata(&target).unwrap().len(), total as u64);
    let mut file = File::open(&target).unwrap();
    let layout =
        pianino_recognition::audio::validate_native_source(&mut file, total as u64, &stop).unwrap();
    assert!(layout.frames > 1800 * 8000);
    assert!(layout.frames <= 10800 * 8000);
    assert!(
        progress
            .iter()
            .any(|line| line == &receive_label(total, Some(total)))
    );
    assert_eq!(
        progress.last().unwrap(),
        &format!("link-progress=publish;bytes={total}")
    );
    only_target(&folder);
}

#[test]
fn absolute_512_mib_source_boundary_is_structural_and_rejects_oversize() {
    let folder = Temp::new();
    let target = folder.0.join("boundary.wav");
    let stop = AtomicBool::new(false);
    let total = LIMIT;
    let mut header = wav()[..44].to_vec();
    header[4..8].copy_from_slice(&((total - 8) as u32).to_le_bytes());
    // 44.1 kHz PCM16: 512 MiB is within the source duration bound.
    header[24..28].copy_from_slice(&44100u32.to_le_bytes());
    header[28..32].copy_from_slice(&88200u32.to_le_bytes());
    header[40..44].copy_from_slice(&((total - 44) as u32).to_le_bytes());
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&target)
        .unwrap();
    file.write_all(&header).unwrap();
    file.set_len(total as u64).unwrap();
    let layout =
        pianino_recognition::audio::validate_native_source(&mut file, total as u64, &stop).unwrap();
    assert_eq!(layout.frames, ((total - 44) / 2) as u64);
    assert!(
        pianino_recognition::audio::validate_native_source(&mut file, total as u64 + 1, &stop)
            .is_err()
    );
    assert!(check_body(200, LIMIT).is_ok());
    assert!(check_body(200, LIMIT + 1).is_err());
}
