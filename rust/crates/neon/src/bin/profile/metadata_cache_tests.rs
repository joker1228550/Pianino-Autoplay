use super::*;
use crate::{Inventory, Overrides};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

const ID: &str = "00000000000000000000000000000001";
const SONG: &[u8] = include_bytes!("../../../../../fixtures/t08-tail.autoplay");
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0,
    0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 152, 107, 240, 12, 0, 3,
    33, 1, 180, 144, 122, 174, 97, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "pn-optional-cover-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("App/UserData/playlist")).unwrap();
        fs::create_dir_all(root.join("App/UserData/workspace/metadata/covers")).unwrap();
        fs::create_dir(root.join("Local")).unwrap();
        let fixture = Self(root);
        let roots = fixture.roots();
        fs::write(roots.playlist.join(format!("{ID}.autoplay")), SONG).unwrap();
        fs::write(roots.playlist.join("library.json"), fixture.index()).unwrap();
        fixture
    }
    fn roots(&self) -> Roots {
        Roots::new(
            self.0.join("App"),
            self.0.join("Local"),
            Overrides::default(),
        )
        .unwrap()
    }
    fn key(&self) -> String {
        hex(&sha256(format!("entry:{ID}").as_bytes()))
    }
    fn index(&self) -> Vec<u8> {
        format!(
            r#"{{"Version":1,"LegacyImported":true,"Repeat":"None","Shuffle":false,"Entries":[{{"Id":"{ID}","FileName":"{ID}.autoplay","Title":"Сохранённая музыка","ContentHash":"{}","HasCover":true}}],"Trash":[]}}"#,
            hex(&sha256(SONG))
        ).into_bytes()
    }
    fn name(&self, user: bool) -> String {
        format!(
            "{}-{}-{}.image",
            if user { "user" } else { "auto" },
            self.key(),
            &hex(&sha256(PNG))[..16]
        )
    }
    fn metadata(&self, user: bool, hidden: bool, name: &str) -> Vec<u8> {
        let bytes = format!(
            r#"{{"Version":1,"Identity":"entry:{ID}","Revision":7,"KnownTitle":"Сохранённое название","Artist":"Автор","Album":"Сборник","Year":"2020","{}":"{name}","CoverHidden":{hidden},"AutoCoverOrigin":"https://example.invalid/page-preview"}} "#,
            if user { "UserCoverFile" } else { "AutoCoverFile" }
        ).into_bytes();
        fs::write(
            self.roots()
                .settings
                .join("workspace/metadata")
                .join(format!("{}.json", self.key())),
            &bytes,
        )
        .unwrap();
        bytes
    }
    fn cover(&self, user: bool, name: &str) -> PathBuf {
        let roots = self.roots();
        let folder = if user {
            roots.settings.join("workspace/metadata/covers")
        } else {
            roots
                .app
                .join("Cache/profiles")
                .join(cache_scope(&roots).unwrap())
                .join("covers")
        };
        fs::create_dir_all(&folder).unwrap();
        folder.join(name)
    }
    fn archive(&self) -> Read<super::super::Archive> {
        super::super::archive(&self.roots(), &self.index(), None, &mut Budget(128 << 20))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn missing_auto_cache_preserves_music_metadata_and_explicit_absence_evidence() {
    let fixture = Fixture::new();
    let name = fixture.name(false);
    let metadata = fixture.metadata(false, false, &name);
    let archive = fixture.archive().unwrap();
    assert_eq!((archive.tracks, archive.covers), (1, 0));
    assert_eq!(archive.evidence.missing_automatic, [(ID.into(), name)]);
    assert_eq!(
        archive.evidence.snapshots[&format!("{}.json", fixture.key())],
        metadata
    );
    let files = crate::profile_zip::read(&archive.bytes).unwrap();
    assert_eq!(files[&format!("songs/{ID}.autoplay")], SONG);
    assert_eq!(files.len(), 2);
    let manifest = crate::profile_manifest::parse(&files["library.json"]).unwrap();
    assert_eq!(manifest.tracks[0].cover, None);
    let encoded = std::str::from_utf8(&files["library.json"]).unwrap();
    for expected in ["Сохранённое название", "Автор", "Сборник", "2020"]
    {
        assert!(encoded.contains(expected));
    }
    let mut plan = super::super::super::Plan {
        lines: Vec::new(),
        blocked: false,
        payload: Some(Default::default()),
    };
    assert!(
        super::super::prepare(
            &fixture.roots(),
            Some(&fixture.index()),
            None,
            &mut plan,
            &mut Budget(128 << 20)
        )
        .is_some()
    );
    assert!(!plan.blocked);
    assert!(
        plan.lines
            .iter()
            .any(|line| line.starts_with("OPTIONAL-AUTO-CACHE-1 "))
    );
    assert!(plan.payload.unwrap().library.is_some());
    assert!(!fixture.0.join("Active").exists());
}

#[test]
fn missing_manual_cover_is_required_even_when_hidden() {
    for hidden in [false, true] {
        let fixture = Fixture::new();
        let metadata = fixture.metadata(true, hidden, &fixture.name(true));
        assert!(fixture.archive().is_err());
        let path = fixture
            .roots()
            .settings
            .join("workspace/metadata")
            .join(format!("{}.json", fixture.key()));
        assert_eq!(fs::read(path).unwrap(), metadata);
    }
}

#[test]
fn hidden_manual_cover_keeps_exact_attachment_and_hidden_state() {
    let fixture = Fixture::new();
    let name = fixture.name(true);
    fixture.metadata(true, true, &name);
    fs::write(fixture.cover(true, &name), PNG).unwrap();
    let archive = fixture.archive().unwrap();
    assert_eq!(archive.covers, 1);
    assert!(archive.evidence.missing_automatic.is_empty());
    let files = crate::profile_zip::read(&archive.bytes).unwrap();
    assert_eq!(files[&format!("covers/{ID}.image")], PNG);
    let manifest = crate::profile_manifest::parse(&files["library.json"]).unwrap();
    assert_eq!(manifest.tracks[0].cover, Some(sha256(PNG)));
    let text = std::str::from_utf8(&files["library.json"]).unwrap();
    assert!(text.contains(r#""CoverHidden":true"#));
    assert!(text.contains(r#""UserCover":true"#));
}

#[test]
fn missing_auto_does_not_hide_malformed_names_wrong_bindings_or_corrupt_assets() {
    for name in [
        "../outside.image".to_owned(),
        format!("auto-{}-{}.image", "f".repeat(64), "0".repeat(16)),
    ] {
        let fixture = Fixture::new();
        fixture.metadata(false, false, &name);
        assert!(fixture.archive().is_err());
    }
    for user in [false, true] {
        let fixture = Fixture::new();
        let name = fixture.name(user);
        fixture.metadata(user, false, &name);
        fs::write(fixture.cover(user, &name), b"bad image").unwrap();
        assert!(fixture.archive().is_err());
        let mismatched = format!(
            "{}-{}-{}.image",
            if user { "user" } else { "auto" },
            fixture.key(),
            "0".repeat(16)
        );
        fixture.metadata(user, false, &mismatched);
        fs::write(fixture.cover(user, &mismatched), PNG).unwrap();
        assert!(fixture.archive().is_err());
    }
}

#[test]
fn appearing_auto_cache_changes_the_bound_proposal_and_is_preserved_exactly() {
    let fixture = Fixture::new();
    let name = fixture.name(false);
    let metadata = fixture.metadata(false, false, &name);
    let missing = fixture.archive().unwrap();
    let cover = fixture.cover(false, &name);
    fs::write(&cover, PNG).unwrap();
    let present = fixture.archive().unwrap();
    assert_ne!(present.evidence.digest(), missing.evidence.digest());
    assert_ne!(present.bytes, missing.bytes);
    assert_eq!((present.covers, present.evidence.automatic), (1, 1));
    assert!(present.evidence.missing_automatic.is_empty());
    assert_eq!(
        present.evidence.snapshots[&format!("{}.json", fixture.key())],
        metadata
    );
    assert_eq!(fs::read(cover).unwrap(), PNG);
}

#[cfg(unix)]
#[test]
fn redirected_auto_cache_is_not_mistaken_for_absence() {
    let fixture = Fixture::new();
    let name = fixture.name(false);
    fixture.metadata(false, false, &name);
    let path = fixture.cover(false, &name);
    std::os::unix::fs::symlink(fixture.0.join("missing-image"), path).unwrap();
    assert!(fixture.archive().is_err());
}

#[test]
fn appearance_after_capture_cannot_publish_the_old_stage_as_complete() {
    let fixture = Fixture::new();
    let roots = fixture.roots();
    fs::write(roots.settings.join("settings.json"), br#"{"Format":1,"Application":"Tower_Unite_Instrument_Autoplayer.Properties.Settings","Release":"3.18.7","Values":{}}"#).unwrap();
    let name = fixture.name(false);
    fixture.metadata(false, false, &name);
    let target = fixture.0.join("Active");
    let plan =
        super::super::super::build_candidate(&roots, &Inventory::discover(&roots), &target, false)
            .unwrap();
    assert!(!plan.blocked, "{:?}", plan.lines);
    let expected = hex(&plan.fingerprint());
    fs::write(fixture.cover(false, &name), PNG).unwrap();
    let output = fixture.0.join("Stale");
    assert!(super::super::super::stage(&roots, &target, false, plan, &output, &expected).is_err());
    assert!(!output.join("candidate.manifest").exists());
    assert!(!target.exists());
    assert_eq!(fs::read(fixture.cover(false, &name)).unwrap(), PNG);
}
