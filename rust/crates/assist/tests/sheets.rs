use pianino_assist::majestic::{Key, Tempo, prepare};
use pianino_midi::Project;
#[test]
fn no_synthetic_grid_and_no_new_attacks_after_export() {
    let layout = std::array::from_fn(|i| {
        (36..=96).contains(&i).then_some(Key {
            code: i as u8,
            shift: false,
        })
    });
    let bytes = include_str!("../../../fixtures/t05-dusk.autoplay");
    let a = Project::open(bytes.as_bytes()).unwrap();
    let r = prepare(&a, &layout, Tempo::Keep).unwrap();
    assert_eq!(r.report.speed, 100);
    assert_eq!(r.report.added, 6);
    assert_eq!(r.song.notes.len(), 30);
    let m = r.midi().unwrap();
    let again = prepare(&Project::new(m).unwrap(), &layout, Tempo::Keep).unwrap();
    assert_eq!(again.report.restored, 6);
    assert_eq!(again.midi().unwrap(), m);
    // Two authored attacks, at 0s and 1s. Without a real beat grid,
    // neither a first pass nor a restart should infer 2s and 4s repeats.
    let doc = r#"Version: 3.2
{"Format":"3.2","Notes":"as","NormalDelayMs":200,"FastDelayMs":100,"SingleKeyHoldMs":25,
"ChordInternalDelayMs":8,"MaxNotesPerBurst":5,"BurstGapMs":15,"Delays":[],"Mappings":[],
"TimedNotes":[{"StartMs":0,"DurationMs":7000,"MidiNoteNumber":71,"Velocity":64,"Character":"a"},
{"StartMs":1000,"DurationMs":50,"MidiNoteNumber":72,"Velocity":60,"Character":"s"}],
"MidiEvents":[],"DurationMs":7000,"TimingReferenceNormalMs":200}"#;
    let p = Project::open(doc.as_bytes()).unwrap();
    let r = prepare(&p, &layout, Tempo::Keep).unwrap();
    assert_eq!(r.report.added, 0);
    let m = r.midi().unwrap();
    assert_eq!(
        prepare(&Project::new(m).unwrap(), &layout, Tempo::Keep)
            .unwrap()
            .midi()
            .unwrap(),
        m
    );
}
