"""Bind recovered L artifacts, published readers and retained bytes.

The existing readers verify recorded facts only. No artifact executable, full
corpus, Windows UI, audio or game is run by this finalizer.
"""
import argparse
from hashlib import sha256
import importlib
import json
from pathlib import Path
import re
import subprocess
import sys

APP = "76db7892b7f1dbc75407989552b8834797809d31"
SETUP = "2c575e5967d910d03a496440770efe539bc9e865"
BRANCH = "implementation/neon-studio-20261207"
EXPECTED_WORKFLOWS = {
    50562546520: (".github/workflows/pianino-rust3187-reference.yml", ("verify",)),
    50564713520: (".github/workflows/pianino-rust-setup.yml", ("windows", "readback")),
    50562546457: (".github/workflows/pianino-rust3187.yml", ("rust (windows-2022)", "rust (ubuntu-24.04)", "format", "numeric-review")),
    50562546495: (".github/workflows/pianino-draft-transfer-focused.yml", ("focused",)),
    50562546553: (".github/workflows/pianino-versions-proof.yml", ("diagnose",)),
    50562546516: (".github/workflows/pianino-studio-accessibility-focused.yml", ("diagnose",)),
}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def read(path):
    return json.loads(path.read_bytes())


def digest(raw):
    return sha256(raw).hexdigest()


def descriptor(path, name=None):
    raw = path.read_bytes()
    return dict(file=name or path.name, bytes=len(raw), sha256=digest(raw))


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes((json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode())


def git_bytes(repo, commit, name):
    return subprocess.check_output(["git", "show", commit + ":" + name], cwd=repo)


def check_sources(repo, rows, commit, names):
    require([r["file"] for r in rows] == list(names), "receipt source coverage differs")
    verified = []
    for row in rows:
        raw = git_bytes(repo, commit, row["file"])
        require(digest(raw) == row["sha256"] and (repo / row["file"]).read_bytes() == raw,
                "source differs from Git: " + row["file"])
        if "bytes" in row:
            require(type(row["bytes"]) is int and row["bytes"] == len(raw), "source size differs")
        verified.append(dict(file=row["file"], bytes=len(raw), sha256=digest(raw)))
    return verified


def log_summary(root, stem, summary, marker=None):
    require((root / "logs" / (stem + ".exit.txt")).read_text(encoding="utf-8-sig").strip() == "exit_code=0",
            "recorded route failed")
    text = (root / "logs" / (stem + ".stdout.log")).read_text(encoding="utf-8-sig")
    if marker is not None:
        values = [line[len(marker):] for line in text.splitlines() if line.startswith(marker)]
        require(len(values) == 1 and json.loads(values[0]) == summary, "producer summary differs")
    else:
        require(json.loads(text) == summary, "recorded independent reader summary differs")


def finalize(args):
    package, repo = args.package.resolve(), args.repo.resolve()
    base = read(package / "l-application-mechanical.json")
    validation = read(package / "l-artifact-validation.json")
    retained = read(package / "l-retention-map.json")
    require(base["source_commit"] == APP and base["passed"] is True and validation["passed"] is True,
            "prerequisite readback did not pass")
    require(base["portable"]["checked_internal_sha256"] == 7
            and base["portable"]["rebuilt_identical_members"] == 8,
            "Portable mechanical comparison incomplete")
    require(base["build"]["release_accepted"] is False and base["artifact_programs_executed"] is False,
            "mechanical readback escalates scope")
    require((package / ".gitattributes").read_bytes() == b"* -text\n", "byte-preserving Git attributes absent")
    for row in retained["files"]:
        raw = (package / row["file"]).read_bytes()
        require(len(raw) == row["bytes"] and digest(raw) == row["sha256"], "retained bytes differ")
        if row.get("crlf_pairs") is not None:
            require(raw.count(b"\r\n") == row["crlf_pairs"], "retained Windows newline count differs")
    workflows = {}
    for run_id, (path, names) in EXPECTED_WORKFLOWS.items():
        run = read(package / "ci" / f"run-{run_id}.json")
        jobs = read(package / "ci" / f"jobs-{run_id}.json")
        require(run["path"] == path and sorted(j["name"] for j in jobs["jobs"]) == sorted(names), "workflow/job identity differs")
        require(jobs["total_count"] == len(jobs["jobs"]), "incomplete jobs")
        workflows[str(run_id)] = {key: run[key] for key in ("id", "path", "head_sha", "head_branch", "run_attempt", "status", "conclusion", "html_url")}
        workflows[str(run_id)]["jobs"] = [{key:j[key] for key in ("id", "name", "run_id", "run_attempt", "head_sha", "status", "conclusion")} for j in jobs["jobs"]]
    for row in base["python_sources_before_execution"]:
        require((repo / row["file"]).read_bytes() == git_bytes(repo, APP, row["file"]), "readback Python source changed")
    stock_reader = "rust/progress/studio-3187-20261219-k/ledger/k_stock_readback.py"
    require((repo / stock_reader).read_bytes() == git_bytes(repo, APP, stock_reader), "stock reader differs from Git")
    sys.dont_write_bytecode = True
    sys.path.insert(0, str(repo / "rust/baseline/tools"))
    sys.path.insert(0, str(repo / "rust/progress/studio-3187-20261219-k/ledger"))
    history = importlib.import_module("history_transfer_receipt")
    draft = importlib.import_module("draft_transfer_receipt")
    bridge = importlib.import_module("draft_bridge_v2")
    stock = importlib.import_module("k_stock_readback")
    native_root, focused_root = args.native.resolve(), args.focused.resolve()
    portable_root = native_root.parent / (native_root.name + "-portable-members")
    exe, worker = portable_root / "Pianino_Studio.exe", portable_root / "pianino-profile.exe"
    require((native_root / "bin/pianino-neon.exe").read_bytes() == exe.read_bytes()
            and (native_root / "bin/pianino-profile.exe").read_bytes() == worker.read_bytes(),
            "native tested binary differs from Portable")
    route_reports = {}
    for label, root, route_exe, route_worker in (
        ("native", native_root, exe, worker),
        ("focused", focused_root, focused_root / "bin/pianino-neon.exe", focused_root / "bin/pianino-profile.exe"),
    ):
        route_reports[label] = {}
        for kind, module in (("history_transfer", history), ("draft_transfer", draft)):
            folder = kind.replace("_", "-")
            receipt_path = root / "window" / folder / "check.json"
            receipt = read(receipt_path)
            git_sources = check_sources(repo, receipt["source_files"], APP, module.SOURCE_FILES)
            summary = module.verify(receipt_path, route_exe, route_worker, APP)
            require(summary["native_passed"] is True, "native route did not pass")
            if label == "native":
                require(base["build"][kind] == summary, "Portable route summary differs")
                producer, reader = folder, folder + "-readback"
            else:
                producer, reader = ("history-transfer", "history-transfer-readback") if kind == "history_transfer" else ("window", "readback")
            log_summary(root, producer, summary, "PIANINO_" + kind.upper() + "_PASS ")
            log_summary(root, reader, summary)
            route_reports[label][kind] = dict(summary=summary, receipt=descriptor(receipt_path, "window/" + folder + "/check.json"),
                source_files_verified_against_git=git_sources,
                binaries=dict(application=descriptor(route_exe), worker=descriptor(route_worker)))
    bridge_receipt = read(native_root / "draft-bridge-v2/proof.json")
    bridge_sources = check_sources(repo, bridge_receipt["source_files"], APP, bridge.SOURCE_FILES)
    bridge_summary = bridge.readback(native_root / "draft-bridge-v2", expected_commit=APP)
    require(bridge_summary["passed"] is True and bridge_receipt["binary_sha256"] == digest(worker.read_bytes()), "bridge worker binding differs")
    stock_report = stock.verify(repo, native_root, APP, base["portable"], read(package / "ci/inventory-17340152835.json"))
    write(package / "l-route-readback.json", dict(schema="pianino.block-l.route-readback.v1", passed=True,
        source_commit=APP, routes=route_reports, draft_bridge=dict(summary=bridge_summary, source_files=bridge_sources),
        stock_transfer=stock_report, artifact_programs_executed=False))
    setup_summary = json.loads((package / "l-setup-readback.log").read_bytes())
    require(setup_summary["passed"] is True and setup_summary["setup_commit"] == SETUP
            and setup_summary["application_commits"] == {k:v["commit"] for k,v in validation["setup_pins"].items()}, "setup readback identity differs")
    proof = read(args.setup / "proof/rust-setup-native.json")
    kit = args.setup_kit.resolve()
    kit_meta = read(kit / "build.json")
    require(kit_meta == dict(schema="pianino.rust-setup.kit.v1", setup_commit=SETUP,
        channel_configured=False, publisher_signature_verified=False, public_release=False,
        payload_included=False, runtime_trust_override=False), "ordinary setup kit scope differs")
    require({p.name for p in kit.iterdir()} == {"Pianino_Studio_Setup.exe", "README_RU.md", "build.json", "SHA256SUMS.txt"}, "ordinary kit coverage differs")
    checks = (kit / "SHA256SUMS.txt").read_text(encoding="utf-8-sig").splitlines()
    require(len(checks) == 3, "ordinary kit checksum count differs")
    checked_names = []
    for line in checks:
        expected, name = line.split("  ", 1)
        require(re.fullmatch("[0-9a-f]{64}", expected) and name in ("Pianino_Studio_Setup.exe", "README_RU.md", "build.json"), "bad kit checksum")
        require(digest((kit / name).read_bytes()) == expected, "kit checksum differs")
        checked_names.append(name)
    require(len(set(checked_names)) == 3, "duplicate kit checksum")
    require((kit / "Pianino_Studio_Setup.exe").read_bytes() == (args.setup / "proof" / proof["helpers"]["ordinary"]["file"]).read_bytes(), "ordinary helper differs")
    require((kit / "README_RU.md").read_bytes() == git_bytes(repo, SETUP, "Release3187Upgrade/Current/SETUP_RU.md"), "ordinary setup README differs")
    kit_report = dict(metadata=kit_meta, checked_internal_sha256=3, ordinary_helper_identical=True,
        files=[descriptor(p) for p in sorted(kit.iterdir())])
    write(package / "l-setup-kit-readback.json", dict(schema="pianino.block-l.setup-kit-readback.v1", passed=True, **kit_report))
    visual = {}
    for role in ("root", "independent"):
        review = read(package / "visual" / (role + ".json"))
        if role == "root":
            require(review["schema"] == "pianino.visual-review.v1"
                    and review["result"] == "pass-with-limitations", "root visual result differs")
            frames = review["frames"]
            require(all(r["blocking_findings"] == [] for r in frames), "root blocking finding")
        else:
            require(review["schema"] == "pianino.studio3187.block-l-visual-review.v1"
                    and review["passed"] is True, "independent visual result differs")
            frames = review["captures"]
        require(review["source_commit"] == APP and review["reviewer"] == role
                and review["blocking_findings"] == [] and len(frames) == 8, "visual review incomplete")
        require(len({r["file"] for r in frames}) == 8, "duplicate visual frame")
        for row in frames:
            require(row["reviewed"] is True and row.get("notes", row.get("observation"))
                    and descriptor(package / row["file"], row["file"]) == {k:row[k] for k in ("file", "bytes", "sha256")}, "visual frame binding differs")
        require({r["file"] for r in frames} == {"native/window/history-transfer/" + r["file"] for r in read(native_root / "window/history-transfer/check.json")["captures"]}, "visual frame coverage differs")
        visual[role] = descriptor(package / "visual" / (role + ".json"), "visual/" + role + ".json")
    recount = read(package / "ci/rust-ci-recount.json")
    require(recount["passed"] is True and recount["source_commit"] == APP and recount["run_id"] == 50562546457, "Rust recount source differs")
    evidence = []
    for path in sorted(package.rglob("*")):
        require(not path.is_symlink(), "evidence symlink")
        if path.is_file():
            require(path.suffix != ".pyc" and "__pycache__" not in path.parts, "bytecode in evidence")
            evidence.append(descriptor(path, path.relative_to(package.parent).as_posix()))
    report = dict(schema="pianino.studio3187.block-l-readback.v1", date="2026-12-20", branch=BRANCH,
        passed=True, application_source=APP, setup_source=SETUP, rust_ci_source=APP,
        reconstruction=dict(original_unpublished_payload_available=False, original_1053_file_set_reproduced=False,
            basis="Authoritative completed GitHub Actions artifacts and exact committed sources, freshly verified and inventoried.",
            previous_chat_counts_used_as_acceptance_gate=False),
        workflow_runs=workflows, artifacts=validation["artifacts"], portable=base["portable"],
        rust_workspace_profiles={name:{key:value[key] for key in ("groups", "passed", "failed", "ignored", "measured", "filtered_out")} for name,value in recount["workspace_profiles"].items()},
        focused_test_summaries_added_to_workspace_totals=False,
        native_history_transfer=route_reports["native"]["history_transfer"]["summary"],
        focused_history_transfer=route_reports["focused"]["history_transfer"]["summary"],
        native_draft_transfer=route_reports["native"]["draft_transfer"]["summary"],
        focused_draft_transfer=route_reports["focused"]["draft_transfer"]["summary"],
        draft_bridge_v2=bridge_summary, stock_transfer=stock_report["summary"],
        setup=setup_summary, setup_application_pins=validation["setup_pins"], setup_ordinary_kit=kit_report,
        visual_review=dict(passed=True, root_reviewed=8, independently_reviewed=8, reports=visual),
        additional_diagnostic_runs=dict(versions=50562546553, accessibility=50562546516,
            native_acceptance_substitute=False, separate_diagnostic_binaries_reexecuted_locally=False,
            note="Diagnostic artifacts are retained separately; main Portable packer independently verified the production versions/text/settings-search receipts."),
        scope=dict(artifact_programs_executed_locally=False, full_corpus_replayed=False,
            physical_windows10_checked=False, physical_audio=False, physical_game=False,
            user_playlist_used=False, narrator_manual=False, monitor_dpi_changed=False,
            ordinary_channel_configured=False, publisher_trust=False, public_release=False,
            release_accepted=False, new_gui_path_exercised=True, new_manual_screenshot_review=True,
            engineering_estimate_percent=93, formal_main_rows=43, formal_active_routes=42, formally_accepted_rows=0),
        windows_artifact_logs_preserved_byte_for_byte=True,
        decoded_github_job_logs=dict(files=[r["file"] for r in evidence if "/ci/job-" in r["file"]],
            raw_windows_bytes_claimed=False, purpose="Decoded API text used for section-bounded workspace recount."),
        retained_evidence=evidence, retained_files=len(evidence), retained_bytes=sum(r["bytes"] for r in evidence))
    write(args.output, report)
    print(json.dumps(dict(passed=True, retained_files=len(evidence), retained_bytes=report["retained_bytes"],
        native_history=report["native_history_transfer"], portable_sha256=base["portable"]["sha256"])))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("repo", "package", "native", "focused", "setup", "setup-kit", "output"):
        p.add_argument("--" + name, required=True, type=Path)
    finalize(p.parse_args())
