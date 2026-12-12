//! Offline matrix on the verified stock bank. Only aggregate results leave the probe.
use pianino_midi::{Project, Song, project_file::sha256};
use pianino_preview::{Preview, State, Tone, bank::Bank, scaled_frame};
use std::fs;

const TONES: [Tone; 2] = [Tone::Classic, Tone::Expressive];
const COUNT: usize = 128;

fn read(id: usize) -> Project {
    Project::open(&fs::read(format!("{id:03}")).unwrap()).unwrap()
}

fn base(song: &Song, bank: &Bank, tone: Tone) -> u64 {
    Preview::prepare_queue(song, bank, 100, tone)
        .unwrap()
        .status()
        .duration
}

fn prepare<'a>(
    song: &Song,
    bank: &'a Bank,
    tone: Tone,
    speed: u8,
    source: u64,
) -> (Preview<'a>, u64) {
    let mut p = Preview::prepare_queue(song, bank, speed, tone).unwrap();
    assert!(!p.monitoring());
    p.pad_to(scaled_frame(source, speed)).unwrap();
    p.protect_peaks();
    let anchor = scaled_frame(source / 2, speed);
    // The midpoint is measured before tempo scaling, including the original release.
    assert_eq!(
        anchor,
        ((source / 2) as f64 * 100. / f64::from(speed)).round() as u64
    );
    (p, anchor)
}

// Render without seeking, then compare every remaining sample from the cue.
// Different block sizes also exercise boundaries between device writes.
fn compare(mut p: Preview<'_>, anchor: u64) -> u64 {
    let mut pcm = vec![0i16; p.status().duration as usize];
    p.play();
    for block in pcm.chunks_mut(449) {
        assert_eq!(p.render(block), block.len());
    }
    assert_eq!(p.status().state, State::Finished);
    let suffix = &pcm[anchor as usize..];
    assert!(suffix.iter().any(|&n| n != 0));
    p.seek(anchor).unwrap();
    p.play();
    let mut buf = [0; 937];
    for part in suffix.chunks(buf.len()) {
        assert_eq!(p.render(&mut buf), part.len());
        assert!(part == &buf[..part.len()], "PCM differs after cue");
    }
    assert_eq!(p.status().state, State::Finished);
    assert_eq!(p.clipped(), 0);
    suffix.len() as u64
}

fn main() {
    let bank = Bank::decode(&fs::read("bank.bin").unwrap()).unwrap();
    let counts = fs::read_to_string("counts").unwrap();
    let mut durations = Vec::new();
    let mut pcm = Vec::new();
    let mut attacks = 0;
    let mut passed = 0;
    for (i, expected) in counts.lines().enumerate() {
        let id = i + 1;
        let project = read(id);
        let song = project.song();
        assert_eq!(song.notes.len(), expected.parse::<usize>().unwrap());
        attacks += song.notes.len();
        for tone in TONES {
            let source = base(song, &bank, tone);
            if tone == Tone::Classic {
                durations.push((source, id));
            }
            for speed in (50..=150).step_by(5) {
                let (mut p, anchor) = prepare(song, &bank, tone, speed, source);
                p.seek(anchor).unwrap();
                p.play();
                let mut block = [0; 64];
                assert_eq!(p.render(&mut block), block.len());
                assert_eq!(p.status().position, anchor + 64);
                pcm.extend(block.into_iter().flat_map(i16::to_le_bytes));
                passed += 1;
            }
        }
    }
    assert_eq!(
        (durations.len(), attacks, passed),
        (COUNT, 217_065, COUNT * 2 * 21)
    );
    let hash = sha256(&pcm).map(|b| format!("{b:02x}")).concat();
    println!("songs={COUNT} attacks={attacks} tones=2 speed_pct=50..150 step_pct=5");
    println!("midpoint_passed={passed} frames_each=64 pcm16le_sha256={hash}");

    durations.sort_unstable();
    let mut total = 0;
    for &(frames, id) in &durations[..3] {
        let project = read(id);
        let song = project.song();
        let mut samples = 0;
        for tone in TONES {
            let source = base(song, &bank, tone);
            for speed in (50..=150).step_by(5) {
                let (p, anchor) = prepare(song, &bank, tone, speed, source);
                samples += compare(p, anchor);
            }
        }
        println!("id={id:03} classic_frames_100={frames} suffixes=42 samples={samples}");
        total += samples;
    }
    println!("suffixes_passed=126 samples_compared={total} mismatches=0");
}
