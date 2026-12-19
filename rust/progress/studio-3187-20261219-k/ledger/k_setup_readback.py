"""Block-K setup byte readback using the committed receipt reader; never run PEs."""
import argparse
import ast
import importlib
import json
from pathlib import Path
import re
import subprocess
import sys

from k_artifact_readback import trusted_primitives


VERIFIED_J_PIN = dict(
    commit="2e48f6d96146f41fd4c9d7435051c623a3ed5b9b",
    portable_sha256="622cd9228d04cc6e21125c185e620a0ad05daba62297c3be8e87106785d96198",
    run_id=50532793264, run_attempt=1, sequence=12,
)
PORTABLE_FILES = [
    "Pianino_Studio.exe", "bank.bin", "WebView2Loader.dll", "README_RU.txt",
    "build.json", "pianino-profile.exe", "THIRD_PARTY_NOTICES.txt", "SHA256SUMS.txt",
]
KIT_FILES = {"Pianino_Studio_Setup.exe", "README_RU.md", "build.json", "SHA256SUMS.txt"}


def json_file(path):
    return json.loads(path.read_bytes())


def verified_source_manifest(primitives, repo, folder, commit, manifest, expected_paths):
    """Preserve the J reader's retained/current/Git source binding."""
    assert isinstance(manifest, list), "setup source manifest must be a list"
    assert [row["path"] for row in manifest] == list(expected_paths), "setup source coverage differs"
    assert len({row["path"] for row in manifest}) == len(manifest), "duplicate setup source"
    verified = []
    for row in manifest:
        name = row["path"]
        assert row["file"] == "source/" + name, "setup source path rebound"
        raw = primitives.checked_file(folder, row)
        current = primitives.checked_file(repo, dict(row, file=name))
        exact = subprocess.check_output(["git", "show", commit + ":" + name], cwd=repo)
        assert raw == current == exact, "retained/current/Git setup source differs: " + name
        verified.append(dict(path=name, bytes=len(exact), sha256=primitives.sha(exact)))
    return verified


def checked_application(primitives, args):
    app = json_file(args.application_report)
    assert app.get("schema") == "pianino.studio3187.block-k-application-readback.v1", "K application readback required"
    assert app.get("passed") is True, "K application readback did not pass"
    commit = app.get("source_commit")
    assert isinstance(commit, str) and re.fullmatch("[0-9a-f]{40}", commit), "invalid K application source"
    native = primitives.completed_workflow(json_file(args.application_run),
        json_file(args.application_jobs), commit, "native")
    assert app["workflow"] == native, "application readback run differs from native API evidence"
    artifact = primitives.artifact_binding(json_file(args.application_metadata), native, "native")
    assert app["artifact"] == artifact, "application artifact differs from native API evidence"
    assert app["artifact_archive"]["bytes"] == artifact["size_in_bytes"]
    assert "sha256:" + app["artifact_archive"]["sha256"] == artifact["digest"]
    portable = app["portable"]
    assert [row["file"] for row in portable["files"]] == PORTABLE_FILES, "exact eight-file Portable readback required"
    assert portable["rebuilt_identical_members"] == 8 and portable["checked_internal_sha256"] == 7
    assert type(portable["bytes"]) is int and portable["bytes"] > 0, "invalid K Portable size"
    assert re.fullmatch("[0-9a-f]{64}", portable["sha256"]), "invalid K Portable digest"
    assert app["build"]["commit"] == commit and app["build"]["release_accepted"] is False
    bridge = app["draft_bridge_v2"]
    assert bridge["summary"]["passed"] is True and bridge["worker_equals_executed_bridge_binary"] is True
    transfer = app["sections"]["draft_transfer"]
    assert transfer["summary"]["native_passed"] is True, "K native draft transfer readback required"
    assert transfer["summary"]["commit"] == commit, "K native transfer source differs"
    assert transfer["application_and_worker_equal_tested_binaries"] is True, "K transfer must bind the actual Portable binaries"
    assert transfer["summary"]["exe_sha256"] == app["build"]["exe_sha256"], "K transfer application differs from Portable"
    assert transfer["summary"]["worker_sha256"] == app["build"]["recognition_worker_sha256"], "K transfer companion differs from Portable"
    assert transfer["summary"]["bank_sha256"] == app["build"]["bank_sha256"], "K transfer piano bank differs from Portable"
    assert app["artifact_programs_executed"] is False and app["release_accepted"] is False
    return app, native


def checked_setup_pins(slots, app, native):
    expected_k = dict(commit=app["source_commit"], portable_sha256=app["portable"]["sha256"],
        run_id=native["run_id"], run_attempt=native["attempt"], sequence=13)
    assert slots == {"A": VERIFIED_J_PIN, "B": expected_k}, "setup pins differ from verified J/K Portable runs"


def run(args):
    repo, commit = args.repo.resolve(), args.commit
    assert re.fullmatch("[0-9a-f]{40}", commit), "invalid setup source commit"
    proof_inventory = args.output.with_name(args.output.stem + "-proof-inventory.json")
    kit_inventory = args.output.with_name(args.output.stem + "-kit-inventory.json")
    for path in (args.output, proof_inventory, kit_inventory, args.directory, args.kit_directory):
        assert not path.exists(), "readback output already exists: " + str(path)
    primitives, helper = trusted_primitives(repo, commit)
    workflow = primitives.completed_workflow(json_file(args.run), json_file(args.jobs), commit, "setup")
    assert workflow["run_id"] == args.run_id, "different setup workflow run"
    metadata, kit_metadata = json_file(args.metadata), json_file(args.kit_metadata)
    artifact = primitives.artifact_binding(metadata, workflow, "setup")
    kit_artifact = primitives.artifact_binding(kit_metadata, workflow, "setup-kit")
    app, native = checked_application(primitives, args)
    assert commit != app["source_commit"], "setup pins must have their own source commit"
    app_tree = subprocess.check_output(["git", "rev-parse", app["source_commit"] + "^{tree}"], cwd=repo).decode().strip()
    assert app["source_tree"] == app_tree, "application readback source tree differs from Git"
    inventory = primitives.extract(args.archive, args.directory, metadata)
    kit_files = primitives.extract(args.kit_archive, args.kit_directory, kit_metadata)
    proof_inventory.write_text(json.dumps(inventory, ensure_ascii=False, indent=2) + "\n")
    kit_inventory.write_text(json.dumps(kit_files, ensure_ascii=False, indent=2) + "\n")

    sources = primitives.trusted_python_sources(repo, commit)
    # Setup adds committed .github readers to the Portable reader's trust boundary.
    by_name = {row["file"]: row for row in sources}
    names = subprocess.check_output(["git", "ls-tree", "-r", "--name-only", commit,
        "--", ".github/scripts"], cwd=repo).decode().splitlines()
    for name in names:
        if not name.endswith(".py"):
            continue
        exact = subprocess.check_output(["git", "show", commit + ":" + name], cwd=repo)
        current = repo / name
        assert current.is_file() and not current.is_symlink() and current.read_bytes() == exact, "setup reader differs from Git: " + name
        ast.parse(exact, name)
        by_name[name] = primitives.record(current, name)
    sources = [by_name[name] for name in sorted(by_name)]
    sys.path.insert(0, str(repo / ".github/scripts"))
    reader = importlib.import_module("rust_setup_receipt")
    path = args.directory / "proof/rust-setup-native.json"
    value = json_file(path)
    git_sources = verified_source_manifest(primitives, repo, path.parent, commit,
        value["source_manifest"], reader.SOURCE_FILES)
    summary = reader.verify(path, commit)
    assert summary["passed"] is True
    assert summary["profile_files"] == 7 and summary["profile_snapshots"] == 8
    assert summary["playback_setting_preserved"] is True and summary["legacy_timing_setting_preserved"] is True
    pins = json_file(repo / "Release3187Package/rust_setup_inputs.json")
    checked_setup_pins(pins["slots"], app, native)
    assert summary["application_commits"] == {slot: pins["slots"][slot]["commit"] for slot in "AB"}

    kit = args.kit_directory
    assert {p.name for p in kit.iterdir()} == KIT_FILES
    assert all(p.is_file() and not p.is_symlink() for p in kit.iterdir()), "kit members must be plain files"
    checks = (kit / "SHA256SUMS.txt").read_text(encoding="utf-8-sig").splitlines()
    assert len(checks) == 3
    names = []
    for line in checks:
        digest, name = line.split("  ", 1)
        assert re.fullmatch("[0-9a-f]{64}", digest) and name in KIT_FILES - {"SHA256SUMS.txt"}
        assert primitives.sha((kit / name).read_bytes()) == digest
        names.append(name)
    assert names == ["Pianino_Studio_Setup.exe", "README_RU.md", "build.json"]
    ordinary = reader.common.load_file(path.parent, value["helpers"]["ordinary"], 16 << 20)
    assert (kit / "Pianino_Studio_Setup.exe").read_bytes() == ordinary
    assert (kit / "README_RU.md").read_bytes() == (repo / "Release3187Upgrade/Current/SETUP_RU.md").read_bytes()
    meta = json.loads((kit / "build.json").read_text(encoding="utf-8-sig"))
    assert meta == dict(schema="pianino.rust-setup.kit.v1", setup_commit=commit,
        channel_configured=False, publisher_signature_verified=False, public_release=False,
        payload_included=False, runtime_trust_override=False)
    capture_items = [dict(row["image"], label=row["label"]) for row in value["appearance"]] + value["captures"]
    assert len(capture_items) == 8 and len({row["file"] for row in capture_items}) == 8
    captures = []
    for item in capture_items:
        raw = reader.common.load_file(path.parent, item, 8 << 20)
        assert raw == (path.parent / item["file"]).read_bytes()
        captures.append(dict(**primitives.record(path.parent / item["file"], "proof/" + item["file"]),
            width=item["width"], height=item["height"], label=item.get("label", "updated-application"),
            root_reviewed=False, independently_reviewed=False))

    report = dict(schema="pianino.studio3187.block-k-setup-readback.v1", passed=True,
        setup_commit=commit,
        source_tree=subprocess.check_output(["git", "rev-parse", commit + "^{tree}"], cwd=repo).decode().strip(),
        workflow=workflow, artifact=artifact, artifact_archive=primitives.record(args.archive),
        artifact_inventory=primitives.record(proof_inventory),
        summary=summary, application_pins=pins["slots"], source_files=len(value["source_manifest"]),
        frozen_sources=value["source_manifest"], source_git_manifest=git_sources,
        verified_application_run=native, application_readback=primitives.record(args.application_report),
        reused_readback_primitives=helper, python_sources_before_execution=sources,
        receipt=primitives.record(path, "proof/rust-setup-native.json"),
        ordinary_kit=dict(artifact=kit_artifact, archive=primitives.record(args.kit_archive),
            inventory=primitives.record(kit_inventory),
            files=[primitives.record(kit / name) for name in sorted(KIT_FILES)],
            checked_internal_sha256=3, ordinary_helper_identical=True, metadata=meta),
        native_observations=len(value["observations"]), native_wizard_states=len(value["ui"]),
        native_appearance_states=len(value["appearance"]), captures=captures,
        scope="Existing synthetic setup J to K to J lifecycle and 7-file/8-snapshot fixture; no changed setup UI. K draft-transfer UI is verified independently in the application readback; no physical input/audio acceptance.",
        new_gui_path_exercised=False, new_manual_screenshot_review=False,
        artifact_programs_executed=False, ordinary_channel_configured=False,
        publisher_trust=False, release_accepted=False)
    args.output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps(dict(schema=report["schema"], summary=summary,
        source_files=len(git_sources), python_sources=len(sources),
        ordinary_files=4, ordinary_checksums=3, captures=len(captures),
        new_gui_path_exercised=False, artifact_programs_executed=False, passed=True), ensure_ascii=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--run-id", type=int, required=True)
    for flag in ("run", "jobs", "metadata", "archive", "directory", "kit-metadata",
                 "kit-archive", "kit-directory", "application-report", "application-run",
                 "application-jobs", "application-metadata", "output"):
        parser.add_argument("--" + flag, type=Path, required=True)
    run(parser.parse_args())
