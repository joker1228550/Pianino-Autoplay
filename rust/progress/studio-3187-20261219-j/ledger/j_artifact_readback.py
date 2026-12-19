"""Block-J native artifact readback. Read bytes; never execute artifact PEs."""
import argparse
import ast
import contextlib
import hashlib
import importlib
import importlib.util
import io
import json
from pathlib import Path
import re
import subprocess
import sys

COMMIT = "2e48f6d96146f41fd4c9d7435051c623a3ed5b9b"
RUN_ID = 50532793264
I_APPLICATION = "9a5e6316158607cd95200c7d0a14501c996e3bf2"
HELPER_GIT = "rust/progress/studio-3187-20261219-i/ledger/i_artifact_readback.py"


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def git_bytes(repo, commit, name):
    return subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=repo)


def trusted_primitives(repo, commit):
    expected = git_bytes(repo, commit, HELPER_GIT)
    helper = repo / HELPER_GIT
    assert helper.is_file() and not helper.is_symlink() and helper.read_bytes() == expected, "old readback primitives differ from the published ledger"
    ast.parse(expected, HELPER_GIT)
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location("pianino_i_artifact_primitives", helper)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module, dict(file=HELPER_GIT, bytes=len(expected), sha256=digest(expected))


class MemoryReport:
    def __init__(self):
        self.value = None

    def write_text(self, value):
        assert self.value is None
        self.value = value
        return len(value)


def application(args):
    repo = args.repo.resolve()
    commit = args.commit
    assert re.fullmatch("[0-9a-f]{40}", commit), "invalid J source commit"
    assert not args.output.exists(), "readback output already exists"
    primitives, helper = trusted_primitives(repo, commit)
    run_raw = json.loads(args.run.read_bytes())
    jobs_raw = json.loads(args.jobs.read_bytes())
    assert run_raw["id"] == args.run_id, "different native workflow run"
    run = primitives.completed_workflow(run_raw, jobs_raw, commit, "native")
    metadata = json.loads(args.metadata.read_bytes())
    artifact = primitives.artifact_binding(metadata, run, "native")
    inventory = primitives.extract(args.archive, args.directory, metadata)
    inventory_path = args.output.with_name(args.output.stem + "-inventory.json")
    assert not inventory_path.exists(), "artifact inventory already exists"
    inventory_path.write_text(json.dumps(inventory, ensure_ascii=False, indent=2) + "\n")

    # Reuse the proven Portable/receipt validator. Its old schema is captured
    # in memory; only the explicitly labelled J report is saved.
    temporary, mechanical_log = MemoryReport(), io.StringIO()
    with contextlib.redirect_stdout(mechanical_log):
        primitives.application(repo, args.directory, commit, temporary)
    base = json.loads(temporary.value)
    assert base["schema"] == "pianino.studio3187.block-i-application-readback.v1"
    assert base["source_commit"] == commit and base["passed"] is True
    log_path = args.output.with_name(args.output.stem + "-mechanical.log")
    assert not log_path.exists(), "mechanical log already exists"
    log_path.write_text(mechanical_log.getvalue(), encoding="utf-8")

    # All Python inputs were compared with Git before package_portable ran.
    bridge_module = importlib.import_module("draft_bridge_v2")
    bridge_root = args.directory / "draft-bridge-v2"
    bridge_proof_path = bridge_root / "proof.json"
    bridge_proof = json.loads(bridge_proof_path.read_bytes())
    source_rows = bridge_proof["source_files"]
    assert [row["file"] for row in source_rows] == list(bridge_module.SOURCE_FILES)
    checked_sources = []
    for row in source_rows:
        raw = git_bytes(repo, commit, row["file"])
        assert len(raw) == row["bytes"] and digest(raw) == row["sha256"], "bridge source differs from Git: " + row["file"]
        assert (repo / row["file"]).read_bytes() == raw, "local source differs from J"
        checked_sources.append(row)
    bridge = bridge_module.readback(bridge_root, expected_commit=commit)
    assert bridge["passed"] is True and bridge["calls"] == 47 and bridge["retained_files"] == 130
    profile_path = args.directory / "profile-disk.json"
    profile = json.loads(profile_path.read_bytes())
    assert profile["schema"] == "pianino.profile-disk-proof.v1" and profile["commit"] == commit
    assert profile["passed"] is True
    linkage = profile["draft_bridge_v2"]
    assert linkage == dict(passed=True, proof="draft-bridge-v2/proof.json",
                           sha256=digest(bridge_proof_path.read_bytes()), cli_readback=True,
                           synthetic_only=True, native_gui=False, calls=bridge["calls"],
                           retained_files=bridge["retained_files"]), "profile-disk bridge binding differs"
    unpack = args.directory.parent / (args.directory.name + "-portable-members")
    worker = (unpack / "pianino-profile.exe").read_bytes()
    assert len(worker) == bridge_proof["binary_bytes"] and digest(worker) == bridge_proof["binary_sha256"], "bridge executed a different profile worker"
    assert base["build"]["recognition_worker_sha256"] == digest(worker), "Portable recognition worker identity differs"
    assert base["portable"]["checked_internal_sha256"] == 7 and base["portable"]["rebuilt_identical_members"] == 8

    changed_paths = subprocess.check_output(["git", "diff", "--name-only", I_APPLICATION, commit,
                                            "--", "rust/crates/neon/src"], cwd=repo).decode().splitlines()
    production_ui_changes = [name for name in changed_paths if not name.startswith("rust/crates/neon/src/bin/")]
    assert not production_ui_changes, "J includes production UI changes requiring a separate visual scope"
    job_log = None
    if args.job_log is not None:
        log = args.job_log.read_text(encoding="utf-8")
        marker = "M1_DRAFT_BRIDGE_V2_CLI_PASS pinned v1 bytes, explicit legacy rules, independent primary/backup, detached readback"
        assert sum(line.endswith(marker) for line in log.splitlines()) == 1, "exact bridge pass marker absent/duplicated in native job"
        job_log = primitives.record(args.job_log)

    report = {
        **base,
        "schema": "pianino.studio3187.block-j-application-readback.v1",
        "workflow": run,
        "artifact": artifact,
        "artifact_archive": primitives.record(args.archive),
        "artifact_inventory": primitives.record(inventory_path),
        "reused_readback_primitives": helper,
        "mechanical_log": primitives.record(log_path),
        "native_job_log": job_log,
        "draft_bridge_v2": {
            "summary": bridge,
            "receipt": primitives.record(bridge_proof_path, "draft-bridge-v2/proof.json"),
            "profile_disk_receipt": primitives.record(profile_path, "profile-disk.json"),
            "profile_disk_linkage": linkage,
            "selected_source_files_verified_against_git": checked_sources,
            "portable_worker": dict(bytes=len(worker), sha256=digest(worker)),
            "worker_equals_executed_bridge_binary": True,
            "scope": "Synthetic detached CLI/readback; no newly exercised J native GUI path.",
        },
        "visual_scope": {
            "comparison_base": I_APPLICATION,
            "changed_neon_source_paths": changed_paths,
            "production_ui_paths_changed": production_ui_changes,
            "existing_windows_receipts_revalidated": True,
            "new_gui_path_exercised": False,
            "new_manual_screenshot_review": False,
            "note": "Existing native Windows gates repeated at J; J changes the offline profile draft bridge and adds no production UI.",
        },
        "artifact_programs_executed": False,
        "extra_local_inference": False,
        "full_corpus_replayed": False,
        "release_accepted": False,
        "passed": True,
    }
    report.pop("visual_review_complete")
    args.output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps(dict(schema=report["schema"], source_commit=commit, run_id=run["run_id"],
                          portable=report["portable"], bridge=bridge,
                          selected_git_source_files=len(checked_sources), artifact_programs_executed=False,
                          new_gui_path_exercised=False, passed=True), ensure_ascii=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--commit", default=COMMIT)
    parser.add_argument("--run-id", type=int, default=RUN_ID)
    for flag in ("run", "jobs", "metadata", "archive", "directory", "output"):
        parser.add_argument("--" + flag, type=Path, required=True)
    parser.add_argument("--job-log", type=Path)
    application(parser.parse_args())
