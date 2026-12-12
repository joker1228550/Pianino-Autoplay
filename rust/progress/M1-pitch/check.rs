//! Reproduce the release-only checks from the rust/ directory. No third party dependencies.
#![forbid(unsafe_code)]
use pianino_midi::{Note, parse};
use pianino_recognition::{Model, SAMPLE_RATE, audio, decode, frame_sample, frames_for, writer};
use std::{env, fs, path::Path, sync::atomic::AtomicBool, time::Instant};

// A true note may only be used once. Seek an augmenting path even for
// equal-pitch repetitions with overlapping 50 ms windows.
fn assign(
    src: &[Note],
    pred: &[Note],
    i: usize,
    ends: bool,
    used: &mut [bool],
    owner: &mut [Option<usize>],
) -> bool {
    let a = &src[i];
    for (j, b) in pred.iter().enumerate() {
        if used[j] || a.pitch != b.pitch || a.start_us.abs_diff(b.start_us) > 50_000 {
            continue;
        }
        if ends && a.end_us.abs_diff(b.end_us) > 50_000.max((a.end_us - a.start_us) / 5) {
            continue;
        }
        used[j] = true;
        if owner[j].is_none_or(|k| assign(src, pred, k, ends, used, owner)) {
            owner[j] = Some(i);
            return true;
        }
    }
    false
}
fn main() {
    let args = env::args().skip(1).collect::<Vec<_>>();
    assert!(
        (2..=3).contains(&args.len()),
        "MODEL.onnx dusk.wav [synthetic-piano3173.wav]"
    );
    let cancel = AtomicBool::new(false);
    let model = Model::open(Path::new(&args[0])).unwrap();
    let pcm = audio::read_wav(Path::new(&args[1]), &cancel).unwrap();
    assert_eq!(pcm.len(), 241889);
    let start = Instant::now();
    let notes = model.recognize(&pcm, &cancel, |_, _| {}).unwrap();
    let result = writer::basic(&notes, pcm.len() as f64 / SAMPLE_RATE as f64).unwrap();
    assert_eq!(result, fs::read("fixtures/p06-transcribed.mid").unwrap());
    let original = parse(&fs::read("fixtures/p06-dusk.mid").unwrap()).unwrap();
    let restored = parse(&result).unwrap();
    println!(
        "Dusk MIDI identical, elapsed {:.3}s",
        start.elapsed().as_secs_f64()
    );
    for ends in [false, true] {
        let mut owner = vec![None; notes.len()];
        let n = (0..original.notes.len())
            .filter(|&i| {
                assign(
                    &original.notes,
                    &restored.notes,
                    i,
                    ends,
                    &mut vec![false; notes.len()],
                    &mut owner,
                )
            })
            .count();
        let expected = original.notes.len();
        let got = notes.len();
        println!(
            "ends={ends} correct={n}/{expected} extra={} F1={:.4}",
            got - n,
            2. * n as f64 / (expected + got) as f64
        );
        assert_eq!((expected, got, n), (30, 53, if ends { 15 } else { 30 }));
    }
    let Some(path) = args.get(2) else { return };
    let input = fs::read(path).unwrap();
    let digest = pianino_midi::project_file::sha256(&input)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    assert_eq!(
        digest,
        "996f6f4a327e031af2dd39cfd4120f45e4457a81055f10eb7510414e7a4e6cc0"
    );
    let src = audio::read_wav(Path::new(path), &cancel).unwrap();
    let legacy = model.recognize(&src, &cancel, |_, _| {}).unwrap();
    assert_eq!(
        writer::basic(&legacy, 10.).unwrap(),
        fs::read("fixtures/basic-pitch.mid").unwrap()
    );
    let mut long = src.repeat(180);
    assert_eq!(long.len(), 1800 * SAMPLE_RATE);
    let end = long.len();
    for (i, v) in long[end - 8820..].iter_mut().enumerate() {
        *v = (i as f32 * std::f32::consts::TAU * 880. / 22050.).sin() * 0.24
    }
    let t = Instant::now();
    let maps = model
        .infer(&long, &cancel, |i, total| {
            if i % 100 == 0 || i == total {
                println!("{i}/{total}")
            }
        })
        .unwrap();
    let frames = maps.notes.len();
    assert_eq!(frames, frames_for(end));
    assert_eq!(frames, 155845);
    assert!(frame_sample(frames - 1) < end && frame_sample(frames) >= end);
    let notes = decode::decode(maps.notes, maps.onsets, &long, &cancel).unwrap();
    let midi = writer::basic(&notes, 1800.).unwrap();
    let song = parse(&midi).unwrap();
    assert_eq!(song.notes.len(), notes.len());
    let last = notes.last().unwrap();
    assert_eq!(last.pitch, 81);
    assert!((last.start - 1799.6).abs() <= 0.05);
    assert!(last.end > 1799.95 && last.end <= 1800.);
    println!(
        "{} notes, final note {last:?}, {:.3}s",
        notes.len(),
        t.elapsed().as_secs_f64()
    );
}
