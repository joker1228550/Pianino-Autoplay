use super::*;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const CURRENT: &str = include_str!(
    "../../../progress/studio-3187-20261219-j/native/draft-bridge-v2/v2-valid/archive/draft.manifest"
);

fn history(kind: IndexKind) -> (String, String) {
    let source = CURRENT
        .lines()
        .find_map(|line| line.strip_prefix("file=primary.json;"))
        .unwrap();
    let (size, signature) = source.split_once(';').unwrap();
    let row = |id| {
        format!(
            r#"{{"Id":"{id}","DocumentKey":"{}","Signature":"{signature}","Bytes":{size}}}"#,
            "d".repeat(64),
        )
    };
    let index = format!("\u{feff}[\r\n{},\r\n{}\r\n]\r\n", row(A), row(B));
    let mut manifest = CURRENT.replace(
        "origin=previous",
        &format!("origin=history:{}:{A}", kind.as_str()),
    );
    let at = manifest.find("file=primary").unwrap();
    manifest.insert_str(
        at,
        &format!(
            "file=history-index.json;{};{}\n",
            index.len(),
            hex(&sha256(index.as_bytes())),
        ),
    );
    (manifest, index)
}

#[test]
fn saved_current_keeps_the_existing_plan_and_requires_a_separate_project_choice() {
    let report = Archive::report(CURRENT.as_bytes(), None).unwrap();
    let saved = Archive::parse_report(&report).unwrap();
    assert_eq!(saved.format, 2);
    assert_eq!(saved.origin, Origin::Previous);
    assert_eq!(saved.origin_label(), "Сохранённый черновик прежней версии");
    assert_eq!(saved.plan.manifest, CURRENT.as_bytes());
    assert_eq!(saved.plan.projects.len(), 3);
    assert_eq!(saved.plan.projects[0].name, "primary.pianino");
    assert_eq!(saved.plan.projects[2].name, "backup.pianino");
    assert!(Plan::parse(&report).is_err());
    assert!(!report.contains("PRIVATE-NOT-OPENED"));
}

#[test]
fn saved_history_preserves_exact_index_and_explicit_origin_for_both_index_kinds() {
    for kind in [IndexKind::Primary, IndexKind::Backup] {
        let (manifest, index) = history(kind);
        let report = Archive::report(manifest.as_bytes(), Some(index.as_bytes())).unwrap();
        assert!(report.ends_with(&index));
        let saved = Archive::parse_report(&report).unwrap();
        let Origin::History(selection) = &saved.origin else {
            panic!("history became a current draft");
        };
        assert_eq!(selection.kind, kind);
        assert_eq!(selection.entry.id, A);
        assert_eq!(selection.index_bytes, index.len() as u64);
        assert_eq!(selection.index_digest, sha256(index.as_bytes()));
        assert_eq!(saved.plan.manifest, manifest.as_bytes());
        assert!(saved.origin_label().contains(A));
        assert!(saved.origin_label().contains(kind.label()));
        let other = manifest.replace(&format!(":{A}\n"), &format!(":{B}\n"));
        let other = Archive::report(other.as_bytes(), Some(index.as_bytes())).unwrap();
        let other = Archive::parse_report(&other).unwrap();
        assert_ne!(saved.origin, other.origin);
        assert_ne!(saved.plan.digest, other.plan.digest);
        assert_eq!(saved.plan.projects, other.plan.projects);
    }
}

#[test]
fn saved_history_refuses_missing_changed_unselected_and_fallback_index_bytes() {
    let (manifest, index) = history(IndexKind::Primary);
    assert!(Archive::report(manifest.as_bytes(), None).is_err());
    for changed in [
        index.replace(B, "cccccccccccccccccccccccccccccccc"),
        index.replace(&"d".repeat(64), &"e".repeat(64)),
        index.replace('\r', ""),
        index.replace(A, B),
        "[]".into(),
        "damaged".into(),
    ] {
        assert!(Archive::report(manifest.as_bytes(), Some(changed.as_bytes())).is_err());
    }
    assert!(Archive::report(CURRENT.as_bytes(), Some(index.as_bytes())).is_err());
    let report = Archive::report(manifest.as_bytes(), Some(index.as_bytes())).unwrap();
    assert!(
        Archive::parse_report(&report.replacen(
            "origin=history:primary:",
            "origin=history:backup:",
            1
        ))
        .is_err()
    );
}

#[test]
fn bounded_saved_reader_refuses_noncanonical_headers_lengths_and_extra_data() {
    let report = Archive::report(CURRENT.as_bytes(), None).unwrap();
    let size = format!("manifest.bytes={}", CURRENT.len());
    for changed in [
        format!("log\n{report}"),
        format!("{report}\n"),
        report.replace('\n', "\r\n"),
        report.replacen("format=2", "format=3", 1),
        report.replacen("format=2\n", "format=2\nformat=2\n", 1),
        report.replacen("origin=previous", "origin=unknown", 1),
        report.replacen(&size, &format!("manifest.bytes=0{}", CURRENT.len()), 1),
        report.replacen(&size, "manifest.bytes=8193", 1),
        report.replacen(&size, "manifest.bytes=0", 1),
        report.replacen(&size, "manifest.bytes=-1", 1),
        report.replacen("index.bytes=0", "index.bytes=1", 1),
        report.replacen("index.bytes=0", "index.bytes=1048577", 1),
        report.replacen("primary.manual-count=1", "primary.manual-count=2", 1),
        report.replacen("manifest.sha256=", "manifest.sha256=0", 1),
    ] {
        assert!(Archive::parse_report(&changed).is_err());
    }
    assert!(Archive::parse_report(&"x".repeat(REPORT_LIMIT + 1)).is_err());
    assert!(Archive::report(&vec![b'x'; MANIFEST_LIMIT + 1], None).is_err());
    assert_eq!(
        Archive::parse_report(&report.replacen("format=2", "format=1", 1)).unwrap_err(),
        V1_UNSUPPORTED,
    );
}

#[test]
fn saved_review_envelope_retains_refusal_and_never_invents_an_openable_project() {
    let damaged = include_bytes!(
        "../../../progress/studio-3187-20261219-j/native/draft-bridge-v2/broken-envelope/archive/draft.manifest"
    );
    let report = Archive::report(damaged, None).unwrap();
    let saved = Archive::parse_report(&report).unwrap();
    assert_eq!(
        saved.plan.slots[0].status,
        crate::draft_transfer::Status::ReviewEnvelope
    );
    assert!(!saved.plan.slots[0].editor);
    assert!(saved.plan.projects.is_empty());
}
