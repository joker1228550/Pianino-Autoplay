#!/usr/bin/env python3
"""Compare actual Updates callbacks on the pinned original and the candidate.

The original receives only the identical native regression module. A build
error, missing test or unrelated crash never counts as an expected failure.
No channel, update package, musical material or physical device is opened.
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

BASELINE = "fe7b0b744180a971f2faf53d315f03aec8a47d56"
PANEL = "rust/crates/neon/src/win/updates.rs"
TEST = "rust/crates/neon/src/win/updates/lifetime_tests.rs"
DECLARATION = b"\n#[cfg(test)]\nmod lifetime_tests;\n"
TESTS = (
    ("native_updates_destroy_during_sync_keeps_owner_and_releases_font",
     "PN_UPDATES_SYNC_DESTROY_BOUNDARY", "borrow"),
    ("native_updates_destroy_during_layout_releases_unadopted_font",
     "PN_UPDATES_LAYOUT_DESTROY_BOUNDARY", "font"),
    ("native_updates_close_revokes_request_before_deferred_destroy",
     "PN_UPDATES_CLOSE_BOUNDARY", "borrow"),
    ("native_updates_nested_dpi_during_shared_update_keeps_font",
     "PN_UPDATES_SHARED_DPI_BOUNDARY", "borrow"),
)


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def validate(code: int, stdout: str, stderr: str, name: str,
             marker: str, kind: str, before: bool) -> None:
    require(re.search(r"(?m)^running 1 test\r?$", stdout) and marker in stderr,
            "One selected test must reach its actual native callback boundary")
    if before:
        require(code != 0 and "updates" in stderr.replace("\\", "/"),
                "The original Updates defect was not reproduced")
        if kind == "borrow":
            require("src/win/updates.rs:" in stderr.replace("\\", "/")
                    and "already borrowed" in stderr
                    and "panic in a function that cannot unwind" in stderr,
                    "The original destruction callback did not reproduce its borrow abort")
        elif kind == "font":
            require(code == 101 and "PN_UPDATES_UNADOPTED_FONT_LEAK" in stderr
                    and re.search(r"test result: FAILED\. 0 passed; 1 failed; 0 ignored;", stdout),
                    "The original layout did not reproduce its unadopted font leak")
        else:
            raise ValueError("Unknown original defect")
    else:
        require(code == 0 and "panicked" not in stderr
                and re.search(r"test result: ok\. 1 passed; 0 failed; 0 ignored;", stdout)
                and re.search(r"(?m)^test " + re.escape(name) + r" \.\.\. ok\r?$", stdout),
                "The selected native regression failed on the candidate")
        completion = {
            "PN_UPDATES_SYNC_DESTROY_BOUNDARY": "PN_UPDATES_SYNC_REAP font=0 owner_enabled=1 request_revoked=1",
            "PN_UPDATES_LAYOUT_DESTROY_BOUNDARY": "PN_UPDATES_LAYOUT_REAP new_font=0 old_font=0 owner_enabled=1",
            "PN_UPDATES_CLOSE_BOUNDARY": "PN_UPDATES_CLOSE_REAP font=0 owner_enabled=1 request_revoked=1",
            "PN_UPDATES_SHARED_DPI_BOUNDARY": "PN_UPDATES_SHARED_DPI_REAP font=0 owner_enabled=1",
        }.get(marker)
        require(completion is not None and completion in stderr,
                "The candidate did not report native resource cleanup")
        if marker == "PN_UPDATES_LAYOUT_DESTROY_BOUNDARY":
            require("PN_UPDATES_LAYOUT_DEFERRED_CLOSE font_retained_until_destroy=1" in stderr,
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
    report = dict(schema="pianino.updates-lifetime.native.v1", mode=mode, passed=False,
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
            report["baseline_adapter"] = "identical test module and cfg(test) declaration only"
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
        actual = runtime / "updates-lifetime-tests.exe"
        shutil.copyfile(executable, actual)
        require(sha(actual) == sha(executable), "Retained test executable differs from the build")
        report["executable_sha256"] = sha(actual)
        for short, marker, kind in TESTS:
            name = "win::updates::lifetime_tests::" + short
            started = time.monotonic()
            code, stdout, stderr = execute(
                [str(actual), "--exact", name, "--ignored", "--nocapture", "--test-threads=1"],
                runtime, logs, short, dict(os.environ, RUST_BACKTRACE="0"), 40)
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
        require(all(row["passed"] for row in report["tests"]), "Native Updates expectation failed")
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
