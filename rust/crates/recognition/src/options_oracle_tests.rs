//! Independent synthetic outputs from the pinned preserved Python worker.
//! See baseline/tools/recognition_options_oracle.py for provenance/reproduction.
use super::*;
use crate::options::Options;

const ORACLE: &str = include_str!("../../../fixtures/recognition/options-legacy.reference");

fn value<'a>(lines: &[&'a str], key: &str) -> &'a str {
    let prefix = format!("{key}=");
    let values: Vec<_> = lines
        .iter()
        .filter_map(|line| line.strip_prefix(&prefix))
        .collect();
    assert_eq!(values.len(), 1, "{key}");
    values[0]
}

fn f32hex(raw: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(raw, 16).unwrap())
}
fn f64hex(raw: &str) -> f64 {
    f64::from_bits(u64::from_str_radix(raw, 16).unwrap())
}
fn number(raw: &str) -> usize {
    raw.parse().unwrap()
}

fn pcm(lines: &[&str]) -> Vec<f32> {
    let mut pcm = vec![0.; number(value(lines, "samples"))];
    for line in lines.iter().filter_map(|line| line.strip_prefix("pcm=")) {
        let parts: Vec<_> = line.split(',').collect();
        assert_eq!(parts.len(), 3);
        pcm[number(parts[0])..number(parts[1])].fill(f32hex(parts[2]));
    }
    pcm
}

fn wav(pcm: &[f32], rate: u32) -> Vec<u8> {
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + pcm.len() as u32 * 4).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(3u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(rate.to_le_bytes());
    bytes.extend((rate * 4).to_le_bytes());
    bytes.extend(4u16.to_le_bytes());
    bytes.extend(32u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend((pcm.len() as u32 * 4).to_le_bytes());
    for sample in pcm {
        bytes.extend(sample.to_le_bytes());
    }
    bytes
}

#[test]
fn explicit_basic_pitch_options_match_preserved_legacy_notes_and_midi() {
    let mut cases = 0;
    let stop = AtomicBool::new(false);
    assert!(ORACLE.starts_with("PN-RECOGNITION-OPTIONS-ORACLE-1\narchive=b1fd0839"));
    for section in ORACLE.split("\ncase=").skip(1) {
        let lines: Vec<_> = section.lines().take_while(|line| *line != "end").collect();
        let name = lines[0];
        let Options::BasicPitch(options) = Options::decode(value(&lines, "options")).unwrap()
        else {
            panic!("expected Basic Pitch");
        };
        let mut frames = vec![[0.; 88]; number(value(&lines, "frames"))];
        let mut onsets = frames.clone();
        for line in lines.iter().filter_map(|line| line.strip_prefix("span=")) {
            let p: Vec<_> = line.split(',').collect();
            assert_eq!(p.len(), 5);
            for row in &mut frames[number(p[0])..number(p[1])] {
                row[number(p[2])] = f32hex(p[3]);
            }
            onsets[number(p[0])][number(p[2])] = f32hex(p[4]);
        }
        let pcm = pcm(&lines);
        let expected: Vec<_> = lines
            .iter()
            .filter_map(|line| line.strip_prefix("note="))
            .map(|line| {
                let p: Vec<_> = line.split(',').collect();
                Note {
                    start: f64hex(p[0]),
                    end: f64hex(p[1]),
                    pitch: number(p[2]) as u8,
                    velocity: number(p[3]) as u8,
                }
            })
            .collect();
        let notes =
            decode::with_options(frames.clone(), onsets.clone(), &pcm, &stop, options).unwrap();
        assert_eq!(notes, expected, "legacy case {name}");
        let midi = writer::basic(&notes, pcm.len() as f64 / 22050.).unwrap();
        let hex: String = midi.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(hex, value(&lines, "midi"), "legacy MIDI {name}");
        if name == "defaults" {
            assert_eq!(
                decode::decode(frames, onsets, &pcm, &stop).unwrap(),
                expected
            );
        }
        cases += 1;
    }
    assert_eq!(cases, 14);
}

#[test]
fn dettato_quiet_ending_matches_legacy_44100_filter_including_disabled_and_scaled() {
    let mut cases = 0;
    let stop = AtomicBool::new(false);
    for section in ORACLE.split("\ntail=").skip(1) {
        let lines: Vec<_> = section.lines().take_while(|line| *line != "end").collect();
        let bytes = wav(&pcm(&lines), 44100);
        let mut source = audio::SourceBytes::open(&bytes, &stop).unwrap();
        let onsets: Vec<_> = lines
            .iter()
            .filter_map(|line| line.strip_prefix("onset="))
            .map(f64hex)
            .collect();
        let result = quiet_tail::keep(
            onsets.into_iter(),
            &mut source,
            &stop,
            value(&lines, "enabled") == "1",
        )
        .unwrap();
        let actual: String = result
            .iter()
            .map(|&kept| if kept { '1' } else { '0' })
            .collect();
        assert_eq!(actual, value(&lines, "keep"), "legacy tail {}", lines[0]);
        cases += 1;
    }
    assert_eq!(cases, 4);
}

#[test]
fn quiet_ending_rejects_bad_onsets_and_cancellation_and_converts_native_source_rate() {
    let stop = AtomicBool::new(false);
    for rate in [8000, 22050, 32000, 44100, 48000, 192000] {
        let bytes = wav(&vec![0.; rate as usize], rate);
        let mut source = audio::SourceBytes::open(&bytes, &stop).unwrap();
        assert_eq!(
            quiet_tail::keep([0.2, 0.9].into_iter(), &mut source, &stop, true).unwrap(),
            [false, false]
        );
        assert_eq!(
            quiet_tail::keep([0.2, 0.9].into_iter(), &mut source, &stop, false).unwrap(),
            [true, true]
        );
        assert!(quiet_tail::keep([f64::NAN].into_iter(), &mut source, &stop, true).is_err());
        assert!(quiet_tail::keep([2.].into_iter(), &mut source, &stop, true).is_err());
        assert!(
            quiet_tail::keep(
                [0.2].into_iter(),
                &mut source,
                &AtomicBool::new(true),
                false
            )
            .is_err()
        );
    }
}
