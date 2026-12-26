//! Exact provenance is an additional preparation guard, never acceptance or
//! permission to start a game. All inputs are existing synthetic exercises.
use pianino_assist::majestic::{self, Key, Layout, Profile, Tempo};
use pianino_midi::{Edit, Project};
use std::sync::Arc;

const MIDI: &[u8] = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\x80MTrk\x00\x00\x00\x0d\x00\x90\x3c\x40\x83\x00\x80\x3c\x00\x00\xff\x2f\x00";

fn layout() -> Layout {
    let mut layout = [None; 128];
    layout[60] = Some(Key {
        code: 20,
        shift: false,
    });
    layout
}

#[test]
fn prepared_review_requires_its_project_owner_and_exact_layout() {
    let project = Project::new(MIDI).unwrap();
    let layout = layout();
    let review = majestic::prepare(&project, &layout, Tempo::Keep).unwrap();
    assert!(review.matches_prepared_project(&project, &layout));
    assert!(review.matches_prepared_project(&project.clone(), &layout));
    assert!(!review.matches_prepared_project(&Project::new(MIDI).unwrap(), &layout));
    let mut changed = layout;
    changed[61] = Some(Key {
        code: 20,
        shift: true,
    });
    assert!(!review.matches_prepared_project(&project, &changed));
    let bare =
        majestic::review_song(project.song(), &layout, Tempo::Keep, Profile::Preparation).unwrap();
    assert_eq!(bare.song, review.song);
    assert!(!bare.matches_prepared_project(&project, &layout));
}

#[test]
fn sibling_edit_with_the_same_revision_cannot_claim_the_review() {
    let original = Project::new(MIDI).unwrap();
    let mut left = original.clone();
    let mut right = original.clone();
    for (project, velocity) in [(&mut left, 61), (&mut right, 62)] {
        project
            .set(&[(
                project.ids()[0],
                Edit {
                    velocity: Some(velocity),
                    ..Edit::default()
                },
            )])
            .unwrap();
    }
    assert_eq!(left.revision(), right.revision());
    let review = majestic::prepare(&left, &layout(), Tempo::Keep).unwrap();
    assert!(review.matches_prepared_project(&left, &layout()));
    assert!(!review.matches_prepared_project(&right, &layout()));
    assert!(!review.matches_prepared_project(&original, &layout()));
}

#[test]
fn modifying_public_result_notes_report_links_or_generated_flags_revokes_provenance() {
    let project = Project::new(MIDI).unwrap();
    let layout = layout();
    let changes: &[fn(&mut majestic::Review)] = &[
        |r| r.song.notes[0].velocity += 1,
        |r| r.song.duration_us += 1,
        |r| r.report.speed = 99,
        |r| r.report.after.hold_ms += 1,
        |r| r.report.original += 1,
        |r| r.sources[0] = Arc::from([1usize]),
        |r| r.sources.clear(),
        |r| r.generated[0] = !r.generated[0],
        |r| r.generated.clear(),
    ];
    for (index, change) in changes.iter().enumerate() {
        let mut review = majestic::prepare(&project, &layout, Tempo::Keep).unwrap();
        change(&mut review);
        assert!(
            !review.matches_prepared_project(&project, &layout),
            "mutation {index}"
        );
    }
    let mut review = majestic::prepare(&project, &layout, Tempo::Keep).unwrap();
    // Allocation addresses are not musical identity: an equal group remains equal.
    review.sources[0] = Arc::from(review.sources[0].as_ref());
    assert!(review.matches_prepared_project(&project, &layout));
}

#[test]
fn provenance_is_captured_after_restoring_shared_repeat_sources() {
    let project = Project::open(include_bytes!("../../../fixtures/t08-owned.autoplay")).unwrap();
    let layout: Layout = std::array::from_fn(|pitch| {
        (36..=96).contains(&pitch).then_some(Key {
            code: pitch as u8,
            shift: false,
        })
    });
    let review = majestic::prepare(&project, &layout, Tempo::Keep).unwrap();
    assert!(review.report.restored > 0);
    assert!(review.generated.iter().any(|generated| *generated));
    assert!(review.matches_prepared_project(&project, &layout));
    assert!(review.sources.iter().any(|ids| Arc::strong_count(ids) > 1));
}
