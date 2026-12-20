use super::*;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn row(id: &str, bytes: u64) -> String {
    format!(
        r#"{{"Id":"{id}","DocumentKey":"{}","Signature":"{}","Bytes":{bytes}}}"#,
        "AB".repeat(32),
        "CD".repeat(32),
    )
}

#[test]
fn exact_index_bytes_and_distinct_ids_survive_listing_without_invented_metadata() {
    let source = format!("\u{feff}[\r\n{},\r\n{}\r\n]", row(A, 750), row(B, 750));
    let index = Index::from_bytes(IndexKind::Backup, source.as_bytes()).unwrap();
    assert_eq!(index.bytes, source.len() as u64);
    assert_eq!(index.digest, sha256(source.as_bytes()));
    assert_eq!(index.entries.len(), 2);
    assert_eq!(index.entries[0].id, A);
    assert_eq!(index.entries[1].id, B);
    assert_eq!(index.entries[0].document_key, [0xab; 32]);
    assert_eq!(index.entries[0].signature, [0xcd; 32]);
    let report = Index::report(IndexKind::Backup, source.as_bytes()).unwrap();
    assert!(report.ends_with(&source));
    assert_eq!(
        Index::parse_report(&report, IndexKind::Backup).unwrap(),
        index
    );
    assert!(Index::parse_report(&report, IndexKind::Primary).is_err());
    let selected = index.select(B).unwrap();
    assert_eq!(selected.kind, IndexKind::Backup);
    assert_eq!(selected.entry.id, B);
    assert_eq!(selected.origin(), format!("history:backup:{B}"));
    assert_eq!(selected.index_digest, index.digest);
    assert!(index.select("cccccccccccccccccccccccccccccccc").is_none());
}

#[test]
fn row_order_and_index_whitespace_are_identity_changes_not_new_row_numbers() {
    let first = Index::from_bytes(
        IndexKind::Primary,
        format!("[{},{}]", row(A, 1), row(B, 2)).as_bytes(),
    )
    .unwrap();
    let second = Index::from_bytes(
        IndexKind::Primary,
        format!("[ {}, {} ]", row(B, 2), row(A, 1)).as_bytes(),
    )
    .unwrap();
    assert_eq!(
        first.select(B).unwrap().entry,
        second.select(B).unwrap().entry
    );
    assert_ne!(first.select(B), second.select(B));
    assert_ne!(first.digest, second.digest);
    assert_eq!(second.entries[0].id, B);
    let other_kind = Index::from_bytes(
        IndexKind::Backup,
        format!("[{},{}]", row(A, 1), row(B, 2)).as_bytes(),
    )
    .unwrap();
    assert_eq!(first.digest, other_kind.digest);
    assert_ne!(first.select(A), other_kind.select(A));
}

#[test]
fn strict_required_fields_ids_hashes_lengths_and_limits_reject_whole_index() {
    let valid = format!("[{}]", row(A, 750));
    for (old, new) in [
        (A, "../outside"),
        (A, "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"),
        ("\"Bytes\":750", "\"Bytes\":0"),
        ("\"Bytes\":750", "\"Bytes\":134217729"),
        ("\"Bytes\":750", "\"Bytes\":7.5e2"),
        ("\"Bytes\":750", "\"Bytes\":-750"),
        ("\"Bytes\":750", "\"Bytes\":750,\"Bytes\":750"),
        ("\"DocumentKey\"", "\"UnknownKey\""),
        ("\"Signature\"", "\"UnknownSignature\""),
        ("ABABABAB", "gggggggg"),
        ("CDCDCDCD", "gggggggg"),
    ] {
        assert!(Index::from_bytes(IndexKind::Primary, valid.replace(old, new).as_bytes()).is_err());
    }
    for bytes in [
        b"{".as_slice(),
        b"null",
        b"[] []",
        b"\xff",
        format!("[{},{}]", row(A, 1), row(A, 1)).as_bytes(),
    ] {
        assert!(Index::from_bytes(IndexKind::Primary, bytes).is_err());
    }
    assert!(Index::from_bytes(IndexKind::Primary, &vec![b' '; INDEX_LIMIT + 1]).is_err());
    let many = (0..ENTRY_LIMIT)
        .map(|n| row(&format!("{n:032x}"), SOURCE_LIMIT))
        .collect::<Vec<_>>();
    assert_eq!(
        Index::from_bytes(
            IndexKind::Primary,
            format!("[{}]", many.join(",")).as_bytes()
        )
        .unwrap()
        .entries
        .len(),
        ENTRY_LIMIT,
    );
    assert!(
        Index::from_bytes(
            IndexKind::Primary,
            format!("[{},{}]", many.join(","), row(A, 1)).as_bytes(),
        )
        .is_err()
    );
}

#[test]
fn list_frame_rejects_tampered_or_noncanonical_payload_and_expected_kind() {
    let json = format!("[{}]", row(A, 750));
    let report = Index::report(IndexKind::Primary, json.as_bytes()).unwrap();
    for changed in [
        format!("log\n{report}"),
        format!("{report}\n"),
        report.replace("PIANINO-LEGACY-HISTORY-1", "PIANINO-LEGACY-HISTORY-2"),
        report.replace("index=primary", "index=backup"),
        report.replace("bytes=", "bytes=0"),
        report.replace("sha256=", "hash="),
        report.replace("\"Bytes\":750", "\"Bytes\":751"),
        report.replace('\n', "\r\n"),
        report.replace(&hex(&sha256(json.as_bytes())), &"a".repeat(64)),
    ] {
        assert!(Index::parse_report(&changed, IndexKind::Primary).is_err());
    }
    assert!(Index::parse_report(&"x".repeat(INDEX_LIMIT + 161), IndexKind::Primary).is_err());
}

#[test]
fn empty_index_is_valid_and_unknown_metadata_is_only_preserved_as_source_bytes() {
    let empty = Index::parse_report(
        &Index::report(IndexKind::Primary, b"[]").unwrap(),
        IndexKind::Primary,
    )
    .unwrap();
    assert!(empty.entries.is_empty());
    let json = format!(
        "[{}]",
        row(A, 1).replace(
            '}',
            ",\"ForeignMetadata\":{\"label\":\"Версия 🎹\",\"date\":1.25e2}}"
        )
    );
    let report = Index::report(IndexKind::Primary, json.as_bytes()).unwrap();
    assert!(report.ends_with(&json));
    let index = Index::parse_report(&report, IndexKind::Primary).unwrap();
    assert_eq!(index.entries[0].id, A);
    assert_eq!(index.entries[0].bytes, 1);
    assert_eq!(index.entries[0].document_key, [0xab; 32]);
}
