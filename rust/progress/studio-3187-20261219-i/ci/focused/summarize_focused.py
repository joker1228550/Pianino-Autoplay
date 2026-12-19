"""Read-only summary of retained API payloads and focused diagnostic job logs."""
from hashlib import sha256
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parent
SOURCE = "8eeefa43727607adec65411cc19b424454f18f70"
REPO = "joker1228550/Pianino-Autoplay"
BRANCH = "implementation/neon-studio-20261207"
EXPECTED = {
    "settings-text": (50519203599, "pianino-studio-accessibility-focused.yml", 155880513176,
                      ("M1_SETTINGS_SEARCH_DIAGNOSTIC", "M1_ACCESSIBILITY_TEXT_DIAGNOSTIC")),
    "versions": (50519203712, "pianino-versions-proof.yml", 155880520442,
                 ("M1_VERSIONS_DIAGNOSTIC",)),
}
TIMESTAMP = re.compile(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+Z ")
SAFEARRAY = "win::accessibility::provider::text::tests::text_safearray_ranges_survive_array_release_with_exact_com_ownership"


def descriptor(path):
    data = path.read_bytes()
    return dict(file=path.name, bytes=len(data), sha256=sha256(data).hexdigest())


def read_json(name):
    return json.loads((ROOT / name).read_bytes())


def verify_one(label, expected):
    run_id, workflow, job_id, markers = expected
    run = read_json(label + "-run.json")
    jobs = read_json(label + "-jobs.json")
    artifacts = read_json(label + "-artifacts.json")
    assert run["id"] == run_id and run["head_sha"] == SOURCE and run["head_commit"]["id"] == SOURCE
    assert run["head_branch"] == BRANCH and run["run_attempt"] == 1 and run["event"] == "push"
    assert run["path"] == ".github/workflows/" + workflow and run["repository"]["full_name"] == REPO
    assert run["status"] == "completed" and run["conclusion"] == "success"
    assert jobs["total_count"] == len(jobs["jobs"]) == 1
    job = jobs["jobs"][0]
    assert job["id"] == job_id and job["run_id"] == run_id and job["head_sha"] == SOURCE and job["run_attempt"] == 1
    assert job["name"] == "diagnose" and job["status"] == "completed" and job["conclusion"] == "success"
    assert all(step["status"] == "completed" and step["conclusion"] == "success" for step in job["steps"])
    assert artifacts["total_count"] == len(artifacts["artifacts"]) == 1
    artifact = artifacts["artifacts"][0]
    assert artifact["workflow_run"]["id"] == run_id and artifact["workflow_run"]["head_sha"] == SOURCE
    assert artifact["expired"] is False and artifact["size_in_bytes"] > 0 and artifact["digest"].startswith("sha256:")
    log = ROOT / (label + ".log")
    raw = log.read_bytes()
    assert SOURCE.encode() in raw and b"##[error]" not in raw
    lines = raw.decode("utf-8").splitlines()
    plain = [TIMESTAMP.sub("", line) for line in lines]
    found = {}
    for marker in markers:
        matches = [(index + 1, line.removeprefix(marker + " ")) for index, line in enumerate(plain)
                   if line.startswith(marker + " ")]
        assert len(matches) == 1, (label, marker, len(matches))
        number, text = matches[0]
        value = json.loads(text)
        if "commit" in value:
            assert value["commit"] == SOURCE
        assert value["scenario_completed"] is True and value["native_acceptance"] is False and value["main_window_bound"] is False
        assert value["schema"].endswith(".diagnostic.v1")
        found[marker] = dict(line=number, value=value)
    assert not any(re.match(r"M1_[A-Z_]*FAILURE ", line) for line in plain)
    exact_test = None
    if label == "settings-text":
        tests = [index + 1 for index, line in enumerate(plain) if line.strip() == "test " + SAFEARRAY + " ... ok"]
        summaries = [dict(line=index + 1, text=line.strip()) for index, line in enumerate(plain)
                     if re.match(r"test result: ok\. 1 passed; 0 failed; 0 ignored;", line.strip())]
        assert len(tests) == len(summaries) == 1
        exact_test = dict(name=SAFEARRAY, test_line=tests[0], **summaries[0], passed=1, failed=0, ignored=0)
    else:
        callbacks = found["M1_VERSIONS_DIAGNOSTIC"]["value"]["provider_callbacks"]
        assert [row["label"] for row in callbacks] == ["selected_add_is_idempotent", "required_selection", "second_selection"]
        assert all(type(row["command"]) is int and isinstance(row["before"], dict) and isinstance(row["after"], dict) for row in callbacks)
    return dict(run_id=run_id, run_attempt=1, run_number=run["run_number"], url=run["html_url"],
                workflow_path=run["path"], head_sha=SOURCE, head_branch=BRANCH, event="push",
                status=run["status"], conclusion=run["conclusion"], updated_at=run["updated_at"],
                job=dict(id=job_id, name=job["name"], url=job["html_url"], status=job["status"], conclusion=job["conclusion"],
                         started_at=job["started_at"], completed_at=job["completed_at"], steps=job["steps"]),
                markers=found, exact_safearray_test=exact_test, artifact=artifact, raw_log=descriptor(log),
                raw_metadata=[descriptor(ROOT / (label + suffix)) for suffix in ("-run.json", "-jobs.json", "-artifacts.json")],
                diagnostic_only=True, native_acceptance=False, main_window_bound=False)


def main():
    runs = {label: verify_one(label, expected) for label, expected in EXPECTED.items()}
    result = dict(schema="pianino.studio3187.block-i-focused-ci.v1", source_commit=SOURCE,
                  scope="Read-only GitHub Actions run/job source identity and raw-log diagnostic marker verification",
                  passed=True, runs=runs, no_workflow_dispatched=True, source_unchanged=True,
                  diagnostic_only=True, native_acceptance=False, production_acceptance=False,
                  full_workspace_test_count_claim=False, independent_artifact_readback_claim=False,
                  verifier=descriptor(Path(__file__)))
    target = ROOT / "focused-ci-summary.json"
    target.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(dict(passed=True, source_commit=SOURCE, runs={label: dict(run_id=row["run_id"],
          run_attempt=row["run_attempt"], conclusion=row["conclusion"], markers=list(row["markers"])) for label, row in runs.items()})))


if __name__ == "__main__":
    main()
