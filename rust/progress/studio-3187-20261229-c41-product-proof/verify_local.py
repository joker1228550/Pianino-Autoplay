#!/usr/bin/env python3
"""Bind the C41 proof inputs and retain the requested checks' original output."""
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[3]
OUT = Path(__file__).resolve().parent / "evidence"
sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
from product_integrity_proof import CASES, DRIVERS, MODULES, inventory

PROOF_PATHS = (*DRIVERS,
    "rust/baseline/tools/test_product_integrity_proof.py",
    ".github/workflows/pianino-c40-product-integrity.yml",
    ".github/workflows/pianino-rust3187.yml",
    ".github/workflows/pianino-rust3187-reference.yml",
    ".github/workflows/pianino-c36-state-preservation.yml",
    ".github/workflows/pianino-recognition-output-focused.yml",
)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def binding():
    return dict(source_sha256=inventory(ROOT),
                proof_sha256={path: digest(ROOT / path) for path in PROOF_PATHS},
                verifier_sha256=digest(Path(__file__)))


def save(name, value):
    path = OUT / name
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")
    return dict(path=name, sha256=digest(path))


def main():
    OUT.mkdir(parents=True, exist_ok=False)
    toolchain = Path("/workspace/scratch/82545c7c91d1/toolchain")
    env = dict(os.environ,
               PATH=str(toolchain / "rustup/toolchains/1.88.0-x86_64-unknown-linux-gnu/bin")
                    + os.pathsep + os.environ["PATH"],
               CARGO_HOME=str(toolchain / "cargo"), RUSTUP_HOME=str(toolchain / "rustup"),
               CARGO_TARGET_DIR="/tmp/pianino-c40-build/recognition",
               CARGO_BUILD_JOBS="2", CARGO_INCREMENTAL="0", CARGO_TERM_COLOR="never",
               CARGO_PROFILE_DEV_DEBUG="0", CARGO_PROFILE_TEST_DEBUG="0",
               PYTHONDONTWRITEBYTECODE="1")
    before = binding()
    report = dict(schema="pianino.c41.product-proof-local.v1", passed=False,
                  started_utc=datetime.now(timezone.utc).isoformat(),
                  base_commit=subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
                  base_tree=subprocess.check_output(["git", "rev-parse", "HEAD^{tree}"], cwd=ROOT, text=True).strip(),
                  working_tree_status=subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT, text=True),
                  source_before=save("source-before.json", before), checks=[],
                  cases=len(CASES), baseline_expected_failures=sum(c.kind != "control" for c in CASES),
                  controls=sum(c.kind == "control" for c in CASES), graft_files=2 * len(MODULES),
                  windows_execution=False, physical_input=False, physical_audio=False,
                  strict_t34_accepted=False, full_acceptance=False)
    commands = (
        ("reader-controls", [sys.executable, "-B", "-m", "unittest", "discover", "-s", "baseline/tools",
                             "-p", "test_product_integrity_proof.py", "-v"]),
        ("fmt", ["cargo", "fmt", "--all", "--check"]),
        ("clippy-msvc", ["cargo", "clippy", "-p", "pianino-neon", "--all-targets", "--offline", "--locked",
                         "--target", "x86_64-pc-windows-msvc", "--", "-D", "warnings"]),
    )
    try:
        for name, command in commands:
            path = OUT / (name + ".log")
            start = time.monotonic()
            with path.open("wb") as stream:
                result = subprocess.run(command, cwd=ROOT / "rust", env=env,
                                        stdout=stream, stderr=subprocess.STDOUT, timeout=1200)
            row = dict(name=name, command=command, cwd="rust", exit_code=result.returncode,
                       seconds=time.monotonic() - start, log=path.name, log_sha256=digest(path))
            report["checks"].append(row)
            print(json.dumps(row), flush=True)
            if result.returncode:
                raise RuntimeError(name + " failed; original output retained")
        report["passed"] = True
    finally:
        after = binding()
        report["source_after"] = save("source-after.json", after)
        report["source_unchanged"] = before["source_sha256"] == after["source_sha256"]
        report["proof_unchanged"] = before["proof_sha256"] == after["proof_sha256"]
        report["verifier_unchanged"] = before["verifier_sha256"] == after["verifier_sha256"]
        report["passed"] &= before == after
        report["finished_utc"] = datetime.now(timezone.utc).isoformat()
        save("validation.json", report)
    if not report["passed"]:
        raise RuntimeError("Validation inputs changed; source identities retained")


if __name__ == "__main__":
    main()
