#!/usr/bin/env python3
"""Prove real options keyboard failures before changing production behavior.

Baseline production receives only the identical native test module and its
cfg(test) declaration. --before-only records expected failures without claiming
that the candidate was fixed. Full mode subsequently requires every case pass.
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

BASELINE = "944f51d4fdb05e626276927faf7b96e5b7910b17"
PANEL = "rust/crates/neon/src/win/recognition/options.rs"
TEST = "rust/crates/neon/src/win/recognition/options/lifetime_tests.rs"
SHARED = "rust/baseline/tools/autonomous_audio_lifetime.py"
TESTS = (
    ("native_options_escape_uses_dialog_translation_without_borrow_abort",
     "PN_OPTIONS_KEYBOARD_ESCAPE_BOUNDARY", "keyboard"),
    ("native_options_enter_returns_validation_and_cancel_button_remains_usable",
     "PN_OPTIONS_KEYBOARD_ENTER_BOUNDARY", "keyboard"),
    ("native_options_close_during_paint_defers_font_release_until_borrow_ends",
     "PN_OPTIONS_LIFETIME_CLOSE_BOUNDARY", "close"),
    ("native_options_dpi_during_paint_preserves_font_until_outer_dispatch",
     "PN_OPTIONS_LIFETIME_DPI_BOUNDARY", "dpi"),
)
AFTER_TESTS = (
    ("native_apply_and_keyboard_preserve_cancelled_and_captured_settings",
     "PN_OPTIONS_APPLY_CANCEL_BOUNDARY"),
)


def settings_readback(stderr: str) -> list[dict]:
    return [{"future_threads": int(future), "captured_threads": int(captured)}
            for future, captured in re.findall(
                r"(?m)^PN_OPTIONS_SETTINGS_READBACK future=(\d+) captured=(\d+)\r?$", stderr)]


def validate(code: int, stdout: str, stderr: str, name: str,
             marker: str, failure: str, before: bool) -> None:
    if not re.search(r"(?m)^running 1 test\r?$", stdout) or marker not in stderr:
        raise ValueError(f"{name} did not reach its one selected native boundary")
    if before:
        if (code == 0 or "already borrowed" not in stderr
                or "panic in a function that cannot unwind" not in stderr):
            raise ValueError(f"{name} did not reproduce the native dialog borrow abort")
        normalized = stderr.replace("\\", "/")
        if failure == "keyboard":
            if "options.rs:262:37" not in normalized or "IsDialogMessageW" not in stderr:
                raise ValueError("Ordinary dialog keyboard callback failure was not established")
        elif failure == "close":
            # The first isolated run was retained as FAIL because RefCell::take
            # reports its tracked call site inside core, not options.rs. Bind
            # this distinct failure to the observed pinned-toolchain site and
            # real destruction stack; never relax the keyboard checks.
            if "library/core/src/cell.rs:1284:14" not in normalized or "NtUserDestroyWindow" not in stderr:
                raise ValueError("Deferred-editor destruction failure was not established")
        elif failure == "dpi":
            if "options.rs" not in normalized or "SendMessageW" not in stderr:
                raise ValueError("Nested native DPI callback failure was not established")
        else:
            raise ValueError("Unknown expected baseline failure")
    elif (code != 0 or "panicked" in stderr
          or not re.search(r"test result: ok\. 1 passed; 0 failed; 0 ignored;", stdout)
          or not re.search(r"(?m)^test " + re.escape(name) + r" \.\.\. ok\r?$", stdout)):
        raise ValueError(f"{name} failed on the candidate")
    elif failure == "current":
        expected = [{"future_threads": future, "captured_threads": 1} for future in (2, 2, 2, 5)]
        if "PN_OPTIONS_QUEUED_DPI_OBSERVED" not in stderr or settings_readback(stderr) != expected:
            raise ValueError("Queued DPI or retained settings were not observed on the candidate")


def prepare_baseline(root: Path, baseline: Path) -> dict:
    git(root, "cat-file", "-e", BASELINE + "^{commit}")
    git(root, "worktree", "add", "--detach", str(baseline), BASELINE)
    path = baseline / PANEL
    original = path.read_text(encoding="utf-8")
    if "mod lifetime_tests;" in original:
        raise ValueError("Baseline already contains the native lifetime adapter")
    path.write_text(original + "\n#[cfg(test)]\nmod lifetime_tests;\n",
                    encoding="utf-8", newline="\n")
    (baseline / TEST).parent.mkdir(parents=True, exist_ok=True)
    (baseline / TEST).write_bytes((root / TEST).read_bytes())
    if sha(baseline / TEST) != sha(root / TEST):
        raise ValueError("Baseline and candidate tests differ")
    changed = set(git(baseline, "diff", "--name-only").splitlines())
    untracked = set(git(baseline, "ls-files", "--others", "--exclude-standard").splitlines())
    if changed != {PANEL} or untracked != {TEST}:
        raise ValueError("Unexpected baseline production edit")
    return {"commit": BASELINE, "test_sha256": sha(baseline / TEST),
            "original_panel_sha256": hashlib.sha256(original.encode()).hexdigest(),
            "test_adapter_panel_sha256": sha(path),
            "adaptation": "identical test module plus cfg(test) module declaration only"}


def run(root: Path, output: Path, before_only: bool = False) -> dict:
    if sys.platform != "win32":
        raise ValueError("Actual Windows execution is required")
    output.mkdir(parents=True, exist_ok=False)
    logs = output / "logs"
    logs.mkdir()
    baseline = output.parent / (output.name + "-baseline-source")
    report = {"schema": "pianino.recognition-options-lifetime.v1", "passed": False,
              "phase": "before-only" if before_only else "before-and-after",
              "before_proven": False, "candidate_passed": False,
              "candidate_commit": git(root, "rev-parse", "HEAD"), "baseline_commit": BASELINE,
              "physical_acceptance": False, "strict_t34_accepted": False, "arms": []}
    try:
        git(root, "diff", "--exit-code", "HEAD", "--", "rust/crates", SHARED, __file__)
        report["rustc"] = subprocess.check_output(
            ["rustc", "-Vv"], cwd=root / "rust", text=True, encoding="utf-8")
        if not report["rustc"].startswith("rustc 1.88.0 "):
            raise ValueError("The pinned Rust 1.88.0 toolchain is required")
        report["source_sha256"] = {path: sha(root / path) for path in (
            PANEL, TEST, "rust/crates/neon/src/win/recognition/options/native_tests.rs",
            SHARED, "rust/crates/neon/src/win/recognition.rs",
            "rust/rust-toolchain.toml")}
        report["baseline_adapter"] = prepare_baseline(root, baseline)
        (output / "test.rs").write_bytes((root / TEST).read_bytes())
        arms = [("before", baseline, True)]
        if not before_only:
            arms.append(("after", root, False))
        for label, source, before in arms:
            target = output.parent / (output.name + "-" + label + "-target")
            executable = build(source, target, logs, label, "pianino-neon", True)
            runtime = output / (label + "-runtime")
            runtime.mkdir()
            actual = runtime / "native-options-lifetime-tests.exe"
            shutil.copyfile(executable, actual)
            if sha(actual) != sha(executable):
                raise ValueError("Runtime differs from compiled executable")
            arm = {"name": label, "source_commit": git(source, "rev-parse", "HEAD"),
                   "executable_sha256": sha(actual), "tests": []}
            report["arms"].append(arm)
            cases = [("lifetime_tests", *case) for case in TESTS]
            if not before:
                cases.extend(("native_tests", short, marker, "current")
                             for short, marker in AFTER_TESTS)
            for module, short, marker, failure in cases:
                name = "win::recognition::options::" + module + "::" + short
                started = time.monotonic()
                code, stdout, stderr = execute(
                    [str(actual), "--exact", name, "--ignored", "--nocapture", "--test-threads=1"],
                    runtime, logs, label + "-" + short,
                    dict(os.environ, RUST_BACKTRACE="0"), 40)
                row = {"name": name, "exit_code": code, "elapsed_seconds": time.monotonic() - started,
                       "stdout_sha256": sha(logs / (label + "-" + short + ".stdout.log")),
                       "stderr_sha256": sha(logs / (label + "-" + short + ".stderr.log")), "passed": False}
                arm["tests"].append(row)
                validate(code, stdout, stderr, name, marker, failure, before)
                row["passed"] = True
                row["expected_baseline_failure"] = before
                row["expected_failure_kind"] = failure if before else None
                if not before and failure == "current":
                    row["queued_dpi_observed"] = True
                    row["settings_readback"] = settings_readback(stderr)
                print(json.dumps(row), flush=True)
            if before:
                report["before_proven"] = True
            else:
                report["candidate_passed"] = True
        report["passed"] = True
    except Exception as error:
        report["error"] = str(error)
        raise
    finally:
        (output / "result.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--before-only", action="store_true")
    args = parser.parse_args()
    print(json.dumps(run(args.root.resolve(), args.output.resolve(), args.before_only), indent=2))
