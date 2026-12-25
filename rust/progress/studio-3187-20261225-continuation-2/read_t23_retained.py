"""Independent artifact/source envelope and unchanged T23 reader replay.

Reads the retained artifacts; executes only the Git-bound Python receipt reader.
Does not import the new retained wrapper, run a PE, or rebuild the application.
"""
import argparse
import hashlib
import json
import re
import stat
import subprocess
import sys
import zipfile
from pathlib import Path, PurePosixPath

PROOF = "fb6607c18674e1bbe8c3e3641589d4082f574349"
PRODUCT = "934dd23f07d90e4fc9f4ef4d8bef770670bcd4bb"
BASE = "1fd9b831237d701647808b6e73ddc881663e1d22"
RUN = 51772484318


def need(value, why):
    if not value:
        raise ValueError(why)


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def read(path):
    return json.loads(path.read_bytes())


def git(root, *args):
    return subprocess.check_output(["git", "-C", str(root), *args])


def inspect(work, source):
    api = read(work / "final-artifacts.json")["artifacts"]
    by_id = {row["id"]: row for row in api}
    archives = []
    for name, artifact_id, folder in (
        ("binding", 17842619486, "binding"),
        ("packages", 17842983205, "packages"),
        ("native", 17843911828, ""),
    ):
        path = work / (name + ".zip")
        raw = path.read_bytes()
        row = by_id[artifact_id]
        need(row["size_in_bytes"] == len(raw) and row["digest"] == "sha256:" + sha(raw), "Artifact API identity differs")
        need(row["workflow_run"]["id"] == RUN and row["workflow_run"]["head_sha"] == PROOF, "Artifact producer differs")
        count = expanded = 0
        with zipfile.ZipFile(path) as archive:
            entries = archive.infolist()
            need(len({entry.filename for entry in entries}) == len(entries), "Duplicate ZIP entry")
            need(archive.testzip() is None, "ZIP CRC failure")
            for entry in entries:
                relative = PurePosixPath(entry.filename)
                need(not relative.is_absolute() and ".." not in relative.parts and "\\" not in entry.filename, "Unsafe archive path")
                need(not stat.S_ISLNK(entry.external_attr >> 16), "Archive symlink")
                if entry.is_dir():
                    continue
                content = archive.read(entry)
                local = work / "raw" / folder / entry.filename
                need(not local.is_symlink() and local.read_bytes() == content, "Extracted artifact differs")
                count += 1
                expanded += len(content)
        archives.append(dict(role=name, artifact_id=artifact_id, bytes=len(raw), sha256=sha(raw), files=count, expanded_bytes=expanded))

    binding = read(work / "raw/binding/binding.json")
    need(binding["proof_commit"] == PROOF and binding["source"]["product_source_commit"] == PRODUCT, "Binding source differs")
    checked = set()
    counts = {}
    for group, commit in (("legacy_sources", PRODUCT), ("control_sources", BASE), ("ci_sources", PROOF)):
        rows = binding["source"][group]
        counts[group] = len(rows)
        for row in rows:
            path = row["path"]
            raw = (work / "raw/binding/source" / path).read_bytes()
            need(len(raw) == row["bytes"] and sha(raw) == row["sha256"], "Source manifest bytes differ")
            need(raw == git(source, "show", commit + ":" + path), "Source differs from exact Git commit")
            need(git(source, "rev-parse", commit + ":" + path).decode().strip() == row["git_blob"], "Source Git blob differs")
            checked.add(path)

    reader = source / ".github/scripts/rust_candidate_receipt.py"
    need(reader.read_bytes() == git(source, "show", PRODUCT + ":.github/scripts/rust_candidate_receipt.py"), "Original reader modified")
    # Its local import/runtime closure is the same source used by the original native producer.
    for row in binding["source"]["legacy_sources"]:
        need((source / row["path"]).read_bytes() == git(source, "show", PRODUCT + ":" + row["path"]), "Local original reader closure differs")
    command = [sys.executable, "-B", str(reader), "--proof", str(work / "raw/proof/rust-candidate-check.json"),
               "--packages", str(work / "raw/packages"), "--commit", PROOF,
               "--application-pins", str(work / "raw/binding/application-pins.json")]
    replay = subprocess.run(command, cwd=source, capture_output=True, check=False)
    need(replay.returncode == 0 and not replay.stderr, "Original T23 reader failed")
    summary = json.loads(replay.stdout)
    need(summary == read(work / "raw/proof/rust-candidate-summary.json"), "Original reader and native summary differ")
    need(summary == read(work / "root-original-reader.json"), "Separate original root replay differs")

    raw_tests = (work / "raw/helpers/native-tests.log").read_bytes()
    test_text = raw_tests.decode("utf-8-sig")
    results = re.findall(r"^test ([\w:]+) \.\.\. (ok|ignored|FAILED)\r?$", test_text, re.M)
    need(len(results) == 60 and len({name for name, _ in results}) == 60, "Native test identities incomplete")
    ignored = [name for name, status in results if status == "ignored"]
    need(ignored == ["selector::tests::child"] and sum(status == "ok" for _, status in results) == 59, "Native helper status differs")
    need(("selector::tests::interrupted_pointer_and_rollback_recover_from_the_ledger", "ok") in results, "Crash-parent test missing")
    need(re.findall(r"^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;", test_text, re.M)
         == [("59", "0", "1", "0", "0")], "Native helper summary differs")
    selector = git(source, "show", PRODUCT + ":Release3187Upgrade/Rust/selector.rs")
    need(b'#[ignore]\n    fn child()' in selector and b'.args(["--ignored", "--exact", "selector::tests::child"])' in selector,
         "Ignored child no longer matches the original subprocess fixture")

    jobs = read(work / "final-jobs.json")["jobs"]
    job_states = [{key: job[key] for key in ("id", "name", "status", "conclusion")} for job in jobs]
    need(sorted(job["conclusion"] for job in jobs) == ["failure", "skipped", "success"], "Original terminal outcomes changed")
    return dict(schema="pianino.t23-root-retained-readback.v1", producer_run=RUN, proof_commit=PROOF,
                product_commit=PRODUCT, raw_artifacts=archives, source_groups=counts, unique_source_files=len(checked),
                original_reader_sha256=sha(reader.read_bytes()), original_reader_exit_code=replay.returncode,
                original_reader_stdout_sha256=sha(replay.stdout), original_summary=summary,
                native_helper_tests=dict(passed=59, failed=0, ignored=1, ignored_names=ignored,
                                        ignored_counted_as_pass=False, crash_parent_passed=True,
                                        raw_sha256=sha(raw_tests), exact_selector_sha256=sha(selector)),
                original_job_states=job_states, original_wrapper_failure_preserved=True,
                new_wrapper_imported=False, pe_executed=False, app_rebuilt=False,
                production_update_or_full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--work", required=True, type=Path)
    parser.add_argument("--source", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    result = inspect(args.work.resolve(), args.source.resolve())
    args.output.write_text(json.dumps(result, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(json.dumps(dict(verified=True, source_files=result["unique_source_files"], archives=len(result["raw_artifacts"]),
                         native_trials=result["original_summary"]["native_trials"], helper_tests=result["native_helper_tests"])) )


if __name__ == "__main__":
    main()
