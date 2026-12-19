"""Read the supplemental K focused artifact without running downloaded programs."""
import argparse
import importlib
import json
from pathlib import Path
import re
import sys

from k_artifact_readback import checked_sources, marked_summary, trusted_primitives


REPOSITORY = "joker1228550/Pianino-Autoplay"
BRANCH = "implementation/neon-studio-20261207"
WORKFLOW = ".github/workflows/pianino-draft-transfer-focused.yml"


def run(args):
    repo = args.repo.resolve(strict=True)
    commit = args.commit
    assert re.fullmatch("[0-9a-f]{40}", commit)
    assert not args.output.exists() and not args.retained.exists()
    helper, helper_descriptor = trusted_primitives(repo, commit)
    api = json.loads(args.run.read_bytes())
    jobs = json.loads(args.jobs.read_bytes())
    assert api["id"] == args.run_id and api["run_attempt"] == 1
    assert api["path"] == WORKFLOW and api["repository"]["full_name"] == REPOSITORY
    assert api["head_sha"] == commit and api["head_branch"] == BRANCH
    assert api["status"] == "completed" and api["conclusion"] == "success"
    assert jobs["total_count"] == len(jobs["jobs"]) == 1
    job = jobs["jobs"][0]
    assert job["name"] == "focused" and job["run_id"] == api["id"]
    assert job["head_sha"] == commit and job["run_attempt"] == api["run_attempt"]
    assert job["status"] == "completed" and job["conclusion"] == "success"
    workflow = dict(run_id=api["id"], source_commit=commit, attempt=api["run_attempt"],
        workflow_path=WORKFLOW, repository_id=api["repository"]["id"], head_branch=BRANCH,
        url=api["html_url"], conclusion="success",
        jobs=[{key: job[key] for key in ("id", "name", "status", "conclusion", "run_id", "head_sha", "run_attempt")}])
    artifact = json.loads(args.metadata.read_bytes())
    bound = artifact["workflow_run"]
    assert artifact["name"] == f"pianino-draft-transfer-focused-{api['id']}-{api['run_attempt']}"
    assert bound["id"] == api["id"] and bound["head_sha"] == commit and bound["head_branch"] == BRANCH
    assert bound["repository_id"] == bound["head_repository_id"] == api["repository"]["id"]
    assert re.fullmatch("sha256:[0-9a-f]{64}", artifact["digest"])
    inventory = helper.extract(args.archive, args.directory, artifact)
    assert not args.inventory.exists()
    args.inventory.write_text(json.dumps(inventory, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    python_sources = helper.trusted_python_sources(repo, commit)
    sys.path.insert(0, str(repo / "rust/baseline/tools"))
    reader = importlib.import_module("draft_transfer_receipt")
    relative = "window/draft-transfer/check.json"
    path = args.directory / relative
    proof = json.loads(path.read_bytes())
    git_sources = checked_sources(helper, repo, commit, proof["source_files"], reader.SOURCE_FILES, has_sizes=False)
    exe, worker = args.directory / "bin/pianino-neon.exe", args.directory / "bin/pianino-profile.exe"
    summary = reader.verify(path, exe, worker, commit)
    for stem in ("window", "readback"):
        logs = args.directory / "logs"
        assert (logs / (stem + ".exit.txt")).read_text(encoding="utf-8-sig").strip() == "exit_code=0"
        stdout = (logs / (stem + ".stdout.log")).read_text(encoding="utf-8-sig")
        if stem == "window":
            marked_summary(stdout, "PIANINO_DRAFT_TRANSFER_PASS ", summary)
        else:
            assert json.loads(stdout) == summary
    inputs = json.loads((args.directory / "inputs.json").read_bytes())
    for flag in ("full_corpus", "user_playlist", "physical_input", "physical_sound", "physical_game",
                 "production_acceptance", "portable_built"):
        assert inputs[flag] is False
    retained, binaries = [], []
    args.retained.mkdir(parents=True)
    for row in inventory["members"]:
        raw = helper.checked_file(args.directory, row)
        if row["file"].startswith("bin/"):
            assert row["file"] in ("bin/pianino-neon.exe", "bin/pianino-profile.exe")
            binaries.append(row)
            continue
        assert Path(row["file"]).suffix.lower() not in (".exe", ".dll", ".zip")
        destination = args.retained / row["file"]
        destination.parent.mkdir(parents=True, exist_ok=True)
        with destination.open("xb") as stream:
            stream.write(raw)
        assert helper.checked_file(args.retained, row) == raw
        retained.append(row)
    assert {row["file"] for row in binaries} == {"bin/pianino-neon.exe", "bin/pianino-profile.exe"}
    report = dict(schema="pianino.studio3187.block-k-focused-readback.v1", passed=True,
        source_commit=commit, workflow=workflow, artifact=artifact,
        artifact_archive=helper.record(args.archive), artifact_inventory=helper.record(args.inventory),
        reused_readback_primitives=helper_descriptor, python_sources_before_execution=python_sources,
        summary=summary, git_sources=git_sources, receipt=helper.record(path, relative),
        retained_files=retained, retained_binary_descriptors=binaries,
        artifact_programs_executed_locally=False,
        scope="Supplemental exact-source focused route; the main native proof separately binds the actual Portable binaries.",
        production_acceptance=False)
    with args.output.open("x", encoding="utf-8", newline="\n") as stream:
        stream.write(json.dumps(report, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps(dict(passed=True, run_id=api["id"], source_commit=commit,
        summary=summary, git_source_files=len(git_sources), retained_files=len(retained)), ensure_ascii=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--run-id", required=True, type=int)
    for name in ("repo", "run", "jobs", "metadata", "archive", "directory", "retained", "inventory", "output"):
        parser.add_argument("--" + name, required=True, type=Path)
    run(parser.parse_args())
