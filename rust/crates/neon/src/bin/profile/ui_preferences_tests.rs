//! The optional UI document crosses only sealed, explicitly named copies.
use super::*;
use pianino_neon::notifications::{Preferences, Store};
use std::sync::atomic::{AtomicUsize, Ordering};

const SETTINGS: &[u8] = br#"{"Format":1,"Application":"Tower_Unite_Instrument_Autoplayer.Properties.Settings","Release":"3.18.7","Values":{}}"#;
const UI: &[u8] = b"\xef\xbb\xbf{\r\n  \"ReducedMotion\":true,\"Method\":2,\"Destination\":1,\r\n  \"NoticePopupMask3187\":264,\"NoticeHistoryMask3187\":135,\r\n  \"NoticeCorner3187\":2,\"NoticeSeconds3187\":11,\r\n  \"NoticeSound3187\":true,\"NoticeQuietDuringPlayback3187\":false,\r\n  \"Future\": { \"levels\": [1.2300e+02, null, \"\\u0410\"], \"enabled\": true }\r\n}\r\n";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "pn-ui-migration-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::create_dir_all(path.join("App/UserData/playlist")).unwrap();
        fs::create_dir(path.join("Local")).unwrap();
        fs::write(path.join("App/UserData/settings.json"), SETTINGS).unwrap();
        Self(path)
    }

    fn roots(&self) -> Roots {
        Roots::new(
            self.0.join("App"),
            self.0.join("Local"),
            crate::Overrides::default(),
        )
        .unwrap()
    }

    fn ui(&self) -> PathBuf {
        self.roots().settings.join(LEGACY_UI_FILE)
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

    fn stage(&self, plan: Plan, destination: &Path) -> Result<(), &'static str> {
        let hash = hex(&plan.fingerprint());
        stage(
            &self.roots(),
            &self.0.join("Active"),
            false,
            plan,
            destination,
            &hash,
        )
    }

    fn indexed_song(&self) {
        const ID: &str = "00000000000000000000000000000001";
        const SCORE: &[u8] = include_bytes!("../../../../../fixtures/t08-tail.autoplay");
        let roots = self.roots();
        fs::write(roots.playlist.join(format!("{ID}.autoplay")), SCORE).unwrap();
        fs::write(
            roots.playlist.join("library.json"),
            format!(
                r#"{{"Version":1,"Entries":[{{"Id":"{ID}","FileName":"{ID}.autoplay","Title":"Этюд","ContentHash":"{}"}}],"LegacyImported":true,"Repeat":"None","Shuffle":false}}"#,
                hex(&sha256(SCORE))
            ),
        )
        .unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn candidate_bytes(path: &Path) -> Vec<u8> {
    fs::read(path.join("candidate.manifest")).unwrap()
}

fn check_candidate(path: &Path) -> Result<(), &'static str> {
    revision_check::check(path, &hex(&sha256(&candidate_bytes(path))))
}

#[test]
fn missing_ui_keeps_exact_v3_and_old_v2_allowlist() {
    let fixture = Fixture::new();
    let plan = fixture.plan();
    assert!(!plan.blocked);
    let fingerprint = hex(&plan.fingerprint());
    assert!(plan.payload.as_ref().unwrap().ui_preferences.is_none());
    let staged = fixture.0.join("Candidate");
    fixture.stage(plan, &staged).unwrap();
    let shortcuts = fs::read(staged.join("shortcuts.v1")).unwrap();
    let review = fs::read(staged.join(settings_review::NAME)).unwrap();
    let mut files = destination::Files::default();
    files.record("shortcuts.v1", &shortcuts).unwrap();
    files.record(settings_review::NAME, &review).unwrap();
    let expected = format!(
        "PIANINO-INACTIVE-REVISION-3\nplan={fingerprint}\nshortcuts.sha256={}\nshortcuts.bytes={}\nsettings_review.sha256={}; bytes={}\nlibrary=deferred\nroot_files.sha256={}\nsong_files.sha256={}\n",
        hex(&sha256(&shortcuts)),
        shortcuts.len(),
        hex(&sha256(&review)),
        review.len(),
        files.fingerprint(),
        destination::Files::default().fingerprint()
    );
    assert_eq!(candidate_bytes(&staged), expected.as_bytes());
    assert!(!staged.join(LEGACY_UI_FILE).exists());
    check_candidate(&staged).unwrap();

    let mut old_files = destination::Files::default();
    old_files.record("shortcuts.v1", &shortcuts).unwrap();
    let old = format!(
        "PIANINO-INACTIVE-REVISION-2\nplan={fingerprint}\nshortcuts.sha256={}\nshortcuts.bytes={}\nlibrary=deferred\nroot_files.sha256={}\nsong_files.sha256={}\n",
        hex(&sha256(&shortcuts)),
        shortcuts.len(),
        old_files.fingerprint(),
        destination::Files::default().fingerprint()
    );
    fs::remove_file(staged.join(settings_review::NAME)).unwrap();
    fs::write(staged.join("candidate.manifest"), old).unwrap();
    check_candidate(&staged).unwrap();
    // An older receipt cannot silently acquire a new executable setting.
    fs::write(staged.join(LEGACY_UI_FILE), UI).unwrap();
    assert!(check_candidate(&staged).is_err());
    fs::remove_file(staged.join(LEGACY_UI_FILE)).unwrap();
    check_candidate(&staged).unwrap();
    assert!(!fixture.ui().exists());
    assert!(!fixture.0.join("Active").exists());
}

#[test]
fn ui_raw_bytes_survive_candidate_native_relocation_and_first_start() {
    let fixture = Fixture::new();
    fixture.indexed_song();
    fs::write(fixture.ui(), UI).unwrap();
    let active = fixture.0.join("Active");
    fs::create_dir(&active).unwrap();
    const ACTIVE: &[u8] = br#"{"NoticeSound3187":false,"ActiveOnly":true}"#;
    fs::write(active.join(LEGACY_UI_FILE), ACTIVE).unwrap();
    let staged = fixture.0.join("Candidate");
    let plan = fixture.plan();
    assert!(!plan.blocked);
    assert_eq!(
        plan.payload.as_ref().unwrap().ui_preferences.as_deref(),
        Some(UI)
    );
    let summary = plan.lines.join("\n");
    assert!(!summary.contains("NoticeSound3187") && !summary.contains("levels"));
    fixture.stage(plan, &staged).unwrap();
    let candidate = candidate_bytes(&staged);
    assert!(candidate.starts_with(b"PIANINO-INACTIVE-REVISION-4\n"));
    assert_eq!(fs::read(staged.join(LEGACY_UI_FILE)).unwrap(), UI);
    let moved_candidate = fixture.0.join("MovedCandidate");
    fs::rename(&staged, &moved_candidate).unwrap();
    check_candidate(&moved_candidate).unwrap();
    let native_path = fixture.0.join("Native");
    native::materialize(&moved_candidate, &hex(&sha256(&candidate)), &native_path).unwrap();
    let marker = fs::read(native_path.join("native.manifest")).unwrap();
    assert!(marker.starts_with(b"PIANINO-NATIVE-LIBRARY-4\n"));
    assert_eq!(fs::read(native_path.join(LEGACY_UI_FILE)).unwrap(), UI);
    let moved_native = fixture.0.join("MovedNative");
    fs::rename(native_path, &moved_native).unwrap();
    let native_hash = hex(&sha256(&marker));
    native::check(&moved_native, &native_hash).unwrap();

    // Only the one declared name is authorized, even for another valid UI JSON.
    let extra = moved_native.join("other-ui.json");
    fs::write(&extra, UI).unwrap();
    assert!(native::check(&moved_native, &native_hash).is_err());
    fs::remove_file(extra).unwrap();
    let renamed = moved_native.join("neon-ui3180.json.bak");
    fs::rename(moved_native.join(LEGACY_UI_FILE), &renamed).unwrap();
    assert!(native::check(&moved_native, &native_hash).is_err());
    fs::rename(renamed, moved_native.join(LEGACY_UI_FILE)).unwrap();
    native::check(&moved_native, &native_hash).unwrap();

    let first = fixture.0.join("FirstStart");
    first_start::prepare(&moved_native, &native_hash, &first, None).unwrap();
    let receipt = fs::read(first.join("first-start.manifest")).unwrap();
    let first_hash = hex(&sha256(&receipt));
    first_start::check(&first, &first_hash).unwrap();
    let working = first.join("PianinoStudio/NeonPreview").join(LEGACY_UI_FILE);
    assert_eq!(fs::read(&working).unwrap(), UI);
    let store = Store::new(working.clone());
    let snapshot = store.load().unwrap();
    assert_eq!(
        snapshot.preferences(),
        validate_legacy_preferences(UI).unwrap()
    );
    assert_eq!(snapshot.preferences().popup_mask, 8);
    assert_eq!(snapshot.preferences().seconds, 11);
    assert!(snapshot.preferences().sound);
    assert!(!snapshot.preferences().quiet_during_playback);
    store
        .save(
            Preferences {
                seconds: 12,
                ..snapshot.preferences()
            },
            &snapshot,
        )
        .unwrap();
    assert_ne!(fs::read(&working).unwrap(), UI);
    assert!(first_start::check(&first, &first_hash).is_err());
    // The working profile is a real copy, never an alias of either source.
    assert_eq!(fs::read(fixture.ui()).unwrap(), UI);
    assert_eq!(fs::read(moved_candidate.join(LEGACY_UI_FILE)).unwrap(), UI);
    assert_eq!(fs::read(moved_native.join(LEGACY_UI_FILE)).unwrap(), UI);
    assert_eq!(fs::read(active.join(LEGACY_UI_FILE)).unwrap(), ACTIVE);
    assert_eq!(candidate_bytes(&moved_candidate), candidate);
    assert_eq!(
        fs::read(moved_native.join("native.manifest")).unwrap(),
        marker
    );
    native::check(&moved_native, &native_hash).unwrap();
}

#[test]
fn corrupt_or_wrong_typed_ui_never_falls_back_or_creates_candidate() {
    let fixture = Fixture::new();
    let backup = fixture.roots().settings.join("neon-ui3180.json.bak");
    fs::write(&backup, UI).unwrap();
    // An unselected backup alone remains an inventoried source, not payload.
    let missing = fixture.plan();
    assert!(!missing.blocked);
    assert!(missing.payload.unwrap().ui_preferences.is_none());
    for bad in [
        b"{".to_vec(),
        b"[]".to_vec(),
        br#"{"NoticeSound3187":"true"}"#.to_vec(),
        br#"{"NoticeSeconds3187":2.5}"#.to_vec(),
        br#"{"NoticeSound3187":true,"NoticeSound3187":false}"#.to_vec(),
        br#"{"Future":{"x":1,"x":2}}"#.to_vec(),
        vec![b' '; LEGACY_UI_LIMIT + 1],
    ] {
        fs::write(fixture.ui(), &bad).unwrap();
        let plan = fixture.plan();
        assert!(plan.blocked);
        assert!(plan.payload.as_ref().unwrap().ui_preferences.is_none());
        let candidate = fixture.0.join("Candidate");
        assert!(fixture.stage(plan, &candidate).is_err());
        assert!(!candidate.exists());
        assert_eq!(fs::read(fixture.ui()).unwrap(), bad);
        assert_eq!(fs::read(&backup).unwrap(), UI);
        assert!(!fixture.0.join("Active").exists());
    }
}

#[test]
fn ui_change_or_appearance_after_capture_never_publishes_old_plan() {
    for originally_present in [false, true] {
        let fixture = Fixture::new();
        const OLD: &[u8] = br#"{"NoticeSeconds3187":5,"Future":1}"#;
        const NEW: &[u8] = br#"{"NoticeSeconds3187":6,"Future":1}"#;
        if originally_present {
            fs::write(fixture.ui(), OLD).unwrap();
        }
        let captured = fixture.plan();
        assert!(!captured.blocked);
        let fingerprint = hex(&captured.fingerprint());
        fs::write(fixture.ui(), NEW).unwrap();
        let fresh = fixture.plan();
        assert!(!fresh.blocked);
        assert_ne!(hex(&fresh.fingerprint()), fingerprint);
        let stale_preview = fixture.0.join("StalePreview");
        assert!(
            stage(
                &fixture.roots(),
                &fixture.0.join("Active"),
                false,
                fresh,
                &stale_preview,
                &fingerprint
            )
            .is_err()
        );
        assert!(!stale_preview.exists());

        // Even a previously captured plan must recheck the original before
        // the immutable ready marker, leaving an incomplete attempt visible.
        let staged = fixture.0.join("Interrupted");
        assert!(fixture.stage(captured, &staged).is_err());
        assert!(staged.is_dir());
        assert!(!staged.join("candidate.manifest").exists());
        assert!(!staged.join("candidate.manifest.pending").exists());
        if originally_present {
            assert_eq!(fs::read(staged.join(LEGACY_UI_FILE)).unwrap(), OLD);
        } else {
            assert!(!staged.join(LEGACY_UI_FILE).exists());
        }
        assert_eq!(fs::read(fixture.ui()).unwrap(), NEW);
        assert!(!fixture.0.join("Active").exists());
    }
}

#[test]
fn v4_requires_exact_ui_name_fields_and_valid_document_even_with_fresh_checksum() {
    let fixture = Fixture::new();
    fs::write(fixture.ui(), UI).unwrap();
    let staged = fixture.0.join("Candidate");
    fixture.stage(fixture.plan(), &staged).unwrap();
    let valid = candidate_bytes(&staged);
    let text = std::str::from_utf8(&valid).unwrap();
    let row = text
        .lines()
        .find(|row| row.starts_with("ui.sha256="))
        .unwrap();
    for bad in [
        text.replace("REVISION-4\n", "REVISION-3\n"),
        text.replace(&format!("{row}\n"), ""),
        text.replace(row, &format!("{row}\n{row}")),
        format!("{text}ui.path=../active/neon-ui3180.json\n"),
    ] {
        fs::write(staged.join("candidate.manifest"), bad).unwrap();
        assert!(check_candidate(&staged).is_err());
    }
    fs::write(staged.join("candidate.manifest"), &valid).unwrap();
    check_candidate(&staged).unwrap();
    let extra = staged.join("other-ui.json");
    fs::write(&extra, UI).unwrap();
    assert!(check_candidate(&staged).is_err());
    fs::remove_file(extra).unwrap();
    let renamed = staged.join("neon-ui3180.json.bak");
    fs::rename(staged.join(LEGACY_UI_FILE), &renamed).unwrap();
    assert!(check_candidate(&staged).is_err());
    fs::rename(renamed, staged.join(LEGACY_UI_FILE)).unwrap();

    const WRONG_TYPE: &[u8] = br#"{"NoticeSound3187":"true"}"#;
    fs::write(staged.join(LEGACY_UI_FILE), WRONG_TYPE).unwrap();
    let mut files = destination::Files::default();
    for name in ["shortcuts.v1", settings_review::NAME, LEGACY_UI_FILE] {
        files
            .record(name, &fs::read(staged.join(name)).unwrap())
            .unwrap();
    }
    let root_row = text
        .lines()
        .find(|row| row.starts_with("root_files.sha256="))
        .unwrap();
    let forged = text
        .replace(
            row,
            &format!(
                "ui.sha256={}; bytes={}",
                hex(&sha256(WRONG_TYPE)),
                WRONG_TYPE.len()
            ),
        )
        .replace(
            root_row,
            &format!("root_files.sha256={}", files.fingerprint()),
        );
    fs::write(staged.join("candidate.manifest"), forged).unwrap();
    assert!(check_candidate(&staged).is_err());
    fs::write(staged.join(LEGACY_UI_FILE), UI).unwrap();
    fs::write(staged.join("candidate.manifest"), &valid).unwrap();
    check_candidate(&staged).unwrap();
    assert_eq!(fs::read(fixture.ui()).unwrap(), UI);
}
