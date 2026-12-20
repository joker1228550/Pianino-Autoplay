use super::*;
use crate::history_transfer::{Index, IndexKind, Selection};

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const CURRENT: &str = include_str!(
    "../../../progress/studio-3187-20261219-j/native/draft-bridge-v2/v2-valid/archive/draft.manifest"
);

fn hex(digest: &[u8; 32]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn report(manifest: &str) -> String {
    format!(
        "{manifest}{HASH_LINE}{}{PROPOSAL}",
        hex(&sha256(manifest.as_bytes()))
    )
}

fn fixture(kind: IndexKind) -> (String, Index, Selection, String) {
    let line = CURRENT
        .lines()
        .find_map(|line| line.strip_prefix("file=primary.json;"))
        .unwrap();
    let (bytes, signature) = line.split_once(';').unwrap();
    let row = |id: &str| {
        format!(
            r#"{{"Id":"{id}","DocumentKey":"{}","Signature":"{signature}","Bytes":{bytes}}}"#,
            "d".repeat(64),
        )
    };
    let raw_index = format!("[{},{}]", row(A), row(B));
    let index = Index::from_bytes(kind, raw_index.as_bytes()).unwrap();
    let selection = index.select(A).unwrap();
    let mut manifest =
        CURRENT.replace("origin=previous", &format!("origin={}", selection.origin()));
    let at = manifest.find("file=primary").unwrap();
    manifest.insert_str(
        at,
        &format!(
            "file=history-index.json;{};{}\n",
            index.bytes,
            hex(&index.digest),
        ),
    );
    (manifest, index, selection, raw_index)
}

#[test]
fn history_plan_accepts_only_the_chosen_origin_index_and_primary_envelope() {
    for kind in [IndexKind::Primary, IndexKind::Backup] {
        let (manifest, _, selection, _) = fixture(kind);
        let parsed = Plan::parse_history(&report(&manifest), &selection).unwrap();
        assert_eq!(parsed.manifest, manifest.as_bytes());
        assert_eq!(
            parsed.projects.len(),
            Plan::parse(&report(CURRENT)).unwrap().projects.len()
        );
        assert!(parsed.matches_manifest(manifest.as_bytes()));
        assert!(Plan::parse(&report(&manifest)).is_err());
        assert!(Plan::parse_history(&report(CURRENT), &selection).is_err());
    }
}

#[test]
fn history_plan_refuses_rehashed_index_origin_or_primary_identity_substitution() {
    let (manifest, _, selection, _) = fixture(IndexKind::Primary);
    let index_line = manifest
        .lines()
        .find(|line| line.starts_with("file=history-index.json;"))
        .unwrap();
    let primary_line = manifest
        .lines()
        .find(|line| line.starts_with("file=primary.json;"))
        .unwrap();
    for changed in [
        manifest.replace(&selection.origin(), &format!("history:backup:{A}")),
        manifest.replace(&selection.origin(), &format!("history:primary:{B}")),
        manifest.replace(&selection.origin(), "previous"),
        manifest.replace(index_line, &format!("file=history-index.json;{};{}", selection.index_bytes + 1, hex(&selection.index_digest))),
        manifest.replace(index_line, &format!("file=history-index.json;{};{}", selection.index_bytes, "0".repeat(64))),
        manifest.replace(index_line, "file=history-index.json;0;0000000000000000000000000000000000000000000000000000000000000000"),
        manifest.replace(&format!("{index_line}\n"), ""),
        manifest.replace(index_line, &format!("{index_line}\n{index_line}")),
        manifest.replace("file=history-index.json;", "file=../history-index.json;"),
        manifest.replace(primary_line, &format!("file=primary.json;{};{}", selection.entry.bytes + 1, hex(&selection.entry.signature))),
        manifest.replace(primary_line, &format!("file=primary.json;{};{}", selection.entry.bytes, "f".repeat(64))),
    ] {
        assert!(Plan::parse_history(&report(&changed), &selection).is_err(), "accepted {changed}");
    }
}

#[test]
fn same_music_in_two_ids_or_reordered_index_cannot_reuse_the_old_selection() {
    let (manifest, index, selection, raw_index) = fixture(IndexKind::Primary);
    let other = index.select(B).unwrap();
    assert_eq!(selection.entry.signature, other.entry.signature);
    assert_eq!(selection.entry.bytes, other.entry.bytes);
    assert!(Plan::parse_history(&report(&manifest), &other).is_err());
    let second_manifest = manifest.replace(&selection.origin(), &other.origin());
    assert!(Plan::parse_history(&report(&second_manifest), &other).is_ok());
    assert!(Plan::parse_history(&report(&second_manifest), &selection).is_err());
    for changed in [
        format!(" {raw_index}\n"),
        raw_index.replace(&"d".repeat(64), &"e".repeat(64)),
        raw_index
            .replace(A, "cccccccccccccccccccccccccccccccc")
            .replace(B, A),
    ] {
        let refreshed = Index::from_bytes(IndexKind::Primary, changed.as_bytes()).unwrap();
        let selected = refreshed.select(A).unwrap();
        assert!(Plan::parse_history(&report(&manifest), &selected).is_err());
    }
}
