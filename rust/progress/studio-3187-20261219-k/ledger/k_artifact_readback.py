"""Block-K native artifact readback. Read bytes; never execute artifact PEs.

--repo must contain the exact sources of --commit, including proof tools and
workflow files. --directory is a fresh destination for the native proof ZIP;
its root contains inputs.json and window/draft-transfer/check.json. A focused
run at another commit is separate evidence, not a substitute for this Portable.
"""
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

from k_stock_readback import verify as verify_stock


J_APPLICATION = "2e48f6d96146f41fd4c9d7435051c623a3ed5b9b"
HELPER_GIT = "rust/progress/studio-3187-20261219-i/ledger/i_artifact_readback.py"
BRIDGE_MARKER = "M1_DRAFT_BRIDGE_V2_CLI_PASS pinned v1 bytes, explicit legacy rules, independent primary/backup, detached readback"
DRAFT_MARKER = "PIANINO_DRAFT_TRANSFER_PASS "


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


def checked_sources(primitives, repo, commit, rows, expected_names, *, has_sizes):
    """Bind receipt-selected sources to Git, not just to the current checkout."""
    assert [row["file"] for row in rows] == list(expected_names), "receipt source inventory differs"
    checked = []
    for row in rows:
        raw = git_bytes(repo, commit, row["file"])
        descriptor = dict(file=row["file"], bytes=len(raw), sha256=digest(raw))
        assert row["sha256"] == descriptor["sha256"], "source differs from Git: " + row["file"]
        if has_sizes:
            assert type(row["bytes"]) is int and row["bytes"] == len(raw), "source size differs from Git: " + row["file"]
        assert primitives.checked_file(repo, descriptor) == raw, "local source differs from selected K commit"
        checked.append(descriptor)
    return checked


def marked_summary(text, marker, expected, *, timestamped=False):
    rows = [line.split(marker, 1)[1] for line in text.splitlines()
            if marker in line and (timestamped or line.startswith(marker))]
    assert len(rows) == 1 and json.loads(rows[0]) == expected, "draft-transfer pass marker/summary differs"


class MemoryReport:
    def __init__(self):
        self.value = None

    def write_text(self, value):
        assert self.value is None
        self.value = value
        return len(value)


def application(args):
    repo = args.repo.resolve(strict=True)
    commit = args.commit
    assert re.fullmatch("[0-9a-f]{40}", commit), "invalid K source commit"
    assert type(args.run_id) is int and args.run_id > 0, "invalid native workflow run id"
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
    inventory_path.write_text(json.dumps(inventory, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    # The unchanged I primitives compare all Python inputs with Git before
    # importing package_portable. K's packer also revalidates draft_transfer.
    temporary, mechanical_log = MemoryReport(), io.StringIO()
    with contextlib.redirect_stdout(mechanical_log):
        primitives.application(repo, args.directory, commit, temporary)
    base = json.loads(temporary.value)
    assert base["schema"] == "pianino.studio3187.block-i-application-readback.v1"
    assert base["source_commit"] == commit and base["passed"] is True
    assert base["portable"]["checked_internal_sha256"] == 7 and base["portable"]["rebuilt_identical_members"] == 8
    log_path = args.output.with_name(args.output.stem + "-mechanical.log")
    assert not log_path.exists(), "mechanical log already exists"
    log_path.write_text(mechanical_log.getvalue(), encoding="utf-8")
    unpack = args.directory.parent / (args.directory.name + "-portable-members")
    exe_path, worker_path = unpack / "Pianino_Studio.exe", unpack / "pianino-profile.exe"
    exe, worker = exe_path.read_bytes(), worker_path.read_bytes()
    assert base["build"]["exe_sha256"] == digest(exe)
    assert base["build"]["recognition_worker_sha256"] == digest(worker)

    # Keep the existing J CLI bridge proof and its exact Portable worker link.
    # Its own native_gui=False describes only this detached CLI subsection.
    bridge_module = importlib.import_module("draft_bridge_v2")
    bridge_root = args.directory / "draft-bridge-v2"
    bridge_path = bridge_root / "proof.json"
    bridge_proof = json.loads(bridge_path.read_bytes())
    bridge_sources = checked_sources(primitives, repo, commit, bridge_proof["source_files"],
                                     bridge_module.SOURCE_FILES, has_sizes=True)
    bridge = bridge_module.readback(bridge_root, expected_commit=commit)
    assert bridge["passed"] is True and bridge["calls"] == len(bridge_module.command_contract())
    assert bridge["retained_files"] == len(bridge_proof["retained_files"])
    assert len(worker) == bridge_proof["binary_bytes"] and digest(worker) == bridge_proof["binary_sha256"], "bridge executed a different profile worker"
    profile_path = args.directory / "profile-disk.json"
    profile = json.loads(profile_path.read_bytes())
    assert profile["schema"] == "pianino.profile-disk-proof.v1" and profile["commit"] == commit
    assert profile["passed"] is True
    linkage = profile["draft_bridge_v2"]
    assert linkage == dict(passed=True, proof="draft-bridge-v2/proof.json",
                           sha256=digest(bridge_path.read_bytes()), cli_readback=True,
                           synthetic_only=True, native_gui=False, calls=bridge["calls"],
                           retained_files=bridge["retained_files"]), "profile-disk bridge binding differs"

    # Read the real K route on the exact application and companion from the
    # Portable. No executable, UI automation client or fixture generator runs.
    draft_module = importlib.import_module("draft_transfer_receipt")
    draft_relative = "window/draft-transfer/check.json"
    draft_path = args.directory / draft_relative
    draft_proof = json.loads(draft_path.read_bytes())
    draft_sources = checked_sources(primitives, repo, commit, draft_proof["source_files"],
                                    draft_module.SOURCE_FILES, has_sizes=False)
    draft = draft_module.verify(draft_path, exe_path, worker_path, commit)
    assert draft["native_passed"] is True and base["build"]["draft_transfer"] == draft, "Portable draft-transfer summary differs"
    assert draft["clean_exits"] == len(draft_module.PROCESS_LABELS) == len(draft_proof["processes"])
    assert draft["observations"] == len(draft_module.STEPS) == len(draft_proof["observations"])
    assert draft["screenshots"] == len(draft_module.FRAMES) == len(draft_proof["captures"])
    assert draft["archives"] == len(draft_proof["archives"])
    assert draft["retained_files"] == len(draft_proof["files"])
    assert draft["commands"] == len(draft_proof["commands"])
    inputs_path = args.directory / "inputs.json"
    inputs = json.loads(inputs_path.read_bytes())
    assert inputs["commit"] == commit and digest(inputs_path.read_bytes()) == draft_proof["inputs_sha256"]
    for key, raw in (("exe_sha256", exe), ("worker_sha256", worker),
                     ("bank_sha256", (unpack / "bank.bin").read_bytes()),
                     ("loader_sha256", (unpack / "WebView2Loader.dll").read_bytes()),
                     ("midi_sha256", git_bytes(repo, commit, "rust/fixtures/neon-etude.mid"))):
        assert inputs[key] == digest(raw), "draft-transfer pinned input differs: " + key
    for key in ("full_corpus", "user_playlist", "physical_input", "physical_sound", "physical_game",
                "production_acceptance", "portable_built"):
        assert inputs[key] is False, "draft-transfer input preparation escalates its scope"
    retained_binaries = []
    for name, raw in (("pianino-neon.exe", exe), ("pianino-profile.exe", worker)):
        relative = "bin/" + name
        descriptor = dict(file=relative, bytes=len(raw), sha256=digest(raw))
        assert primitives.checked_file(args.directory, descriptor) == raw, "retained native binary differs from Portable"
        retained_binaries.append(descriptor)

    captures = []
    for row in draft_proof["captures"]:
        relative = "window/draft-transfer/" + row["file"]
        descriptor = primitives.record(args.directory / relative, relative)
        assert descriptor["sha256"] == row["sha256"], "K screenshot descriptor differs"
        primitives.checked_file(args.directory, descriptor)
        captures.append(dict(section="draft_transfer", **descriptor,
                             **{key: row[key] for key in ("step", "width", "height", "dpi", "capture")},
                             root_reviewed=False, independently_reviewed=False))
    assert len({row["file"] for row in captures}) == len(draft_module.FRAMES)

    proof_logs = []
    for stem in ("draft-transfer", "draft-transfer-readback"):
        exit_path = args.directory / "logs" / (stem + ".exit.txt")
        assert exit_path.read_text(encoding="utf-8-sig").strip() == "exit_code=0", "native draft-transfer command did not exit successfully"
        stdout_path = args.directory / "logs" / (stem + ".stdout.log")
        stdout = stdout_path.read_text(encoding="utf-8-sig")
        if stem == "draft-transfer":
            marked_summary(stdout, DRAFT_MARKER, draft)
        else:
            assert json.loads(stdout) == draft, "native independent readback stdout differs"
        for suffix in (".stdout.log", ".stderr.log", ".exit.txt"):
            relative = "logs/" + stem + suffix
            proof_logs.append(primitives.record(args.directory / relative, relative))
    job_log = None
    if args.job_log is not None:
        log = args.job_log.read_text(encoding="utf-8-sig")
        assert sum(line.endswith(BRIDGE_MARKER) for line in log.splitlines()) == 1, "exact bridge pass marker absent/duplicated in native job"
        marked_summary(log, DRAFT_MARKER, draft, timestamped=True)
        job_log = primitives.record(args.job_log)

    stock = verify_stock(repo, args.directory, commit, base["portable"], inventory)

    changed_paths = subprocess.check_output(["git", "diff", "--name-only", J_APPLICATION, commit,
                                            "--", "rust/crates/neon/src"], cwd=repo).decode().splitlines()
    production_ui_changes = [name for name in changed_paths if not name.startswith("rust/crates/neon/src/bin/")]
    sections = dict(base["sections"])
    sections["stock_transfer"] = stock
    sections["draft_transfer"] = dict(summary=draft,
        receipt=primitives.record(draft_path, draft_relative),
        inputs=primitives.record(inputs_path, "inputs.json"),
        source_files=len(draft_sources), selected_source_files_verified_against_git=draft_sources,
        process_labels=list(draft_module.PROCESS_LABELS), processes=len(draft_proof["processes"]),
        observation_steps=list(draft_module.STEPS), observations=len(draft_proof["observations"]),
        archive_labels=[row["label"] for row in draft_proof["archives"]], archives=len(draft_proof["archives"]),
        clean_exits=draft_proof["clean_exits"], commands=len(draft_proof["commands"]),
        screenshots=len(captures), retained_files=len(draft_proof["files"]),
        portable_application=primitives.record(exe_path), portable_worker=primitives.record(worker_path),
        retained_native_binaries=retained_binaries, proof_logs=proof_logs,
        application_and_worker_equal_tested_binaries=True, new_gui_path_exercised=True,
        scope="Synthetic native Windows UIA/keyboard route for current primary/backup drafts; no physical-input, sound, game or release acceptance.")
    report = {
        **base,
        "schema": "pianino.studio3187.block-k-application-readback.v1",
        "workflow": run,
        "artifact": artifact,
        "artifact_archive": primitives.record(args.archive),
        "artifact_inventory": primitives.record(inventory_path),
        "reused_readback_primitives": helper,
        "mechanical_log": primitives.record(log_path),
        "native_job_log": job_log,
        "sections": sections,
        "captures": [*base["captures"], *captures],
        "draft_bridge_v2": {
            "summary": bridge,
            "receipt": primitives.record(bridge_path, "draft-bridge-v2/proof.json"),
            "profile_disk_receipt": primitives.record(profile_path, "profile-disk.json"),
            "profile_disk_linkage": linkage,
            "selected_source_files_verified_against_git": bridge_sources,
            "portable_worker": dict(bytes=len(worker), sha256=digest(worker)),
            "worker_equals_executed_bridge_binary": True,
            "scope": "Existing synthetic detached CLI/readback, revalidated alongside the new K native GUI route.",
        },
        "visual_scope": {
            "comparison_base": J_APPLICATION,
            "changed_neon_source_paths": changed_paths,
            "production_ui_paths_changed": production_ui_changes,
            "existing_windows_receipts_revalidated": True,
            "new_gui_path_exercised": True,
            "new_gui_capture_files": [row["file"] for row in captures],
            "new_gui_capture_count": len(captures),
            "new_manual_screenshot_review": False,
            "note": "K adds the native current-draft transfer route. Mechanical PNG readback is complete; root and independent visual review remain separate.",
        },
        "artifact_programs_executed": False,
        "extra_local_inference": False,
        "full_corpus_replayed": False,
        "release_accepted": False,
        "visual_review_complete": False,
        "passed": True,
    }
    args.output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(dict(schema=report["schema"], source_commit=commit, run_id=run["run_id"],
                          portable=report["portable"], bridge=bridge, draft_transfer=draft,
                          stock_transfer=stock["summary"],
                          selected_draft_git_source_files=len(draft_sources),
                          artifact_programs_executed=False, new_gui_path_exercised=True,
                          visual_review_complete=False, passed=True), ensure_ascii=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--run-id", type=int, required=True)
    for flag in ("run", "jobs", "metadata", "archive", "directory", "output"):
        parser.add_argument("--" + flag, type=Path, required=True)
    parser.add_argument("--job-log", type=Path)
    application(parser.parse_args())
