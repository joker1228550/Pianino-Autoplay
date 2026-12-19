"""Read completed GitHub evidence only; never runs application or tests."""
from hashlib import sha256
import argparse
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parent
REPO = ROOT / "Pianino-Autoplay"
SHA = "53c510534b7af94f1ee12f8afd0e308a4d28fad1"
PREFIX = "g-53c-ci"
REPOSITORY = "joker1228550/Pianino-Autoplay"
STAMP = re.compile(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+Z ")
ANSI = re.compile(r"\x1b\[[0-9;]*m")
RESULT = re.compile(r"^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;")
LOCAL = dict(completed_evidence_only=True, new_tests_run=False, inference_run=False,
             artifact_programs_executed=False, repository_modified=False)


def load(name):
    return json.loads((ROOT / name).read_bytes())


def save(name, value):
    with (ROOT / name).open("x", encoding="utf-8", newline="\n") as out:
        json.dump(value, out, ensure_ascii=False, indent=2)
        out.write("\n")


def log(name, workspace=False, allow_incomplete=False):
    raw = (ROOT / name).read_bytes()
    lines = [ANSI.sub("", STAMP.sub("", line)) for line in raw.decode("utf-8-sig").splitlines()]
    checkout = [(i + 2, lines[i + 1]) for i, line in enumerate(lines[:-1])
                if re.search(r'git(?:\.exe)?"? log -1 --format=%H', line)]
    assert checkout and all(value == SHA for _, value in checkout), (name, "checkout identity", checkout)
    value = dict(file=name, bytes=len(raw), sha256=sha256(raw).hexdigest(),
                 crlf=raw.count(b"\r\n"), lf=raw.count(b"\n"),
                 bare_lf=raw.count(b"\n") - raw.count(b"\r\n"),
                 checkout_sha=SHA, checkout_line=checkout[0][0])
    if workspace:
        starts = [i for i, text in enumerate(lines) if text.startswith("##[group]")]
        starts.append(len(lines))
        profiles, focused = {}, []
        for first, last in zip(starts, starts[1:]):
            section = lines[first:last]
            profile = None
            for which in ("debug", "release"):
                commands = [text for text in section
                            if f"matrix-{which}.csv" in text and "cargo test --workspace" in text]
                if commands:
                    assert len(commands) == 1 and profile is None
                    profile = which
            summaries = []
            for i, text in enumerate(section):
                match = RESULT.match(text)
                if match:
                    result, passed, failed, ignored, measured, filtered = match.groups()
                    summaries.append(dict(line=first + i + 1, result=result, passed=int(passed),
                        failed=int(failed), ignored=int(ignored), measured=int(measured), filtered=int(filtered)))
            if profile:
                assert profile not in profiles and (len(summaries) == 48 or allow_incomplete), (name, profile, len(summaries))
                assert all(s["result"] == "ok" and s["failed"] == s["filtered"] == s["measured"] == 0 for s in summaries)
                profiles[profile] = dict(groups=len(summaries), complete=len(summaries) == 48,
                    **{k: sum(s[k] for s in summaries) if len(summaries) == 48 else None for k in ("passed", "failed", "ignored")},
                    command_section=section[0].removeprefix("##[group]"), section_start_line=first + 1,
                    section_end_line=last, summaries=summaries)
            else:
                focused.extend(dict(group=section[0].removeprefix("##[group]"), **s) for s in summaries)
        assert set(profiles) == {"debug", "release"}, (name, list(profiles))
        value.update(workspace_profiles=profiles, focused_summaries_outside_workspace=focused,
                     focused_excluded_from_workspace_totals=True)
    return value, lines


def run_meta(key):
    run = load(f"{PREFIX}-{key}-run.json")
    assert run["head_sha"] == SHA and run["status"] == "completed"
    return {"id": run["id"], "attempt": run["run_attempt"], "name": run["name"],
            "head_sha": run["head_sha"], "branch": run["head_branch"], "event": run["event"],
            "status": run["status"], "conclusion": run["conclusion"], "url": run["html_url"],
            "created_at": run["created_at"], "updated_at": run["updated_at"]}


def jobs_meta(key):
    jobs = load(f"{PREFIX}-{key}-jobs.json")["jobs"]
    assert jobs and all(j["status"] == "completed" for j in jobs)
    return jobs


def reports():
    run = run_meta("rust")
    names = {"format": "format", "rust (windows-2022)": "windows",
             "rust (ubuntu-24.04)": "linux", "numeric-review": "numeric-review"}
    jobs = jobs_meta("rust")
    assert {j["name"] for j in jobs} == set(names)
    rows = []
    numeric_lines = None
    for job in jobs:
        key = names[job["name"]]
        meta, lines = log(f"{PREFIX}-{key}.log", key in ("windows", "linux"))
        rows.append(dict(key=key, **job, raw_log=meta))
        if key == "numeric-review":
            numeric_lines = lines
    passed = run["conclusion"] == "success" and all(j["conclusion"] == "success" for j in jobs)
    tree = subprocess.check_output(["git", "rev-parse", SHA + ":rust/crates"], cwd=REPO, text=True).strip()
    report = dict(schema="pianino.studio3187.block-g-rust-ci.v1", passed=passed,
        repository=REPOSITORY, source_commit=SHA, rust_crates_tree=tree, run=run, jobs=rows,
        raw_logs_saved_without_line_ending_normalization=True,
        workspace_profiles_recounted_from_exact_command_sections=True,
        focused_tests_excluded_from_workspace_totals=True, local_actions=LOCAL)
    save(f"{PREFIX}-rust.json", report)
    expected = ("M1_NUMERIC_REVIEW", "M1_FRONTEND_MATH_REVIEW", "M1_TUNING_REVIEW", "M1_ARITHMETIC_REVIEW")
    summaries = {}
    for i, line in enumerate(numeric_lines, 1):
        for marker in expected:
            if line.startswith(marker + " "):
                assert marker not in summaries
                raw = line[len(marker) + 1:].encode("utf-8")
                document = json.loads(raw)
                assert document["commit"] == SHA, (marker, document.get("commit"))
                summaries[marker] = dict(log_line=i, json_bytes=len(raw),
                    json_sha256=sha256(raw).hexdigest(), document=document)
    assert set(summaries) == set(expected)
    numeric = next(row for row in rows if row["key"] == "numeric-review")
    save(f"{PREFIX}-numeric-readback.json", dict(schema="pianino.studio3187.block-g-numeric-readback.v1",
        passed=passed, repository=REPOSITORY, source_commit=SHA, run=run,
        job={k: v for k, v in numeric.items() if k not in ("key", "raw_log")},
        raw_log=numeric["raw_log"], summaries=summaries,
        four_summary_commits_match=True, local_actions=LOCAL))
    print(json.dumps({row["key"]: {name: {k: result[k] for k in ("groups", "passed", "failed", "ignored")}
          for name, result in row["raw_log"].get("workspace_profiles", {}).items()} for row in rows}))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--prefix", default=PREFIX)
    parser.add_argument("--commit", default=SHA)
    args = parser.parse_args()
    assert re.fullmatch(r"[a-z0-9-]+", args.prefix) and re.fullmatch(r"[a-f0-9]{40}", args.commit)
    PREFIX, SHA = args.prefix, args.commit
    reports()
