#!/usr/bin/env python3
"""Retain exact local C38 integration inputs and unedited command output."""
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[3]
OUT = Path(__file__).resolve().parent / "evidence"
sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
from completion_lifetime_proof import inventory


def main():
    out = OUT / "final-local-checks"
    out.mkdir(parents=True, exist_ok=False)
    env = dict(os.environ)
    toolchain = Path("/workspace/scratch/82545c7c91d1/toolchain")
    env.update(
        PATH=str(toolchain / "rustup/toolchains/1.88.0-x86_64-unknown-linux-gnu/bin")
             + os.pathsep + env["PATH"],
        CARGO_HOME=str(toolchain / "cargo"),
        RUSTUP_HOME=str(toolchain / "rustup"),
        CARGO_TARGET_DIR="/workspace/scratch/82545c7c91d1/target-integration",
        CARGO_INCREMENTAL="0",
        CARGO_BUILD_JOBS="2",
        CARGO_TERM_COLOR="never",
        PYTHONDONTWRITEBYTECODE="1",
    )
    report = dict(
        schema="pianino.c38.local-integration.v1",
        started_utc=datetime.now(timezone.utc).isoformat(),
        source_commit=subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        source_sha256=inventory(ROOT),
        runner_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        checks=[], passed=False, windows_execution=False,
        physical_audio=False, physical_input=False,
        strict_t34_accepted=False, release_accepted=False,
    )
    commands = (
        ("fmt", ["cargo", "fmt", "--all", "--", "--check"]),
        ("workspace-linux", ["cargo", "test", "--workspace", "--offline", "--locked"]),
        ("clippy-linux", ["cargo", "clippy", "--workspace", "--all-targets",
                          "--offline", "--locked", "--", "-D", "warnings"]),
        ("clippy-msvc", ["cargo", "clippy", "--workspace", "--all-targets",
                         "--offline", "--locked", "--target", "x86_64-pc-windows-msvc",
                         "--", "-D", "warnings"]),
        ("reader-controls", [sys.executable, "-B", "-m", "unittest", "discover",
                             "-s", "baseline/tools", "-p", "test_completion_lifetime_proof.py", "-v"]),
    )
    try:
        for label, command in commands:
            path = out / (label + ".log")
            started = time.monotonic()
            with path.open("wb") as log:
                run = subprocess.run(command, cwd=ROOT / "rust", env=env,
                                     stdout=log, stderr=subprocess.STDOUT, timeout=1200)
            data = path.read_bytes()
            row = dict(name=label, command=command, exit_code=run.returncode,
                       seconds=time.monotonic() - started, log=str(path.relative_to(OUT)),
                       log_sha256=hashlib.sha256(data).hexdigest())
            counts = re.findall(rb"test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored;", data)
            if counts:
                row["test_counts"] = dict(zip(("passed", "failed", "ignored"),
                    (sum(int(c[n]) for c in counts) for n in range(3))))
            report["checks"].append(row)
            print(json.dumps(row), flush=True)
            if run.returncode:
                raise RuntimeError(label + " failed; original log retained")
        report["source_unchanged"] = report["source_sha256"] == inventory(ROOT)
        if not report["source_unchanged"]:
            raise RuntimeError("Source changed during combined validation")
        report["passed"] = True
    finally:
        report["finished_utc"] = datetime.now(timezone.utc).isoformat()
        (OUT / "combined-final-local-validation.json").write_text(
            json.dumps(report, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
