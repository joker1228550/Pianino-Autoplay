use super::*;
use pianino_midi::Edit;

pub(super) fn bank() -> Bank {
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
    Bank::decode(&bytes).unwrap()
}
pub(super) fn project(body: &[u8]) -> Project {
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk".to_vec();
    bytes.extend(((body.len() + 4) as u32).to_be_bytes());
    bytes.extend(body);
    bytes.extend([0, 255, 47, 0]);
    Project::new(&bytes).unwrap()
}

#[test]
fn ordinary_audition_keeps_full_arrangement_and_training_projects_only_keyboard_notes() {
    let project = project(&[
        0, 0x99, 46, 90, 0, 0x90, 60, 80, 48, 0x89, 46, 0, 0, 0x80, 60, 0,
    ]);
    let untouched = project.bytes().to_vec();
    let bank = bank();
    let (full, duration) = prepare(project.song(), &bank, Tone::Classic, false).unwrap();
    assert_eq!(*full, *project.song());
    assert_eq!(
        duration,
        Preview::prepare(project.song(), &bank)
            .unwrap()
            .status()
            .duration
    );
    let (keys, _) = prepare(project.song(), &bank, Tone::Classic, true).unwrap();
    assert_eq!(keys.notes.len(), 1);
    assert_eq!(keys.notes[0].channel, 0);
    assert_eq!(project.bytes(), untouched);
}

#[test]
fn percussion_source_and_project_passage_keep_the_existing_zero_note_contract_and_bank_error() {
    let zero = project(&[0, 0x99, 46, 90, 0, 0x89, 46, 0]);
    let bank = bank();
    // The immutable source can be auditioned. The editor intentionally leaves
    // zero-length originals out of its active projection until repaired.
    let (_, duration) = prepare(zero.original(), &bank, Tone::Classic, false).unwrap();
    assert_eq!(duration, 28_665);
    assert!(zero.song().notes.is_empty());
    assert!(range(&zero, &zero, zero.ids(), duration, false).is_err());
    let drum = project(&[0, 0x99, 46, 90, 1, 0x89, 46, 0]);
    let (_, duration) = prepare(drum.song(), &bank, Tone::Classic, false).unwrap();
    assert_eq!(duration, 28_665);
    assert_eq!(
        range(&drum, &drum, drum.ids(), duration, false),
        Ok(0..28_665)
    );
    assert!(prepare(drum.song(), &bank, Tone::Classic, true).is_err());
    assert!(range(&drum, &drum, drum.ids(), duration, true).is_err());
    let unavailable = project(&[
        0, 0xb2, 0, 12, 0, 0xb2, 32, 3, 0, 0xc2, 68, 0, 0x92, 60, 90, 48, 0x82, 60, 0,
    ]);
    let unchanged = unavailable.bytes().to_vec();
    assert_eq!(
        prepare(unavailable.song(), &bank, Tone::Classic, false).unwrap_err(),
        "Нет локального банка MIDI 12:3; порт 0, канал 3, программа 68 (0–127)"
    );
    assert_eq!(unavailable.bytes(), unchanged);
}

#[test]
fn range_tracks_both_edits_exclusions_and_drums_without_changing_piano_bounds() {
    let mut a = project(&[
        0, 0x90, 60, 64, 48, 0x80, 60, 0, 48, 0x90, 65, 64, 96, 0x80, 65, 0, 96, 0x90, 67, 64, 48,
        0x80, 67, 0, 96, 0x99, 36, 64, 48, 0x89, 36, 0,
    ]);
    let [c, f, g, drum] = *a.ids() else {
        panic!("unexpected fixture");
    };
    assert_eq!(range(&a, &a, &[c], 200_000, false), Ok(0..37_485));
    let shift = |offset, length, excluded| Edit {
        offset,
        length: Some(length),
        excluded,
        ..Edit::default()
    };
    a.set(&[(c, shift(288, 288, false)), (g, shift(-288, 960, true))])
        .unwrap();
    let mut b = a.clone();
    b.set(&[(c, shift(288, 288, true)), (f, shift(96, 480, false))])
        .unwrap();
    let ids = [g, c, f, drum];
    assert_eq!(range(&a, &b, &ids, 200_000, false), Ok(7_350..180_810));
    assert_eq!(range(&b, &a, &ids, 158_760, false), Ok(7_350..158_760));
    assert_eq!(range(&a, &b, &[c], 200_000, false), Ok(51_450..158_760));
    assert_eq!(
        range(&a, &b, &[g, drum], 200_000, false),
        Ok(84_525..127_890)
    );
    assert!(range(&a, &b, &[g, drum], 200_000, true).is_err());
    assert!(range(&a, &b, &ids, 7_350, false).is_err());
    assert!(range(&a, &b, &[], 200_000, false).is_err());
    assert!(
        range(
            &a,
            &b,
            &[
                c,
                NoteId {
                    track: 1,
                    ordinal: 0
                }
            ],
            200_000,
            false
        )
        .is_err()
    );
}
