#!/usr/bin/env python3
"""Recount the retained C7 jobs without treating repeated profiles as unique tests."""
from collections import Counter, deque
import gzip
from hashlib import sha256
import json
from pathlib import Path
import re


ROOT = Path(__file__).resolve().parent
COMMIT = "277ac355ce84a5cb47f67508db4eb560b25af2fa"
RUN = 51957143574
JOBS = {
    160641927839: ("lint-windows-2022", "lint (windows-2022)", "success"),
    160641927935: (None, "native", "failure"),
    160641927871: ("workspace-tests-windows-2022", "workspace-tests (windows-2022)", "success"),
    160641927542: ("lint-ubuntu-24.04", "lint (ubuntu-24.04)", "success"),
    160641928066: ("workspace-tests-ubuntu-24.04", "workspace-tests (ubuntu-24.04)", "success"),
    160641927948: (None, "native-lifetimes", "success"),
}
COUNTERS = ("passed", "failed", "ignored", "measured", "filtered_out")
RESULT = re.compile(r"^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;")
NAMED = re.compile(r"^test .+ \.\.\. (ok|FAILED|ignored)(?:,.*)?$")


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def decode(name):
    path = ROOT / (name + ".log.gz")
    compressed = path.read_bytes()
    raw = gzip.decompress(compressed)
    text = raw.decode("utf-8", errors="strict")
    lines = [re.sub(r"\x1b\[[0-9;]*m", "", re.sub(r"^\d{4}-\d\d-\d\dT\S+Z ", "", line))
             for line in text.splitlines()]
    require(COMMIT in lines, "checkout did not print the exact commit: " + name)
    require(not any("##[error]" in line for line in lines), "completed matrix job has an error: " + name)
    return lines, dict(file=path.name, bytes=len(compressed), sha256=sha256(compressed).hexdigest(),
        raw_bytes=len(raw), raw_sha256=sha256(raw).hexdigest(), raw_encoding="UTF-8")


def groups(lines):
    starts = [index for index, line in enumerate(lines) if line.startswith("##[group]Run ")]
    for ordinal, start in enumerate(starts):
        end = starts[ordinal+1] if ordinal+1 < len(starts) else len(lines)
        yield lines[start].removeprefix("##[group]Run "), start, end, lines[start:end]


def rust_profile(command, start, end, lines):
    cases, targets = [], deque()
    named = Counter()
    for offset, line in enumerate(lines):
        clean = line.strip()
        if clean.startswith("Running ") or clean.startswith("Doc-tests "):
            # Cargo's stderr can announce the next harness before the prior
            # harness's stdout result arrives. Preserve announcement order.
            targets.append(clean)
        if match := NAMED.match(line):
            named[match[1]] += 1
        if match := RESULT.match(line):
            require(targets and match[1] == "ok", "unattributed or failed Rust harness")
            counts = dict(zip(COUNTERS, map(int, match.groups()[1:])))
            cases.append(dict(target=targets.popleft(), result_line=start+offset+1, **counts))
    require(cases, "zero Rust result summaries: " + command)
    require(not targets, "a Rust harness has no result summary")
    total = {key: sum(row[key] for row in cases) for key in COUNTERS}
    require(total["failed"] == 0, "Rust profile had failed tests")
    require((total["passed"], total["failed"], total["ignored"]) ==
            (named["ok"], named["FAILED"], named["ignored"]),
            "named test lines disagree with Rust summaries")
    return dict(profile="release" if "--release" in command else "debug", command=command,
        first_line=start+1, last_line=end, harness_summaries=len(cases),
        empty_harnesses=sum(sum(row[key] for key in ("passed", "failed", "ignored")) == 0 for row in cases),
        **total, independently_counted_named_results=dict(named), harnesses=cases)


def readers(command, start, end, lines):
    matches = [(offset, re.match(r"^Ran (\d+) tests? in ([0-9.]+)s$", line))
               for offset, line in enumerate(lines)]
    matches = [(offset, match) for offset, match in matches if match]
    require(len(matches) == 1 and sum(line == "OK" for line in lines) == 1,
            "reader did not execute exactly one successful unittest suite")
    offset, match = matches[0]
    return dict(command=command, first_line=start+1, last_line=end,
        result_line=start+offset+1, tests=int(match[1]), elapsed_seconds=float(match[2]), outcome="OK")


def recount():
    snapshot = json.loads((ROOT / "github-snapshot.json").read_text(encoding="utf-8"))
    require(snapshot["commit"] == COMMIT and snapshot["run_id"] == RUN, "wrong GitHub snapshot identity")
    run = [row for row in snapshot["runs"] if row["id"] == RUN]
    require(len(run) == 1 and run[0]["status"] == "completed" and run[0]["conclusion"] == "failure",
            "run did not complete with the observed native failure")
    jobs = snapshot["jobs"]
    require(len(jobs) == len(JOBS) and {row["id"] for row in jobs} == set(JOBS), "not the six expected jobs")
    evidence, workspace, lint = [], {}, {}
    for job in jobs:
        stem, name, conclusion = JOBS[job["id"]]
        require(job["run_id"] == RUN and job["name"] == name and job["status"] == "completed"
                and job["conclusion"] == conclusion, "job identity/outcome mismatch")
        require(all(step["status"] == "completed" for step in job["steps"]), "unfinished job step")
        if stem is None:
            continue
        require(all(step["conclusion"] == "success" for step in job["steps"]), "failed matrix step")
        lines, archive = decode(stem)
        archive["job_id"] = job["id"]
        evidence.append(archive)
        if stem.startswith("workspace-tests-"):
            rust, python = [], []
            for command, start, end, block in groups(lines):
                if command.startswith("cargo test "):
                    rust.append(rust_profile(command, start, end, block))
                elif command.startswith("python -B rust/baseline/tools/test_"):
                    python.append(readers(command, start, end, block))
            require([row["profile"] for row in rust] == ["debug", "release"], "missing or repeated Rust profile")
            require([row["command"].split("/")[-1] for row in python] == [
                "test_r2_personal_assist_receipt.py", "test_c6_native_lifetimes.py", "test_r2_settings_receipt.py", "test_r2_import_receipt.py"],
                "missing or repeated reader suite")
            workspace[name] = dict(job_id=job["id"], outcome=conclusion, rust=rust, readers=python)
        else:
            commands = [command for command, _, _, _ in groups(lines)]
            require("cargo fmt --all -- --check" in commands and
                    "cargo clippy --frozen --offline --workspace --all-targets -- -D warnings" in commands,
                    "lint commands differ from the exact workflow")
            lint[name] = dict(job_id=job["id"], outcome=conclusion, commands=commands)
    return dict(schema="pianino.c7.full-ci.recount.v1", commit=COMMIT, run_id=RUN,
        run_url=snapshot["run_url"], status="completed", outcome="failure",
        jobs=[{key: row[key] for key in ("id", "name", "status", "conclusion")} for row in jobs],
        workspace_tests=workspace, lint=lint, raw_job_logs=evidence,
        counts_scope="Each OS and build profile is counted separately; these are executions, not a sum of unique tests.",
        native_scope="Native UI failed and native-lifetimes passed. Their separately retained evidence was not downloaded again.",
        newer_source_covered=False, full_tz_accepted=False)


if __name__ == "__main__":
    print(json.dumps(recount(), ensure_ascii=False, indent=2))
