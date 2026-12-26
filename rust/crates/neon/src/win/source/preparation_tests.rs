use super::*;
use pianino_midi::Edit;
use pianino_preview::Tone;

fn bank() -> Arc<Bank> {
    let mut bytes = b"PNPIANO1".to_vec();
    bytes.extend(44_100_i32.to_le_bytes());
    bytes.extend(66_i32.to_le_bytes());
    bytes.extend(0.6_f64.to_le_bytes());
    for (low, high) in [(1, 80), (81, 127)] {
        for region in 0..33_i32 {
            let first = 21 + region * 88 / 33;
            let last = 20 + (region + 1) * 88 / 33;
            for n in [first, last, first, low, high, -1, -1, 2] {
                bytes.extend(n.to_le_bytes());
            }
            bytes.extend(0_f64.to_le_bytes());
            bytes.extend(1_f64.to_le_bytes());
            bytes.extend(100_i16.to_le_bytes());
            bytes.extend((-100_i16).to_le_bytes());
        }
    }
    Arc::new(Bank::decode(&bytes).unwrap())
}

fn project(channel: u8, bank: u8) -> Project {
    let body = [
        0,
        176 | channel,
        0,
        bank,
        0,
        192 | channel,
        0,
        0,
        144 | channel,
        46,
        100,
        100,
        128 | channel,
        46,
        0,
        0,
        255,
        47,
        0,
    ];
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x56\x22MTrk".to_vec();
    bytes.extend((body.len() as u32).to_be_bytes());
    bytes.extend(body);
    Project::new(&bytes).unwrap()
}

#[test]
fn missing_audio_bank_prepares_an_editable_document_and_keeps_saved_source_bytes() {
    let bank = bank();
    let mut project = project(0, 12);
    let source = project.bytes().to_vec();
    let original = project.original().clone();
    let prepared = PreparedDocument::new(&project, bank.clone(), Tone::Classic).unwrap();
    assert_eq!(prepared.song, *project.song());
    assert_eq!(prepared.duration, 100);
    assert!(prepared.practice.is_none());
    assert!(Preview::prepare(&prepared.song, &bank).is_err());
    project
        .set(&[(
            project.ids()[0],
            Edit {
                transpose: 1,
                ..Edit::default()
            },
        )])
        .unwrap();
    let updated = PreparedDocument::new(&project, bank, Tone::Classic).unwrap();
    assert_eq!(updated.song.notes[0].pitch, 47);
    let saved = project_file::encode_layers(&project, [None, None], 0, "source.mid").unwrap();
    let loaded = project_file::decode(&saved).unwrap();
    assert_eq!(loaded.project.bytes(), source);
    assert_eq!(loaded.project.original(), &original);
}

#[test]
fn ordinary_document_preparation_keeps_percussion_and_its_real_rendered_tail() {
    let project = project(9, 0);
    let source = project.bytes().to_vec();
    let prepared = PreparedDocument::new(&project, bank(), Tone::Expressive).unwrap();
    assert_eq!(prepared.song.notes.len(), 1);
    assert_eq!(prepared.song.notes[0].channel, 9);
    assert_eq!(prepared.duration, 28_665);
    assert!(prepared.practice.is_none());
    assert_eq!(project.bytes(), source);
}

#[test]
fn owner_assist_chord_fixture_has_both_fixed_parts_and_preserves_source() {
    let encoded = include_str!("../../../../../fixtures/owner-assist-chords.hex").trim();
    let data: Vec<u8> = (0..encoded.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&encoded[i..i + 2], 16).unwrap())
        .collect();
    let project = Project::new(&data).unwrap();
    let prepared = PreparedDocument::with_training(
        &project,
        bank(),
        Tone::Classic,
        Some(StartupTraining {
            personal: false,
            level: "medium".into(),
            speed: 100,
            hints: true,
            fixed: true,
            keyboard: keys::Mapping::Virtual,
            skill: None,
        }),
    )
    .unwrap();
    let session = &prepared.practice.as_ref().unwrap().session;
    assert_eq!(session.assigned().len(), 12);
    assert!(session.fixed_song());
    assert!(session.assigned().iter().any(|&human| human));
    assert!(session.assigned().iter().any(|&human| !human));
    assert_eq!(project.bytes(), data);
}
