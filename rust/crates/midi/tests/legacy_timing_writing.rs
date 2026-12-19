use pianino_midi::{
    Project, legacy,
    project_file::{
        self, encode_layers, sha256,
        writing::{self, Dialect, Draft},
    },
};
use std::{fs, path::PathBuf};

const SOURCE: &str = "Version: 3.0\nDELAYS\n2\n;\n55\n:\n0\nCUSTOM NOTES\n1\nw\nq\nSPEEDS\n55\n15\nNOTES\n0\nq;{e}:r";
const NAME: &str = "Старая текстовая партия";

struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "pianino-legacy-timing-{}-{name}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> PathBuf {
        self.0.join("draft.pianino")
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn draft() -> Draft {
    let editable = legacy::editable_text(SOURCE.as_bytes()).unwrap().unwrap();
    Draft {
        text: editable.text,
        dialect: Dialect::LegacyTextV1(editable.rules),
        anchor: 0,
        caret: 0,
        top: 0,
        resume: false,
    }
}
fn source() -> Vec<u8> {
    encode_layers(
        &Project::open(SOURCE.as_bytes()).unwrap(),
        [None, None],
        0,
        NAME,
    )
    .unwrap()
}
fn active(draft: &Draft) -> Vec<u8> {
    encode_layers(&draft.compile().unwrap(), [None, None], 0, NAME).unwrap()
}
fn rehash(data: &mut [u8]) {
    let (payload, digest) = data.split_last_chunk_mut::<32>().unwrap();
    *digest = sha256(payload);
}

#[test]
fn source_and_last_good_remain_separate_from_incomplete_legacy_draft() {
    let source = source();
    let mut draft = draft();
    let active = active(&draft);
    draft.text = "q;[".into();
    draft.anchor = 3;
    draft.caret = 1;
    draft.resume = true;
    let bytes = writing::encode(&source, Some(&active), &draft).unwrap();
    assert!(bytes.starts_with(b"PNPROJ07LTXT"));
    let opened = writing::open(&bytes).unwrap().unwrap();
    assert_eq!(opened.source, source);
    assert_eq!(opened.active, Some(&active[..]));
    assert_eq!(opened.draft, draft);
    assert!(opened.draft.compile().is_err());
    assert!(writing::open_loose(&bytes).unwrap().is_none());
    assert!(project_file::decode(&bytes).is_err());
}

#[test]
fn metadata_only_manual_edit_changes_revision_and_recovery_keeps_rules() {
    let dir = Temp::new("manual");
    let path = dir.path();
    let source = source();
    let mut draft = draft();
    let first = writing::save(&path, &source, None, &draft, None).unwrap();
    let performance = draft.compile().unwrap();
    if let Dialect::LegacyTextV1(rules) = &mut draft.dialect {
        assert!(rules.set_pause(':', 0).unwrap());
    }
    let second = writing::save(&path, &source, None, &draft, Some(first)).unwrap();
    assert_ne!(first, second);
    assert_eq!(draft.compile().unwrap().bytes(), performance.bytes());
    let bytes = fs::read(&path).unwrap();
    let restored = dir.0.join("restored.pianino");
    writing::publish_recovery(&restored, &bytes).unwrap();
    assert_eq!(fs::read(restored).unwrap(), bytes);
    assert_eq!(writing::open(&bytes).unwrap().unwrap().draft, draft);
    assert!(writing::save(&path, &source, None, &draft, Some(first)).is_err());
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn loose_legacy_draft_can_bind_only_to_its_first_pntr_performance() {
    let dir = Temp::new("loose");
    let path = dir.path();
    let mut d = draft();
    let first = writing::save_loose(&path, &d, None).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"PNPROJ08LTXT"));
    assert_eq!(
        writing::open_loose(&bytes).unwrap(),
        Some((d.clone(), first))
    );
    assert!(writing::open(&bytes).unwrap().is_none());
    assert!(writing::save(&path, &source(), None, &d, Some(first)).is_err());
    let performance = active(&d);
    let second = writing::save(&path, &performance, None, &d, Some(first)).unwrap();
    assert!(writing::save_loose(&path, &d, Some(second)).is_err());
    d.text = "w".into();
    let other = active(&d);
    assert!(writing::save(&path, &other, None, &d, Some(second)).is_err());
    writing::save(&path, &performance, Some(&other), &d, Some(second)).unwrap();
}

#[test]
fn old_draft_schemas_always_stay_studio_and_new_schema_requires_explicit_kind() {
    let source = source();
    let mut d = draft();
    d.dialect = Dialect::StudioV1;
    for bytes in [
        writing::encode_loose(&d).unwrap(),
        writing::encode(&source, None, &d).unwrap(),
    ] {
        assert!(bytes.starts_with(b"PNPROJ05TEXT") || bytes.starts_with(b"PNPROJ06TEXT"));
        let restored = if bytes.starts_with(b"PNPROJ06") {
            writing::open_loose(&bytes).unwrap().unwrap().0
        } else {
            writing::open(&bytes).unwrap().unwrap().draft
        };
        assert_eq!(restored.dialect, Dialect::StudioV1);
        let mut bad = bytes;
        bad[7] += 2;
        rehash(&mut bad);
        assert!(if bad.starts_with(b"PNPROJ08") {
            writing::open_loose(&bad).is_err()
        } else {
            writing::open(&bad).is_err()
        });
    }
}

#[test]
fn legacy_envelope_checks_rule_version_limits_hash_flags_and_nested_source() {
    let source = source();
    let d = draft();
    let bytes = writing::encode(&source, None, &d).unwrap();
    let rule_start = 76 + source.len() + d.text.len();
    for (offset, value) in [
        (8, 0),
        (12, 2),
        (75, 255),
        (rule_start, 0),
        (rule_start + 7, 255),
        (rule_start + 19, 255),
        (rule_start + 30, 2),
    ] {
        let mut bad = bytes.clone();
        bad[offset] = value;
        rehash(&mut bad);
        assert!(writing::open(&bad).is_err(), "offset {offset}");
    }
    let mut bad = bytes.clone();
    bad[rule_start + 30] = 1;
    assert!(writing::open(&bad).is_err());
    for end in [0, 8, 76, bytes.len() - 1] {
        assert!(writing::open(&bytes[..end]).is_err() || end < 8);
    }
    assert!(writing::encode(&bytes, None, &d).is_err());
    assert!(writing::encode(&source, Some(&bytes), &d).is_err());
}
