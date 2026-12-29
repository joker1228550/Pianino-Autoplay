#!/usr/bin/env python3
"""Run required combined checks and retain exact source plus original output."""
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
from product_integrity_proof import inventory


def main():
    out = OUT / "local-checks"
    out.mkdir(parents=True, exist_ok=False)
    toolchain = Path("/workspace/scratch/82545c7c91d1/toolchain")
    env = dict(os.environ,
               PATH=str(toolchain / "rustup/toolchains/1.88.0-x86_64-unknown-linux-gnu/bin")
                    + os.pathsep + os.environ["PATH"],
               CARGO_HOME=str(toolchain / "cargo"), RUSTUP_HOME=str(toolchain / "rustup"),
               CARGO_TARGET_DIR="/tmp/pianino-c40-build/integration",
               CARGO_BUILD_JOBS="2", CARGO_INCREMENTAL="0", CARGO_TERM_COLOR="never",
               CARGO_PROFILE_DEV_DEBUG="0", CARGO_PROFILE_TEST_DEBUG="0",
               PYTHONDONTWRITEBYTECODE="1")
    report = dict(schema="pianino.c40.local-integration.v1", passed=False,
                  started_utc=datetime.now(timezone.utc).isoformat(),
                  local_commit=subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
                  local_tree=subprocess.check_output(["git", "rev-parse", "HEAD^{tree}"], cwd=ROOT, text=True).strip(),
                  source_sha256=inventory(ROOT), checks=[], windows_execution=False,
                  physical_input=False, physical_audio=False, strict_t34_accepted=False,
                  full_acceptance=False)
    commands = (
        ("fmt", ["cargo", "fmt", "--all", "--", "--check"]),
        ("workspace-linux", ["cargo", "test", "--workspace", "--offline", "--locked"]),
        ("clippy-linux", ["cargo", "clippy", "--workspace", "--all-targets", "--offline", "--locked", "--", "-D", "warnings"]),
        ("clippy-msvc", ["cargo", "clippy", "--workspace", "--all-targets", "--offline", "--locked",
                         "--target", "x86_64-pc-windows-msvc", "--", "-D", "warnings"]),
        ("product-reader", [sys.executable, "-B", "-m", "unittest", "discover", "-s", "baseline/tools", "-p", "test_product_integrity_proof.py", "-v"]),
        ("completion-reader", [sys.executable, "-B", "-m", "unittest", "discover", "-s", "baseline/tools", "-p", "test_completion_lifetime_proof.py", "-v"]),
        ("provided-input", [sys.executable, "-B", "-m", "unittest", "discover", "-s", "baseline/tools", "-p", "test_provided_stock_input.py", "-v"]),
        ("ci-inputs", [sys.executable, "-B", "../.github/scripts/test_ci_source_inputs.py", "-v"]),
    )
    try:
        for name, command in commands:
            path = out / (name + ".log")
            start = time.monotonic()
            with path.open("wb") as stream:
                done = subprocess.run(command, cwd=ROOT / "rust", env=env,
                                      stdout=stream, stderr=subprocess.STDOUT, timeout=1200)
            data = path.read_bytes()
            row = dict(name=name, command=command, exit_code=done.returncode,
                       seconds=time.monotonic() - start, log=str(path.relative_to(OUT)),
                       log_sha256=hashlib.sha256(data).hexdigest())
            counts = re.findall(rb"test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored;", data)
            if counts:
                row["test_counts"] = dict(zip(("passed", "failed", "ignored"),
                    (sum(int(c[n]) for c in counts) for n in range(3))))
            report["checks"].append(row)
            print(json.dumps(row), flush=True)
            if done.returncode:
                raise RuntimeError(name + " failed; original log retained")
        report["source_unchanged"] = report["source_sha256"] == inventory(ROOT)
        if not report["source_unchanged"]:
            raise RuntimeError("Sources changed during combined validation")
        report["passed"] = True
    finally:
        report["finished_utc"] = datetime.now(timezone.utc).isoformat()
        (OUT / "combined-local-validation.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
