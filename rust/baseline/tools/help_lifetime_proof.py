#!/usr/bin/env python3
"""Compare actual Help callbacks on the pinned original and the candidate.

The original receives only the identical native regression module. A test-only no-op drain adapter allows the same probes to observe the
original missing outer drain. No original production callback changes. A build
error, missing test or unrelated crash never counts as an expected failure.
No network, musical material or physical device is opened.
"""
from __future__ import annotations

import argparse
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

BASELINE = "b1e33d19bf54a05c4f35f260f6513db5d7e6b379"
PANEL = "rust/crates/neon/src/win/help.rs"
TEST = "rust/crates/neon/src/win/help/lifetime_tests.rs"
DECLARATION = b"\n#[cfg(test)]\nmod lifetime_tests;\n#[cfg(test)]\nfn drain() {}\n"
TESTS = (
    ("native_help_destroy_during_update_keeps_owner_until_reap",
     "PN_HELP_UPDATE_DESTROY_BOUNDARY", "borrow"),
    ("native_help_destroy_during_layout_releases_new_font",
     "PN_HELP_LAYOUT_DESTROY_BOUNDARY", "font"),
    ("native_help_close_during_borrow_is_retained_by_outer_pump",
     "PN_HELP_BORROW_CLOSE_BOUNDARY", "close"),
    ("native_help_nested_shared_update_keeps_assigned_font_owned",
     "PN_HELP_SHARED_RESIZE_BOUNDARY", "shared"),
    ("native_help_owner_close_during_borrow_reaches_owner_after_reap",
     "PN_HELP_OWNER_CLOSE_BOUNDARY", "owner"),
)


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def validate(code: int, stdout: str, stderr: str, name: str,
             marker: str, kind: str, before: bool) -> None:
    require(re.search(r"(?m)^running 1 test\r?$", stdout) and marker in stderr,
            "One selected test must reach its actual native callback boundary")
    if before:
        require(code != 0 and "help" in stderr.replace("\\", "/"),
                "The original Help defect was not reproduced")
        if kind == "borrow":
            require("src/win/help.rs:" in stderr.replace("\\", "/")
                    and "already borrowed" in stderr
                    and "panic in a function that cannot unwind" in stderr,
                    "The original destruction callback did not reproduce its borrow abort")
        elif kind in ("font", "close", "shared", "owner"):
            failure = {"font": "PN_HELP_UNADOPTED_FONT_LEAK",
                       "close": "PN_HELP_CLOSE_REQUEST_LOST",
                       "shared": "PN_HELP_SHARED_FONT_RELEASED",
                       "owner": "PN_HELP_OWNER_CLOSE_REQUEST_LOST"}[kind]
            require(code == 101 and failure in stderr
                    and re.search(r"test result: FAILED\. 0 passed; 1 failed; 0 ignored;", stdout),
                    "The original did not reproduce its specific native assertion")
        else:
            raise ValueError("Unknown original defect")
    else:
        require(code == 0 and "panicked" not in stderr
                and re.search(r"test result: ok\. 1 passed; 0 failed; 0 ignored;", stdout)
                and re.search(r"(?m)^test " + re.escape(name) + r" \.\.\. ok\r?$", stdout),
                "The selected native regression failed on the candidate")
        completion = {
            "PN_HELP_UPDATE_DESTROY_BOUNDARY": "PN_HELP_UPDATE_REAP font=0 owner_enabled=1",
            "PN_HELP_LAYOUT_DESTROY_BOUNDARY": "PN_HELP_LAYOUT_REAP new_font=0 old_font=0 owner_enabled=1",
            "PN_HELP_BORROW_CLOSE_BOUNDARY": "PN_HELP_BORROW_CLOSE_REAP font=0 owner_enabled=1",
            "PN_HELP_SHARED_RESIZE_BOUNDARY": "PN_HELP_SHARED_RESIZE_REAP font=0 owner_enabled=1",
            "PN_HELP_OWNER_CLOSE_BOUNDARY": "PN_HELP_OWNER_CLOSE_REAP font=0 owner_close_delivered=1",
            "PN_HELP_PENDING_SAVE_CLOSE": "PN_HELP_PENDING_SAVE_CLOSE accepted_save=1 font=0 owner_enabled=1",
            "PN_HELP_OWNER_RESTORE_CLOSE": "PN_HELP_OWNER_RESTORE_CLOSE font=0 owner_close_delivered=1",
            "PN_HELP_STOP_PRIORITY": "PN_HELP_STOP_PRIORITY queued_stop=1 diagnostics_discarded=1 owner_message=1",
        }.get(marker)
        require(completion is not None and completion in stderr,
                "The candidate did not report native resource cleanup")
        if marker == "PN_HELP_LAYOUT_DESTROY_BOUNDARY":
            require("PN_HELP_LAYOUT_DEFERRED_CLOSE font_retained_until_destroy=1" in stderr,
                    "The candidate did not preserve the font through a deferred close")


def source_inventory(root: Path) -> dict:
    paths = git(root, "ls-files", "--", "rust/crates", "rust/vendor",
                "rust/.cargo", "rust/Cargo.toml", "rust/Cargo.lock",
                "rust/rust-toolchain.toml").splitlines()
    paths = sorted(set([p for p in paths if p.endswith((".rs", ".toml", ".lock"))] + [TEST]))
    return {path: sha(root / path) for path in paths}


def run(root: Path, output: Path, mode: str) -> dict:
    require(sys.platform == "win32", "Actual Windows execution is required")
    require(mode in ("baseline", "candidate"), "Unknown proof mode")
    output.mkdir(parents=True, exist_ok=False)
    logs = output / "logs"
    logs.mkdir()
    candidate = Path(__file__).resolve().parents[3]
    report = dict(schema="pianino.help-lifetime.native.v1", mode=mode, passed=False,
                  baseline_commit=BASELINE, candidate_commit=git(candidate, "rev-parse", "HEAD"),
                  source_commit=git(root, "rev-parse", "HEAD"), tests=[],
                  strict_t34_accepted=False, production_acceptance=False,
                  physical_input=False, physical_audio=False)
    try:
        require(not git(root, "status", "--porcelain", "--untracked-files=no"),
                "Tracked source must start clean")
        regression = (candidate / TEST).read_bytes()
        original = (root / PANEL).read_bytes()
        report["original_panel_sha256"] = hashlib.sha256(original).hexdigest()
        report["test_sha256"] = hashlib.sha256(regression).hexdigest()
        if mode == "baseline":
            require(report["source_commit"] == BASELINE and b"mod lifetime_tests;" not in original,
                    "The exact original without the regression module is required")
            (root / PANEL).write_bytes(original + DECLARATION)
            (root / TEST).parent.mkdir(parents=True, exist_ok=True)
            (root / TEST).write_bytes(regression)
            require((root / PANEL).read_bytes() == original + DECLARATION
                    and (root / TEST).read_bytes() == regression,
                    "Baseline production changed beyond its test declaration")
            require(set(git(root, "diff", "--name-only").splitlines()) == {PANEL}
                    and set(git(root, "ls-files", "--others", "--exclude-standard").splitlines()) == {TEST},
                    "Unexpected baseline source edit")
            report["baseline_adapter"] = "identical test module, cfg(test) declaration and cfg(test) no-op outer drain adapter only"
        else:
            require(root == candidate and (root / TEST).read_bytes() == regression,
                    "Candidate must use its own exact committed test")
        report["rustc"] = subprocess.check_output(
            ["rustc", "-Vv"], cwd=root / "rust", text=True, encoding="utf-8")
        require(report["rustc"].startswith("rustc 1.88.0 "), "Pinned Rust 1.88.0 is required")
        report["source_sha256"] = source_inventory(root)
        (output / "regression.rs").write_bytes(regression)
        executable = build(root, output.parent / (mode + "-target"), logs,
                           mode, "pianino-neon", True)
        runtime = output / "runtime"
        runtime.mkdir()
        actual = runtime / "help-lifetime-tests.exe"
        shutil.copyfile(executable, actual)
        require(sha(actual) == sha(executable), "Retained test executable differs from the build")
        report["executable_sha256"] = sha(actual)
        selected = TESTS
        if mode == "candidate":
            selected += (("native_help_pending_save_finishes_before_deferred_close",
                          "PN_HELP_PENDING_SAVE_CLOSE", "candidate-only"),
                         ("native_help_owner_close_during_enable_is_delivered_after_restore",
                          "PN_HELP_OWNER_RESTORE_CLOSE", "candidate-only"),
                         ("native_help_deferred_diagnostics_preserves_queued_stop",
                          "PN_HELP_STOP_PRIORITY", "candidate-only"))
        for short, marker, kind in selected:
            name = "win::help::lifetime_tests::" + short
            started = time.monotonic()
            code, stdout, stderr = execute(
                [str(actual), "--exact", name, "--ignored", "--nocapture", "--test-threads=1"],
                runtime, logs, short, dict(os.environ, RUST_BACKTRACE="0", PIANINO_HELP_PROFILE=str(runtime / "absent-help-profile.json")), 40)
            row = dict(name=name, exit_code=code, seconds=time.monotonic() - started,
                       expected_original_failure=mode == "baseline", passed=False,
                       stdout_sha256=sha(logs / (short + ".stdout.log")),
                       stderr_sha256=sha(logs / (short + ".stderr.log")))
            report["tests"].append(row)
            # Preserve every case, including failure, before evaluating the next.
            try:
                validate(code, stdout, stderr, name, marker, kind, mode == "baseline")
                row["passed"] = True
            except ValueError as error:
                row["error"] = str(error)
            print(json.dumps(row), flush=True)
        report["source_unchanged"] = source_inventory(root) == report["source_sha256"]
        require(report["source_unchanged"], "Native source changed during compilation or execution")
        require(all(row["passed"] for row in report["tests"]), "Native Help expectation failed")
        report["passed"] = True
    except Exception as error:
        report["error"] = str(error)
        raise
    finally:
        (output / "result.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mode", required=True, choices=("baseline", "candidate"))
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    run(args.root.resolve(strict=True), args.output.absolute(), args.mode)
