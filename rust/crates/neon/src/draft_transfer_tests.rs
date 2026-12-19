use super::*;

macro_rules! fixture {
    ($case:literal) => {
        include_str!(concat!(
            "../../../progress/studio-3187-20261219-j/native/draft-bridge-v2/",
            $case,
            "/archive/draft.manifest"
        ))
    };
}

const VALID: &str = fixture!("v2-valid");
const REVIEW: &str = fixture!("markers-unmatched");
const ENVELOPE: &str = fixture!("broken-envelope");

fn report(manifest: &str) -> String {
    let digest: String = sha256(manifest.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("{manifest}{HASH_LINE}{digest}{PROPOSAL}")
}

fn rejected(manifest: &str) {
    assert!(
        Plan::parse(&report(manifest)).is_err(),
        "accepted {manifest}"
    );
}

fn without_line(manifest: &str, prefix: &str) -> String {
    manifest
        .split_inclusive('\n')
        .filter(|line| !line.starts_with(prefix))
        .collect()
}

#[test]
fn reads_actual_windows_plan_stdout_and_exact_manifest() {
    use pianino_midi::legacy::JsonReader;
    let mut reader = JsonReader::new(include_str!(
        "../../../progress/studio-3187-20261219-j/native/draft-bridge-v2/commands/006.json"
    ));
    let mut stdout = None;
    reader
        .object(&["stdout"], |reader, name| {
            if name == "stdout" {
                stdout = Some(reader.string()?.into_owned());
            } else {
                reader.skip(1)?;
            }
            Ok(())
        })
        .unwrap();
    reader.finish().unwrap();
    let plan = Plan::parse(&stdout.unwrap()).unwrap();
    assert_eq!(plan.manifest, fixture!("v2-incomplete").as_bytes());
    assert_eq!(
        plan.digest,
        "a08fd7e2d3b51c162af440978da737e6e53f21b519ff656c5cbc3f1fc96a0149"
    );
    assert!(plan.matches_manifest(fixture!("v2-incomplete").as_bytes()));
    assert!(!plan.matches_manifest(VALID.as_bytes()));
    assert_eq!(
        plan.projects
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["primary.pianino", "primary-midi.pianino", "backup.pianino",]
    );
    assert_eq!(plan.slots[0].manual_count, 1);
    assert!(plan.slots[0].editor && plan.slots[0].has_score && plan.slots[0].has_midi);
    assert!(plan.slots[0].summary().contains("ручных пауз: 1"));
    assert!(plan.slots[1].summary().contains("отдельный MIDI: нет"));
}

#[test]
fn reads_all_small_retained_j_outcomes_without_promoting_review() {
    for (manifest, expected) in [
        (VALID, Status::ConvertedSeparateMidi),
        (fixture!("v2-incomplete"), Status::ConvertedSeparateMidi),
        (fixture!("markers-duplicate"), Status::ConvertedSeparateMidi),
        (fixture!("markers-null"), Status::ConvertedSeparateMidi),
        (fixture!("markers-empty"), Status::ConvertedSeparateMidi),
        (fixture!("markers-non-bmp"), Status::ReviewMarkers),
        (fixture!("markers-too-long"), Status::ReviewMarkers),
        (REVIEW, Status::ReviewMarkers),
        (fixture!("timed"), Status::ReviewDocument),
        (fixture!("control-raw"), Status::ReviewDocument),
        (ENVELOPE, Status::ReviewEnvelope),
        (fixture!("invalid-utf16"), Status::ReviewEnvelope),
    ] {
        let plan = Plan::parse(&report(manifest)).unwrap();
        assert_eq!(plan.slots[0].status, expected);
        if matches!(
            expected,
            Status::ReviewDocument | Status::ReviewMarkers | Status::ReviewEnvelope
        ) {
            assert!(plan.slots[0].summary().contains("нужна проверка"));
            assert!(!plan.slots[0].editor);
            assert!(!plan.projects.iter().any(|p| p.name == "primary.pianino"));
        }
    }
    let plan = Plan::parse(&report(REVIEW)).unwrap();
    assert_eq!(plan.slots[0].unmatched_count, 1);
    assert!(plan.slots[0].summary().contains("не найдено пометок: 1"));
    assert_eq!(plan.slots[1].status, Status::Missing);
}

#[test]
fn project_bytes_must_match_both_length_and_digest() {
    let plan = Plan::parse(&report(VALID)).unwrap();
    let bytes = include_bytes!(
        "../../../progress/studio-3187-20261219-j/native/draft-bridge-v2/v2-valid/archive/primary.pianino"
    );
    let project = &plan.projects[0];
    assert!(project.matches_bytes(bytes));
    assert!(!project.matches_bytes(&bytes[..bytes.len() - 1]));
    let mut damaged = bytes.to_vec();
    damaged[0] ^= 1;
    assert!(!project.matches_bytes(&damaged));
}

#[test]
fn rejects_tampered_digest_and_noncanonical_output_boundaries() {
    let original = report(VALID);
    assert!(Plan::parse(&original.replacen("manual-count=1", "manual-count=2", 1)).is_err());
    for changed in [
        format!("log\n{original}"),
        format!("{original}log\n"),
        format!("{original}\n"),
        original.trim_end().into(),
        original.replace('\n', "\r\n"),
        original.replace(PROPOSAL, "\nГотово.\n"),
        original.replace(HASH_LINE, "SHA-256: "),
    ] {
        assert!(Plan::parse(&changed).is_err());
    }
    assert!(Plan::parse(&"x".repeat(MANIFEST_LIMIT + 512)).is_err());
    assert!(Plan::parse(&report(&VALID.replace('\n', "\r\n"))).is_err());
}

#[test]
fn rejects_unknown_duplicate_missing_and_reordered_fields_even_when_rehashed() {
    for (from, to) in [
        ("PIANINO-LEGACY-DRAFT-2", "PIANINO-LEGACY-DRAFT-1"),
        (
            "origin=previous",
            "origin=history:primary:00000000000000000000000000000000",
        ),
        ("policy=notation-only-legacy-text-v1", "policy=all"),
        (
            "primary=converted-separate-midi",
            "primary=converted-unknown",
        ),
        ("primary.editor=legacy-text-v1", "primary.editor=studio-v1"),
        ("primary.markers=matched", "primary.markers=verified"),
        (
            "primary.manual-count=1\n",
            "primary.manual-count=1\nprimary.manual-count=1\n",
        ),
        ("activation=none", "activation=automatic"),
        ("scope=detached-recovery", "scope=active-profile"),
        (
            "scope=detached-recovery\n",
            "scope=detached-recovery\nunknown=1\n",
        ),
        (
            "primary.editor=legacy-text-v1\nprimary.markers=matched",
            "primary.markers=matched\nprimary.editor=legacy-text-v1",
        ),
    ] {
        rejected(&VALID.replacen(from, to, 1));
    }
    rejected(&without_line(VALID, "backup.unmatched-count="));
    let line = VALID
        .lines()
        .find(|line| line.starts_with("file=backup.json;"))
        .unwrap();
    rejected(&VALID.replace(line, &format!("{line}\n{line}")));
}

#[test]
fn rejects_paths_outside_the_fixed_current_draft_inventory() {
    for name in [
        "../backup.json",
        "/backup.json",
        "C:\\backup.json",
        "backup\\..\\primary.json",
        "backup.json/other",
        "backup.json:stream",
        "Backup.json",
        "backup.json.",
        "backup-text.pianino",
        "history-index.json",
        "draft.manifest",
        "backup.json\0",
    ] {
        rejected(&VALID.replace("file=backup.json;", &format!("file={name};")));
    }
}

#[test]
fn rejects_noncanonical_and_out_of_range_numbers_and_hashes() {
    for value in [
        "-1",
        "+1",
        "01",
        " 1",
        "1 ",
        "1.0",
        "65537",
        "18446744073709551616",
    ] {
        rejected(&VALID.replacen("manual-count=1", &format!("manual-count={value}"), 1));
    }
    for value in ["-1", "0750", "134217729", "18446744073709551616"] {
        rejected(&VALID.replacen(
            "file=backup.json;750;",
            &format!("file=backup.json;{value};"),
            1,
        ));
    }
    rejected(&VALID.replace("file=backup.pianino;666;", "file=backup.pianino;0;"));
    rejected(&VALID.replace(
        "file=backup.pianino;666;",
        &format!("file=backup.pianino;{};", writing::MAX_BYTES as u64 + 1),
    ));
    for invalid in [
        "F".repeat(64),
        "g".repeat(64),
        "0".repeat(63),
        "0".repeat(65),
    ] {
        let line = VALID
            .lines()
            .find(|line| line.starts_with("file=backup.json;"))
            .unwrap();
        rejected(&VALID.replace(line, &format!("file=backup.json;750;{invalid}")));
    }
}

#[test]
fn rejects_status_inventory_and_marker_contradictions() {
    for (from, to) in [
        ("primary=converted-separate-midi", "primary=missing"),
        ("primary=converted-separate-midi", "primary=converted"),
        ("primary=converted-separate-midi", "primary=review-envelope"),
        ("primary.editor=legacy-text-v1", "primary.editor=none"),
        ("primary.markers=matched", "primary.markers=unavailable"),
        ("primary.markers=matched", "primary.markers=absent"),
        ("primary.manual-count=1", "primary.manual-count=0"),
        ("primary.unmatched-count=0", "primary.unmatched-count=1"),
    ] {
        rejected(&VALID.replacen(from, to, 1));
    }
    rejected(&without_line(VALID, "file=primary.json;"));
    rejected(&without_line(VALID, "file=primary.pianino;"));
    rejected(&without_line(VALID, "file=primary-midi.pianino;"));
    rejected(&REVIEW.replace("primary=review-markers", "primary=review-document"));
    rejected(&REVIEW.replace("primary.unmatched-count=1", "primary.unmatched-count=0"));
    rejected(&without_line(REVIEW, "file=primary-score.pianino;"));
}

#[test]
fn review_of_bad_midi_does_not_hide_valid_editor() {
    // The real V2 converter can preserve a text editor while marking review
    // if ManualMidiBackup is invalid. A parser must not over-reject that case.
    let manifest = without_line(VALID, "file=primary-midi.pianino;")
        .replace("primary=converted-separate-midi", "primary=review-document");
    let plan = Plan::parse(&report(&manifest)).unwrap();
    assert!(plan.slots[0].editor && plan.slots[0].has_score);
    assert!(!plan.slots[0].has_midi);
    assert_eq!(plan.projects[0].name, "primary.pianino");
    assert!(plan.slots[0].summary().contains("нужна проверка"));
}

#[test]
fn preserves_empty_damaged_envelope_but_refuses_no_source() {
    // Zero-byte previous-studio.json is preserved by the helper for review.
    let old = ENVELOPE
        .lines()
        .find(|line| line.starts_with("file="))
        .unwrap();
    let empty_hash: String = sha256(&[]).iter().map(|b| format!("{b:02x}")).collect();
    let empty = ENVELOPE.replace(old, &format!("file=primary.json;0;{empty_hash}"));
    let plan = Plan::parse(&report(&empty)).unwrap();
    assert!(plan.projects.is_empty());
    assert_eq!(plan.slots[0].status, Status::ReviewEnvelope);
    rejected(
        &without_line(ENVELOPE, "file=").replace("primary=review-envelope", "primary=missing"),
    );
}
