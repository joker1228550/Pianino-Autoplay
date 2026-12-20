//! Reopening reads the sealed archive, never the original legacy root.
use super::*;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        for _ in 0..128 {
            let path = std::env::temp_dir().join(format!(
                "pianino-saved-archive-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("Cannot reserve saved-archive fixture: {error}"),
            }
        }
        panic!("No free saved-archive fixture");
    }

    fn store(&self, name: &str, archive: &Archive) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir(&path).unwrap();
        for (name, bytes) in &archive.files {
            fs::write(path.join(name), bytes).unwrap();
        }
        fs::write(path.join(MARKER), &archive.manifest).unwrap();
        path
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn quote(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\r' => out.push_str("\\r"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn envelope(raw: &str) -> Vec<u8> {
    let document = r#"{"Format":"3.2","Notes":"q w","NormalDelayMs":80,"FastDelayMs":40,"SingleKeyHoldMs":60,"ChordInternalDelayMs":0,"MaxNotesPerBurst":5,"BurstGapMs":15,"Delays":[],"Mappings":[],"TimedNotes":[],"MidiEvents":[],"DurationMs":0,"TimingReferenceNormalMs":80}"#;
    let snapshot = format!(
        "{{\"Document\":{document},\"RawNotation\":{},\"HasRawDraft\":true,\"Source\":\"Z:/PRIVATE-UNAVAILABLE/source.mid\"}}",
        quote(raw),
    );
    format!(
        "{{\"Version\":1,\"Snapshot\":{},\"Sha256\":\"{}\"}}",
        quote(&snapshot),
        hex(&sha256(snapshot.as_bytes())),
    )
    .into_bytes()
}

fn current(format: Format) -> Archive {
    Archive::build(
        format,
        &Origin::Previous,
        Some(envelope("q w\r\nЧерновик 🎹 [")),
        Some(envelope("q w")),
        None,
    )
    .unwrap()
}

fn snapshot(path: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(path)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().into_string().unwrap(),
                fs::read(entry.path()).unwrap(),
            )
        })
        .collect()
}

#[test]
fn saved_current_can_be_reopened_after_deleting_its_original_source() {
    let temp = Temp::new();
    let source = temp.0.join("Старый профиль 🎹");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("previous-studio.json"), envelope("q w\r\n[")).unwrap();
    fs::write(source.join("previous-studio.json.bak"), envelope("q w")).unwrap();
    let planned = Archive::source(&source, &Origin::Previous, Format::V2).unwrap();
    let output = temp.0.join("Сохранённый архив 🎹");
    stage_v2(&source, None, &hex(&sha256(&planned.manifest)), &output).unwrap();
    fs::remove_dir_all(&source).unwrap();
    let before = snapshot(&output);
    let report = saved_report(&output).unwrap();
    let reopened = pianino_neon::saved_draft::Archive::parse_report(&report).unwrap();
    assert_eq!(reopened.plan.manifest, planned.manifest);
    assert_eq!(reopened.origin, pianino_neon::saved_draft::Origin::Previous);
    assert_eq!(reopened.plan.projects.len(), 2);
    assert!(!report.contains("PRIVATE-UNAVAILABLE") && !report.contains("Черновик 🎹"));
    assert_eq!(before, snapshot(&output));
    assert!(!source.exists());
}

#[test]
fn saved_history_uses_only_its_embedded_index_for_explicit_primary_and_backup_origins() {
    for backup in [false, true] {
        let temp = Temp::new();
        let id = "a".repeat(32);
        let primary = envelope("q w\r\n[");
        let index = format!(
            "\u{feff}[\r\n{{\"Id\":\"{id}\",\"DocumentKey\":\"{}\",\"Signature\":\"{}\",\"Bytes\":{}}}\r\n]\r\n",
            "d".repeat(64), hex(&sha256(&primary)), primary.len(),
        ).into_bytes();
        let origin = Origin::History {
            id: id.clone(),
            backup,
        };
        let archive = Archive::build(
            Format::V2,
            &origin,
            Some(primary),
            None,
            Some(index.clone()),
        )
        .unwrap();
        let output = temp.store("history", &archive);
        let before = snapshot(&output);
        let report = saved_report(&output).unwrap();
        let reopened = pianino_neon::saved_draft::Archive::parse_report(&report).unwrap();
        let pianino_neon::saved_draft::Origin::History(selection) = reopened.origin else {
            panic!("saved history lost its origin");
        };
        assert_eq!(selection.entry.id, id);
        assert_eq!(
            selection.kind,
            if backup {
                IndexKind::Backup
            } else {
                IndexKind::Primary
            }
        );
        assert_eq!(selection.index_digest, sha256(&index));
        assert_eq!(before, snapshot(&output));
        fs::remove_file(output.join("history-index.json")).unwrap();
        assert!(saved_report(&output).is_err());
        fs::write(output.join("history-index.json"), b"[]").unwrap();
        assert!(saved_report(&output).is_err());
    }
}

#[test]
fn saved_archive_refuses_changed_missing_unselected_extra_and_pending_members() {
    let archive = current(Format::V2);
    for (name, operation) in [
        ("primary.json", "remove"),
        ("primary.pianino", "remove"),
        ("backup.pianino", "modify"),
        ("unexpected.txt", "add"),
        ("draft.manifest.pending", "add"),
        ("draft.manifest", "oversize"),
    ] {
        let temp = Temp::new();
        let output = temp.store("saved", &archive);
        let target = output.join(name);
        match operation {
            "remove" => fs::remove_file(&target).unwrap(),
            "modify" => {
                let mut bytes = fs::read(&target).unwrap();
                bytes[0] ^= 1;
                fs::write(&target, bytes).unwrap();
            }
            "oversize" => fs::write(&target, vec![b'x'; MANIFEST_LIMIT as usize + 1]).unwrap(),
            _ => fs::write(&target, b"unrequested").unwrap(),
        }
        let before = snapshot(&output);
        assert!(
            saved_report(&output).is_err(),
            "accepted {operation} {name}"
        );
        assert_eq!(before, snapshot(&output));
    }
}

#[test]
fn saved_reader_never_uses_backup_for_a_missing_marked_primary_or_changes_v1_support() {
    let temp = Temp::new();
    let archive = current(Format::V2);
    let output = temp.store("v2", &archive);
    fs::remove_file(output.join("primary.json")).unwrap();
    assert!(output.join("backup.pianino").is_file());
    assert!(saved_report(&output).is_err());
    let old = current(Format::V1);
    let v1 = temp.store("v1", &old);
    let before = snapshot(&v1);
    assert_eq!(
        saved_report(&v1).unwrap_err(),
        pianino_neon::saved_draft::V1_UNSUPPORTED
    );
    assert!(load_checked(&v1, &hex(&sha256(&old.manifest))).is_ok());
    assert_eq!(before, snapshot(&v1));
}

#[cfg(unix)]
#[test]
fn saved_archive_refuses_linked_members_without_touching_the_external_target() {
    use std::os::unix::fs::symlink;
    let temp = Temp::new();
    let archive = current(Format::V2);
    let output = temp.store("saved", &archive);
    let outside = temp.0.join("outside.pianino");
    fs::write(&outside, &archive.files["backup.pianino"]).unwrap();
    fs::remove_file(output.join("backup.pianino")).unwrap();
    symlink(&outside, output.join("backup.pianino")).unwrap();
    assert!(saved_report(&output).is_err());
    assert_eq!(fs::read(outside).unwrap(), archive.files["backup.pianino"]);
}
