use super::*;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "pn-model-store-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn source(&self) -> (PathBuf, Plan) {
        let root = self.0.join("source");
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("dettato")).unwrap();
        let mut entries = Vec::new();
        for (name, bytes) in [
            ("dettato/config.json", b"{}".to_vec()),
            ("dettato/model.safetensors", vec![17; 131_073]),
            ("LICENSE.txt", b"fixture license".to_vec()),
            (
                "NOTICE.txt",
                b"synthetic storage control, not signed production weights".to_vec(),
            ),
        ] {
            fs::write(root.join(name), &bytes).unwrap();
            entries.push(Entry {
                name: name.into(),
                bytes: bytes.len() as u64,
                sha256: package::hex(&sha256(&bytes)),
            });
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        // This private disk plan exercises transaction semantics only; no
        // Package authentication or production graph acceptance is simulated.
        let plan = Plan {
            entries,
            metadata: vec![],
            ready: b"storage-test-ready\n".to_vec(),
        };
        (root, plan)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn new_generation_is_complete_verified_and_original_remains_byte_exact() {
    let f = Fixture::new();
    let (source, plan) = f.source();
    let target = f.0.join("generation-1");
    let mut observed = Vec::new();
    stage(&source, &target, &plan, &mut |phase, n, total| {
        assert!(n <= total);
        observed.push((phase.to_owned(), n));
        Ok(())
    })
    .unwrap();
    assert!(observed.iter().any(|(p, _)| p == "verify-source"));
    assert!(observed.iter().any(|(p, _)| p == "copy"));
    assert!(observed.iter().any(|(p, _)| p == "verify-installed"));
    inspect_payload(&target, &plan, true, &mut |_, _, _| Ok(())).unwrap();
    for entry in &plan.entries {
        assert_eq!(
            fs::read(source.join(&entry.name)).unwrap(),
            fs::read(target.join(&entry.name)).unwrap()
        );
    }
    assert_eq!(state(&source.join(package::READY_FILE)), State::Missing);
    assert!(stage(&source, &target, &plan, &mut |_, _, _| Ok(())).is_err());
    inspect_payload(&target, &plan, true, &mut |_, _, _| Ok(())).unwrap();
}

#[test]
fn each_cancellation_boundary_keeps_old_generation_and_no_partial_ready() {
    for cancel_phase in [
        "verify-source",
        "before-create",
        "copy",
        "verify-installed",
        "before-ready",
    ] {
        let f = Fixture::new();
        let (source, plan) = f.source();
        let old = f.0.join("old");
        stage(&source, &old, &plan, &mut |_, _, _| Ok(())).unwrap();
        let target = f.0.join("new");
        let mut hit = false;
        let result = stage(&source, &target, &plan, &mut |phase, n, _| {
            if phase == cancel_phase && (n > 0 || phase == "before-create") {
                hit = true;
                return Err(CANCELLED.into());
            }
            Ok(())
        });
        assert!(hit && result.is_err(), "{cancel_phase}");
        assert_eq!(state(&target.join(package::READY_FILE)), State::Missing);
        inspect_payload(&old, &plan, true, &mut |_, _, _| Ok(())).unwrap();
        let retry = f.0.join("retry");
        stage(&source, &retry, &plan, &mut |_, _, _| Ok(())).unwrap();
        inspect_payload(&retry, &plan, true, &mut |_, _, _| Ok(())).unwrap();
    }
}

#[test]
fn corruption_in_ready_generation_requires_new_verified_repair() {
    let f = Fixture::new();
    let (source, plan) = f.source();
    let old = f.0.join("old");
    stage(&source, &old, &plan, &mut |_, _, _| Ok(())).unwrap();
    fs::write(old.join("dettato/config.json"), b"[}").unwrap();
    assert!(inspect_payload(&old, &plan, true, &mut |_, _, _| Ok(())).is_err());
    let repair = f.0.join("repair");
    stage(&source, &repair, &plan, &mut |_, _, _| Ok(())).unwrap();
    inspect_payload(&repair, &plan, true, &mut |_, _, _| Ok(())).unwrap();
    assert_eq!(fs::read(old.join("dettato/config.json")).unwrap(), b"[}");
}

#[test]
fn stale_sources_extra_files_wrong_journal_and_nested_targets_are_refused() {
    for fault in ["hash", "size", "extra", "journal", "nested"] {
        let f = Fixture::new();
        let (source, plan) = f.source();
        let target = if fault == "nested" {
            source.join("target")
        } else {
            f.0.join("target")
        };
        match fault {
            "hash" => fs::write(source.join("dettato/config.json"), b"[}").unwrap(),
            "size" => fs::write(source.join("dettato/config.json"), b"{}").unwrap(),
            "extra" => fs::write(source.join("unknown.exe"), b"ignored?").unwrap(),
            "journal" => fs::write(source.join(INSTALLATION), b"wrong").unwrap(),
            _ => {}
        }
        if fault == "size" {
            fs::write(source.join("dettato/config.json"), b"{} ").unwrap();
        }
        assert!(
            stage(&source, &target, &plan, &mut |_, _, _| Ok(())).is_err(),
            "{fault}"
        );
        assert_eq!(state(&target), State::Missing);
    }
}

#[cfg(unix)]
#[test]
fn redirected_source_and_target_parent_cannot_be_used() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    let (source, plan) = f.source();
    let link = f.0.join("link");
    symlink(&source, &link).unwrap();
    assert!(stage(&link, &f.0.join("target"), &plan, &mut |_, _, _| Ok(())).is_err());
    let source_file = source.join("dettato/config.json");
    fs::remove_file(&source_file).unwrap();
    symlink(source.join("LICENSE.txt"), source_file).unwrap();
    assert!(stage(&source, &f.0.join("target"), &plan, &mut |_, _, _| Ok(())).is_err());
}

#[test]
fn cancellation_is_local_bounded_and_does_not_delete_other_files() {
    let f = Fixture::new();
    let path = f.0.join("cancel");
    assert!(cancelled(Some(&path)).is_ok());
    fs::write(&path, b"cancel").unwrap();
    assert!(cancelled(Some(&path)).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"cancel");
    fs::write(&path, vec![0; 129]).unwrap();
    assert!(cancelled(Some(&path)).is_err());
}

#[test]
fn archive_generation_uses_verified_owned_members_and_same_ready_contract() {
    let f = Fixture::new();
    let (source, plan) = f.source();
    let files: BTreeMap<_, _> = plan
        .entries
        .iter()
        .map(|entry| {
            (
                entry.name.clone(),
                fs::read(source.join(&entry.name)).unwrap(),
            )
        })
        .collect();
    // Synthetic storage fixture deliberately bypasses no production entry
    // point: only the private transaction is exercised here.
    let archive = f.0.join("source.zip");
    fs::write(&archive, b"storage-fixture").unwrap();
    let target = f.0.join("from-zip");
    stage_archive(&archive, &target, &plan, &files, &mut |_, _, _| Ok(())).unwrap();
    inspect_payload(&target, &plan, true, &mut |_, _, _| Ok(())).unwrap();
    for entry in &plan.entries {
        assert_eq!(
            fs::read(target.join(&entry.name)).unwrap(),
            files[&entry.name]
        );
    }
    assert!(stage_archive(&archive, &target, &plan, &files, &mut |_, _, _| Ok(())).is_err());
    assert_eq!(fs::read(&archive).unwrap(), b"storage-fixture");
    for fault in ["changed", "extra", "missing"] {
        let mut changed = files.clone();
        match fault {
            "changed" => changed.get_mut("LICENSE.txt").unwrap()[0] ^= 1,
            "extra" => {
                changed.insert("unexpected".into(), b"extra".to_vec());
            }
            _ => {
                changed.remove("LICENSE.txt");
            }
        }
        let target = f.0.join(fault);
        assert!(stage_archive(&archive, &target, &plan, &changed, &mut |_, _, _| Ok(())).is_err());
        assert_eq!(state(&target), State::Missing);
    }
}

#[test]
fn archive_cancellation_keeps_old_generation_and_never_publishes_partial_ready() {
    for boundary in [
        "verify-source",
        "before-create",
        "copy",
        "verify-installed",
        "before-ready",
    ] {
        let f = Fixture::new();
        let (source, plan) = f.source();
        let files: BTreeMap<_, _> = plan
            .entries
            .iter()
            .map(|entry| {
                (
                    entry.name.clone(),
                    fs::read(source.join(&entry.name)).unwrap(),
                )
            })
            .collect();
        let old = f.0.join("old");
        stage(&source, &old, &plan, &mut |_, _, _| Ok(())).unwrap();
        let target = f.0.join("new");
        let mut seen = false;
        assert!(
            stage_archive(
                &f.0.join("source.zip"),
                &target,
                &plan,
                &files,
                &mut |phase, n, _| {
                    if phase == boundary && (n > 0 || phase == "before-create") {
                        seen = true;
                        return Err(CANCELLED.into());
                    }
                    Ok(())
                }
            )
            .is_err()
        );
        assert!(seen, "{boundary}");
        assert_eq!(state(&target.join(package::READY_FILE)), State::Missing);
        inspect_payload(&old, &plan, true, &mut |_, _, _| Ok(())).unwrap();
        let retry = f.0.join("retry");
        stage_archive(
            &f.0.join("source.zip"),
            &retry,
            &plan,
            &files,
            &mut |_, _, _| Ok(()),
        )
        .unwrap();
        inspect_payload(&retry, &plan, true, &mut |_, _, _| Ok(())).unwrap();
    }
}
