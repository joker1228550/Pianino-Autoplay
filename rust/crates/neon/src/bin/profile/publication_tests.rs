//! Run the real preparation paths in separate test processes. No hooks in
//! the shipping binary, no external drive or installed profile touched.
use super::*;
use crate::Overrides;
use std::{
    ffi::OsString,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const ID: &str = "00000000000000000000000000000001";
const SCORE: &[u8] = include_bytes!("../../../../../fixtures/t08-tail.autoplay");
const SETTINGS: &[u8] = br#"{"Format":1,"Application":"Tower_Unite_Instrument_Autoplayer.Properties.Settings","Release":"3.18.7","Values":{}}"#;
const WORKER: &str = "plan::publication_tests::worker";
const V2_DOCUMENT: &str = r#"{"Format":"3.2","Notes":"q;w r:s","NormalDelayMs":100,"FastDelayMs":50,"SingleKeyHoldMs":25,"ChordInternalDelayMs":0,"MaxNotesPerBurst":5,"BurstGapMs":0,"Delays":[{"Character":";","Milliseconds":55},{"Character":":","Milliseconds":0},{"Character":" ","Milliseconds":20}],"Mappings":[{"From":"s","To":"t"}],"TimingReferenceNormalMs":100,"DurationMs":0,"TimedNotes":[],"MidiEvents":[]}"#;
const V2_RAW: &str = "q;w r:s\r\n[";

fn quoted(value: &str) -> String {
    format!(
        "\"{}\"",
        value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
            .replace('\t', "\\t")
    )
}

fn v2_envelope(markers: &str, has_raw: bool) -> Vec<u8> {
    let snapshot = format!(
        r#"{{"Document":{V2_DOCUMENT},"RawNotation":{},"HasRawDraft":{has_raw},"CustomizedPauses":{},"Source":"PN_PRIVATE_DRAFT_SOURCE"}}"#,
        quoted(V2_RAW),
        quoted(markers),
    );
    format!(
        r#"{{"Version":1,"Snapshot":{},"Sha256":"{}"}}"#,
        quoted(&snapshot),
        hex(&sha256(snapshot.as_bytes()))
    )
    .into_bytes()
}

fn cli(args: &[OsString]) -> Result<(), String> {
    switch_command(args).expect("recognized profile command")
}

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "pn-crash-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("App/UserData/playlist")).unwrap();
        fs::create_dir(root.join("Local")).unwrap();
        fs::create_dir(root.join("draft")).unwrap();
        let f = Self(root);
        let roots = f.roots();
        fs::write(roots.settings.join("settings.json"), SETTINGS).unwrap();
        fs::write(roots.settings.join("lastsession.autoplay"), SCORE).unwrap();
        fs::write(roots.playlist.join(format!("{ID}.autoplay")), SCORE).unwrap();
        fs::write(
            roots.playlist.join("library.json"),
            format!(
                r#"{{"Version":1,"Entries":[{{"Id":"{ID}","FileName":"{ID}.autoplay","Title":"Этюд","ContentHash":"{}"}}],"LegacyImported":true,"Repeat":"None","Shuffle":false}}"#,
                hex(&sha256(SCORE))
            ),
        )
        .unwrap();
        fs::write(
            roots.playlist.join("workspace.json"),
            br#"{"Version":1,"Collections":[]}"#,
        )
        .unwrap();
        let document = std::str::from_utf8(SCORE)
            .unwrap()
            .split_once('\n')
            .unwrap()
            .1
            .trim();
        let snapshot =
            format!(r#"{{"Document":{document},"RawNotation":"[tu","HasRawDraft":true}}"#);
        // Use the shared JSON quoting grammar from the fixture, not a real
        // user document. These bytes are intentionally small.
        let quoted = snapshot
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r");
        fs::write(
            f.0.join("draft/previous-studio.json"),
            format!(
                r#"{{"Version":1,"Snapshot":"{quoted}","Sha256":"{}"}}"#,
                hex(&sha256(snapshot.as_bytes()))
            ),
        )
        .unwrap();
        f
    }

    fn roots(&self) -> Roots {
        Roots::new(
            self.0.join("App"),
            self.0.join("Local"),
            Overrides::default(),
        )
        .unwrap()
    }

    fn candidate(&self, output: &Path) -> Result<(), String> {
        let roots = self.roots();
        let active = self.0.join("Active");
        let plan = build_candidate(&roots, &Inventory::discover(&roots), &active, false)?;
        let hash = hex(&plan.fingerprint());
        stage(&roots, &active, false, plan, output, &hash).map_err(str::to_owned)
    }

    fn marker(&self, directory: &str, name: &str) -> String {
        hex(&sha256(
            &fs::read(self.0.join(directory).join(name)).unwrap(),
        ))
    }

    fn stored(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }

    fn history(&self, command: &str, output: Option<&Path>) -> Result<(), String> {
        let mut args: Vec<OsString> = vec![
            command.into(),
            self.0.join("Native").into_os_string(),
            self.marker("Native", "native.manifest").into(),
            self.0.join("Offer").into_os_string(),
            self.marker("Offer", "recovery.manifest").into(),
        ];
        if let Some(output) = output {
            args.push(output.as_os_str().to_owned());
            args.push(self.stored("history.sha").into());
        }
        args.extend([
            self.0.join("DraftArchive").into_os_string(),
            self.marker("DraftArchive", "draft.manifest").into(),
            "primary.pianino".into(),
        ]);
        switch_command(&args).expect("recognized history command")
    }

    fn v2_source(&self) {
        let draft = self.0.join("draft-v2");
        fs::create_dir(&draft).unwrap();
        let primary = v2_envelope(";", true);
        fs::write(draft.join("previous-studio.json"), &primary).unwrap();
        fs::write(
            draft.join("previous-studio.json.bak"),
            v2_envelope(":", false),
        )
        .unwrap();
        let versions = self.0.join("versions-v2");
        fs::create_dir_all(versions.join(ID)).unwrap();
        fs::write(versions.join(ID).join("previous-studio.json"), &primary).unwrap();
        fs::write(
            versions.join("history.json"),
            format!(
                r#"[{{"Id":"{ID}","DocumentKey":"{}","Signature":"{}","Bytes":{}}}]"#,
                hex(&sha256(V2_DOCUMENT.as_bytes())),
                hex(&sha256(&primary)),
                primary.len(),
            ),
        )
        .unwrap();
    }

    fn mixed_history(&self, command: &str, output: Option<&Path>) -> Result<(), String> {
        let mut args = vec![
            command.into(),
            self.0.join("Native").into_os_string(),
            self.marker("Native", "native.manifest").into(),
            "-".into(),
            "-".into(),
        ];
        if let Some(output) = output {
            args.push(output.as_os_str().to_owned());
            args.push(self.stored("mixed-history.sha").into());
        }
        for directory in ["DraftArchive", "DraftArchiveV2"] {
            args.extend([
                self.0.join(directory).into_os_string(),
                self.marker(directory, "draft.manifest").into(),
                "primary.pianino".into(),
            ]);
        }
        cli(&args)
    }

    fn v2_route(&self, operation: &str, output: &Path) -> Result<(), String> {
        let (command, indexed, digest) = match operation {
            "plan-draft-v2" => ("--plan-legacy-draft-v2", false, None),
            "draft-v2" => ("--stage-legacy-draft-v2", false, Some("draft-v2.sha")),
            "plan-version-v2" => ("--plan-legacy-version-v2", true, None),
            "version-v2" => ("--stage-legacy-version-v2", true, Some("version-v2.sha")),
            "plan-v1-source" => ("--plan-legacy-draft", false, None),
            "v1-source" => ("--stage-legacy-draft", false, Some("v1-source.sha")),
            _ => panic!("unexpected versioned draft route"),
        };
        let mut args = vec![
            command.into(),
            self.0
                .join(if indexed { "versions-v2" } else { "draft-v2" })
                .into_os_string(),
        ];
        if indexed {
            args.extend([ID.into(), "primary".into()]);
        }
        if let Some(digest) = digest {
            args.extend([self.stored(digest).into(), output.as_os_str().to_owned()]);
        }
        cli(&args)
    }

    fn report_draft(&self, operation: &str, output: &Path, expected: &str) {
        let child = self.child(operation, output, None);
        assert!(child.status.success(), "{child:?}");
        let text = String::from_utf8(child.stdout).unwrap();
        assert!(
            text.lines()
                .any(|line| line == format!("status={expected}")),
            "{text}"
        );
        assert!(text.contains("writes=none\n") && text.contains("activation=none\n"));
        assert!(!text.contains("PN_PRIVATE_DRAFT_SOURCE") && !text.contains(V2_RAW));
    }

    fn run(&self, operation: &str, output: &Path) -> Result<(), String> {
        let roots = self.roots();
        let native = self.0.join("Native");
        match operation {
            "candidate" => self.candidate(output),
            "once" => {
                let active = self.0.join("Active");
                let inventory = Inventory::discover(&roots);
                let plan = build_candidate(&roots, &inventory, &active, false)?;
                let hash = hex(&plan.fingerprint());
                stage_once::run(&roots, &active, false, plan, output, &hash)?;
                Ok(())
            }
            "session" => first_start::session(
                output,
                &self.stored("session.plan"),
                Some(&self.stored("session.revision")),
                true,
            ),
            "native" => super::native::materialize(
                &self.0.join("Candidate"),
                &self.marker("Candidate", "candidate.manifest"),
                output,
            ),
            "first" => first_start::prepare(
                &native,
                &self.marker("Native", "native.manifest"),
                output,
                None,
            ),
            "offer" => recovery_offer::stage(
                &native,
                &self.marker("Native", "native.manifest"),
                &roots.settings,
                &roots.playlist,
                output,
                &self.stored("offer.sha"),
            ),
            "draft" => draft_archive::stage(
                &self.0.join("draft"),
                None,
                &self.stored("draft.sha"),
                output,
            ),
            "applied" => recovery_offer::apply(
                &native,
                &self.marker("Native", "native.manifest"),
                &self.0.join("Offer"),
                &self.marker("Offer", "recovery.manifest"),
                output,
                false,
            ),
            "plan-offer" => recovery_offer::plan(
                &native,
                &self.marker("Native", "native.manifest"),
                &roots.settings,
                &roots.playlist,
            ),
            "plan-draft" => draft_archive::plan(&self.0.join("draft"), None),
            "plan-history" => self.history("--plan-draft-history", None),
            "history" => self.history("--apply-draft-history", Some(output)),
            "plan-draft-v2" | "draft-v2" | "plan-version-v2" | "version-v2" | "plan-v1-source"
            | "v1-source" => self.v2_route(operation, output),
            "plan-mixed-history" => self.mixed_history("--plan-draft-history", None),
            "mixed-history" => self.mixed_history("--apply-draft-history", Some(output)),
            "inspect-draft" | "inspect-unconfirmed-draft" | "inspect-mismatched-draft" => {
                let digest = match operation {
                    "inspect-unconfirmed-draft" => "-".into(),
                    "inspect-mismatched-draft" => "0".repeat(64),
                    _ => hex(&sha256(&fs::read(output.join("draft.manifest")).unwrap())),
                };
                cli(&[
                    "--inspect-preparation".into(),
                    output.as_os_str().to_owned(),
                    "draft".into(),
                    digest.into(),
                ])
            }
            _ => panic!("unexpected operation"),
        }
    }

    fn check(&self, operation: &str, output: &Path, hash: &str) -> Result<(), String> {
        match operation {
            "candidate" => super::revision_check::check(output, hash).map_err(str::to_owned),
            "native" => super::native::check(output, hash),
            "first" => first_start::check(output, hash),
            "offer" => recovery_offer::check(output, hash),
            "draft" | "draft-v2" | "version-v2" => draft_archive::check(output, hash),
            "applied" => recovery_offer::apply(
                &self.0.join("Native"),
                &self.marker("Native", "native.manifest"),
                &self.0.join("Offer"),
                &self.marker("Offer", "recovery.manifest"),
                output,
                true,
            ),
            "history" => self.history("--check-draft-history", Some(output)),
            "mixed-history" => self.mixed_history("--check-draft-history", Some(output)),
            _ => panic!("unexpected check"),
        }
    }

    fn child(&self, operation: &str, output: &Path, fault: Option<(&str, &str)>) -> Output {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", WORKER, "--ignored", "--nocapture"])
            .env("PN_PUBLICATION_TEST_ROOT", &self.0)
            .env("PN_PUBLICATION_TEST_OPERATION", operation)
            .env("PN_PUBLICATION_TEST_OUTPUT", output)
            .env_remove("PN_PUBLICATION_TEST_STOP")
            .env_remove("PN_PUBLICATION_TEST_FAIL");
        if let Some((kind, phase)) = fault {
            command.env(kind, phase);
        }
        command.output().unwrap()
    }

    fn plan_hash(&self, operation: &str, prefix: &str, name: &str) {
        let child = self.child(operation, &self.0, None);
        assert!(child.status.success(), "{child:?}");
        let report = String::from_utf8(child.stdout).unwrap();
        let hash = report
            .lines()
            .find_map(|line| line.strip_prefix(prefix))
            .unwrap();
        revision_check::hash(hash).unwrap();
        fs::write(self.0.join(name), hash).unwrap();
    }

    fn baseline(&self) {
        self.candidate(&self.0.join("Candidate")).unwrap();
        self.run("native", &self.0.join("Native")).unwrap();
        self.plan_hash("plan-offer", "Восстановление SHA-256: ", "offer.sha");
        self.run("offer", &self.0.join("Offer")).unwrap();
        self.plan_hash("plan-draft", "Черновики SHA-256: ", "draft.sha");
        self.run("draft", &self.0.join("DraftArchive")).unwrap();
        self.plan_hash("plan-history", "История SHA-256: ", "history.sha");
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn snapshot(path: &Path) -> std::collections::BTreeMap<PathBuf, (u64, [u8; 32])> {
    fn visit(
        root: &Path,
        folder: &Path,
        out: &mut std::collections::BTreeMap<PathBuf, (u64, [u8; 32])>,
    ) {
        for item in fs::read_dir(folder).unwrap() {
            let path = item.unwrap().path();
            if path.is_dir() {
                visit(root, &path, out);
            } else {
                let bytes = fs::read(&path).unwrap();
                out.insert(
                    path.strip_prefix(root).unwrap().to_owned(),
                    (bytes.len() as u64, sha256(&bytes)),
                );
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    visit(path, path, &mut out);
    out
}

#[test]
#[ignore]
fn worker() {
    // Parent owns cleanup. A process exit deliberately bypasses Drop.
    let fixture = std::mem::ManuallyDrop::new(Fixture(PathBuf::from(
        std::env::var_os("PN_PUBLICATION_TEST_ROOT").unwrap(),
    )));
    let operation = std::env::var("PN_PUBLICATION_TEST_OPERATION").unwrap();
    let output = PathBuf::from(std::env::var_os("PN_PUBLICATION_TEST_OUTPUT").unwrap());
    if let Err(error) = fixture.run(&operation, &output) {
        eprintln!("{error}");
        std::process::exit(87);
    }
}

#[test]
fn abrupt_exit_and_partial_write_at_every_receipt_boundary() {
    let f = Fixture::new();
    f.baseline();
    let sources = [
        "App",
        "Candidate",
        "Native",
        "Offer",
        "draft",
        "DraftArchive",
    ];
    let before: Vec<_> = sources.iter().map(|p| snapshot(&f.0.join(p))).collect();
    for (operation, marker) in [
        ("candidate", "candidate.manifest"),
        ("native", "native.manifest"),
        ("first", "first-start.manifest"),
        ("offer", "recovery.manifest"),
        ("draft", "draft.manifest"),
        ("applied", "applied-recovery.manifest"),
        ("history", "applied-recovery.manifest"),
    ] {
        for phase in [
            "root-created",
            "payload-verified",
            "partial-receipt",
            "prepared",
            "renamed",
            "published",
        ] {
            let output = f.0.join(format!("{operation}-{phase}"));
            let child = f.child(
                operation,
                &output,
                Some(("PN_PUBLICATION_TEST_STOP", &format!("{marker}:{phase}"))),
            );
            assert_eq!(
                child.status.code(),
                Some(86),
                "{operation}/{phase}: {child:?}"
            );
            let committed = matches!(phase, "renamed" | "published");
            let pending = output.join(format!("{marker}.pending"));
            let final_path = output.join(marker);
            assert_eq!(final_path.is_file(), committed, "{operation}/{phase}");
            assert_eq!(
                pending.is_file(),
                matches!(phase, "partial-receipt" | "prepared")
            );
            let hash = if committed {
                hex(&sha256(&fs::read(&final_path).unwrap()))
            } else {
                "0".repeat(64)
            };
            assert_eq!(
                f.check(operation, &output, &hash).is_ok(),
                committed,
                "{operation}/{phase}"
            );
            let incomplete = snapshot(&output);
            assert!(f.run(operation, &output).is_err());
            assert_eq!(snapshot(&output), incomplete, "attempt was reused");
        }
        // Inject a write failure after a real short write, before sync.
        let output = f.0.join(format!("{operation}-write-failure"));
        let child = f.child(
            operation,
            &output,
            Some((
                "PN_PUBLICATION_TEST_FAIL",
                &format!("{marker}:partial-receipt"),
            )),
        );
        assert_eq!(child.status.code(), Some(87), "{child:?}");
        assert!(
            !output.join(marker).exists() && output.join(format!("{marker}.pending")).is_file()
        );
        assert!(f.check(operation, &output, &"0".repeat(64)).is_err());
        let retry = f.0.join(format!("{operation}-retry"));
        f.run(operation, &retry).unwrap();
        let hash = hex(&sha256(&fs::read(retry.join(marker)).unwrap()));
        f.check(operation, &retry, &hash).unwrap();
    }
    assert_eq!(
        sources
            .iter()
            .map(|p| snapshot(&f.0.join(p)))
            .collect::<Vec<_>>(),
        before
    );
    assert!(!f.0.join("Active").exists());
}

#[test]
fn stage_once_survives_process_exit_and_reuses_only_a_verified_revision() {
    let f = Fixture::new();
    let before = snapshot(&f.0.join("App"));
    for phase in [
        "root-created",
        "payload-verified",
        "partial-receipt",
        "prepared",
        "renamed",
        "published",
    ] {
        let output = f.0.join(phase);
        fs::create_dir(&output).unwrap();
        let fault = format!("candidate.manifest:{phase}");
        let stop = Some(("PN_PUBLICATION_TEST_STOP", fault.as_str()));
        let child = f.child("once", &output, stop);
        assert_eq!(child.status.code(), Some(86), "{phase}: {child:?}");
        let mut entries = fs::read_dir(&output).unwrap();
        let job = entries.next().unwrap().unwrap().path();
        assert!(entries.next().is_none());
        let prior = job.join("attempt-00");
        let saved = snapshot(&prior);
        let published = matches!(phase, "renamed" | "published");
        f.run("once", &output).unwrap();
        assert_eq!(snapshot(&prior), saved);
        let retry = job.join("attempt-01");
        let ready = if published { prior } else { retry };
        assert!(ready.join("candidate.manifest").is_file());
        let complete = snapshot(&output);
        f.run("once", &output).unwrap();
        assert_eq!(snapshot(&output), complete);
        let expected = if published { 2 } else { 3 };
        assert_eq!(fs::read_dir(&job).unwrap().count(), expected);
    }
    assert_eq!(snapshot(&f.0.join("App")), before);
    assert!(!f.0.join("Active").exists());
}

#[test]
fn interrupted_session_never_selects_an_incomplete_working_copy() {
    let f = Fixture::new();
    let original = snapshot(&f.0.join("App"));
    let mut faults = Vec::new();
    for marker in ["native.manifest", "first-start.manifest"] {
        for phase in [
            "root-created",
            "payload-verified",
            "partial-receipt",
            "prepared",
            "renamed",
            "published",
        ] {
            faults.push(format!("{marker}:{phase}"));
        }
    }
    faults.extend([
        "session:before-rename".into(),
        "session:after-rename".into(),
    ]);
    for (i, fault) in faults.iter().enumerate() {
        let output = f.0.join(format!("copy-{i}"));
        fs::create_dir(&output).unwrap();
        f.run("once", &output).unwrap();
        let batch = fs::read_dir(&output)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let name = batch.file_name().unwrap().to_str().unwrap();
        let plan = name.strip_prefix("pianino-").unwrap();
        let marker = batch.join("attempt-00/candidate.manifest");
        let revision = hex(&sha256(&fs::read(marker).unwrap()));
        let target = output.join(format!("Studio-{}", &revision[..16]));
        fs::write(f.0.join("session.plan"), plan).unwrap();
        fs::write(f.0.join("session.revision"), &revision).unwrap();
        let before = snapshot(&batch);
        let stop = Some(("PN_PUBLICATION_TEST_STOP", fault.as_str()));
        let child = f.child("session", &output, stop);
        assert_eq!(child.status.code(), Some(86), "{fault}: {child:?}");
        assert_eq!(target.exists(), fault == "session:after-rename");
        let saved = snapshot(&output);
        let published = fault == "session:after-rename";
        assert_eq!(first_start::inspect_session(&batch).is_ok(), published);
        let resume = || first_start::session(&output, plan, Some(&revision), false);
        assert_eq!(resume().is_ok(), published);
        assert_eq!(snapshot(&output), saved);
        f.run("session", &output).unwrap();
        let index = target.join("Working/PianinoStudio/NeonPreview/Music/music.pnlib");
        assert!(index.is_file());
        let ready = snapshot(&output);
        assert!(saved.iter().all(|(p, v)| ready.get(p) == Some(v)));
        f.run("session", &output).unwrap();
        assert_eq!(snapshot(&output), ready);
        assert_eq!(snapshot(&batch), before);
        let lease = switch_lab::acquire_lock(&target.join("session.lock"), b"").unwrap();
        assert!(f.run("session", &output).is_err());
        assert!(first_start::inspect_session(&batch).is_err());
        assert!(resume().is_err());
        drop(lease);
        fs::remove_file(index).unwrap();
        assert!(f.run("session", &output).is_err());
        assert!(first_start::inspect_session(&batch).is_err());
        assert!(resume().is_err());
    }
    assert_eq!(snapshot(&f.0.join("App")), original);
    assert!(!f.0.join("Active").exists());
}

#[test]
fn stage_once_rejects_occupied_lock_altered_payload_and_stale_plan() {
    let f = Fixture::new();
    let output = f.0.join("Retry");
    fs::create_dir(&output).unwrap();
    let roots = f.roots();
    let active = f.0.join("Active");
    let inventory = Inventory::discover(&roots);
    let make = || build_candidate(&roots, &inventory, &active, false).unwrap();
    assert!(stage_once::run(&roots, &active, false, make(), &output, "old").is_err());
    assert_eq!(fs::read_dir(&output).unwrap().count(), 0);
    assert!(f.run("once", &roots.settings).is_err());
    f.run("once", &output).unwrap();
    let job = output.join(format!("pianino-{}", hex(&make().fingerprint())));
    let lock = switch_lab::acquire_lock(&job.join("stage.lock"), b"").unwrap();
    assert!(f.run("once", &output).is_err());
    drop(lock);
    let payload = job.join("attempt-00/library.pianino.zip");
    fs::write(payload, b"changed").unwrap();
    let before = snapshot(&output);
    assert!(f.run("once", &output).is_err());
    assert_eq!(snapshot(&output), before);
    assert_eq!(fs::read_dir(&job).unwrap().count(), 2);
}

#[test]
fn missing_parent_occupied_output_and_unavailable_source_are_read_only() {
    let f = Fixture::new();
    f.baseline();
    let occupied = f.0.join("Занято");
    fs::write(&occupied, b"keep").unwrap();
    assert!(f.run("first", &occupied).is_err());
    assert_eq!(fs::read(&occupied).unwrap(), b"keep");
    let absent = f.0.join("not-mounted/working");
    assert!(f.run("first", &absent).is_err());
    assert!(!f.0.join("not-mounted").exists());
    let before = snapshot(&f.0.join("Native"));
    let hash = f.marker("Native", "native.manifest");
    fs::rename(f.0.join("Native"), f.0.join("Offline")).unwrap();
    let output = f.0.join("NoSource");
    let result = first_start::prepare(&f.0.join("Native"), &hash, &output, None);
    assert!(result.is_err() && !output.exists());
    fs::rename(f.0.join("Offline"), f.0.join("Native")).unwrap();
    assert_eq!(snapshot(&f.0.join("Native")), before);
}

#[cfg(windows)]
#[test]
fn exclusive_windows_source_handle_refuses_recovery_without_output() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = Fixture::new();
    f.baseline();
    let primary = f.0.join("draft/previous-studio.json");
    let original = fs::read(&primary).unwrap();
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&primary)
        .unwrap();
    let output = f.0.join("Locked");
    assert!(f.run("draft", &output).is_err());
    assert!(!output.exists());
    drop(locked);
    assert_eq!(fs::read(&primary).unwrap(), original);
    f.run("draft", &output).unwrap();
}

#[test]
fn publication_never_replaces_a_final_or_pending_name() {
    let f = Fixture::new();
    let output = f.0.join("Манифест");
    fs::create_dir(&output).unwrap();
    let root = destination::Directory::acquire(&output).unwrap();
    let marker = output.join("draft.manifest");
    let pending = output.join("draft.manifest.pending");
    fs::write(&marker, b"original-final").unwrap();
    assert!(publication::ready(&root, &output, "draft.manifest", b"new").is_err());
    assert!(!pending.exists());
    fs::write(&pending, b"original-pending").unwrap();
    // Exercise the same no-replace syscall used by the commit path if a
    // competing destination appeared after preflight.
    assert!(publication::move_new(&pending, &marker).is_err());
    assert_eq!(fs::read(&marker).unwrap(), b"original-final");
    assert_eq!(fs::read(&pending).unwrap(), b"original-pending");
    fs::remove_file(&marker).unwrap();
    assert!(publication::ready(&root, &output, "draft.manifest", b"new").is_err());
    assert_eq!(fs::read(&pending).unwrap(), b"original-pending");
    assert!(!marker.exists());
    drop(root);
}

#[test]
fn versioned_draft_commands_bind_format_and_history_index() {
    let f = Fixture::new();
    f.v2_source();
    let original = snapshot(&f.0.join("draft-v2"));
    let versions = f.0.join("versions-v2");
    let original_versions = snapshot(&versions);
    f.plan_hash("plan-v1-source", "Черновики SHA-256: ", "v1-source.sha");
    f.plan_hash("plan-draft-v2", "Черновики SHA-256: ", "draft-v2.sha");
    let old_hash = f.stored("v1-source.sha");
    let new_hash = f.stored("draft-v2.sha");
    assert_ne!(old_hash, new_hash);
    for (command, wrong_hash) in [
        ("--stage-legacy-draft", &new_hash),
        ("--stage-legacy-draft-v2", &old_hash),
    ] {
        let output = f.0.join("Wrong-format");
        assert!(
            cli(&[
                command.into(),
                f.0.join("draft-v2").into_os_string(),
                wrong_hash.into(),
                output.clone().into_os_string(),
            ])
            .is_err()
        );
        assert!(!output.exists());
    }
    let old = f.0.join("Same-source-v1");
    let new = f.0.join("Same-source-v2");
    f.run("v1-source", &old).unwrap();
    f.run("draft-v2", &new).unwrap();
    for (path, hash, header, magic) in [
        (&old, &old_hash, "PIANINO-LEGACY-DRAFT-1\n", b"PNPROJ05"),
        (&new, &new_hash, "PIANINO-LEGACY-DRAFT-2\n", b"PNPROJ07"),
    ] {
        assert!(
            fs::read_to_string(path.join("draft.manifest"))
                .unwrap()
                .starts_with(header)
        );
        assert!(
            fs::read(path.join("primary.pianino"))
                .unwrap()
                .starts_with(magic)
        );
        cli(&[
            "--check-legacy-draft".into(),
            path.as_os_str().to_owned(),
            hash.into(),
        ])
        .unwrap();
    }
    f.plan_hash("plan-version-v2", "Черновики SHA-256: ", "version-v2.sha");
    let indexed = f.0.join("Indexed-v2");
    // A different chosen index is a different proposal, even with the same row.
    fs::copy(
        versions.join("history.json"),
        versions.join("history.json.bak"),
    )
    .unwrap();
    assert!(
        cli(&[
            "--stage-legacy-version-v2".into(),
            versions.clone().into_os_string(),
            ID.into(),
            "backup".into(),
            f.stored("version-v2.sha").into(),
            indexed.clone().into_os_string(),
        ])
        .is_err()
    );
    assert!(!indexed.exists());
    fs::remove_file(versions.join("history.json.bak")).unwrap();
    f.run("version-v2", &indexed).unwrap();
    f.check("version-v2", &indexed, &f.stored("version-v2.sha"))
        .unwrap();
    assert_eq!(
        fs::read(indexed.join("primary.pianino")).unwrap(),
        fs::read(new.join("primary.pianino")).unwrap()
    );
    assert_eq!(
        fs::read(indexed.join("history-index.json")).unwrap(),
        fs::read(versions.join("history.json")).unwrap()
    );
    assert_eq!(snapshot(&f.0.join("draft-v2")), original);
    assert_eq!(snapshot(&versions), original_versions);
}

#[test]
fn versioned_draft_history_keeps_exact_distinct_manual_versions() {
    use crate::recovery::{Reason, Store};
    use pianino_midi::project_file::writing::{self, Dialect};

    let f = Fixture::new();
    f.baseline();
    f.v2_source();
    f.plan_hash("plan-draft-v2", "Черновики SHA-256: ", "draft-v2.sha");
    let archive = f.0.join("DraftArchiveV2");
    f.run("draft-v2", &archive).unwrap();
    f.plan_hash(
        "plan-mixed-history",
        "История SHA-256: ",
        "mixed-history.sha",
    );
    let sources = [
        "Native",
        "Offer",
        "DraftArchive",
        "DraftArchiveV2",
        "draft",
        "draft-v2",
    ];
    let before: Vec<_> = sources.iter().map(|p| snapshot(&f.0.join(p))).collect();
    let original = fs::read(f.0.join("DraftArchive/primary.pianino")).unwrap();
    let upgraded = fs::read(archive.join("primary.pianino")).unwrap();
    assert!(original.starts_with(b"PNPROJ05") && upgraded.starts_with(b"PNPROJ07"));
    let envelope = writing::open(&upgraded).unwrap().unwrap();
    assert_eq!(envelope.draft.text, V2_RAW);
    assert!(envelope.draft.resume && envelope.active.is_none());
    let Dialect::LegacyTextV1(rules) = &envelope.draft.dialect else {
        panic!("versioned draft lost its explicit legacy dialect");
    };
    assert!(
        rules
            .delays
            .iter()
            .any(|p| p.character == ';' && p.milliseconds == 55 && p.manual)
    );
    assert!(
        rules
            .delays
            .iter()
            .any(|p| p.character == ':' && p.milliseconds == 0 && !p.manual)
    );

    // The history checker consumes the sealed archive, not the original folder.
    fs::rename(f.0.join("draft-v2"), f.0.join("draft-v2-unavailable")).unwrap();
    let output = f.0.join("MixedHistory");
    f.run("mixed-history", &output).unwrap();
    f.check("mixed-history", &output, "unused").unwrap();
    fs::rename(f.0.join("draft-v2-unavailable"), f.0.join("draft-v2")).unwrap();
    let receipt = fs::read_to_string(output.join(publication::APPLIED)).unwrap();
    assert!(receipt.starts_with("PIANINO-APPLIED-DRAFT-HISTORY-1\n"));
    for (ordinal, directory, payload) in [
        (1, "DraftArchive", &original),
        (2, "DraftArchiveV2", &upgraded),
    ] {
        assert!(receipt.contains(&format!(
            "selection={ordinal:02};{};primary.pianino;{}\n",
            f.marker(directory, "draft.manifest"),
            hex(&sha256(payload))
        )));
    }
    let profile = output.join("PianinoStudio/NeonPreview");
    assert!(!profile.join("Music/studio.pns").exists());
    let store = Store::new(profile.join("Versions"));
    let entries = store.list().unwrap();
    assert_eq!(entries.len(), 2);
    for (ordinal, expected) in [(1, &original), (2, &upgraded)] {
        let title = format!("Перенос {ordinal:02} · Основной черновик");
        let entry = entries.iter().find(|entry| entry.title == title).unwrap();
        assert_eq!(entry.reason, Reason::Manual);
        assert_eq!(&store.load(entry).unwrap(), expected);
    }
    let ready = snapshot(&output);
    assert!(f.run("mixed-history", &output).is_err());
    assert_eq!(snapshot(&output), ready);
    let project = archive.join("primary.pianino");
    let mut tampered = upgraded.clone();
    *tampered.last_mut().unwrap() ^= 1;
    fs::write(&project, tampered).unwrap();
    let refused = f.0.join("MixedHistory-tampered");
    assert!(f.run("mixed-history", &refused).is_err());
    assert!(!refused.exists());
    assert!(f.check("mixed-history", &output, "unused").is_err());
    fs::write(project, upgraded).unwrap();
    f.check("mixed-history", &output, "unused").unwrap();
    assert_eq!(
        sources
            .iter()
            .map(|p| snapshot(&f.0.join(p)))
            .collect::<Vec<_>>(),
        before
    );
}

#[test]
fn versioned_draft_status_requires_payload_and_known_format() {
    let f = Fixture::new();
    f.v2_source();
    f.plan_hash("plan-v1-source", "Черновики SHA-256: ", "v1-source.sha");
    f.plan_hash("plan-draft-v2", "Черновики SHA-256: ", "draft-v2.sha");
    for (operation, directory) in [("v1-source", "Status-v1"), ("draft-v2", "Status-v2")] {
        let output = f.0.join(directory);
        f.run(operation, &output).unwrap();
        let original = snapshot(&output);
        f.report_draft("inspect-draft", &output, "verified-initial");
        f.report_draft("inspect-unconfirmed-draft", &output, "unconfirmed");
        f.report_draft("inspect-mismatched-draft", &output, "receipt-mismatch");
        assert_eq!(snapshot(&output), original);

        let project = output.join("primary.pianino");
        let bytes = fs::read(&project).unwrap();
        let mut damaged = bytes.clone();
        *damaged.last_mut().unwrap() ^= 1;
        fs::write(&project, damaged).unwrap();
        let before = snapshot(&output);
        f.report_draft("inspect-draft", &output, "needs-review");
        assert_eq!(snapshot(&output), before);
        fs::write(project, bytes).unwrap();

        let marker = output.join("draft.manifest");
        let manifest = fs::read_to_string(&marker).unwrap();
        let (_, remainder) = manifest.split_once('\n').unwrap();
        fs::write(&marker, format!("PIANINO-LEGACY-DRAFT-999\n{remainder}")).unwrap();
        // The inspector supplies the new matching digest; an unknown format
        // still cannot become ready by changing only the outer checksum.
        let before = snapshot(&output);
        f.report_draft("inspect-draft", &output, "needs-review");
        assert_eq!(snapshot(&output), before);
        fs::write(&marker, manifest).unwrap();

        let pending = output.join("draft.manifest.pending");
        fs::write(&pending, b"partial").unwrap();
        let before = snapshot(&output);
        f.report_draft("inspect-draft", &output, "conflict");
        assert_eq!(snapshot(&output), before);
        fs::remove_file(pending).unwrap();
        f.report_draft("inspect-draft", &output, "verified-initial");
        assert_eq!(snapshot(&output), original);
    }
}

#[test]
fn versioned_draft_publication_preserves_crash_and_no_overwrite_guards() {
    let f = Fixture::new();
    f.v2_source();
    f.plan_hash("plan-draft-v2", "Черновики SHA-256: ", "draft-v2.sha");
    let before = snapshot(&f.0.join("draft-v2"));
    let hash = f.stored("draft-v2.sha");
    for phase in [
        "root-created",
        "payload-verified",
        "partial-receipt",
        "prepared",
        "renamed",
        "published",
    ] {
        let output = f.0.join(format!("v2-{phase}"));
        let child = f.child(
            "draft-v2",
            &output,
            Some((
                "PN_PUBLICATION_TEST_STOP",
                &format!("draft.manifest:{phase}"),
            )),
        );
        assert_eq!(child.status.code(), Some(86), "{phase}: {child:?}");
        let committed = matches!(phase, "renamed" | "published");
        assert_eq!(output.join("draft.manifest").is_file(), committed);
        assert_eq!(
            output.join("draft.manifest.pending").is_file(),
            matches!(phase, "partial-receipt" | "prepared")
        );
        assert_eq!(f.check("draft-v2", &output, &hash).is_ok(), committed);
        if committed {
            f.report_draft("inspect-draft", &output, "verified-initial");
        } else {
            f.report_draft(
                "inspect-unconfirmed-draft",
                &output,
                if matches!(phase, "partial-receipt" | "prepared") {
                    "pending"
                } else {
                    "incomplete"
                },
            );
        }
        let partial = snapshot(&output);
        assert!(f.run("draft-v2", &output).is_err());
        assert_eq!(snapshot(&output), partial, "existing v2 attempt was reused");
    }
    let failed = f.0.join("v2-short-write");
    let child = f.child(
        "draft-v2",
        &failed,
        Some(("PN_PUBLICATION_TEST_FAIL", "draft.manifest:partial-receipt")),
    );
    assert_eq!(child.status.code(), Some(87), "{child:?}");
    assert!(failed.join("draft.manifest.pending").is_file());
    assert!(!failed.join("draft.manifest").exists());
    assert!(f.check("draft-v2", &failed, &hash).is_err());
    let retained = snapshot(&failed);
    let fresh = f.0.join("v2-fresh-retry");
    f.run("draft-v2", &fresh).unwrap();
    f.check("draft-v2", &fresh, &hash).unwrap();
    assert_eq!(snapshot(&failed), retained);
    assert_eq!(snapshot(&f.0.join("draft-v2")), before);
}
