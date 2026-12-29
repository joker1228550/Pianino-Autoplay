#!/usr/bin/env python3
"""Exact C38/candidate Windows regressions for editor, sound, recognition and UI.

Baseline changes are limited to identical regression modules and cfg(test)
declarations. One fixture registration for a new recognition owner is omitted
on the old implementation. No production behavior is backported.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

from autonomous_audio_lifetime import build, execute, git, sha
from completion_lifetime_proof import inventory as rust_inventory

BASELINE = "a73d11e1d5b218ca411c7cdf3dc7c730f8e00ad5"
BASE = "rust/crates/neon/src/"
MODULES = (
    ("notes.rs", "notes/integrity_tests.rs", "integrity_tests"),
    ("win/sound.rs", "win/sound/cue_tests.rs", "cue_tests"),
    ("win/recognition.rs", "win/recognition/lifetime_tests.rs", "lifetime_tests"),
    ("win/playback.rs", "win/playback/tests.rs", "tests"),
    ("win/catalog.rs", "win/catalog/close_tests.rs", "close_tests"),
)
INPUT_PATHS = (
    "Release3187Upgrade/Current",
    "rust/crates",
    "rust/vendor",
    "rust/fixtures",
    "rust/reference",
    "rust/progress/M1-pitch",
    "rust/progress/M1-legacy31/fixtures",
    "rust/progress/studio-3187-20261219-j/native/draft-bridge-v2",
)
DRIVERS = (
    "rust/baseline/tools/product_integrity_proof.py",
    "rust/baseline/tools/completion_lifetime_proof.py",
    "rust/baseline/tools/autonomous_audio_lifetime.py",
)


def inventory(root: Path) -> dict:
    files = rust_inventory(root)
    for path in git(root, "ls-files", "--", *INPUT_PATHS).splitlines():
        files[path] = sha(root / path)
    return dict(sorted(files.items()))


@dataclass(frozen=True)
class Case:
    name: str
    boundary: str
    completion: str
    location: str
    failure: str
    kind: str = "assertion"
    ignored: bool = False


CASES = (
    Case("notes::integrity_tests::excluded_projection_reopens_with_original_ids_and_reversible_note_edits",
         "PN_EDITOR_REOPEN_BOUNDARY", "PN_EDITOR_REOPEN_AFTER", "notes/integrity_tests.rs",
         "an excluded projection must retain access to its archived notes"),
    Case("notes::integrity_tests::pending_reinclusion_over_silent_applied_base_roundtrips_without_applying_it",
         "PN_EDITOR_PENDING_BOUNDARY", "PN_EDITOR_PENDING_AFTER", "notes/integrity_tests.rs",
         "pending reinclusion must retain the silent applied source"),
    Case("notes::integrity_tests::excluded_projection_reset_restores_every_original_without_extra_undo_steps",
         "PN_EDITOR_RESET_BOUNDARY", "PN_EDITOR_RESET_AFTER", "notes/integrity_tests.rs",
         "Return MIDI must be reachable after saving an excluded projection"),
    Case("notes::integrity_tests::genuinely_empty_external_sources_stay_rejected_but_repaired_notes_stay_readable",
         "PN_EDITOR_CONTROL_BOUNDARY", "PN_EDITOR_CONTROL_AFTER", "notes/integrity_tests.rs",
         "", "control"),
    Case("win::sound::cue_tests::source_switch_keeps_reviewed_musical_position_and_round_trip",
         "PN_SOUND_SOURCE_SWITCH_BOUNDARY", "PN_SOUND_SOURCE_SWITCH_AFTER", "win/sound/cue_tests.rs",
         "PN_SOUND_SOURCE_SWITCH_LOST_MUSICAL_CUE"),
    Case("win::recognition::lifetime_tests::native_recognition_destroy_during_update_reaps_after_borrow",
         "PN_RECOGNITION_UPDATE_DESTROY_BOUNDARY", "PN_RECOGNITION_UPDATE_REAP", "win/recognition.rs",
         "borrow", "callback_abort", True),
    Case("win::recognition::lifetime_tests::native_recognition_destroy_during_layout_retains_both_fonts",
         "PN_RECOGNITION_LAYOUT_DESTROY_BOUNDARY", "PN_RECOGNITION_LAYOUT_REAP", "recognition/lifetime_tests.rs",
         "recognition old font released inside layout", "assertion", True),
    Case("win::recognition::lifetime_tests::native_recognition_close_intent_survives_borrowed_panel",
         "PN_RECOGNITION_CLOSE_BORROW_BOUNDARY", "PN_RECOGNITION_CLOSE_RETAINED", "recognition/lifetime_tests.rs",
         "recognition close intent was lost", "assertion", True),
    Case("win::recognition::lifetime_tests::native_recognition_close_all_survives_borrowed_panel",
         "PN_RECOGNITION_CLOSE_ALL_BORROW_BOUNDARY", "PN_RECOGNITION_CLOSE_ALL_RETAINED", "win/recognition.rs",
         "borrow", "borrow_panic", True),
    Case("win::recognition::lifetime_tests::native_recognition_audition_intents_survive_borrowed_panel",
         "PN_RECOGNITION_AUDITION_BORROW_BOUNDARY", "PN_RECOGNITION_AUDITION_RETAINED", "recognition/lifetime_tests.rs",
         "recognition pause intent was lost", "assertion", True),
    Case("win::recognition::lifetime_tests::native_recognition_handoff_survives_borrowed_receiver",
         "PN_RECOGNITION_HANDOFF_BORROW_BOUNDARY", "PN_RECOGNITION_HANDOFF_RETAINED", "win/recognition.rs",
         "borrow", "borrow_panic", True),
    Case("win::playback::tests::native_studio_scrub_focus_loss_releases_capture_without_seeking",
         "PN_STUDIO_SCRUB_FOCUS_BOUNDARY", "PN_STUDIO_SCRUB_FOCUS_RELEASED", "win/playback/tests.rs",
         "studio scrub retained mouse capture after focus loss", "assertion", True),
    Case("win::playback::tests::native_studio_scrub_capture_transfer_preserves_new_owner",
         "PN_STUDIO_SCRUB_TRANSFER_BOUNDARY", "PN_STUDIO_SCRUB_TRANSFER_PRESERVED", "win/playback/tests.rs",
         "", "control", True),
    Case("win::playback::tests::native_studio_scrub_cancelled_file_dialog_does_not_replay_late_mouse_up",
         "PN_STUDIO_SCRUB_FILE_CANCEL_BOUNDARY", "PN_STUDIO_SCRUB_FILE_CANCEL_AFTER", "win/playback/tests.rs",
         "cancelled native file dialog replayed a stale scrub on mouse-up", "assertion", True),
    Case("win::catalog::close_tests::catalog_close_write_failure_is_visible_in_catalog_and_material_without_retrying",
         "PN_CATALOG_CLOSE_WARNING_BOUNDARY", "PN_CATALOG_CLOSE_WARNING_VISIBLE", "win/catalog/close_tests.rs",
         "an open catalog must display the explicit close refusal"),
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def validate(case: Case, code: int, stdout: str, stderr: str, before: bool):
    combined = stdout + "\n" + stderr
    require(re.search(r"(?m)^running 1 test\r?$", stdout)
            and combined.count(case.boundary) == 1,
            "Exactly one selected case must reach its product boundary once")
    if not before or case.kind == "control":
        require(code == 0 and "panicked" not in stderr
                and combined.count(case.completion) == 1
                and re.search(r"test result: ok\. 1 passed; 0 failed; 0 ignored;", stdout)
                and re.search(r"(?m)^test " + re.escape(case.name) + r" \.\.\. ok\r?$", stdout),
                "Candidate/control must pass the exact case without ignored tests")
        return
    require(case.completion not in combined, "Original unexpectedly completed")
    panics = list(re.finditer(
        r"(?m)^thread '[^\r\n]+' panicked at ([^\r\n]+):\d+:\d+:\r?$", stderr))
    require(panics and panics[0].group(1).replace("\\", "/").endswith(case.location),
            "Original panic must originate at the selected product/test location")
    primary = stderr[panics[0].end():panics[1].start() if len(panics) > 1 else len(stderr)]
    if case.kind in ("borrow_panic", "callback_abort"):
        require(re.search(r"already (?:mutably )?borrowed", primary),
                "Original must reproduce its native RefCell failure")
    else:
        require(case.kind == "assertion" and case.failure in primary,
                "Original must fail at its selected assertion")
    if case.kind == "callback_abort":
        require(code not in (0, 101) and len(panics) == 2
                and "panic in a function that cannot unwind" in stderr[panics[1].end():]
                and "thread caused non-unwinding panic. aborting." in stderr,
                "Only the expected original callback abort is evidence")
    else:
        require(code == 101 and len(panics) == 1
                and re.search(r"test result: FAILED\. 0 passed; 1 failed; 0 ignored;", stdout)
                and re.search(r"(?m)^test " + re.escape(case.name) + r" \.\.\. FAILED\r?$", stdout),
                "Original must fail one test without another panic or native crash")


def baseline_changes(root: Path, candidate: Path) -> dict[str, bytes]:
    require(git(root, "rev-parse", "HEAD") == BASELINE, "Exact published C38 required")
    changes = {}
    for parent, test, module in MODULES:
        path = BASE + parent
        original = (root / path).read_bytes()
        source_path = '#[path = "notes/integrity_tests.rs"]\n' if parent == "notes.rs" else ""
        declaration = f"\n#[cfg(test)]\n{source_path}mod {module};\n".encode()
        require(declaration.strip() not in original and not (root / (BASE + test)).exists(),
                "Baseline already contains this regression")
        changes[path] = original + declaration
        data = (candidate / (BASE + test)).read_bytes()
        if module == "lifetime_tests":
            registration = b"    lifetime::adopt(hwnd, owner);\n"
            require(data.count(registration) == 1, "Exactly one new fixture registration required")
            data = data.replace(registration, b"", 1)
        changes[BASE + test] = data
    return changes


def adapt_baseline(root: Path, candidate: Path) -> dict:
    changes = baseline_changes(root, candidate)
    for relative, data in changes.items():
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    actual = set(git(root, "diff", "--name-only").splitlines()) | set(
        git(root, "ls-files", "--others", "--exclude-standard").splitlines())
    require(actual == set(changes), "Unexpected baseline source mutation")
    return {path: hashlib.sha256(data).hexdigest() for path, data in changes.items()}


def run(root: Path, output: Path, mode: str) -> dict:
    require(sys.platform == "win32", "Actual Windows execution is required")
    require(mode in ("baseline", "candidate"), "Unknown proof mode")
    candidate = Path(__file__).resolve().parents[3]
    output.mkdir(parents=True, exist_ok=False)
    logs = output / "logs"
    logs.mkdir()
    report = dict(schema="pianino.c40.product-integrity.v1", mode=mode, passed=False,
                  baseline_commit=BASELINE, source_commit=git(root, "rev-parse", "HEAD"),
                  candidate_commit=git(candidate, "rev-parse", "HEAD"), tests=[],
                  runner_sha256=sha(Path(__file__)), strict_t34_accepted=False,
                  physical_input=False, physical_audio=False, full_acceptance=False)
    try:
        report["driver_sha256"] = {p: sha(candidate / p) for p in DRIVERS}
        require(not git(root, "status", "--porcelain"), "Start with clean committed source")
        report["original_source_sha256"] = inventory(root)
        if mode == "baseline":
            report["test_only_adapter"] = adapt_baseline(root, candidate)
        else:
            require(root == candidate, "Candidate source must be the current committed tree")
        report["source_sha256"] = inventory(root)
        report["rustc"] = subprocess.check_output(["rustc", "-Vv"], cwd=root / "rust", text=True)
        require(report["rustc"].startswith("rustc 1.88.0 "), "Pinned Rust 1.88.0 required")
        executable = build(root, output.parent / (mode + "-product-target"), logs,
                           mode, "pianino-neon", True)
        runtime = output / "runtime"
        runtime.mkdir()
        actual = runtime / "product-integrity-tests.exe"
        shutil.copyfile(executable, actual)
        require(sha(actual) == sha(executable), "Retained executable differs")
        report["executable_sha256"] = sha(actual)
        for number, case in enumerate(CASES, 1):
            label = f"{number:02d}-" + case.name.rsplit("::", 1)[-1]
            args = [str(actual), "--exact", case.name, "--nocapture", "--test-threads=1"]
            if case.ignored:
                args.append("--ignored")
            start = time.monotonic()
            code, stdout, stderr = execute(args, runtime, logs, label,
                                           dict(os.environ, RUST_BACKTRACE="0"), 60)
            row = dict(name=case.name, label=label, exit_code=code,
                       seconds=time.monotonic() - start, passed=False,
                       expected_original_failure=mode == "baseline" and case.kind != "control",
                       stdout_sha256=sha(logs / (label + ".stdout.log")),
                       stderr_sha256=sha(logs / (label + ".stderr.log")))
            report["tests"].append(row)
            try:
                validate(case, code, stdout, stderr, mode == "baseline")
                row["passed"] = True
            except ValueError as error:
                row["error"] = str(error)
            print(json.dumps(row), flush=True)
        report["source_unchanged"] = report["source_sha256"] == inventory(root)
        report["drivers_unchanged"] = report["driver_sha256"] == {p: sha(candidate / p) for p in DRIVERS}
        require(report["source_unchanged"], "Source changed during compilation or execution")
        require(report["drivers_unchanged"], "Proof driver changed during compilation or execution")
        require(len(report["tests"]) == len(CASES) and all(r["passed"] for r in report["tests"]),
                "Product before/after expectations failed")
        report["passed"] = True
    except Exception as error:
        report["error"] = str(error)
        raise
    finally:
        (output / "result.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


def readback(root: Path, expected_commit: str, candidate: Path, baseline: Path | None = None) -> dict:
    report = json.loads((root / "result.json").read_text(encoding="utf-8"))
    require(report.get("schema") == "pianino.c40.product-integrity.v1"
            and report.get("passed") is True and report.get("source_unchanged") is True
            and report.get("candidate_commit") == expected_commit
            and report.get("runner_sha256") == sha(Path(__file__))
            and report.get("drivers_unchanged") is True
            and report.get("driver_sha256") == {p: sha(candidate / p) for p in DRIVERS}
            and report.get("baseline_commit") == BASELINE,
            "Retained report must bind the exact successful producer")
    before = report["mode"] == "baseline"
    require(report["mode"] in ("baseline", "candidate"), "Unknown retained mode")
    require(report["source_commit"] == (BASELINE if before else expected_commit),
            "Unexpected retained source commit")
    if before:
        require(baseline is not None, "Exact original source is required for baseline readback")
        original = inventory(baseline)
        changes = {path: hashlib.sha256(data).hexdigest()
                   for path, data in baseline_changes(baseline, candidate).items()}
        require(report["original_source_sha256"] == original
                and report["test_only_adapter"] == changes
                and report["source_sha256"] == dict(original, **changes),
                "Original source or test-only adapter identity differs")
    else:
        require(report["source_sha256"] == inventory(candidate), "Candidate source identity differs")
    require(sha(root / "runtime/product-integrity-tests.exe") == report["executable_sha256"],
            "Retained executable identity differs")
    require([row["name"] for row in report["tests"]] == [case.name for case in CASES],
            "Retained cases differ from the required complete set")
    for number, (case, row) in enumerate(zip(CASES, report["tests"]), 1):
        require(row["label"] == f"{number:02d}-" + case.name.rsplit("::", 1)[-1],
                "Retained case log label differs")
        stdout = root / "logs" / (row["label"] + ".stdout.log")
        stderr = root / "logs" / (row["label"] + ".stderr.log")
        require(row["passed"] and sha(stdout) == row["stdout_sha256"]
                and sha(stderr) == row["stderr_sha256"], "Retained raw logs differ")
        validate(case, row["exit_code"], stdout.read_text(encoding="utf-8"),
                 stderr.read_text(encoding="utf-8"), before)
    return dict(schema="pianino.c40.product-readback.v1", candidate_commit=expected_commit,
                mode=report["mode"], cases=len(CASES), passed=True,
                executable_sha256=report["executable_sha256"], physical_audio=False,
                physical_input=False, strict_t34_accepted=False, full_acceptance=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mode", choices=("baseline", "candidate", "readback"), required=True)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--commit")
    parser.add_argument("--baseline", type=Path)
    args = parser.parse_args()
    if args.mode == "readback":
        require(args.commit, "Expected producer commit required")
        result = readback(args.root.resolve(strict=True), args.commit, Path(__file__).resolve().parents[3],
                          args.baseline.resolve(strict=True) if args.baseline else None)
        print(json.dumps(result, indent=2))
    else:
        require(args.output, "Fresh output directory required")
        run(args.root.resolve(strict=True), args.output.absolute(), args.mode)
