use super::super::{build_candidate, first_start, native, revision_check, stage};
use super::*;
use crate::{Inventory, Overrides, library::Library, queue::Queue};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

const A: &str = "00000000000000000000000000000001";
const B: &str = "00000000000000000000000000000002";
const C: &str = "00000000000000000000000000000003";
const D: &str = "00000000000000000000000000000004";
const ACTIVE: &[u8] = include_bytes!("../../../../../fixtures/t08-tail.autoplay");
const REMOVED: &[u8] = include_bytes!("../../../../../fixtures/t05-streams.autoplay");
const SETTINGS: &[u8] = br#"{"Format":1,"Application":"Tower_Unite_Instrument_Autoplayer.Properties.Settings","Release":"3.18.7","Values":{}}"#;

fn entry(id: &str, bytes: &[u8]) -> String {
    format!(
        r#"{{"Id":"{id}","FileName":"{id}.autoplay","Title":"Сохранённая запись","ContentHash":"{}","Source":"D:/private/source.mid","Future":{{"raw":1.2300e+02}}}}"#,
        hex(&sha256(bytes))
    )
}

fn removed(id: &str) -> String {
    format!(
        r#"{{"Entry":{},"BeforeId":"{A}","AfterId":"","Position":3,"BatchId":"{D}","RemovedAtUtc":"\/Date(1794896701069)\/","UnknownRemoval":"exact"}}"#,
        entry(id, REMOVED)
    )
}

fn index() -> Vec<u8> {
    format!("\u{feff}{{\r\n\"Version\":1,\"LegacyImported\":true,\"Repeat\":\"None\",\"Shuffle\":false,\"Entries\":[{}],\"Trash\":[{}],\"ExtendedTrash3130\":[{}],\"UnknownIndex\": [1.2300e+02,null]}}\r\n", entry(A, ACTIVE), removed(B), removed(C)).into_bytes()
}

fn workspace() -> Vec<u8> {
    format!(r#"{{"Version":1,"Collections":[],"Queue":["{B}","{D}"],"QueueAtEnd":["{A}"],"SkipUnavailable":false,"Session":{{"Revision":3,"SelectedId":"{A}","OpenedId":"{A}","Search":"","Sort":1,"TopIndex":0,"PositionMs":1000.25}},"UnknownWorkspace": {{"exact":"\u0410"}}}}"#).into_bytes()
}

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "pn-preservation-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::create_dir_all(path.join("App/UserData/playlist")).unwrap();
        fs::create_dir(path.join("Local")).unwrap();
        let this = Self(path);
        let roots = this.roots();
        fs::write(roots.settings.join("settings.json"), SETTINGS).unwrap();
        fs::write(roots.playlist.join("library.json"), index()).unwrap();
        fs::write(roots.playlist.join("workspace.json"), workspace()).unwrap();
        for (id, bytes) in [(A, ACTIVE), (B, REMOVED), (C, REMOVED)] {
            fs::write(roots.playlist.join(format!("{id}.autoplay")), bytes).unwrap();
        }
        this
    }

    fn roots(&self) -> Roots {
        Roots::new(
            self.0.join("App"),
            self.0.join("Local"),
            Overrides::default(),
        )
        .unwrap()
    }

    fn plan(&self) -> Plan {
        let roots = self.roots();
        build_candidate(
            &roots,
            &Inventory::discover(&roots),
            &self.0.join("Active"),
            false,
        )
        .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn preservation_keeps_exact_trash_identities_workspace_and_unavailable_queue() {
    let f = Fixture::new();
    let plan = f.plan();
    assert!(!plan.blocked, "{}", plan.lines.join("\n"));
    let archive = plan.payload.unwrap().preservation.unwrap();
    let summary = validate(&archive).unwrap();
    assert_eq!(
        summary,
        Summary {
            active: 1,
            trash: 2,
            queue: 3,
            unavailable: 2
        }
    );
    let files = zip::read_preservation(&archive).unwrap();
    assert_eq!(files["library.json"], index());
    assert_eq!(files["workspace.json"], workspace());
    assert_eq!(files[&format!("trash/{B}.autoplay")], REMOVED);
    assert_eq!(files[&format!("trash/{C}.autoplay")], REMOVED);
    assert_eq!(files.len(), 6);
    let report = std::str::from_utf8(&files["report.txt"]).unwrap();
    assert!(report.contains(&format!("queue[0]={B};state=trash-unavailable")));
    assert!(report.contains(&format!("queue[1]={D};state=missing-unavailable")));
    assert!(report.contains(&format!("queue_at_end[0]={A};state=active-deferred")));
    assert!(
        report.contains("skip_unavailable=false\naction=preserved-inactive\nautoplay=disabled")
    );
    assert_eq!(
        fs::read(f.roots().playlist.join("library.json")).unwrap(),
        index()
    );
    assert!(!f.0.join("Active").exists());
    assert_eq!(f.plan().payload.unwrap().preservation.unwrap(), archive);
}

fn through_first_start(with_ui: bool) {
    let f = Fixture::new();
    let roots = f.roots();
    let ui_name = pianino_neon::notifications::LEGACY_UI_FILE;
    if with_ui {
        fs::write(roots.settings.join(ui_name), b"{\"ReducedMotion\":true}").unwrap();
    }
    let plan = f.plan();
    assert!(!plan.blocked, "{}", plan.lines.join("\n"));
    let expected = plan.payload.as_ref().unwrap().preservation.clone().unwrap();
    let fingerprint = hex(&plan.fingerprint());
    let candidate = f.0.join("Candidate");
    stage(
        &roots,
        &f.0.join("Active"),
        false,
        plan,
        &candidate,
        &fingerprint,
    )
    .unwrap();
    let marker = fs::read(candidate.join("candidate.manifest")).unwrap();
    assert!(marker.starts_with(b"PIANINO-INACTIVE-REVISION-5\n"));
    let candidate_hash = hex(&sha256(&marker));
    revision_check::check(&candidate, &candidate_hash).unwrap();
    let native_path = f.0.join("Native");
    native::materialize(&candidate, &candidate_hash, &native_path).unwrap();
    let native_marker = fs::read(native_path.join("native.manifest")).unwrap();
    assert!(native_marker.starts_with(b"PIANINO-NATIVE-LIBRARY-5\n"));
    let native_hash = hex(&sha256(&native_marker));
    let moved = f.0.join("MovedNative");
    fs::rename(&native_path, &moved).unwrap();
    native::check(&moved, &native_hash).unwrap();
    assert_eq!(fs::read(moved.join(NAME)).unwrap(), expected);
    let library = Library::open(moved.join("Music")).unwrap();
    assert_eq!(library.songs().len(), 1);
    assert_eq!(library.songs()[0].digest, sha256(ACTIVE));
    let queue = Queue::decode(&fs::read(moved.join("Music/queue.pnq")).unwrap()).unwrap();
    assert!(queue.items.is_empty() && queue.current.is_none() && queue.position == 0);
    let exported = f.0.join("RecoveredPlaylist");
    let args = [
        std::ffi::OsString::from("--export-preserved-playlist"),
        moved.clone().into_os_string(),
        native_hash.clone().into(),
        exported.clone().into_os_string(),
    ];
    super::super::switch_command(&args).unwrap().unwrap();
    for (id, bytes) in [(A, ACTIVE), (B, REMOVED), (C, REMOVED)] {
        assert_eq!(
            fs::read(exported.join(format!("{id}.autoplay"))).unwrap(),
            bytes
        );
    }
    assert_eq!(fs::read(exported.join("library.json")).unwrap(), index());
    assert_eq!(
        fs::read(exported.join("workspace.json")).unwrap(),
        workspace()
    );
    assert!(exported.join("legacy-export.manifest").is_file());
    assert!(native::export_preserved(&moved, &native_hash, &exported).is_err());
    fs::write(moved.join(NAME), b"corrupted").unwrap();
    let refused = f.0.join("RefusedExport");
    assert!(native::export_preserved(&moved, &native_hash, &refused).is_err());
    assert!(!refused.exists());
    fs::write(moved.join(NAME), &expected).unwrap();
    let first = f.0.join("FirstStart");
    first_start::prepare(&moved, &native_hash, &first, None).unwrap();
    let receipt = fs::read(first.join("first-start.manifest")).unwrap();
    let first_hash = hex(&sha256(&receipt));
    first_start::check(&first, &first_hash).unwrap();
    let copy = first.join("PianinoStudio/NeonPreview");
    assert_eq!(fs::read(copy.join(NAME)).unwrap(), expected);
    assert_eq!(copy.join(ui_name).exists(), with_ui);
    fs::write(copy.join(NAME), b"corrupted").unwrap();
    assert!(first_start::check(&first, &first_hash).is_err());
    assert_eq!(fs::read(moved.join(NAME)).unwrap(), expected);
    assert_eq!(fs::read(candidate.join(NAME)).unwrap(), expected);
    assert_eq!(
        fs::read(roots.playlist.join("library.json")).unwrap(),
        index()
    );
    assert_eq!(
        fs::read(roots.playlist.join(format!("{B}.autoplay"))).unwrap(),
        REMOVED
    );
    assert!(!f.0.join("Active").exists());
}

#[test]
fn preservation_survives_candidate_native_relocation_and_first_start_without_ui() {
    through_first_start(false);
}

#[test]
fn preservation_survives_candidate_native_relocation_and_first_start_with_ui() {
    through_first_start(true);
}

#[test]
fn preservation_capture_rejects_valid_transient_archive_after_source_is_restored() {
    let f = Fixture::new();
    let plan = f.plan();
    assert!(!plan.blocked);
    let plan_hash = hex(&plan.fingerprint());
    let candidate = f.0.join("Candidate");
    stage(
        &f.roots(),
        &f.0.join("Active"),
        false,
        plan,
        &candidate,
        &plan_hash,
    )
    .unwrap();
    let candidate_hash = hex(&sha256(
        &fs::read(candidate.join("candidate.manifest")).unwrap(),
    ));
    let source = f.0.join("Native");
    native::materialize(&candidate, &candidate_hash, &source).unwrap();
    let seal = hex(&sha256(&fs::read(source.join("native.manifest")).unwrap()));
    let confirmed = native::Initial::load(&source, &seal).unwrap();
    let original = fs::read(source.join(NAME)).unwrap();
    let mut files = zip::read_preservation(&original).unwrap();
    // An internally valid archive with the same file length and identities,
    // but a different unknown metadata value, must still fail the old seal.
    let raw = String::from_utf8(files["library.json"].clone())
        .unwrap()
        .replace("1.2300e+02", "1.2400e+02");
    files.insert("library.json".into(), raw.into_bytes());
    let transient = zip::write_preservation(&files).unwrap();
    assert_eq!(transient.len(), original.len());
    assert!(validate(&transient).is_ok());
    fs::write(source.join(NAME), &transient).unwrap();
    let captured = fs::read(source.join(NAME)).unwrap();
    fs::write(source.join(NAME), &original).unwrap();
    native::check(&source, &seal).unwrap();
    assert!(confirmed.confirm_preservation_capture(&captured).is_err());
    confirmed.confirm_preservation_capture(&original).unwrap();
    let output = f.0.join("Export");
    native::export_preserved(&source, &seal, &output).unwrap();
    assert_eq!(fs::read(output.join("library.json")).unwrap(), index());
}

#[test]
fn preservation_rejects_changed_missing_extra_or_mislabeled_contents() {
    let f = Fixture::new();
    let bytes = f.plan().payload.unwrap().preservation.unwrap();
    let original = zip::read_preservation(&bytes).unwrap();
    for mutation in 0..6 {
        let mut files = original.clone();
        match mutation {
            0 => {
                files.remove(&format!("trash/{B}.autoplay"));
            }
            1 => {
                files.insert(format!("trash/{B}.autoplay"), ACTIVE.to_vec());
            }
            2 => {
                files.insert(format!("trash/{D}.autoplay"), REMOVED.to_vec());
            }
            3 => {
                files.insert("report.txt".into(), b"all migrated".to_vec());
            }
            4 => {
                files.insert(
                    "workspace.json".into(),
                    workspace().into_iter().chain([b' ']).collect(),
                );
            }
            _ => {
                let changed = String::from_utf8(files["library.json"].clone())
                    .unwrap()
                    .replace(B, A);
                files.insert("library.json".into(), changed.into_bytes());
            }
        }
        // Whitespace-only workspace changes are valid exact snapshots; the
        // enclosing revision hash (not its semantic report) pins those bytes.
        let changed = zip::write_preservation(&files).unwrap();
        if mutation == 4 {
            assert!(validate(&changed).is_ok());
            assert_ne!(sha256(&changed), sha256(&bytes));
        } else {
            assert!(validate(&changed).is_err(), "mutation={mutation}");
        }
    }
    let mut active = HashMap::from([(A.to_owned(), sha256(ACTIVE))]);
    verify_active(&bytes, &active).unwrap();
    active.insert(A.to_owned(), sha256(REMOVED));
    assert!(verify_active(&bytes, &active).is_err());
    assert!(zip::read(&bytes).is_err());
}

#[test]
fn preservation_invalid_ids_envelopes_and_duplicate_queue_links_block_plan() {
    let f = Fixture::new();
    let raw = String::from_utf8(index()).unwrap();
    for bad in [
        raw.replace(C, B),
        raw.replace(B, A),
        raw.replace("\"Position\":3", "\"Position\":-1"),
        raw.replace(".autoplay", "../escape.autoplay"),
        raw.replace("1794896701069", "-62135596800000"),
    ] {
        fs::write(f.roots().playlist.join("library.json"), &bad).unwrap();
        assert!(f.plan().blocked);
    }
    fs::write(f.roots().playlist.join("library.json"), index()).unwrap();
    let ws = String::from_utf8(workspace()).unwrap().replace(
        &format!("\"QueueAtEnd\":[\"{A}\"]"),
        &format!("\"QueueAtEnd\":[\"{B}\"]"),
    );
    fs::write(f.roots().playlist.join("workspace.json"), ws).unwrap();
    let plan = f.plan();
    assert!(plan.blocked);
    assert!(plan.payload.unwrap().preservation.is_none());
}

#[test]
fn preservation_source_content_hash_is_independent_from_observed_file_hash() {
    let f = Fixture::new();
    let raw = String::from_utf8(index())
        .unwrap()
        .replace(&hex(&sha256(ACTIVE)), &hex(&[7; 32]))
        .replace(&hex(&sha256(REMOVED)), &hex(&[8; 32]));
    fs::write(f.roots().playlist.join("library.json"), &raw).unwrap();
    let plan = f.plan();
    assert!(!plan.blocked, "{}", plan.lines.join("\n"));
    let preserved = plan
        .payload
        .as_ref()
        .unwrap()
        .preservation
        .as_ref()
        .unwrap();
    let files = zip::read_preservation(preserved).unwrap();
    assert_eq!(files["library.json"], raw.as_bytes());
    let observed = std::str::from_utf8(&files["files.sha256"]).unwrap();
    assert!(observed.contains(&format!("active={A};sha256={}", hex(&sha256(ACTIVE)))));
    assert!(observed.contains(&format!("trash={B};sha256={}", hex(&sha256(REMOVED)))));
    let candidate = f.0.join("Candidate");
    let hash = hex(&plan.fingerprint());
    stage(
        &f.roots(),
        &f.0.join("Active"),
        false,
        plan,
        &candidate,
        &hash,
    )
    .unwrap();
    let receipt = fs::read(candidate.join("candidate.manifest")).unwrap();
    native::materialize(&candidate, &hex(&sha256(&receipt)), &f.0.join("Native")).unwrap();
}

#[test]
fn preservation_source_change_after_capture_never_publishes_ready_candidate() {
    let f = Fixture::new();
    let plan = f.plan();
    assert!(!plan.blocked);
    let hash = hex(&plan.fingerprint());
    fs::write(f.roots().playlist.join(format!("{B}.autoplay")), ACTIVE).unwrap();
    let candidate = f.0.join("Candidate");
    assert!(
        stage(
            &f.roots(),
            &f.0.join("Active"),
            false,
            plan,
            &candidate,
            &hash
        )
        .is_err()
    );
    assert!(!candidate.join("candidate.manifest").exists());
    assert!(!f.0.join("Active").exists());
}

#[test]
fn preservation_missing_file_and_budget_exhaustion_refuse_partial_archive() {
    let f = Fixture::new();
    let empty_plan = || Plan {
        lines: Vec::new(),
        blocked: false,
        payload: Some(Default::default()),
    };
    let mut plan = empty_plan();
    let mut active = disk::index(&index()).unwrap().tracks.remove(0).track;
    active.digest = sha256(ACTIVE);
    let manifest = Manifest {
        tracks: vec![active],
        groups: vec![],
    };
    prepare(
        &f.roots(),
        Some(&index()),
        Some(&workspace()),
        Some(&manifest),
        &mut plan,
        &mut Budget(REMOVED.len() as u64),
    );
    assert!(plan.blocked && plan.payload.unwrap().preservation.is_none());
    fs::remove_file(f.roots().playlist.join(format!("{B}.autoplay"))).unwrap();
    let mut plan = empty_plan();
    prepare(
        &f.roots(),
        Some(&index()),
        Some(&workspace()),
        Some(&manifest),
        &mut plan,
        &mut Budget(16 * 1024 * 1024),
    );
    assert!(plan.blocked && plan.payload.unwrap().preservation.is_none());
}

#[cfg(unix)]
#[test]
fn preservation_never_follows_trash_file_symlinks() {
    let f = Fixture::new();
    let roots = f.roots();
    let trash = roots.playlist.join(format!("{B}.autoplay"));
    fs::remove_file(&trash).unwrap();
    let outside = f.0.join("Outside.autoplay");
    fs::write(&outside, REMOVED).unwrap();
    std::os::unix::fs::symlink(&outside, &trash).unwrap();
    let plan = f.plan();
    assert!(plan.blocked && plan.payload.unwrap().preservation.is_none());
    assert_eq!(fs::read(outside).unwrap(), REMOVED);
}
