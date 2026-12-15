//! Run the real preparation paths in separate test processes. No hooks in
//! the shipping binary, no external drive or installed profile touched.
use super::*;
use crate::Overrides;
use std::{
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const ID: &str = "00000000000000000000000000000001";
const SCORE: &[u8] = include_bytes!("../../../../../fixtures/t08-tail.autoplay");
const SETTINGS: &[u8] = br#"{"Format":1,"Application":"Tower_Unite_Instrument_Autoplayer.Properties.Settings","Release":"3.18.7","Values":{}}"#;
const WORKER: &str = "plan::publication_tests::worker";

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
        use std::ffi::OsString;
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
            _ => panic!("unexpected operation"),
        }
    }

    fn check(&self, operation: &str, output: &Path, hash: &str) -> Result<(), String> {
        match operation {
            "candidate" => super::revision_check::check(output, hash).map_err(str::to_owned),
            "native" => super::native::check(output, hash),
            "first" => first_start::check(output, hash),
            "offer" => recovery_offer::check(output, hash),
            "draft" => draft_archive::check(output, hash),
            "applied" => recovery_offer::apply(
                &self.0.join("Native"),
                &self.marker("Native", "native.manifest"),
                &self.0.join("Offer"),
                &self.marker("Offer", "recovery.manifest"),
                output,
                true,
            ),
            "history" => self.history("--check-draft-history", Some(output)),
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
