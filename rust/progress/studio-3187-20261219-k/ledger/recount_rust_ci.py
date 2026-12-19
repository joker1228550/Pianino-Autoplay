"""Read retained K GitHub logs; count full workspace sections only. No execution."""
from hashlib import sha256
import json
from pathlib import Path
import re

import argparse

PARSER = argparse.ArgumentParser()
PARSER.add_argument('--root', type=Path, required=True)
PARSER.add_argument('--commit', required=True)
PARSER.add_argument('--run-id', type=int, required=True)
ARGS = PARSER.parse_args()
ROOT = ARGS.root.resolve()
SHA = ARGS.commit
RUN, ATTEMPT = ARGS.run_id, 1
BRANCH = "implementation/neon-studio-20261207"
assert re.fullmatch('[0-9a-f]{40}', SHA)
RAW_JOBS = json.loads((ROOT / f"jobs-{RUN}.json").read_bytes())
LOGS = {row["name"]: f"job-{row['id']}.log" for row in RAW_JOBS["jobs"]}
assert set(LOGS) == {"rust (windows-2022)", "rust (ubuntu-24.04)", "format", "numeric-review"}
RESULT = re.compile(r"test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out")
KEYS = ("passed", "failed", "ignored", "measured", "filtered_out")


def require(value, reason):
    if not value:
        raise ValueError(reason)


def descriptor(name):
    data = (ROOT / name).read_bytes()
    return {"file": name, "bytes": len(data), "sha256": sha256(data).hexdigest()}


def recount(name, profile):
    lines = re.sub(r"\x1b\[[0-9;]*m", "", (ROOT / name).read_bytes().decode("utf-8")).splitlines()
    starts = [i for i, line in enumerate(lines) if "##[group]Run " in line]
    marker = f"matrix-{profile}.csv"
    command = "cargo test --workspace --frozen" if profile == "debug" else "cargo test --workspace --release --frozen"
    blocks = []
    for start, end in zip(starts, starts[1:] + [len(lines)]):
        block = lines[start:end]
        end_header = next((i for i, line in enumerate(block) if "##[endgroup]" in line), None)
        require(end_header is not None, f"Missing command header end: {name}:{start}")
        header = "\n".join(block[:end_header + 1])
        if marker in header:
            require(command in header, f"Wrong workspace command for {name}:{profile}")
            blocks.append(block)
    require(len(blocks) == 1, f"Expected exactly one {profile} workspace section in {name}")
    summaries = []
    for line in blocks[0]:
        if "test result:" not in line:
            continue
        match = RESULT.search(line)
        require(match is not None, f"Unparsed test result in {name}: {line}")
        require(match.group(1) == "ok", f"Failed test group in {name}:{profile}")
        summaries.append(dict(zip(KEYS, map(int, match.groups()[1:]))))
    require(summaries, f"No test results in {name}:{profile}")
    totals = {key: sum(row[key] for row in summaries) for key in KEYS}
    require(totals["failed"] == 0 and totals["filtered_out"] == 0,
            f"Workspace section failed or filtered in {name}:{profile}")
    return {"groups": len(summaries), **totals, "command": command,
            "section": marker, "group_results": summaries}


def main():
    run_name, jobs_name = f"run-{RUN}.json", f"jobs-{RUN}.json"
    run = json.loads((ROOT / run_name).read_bytes())
    raw_jobs = json.loads((ROOT / jobs_name).read_bytes())
    require(run["id"] == RUN and run["run_attempt"] == ATTEMPT
            and run["head_sha"] == SHA and run["head_branch"] == BRANCH,
            "Run/source identity mismatch")
    require(run["status"] == "completed" and run["conclusion"] == "success", "Workflow not successful")
    jobs = {row["name"]: row for row in raw_jobs["jobs"]}
    require(raw_jobs["total_count"] == len(raw_jobs["jobs"]) == len(jobs) == 4
            and set(jobs) == set(LOGS), "Wrong job coverage")
    for name, job in jobs.items():
        require(job["run_id"] == RUN and job["run_attempt"] == ATTEMPT
                and job["head_sha"] == SHA and job["status"] == "completed"
                and job["conclusion"] == "success", f"Job identity/outcome mismatch: {name}")
        require(str(job["id"]) in LOGS[name], f"Wrong decoded log selected: {name}")
    profiles = {}
    for platform, job_name in (("windows", "rust (windows-2022)"), ("linux", "rust (ubuntu-24.04)")):
        job = jobs[job_name]
        steps = {step["name"]: step for step in job["steps"]}
        for profile, step_name in (("debug", "Run unit, integration and doc tests"),
                                   ("release", "Build independent release profile")):
            require(steps[step_name]["conclusion"] == "success", f"Workspace step failed: {job_name}:{profile}")
            profiles[f"{platform}_{profile}"] = {
                "job_id": job["id"], "job_name": job_name, "job_url": job["html_url"],
                "step_name": step_name, "step_started_at": steps[step_name]["started_at"],
                "step_completed_at": steps[step_name]["completed_at"],
                "log": LOGS[job_name], **recount(LOGS[job_name], profile),
            }
    result = {
        "schema": "pianino.rust-ci.workspace-recount.v1", "passed": True,
        "repository": "joker1228550/Pianino-Autoplay", "branch": BRANCH,
        "source_commit": SHA, "run_id": RUN, "attempt": ATTEMPT,
        "url": run["html_url"], "status": run["status"], "conclusion": run["conclusion"],
        "created_at": run["created_at"], "updated_at": run["updated_at"],
        "jobs": [{key: job[key] for key in ("id", "name", "run_id", "run_attempt", "head_sha", "status", "conclusion", "started_at", "completed_at", "html_url")} for job in jobs.values()],
        "contract": {
            "source_identity": "Exact run/attempt/head and four successful job IDs from retained GitHub API JSON.",
            "section_selection": "Exactly one Run command group containing matrix-debug.csv or matrix-release.csv and the full workspace Cargo command.",
            "counting": "Every test-result line only within the selected step; groups include zero-test results. Four OS/profile totals remain separate.",
            "focused_probes_included": False, "execution_started": False,
        },
        "workspace_profiles": profiles,
        "raw_metadata": [descriptor(run_name), descriptor(jobs_name)],
        "raw_logs": [descriptor(name) for name in LOGS.values()],
        "recount_script": {"file": "ledger/recount_rust_ci.py", "bytes": len(Path(__file__).read_bytes()), "sha256": sha256(Path(__file__).read_bytes()).hexdigest()},
    }
    (ROOT / "rust-ci-recount.json").write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="")
    print(json.dumps({"passed": True, "run_id": RUN, "profiles": {
        name: {key: row[key] for key in ("groups", *KEYS)} for name, row in profiles.items()
    }, "report": descriptor("rust-ci-recount.json")}, ensure_ascii=False))


if __name__ == "__main__":
    main()
