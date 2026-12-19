"""Independently recount workspace profiles from retained raw GitHub job logs.

Focused tests, ignored diagnostics and separate diagnosis workflows are never
added to workspace totals. This script does not edit the source checkout.
"""

import argparse
import hashlib
import json
from pathlib import Path
import re


EXPECTED_COMMIT = "693e3546c1402e1c928e2e0689640e0c4c1b086a"
EXPECTED_RUN = 50511905256
EXPECTED_JOBS = {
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


def profile_sections(raw, os_name):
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
        assert len(found) == 1, (os_name, mode, "ambiguous workspace section", len(found))
        lo, hi, text = found[0]
        summaries = []
        targets = []
        for offset, line in enumerate(lines[lo:hi]):
            plain = TIMESTAMP.sub("", line).strip()
            if re.match(r"(?:Running\s|Doc-tests\s)", plain):
                targets.append((plain, lo + offset + 1))
            if "test result:" not in plain:
                continue
            match = SUMMARY.search(plain)
            assert match is not None, (os_name, mode, "unrecognized summary", plain)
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
            assert status == "ok" and row["failed"] == 0, (os_name, mode, row)
            assert row["filtered_out"] == 0, (os_name, mode, "workspace was filtered", row)
            summaries.append(row)
            selected_lines.add(lo + offset + 1)
        assert summaries, (os_name, mode, "missing workspace results")
        # Cargo writes target announcements to stderr and libtest writes results
        # to stdout. The next target can appear before the previous summary in
        # Actions' merged stream, so bind each ordered stream after reading it.
        assert len(targets) == len(summaries), (os_name, mode, "target/summary mismatch", len(targets), len(summaries))
        for row, (target, target_line) in zip(summaries, targets):
            row["target"] = target
            row["target_line"] = target_line
        profiles[os_name + "_" + mode] = dict(
            groups=len(summaries),
            passed=sum(row["passed"] for row in summaries),
            failed=sum(row["failed"] for row in summaries),
            ignored=sum(row["ignored"] for row in summaries),
            measured=sum(row["measured"] for row in summaries),
            filtered_out=sum(row["filtered_out"] for row in summaries),
            first_line=lo + 1,
            last_line=hi,
            test_summaries=summaries,
        )
    for key in ("groups", "passed", "failed", "ignored", "measured", "filtered_out"):
        assert profiles[os_name + "_debug"][key] == profiles[os_name + "_release"][key], (os_name, key)
    excluded = [
        dict(line=i + 1, summary=TIMESTAMP.sub("", line).strip())
        for i, line in enumerate(lines)
        if "test result:" in line and i + 1 not in selected_lines
    ]
    return profiles, excluded


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    root = args.directory
    run_path = root / "rust-run.json"
    jobs_path = root / "rust-jobs.json"
    run = json.loads(run_path.read_text())
    job_data = json.loads(jobs_path.read_text())
    jobs = job_data["jobs"]
    assert run["id"] == EXPECTED_RUN
    assert run["head_sha"] == EXPECTED_COMMIT
    assert run["path"] == ".github/workflows/pianino-rust3187.yml"
    assert run["head_branch"] == "implementation/neon-studio-20261207"
    assert run["run_attempt"] == 1
    assert run["status"] == "completed" and run["conclusion"] == "success", run
    assert len(jobs) == 4 and {job["name"] for job in jobs} == set(EXPECTED_JOBS)
    profiles = {}
    logs = []
    excluded = {}
    verified_jobs = []
    for job in jobs:
        assert job["status"] == "completed" and job["conclusion"] == "success", job
        assert job["run_id"] == EXPECTED_RUN
        path = root / EXPECTED_JOBS[job["name"]]
        raw = path.read_bytes()
        assert raw and EXPECTED_COMMIT.encode() in raw, (path.name, "missing checkout commit")
        logs.append(dict(file=path.name, job_id=job["id"], bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest()))
        verified_jobs.append(dict(id=job["id"], name=job["name"], status=job["status"], conclusion=job["conclusion"], html_url=job["html_url"]))
        if job["name"].startswith("rust ("):
            os_name = "linux" if "ubuntu" in job["name"] else "windows"
            entries, skipped = profile_sections(raw, os_name)
            profiles.update(entries)
            excluded[os_name] = skipped
    metadata = [
        dict(file=path.name, bytes=path.stat().st_size, sha256=hashlib.sha256(path.read_bytes()).hexdigest())
        for path in (run_path, jobs_path)
    ]
    report = dict(
        schema="pianino.studio3187.block-h-independent-ci-recount.v1",
        source_commit=EXPECTED_COMMIT,
        source_run_id=EXPECTED_RUN,
        source_run_attempt=1,
        source_run_url=run["html_url"],
        workflow_path=run["path"],
        jobs=verified_jobs,
        workspace_profiles=profiles,
        raw_logs=logs,
        raw_metadata=metadata,
        recount_tool=dict(file=Path(__file__).name, sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest()),
        selection_rule="Exactly one matrix-debug.csv and one matrix-release.csv section containing cargo test --workspace in each OS job log",
        excluded_nonworkspace_summaries=excluded,
        focused_summaries_not_added=True,
        separate_focus_workflow_runs_excluded=[50511905265, 50511905253],
        passed=True,
    )
    output = root / "rust-ci-recount.json"
    output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps({k: {n: v[n] for n in ("groups", "passed", "failed", "ignored")} for k, v in profiles.items()}))


if __name__ == "__main__":
    main()
