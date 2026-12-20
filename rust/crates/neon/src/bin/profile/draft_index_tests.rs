use super::*;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

const ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const ENVELOPE: &[u8] = include_bytes!(
    "../../../../../progress/studio-3187-20261219-j/native/draft-bridge-v2/v2-valid/archive/primary.json"
);

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "pianino-history-index-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&path).unwrap();
        fs::create_dir(path.join("versions")).unwrap();
        Self(path)
    }

    fn root(&self) -> PathBuf {
        self.0.join("versions")
    }

    fn index(&self, kind: IndexKind, raw: &[u8]) {
        fs::write(self.root().join(kind.filename()), raw).unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn index() -> String {
    format!(
        r#"[{{"Id":"{ID}","DocumentKey":"{}","Signature":"{}","Bytes":{}}}]"#,
        "b".repeat(64),
        hex(&sha256(ENVELOPE)),
        ENVELOPE.len(),
    )
}

#[test]
fn listing_reads_only_the_named_index_and_does_not_claim_envelope_readiness() {
    let f = Fixture::new();
    let raw = index();
    f.index(IndexKind::Primary, raw.as_bytes());
    assert!(!f.root().join(ID).exists());
    let report = history_report(&f.root(), IndexKind::Primary).unwrap();
    let view = Index::parse_report(&report, IndexKind::Primary).unwrap();
    assert_eq!(view.entries.len(), 1);
    assert_eq!(view.entries[0].id, ID);
    assert_eq!(
        fs::read(f.root().join("history.json")).unwrap(),
        raw.as_bytes()
    );
    assert_eq!(fs::read_dir(f.root()).unwrap().count(), 1);
    assert!(
        Archive::source(
            &f.root(),
            &Origin::new(Some((ID, "primary"))).unwrap(),
            Format::V2
        )
        .is_err()
    );
    assert_eq!(fs::read_dir(f.root()).unwrap().count(), 1);
}

#[test]
fn missing_corrupt_inaccessible_and_empty_indexes_have_distinct_outcomes_without_fallback() {
    let f = Fixture::new();
    f.index(IndexKind::Backup, index().as_bytes());
    assert!(
        history_report(&f.root(), IndexKind::Primary)
            .unwrap_err()
            .contains("отсутствует")
    );
    assert!(history_report(&f.root(), IndexKind::Backup).is_ok());
    f.index(IndexKind::Primary, b"{");
    assert!(
        history_report(&f.root(), IndexKind::Primary)
            .unwrap_err()
            .contains("повреждён")
    );
    assert!(history_report(&f.root(), IndexKind::Backup).is_ok());
    fs::remove_file(f.root().join("history.json")).unwrap();
    fs::create_dir(f.root().join("history.json")).unwrap();
    assert!(
        history_report(&f.root(), IndexKind::Primary)
            .unwrap_err()
            .contains("недоступен")
    );
    fs::remove_dir(f.root().join("history.json")).unwrap();
    f.index(IndexKind::Primary, b"[]");
    let empty = Index::parse_report(
        &history_report(&f.root(), IndexKind::Primary).unwrap(),
        IndexKind::Primary,
    )
    .unwrap();
    assert!(empty.entries.is_empty());
    assert_eq!(
        fs::read(f.root().join("history.json.bak")).unwrap(),
        index().as_bytes()
    );
}

#[test]
fn producer_and_native_reader_bind_exact_list_bytes_before_staging_a_selected_version() {
    let f = Fixture::new();
    let raw = index();
    f.index(IndexKind::Primary, raw.as_bytes());
    fs::create_dir(f.root().join(ID)).unwrap();
    fs::write(f.root().join(ID).join("previous-studio.json"), ENVELOPE).unwrap();
    let view = Index::parse_report(
        &history_report(&f.root(), IndexKind::Primary).unwrap(),
        IndexKind::Primary,
    )
    .unwrap();
    let selected = view.select(ID).unwrap();
    let origin = Origin::new(Some((ID, "primary"))).unwrap();
    let initial = Archive::source(&f.root(), &origin, Format::V2).unwrap();
    let proposal = |manifest: &[u8]| {
        format!(
            "{}Черновики SHA-256: {}\nТолько предложение. Источник не изменён.\n",
            std::str::from_utf8(manifest).unwrap(),
            hex(&sha256(manifest))
        )
    };
    assert!(
        pianino_neon::draft_transfer::Plan::parse_history(&proposal(&initial.manifest), &selected)
            .is_ok()
    );

    // Same row, same envelope, different exact index bytes. A previously
    // selected list item and previously confirmed stage must both refuse.
    let changed = format!("\n{raw}\n");
    f.index(IndexKind::Primary, changed.as_bytes());
    let current = Archive::source(&f.root(), &origin, Format::V2).unwrap();
    assert!(
        pianino_neon::draft_transfer::Plan::parse_history(&proposal(&current.manifest), &selected)
            .is_err()
    );
    let refused = f.0.join("refused");
    assert!(
        stage_v2(
            &f.root(),
            Some((ID, "primary")),
            &hex(&sha256(&initial.manifest)),
            &refused
        )
        .is_err()
    );
    assert!(!refused.exists());
    let refreshed = Index::parse_report(
        &history_report(&f.root(), IndexKind::Primary).unwrap(),
        IndexKind::Primary,
    )
    .unwrap();
    assert!(
        pianino_neon::draft_transfer::Plan::parse_history(
            &proposal(&current.manifest),
            &refreshed.select(ID).unwrap()
        )
        .is_ok()
    );
    let output = f.0.join("accepted");
    stage_v2(
        &f.root(),
        Some((ID, "primary")),
        &hex(&sha256(&current.manifest)),
        &output,
    )
    .unwrap();
    assert_eq!(
        fs::read(output.join("history-index.json")).unwrap(),
        changed.as_bytes()
    );
    assert_eq!(fs::read(output.join("primary.json")).unwrap(), ENVELOPE);
    assert_eq!(
        fs::read(f.root().join(ID).join("previous-studio.json")).unwrap(),
        ENVELOPE
    );
}

#[test]
fn index_listing_command_requires_exact_arity_and_explicit_index_kind() {
    use std::ffi::OsString;
    let f = Fixture::new();
    f.index(IndexKind::Primary, b"[]");
    let command: Vec<OsString> = vec![
        "--list-legacy-versions-v1".into(),
        f.root().into_os_string(),
        "primary".into(),
    ];
    assert!(super::super::switch_command(&command).unwrap().is_ok());
    assert!(
        super::super::switch_command(&command[..2])
            .unwrap()
            .is_err()
    );
    let mut changed = command.clone();
    changed[2] = "auto".into();
    assert!(super::super::switch_command(&changed).unwrap().is_err());
    changed.push("unexpected".into());
    assert!(super::super::switch_command(&changed).unwrap().is_err());
}

#[cfg(unix)]
#[test]
fn redirected_named_index_is_not_followed() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    let outside = f.0.join("outside.json");
    fs::write(&outside, b"[]").unwrap();
    symlink(&outside, f.root().join("history.json")).unwrap();
    assert!(
        history_report(&f.root(), IndexKind::Primary)
            .unwrap_err()
            .contains("недоступен")
    );
    assert_eq!(fs::read(outside).unwrap(), b"[]");
}
