"""Detached T23 delivery readback; never execute Studio or a native helper.

The original native trial and its receipt reader remain byte-identical. Only
the extra helper-test log contract is corrected: exactly 59 named successes
and the one source-bound selector child entry remain separately accounted.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PurePosixPath
import re
import stat
import subprocess
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[3]
BASE = "fb6607c18674e1bbe8c3e3641589d4082f574349"
TREE = "cc187a954f4becfdad69d9610ed5866de5e72e05"
PIN = "rust/progress/t23_delivery/input.json"
FILES = (".github/workflows/pianino-t23-retained-delivery.yml", PIN,
         "rust/progress/t23_delivery/delivery.py", "rust/progress/t23_delivery/test_delivery.py",
         "rust/progress/t23_delivery/README.md")
CHILD = "selector::tests::child"
PARENT = "selector::tests::interrupted_pointer_and_rollback_recover_from_the_ledger"


def need(ok, why):
    if not ok:
        raise ValueError(why)


def exact(value, expected, why):
    need(type(value) is type(expected), why + " type differs")
    if isinstance(expected, dict):
        need(value.keys() == expected.keys(), why + " fields differ")
        for key in expected:
            exact(value[key], expected[key], why + "." + key)
    elif isinstance(expected, list):
        need(len(value) == len(expected), why + " length differs")
        for a, b in zip(value, expected):
            exact(a, b, why)
    else:
        need(value == expected, why + " differs")


def digest(raw):
    return sha256(raw).hexdigest()


def parse(raw):
    need(len(raw) <= 2 << 20, "JSON bound")
    def pairs(rows):
        result = {}
        for key, value in rows:
            need(key not in result, "Duplicate JSON field")
            result[key] = value
        return result
    return json.loads(raw, object_pairs_hook=pairs,
                      parse_constant=lambda _: need(False, "Nonfinite JSON"))


def read(path, maximum):
    info = path.lstat()
    need(stat.S_ISREG(info.st_mode) and not getattr(info, "st_file_attributes", 0) & 0x400
         and 0 < info.st_size <= maximum, "Nonordinary or unbounded input")
    raw = path.read_bytes()
    need(len(raw) == info.st_size, "Input changed during read")
    return raw


def save(path, value):
    with path.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(value, stream, indent=2, ensure_ascii=False, allow_nan=False)
        stream.write("\n")


def git(root, *args):
    return subprocess.run(["git", "-C", str(root), *args], check=True,
                          capture_output=True, timeout=30).stdout


def pins():
    value = parse(read(ROOT / PIN, 64 << 10))
    exact([value["schema"], value["scope"], value["repository"], value["original_commit"], value["original_tree"]],
          ["pianino.t23-delivery.inputs.v1", "readback-only-no-native-replay", "joker1228550/Pianino-Autoplay", BASE, TREE],
          "retained source pin")
    exact([value["original_run"], value["original_attempt"], value["original_conclusion"]],
          [51772484318, 1, "failure"], "original outcome pin")
    helper = value["helper_tests"]
    exact({k: helper[k] for k in ("passed", "failed", "ignored", "measured", "filtered")},
          dict(passed=59, failed=0, ignored=1, measured=0, filtered=0), "fixed helper coverage")
    statuses = helper["statuses"]
    need(type(statuses) is dict and len(statuses) == 60
         and {name for name, status in statuses.items() if status == "ignored"} == {CHILD}
         and sum(status == "ok" for status in statuses.values()) == 59
         and statuses.get(PARENT) == "ok" and value["required_parent"] == PARENT,
         "Exact parent/child helper status manifest absent")
    need(set(value["artifacts"]) == {"binding", "packages", "native"}, "Expected all three original artifacts")
    return value


def source(root, commit):
    need(re.fullmatch("[a-f0-9]{40}", commit or "") is not None, "Exact reader commit required")
    need(git(root, "rev-parse", "HEAD").decode().strip() == commit, "Reader HEAD differs")
    need(not git(root, "diff", "HEAD", "--name-only").strip(), "Dirty reader source/index")
    need(not git(root, "ls-files", "--others", "--exclude-standard").strip(), "Untracked reader source")
    need(not git(root, "ls-files", "--others", "--ignored", "--exclude-standard", "--", "rust/progress/t23_delivery").strip(),
         "Ignored reader import input")
    git(root, "merge-base", "--is-ancestor", BASE, commit)
    need(set(git(root, "diff", "--name-only", BASE, commit).decode().splitlines()) == set(FILES),
         "Reader successor changes more than five new files")
    rows = []
    for name in FILES:
        raw = read(root / name, 2 << 20)
        need(raw == git(root, "show", commit + ":" + name), "Reader source differs from Git")
        rows.append(dict(path=name, bytes=len(raw), sha256=digest(raw),
                         git_blob=git(root, "rev-parse", commit + ":" + name).decode().strip()))
    return dict(commit=commit, tree=git(root, "rev-parse", "HEAD^{tree}").decode().strip(), files=rows)


def producer(value, pin, commit):
    exact([value["schema"], value["reader_commit"], value["repository"]],
          ["pianino.t23-delivery.producer.v1", commit, pin["repository"]], "producer envelope")
    exact(value["run"], dict(id=pin["original_run"], run_attempt=1, head_sha=BASE, tree_id=TREE,
          path=pin["original_workflow"], status="completed", conclusion="failure",
          repository=pin["repository"], head_repository=pin["repository"]), "original failed run")
    jobs = value["jobs"]
    need(type(jobs) is list and len(jobs) == 3 and len({j["name"] for j in jobs}) == 3, "Ambiguous original jobs")
    for job in jobs:
        wanted = pin["jobs"][job["name"]]
        exact([job["id"], job["status"], job["conclusion"]],
              [wanted["id"], "completed", wanted["conclusion"]], "original job outcome")
    windows = next(j for j in jobs if j["name"] == "windows")
    steps = windows["steps"]
    native = [s for s in steps if s["name"] == "Execute all 13 original native startup recovery trials on A and B"]
    need(len(native) == 1 and native[0]["status"] == "completed"
         and native[0]["conclusion"] == "success", "Original native trial did not succeed")
    failed = [s["name"] for s in steps if s["conclusion"] == "failure"]
    exact(failed, ["Read back original native evidence and unchanged inputs on Windows"], "original failure scope")
    exact(value["artifacts"], pin["artifacts"], "original artifact metadata")
    return value


def extract(path, expected, directory):
    raw = read(path, expected["size_in_bytes"])
    need(len(raw) == expected["size_in_bytes"] and "sha256:" + digest(raw) == expected["digest"], "Original artifact bytes differ")
    directory.mkdir(parents=True, exist_ok=True)
    rows, names, total = [], set(), 0
    with zipfile.ZipFile(path) as archive:
        entries = archive.infolist()
        need(0 < len(entries) <= 10000, "Artifact entry bound")
        for item in entries:
            name = item.filename.rstrip("/"); relative = PurePosixPath(name)
            need(name and "\\" not in name and ":" not in name and not relative.is_absolute()
                 and relative.as_posix() == name and not {".", ".."}.intersection(relative.parts)
                 and name.casefold() not in names and item.orig_filename == item.filename, "Unsafe or duplicate artifact path")
            names.add(name.casefold()); total += item.file_size
            need(not item.flag_bits & 1 and item.compress_type in (0, 8)
                 and stat.S_IFMT(item.external_attr >> 16) in (0, stat.S_IFREG, stat.S_IFDIR)
                 and item.file_size <= 128 << 20 and total <= 512 << 20, "Artifact expansion/type bound")
        for item in entries:
            if item.is_dir():
                continue
            data = archive.read(item)
            path = directory / item.filename
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("xb") as stream:
                stream.write(data)
            rows.append(dict(path=item.filename, bytes=len(data), sha256=digest(data)))
    return dict(artifact=expected, crc_verified=True, expanded_bytes=total, files=rows)


def helper_tests(raw, expected):
    text = raw.decode("utf-8-sig")
    summaries = re.findall(r"^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;", text, re.M)
    exact(summaries, [("59", "0", "1", "0", "0")], "helper terminal coverage")
    rows = re.findall(r"^test (\S+) \.\.\. (ok|ignored|FAILED)\r?$", text, re.M)
    need(len(rows) == 60 and len(dict(rows)) == 60, "Missing or duplicate helper test row")
    exact(dict(rows), expected["statuses"], "exact helper test names/statuses")
    need(dict(rows).get(PARENT) == "ok" and dict(rows).get(CHILD) == "ignored", "Child/parent scope differs")
    need(len(raw) == expected["bytes"] and digest(raw) == expected["sha256"], "Original helper log bytes differ")
    return dict(passed=59, failed=0, ignored=1, ignored_tests=[CHILD], required_parent_passed=True,
                statuses=expected["statuses"], child_ignored_counted_as_pass=False,
                separate_child_stdout_retained=False)


def original_reader(original, work, output, mode):
    need(git(original, "rev-parse", "HEAD").decode().strip() == BASE
         and git(original, "rev-parse", "HEAD^{tree}").decode().strip() == TREE, "Original source HEAD/tree differs")
    if mode == "binding":
        code = ("import json,sys; from pathlib import Path; "
                "sys.path.insert(0, 'rust/progress/t23_retained'); import retained; "
                "print(json.dumps(retained.verify_binding(Path(sys.argv[1]),sys.argv[2]),sort_keys=True))")
        command = [sys.executable, "-B", "-c", code, str(work), BASE]
    else:
        command = [sys.executable, "-B", str(original / ".github/scripts/rust_candidate_receipt.py"),
                   "--proof", str(work / "proof/rust-candidate-check.json"), "--packages", str(work / "packages"),
                   "--commit", BASE, "--application-pins", str(work / "binding/application-pins.json")]
    result = subprocess.run(command, cwd=original, capture_output=True, timeout=180)
    (output / ("original-" + mode + ".stdout")).write_bytes(result.stdout)
    (output / ("original-" + mode + ".stderr")).write_bytes(result.stderr)
    need(result.returncode == 0 and not result.stderr and 0 < len(result.stdout) <= 2 << 20,
         "Unchanged original " + mode + " reader refused")
    return parse(result.stdout)


def verify(work, original, output, reader_commit, reader_source):
    pin = pins()
    need(not output.exists(), "New readback output required")
    output.mkdir()
    metadata = producer(parse(read(work / "producer-api.json", 2 << 20)), pin, reader_commit)
    save(output / "producer-api.json", metadata)
    unpacked = work / "unpacked"
    need(not unpacked.exists(), "New extraction directory required")
    archives = {role: extract(work / (role + ".zip"), pin["artifacts"][role],
                             unpacked if role == "native" else unpacked / role)
                for role in ("binding", "packages", "native")}
    save(output / "archive-readback.json", archives)
    binding = original_reader(original, unpacked, output, "binding")
    summary = original_reader(original, unpacked, output, "native")
    saved = parse(read(unpacked / "proof/rust-candidate-summary.json", 2 << 20))
    exact(summary, saved, "unchanged native summary")
    required = dict(native_trials=13, observations=21, raw_states=37, job_crash_boundaries=3,
                    native_frames=3, clean_exits=10, profile_inventories=9, source_files=45)
    exact({key: summary[key] for key in required}, required, "actual original native coverage")
    helper = helper_tests(read(unpacked / "helpers/native-tests.log", 64 << 10), pin["helper_tests"])
    source = binding["source"]
    exact([source["proof_commit"], source["proof_tree"]], [BASE, TREE], "original binding source")
    need(sum(len(source[key]) for key in ("legacy_sources", "control_sources", "ci_sources")) == 457,
         "Original complete source closure missing")
    for row in reader_source["files"]:
        target = output / "reader-source" / row["path"]
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(read(ROOT / row["path"], 2 << 20))
    result = dict(schema="pianino.t23-retained.corrected-delivery.v1", passed=True,
                  scope="readback-only-no-native-replay", reader_source=reader_source,
                  original_run=pin["original_run"], original_commit=BASE, original_overall_conclusion="failure",
                  original_windows_job_conclusion="failure", original_delivery_job_conclusion="skipped",
                  original_failure_preserved=True, original_failure_log_reference_sha256=pin["original_windows_log_sha256"],
                  original_failure_log_refetched_here=False,
                  native_summary=summary, helper_tests=helper, original_source_files_verified=457,
                  original_artifacts={role: archives[role]["artifact"] for role in archives},
                  source_and_packets_unchanged=True, unchanged_original_binding_reader_exit=0,
                  unchanged_original_native_reader_exit=0, native_trials_repeated=0,
                  pe_executions_here=0, application_rebuilt=False, publisher_key_used=False,
                  production_acceptance=False, physical_acceptance=False, strict_t34_accepted=False, full_tz_accepted=False)
    save(output / "result.json", result)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("preflight", "verify"))
    parser.add_argument("--reader-commit", required=True)
    parser.add_argument("--original", type=Path)
    parser.add_argument("--work", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    pins()
    receipt = source(ROOT, args.reader_commit)
    if args.mode == "verify":
        need(all(x is not None for x in (args.original, args.work, args.output)), "Original checkout and fresh work/output required")
        receipt = verify(args.work.resolve(), args.original.resolve(), args.output.resolve(), args.reader_commit, receipt)
    print(json.dumps(receipt, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
