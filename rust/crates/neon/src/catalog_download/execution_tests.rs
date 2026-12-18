use super::{test_support::*, *};
use pianino_midi::{Edit, Project, legacy_stream, project_file};
use std::sync::atomic::{AtomicBool, AtomicUsize};

#[test]
fn dispatch_requires_exact_canonical_identity_and_accepts_maximum_virtual_slug() {
    assert_eq!(provider(OS_URL).unwrap(), SourceId::OnlineSequencer);
    assert_eq!(provider(VP_ONE).unwrap(), SourceId::VirtualPiano);
    let longest = format!("https://virtualpiano.net/music-sheet/{}/", "a".repeat(512));
    assert_eq!(provider(&longest).unwrap(), SourceId::VirtualPiano);
    validate_snapshot(&vp(&longest, &longest), &longest).unwrap();
    for url in [
        "http://onlinesequencer.net/318701",
        "https://onlinesequencer.net/0318701",
        "https://onlinesequencer.net/318701?x=1",
        "https://virtualpiano.net/music-sheet/fixture-vp-one",
        "https://virtualpiano.net/music-sheet/fixture-vp-one/?x=1",
        "https://www.virtualpiano.net/music-sheet/fixture-vp-one/",
        "https://example.test/music-sheet/fixture-vp-one/",
        "https://virtualpiano.net/music-sheet/../",
    ] {
        assert!(provider(url).is_err(), "{url}");
    }
    assert!(
        provider(&format!(
            "https://virtualpiano.net/music-sheet/{}/",
            "a".repeat(513)
        ))
        .is_err()
    );
}

#[test]
fn both_dispatchers_honor_cancellation_before_any_network_request() {
    for url in [OS_URL, VP_ONE] {
        let job = job(url);
        let signal = Signal {
            id: job.id.clone(),
            cancel: Arc::new(AtomicBool::new(true)),
            stage: Arc::new(AtomicUsize::new(Stage::Fetching as usize)),
        };
        assert!(prepare(&job, &signal, false).is_err());
        assert_eq!(
            signal.stage.load(Ordering::Acquire),
            Stage::Fetching as usize
        );
    }
}

#[test]
fn redirected_virtual_snapshot_binds_requested_identity_and_final_filename() {
    let snapshot = vp(VP_ONE, VP_TWO);
    validate_snapshot(&snapshot, VP_ONE).unwrap();
    assert!(validate_snapshot(&snapshot, VP_TWO).is_err());
    let (loaded, _, _) = project_file::decode_layers(&snapshot).unwrap();
    assert_eq!(loaded.name, "virtual-piano-fixture-vp-two.autoplay");
    let original = catalog_project::original(&loaded.project).unwrap().unwrap();
    assert_eq!(original.url, VP_TWO);
    assert_eq!(original.bytes.as_ref(), HTML_ONE);
    assert_eq!(original.sha256, project_file::sha256(HTML_ONE));
    let renamed = project_file::encode_layers(
        &loaded.project,
        [None, None],
        0,
        "virtual-piano-fixture-vp-one.autoplay",
    )
    .unwrap();
    assert!(validate_snapshot(&renamed, VP_ONE).is_err());
}

#[test]
fn virtual_metadata_and_notes_must_reproduce_saved_html_even_with_fresh_envelope_hashes() {
    let snapshot = vp(VP_ONE, VP_TWO);
    for (from, to) in [
        ("\"Notes\":\"", "\"Notes\":\"a "),
        ("\"NormalDelayMs\":1263", "\"NormalDelayMs\":1264"),
        ("\"SingleKeyHoldMs\":25", "\"SingleKeyHoldMs\":26"),
        ("\"RawNotation\":\"", "\"RawNotation\":\"a "),
        (
            "\"Title\":\"Synthetic VP One & Test\"",
            "\"Title\":\"Changed\"",
        ),
        ("\"Artist\":\"Fixture Author\"", "\"Artist\":null"),
        ("\"Difficulty\":\"Intermediate\"", "\"Difficulty\":\"Easy\""),
        ("\"Timing\":\"estimated\"", "\"Timing\":\"exact\""),
        (
            "\"PianinoVirtualPiano\":{\"Version\":1",
            "\"PianinoVirtualPiano\":{\"Version\":2",
        ),
        (
            VP_ONE,
            "https://virtualpiano.net/music-sheet/other-captured-job/",
        ),
    ] {
        let changed = replace(&snapshot, from, to);
        assert!(validate_snapshot(&changed, VP_ONE).is_err(), "{from}");
    }
}

#[test]
fn virtual_source_must_be_the_same_html_that_produced_the_playable_notes() {
    let cancel = AtomicBool::new(false);
    let mut material =
        catalog_virtual_fetch::parse(HTML_ONE.into(), VP_ONE, VP_ONE, &cancel).unwrap();
    // The envelope and HTML digest are internally correct, but the supplied
    // metadata/notation are those of a different page. Recovery must refuse.
    material.bytes = HTML_TWO.into();
    let inconsistent = catalog_project::prepare_virtual_piano(&material, &cancel)
        .unwrap()
        .snapshot;
    assert!(validate_snapshot(&inconsistent, VP_ONE).is_err());
    let good = vp(VP_ONE, VP_ONE);
    let bad_digest = replace(&good, "\"Sha256\":\"6", "\"Sha256\":\"7");
    assert!(validate_snapshot(&bad_digest, VP_ONE).is_err());
    assert!(validate_snapshot(&replace(&good, "\"Data\":\"", "\"Data\":\"!"), VP_ONE).is_err());
}

#[test]
fn providers_cannot_borrow_each_others_snapshot_or_rename_it_into_another_job() {
    let online = os();
    let virtual_sheet = vp(VP_ONE, VP_ONE);
    validate_snapshot(&online, OS_URL).unwrap();
    validate_snapshot(&virtual_sheet, VP_ONE).unwrap();
    assert!(validate_snapshot(&virtual_sheet, OS_URL).is_err());
    assert!(validate_snapshot(&online, VP_ONE).is_err());
    assert!(validate_snapshot(&online, "https://onlinesequencer.net/318702").is_err());
    let relabeled = replace(
        &virtual_sheet,
        "\"Provider\":\"virtual-piano\"",
        "\"Provider\":\"online-sequencer\"",
    );
    assert!(validate_snapshot(&relabeled, VP_ONE).is_err());
}

#[test]
fn edited_and_layered_projects_are_never_queue_results() {
    for (snapshot, url) in [(os(), OS_URL), (vp(VP_ONE, VP_ONE), VP_ONE)] {
        let (mut loaded, _, _) = project_file::decode_layers(&snapshot).unwrap();
        let note = loaded.project.ids()[0];
        assert!(
            loaded
                .project
                .set(&[(
                    note,
                    Edit {
                        transpose: 1,
                        ..Edit::default()
                    }
                )])
                .unwrap()
        );
        let edited =
            project_file::encode_layers(&loaded.project, [None, None], 0, &loaded.name).unwrap();
        assert!(validate_snapshot(&edited, url).is_err());
    }
    let (loaded, _, _) = project_file::decode_layers(&os()).unwrap();
    let midi =
        legacy_stream::encode_tracks(&loaded.project, legacy_stream::Stream::MidiEvents).unwrap();
    let layer = Project::open(&midi).unwrap();
    for active in [0, 1] {
        let layered = project_file::encode_layers(
            &loaded.project,
            [Some(&layer), None],
            active,
            &loaded.name,
        )
        .unwrap();
        assert!(validate_snapshot(&layered, OS_URL).is_err());
    }
}

#[test]
fn validation_has_a_shared_byte_limit_and_can_cancel_before_recompiling() {
    let snapshot = vp(VP_ONE, VP_ONE);
    assert!(validate_with_cancel(&snapshot, VP_ONE, &AtomicBool::new(true)).is_err());
    assert!(validate_snapshot(&[], VP_ONE).is_err());
    let oversized = vec![0; crate::catalog_download::intent::MAX_SNAPSHOT + 1];
    assert!(validate_snapshot(&oversized, VP_ONE).is_err());
    assert!(validate_snapshot(&oversized, OS_URL).is_err());
}
