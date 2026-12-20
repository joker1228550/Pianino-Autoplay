//! Generated with the unmodified M1.10 writer and renderer (d5ba4f3).
use pianino_midi::project_file;
use pianino_preview::{Preview, bank::Bank};

const SCORE: &[u8] = include_bytes!("../../../fixtures/p06-dusk.mid");
const SAVED: &[u8] = include_bytes!("../../../fixtures/p06-dusk.pianino");

#[test]
fn old_project_recovers_the_unedited_score_and_the_velocity_edit() {
    let project = project_file::decode(SAVED).unwrap().project;
    assert_eq!(project.bytes(), SCORE);
    assert_eq!(project.original(), &pianino_midi::parse(SCORE).unwrap());
    assert_eq!(project.original().notes.len(), 30);
    assert_eq!(project.original().notes[0].velocity, 80);
    assert_eq!(project.song().notes[0].velocity, 67);
    assert_eq!(project.edits().len(), 1);
}

#[test]
#[ignore = "requires the verified stock bank in PIANINO_LOOP_BANK"]
fn legacy_renders_are_byte_exact() {
    let project = project_file::decode(SAVED).unwrap().project;
    let bytes = std::fs::read(std::env::var_os("PIANINO_LOOP_BANK").unwrap()).unwrap();
    let bank = Bank::decode(&bytes).unwrap();
    for (song, expected) in [
        (
            project.original(),
            "4d6bb74f3181ab290a3214e0edfa806018d8b8723c2bdc120a4c8c9d59367a35",
        ),
        (
            project.song(),
            "48d777ddcb6436e1788403ab90af2356c43653a379aa65217b66772aec36fbcd",
        ),
    ] {
        let mut p = Preview::prepare(song, &bank).unwrap();
        assert_eq!(p.status().duration, 483_777);
        let mut out = vec![0; 483_777];
        p.play();
        for block in out.chunks_mut(397) {
            assert_eq!(p.render(block), block.len());
        }
        assert_eq!(p.clipped(), 0);
        let bytes: Vec<u8> = out.into_iter().flat_map(i16::to_le_bytes).collect();
        let digest: String = project_file::sha256(&bytes)
            .map(|n| format!("{n:02x}"))
            .concat();
        assert_eq!(digest, expected);
    }
}

#[test]
#[ignore = "requires the verified stock bank in PIANINO_LOOP_BANK"]
fn native_stereo_export_keeps_both_expressive_pedal_tails() {
    use pianino_preview::{Tone, compare, wav};
    use std::sync::atomic::AtomicBool;

    let bytes = std::fs::read(std::env::var_os("PIANINO_LOOP_BANK").unwrap()).unwrap();
    let bank = Bank::decode(&bytes).unwrap();
    let song = pianino_midi::parse(SCORE).unwrap();
    let cancel = AtomicBool::new(false);
    let levels = compare::analyze_stereo(&song, &bank, &cancel).unwrap();
    assert_eq!(levels.frames, [483_777, 493_920]);
    let mut preview = compare::plan(&song, &bank, levels, Tone::Expressive).unwrap();
    let mut pcm = vec![0; 493_920 * 2];
    preview.play();
    for block in pcm.chunks_mut(397 * 2) {
        assert_eq!(preview.render_stereo(block).unwrap(), block.len() / 2);
    }
    assert_eq!(preview.status().position, 493_920);
    assert_eq!(preview.clipped(), 0);
    assert!(pcm.chunks_exact(2).all(|frame| frame[0] == frame[1]));
    let tail = &pcm[483_777 * 2..];
    for channel in 0..2 {
        assert!(tail.chunks_exact(2).any(|frame| frame[channel] != 0));
    }
    let mut header = Vec::new();
    wav::header_stereo(&mut header, 493_920).unwrap();
    assert_eq!(header.len(), 44);
    assert_eq!(u16::from_le_bytes(header[22..24].try_into().unwrap()), 2);
    assert_eq!(
        u32::from_le_bytes(header[28..32].try_into().unwrap()),
        176_400
    );
    assert_eq!(u16::from_le_bytes(header[32..34].try_into().unwrap()), 4);
    assert_eq!(
        u32::from_le_bytes(header[40..44].try_into().unwrap()) as usize,
        pcm.len() * 2
    );
}
