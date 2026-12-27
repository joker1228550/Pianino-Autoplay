"""Run the same real Win32 destruction regression on original and fixed code.

The original checkout receives only the regression module and its declarations.
No music, external corpus, profile, audio device or game input is used.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

BASELINE = "e44829e1abf58bee9dbde87fc799fb0837ee714b"
PANELS = ("keyboard_timing_settings", "midi_import_settings", "preparation_settings")
TEST = "forced_native_destruction_during_borrow_releases_font_and_reopens"
DECLARATION = '\n#[cfg(test)]\nmod lifetime_regression {\n    include!("settings_lifetime_regression.rs");\n}\n'


def need(condition, message):
    if not condition:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def git(root, *args):
    return subprocess.check_output(["git", "-C", str(root), *args], text=True).strip()


def run(root, output, mode):
    need(sys.platform == "win32", "Real Windows is required")
    output.mkdir(parents=True, exist_ok=False)
    revision = git(root, "rev-parse", "HEAD")
    need(not git(root, "status", "--porcelain", "--untracked-files=no"),
         "Tracked source must start clean")
    candidate = Path(__file__).resolve().parents[2]
    source = candidate / "rust/crates/neon/src/win/settings_lifetime_regression.rs"
    regression = source.read_bytes()
    runtime = {}
    for panel in PANELS:
        name = f"rust/crates/neon/src/win/{panel}.rs"
        data = (root / name).read_bytes()
        runtime[name] = dict(bytes=len(data), sha256=sha(data))
        if mode == "baseline":
            need(revision == BASELINE and b"mod lifetime_regression" not in data,
                 "Baseline must be the exact original source without the new tests")
            (root / name).write_bytes(data + DECLARATION.encode())
            need((root / name).read_bytes() == data + DECLARATION.encode(),
                 "Baseline runtime changed")
    if mode == "baseline":
        (root / "rust/crates/neon/src/win/settings_lifetime_regression.rs").write_bytes(regression)
    environment = dict(os.environ, CARGO_PROFILE_DEV_DEBUG="0", CARGO_PROFILE_TEST_DEBUG="0",
                       CARGO_INCREMENTAL="0", RUST_BACKTRACE="1")
    build = subprocess.run(
        ["cargo", "test", "--frozen", "-p", "pianino-neon", "--bin", "pianino-neon",
         "--no-run", "--message-format=json"],
        cwd=root / "rust", env=environment, text=True, encoding="utf-8", errors="replace",
        capture_output=True, timeout=900, check=False)
    (output / "build.jsonl").write_text(build.stdout, encoding="utf-8")
    (output / "build.stderr.txt").write_text(build.stderr, encoding="utf-8")
    need(build.returncode == 0, "Native regression executable did not build: " + build.stderr[-4000:])
    executables = []
    for line in build.stdout.splitlines():
        row = json.loads(line)
        if row.get("reason") == "compiler-artifact" and row.get("executable") \
                and row.get("target", {}).get("name") == "pianino-neon" \
                and row.get("profile", {}).get("test") is True:
            executables.append(Path(row["executable"]))
    need(len(executables) == 1, "One exact native test executable is required")
    executable = executables[0]
    results = []
    for panel in PANELS:
        name = f"win::{panel}::lifetime_regression::{TEST}"
        result = subprocess.run(
            [str(executable), "--exact", name, "--nocapture", "--test-threads=1"],
            cwd=root / "rust", env=environment, text=True, encoding="utf-8", errors="replace",
            capture_output=True, timeout=90, check=False)
        log = result.stdout + result.stderr
        filename = panel + ".log"
        (output / filename).write_text(log, encoding="utf-8")
        if mode == "baseline":
            confirmed = result.returncode != 0 and "BorrowMutError" in log \
                and ("cannot unwind" in log or "non-unwinding panic" in log)
        else:
            confirmed = result.returncode == 0 and "1 passed; 0 failed" in log and name in log
        results.append(dict(panel=panel, test=name, exit_code=result.returncode,
                            confirmed=confirmed, log=filename, log_sha256=sha(log.encode())))
        print(f"{mode} {panel}: exit={result.returncode}, confirmed={confirmed}", flush=True)
    report = dict(schema="pianino.modeless-settings-lifetime.v1", mode=mode,
                  source_commit=revision, baseline_commit=BASELINE,
                  regression_sha256=sha(regression), runtime_before_test_injection=runtime,
                  executable_sha256=sha(executable.read_bytes()), results=results,
                  passed=all(row["confirmed"] for row in results),
                  baseline_test_injection_only=True if mode == "baseline" else None,
                  full_T34_accepted=False, physical_input=False, physical_audio=False)
    (output / "result.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n",
                                         encoding="utf-8")
    need(report["passed"], "Native lifetime regression did not meet its original/fixed expectation")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("baseline", "candidate"))
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    run(args.root.resolve(strict=True), args.output.absolute(), args.mode)
