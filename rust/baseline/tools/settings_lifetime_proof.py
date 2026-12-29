#!/usr/bin/env python3
"""Actual settings callbacks on pinned original and candidate Windows code.

The original gets the identical regression module, cfg(test) entry points,
and a data-only old-text panel entry wrapper. No lifecycle code is backported.
Build errors, missing tests and unrelated native failures are never evidence.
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

BASELINE = "c93ead567b7360d22d45aea4da3d1199ad59de94"
BASE = "rust/crates/neon/src/win/"
PANELS = ("playback_settings", "legacy_timing")
TEST = BASE + "settings_lifetime_tests.rs"
TESTS = (
    ("native_settings_destroy_during_update_keeps_owner_until_reap",
     "PN_SETTINGS_UPDATE_DESTROY_BOUNDARY", "borrow",
     "PN_SETTINGS_UPDATE_REAP font=0 owner_enabled=1 reopen=1"),
    ("native_settings_destroy_during_layout_retains_callback_fonts",
     "PN_SETTINGS_LAYOUT_DESTROY_BOUNDARY", "PN_SETTINGS_FONT_RELEASED_IN_CALLBACK",
     "PN_SETTINGS_LAYOUT_REAP new_font=0 old_font=0 owner_enabled=1"),
    ("native_settings_close_during_layout_waits_for_outer_drain",
     "PN_SETTINGS_LAYOUT_CLOSE_BOUNDARY", "PN_SETTINGS_CLOSE_DRAINED_DURING_LAYOUT",
     "PN_SETTINGS_CLOSE_REAP font_retained_until_destroy=1 owner_enabled=1"),
)


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def validate(code: int, stdout: str, stderr: str, name: str, panel: str,
             marker: str, kind: str, completion: str, before: bool) -> None:
    require(re.search(r"(?m)^running 1 test\r?$", stdout) and marker in stderr,
            "Exactly one selected test must reach its native callback boundary")
    if before:
        require(code != 0, "Original lifecycle defect did not reproduce")
        if kind == "borrow":
            require("src/win/" + panel + ".rs:" in stderr.replace("\\", "/")
                    and "already borrowed" in stderr
                    and "panic in a function that cannot unwind" in stderr,
                    "Original callback must reproduce its actual RefCell abort")
        else:
            require(kind in {case[2] for case in TESTS if case[2] != "borrow"},
                    "Unknown original defect")
            require(code == 101 and kind in stderr
                    and "settings_lifetime_tests.rs:" in stderr.replace("\\", "/")
                    and re.search(r"test result: FAILED\. 0 passed; 1 failed; 0 ignored;", stdout),
                    "Original layout must reproduce its exact native assertion")
    else:
        require(code == 0 and "panicked" not in stderr
                and completion in stderr
                and re.search(r"test result: ok\. 1 passed; 0 failed; 0 ignored;", stdout)
                and re.search(r"(?m)^test " + re.escape(name) + r" \.\.\. ok\r?$", stdout),
                "Candidate did not prove the selected native cleanup")


def entry_suffix(candidate: Path, panel: str) -> bytes:
    source = (candidate / (BASE + panel + ".rs")).read_bytes()
    marker = b"\n#[cfg(test)]\nfn lifetime_open("
    require(source.count(marker) == 1, "Expected one test-only entry suffix")
    return source[source.index(marker):]


def adapt_legacy(source: bytes) -> bytes:
    marker = b"    let expected = editor.semantic_revision();\n"
    head, tail = source.rsplit(marker, 1)
    delimiter = b"\npub(super) fn dialog_message("
    body, remainder = tail.split(delimiter, 1)
    require(body.count(b"path(app.ci)") == 1 and body.count(b"ci: app.ci,") == 1,
            "Pinned old-text panel entry was not recognized")
    body = body.replace(b"path(app.ci)", b"path(ci)", 1).replace(b"ci: app.ci,", b"ci,", 1)
    return head + marker + (
        b"    open_panel(owner, app.ci, rules, expected)\n}\n\n"
        b"fn open_panel(owner: Handle, ci: bool, rules: Rules, expected: EditorRevision) -> Result<(), String> {\n"
    ) + body + delimiter + remainder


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
    report = dict(schema="pianino.settings-lifetime.native.v1", mode=mode, passed=False,
                  baseline_commit=BASELINE, candidate_commit=git(candidate, "rev-parse", "HEAD"),
                  source_commit=git(root, "rev-parse", "HEAD"), tests=[],
                  strict_t34_accepted=False, production_acceptance=False,
                  physical_input=False, physical_audio=False)
    try:
        require(not git(root, "status", "--porcelain", "--untracked-files=no"),
                "Tracked source must start clean")
        regression = (candidate / TEST).read_bytes()
        report["test_sha256"] = hashlib.sha256(regression).hexdigest()
        report["original_panels_sha256"] = {name: sha(root / (BASE + name + ".rs")) for name in PANELS}
        if mode == "baseline":
            require(report["source_commit"] == BASELINE, "Exact original source is required")
            for panel in PANELS:
                path = root / (BASE + panel + ".rs")
                original = path.read_bytes()
                require(b"fn lifetime_open(" not in original, "Original already has native regression entry")
                adapted = adapt_legacy(original) if panel == "legacy_timing" else original
                path.write_bytes(adapted + entry_suffix(candidate, panel))
            (root / TEST).write_bytes(regression)
            require(set(git(root, "diff", "--name-only").splitlines()) == {BASE + p + ".rs" for p in PANELS}
                    and set(git(root, "ls-files", "--others", "--exclude-standard").splitlines()) == {TEST},
                    "Unexpected baseline source edit")
            report["baseline_adapter"] = "identical tests, cfg(test) entries and data-only legacy entry wrapper"
        else:
            require(root == candidate, "Candidate must use its committed test and product source")
        report["rustc"] = subprocess.check_output(["rustc", "-Vv"], cwd=root / "rust", text=True, encoding="utf-8")
        require(report["rustc"].startswith("rustc 1.88.0 "), "Pinned Rust 1.88.0 is required")
        report["source_sha256"] = inventory(root)
        (output / "regression.rs").write_bytes(regression)
        executable = build(root, output.parent / (mode + "-target"), logs, mode, "pianino-neon", True)
        runtime = output / "runtime"
        runtime.mkdir()
        actual = runtime / "settings-lifetime-tests.exe"
        shutil.copyfile(executable, actual)
        require(sha(actual) == sha(executable), "Retained executable differs from the build")
        report["executable_sha256"] = sha(actual)
        for panel in PANELS:
            for short, marker, kind, completion in TESTS:
                name = "win::" + panel + "::lifetime_tests::" + short
                label = panel + "-" + short
                started = time.monotonic()
                code, stdout, stderr = execute(
                    [str(actual), "--exact", name, "--ignored", "--nocapture", "--test-threads=1"],
                    runtime, logs, label, dict(os.environ, RUST_BACKTRACE="0"), 40)
                row = dict(name=name, exit_code=code, seconds=time.monotonic() - started,
                           expected_original_failure=mode == "baseline", passed=False,
                           stdout_sha256=sha(logs / (label + ".stdout.log")),
                           stderr_sha256=sha(logs / (label + ".stderr.log")))
                report["tests"].append(row)
                try:
                    validate(code, stdout, stderr, name, panel, marker, kind, completion, mode == "baseline")
                    row["passed"] = True
                except ValueError as error:
                    row["error"] = str(error)
                print(json.dumps(row), flush=True)
        report["source_unchanged"] = inventory(root) == report["source_sha256"]
        require(report["source_unchanged"], "Native source changed during build or execution")
        require(len(report["tests"]) == 6 and all(row["passed"] for row in report["tests"]),
                "Native settings expectations failed")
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
