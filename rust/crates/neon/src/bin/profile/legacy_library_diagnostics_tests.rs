use super::*;
use crate::{Inventory, Overrides};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

const A: &str = "00000000000000000000000000000001";
const B: &str = "00000000000000000000000000000002";
const C: &str = "00000000000000000000000000000003";
const D: &str = "00000000000000000000000000000004";
const SONG: &[u8] = include_bytes!("../../../../../fixtures/t08-tail.autoplay");
const OTHER: &str = include_str!("../../../../../fixtures/t05-streams.autoplay");
const PLAIN: &[u8] = b"Version: 3.0\nDELAYS\n0\nCUSTOM NOTES\n0\nSPEEDS\n100\n50\nNOTES\n3\nabc";

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "pn-library-diagnostics-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("App/UserData/playlist")).unwrap();
        fs::create_dir(root.join("Local")).unwrap();
        fs::write(root.join("App/UserData/settings.json"), br#"{"Format":1,"Application":"Tower_Unite_Instrument_Autoplayer.Properties.Settings","Release":"3.18.7","Values":{}}"#).unwrap();
        Self(root)
    }
    fn roots(&self) -> Roots {
        Roots::new(
            self.0.join("App"),
            self.0.join("Local"),
            Overrides::default(),
        )
        .unwrap()
    }
    fn install(&self) -> Vec<(String, Vec<u8>)> {
        let roots = self.roots();
        let hash = "1".repeat(64);
        let rich = OTHER.replace(
            "\"SourceDurationMs\"",
            &format!("\"OriginalMidiSha256\":\"{hash}\",\"SourceDurationMs\""),
        );
        let inputs = vec![
            (A.into(), SONG.to_vec()),
            (B.into(), rich.into_bytes()),
            (C.into(), PLAIN.to_vec()),
            (D.into(), SONG.to_vec()),
        ];
        for (id, bytes) in &inputs {
            fs::write(roots.playlist.join(format!("{id}.autoplay")), bytes).unwrap();
        }
        let row = |id: &str, bytes: &[u8], extra: &str| {
            format!(
                r#"{{"Id":"{id}","FileName":"{id}.autoplay","Title":"Синтетическая запись","ContentHash":"{}"{extra}}}"#,
                hex(&sha256(bytes))
            )
        };
        let index = format!(
            r#"{{"Version":1,"LegacyImported":true,"Repeat":"None","Shuffle":false,"Entries":[{},{},{}],"Trash":[{{"Entry":{},"BeforeId":"{A}","AfterId":"","Position":3,"BatchId":"{D}","RemovedAtUtc":"\/Date(1794896701069)\/"}}]}}"#,
            row(A, &inputs[0].1, ",\"HasCover\":true"),
            row(
                B,
                &inputs[1].1,
                &format!(",\"HasCover\":true,\"OriginalMidiSha256\":\"{hash}\"")
            ),
            row(C, &inputs[2].1, ""),
            row(D, &inputs[3].1, "")
        );
        fs::write(roots.playlist.join("library.json"), index).unwrap();
        inputs
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn empty() -> Plan {
    Plan {
        lines: Vec::new(),
        blocked: false,
        payload: Some(Default::default()),
    }
}
fn report(plan: &Plan) -> Report {
    let begin = plan
        .lines
        .iter()
        .position(|s| s == pianino_neon::migration_diagnostics::HEADER)
        .unwrap();
    let end = plan
        .lines
        .iter()
        .position(|s| s == pianino_neon::migration_diagnostics::END)
        .unwrap();
    Report::parse(&(plan.lines[begin..=end].join("\n") + "\n")).unwrap()
}

#[test]
fn all_active_objects_and_independent_missing_attachments_are_reported_without_publication() {
    let fixture = Fixture::new();
    let inputs = fixture.install();
    let roots = fixture.roots();
    let original_index = fs::read(roots.playlist.join("library.json")).unwrap();
    let target = fixture.0.join("Active");
    let plan = super::super::build_candidate(&roots, &Inventory::discover(&roots), &target, false)
        .unwrap();
    let diagnostics = report(&plan);
    assert_eq!(diagnostics.index, Index::Ready);
    assert_eq!(
        diagnostics
            .records
            .iter()
            .map(|r| r.id.as_str())
            .collect::<Vec<_>>(),
        [A, B, C]
    );
    assert!(diagnostics.records.iter().all(|r| r.source.is_some()));
    assert_eq!(
        diagnostics
            .records
            .iter()
            .map(|r| r.problems.len())
            .collect::<Vec<_>>(),
        [1, 2, 0]
    );
    assert_eq!(diagnostics.records[0].problems[0].0, Component::Metadata);
    assert_eq!(
        diagnostics.records[1]
            .problems
            .iter()
            .map(|p| p.0)
            .collect::<Vec<_>>(),
        [Component::Original, Component::Metadata]
    );
    assert!(plan.blocked);
    assert!(plan.payload.as_ref().unwrap().library.is_none());
    assert!(plan.payload.as_ref().unwrap().preservation.is_none());
    assert!(
        plan.lines
            .iter()
            .any(|s| s.contains("Активный индекс выбран, но его записи или вложения"))
    );
    let expected = hex(&plan.fingerprint());
    let output = fixture.0.join("Candidate");
    assert!(super::super::stage(&roots, &target, false, plan, &output, &expected).is_err());
    assert!(!output.exists() && !target.exists());
    assert_eq!(
        fs::read(roots.playlist.join("library.json")).unwrap(),
        original_index
    );
    for (id, bytes) in inputs {
        assert_eq!(
            fs::read(roots.playlist.join(format!("{id}.autoplay"))).unwrap(),
            bytes
        );
    }
}

#[test]
fn absent_unselected_and_invalid_index_have_distinct_receipts() {
    let fixture = Fixture::new();
    let roots = fixture.roots();
    let mut missing = empty();
    assert!(prepare(&roots, None, None, &mut missing, &mut Budget(128 << 20)).is_none());
    assert_eq!(report(&missing).index, Index::Missing);
    assert!(!missing.blocked);
    fs::write(roots.playlist.join("library.json"), b"broken").unwrap();
    let mut unselected = empty();
    assert!(prepare(&roots, None, None, &mut unselected, &mut Budget(128 << 20)).is_none());
    assert_eq!(report(&unselected).index, Index::Unselected);
    assert!(unselected.blocked);
    let mut invalid = empty();
    assert!(
        prepare(
            &roots,
            Some(b"broken"),
            None,
            &mut invalid,
            &mut Budget(128 << 20)
        )
        .is_none()
    );
    assert_eq!(report(&invalid).index, Index::Invalid);
    assert!(invalid.blocked && report(&invalid).records.is_empty());
}

#[test]
fn exhausted_budget_reports_every_remaining_object_as_unchecked() {
    let fixture = Fixture::new();
    fixture.install();
    let roots = fixture.roots();
    let index = fs::read(roots.playlist.join("library.json")).unwrap();
    let mut plan = empty();
    let mut budget = Budget(SONG.len() as u64);
    assert!(prepare(&roots, Some(&index), None, &mut plan, &mut budget).is_none());
    let diagnostics = report(&plan);
    assert_eq!(diagnostics.records.len(), 3);
    assert!(diagnostics.records[0].source.is_some());
    for row in &diagnostics.records[1..] {
        assert!(row.source.is_none());
        assert_eq!(
            row.problems,
            [(Component::Document, "Превышен предел чтения плана.".into())]
        );
    }
    assert_eq!(budget.0, 0);
    assert!(plan.blocked && plan.payload.unwrap().library.is_none());
}

#[test]
fn malformed_workspace_does_not_hide_independent_active_object_failures() {
    let fixture = Fixture::new();
    fixture.install();
    let roots = fixture.roots();
    let index = fs::read(roots.playlist.join("library.json")).unwrap();
    let mut plan = empty();
    assert!(
        prepare(
            &roots,
            Some(&index),
            Some(b"broken"),
            &mut plan,
            &mut Budget(128 << 20)
        )
        .is_none()
    );
    let diagnostics = report(&plan);
    assert_eq!(diagnostics.records.len(), 3);
    assert!(diagnostics.notes[0].starts_with("Рабочая область:"));
    assert!(diagnostics.records[2].problems.is_empty());
    assert!(plan.blocked);
}
