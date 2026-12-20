use super::*;
use crate::{Inventory, Overrides, Roots};
use std::{
    collections::BTreeMap,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

const ID: &str = "00000000000000000000000000000001";
const SCORE: &[u8] = include_bytes!("../../../../../fixtures/t08-tail.autoplay");
const SETTINGS: &[u8] = br#"{"Format":1,"Application":"Tower_Unite_Instrument_Autoplayer.Properties.Settings","Release":"3.18.7","Values":{}}"#;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "pn-draft-profile-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::create_dir_all(path.join("App/UserData/playlist")).unwrap();
        fs::create_dir(path.join("Local")).unwrap();
        fs::create_dir(path.join("published")).unwrap();
        fs::create_dir(path.join("draft")).unwrap();
        fs::write(path.join("App/UserData/settings.json"), SETTINGS).unwrap();
        fs::write(
            path.join(format!("App/UserData/playlist/{ID}.autoplay")),
            SCORE,
        )
        .unwrap();
        fs::write(path.join("App/UserData/playlist/library.json"), format!(
            r#"{{"Version":1,"Entries":[{{"Id":"{ID}","FileName":"{ID}.autoplay","Title":"Этюд","ContentHash":"{}"}}],"LegacyImported":true,"Repeat":"None","Shuffle":false}}"#,
            hex(&sha256(SCORE)))).unwrap();
        fs::write(
            path.join("App/UserData/playlist/workspace.json"),
            br#"{"Version":1,"Collections":[]}"#,
        )
        .unwrap();
        let document = r#"{"Format":"3.2","Notes":"q w","NormalDelayMs":80,"FastDelayMs":40,"SingleKeyHoldMs":60,"ChordInternalDelayMs":0,"MaxNotesPerBurst":5,"BurstGapMs":15,"Delays":[],"Mappings":[],"TimedNotes":[],"MidiEvents":[],"DurationMs":0,"TimingReferenceNormalMs":80}"#;
        let snapshot =
            format!(r#"{{"Document":{document},"RawNotation":"q w [","HasRawDraft":true}}"#);
        let quoted = snapshot
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r");
        let envelope = format!(
            r#"{{"Version":1,"Snapshot":"{quoted}","Sha256":"{}"}}"#,
            hex(&sha256(snapshot.as_bytes()))
        );
        fs::write(path.join("draft/previous-studio.json"), &envelope).unwrap();
        fs::write(path.join("draft/previous-studio.json.bak"), &envelope).unwrap();
        Self(path)
    }

    fn base(&self) -> PathBuf {
        let roots = Roots::new(
            self.0.join("App"),
            self.0.join("Local"),
            Overrides::default(),
        )
        .unwrap();
        let active = self.0.join("active");
        let plan =
            super::super::build_candidate(&roots, &Inventory::discover(&roots), &active, false)
                .unwrap();
        let hash = hex(&plan.fingerprint());
        stage_once::run(
            &roots,
            &active,
            false,
            plan,
            &self.0.join("published"),
            &hash,
        )
        .unwrap();
        self.0.join("published").join(format!("pianino-{hash}"))
    }

    fn archive(&self) -> ArchiveChoice {
        // The fixture's v2 proposal uses the same normal source route as the
        // application, then reopens solely from the resulting saved archive.
        let source = self.0.join("draft");
        let archive = self.0.join("archive");
        // Source and archive builders deliberately keep their private types.
        // The pure plan digest can be obtained from this deterministic source
        // by staging into a test-only private helper below.
        let hash = draft_archive::stage_fixture_v2(&source, &archive).unwrap();
        ArchiveChoice {
            path: archive,
            digest: hash,
            names: vec!["primary.pianino".into(), "backup.pianino".into()],
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn draft_profile_initial_and_live_checks_have_different_lifetimes() {
    let f = Fixture::new();
    let base = f.base();
    let archive = f.archive();
    let output = f.0.join("profile");
    let captured = Captured::load(&base, vec![archive], Some(&output)).unwrap();
    let receipt = prepare(&captured, &output, &captured.plan.digest()).unwrap();
    drop(captured);
    let profile = output.join("Working/PianinoStudio/NeonPreview");
    let mut keys = crate::shortcut_bindings::Bindings::default();
    keys.set(0, 117).unwrap();
    fs::write(profile.join("shortcuts.v1"), keys.bytes()).unwrap();
    let history = crate::recovery::Store::new(profile.join("Versions"));
    let entries = history.list().unwrap();
    assert_eq!(entries.len(), 2);
    let data = history.load(&entries[0]).unwrap();
    history
        .put(&data, crate::recovery::Reason::Manual, "Поздняя правка")
        .unwrap();
    fs::remove_dir_all(f.0.join("published")).unwrap();
    fs::remove_dir_all(f.0.join("archive")).unwrap();
    fs::remove_dir_all(f.0.join("App")).unwrap();
    fs::remove_dir_all(f.0.join("draft")).unwrap();
    let moved = f.0.join("перемещённый 🎹");
    fs::rename(&output, &moved).unwrap();
    assert_eq!(inspect(&moved).unwrap(), receipt);
    let history =
        crate::recovery::Store::new(moved.join("Working/PianinoStudio/NeonPreview/Versions"));
    assert_eq!(history.list().unwrap().len(), 3);
    assert_eq!(
        fs::read(moved.join("Working/PianinoStudio/NeonPreview/shortcuts.v1")).unwrap(),
        keys.bytes()
    );
    let _lease = switch_lab::acquire_lock(&moved.join("session.lock"), b"").unwrap();
    assert!(inspect(&moved).is_ok());
    let args = vec![
        "--resume-draft-profile".into(),
        moved.into_os_string(),
        receipt.digest().into(),
    ];
    assert!(command(&args).unwrap().is_err());
}

#[test]
fn draft_profile_changed_unselected_member_and_occupied_output_refuse() {
    let f = Fixture::new();
    let base = f.base();
    let mut archive = f.archive();
    archive.names.truncate(1);
    let output = f.0.join("profile");
    let captured = Captured::load(&base, vec![archive.clone()], Some(&output)).unwrap();
    let old = fs::read(archive.path.join("backup.pianino")).unwrap();
    fs::write(archive.path.join("backup.pianino"), b"changed").unwrap();
    assert!(prepare(&captured, &output, &captured.plan.digest()).is_err());
    assert!(!output.exists());
    fs::write(archive.path.join("backup.pianino"), old).unwrap();
    fs::create_dir(&output).unwrap();
    fs::write(output.join("keep"), b"untouched").unwrap();
    assert!(prepare(&captured, &output, &captured.plan.digest()).is_err());
    assert_eq!(fs::read(output.join("keep")).unwrap(), b"untouched");
}

#[test]
fn draft_profile_selection_merges_same_archive_but_refuses_duplicate_pair() {
    let f = Fixture::new();
    let hash = "a".repeat(64);
    let path = f.0.join("draft").into_os_string();
    let mut args = vec![
        path.clone(),
        hash.clone().into(),
        "primary.pianino".into(),
        path,
        hash.into(),
        "backup.pianino".into(),
    ];
    let selected = choices(&args).unwrap();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].names, ["primary.pianino", "backup.pianino"]);
    args[5] = "primary.pianino".into();
    assert!(choices(&args).is_err());
}

#[cfg(unix)]
#[test]
fn draft_profile_refuses_redirected_destination_parent_before_writing() {
    let f = Fixture::new();
    let base = f.base();
    let archive = f.archive();
    std::os::unix::fs::symlink(f.0.join("Local"), f.0.join("redirect")).unwrap();
    let output = f.0.join("redirect/profile");
    assert!(Captured::load(&base, vec![archive], Some(&output)).is_err());
    assert!(!f.0.join("Local/profile").exists());
}

const WORKER: &str = "plan::draft_profile::tests::draft_profile_publication_worker";

fn create_child(base: &Path, archive: &ArchiveChoice, output: &Path, digest: &str) -> Command {
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args(["--exact", WORKER, "--ignored", "--nocapture"])
        .env("PN_DRAFT_PROFILE_TEST_BASE", base)
        .env("PN_DRAFT_PROFILE_TEST_ARCHIVE", &archive.path)
        .env("PN_DRAFT_PROFILE_TEST_ARCHIVE_HASH", hex(&archive.digest))
        .env("PN_DRAFT_PROFILE_TEST_MEMBERS", archive.names.join(","))
        .env("PN_DRAFT_PROFILE_TEST_OUTPUT", output)
        .env("PN_DRAFT_PROFILE_TEST_PLAN", digest)
        .env_remove("PIANINO_DRAFT_PROFILE")
        .env_remove("PIANINO_COPY")
        .env_remove("PN_PUBLICATION_TEST_STOP")
        .env_remove("PN_PUBLICATION_TEST_FAIL");
    child
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    fn visit(root: &Path, path: &Path, out: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            let relative = path.strip_prefix(root).unwrap().to_owned();
            if path.is_dir() {
                out.insert(relative, None);
                visit(root, &path, out);
            } else {
                out.insert(relative, Some(fs::read(path).unwrap()));
            }
        }
    }
    let mut result = BTreeMap::new();
    visit(root, root, &mut result);
    result
}

#[test]
#[ignore]
fn draft_profile_publication_worker() {
    let args = [
        OsString::from("--create-draft-profile"),
        std::env::var_os("PN_DRAFT_PROFILE_TEST_BASE").unwrap(),
        std::env::var_os("PN_DRAFT_PROFILE_TEST_OUTPUT").unwrap(),
        std::env::var_os("PN_DRAFT_PROFILE_TEST_PLAN").unwrap(),
        std::env::var_os("PN_DRAFT_PROFILE_TEST_ARCHIVE").unwrap(),
        std::env::var_os("PN_DRAFT_PROFILE_TEST_ARCHIVE_HASH").unwrap(),
        std::env::var_os("PN_DRAFT_PROFILE_TEST_MEMBERS").unwrap(),
    ];
    if let Err(error) = command(&args).unwrap() {
        eprintln!("{error}");
        std::process::exit(87);
    }
}

#[test]
fn draft_profile_interrupted_publication_never_reuses_pending_package() {
    for phase in ["root-created", "before-rename"] {
        for (kind, code) in [
            ("PN_PUBLICATION_TEST_FAIL", 87),
            ("PN_PUBLICATION_TEST_STOP", 86),
        ] {
            let f = Fixture::new();
            let base = f.base();
            let archive = f.archive();
            let captured = Captured::load(&base, vec![archive.clone()], None).unwrap();
            let digest = captured.plan.digest();
            drop(captured);
            let sources = ["App", "Local", "published", "draft", "archive"];
            let before: Vec<_> = sources.iter().map(|p| snapshot(&f.0.join(p))).collect();
            let output = f.0.join("profile");
            let failed = create_child(&base, &archive, &output, &digest)
                .env(kind, format!("{MARKER}:{phase}"))
                .output()
                .unwrap();
            assert_eq!(failed.status.code(), Some(code), "{failed:?}");
            assert!(!output.exists());
            let pending: Vec<_> = fs::read_dir(&f.0)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| {
                    path.file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with(".pn-draft-profile-")
                })
                .collect();
            assert_eq!(pending.len(), 1);
            let pending = &pending[0];
            let pending_before = snapshot(pending);
            let old_receipt = inspect(pending);
            if phase == "root-created" {
                assert!(old_receipt.is_err());
            } else {
                // A fully verified pending package may be inspected by its
                // explicit path. Retry must still allocate a fresh package.
                assert!(old_receipt.is_ok());
            }
            let retry = create_child(&base, &archive, &output, &digest)
                .output()
                .unwrap();
            assert!(retry.status.success(), "{retry:?}");
            let receipt = inspect(&output).unwrap();
            assert_eq!(receipt.plan.digest(), digest);
            if let Ok(old) = old_receipt {
                assert_ne!(receipt.native, old.native);
            }
            assert!(pending.is_dir());
            assert_eq!(snapshot(pending), pending_before);
            for (source, expected) in sources.iter().zip(&before) {
                assert_eq!(&snapshot(&f.0.join(source)), expected);
            }
        }
    }
}

#[test]
fn draft_profile_output_cannot_change_active_package_inventory() {
    let f = Fixture::new();
    let base = f.base();
    let archive = f.archive();
    let active = f.0.join("active-package");
    let captured = Captured::load(&base, vec![archive.clone()], Some(&active)).unwrap();
    let receipt = prepare(&captured, &active, &captured.plan.digest()).unwrap();
    drop(captured);
    let before = snapshot(&active);
    for marker in ["PIANINO_DRAFT_PROFILE", "PIANINO_COPY"] {
        for relative in ["NewPackage", "Working/NewPackage"] {
            let output = active.join(relative);
            let failed = create_child(&base, &archive, &output, &receipt.plan.digest())
                .env(marker, receipt.digest())
                .env("LOCALAPPDATA", active.join("Working"))
                .env("APPDATA", active.join("Working"))
                .output()
                .unwrap();
            assert_eq!(failed.status.code(), Some(87), "{failed:?}");
            assert!(!output.exists());
            assert_eq!(snapshot(&active), before);
            assert_eq!(inspect(&active).unwrap(), receipt);
        }
    }
}
