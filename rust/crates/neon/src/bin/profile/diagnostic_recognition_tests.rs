use super::*;
use std::{
    ffi::OsString,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

const ID: &str = "00000000000000000000000000000077";
struct Fixture {
    root: PathBuf,
    profile: PathBuf,
    queue: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "pn-diagnostic-recognition-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let profile = root.join("Selected-profile");
        let queue = root.join("Private-recognition");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&profile).unwrap();
        let command = vec![
            OsString::from("--recognition-init"),
            queue.clone().into_os_string(),
        ];
        recognition_queue::command(&command).unwrap().unwrap();
        let wav = root.join("PRIVATE_SOURCE.wav");
        let mut bytes = b"RIFF".to_vec();
        bytes.extend(40u32.to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(22050u32.to_le_bytes());
        bytes.extend(44100u32.to_le_bytes());
        bytes.extend(2u16.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(4u32.to_le_bytes());
        bytes.extend([0u8; 4]);
        fs::write(&wav, &bytes).unwrap();
        let command = vec![
            OsString::from("--recognition-add"),
            queue.clone().into_os_string(),
            ID.into(),
            wav.into_os_string(),
            hex(&sha256(&bytes)).into(),
        ];
        recognition_queue::command(&command).unwrap().unwrap();
        Self {
            root,
            profile,
            queue,
        }
    }
    fn plan(&self) -> Plan {
        Plan::build_selected(
            &self.profile,
            "system,queue,recognition",
            None,
            Some(&self.queue),
        )
        .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn recognition_is_opt_in_and_its_selected_root_is_mandatory() {
    let f = Fixture::new();
    assert!(Plan::build_selected(&f.profile, "recognition", None, None).is_err());
    assert!(Plan::build_selected(&f.profile, "queue", None, Some(&f.queue)).is_err());
    assert!(
        Plan::build_selected(&f.profile, "recognition,recognition", None, Some(&f.queue)).is_err()
    );
    assert!(Plan::build_selected(&f.profile, "recognition", None, Some(&f.profile)).is_err());
    let old = Plan::build(&f.profile, "queue", None).unwrap();
    assert_eq!(
        old.files.keys().map(String::as_str).collect::<Vec<_>>(),
        ["queue.txt", "report.txt"]
    );
    assert!(
        std::str::from_utf8(old.files.get("queue.txt").unwrap())
            .unwrap()
            .contains("recognition-queue-state=not-inspected")
    );
}

#[test]
fn common_archive_exports_bounded_states_without_private_paths_ids_or_payloads() {
    let f = Fixture::new();
    let plan = f.plan();
    assert_eq!(
        plan.files.keys().map(String::as_str).collect::<Vec<_>>(),
        ["queue.txt", "recognition.txt", "report.txt", "system.txt"]
    );
    let output = f.root.join("Report");
    export(
        &f.profile,
        "system,queue,recognition",
        None,
        Some(&f.queue),
        &hex(&plan.confirmation),
        &output,
    )
    .unwrap();
    let archive = read(&output.join(ARCHIVE), MAX_ARCHIVE).unwrap();
    assert_eq!(bundle::zip::read_diagnostics(&archive).unwrap(), plan.files);
    for bytes in plan.files.values() {
        let text = std::str::from_utf8(bytes).unwrap();
        for excluded in [
            f.root.to_str().unwrap(),
            ID,
            "PRIVATE_SOURCE",
            &hex(&plan.confirmation),
        ] {
            assert!(!text.contains(excluded));
        }
    }
    let marker = read(&output.join(MARKER), 4096).unwrap();
    let expected = hex(&sha256(&marker));
    check(&output, &expected).unwrap();
    fs::rename(&f.queue, f.root.join("Detached")).unwrap();
    check(&output, &expected).unwrap();
    assert!(bundle::zip::read(&archive).is_err());
    assert!(
        bundle::zip::write_diagnostics(&BTreeMap::from([(
            "recognition.txt".into(),
            vec![b'x'; 8193]
        )]))
        .is_err()
    );
}

#[test]
fn same_count_metadata_change_revokes_confirmation_before_output_creation() {
    let f = Fixture::new();
    let before = f.plan();
    let job = f.queue.join("jobs").join(ID);
    let path = job.join("job.manifest");
    let original = fs::read_to_string(&path).unwrap();
    let mut lines: Vec<String> = original.lines().map(str::to_owned).collect();
    let line = lines
        .iter_mut()
        .find(|line| line.starts_with("input.sha256="))
        .unwrap();
    *line = format!("input.sha256={}", "1".repeat(64));
    let changed = format!("{}\n", lines.join("\n"));
    fs::write(&path, &changed).unwrap();
    let queued = job.join("attempts/00000001/queued.manifest");
    let original_marker = fs::read_to_string(&queued).unwrap();
    fs::write(
        &queued,
        original_marker.replace(
            &hex(&sha256(original.as_bytes())),
            &hex(&sha256(changed.as_bytes())),
        ),
    )
    .unwrap();
    let after = f.plan();
    assert_eq!(before.archive, after.archive);
    assert_ne!(before.confirmation, after.confirmation);
    let output = f.root.join("Stale-report");
    assert!(
        export(
            &f.profile,
            "system,queue,recognition",
            None,
            Some(&f.queue),
            &hex(&before.confirmation),
            &output
        )
        .is_err()
    );
    assert!(!output.exists());
    assert!(
        export(
            &f.profile,
            "system,queue,recognition",
            None,
            Some(&f.queue),
            &hex(&after.confirmation),
            &f.queue.join("Nested")
        )
        .is_err()
    );
    assert!(!f.queue.join("Nested").exists());
}
