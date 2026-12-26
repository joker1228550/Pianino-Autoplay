#!/usr/bin/env python3
"""Native model-panel lifetime regressions on exact preceding/current code.

The baseline receives only the identical test module and its cfg(test) module
declaration. No production wrapper, model, network, audio or child fixture is
used. A build error or unrelated crash cannot satisfy the expected before arm.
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

BASELINE = "944f51d4fdb05e626276927faf7b96e5b7910b17"
PANEL = "rust/crates/neon/src/win/model_manager.rs"
TEST = "rust/crates/neon/src/win/model_manager/lifetime_tests.rs"
TIMER_MARKER = "PN_MODEL_LIFETIME_THREAD_TIMER_OBSERVED"
TESTS = (
    ("native_destroy_during_model_update_retains_worker_until_callback_returns",
     "PN_MODEL_LIFETIME_DESTROY_BOUNDARY", "abort", True),
    ("native_forced_model_close_keeps_cancel_folder_until_worker_finishes",
     "PN_MODEL_LIFETIME_PENDING_BOUNDARY", "detached", True),
    ("native_model_layout_during_update_preserves_live_font",
     "PN_MODEL_LIFETIME_LAYOUT_BOUNDARY", "borrow", False),
)
AFTER_TESTS = (
    ("retired_model_generation_cannot_cancel_a_replacement_with_the_same_hwnd",
     "PN_MODEL_LIFETIME_GENERATION_BOUNDARY"),
    ("retired_model_cleanup_waits_for_borrow_layout_open_and_outer_drain",
     "PN_MODEL_LIFETIME_GUARDS_BOUNDARY"),
)


def sha(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def git(root: Path, *args: str) -> str:
    return subprocess.check_output(
        ["git", "-C", str(root), *args], text=True, encoding="utf-8"
    ).strip()


def execute(args: list[str], cwd: Path, logs: Path, label: str, env: dict,
            timeout: int) -> tuple[int, str, str]:
    with (logs / (label + ".stdout.log")).open("wb") as out, \
            (logs / (label + ".stderr.log")).open("wb") as err:
        result = subprocess.run(args, cwd=cwd, env=env, stdout=out, stderr=err,
                                timeout=timeout, check=False)
    stdout = (logs / (label + ".stdout.log")).read_text(encoding="utf-8", errors="replace")
    stderr = (logs / (label + ".stderr.log")).read_text(encoding="utf-8", errors="replace")
    return result.returncode, stdout, stderr


def build(root: Path, target: Path, logs: Path, arm: str, name: str, test: bool) -> Path:
    env = dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_NET_OFFLINE="true")
    command = ["cargo", "test" if test else "build", "--frozen", "-p", "pianino-neon",
               "--bin", name, "--message-format=json"]
    if test:
        command.append("--no-run")
    label = arm + "-" + name + ("-test-build" if test else "-build")
    code, stdout, stderr = execute(command, root / "rust", logs, label, env, 900)
    if code:
        raise ValueError(f"{label} did not compile ({code}): {stderr[-4000:]}")
    artifacts = []
    for line in stdout.splitlines():
        obj = json.loads(line)
        if (obj.get("reason") == "compiler-artifact"
                and obj.get("target", {}).get("name") == name
                and obj.get("profile", {}).get("test") is test
                and obj.get("executable")):
            artifacts.append(Path(obj["executable"]))
    if len(artifacts) != 1 or not artifacts[0].is_file():
        raise ValueError(f"{label} did not identify one executable")
    return artifacts[0]


def validate(code: int, stdout: str, stderr: str, name: str,
             marker: str, failure: str, timer: bool, before: bool) -> None:
    if not re.search(r"(?m)^running 1 test\r?$", stdout) or marker not in stderr:
        raise ValueError(f"{name} did not reach its one selected native boundary")
    if before:
        if code == 0:
            raise ValueError(f"{name} unexpectedly passed on the baseline")
        if failure in ("abort", "borrow"):
            if "already borrowed" not in stderr or "model_manager.rs" not in stderr:
                raise ValueError(f"{name} did not reproduce the native RefCell refusal")
        elif (failure != "detached"
              or "pending model worker was detached during native destruction" not in stderr):
            raise ValueError(f"{name} did not reproduce lost worker ownership")
        if failure == "abort":
            if "panic in a function that cannot unwind" not in stderr:
                raise ValueError("Expected destruction-callback abort was not observed")
        elif code != 101 or not re.search(r"test result: FAILED\. 0 passed; 1 failed; 0 ignored;", stdout):
            raise ValueError("Expected one ordinary regression was not observed")
    elif (code != 0 or "panicked" in stderr
          or (timer and TIMER_MARKER not in stderr)
          or not re.search(r"test result: ok\. 1 passed; 0 failed; 0 ignored;", stdout)
          or not re.search(r"(?m)^test " + re.escape(name) + r" \.\.\. ok\r?$", stdout)):
        raise ValueError(f"{name} failed on the candidate")


def prepare_baseline(root: Path, baseline: Path) -> dict:
    git(root, "cat-file", "-e", BASELINE + "^{commit}")
    git(root, "worktree", "add", "--detach", str(baseline), BASELINE)
    path = baseline / PANEL
    original = path.read_text(encoding="utf-8")
    if "mod lifetime_tests;" in original:
        raise ValueError("Baseline already contains the native lifetime adapter")
    adapted = original + "\n#[cfg(test)]\nmod lifetime_tests;\n"
    path.write_text(adapted, encoding="utf-8", newline="\n")
    (baseline / TEST).parent.mkdir(parents=True, exist_ok=True)
    (baseline / TEST).write_bytes((root / TEST).read_bytes())
    if sha(baseline / TEST) != sha(root / TEST):
        raise ValueError("Baseline and candidate tests differ")
    changed = set(git(baseline, "diff", "--name-only").splitlines())
    untracked = set(git(baseline, "ls-files", "--others", "--exclude-standard").splitlines())
    if changed != {PANEL} or untracked != {TEST}:
        raise ValueError("Unexpected baseline source edit")
    return {"commit": BASELINE, "test_sha256": sha(baseline / TEST),
            "original_panel_sha256": hashlib.sha256(original.encode()).hexdigest(),
            "test_adapter_panel_sha256": sha(path),
            "adaptation": "identical test module plus cfg(test) module declaration only"}


def run(root: Path, output: Path) -> dict:
    if sys.platform != "win32":
        raise ValueError("Actual Windows execution is required")
    output.mkdir(parents=True, exist_ok=False)
    logs = output / "logs"
    logs.mkdir()
    baseline = output.parent / (output.name + "-baseline-source")
    report = {"schema": "pianino.model-lifetime.before-after.v1", "passed": False,
              "candidate_commit": git(root, "rev-parse", "HEAD"), "baseline_commit": BASELINE,
              "physical_acceptance": False, "strict_t34_accepted": False, "arms": []}
    try:
        git(root, "diff", "--exit-code", "HEAD", "--", "rust/crates", __file__)
        report["rustc"] = subprocess.check_output(
            ["rustc", "-Vv"], cwd=root / "rust", text=True, encoding="utf-8")
        if not report["rustc"].startswith("rustc 1.88.0 "):
            raise ValueError("The pinned Rust 1.88.0 toolchain is required")
        report["source_sha256"] = {path: sha(root / path) for path in (
            PANEL, TEST, "rust/crates/neon/src/win/model_manager/tests.rs",
            "rust/crates/neon/src/win.rs", "rust/rust-toolchain.toml")}
        report["baseline_adapter"] = prepare_baseline(root, baseline)
        (output / "test.rs").write_bytes((root / TEST).read_bytes())
        for label, source, before in [("before", baseline, True), ("after", root, False)]:
            target = output.parent / (output.name + "-" + label + "-target")
            executable = build(source, target, logs, label, "pianino-neon", True)
            helper = build(source, target, logs, label, "pianino-profile", False)
            runtime = output / (label + "-runtime")
            runtime.mkdir()
            actual = runtime / "native-model-lifetime-tests.exe"
            companion = runtime / "pianino-profile.exe"
            shutil.copyfile(executable, actual)
            shutil.copyfile(helper, companion)
            if sha(actual) != sha(executable) or sha(companion) != sha(helper):
                raise ValueError("Runtime differs from compiled executables")
            arm = {"name": label, "source_commit": git(source, "rev-parse", "HEAD"),
                   "executable_sha256": sha(actual), "helper_sha256": sha(companion), "tests": []}
            report["arms"].append(arm)
            cases = [("lifetime_tests", *case, True) for case in TESTS]
            if not before:
                cases.extend(("tests", short, marker, "current", False, False)
                             for short, marker in AFTER_TESTS)
            for module, short, marker, failure, timer, ignored in cases:
                name = "win::model_manager::" + module + "::" + short
                started = time.monotonic()
                command = [str(actual), "--exact", name, "--nocapture", "--test-threads=1"]
                if ignored:
                    command.append("--ignored")
                code, stdout, stderr = execute(
                    command,
                    runtime, logs, label + "-" + short,
                    dict(os.environ, RUST_BACKTRACE="0"), 40)
                row = {"name": name, "exit_code": code, "elapsed_seconds": time.monotonic() - started,
                       "stdout_sha256": sha(logs / (label + "-" + short + ".stdout.log")),
                       "stderr_sha256": sha(logs / (label + "-" + short + ".stderr.log")), "passed": False}
                arm["tests"].append(row)
                validate(code, stdout, stderr, name, marker, failure, timer, before)
                row["passed"] = True
                row["expected_baseline_failure"] = before
                print(json.dumps(row), flush=True)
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
    args = parser.parse_args()
    print(json.dumps(run(args.root.resolve(), args.output.resolve()), indent=2))
