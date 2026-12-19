"""Retain and independently recount one exact Rust CI run/attempt.

Based on h-ci/h_recount_ci.py. Only the two workspace profile sections count;
focused/ignored diagnostic invocations remain listed as excluded. Optional
--fetch performs GitHub GETs once with gh; it never starts or polls a CI run.
Raw HTTP response bodies and job-log bytes are preserved without normalization.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess


JOBS = {
    "rust (ubuntu-24.04)": "rust-linux.log",
    "rust (windows-2022)": "rust-windows.log",
    "format": "format.log",
    "numeric-review": "numeric-review.log",
}
SUMMARY = re.compile(
    r"test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;"
    r" (\d+) measured; (\d+) filtered out;"
)
TIMESTAMP = re.compile(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+Z ")


def require(condition, detail):
    if not condition:
        raise ValueError(detail)


def profile_sections(raw, os_name):
    """Preserve H's independently verified selection and ordered-stream rule."""
    lines = raw.decode("utf-8").splitlines()
    starts = [i for i, line in enumerate(lines) if "##[group]" in line]
    starts.append(len(lines))
    chunks = [(lo, hi, "\n".join(lines[lo:hi])) for lo, hi in zip(starts, starts[1:])]
    profiles = {}
    selected_lines = set()
    for mode in ("debug", "release"):
        found = [
            (lo, hi, text)
            for lo, hi, text in chunks
            if "matrix-" + mode + ".csv" in text and "cargo test --workspace" in text
        ]
        require(len(found) == 1, (os_name, mode, "ambiguous workspace section", len(found)))
        lo, hi, _ = found[0]
        targets, summaries = [], []
        for offset, line in enumerate(lines[lo:hi]):
            plain = TIMESTAMP.sub("", line).strip()
            if re.match(r"(?:Running\s|Doc-tests\s)", plain):
                targets.append((plain, lo + offset + 1))
            if "test result:" not in plain:
                continue
            match = SUMMARY.search(plain)
            require(match is not None, (os_name, mode, "unrecognized summary", plain))
            status, passed, failed, ignored, measured, filtered = match.groups()
            row = dict(
                line=lo + offset + 1,
                status=status,
                passed=int(passed),
                failed=int(failed),
                ignored=int(ignored),
                measured=int(measured),
                filtered_out=int(filtered),
            )
            require(status == "ok" and row["failed"] == 0, (os_name, mode, row))
            require(row["filtered_out"] == 0, (os_name, mode, "workspace was filtered", row))
            summaries.append(row)
            selected_lines.add(lo + offset + 1)
        require(bool(summaries), (os_name, mode, "missing workspace results"))
        # Cargo target announcements (stderr) can overtake preceding libtest
        # summaries (stdout) in the merged Actions log. Bind ordered streams.
        require(len(targets) == len(summaries),
                (os_name, mode, "target/summary mismatch", len(targets), len(summaries)))
        for row, (target, target_line) in zip(summaries, targets):
            row.update(target=target, target_line=target_line)
        profiles[os_name + "_" + mode] = dict(
            groups=len(summaries),
            **{key: sum(row[key] for row in summaries)
               for key in ("passed", "failed", "ignored", "measured", "filtered_out")},
            first_line=lo + 1,
            last_line=hi,
            test_summaries=summaries,
        )
    for key in ("groups", "passed", "failed", "ignored", "measured", "filtered_out"):
        require(profiles[os_name + "_debug"][key] == profiles[os_name + "_release"][key],
                (os_name, key, "profile counts differ"))
    excluded = [
        dict(line=i + 1, summary=TIMESTAMP.sub("", line).strip())
        for i, line in enumerate(lines)
        if "test result:" in line and i + 1 not in selected_lines
    ]
    return profiles, excluded


def read_metadata(root):
    return (
        json.loads((root / "rust-run.json").read_bytes()),
        json.loads((root / "rust-jobs.json").read_bytes()),
    )


def validate_metadata(run, job_data, args):
    for key, expected in {
        "id": args.run,
        "head_sha": args.commit,
        "path": args.workflow,
        "head_branch": args.branch,
        "run_attempt": args.attempt,
        "status": "completed",
        "conclusion": "success",
    }.items():
        require(run.get(key) == expected, ("run", key, run.get(key), expected))
    require(run.get("repository", {}).get("full_name") == args.repo, "wrong repository")
    require(run.get("html_url") == f"https://github.com/{args.repo}/actions/runs/{args.run}",
            "wrong run URL")
    jobs = job_data.get("jobs", [])
    require(job_data.get("total_count") == len(jobs) == len(JOBS), "incomplete/extra jobs page")
    require({job.get("name") for job in jobs} == set(JOBS), "unexpected job names")
    require(len({job.get("id") for job in jobs}) == len(JOBS), "duplicate job IDs")
    for job in jobs:
        for key, expected in {
            "run_id": args.run,
            "head_sha": args.commit,
            "run_attempt": args.attempt,
            "status": "completed",
            "conclusion": "success",
        }.items():
            require(job.get(key) == expected, (job.get("name"), key, job.get(key), expected))
        require(type(job.get("id")) is int and job["id"] > 0, "invalid job ID")
        require(job.get("html_url") ==
                f"https://github.com/{args.repo}/actions/runs/{args.run}/job/{job['id']}",
                "wrong job URL")
    return jobs


def save_raw(path, raw):
    """A reused directory must not silently replace an earlier API response."""
    require(bool(raw), (path.name, "empty response"))
    if path.exists():
        require(path.read_bytes() == raw, (path.name, "existing bytes differ; use a fresh directory"))
    else:
        with path.open("xb") as target:
            target.write(raw)


def fetch(args):
    args.directory.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, GH_PROMPT_DISABLED="1", GH_PAGER="cat")
    base = f"repos/{args.repo}/actions"

    def get(endpoint, name):
        # List argv, no shell, token output or sign-in request. gh follows the
        # job-log endpoint's signed download redirect and stdout stays bytes.
        result = subprocess.run(
            ["gh", "api", "--method", "GET", endpoint],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env,
            timeout=55, check=False,
        )
        require(result.returncode == 0,
                ("GitHub GET failed", endpoint, result.stderr.decode("utf-8", errors="replace")))
        save_raw(args.directory / name, result.stdout)

    # Attempt-specific endpoints avoid mixing jobs from different reruns.
    get(f"{base}/runs/{args.run}/attempts/{args.attempt}", "rust-run.json")
    get(f"{base}/runs/{args.run}/attempts/{args.attempt}/jobs?per_page=100", "rust-jobs.json")
    run, job_data = read_metadata(args.directory)
    jobs = validate_metadata(run, job_data, args)
    for job in jobs:
        get(f"{base}/jobs/{job['id']}/logs", JOBS[job["name"]])


def file_receipt(path):
    raw = path.read_bytes()
    return dict(file=path.name, bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest())


def recount(args):
    root = args.directory
    run, job_data = read_metadata(root)
    jobs = validate_metadata(run, job_data, args)
    profiles, logs, excluded, verified_jobs = {}, [], {}, []
    for job in jobs:
        path = root / JOBS[job["name"]]
        raw = path.read_bytes()
        require(bool(raw) and args.commit.encode() in raw, (path.name, "missing checkout commit"))
        logs.append(dict(**file_receipt(path), job_id=job["id"]))
        verified_jobs.append({key: job[key] for key in
                              ("id", "name", "status", "conclusion", "html_url", "head_sha", "run_attempt")})
        if job["name"].startswith("rust ("):
            os_name = "linux" if "ubuntu" in job["name"] else "windows"
            entries, skipped = profile_sections(raw, os_name)
            profiles.update(entries)
            excluded[os_name] = skipped
    return dict(
        schema="pianino.studio3187.independent-ci-recount.v2",
        block=args.block,
        repository=args.repo,
        source_commit=args.commit,
        source_run_id=args.run,
        source_run_attempt=args.attempt,
        source_run_url=run["html_url"],
        source_branch=args.branch,
        workflow_path=run["path"],
        jobs=verified_jobs,
        workspace_profiles=profiles,
        raw_logs=logs,
        raw_metadata=[file_receipt(root / name) for name in ("rust-run.json", "rust-jobs.json")],
        recount_tool=file_receipt(Path(__file__)),
        selection_rule="Exactly one matrix-debug.csv and one matrix-release.csv section containing cargo test --workspace in each OS job log",
        excluded_nonworkspace_summaries=excluded,
        focused_summaries_not_added=True,
        separate_focus_workflow_runs_excluded=args.exclude_run,
        profiles_not_summed=True,
        passed=True,
    )


def arguments(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="retained raw evidence directory, fresh per run/attempt")
    parser.add_argument("--run", type=int, required=True)
    parser.add_argument("--commit", required=True, help="exact 40-character lowercase commit SHA")
    parser.add_argument("--attempt", type=int, default=1)
    parser.add_argument("--repo", default="joker1228550/Pianino-Autoplay")
    parser.add_argument("--branch", default="implementation/neon-studio-20261207")
    parser.add_argument("--workflow", default=".github/workflows/pianino-rust3187.yml")
    parser.add_argument("--block", default="I")
    parser.add_argument("--exclude-run", type=int, action="append", default=[])
    parser.add_argument("--fetch", action="store_true", help="one-shot read-only GitHub fetch, then recount; no polling")
    parser.add_argument("--output", type=Path, help="default DIRECTORY/rust-ci-recount.json")
    args = parser.parse_args(argv)
    require(args.run > 0 and args.attempt > 0, "run/attempt must be positive")
    require(re.fullmatch(r"[0-9a-f]{40}", args.commit), "exact lowercase commit SHA required")
    require(re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", args.repo), "invalid repository")
    require(all(run > 0 and run != args.run for run in args.exclude_run), "invalid excluded run")
    require(len(set(args.exclude_run)) == len(args.exclude_run), "duplicate excluded runs")
    return args


def main():
    args = arguments()
    if args.fetch:
        fetch(args)
    report = recount(args)
    output = args.output or args.directory / "rust-ci-recount.json"
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({key: {n: value[n] for n in ("groups", "passed", "failed", "ignored")}
                      for key, value in report["workspace_profiles"].items()}))


if __name__ == "__main__":
    main()
