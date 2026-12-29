#!/usr/bin/env python3
"""Compare real Transfer callbacks on exact C36 before and candidate source.

The original receives identical native tests, a cfg(test) no-op drain, and a
data-only open_panel entry extraction. No original callback, worker completion,
layout, publication or destruction behavior changes. Missing tests, build
failures and unrelated aborts do not count as reproduced lifecycle defects.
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

BASELINE = "592ae95f4bebbfe1adc0f839d6c4d30acbabe2f3"
PANEL = "rust/crates/neon/src/win/catalog/transfer.rs"
TEST = "rust/crates/neon/src/win/catalog/transfer/lifetime_tests.rs"
DECLARATION = b"\n#[cfg(test)]\nmod lifetime_tests;\n#[cfg(test)]\nfn drain() {}\n"
TESTS = (
    ("native_transfer_destroy_during_command_retains_borrowed_panel",
     "PN_TRANSFER_COMMAND_DESTROY_BOUNDARY", "borrow",
     "PN_TRANSFER_COMMAND_REAP font=0 work_cancelled=1 owner_enabled=1 reopen=1 shutdown=1 nested_cancel=1"),
    ("native_transfer_destroy_during_timer_retains_completed_result",
     "PN_TRANSFER_TIMER_DESTROY_BOUNDARY", "borrow",
     "PN_TRANSFER_TIMER_REAP font=0 completed_worker=1 owner_enabled=1"),
    ("native_transfer_destroy_during_layout_retains_both_fonts",
     "PN_TRANSFER_LAYOUT_DESTROY_BOUNDARY", "PN_TRANSFER_OLD_FONT_RELEASED_IN_CALLBACK",
     "PN_TRANSFER_LAYOUT_REAP new_font=0 old_font=0 owner_enabled=1 deferred_close=1 owner_destroyed=1"),
)


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def validate(code: int, stdout: str, stderr: str, name: str, marker: str,
             kind: str, completion: str, before: bool) -> None:
    require(re.search(r"(?m)^running 1 test\r?$", stdout) and stderr.count(marker) == 1,
            "Exactly one selected test must reach its actual native boundary once")
    if before:
        require(code != 0 and completion not in stderr,
                "Original lifecycle defect did not reproduce")
        if kind == "borrow":
            require("src/win/catalog/transfer.rs:" in stderr.replace("\\", "/")
                    and "already borrowed" in stderr
                    and "panic in a function that cannot unwind" in stderr,
                    "Original command/timer must reproduce the actual Transfer RefCell abort")
        else:
            require(kind == "PN_TRANSFER_OLD_FONT_RELEASED_IN_CALLBACK",
                    "Unknown original defect")
            require(code == 101 and kind in stderr
                    and "catalog/transfer/lifetime_tests.rs:" in stderr.replace("\\", "/")
                    and re.search(r"test result: FAILED\. 0 passed; 1 failed; 0 ignored;", stdout),
                    "Original layout must reproduce its exact native GDI assertion")
    else:
        if marker == "PN_TRANSFER_COMMAND_DESTROY_BOUNDARY":
            require(stderr.count("PN_TRANSFER_COMMAND_CANCEL_BOUNDARY") == 1,
                    "Candidate must reach the nested Cancel callback")
        require(code == 0 and "panicked" not in stderr
                and stderr.count(completion) == 1
                and re.search(r"test result: ok\. 1 passed; 0 failed; 0 ignored;", stdout)
                and re.search(r"(?m)^test " + re.escape(name) + r" \.\.\. ok\r?$", stdout),
                "Candidate did not prove the selected native cleanup")


def adapt_entry(source: bytes) -> bytes:
    """Extract only the existing detached-data construction entry, byte for byte."""
    marker = b"    let work = Work::spawn(source.clone(), target)?;\n"
    delimiter = b"\npub(in crate::win) fn dialog_message("
    require(source.count(marker) == 1 and source.count(delimiter) == 1
            and b"fn open_panel(" not in source and b"mod lifetime_tests;" not in source,
            "Pinned original Transfer entry was not recognized")
    head, tail = source.split(marker, 1)
    body, remainder = tail.split(delimiter, 1)
    require(body.count(b"ci: app.ci,") == 1 and body.count(b"work: Some(work),") == 1,
            "Original Transfer entry does not have exact detached inputs")
    body = body.replace(b"ci: app.ci,", b"ci,", 1).replace(b"work: Some(work),", b"work,", 1)
    wrapper = (
        b"    open_panel(owner, app.ci, source, Some(work))\n}\n\n"
        b"fn open_panel(\n    owner: Handle,\n    ci: bool,\n"
        b"    source: material::TransferSource,\n    work: Option<Work>,\n"
        b") -> Result<(), String> {\n"
    )
    return head + marker + wrapper + body + delimiter + remainder + DECLARATION


def inventory(root: Path) -> dict:
    paths = git(root, "ls-files", "--", "rust/crates", "rust/vendor",
                "rust/.cargo", "rust/Cargo.toml", "rust/Cargo.lock",
                "rust/rust-toolchain.toml").splitlines()
    return {path: sha(root / path) for path in sorted(set(
        [p for p in paths if p.endswith((".rs", ".toml", ".lock"))] + [TEST]))}


def run(root: Path, output: Path, mode: str) -> dict:
    require(sys.platform == "win32", "Actual Windows execution is required")
    require(mode in ("baseline", "candidate"), "Unknown proof mode")
    output.mkdir(parents=True, exist_ok=False)
    logs = output / "logs"
    logs.mkdir()
    candidate = Path(__file__).resolve().parents[3]
    report = dict(schema="pianino.transfer-lifetime.native.v1", mode=mode, passed=False,
                  baseline_commit=BASELINE, candidate_commit=git(candidate, "rev-parse", "HEAD"),
                  source_commit=git(root, "rev-parse", "HEAD"), tests=[],
                  runner_sha256=sha(Path(__file__).resolve()),
                  strict_t34_accepted=False, production_acceptance=False,
                  catalog_publication=False, modeless_owner=True,
                  physical_input=False, physical_audio=False)
    try:
        require(not git(root, "status", "--porcelain", "--untracked-files=no"),
                "Tracked source must start clean")
        regression = (candidate / TEST).read_bytes()
        original = (root / PANEL).read_bytes()
        report["test_sha256"] = hashlib.sha256(regression).hexdigest()
        report["original_panel_sha256"] = hashlib.sha256(original).hexdigest()
        (output / "original-panel.rs").write_bytes(original)
        if mode == "baseline":
            require(report["source_commit"] == BASELINE, "Exact public C36 original is required")
            adapted = adapt_entry(original)
            (root / PANEL).write_bytes(adapted)
            (root / TEST).parent.mkdir(parents=True, exist_ok=True)
            (root / TEST).write_bytes(regression)
            require((root / PANEL).read_bytes() == adapted and (root / TEST).read_bytes() == regression,
                    "Baseline adapter does not match the exact data-only transformation")
            require(set(git(root, "diff", "--name-only").splitlines()) == {PANEL}
                    and set(git(root, "ls-files", "--others", "--exclude-standard").splitlines()) == {TEST},
                    "Unexpected baseline source edit")
            report["baseline_adapter"] = "identical native corpus, cfg(test) no-op drain, data-only open_panel extraction"
            report["adapted_panel_sha256"] = hashlib.sha256(adapted).hexdigest()
        else:
            require(root == candidate and (root / TEST).read_bytes() == regression,
                    "Candidate must use its committed tests and product source")
        report["rustc"] = subprocess.check_output(
            ["rustc", "-Vv"], cwd=root / "rust", text=True, encoding="utf-8")
        require(report["rustc"].startswith("rustc 1.88.0 "), "Pinned Rust 1.88.0 is required")
        report["source_sha256"] = inventory(root)
        (output / "regression.rs").write_bytes(regression)
        (output / "panel.rs").write_bytes((root / PANEL).read_bytes())
        executable = build(root, output.parent / (mode + "-target"), logs, mode, "pianino-neon", True)
        runtime = output / "runtime"
        runtime.mkdir()
        actual = runtime / "transfer-lifetime-tests.exe"
        shutil.copyfile(executable, actual)
        require(sha(actual) == sha(executable), "Retained executable differs from the build")
        report["executable_sha256"] = sha(actual)
        for short, marker, kind, completion in TESTS:
            name = "win::catalog::transfer::lifetime_tests::" + short
            started = time.monotonic()
            code, stdout, stderr = execute(
                [str(actual), "--exact", name, "--ignored", "--nocapture", "--test-threads=1"],
                runtime, logs, short, dict(os.environ, RUST_BACKTRACE="0"), 40)
            row = dict(name=name, exit_code=code, seconds=time.monotonic() - started,
                       expected_original_failure=mode == "baseline", passed=False,
                       stdout_sha256=sha(logs / (short + ".stdout.log")),
                       stderr_sha256=sha(logs / (short + ".stderr.log")))
            report["tests"].append(row)
            try:
                validate(code, stdout, stderr, name, marker, kind, completion, mode == "baseline")
                row["passed"] = True
            except ValueError as error:
                row["error"] = str(error)
            print(json.dumps(row), flush=True)
        report["source_unchanged"] = inventory(root) == report["source_sha256"]
        require(report["source_unchanged"], "Native source changed during build or execution")
        require(len(report["tests"]) == 3 and all(row["passed"] for row in report["tests"]),
                "Native Transfer expectations failed")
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
