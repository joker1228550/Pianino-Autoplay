#!/usr/bin/env python3
"""Native audio-panel regressions on exact old and current Windows code.

The old source gets only the identical test module and a test-entry wrapper
which passes the same `ci` value formerly read from App. A build failure or
an unrelated crash is not an expected before result. No audio/model is used.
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

BASELINE = "934dd23f07d90e4fc9f4ef4d8bef770670bcd4bb"
PANEL = "rust/crates/neon/src/win/audio_diagnostics.rs"
TEST = "rust/crates/neon/src/win/audio_diagnostics/lifetime_tests.rs"
TESTS = (
    ("native_destroy_during_audio_update_reaps_only_after_callback",
     "PN_AUDIO_LIFETIME_DESTROY_BOUNDARY", "audio_diagnostics.rs", True),
    ("native_audio_layout_during_update_does_not_reborrow_or_replace_font",
     "PN_AUDIO_LIFETIME_LAYOUT_BOUNDARY", "view.rs", False),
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
             marker: str, path: str, abort: bool, before: bool) -> None:
    if not re.search(r"(?m)^running 1 test\r?$", stdout) or marker not in stderr:
        raise ValueError(f"{name} did not reach its one selected native boundary")
    if before:
        if code == 0 or "already borrowed" not in stderr or path not in stderr:
            raise ValueError(f"{name} did not reproduce the native RefCell refusal")
        if abort:
            if "panic in a function that cannot unwind" not in stderr:
                raise ValueError("Expected destruction-callback abort was not observed")
        elif code != 101 or not re.search(r"test result: FAILED\. 0 passed; 1 failed; 0 ignored;", stdout):
            raise ValueError("Expected one ordinary layout regression was not observed")
    elif (code != 0 or "panicked" in stderr
          or not re.search(r"test result: ok\. 1 passed; 0 failed; 0 ignored;", stdout)
          or not re.search(r"(?m)^test " + re.escape(name) + r" \.\.\. ok\r?$", stdout)):
        raise ValueError(f"{name} failed on the candidate")


def prepare_baseline(root: Path, baseline: Path) -> dict:
    git(root, "cat-file", "-e", BASELINE + "^{commit}")
    git(root, "worktree", "add", "--detach", str(baseline), BASELINE)
    path = baseline / PANEL
    original = path.read_text(encoding="utf-8")
    signature = "pub(super) fn open(owner: Handle, app: &mut App) -> Result<(), String> {"
    if original.count(signature) != 1 or original.count("ci: app.ci,") != 1:
        raise ValueError("Unrecognized baseline audio panel entry")
    adapted = original.replace(signature,
        signature + "\n    open_panel(owner, app.ci)\n}\n\n"
        "fn open_panel(owner: Handle, ci: bool) -> Result<(), String> {", 1)
    adapted = adapted.replace("ci: app.ci,", "ci,", 1)
    adapted += "\n#[cfg(test)]\nmod lifetime_tests;\n"
    path.write_text(adapted, encoding="utf-8", newline="\n")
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
            "adaptation": "identical test module; App.ci passed through a function wrapper"}


def run(root: Path, output: Path) -> dict:
    if sys.platform != "win32":
        raise ValueError("Actual Windows execution is required")
    output.mkdir(parents=True, exist_ok=False)
    logs = output / "logs"
    logs.mkdir()
    baseline = output.parent / (output.name + "-baseline-source")
    report = {"schema": "pianino.audio-lifetime.before-after.v1", "passed": False,
              "candidate_commit": git(root, "rev-parse", "HEAD"), "baseline_commit": BASELINE,
              "physical_acceptance": False, "strict_t34_accepted": False, "arms": []}
    try:
        git(root, "diff", "--exit-code", "HEAD", "--", "rust/crates", __file__)
        report["rustc"] = subprocess.check_output(
            ["rustc", "-Vv"], cwd=root / "rust", text=True, encoding="utf-8")
        if not report["rustc"].startswith("rustc 1.88.0 "):
            raise ValueError("The pinned Rust 1.88.0 toolchain is required")
        report["source_sha256"] = {path: sha(root / path) for path in (
            PANEL, TEST, "rust/crates/neon/src/win/audio_diagnostics/view.rs",
            "rust/crates/neon/src/win.rs", "rust/rust-toolchain.toml")}
        report["baseline_adapter"] = prepare_baseline(root, baseline)
        (output / "test.rs").write_bytes((root / TEST).read_bytes())
        for label, source, before in [("before", baseline, True), ("after", root, False)]:
            target = output.parent / (output.name + "-" + label + "-target")
            executable = build(source, target, logs, label, "pianino-neon", True)
            helper = build(source, target, logs, label, "pianino-profile", False)
            runtime = output / (label + "-runtime")
            runtime.mkdir()
            actual = runtime / "native-audio-lifetime-tests.exe"
            companion = runtime / "pianino-profile.exe"
            shutil.copyfile(executable, actual)
            shutil.copyfile(helper, companion)
            if sha(actual) != sha(executable) or sha(companion) != sha(helper):
                raise ValueError("Runtime differs from compiled executables")
            arm = {"name": label, "source_commit": git(source, "rev-parse", "HEAD"),
                   "executable_sha256": sha(actual), "helper_sha256": sha(companion), "tests": []}
            report["arms"].append(arm)
            for short, marker, path, abort in TESTS:
                name = "win::audio_diagnostics::lifetime_tests::" + short
                started = time.monotonic()
                code, stdout, stderr = execute(
                    [str(actual), "--exact", name, "--ignored", "--nocapture", "--test-threads=1"],
                    runtime, logs, label + "-" + short,
                    dict(os.environ, RUST_BACKTRACE="0"), 40)
                row = {"name": name, "exit_code": code, "elapsed_seconds": time.monotonic() - started,
                       "stdout_sha256": sha(logs / (label + "-" + short + ".stdout.log")),
                       "stderr_sha256": sha(logs / (label + "-" + short + ".stderr.log")), "passed": False}
                arm["tests"].append(row)
                validate(code, stdout, stderr, name, marker, path, abort, before)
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
