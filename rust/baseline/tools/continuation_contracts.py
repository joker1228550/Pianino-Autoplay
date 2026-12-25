#!/usr/bin/env python3
"""Run identical regression tests against a pinned old tree and the candidate.

The old tree receives reviewed test-only patches. A compiler failure, empty
filter, crash, or unrelated assertion is never an expected regression. This
runner uses generated fixtures already in the tests; it does not fetch media,
models, or private profiles and does not claim physical Windows acceptance.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

SCHEMA = "pianino.continuation-contracts.v1"
BASELINE = "21cb13ea543411e351dcfab65e0a6be684020e4c"
PLAN = "rust/baseline/continuation_contracts/cases.json"


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def git(root: Path, *args: str) -> str:
    return subprocess.check_output(
        ["git", "-C", str(root), *args], text=True, encoding="utf-8"
    ).strip()


def relative(value: str) -> str:
    if (not isinstance(value, str) or not value or "\\" in value
            or Path(value).is_absolute() or any(p in ("", ".", "..") for p in value.split("/"))):
        raise ValueError("Expected a bounded repository-relative path")
    return value


def load_plan(root: Path) -> dict:
    raw = (root / PLAN).read_bytes()
    if len(raw) > 65536:
        raise ValueError("Oversized regression plan")
    plan = json.loads(raw)
    if set(plan) != {"schema", "baseline", "blocks"} or plan["schema"] != SCHEMA or plan["baseline"] != BASELINE:
        raise ValueError("Unknown baseline or regression plan")
    if not isinstance(plan["blocks"], list) or not 1 <= len(plan["blocks"]) <= 8:
        raise ValueError("Missing or excessive regression blocks")
    ids, names, paths = set(), set(), set()
    for block in plan["blocks"]:
        if set(block) != {"id", "patch", "patch_sha256", "files", "package", "target", "platforms", "tests"}:
            raise ValueError("Incomplete regression block")
        if not re.fullmatch(r"[a-z0-9-]{1,48}", block["id"]) or block["id"] in ids:
            raise ValueError("Duplicate or invalid regression block")
        ids.add(block["id"])
        patch = (root / relative(block["patch"])).read_bytes()
        if not patch or len(patch) > 1024 * 1024 or digest(patch) != block["patch_sha256"]:
            raise ValueError("Unbound test-only patch")
        if not re.fullmatch(r"pianino-[a-z-]+", block["package"]) or not re.fullmatch(r"lib|bin:pianino-[a-z-]+", block["target"]):
            raise ValueError("Invalid Cargo target")
        if block["platforms"] not in [["linux", "win32"], ["win32"]]:
            raise ValueError("Unknown platform scope")
        if not isinstance(block["files"], list) or not 1 <= len(block["files"]) <= 16:
            raise ValueError("Missing patch inventory")
        for file in block["files"]:
            file = relative(file)
            if file in paths or not file.startswith("rust/crates/") or not file.endswith(".rs"):
                raise ValueError("Overlapping or unexpected test patch path")
            paths.add(file)
        if not isinstance(block["tests"], list) or not 1 <= len(block["tests"]) <= 32:
            raise ValueError("Missing exact regression filters")
        for test in block["tests"]:
            if set(test) != {"name", "baseline_assertion"} or not re.fullmatch(r"[A-Za-z0-9_:]+", test["name"]):
                raise ValueError("Invalid exact regression filter")
            key = (block["package"], block["target"], test["name"])
            if key in names or not 12 <= len(test["baseline_assertion"]) <= 500:
                raise ValueError("Duplicate test or ambiguous baseline assertion")
            names.add(key)
    return plan


def validate_result(name: str, code: int, stdout: str, stderr: str, baseline: bool, assertion: str) -> dict:
    expected = "FAILED" if baseline else "ok"
    if not re.search(r"(?m)^running 1 test\r?$", stdout):
        raise ValueError("Exact filter did not execute one test")
    if not re.search(r"(?m)^test " + re.escape(name) + r" \.\.\. " + expected + r"\r?$", stdout):
        raise ValueError("Selected test did not report the expected outcome")
    summaries = re.findall(
        r"(?m)^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;",
        stdout,
    )
    required = (expected, "0", "1", "0", "0") if baseline else (expected, "1", "0", "0", "0")
    if len(summaries) != 1 or summaries[0][:5] != required or code != (101 if baseline else 0):
        raise ValueError("Crash, empty filter, ignored test, or unrelated failure")
    combined = stdout + "\n" + stderr
    if baseline:
        headers = re.findall(r"(?m)^thread [^\r\n]* panicked at [^\r\n]*\r?$", combined)
        panics = re.findall(r"(?m)^thread '([^'\r\n]+)' panicked at [^\r\n]+:\r?\n([^\r\n]+)", combined)
        if len(headers) != 1 or len(panics) != 1 or panics[0][0] != name or assertion not in panics[0][1]:
            raise ValueError("Baseline failed outside the specified assertion")
    elif "panicked at" in combined or "fatal runtime error" in combined:
        raise ValueError("Candidate reported a hidden panic")
    return {"expected_failure": baseline, "passed": int(not baseline), "failed": int(baseline), "ignored": 0}


def capture(command: list[str], cwd: Path, output: Path, env: dict, timeout: int = 900) -> tuple[int, str, str]:
    with output.with_suffix(".stdout.log").open("xb") as out, output.with_suffix(".stderr.log").open("xb") as err:
        result = subprocess.run(command, cwd=cwd, env=env, stdout=out, stderr=err, timeout=timeout, check=False)
    return (
        result.returncode,
        output.with_suffix(".stdout.log").read_text(encoding="utf-8", errors="strict"),
        output.with_suffix(".stderr.log").read_text(encoding="utf-8", errors="strict"),
    )


def source_manifest(root: Path, allow_changes: set[str]) -> dict:
    changed = set(git(root, "diff", "HEAD", "--name-only").splitlines())
    changed.update(git(root, "ls-files", "--others", "--exclude-standard").splitlines())
    # An ignored, untracked Rust include or Cargo config can still alter a
    # build. Targets are outside these source directories and the repository.
    changed.update(git(root, "ls-files", "--others", "--", "rust/crates", "rust/vendor", "rust/.cargo").splitlines())
    if not changed <= allow_changes:
        raise ValueError("Uncommitted or untracked source inputs: " + ", ".join(sorted(changed - allow_changes)))
    entries = git(root, "ls-tree", "-r", "--full-tree", "HEAD", "--", "rust", ".github/workflows/pianino-continuation-contracts.yml").splitlines()
    result = {}
    for entry in entries:
        meta, path = entry.split("\t", 1)
        mode, kind, blob = meta.split()
        if not (path.endswith((".rs", ".toml", ".lock", ".patch", ".json")) or path in {PLAN, ".github/workflows/pianino-continuation-contracts.yml", "rust/baseline/tools/continuation_contracts.py", "rust/baseline/tools/test_continuation_contracts.py"}):
            continue
        if path.startswith("rust/progress/") or path.startswith("rust/evidence/"):
            continue
        raw = (root / path).read_bytes()
        actual_blob = hashlib.sha1(b"blob " + str(len(raw)).encode("ascii") + b"\0" + raw).hexdigest()
        if mode != "100644" or kind != "blob" or (path not in allow_changes and actual_blob != blob):
            raise ValueError("Working source differs from its pinned tree: " + path)
        result[path] = {"bytes": len(raw), "sha256": digest(raw), "git_blob": actual_blob, "tree_blob": blob}
    # Test-only files added by the patches do not exist in the old Git index.
    for path in allow_changes - result.keys():
        raw = (root / path).read_bytes()
        result[path] = {"bytes": len(raw), "sha256": digest(raw), "git_blob": None, "tree_blob": None}
    return result


def build(root: Path, proof: Path, env: dict, arm: str, package: str, target: str) -> Path:
    selected = ["--lib"] if target == "lib" else ["--bin", target.removeprefix("bin:")]
    label = arm + "-build-" + package + "-" + target.replace(":", "-")
    code, stdout, stderr = capture(
        ["cargo", "test", "--release", "--frozen", "-p", package, *selected, "--no-run", "--message-format=json"],
        root / "rust", proof / label, env,
    )
    if code != 0:
        raise ValueError(f"{label} failed to compile (exit {code}); not an expected regression: {stderr[-1500:]}")
    binaries = []
    for line in stdout.splitlines():
        item = json.loads(line)
        if item.get("reason") == "compiler-artifact" and item.get("executable") and item.get("profile", {}).get("test"):
            kind = "lib" if target == "lib" else "bin"
            name = package.replace("-", "_") if target == "lib" else target.removeprefix("bin:")
            if kind in item["target"]["kind"] and item["target"]["name"] == name:
                binaries.append(Path(item["executable"]))
    if len(binaries) != 1 or not binaries[0].is_file() or not binaries[0].resolve().is_relative_to(Path(env["CARGO_TARGET_DIR"]).resolve()):
        raise ValueError("Cargo did not identify one owned test executable")
    return binaries[0]


def run(root: Path, output: Path, expected: str) -> dict:
    root, output = root.resolve(), output.resolve()
    if not re.fullmatch(r"[0-9a-f]{40}", expected) or git(root, "rev-parse", "HEAD") != expected:
        raise ValueError("Candidate commit differs")
    plan = load_plan(root)
    output.mkdir(parents=True, exist_ok=False)
    report = {"schema": SCHEMA, "candidate_commit": expected, "baseline_commit": BASELINE,
              "plan_sha256": digest((root / PLAN).read_bytes()), "platform": sys.platform,
              "arms": [], "passed": False, "physical_acceptance": False}
    try:
        env = dict(os.environ, CARGO_INCREMENTAL="0", CARGO_NET_OFFLINE="true", RUST_BACKTRACE="0", NO_COLOR="1")
        compiler = subprocess.check_output(["rustc", "-Vv"], cwd=root / "rust", env=env, text=True)
        if not compiler.startswith("rustc 1.88.0 "):
            raise ValueError("Pinned Rust 1.88.0 is required")
        (output / "rustc.txt").write_text(compiler, encoding="utf-8")
        baseline = output.parent / (output.name + "-baseline")
        git(root, "cat-file", "-e", BASELINE + "^{commit}")
        git(root, "worktree", "add", "--detach", str(baseline), BASELINE)
        changed = set()
        for block in plan["blocks"]:
            patch = root / block["patch"]
            git(baseline, "apply", "--check", str(patch))
            git(baseline, "apply", str(patch))
            changed.update(block["files"])
        actual_changes = set(git(baseline, "diff", "--name-only").splitlines()) | set(git(baseline, "ls-files", "--others", "--exclude-standard").splitlines())
        if actual_changes != changed:
            raise ValueError("Baseline modifications differ from the reviewed test-only inventory")
        for arm, source, is_baseline in [("baseline", baseline, True), ("candidate", root, False)]:
            arm_report = {"name": arm, "tree": git(source, "rev-parse", "HEAD^{tree}"), "tests": [], "binaries": {}, "not_targeted": []}
            report["arms"].append(arm_report)
            sources = source_manifest(source, changed if is_baseline else set())
            source_bytes = (json.dumps(sources, ensure_ascii=False, sort_keys=True, indent=2) + "\n").encode("utf-8")
            (output / (arm + "-source.json")).write_bytes(source_bytes)
            arm_report["source_manifest_sha256"] = digest(source_bytes)
            env["CARGO_TARGET_DIR"] = str(output.parent / (output.name + "-target-" + arm))
            binaries = {}
            for block in plan["blocks"]:
                if sys.platform not in block["platforms"]:
                    arm_report["not_targeted"].append({"block": block["id"], "reason": "native Windows module", "tests": [test["name"] for test in block["tests"]]})
                    continue
                key = (block["package"], block["target"])
                if key not in binaries:
                    binaries[key] = build(source, output, env, arm, *key)
                    binary = binaries[key].read_bytes()
                    arm_report["binaries"]["/".join(key)] = {"bytes": len(binary), "sha256": digest(binary)}
                for index, test in enumerate(block["tests"]):
                    label = f"{arm}-{block['id']}-{index:02d}"
                    code, stdout, stderr = capture([str(binaries[key]), "--exact", test["name"], "--test-threads=1"], source / "rust", output / label, env, 120)
                    test_report = {"block": block["id"], "name": test["name"], "exit_code": code,
                                   "stdout": label + ".stdout.log", "stderr": label + ".stderr.log",
                                   "stdout_sha256": digest((output / (label + ".stdout.log")).read_bytes()),
                                   "stderr_sha256": digest((output / (label + ".stderr.log")).read_bytes())}
                    arm_report["tests"].append(test_report)
                    test_report.update(validate_result(test["name"], code, stdout, stderr, is_baseline, test["baseline_assertion"]))
                    print(f"{arm}: {test['name']}: {'expected assertion' if is_baseline else 'PASS'}", flush=True)
            if source_manifest(source, changed if is_baseline else set()) != sources:
                raise ValueError("Source changed during the regression run")
            if not arm_report["tests"]:
                raise ValueError("No regression tests were executed on this platform")
        report["passed"] = True
    except Exception as error:
        report["error"] = str(error)
        raise
    finally:
        (output / "result.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return report


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args()
    run(args.root, args.output, args.commit)


if __name__ == "__main__":
    main()
