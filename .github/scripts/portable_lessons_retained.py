"""Bind an existing native T35 driver to one retained Portable; never rebuild it.

The original driver observes 100 owned process starts, Playing/Stopped and clean
exits with synthetic sources. It does not exercise physical input, audio, full
lessons or saved-review Return. Only this CI wrapper and its pins are new.
"""
import argparse
import csv
from hashlib import sha256
from itertools import product
import json
import math
import os
from pathlib import Path, PurePosixPath
import re
import stat
import subprocess
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[2]
REPO = "joker1228550/Pianino-Autoplay"
PACKAGE = "Pianino_Studio_3.18.7_Rust_Portable.zip"
PIN_FILE = "rust/baseline/portable-lessons-retained.json"
CI_FILES = (".github/workflows/pianino-portable-lessons-retained.yml",
            ".github/scripts/portable_lessons_retained.py",
            ".github/scripts/test_portable_lessons_retained.py", PIN_FILE,
            ".github/workflows/pianino-t23-retained-update.yml",
            "rust/progress/t23_retained/input.json",
            "rust/progress/t23_retained/retained.py",
            "rust/progress/t23_retained/test_retained.py",
            "rust/progress/t23_retained/README.md")
SOURCE_FILES = (".github/scripts/portable_lessons.py", ".github/scripts/portable_practice.py",
                "rust/progress/M1-hud/matrix.csv", "rust/baseline/tools/recognition_window.py",
                "rust/baseline/tools/portable_stock.py", "rust/baseline/tools/profile_corpus.py",
                "rust/baseline/tools/profile_plan.py", "Release3187Package/rust_contract.py")
IMPORT_DIRS = (".github/scripts", "Release3187Package", "rust/baseline/tools",
               "rust/progress/t23_retained")
TEXTURES = ("single", "chords", "repeats", "tempo", "legato")
LEVELS = ("beginner", "easy", "medium", "hard", "expert")
SPEEDS = (50, 70, 85, 100)
# Exact hashes of the existing source-bound synthetic generator, not new music.
FIXTURES = dict(zip(TEXTURES, (
    "d4db3ec6669b248c290ebab4480bddad716dba90d5c115c157929028fe5ca78b",
    "2cf01b36e3ad8eda46d014d572a3d8eb56783a9a0746ffc67df716c461993632",
    "b2aa1b4f220b8cb0e2edb95e1741cd8c4e5ff3457fe090dd9907a56a38171da3",
    "1fc6c7eff35c5c0c0e64ecb9aea1fd2b98656ceb91a04b4b15d0b5efac142908",
    "f996305d47ac9e0481eb4526b6853e8e384e0c653cb3f5862da12aa8242cbc4f"), strict=True))


def need(ok, message):
    if not ok:
        raise ValueError(message)


def digest(raw):
    return sha256(raw).hexdigest()


def parse(raw):
    def pairs(rows):
        result = {}
        for key, value in rows:
            need(key not in result, "Duplicate JSON field")
            result[key] = value
        return result
    return json.loads(raw, object_pairs_hook=pairs,
                      parse_constant=lambda _: need(False, "Nonfinite JSON value"))


def record(path):
    info = path.lstat()
    need(stat.S_ISREG(info.st_mode) and not getattr(info, "st_file_attributes", 0) & 0x400,
         "Evidence/input is not an ordinary file")
    hasher, count = sha256(), 0
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            count += len(chunk)
            hasher.update(chunk)
    need(count == info.st_size, "Evidence/input length changed during read")
    return dict(bytes=count, sha256=hasher.hexdigest())


def write(path, value):
    with path.open("x", encoding="utf-8", newline="\n") as out:
        json.dump(value, out, ensure_ascii=False, indent=2, allow_nan=False)
        out.write("\n")


def identity(value, length):
    need(type(value) is str and re.fullmatch("[a-f0-9]{" + str(length) + "}", value) is not None
         and value != "0" * length, "Missing or invalid published SHA pin")


def pins(value):
    need(type(value) is dict and value.get("binding_state") == "bound",
         "Retained input is UNBOUND; bind the actual successful final M0 before artifact access")
    need(set(value) == {"schema", "binding_state", "repository", "source_commit", "source_tree", "producer", "portable"}
         and value["schema"] == "pianino.retained-lessons.inputs.v2"
         and value["repository"] == REPO, "Wrong retained input source")
    identity(value["source_commit"], 40)
    identity(value["source_tree"], 40)
    p, z = value["producer"], value["portable"]
    need(type(p) is dict and set(p) == {
        "run_id", "run_attempt", "workflow_path", "native_job_id", "artifact_id", "artifact_name",
        "artifact_bytes", "artifact_sha256"}, "Wrong retained producer pin fields")
    need(type(z) is dict and set(z) == {"bytes", "sha256", "exe_sha256", "inventory_sha256"},
         "Wrong Portable pin fields")
    for number, limit in ((p["run_id"], 1 << 53), (p["run_attempt"], 1000),
                          (p["native_job_id"], 1 << 53), (p["artifact_id"], 1 << 53),
                          (p["artifact_bytes"], 1 << 30), (z["bytes"], 256 << 20)):
        need(type(number) is int and 0 < number <= limit, "Missing or invalid published numeric pin")
    need(p["workflow_path"] == ".github/workflows/pianino-rust3187-reference.yml"
         and p["artifact_name"] == f'windows-piano-proof-{p["run_id"]}-{p["run_attempt"]}',
         "Wrong retained producer identity")
    for key in (p["artifact_sha256"], z["sha256"], z["exe_sha256"], z["inventory_sha256"]):
        identity(key, 64)
    return value


def git(root, *args):
    return subprocess.run(["git", "-C", str(root), *args], check=True,
                          capture_output=True, timeout=30).stdout


def source_files(root, commit, names):
    rows = []
    for name in names:
        raw = git(root, "show", commit + ":" + name)
        path = root / name
        need(path.is_file() and not path.is_symlink() and path.read_bytes() == raw,
             "Source differs from Git: " + name)
        rows.append(dict(path=name, git_blob=git(root, "rev-parse", commit + ":" + name).decode().strip(),
                         bytes=len(raw), sha256=digest(raw)))
    return rows


def clean_inputs(root):
    need(not git(root, "diff", "HEAD", "--name-only").strip(), "Dirty tracked source/index differs from HEAD")
    need(not git(root, "ls-files", "--others", "--exclude-standard").strip(), "Untracked source/import input")
    need(not git(root, "ls-files", "--others", "--ignored", "--exclude-standard", "--", *IMPORT_DIRS).strip(),
         "Ignored untracked import input may shadow a bound helper")


def source_binding(root, proof_commit, pin):
    identity(proof_commit, 40)
    need(git(root, "rev-parse", "HEAD").decode().strip() == proof_commit, "Proof HEAD differs")
    clean_inputs(root)
    source, tree = pin["source_commit"], pin["source_tree"]
    need(git(root, "rev-parse", source + "^{tree}").decode().strip() == tree, "Producer source tree differs")
    git(root, "merge-base", "--is-ancestor", source, proof_commit)
    changed = set(git(root, "diff", "--name-only", source, proof_commit).decode().splitlines())
    need(changed == set(CI_FILES), "Retained proof changes more or fewer than its nine CI files")
    frozen = source_files(root, source, SOURCE_FILES)
    need(source_files(root, proof_commit, SOURCE_FILES) == frozen, "Helpers differ in proof HEAD")
    return dict(source_commit=source, source_tree=tree, proof_commit=proof_commit,
                proof_tree=git(root, "rev-parse", "HEAD^{tree}").decode().strip(),
                clean_inputs=True, ignored_import_directories=list(IMPORT_DIRS),
                frozen_helpers=frozen, proof_files=source_files(root, proof_commit, CI_FILES))


def producer(value, pin, proof_commit):
    p = pin["producer"]
    need(type(value) is dict and set(value) == {"schema", "repository", "proof_commit", "run", "jobs", "artifact"}
         and value["schema"] == "pianino.retained-lessons.producer.v1"
         and value["repository"] == REPO and value["proof_commit"] == proof_commit,
         "Producer API envelope differs")
    run = value["run"]
    need(run == dict(id=p["run_id"], run_attempt=p["run_attempt"], head_sha=pin["source_commit"],
                     tree_id=pin["source_tree"], path=p["workflow_path"], status="completed", conclusion="success",
                     repository=REPO, head_repository=REPO)
         and type(run.get("id")) is int and type(run.get("run_attempt")) is int,
         "Producer run is not exact successful M0")
    jobs = value["jobs"]
    need(type(jobs) is list and 0 < len(jobs) <= 100, "Producer jobs missing or unbounded")
    ids = set()
    for job in jobs:
        need(type(job) is dict and set(job) == {"id", "name", "status", "conclusion"}
             and type(job["id"]) is int and 0 < job["id"] < 1 << 53 and job["id"] not in ids
             and type(job["name"]) is str and 0 < len(job["name"]) <= 200
             and job["status"] == "completed" and job["conclusion"] in ("success", "skipped"),
             "Actual native M0 job missing, duplicate or failed")
        ids.add(job["id"])
    selected = [j for j in jobs if j["name"] == "verify"]
    need(selected == [dict(id=p["native_job_id"], name="verify", status="completed", conclusion="success")],
         "Actual native M0 job missing, duplicate or failed")
    a = value["artifact"]
    need(a == dict(id=p["artifact_id"], name=p["artifact_name"], size_in_bytes=p["artifact_bytes"],
                   digest="sha256:" + p["artifact_sha256"], expired=False,
                   workflow_run=dict(id=p["run_id"], head_sha=pin["source_commit"]))
         and a.get("expired") is False and type(a.get("id")) is int and type(a.get("size_in_bytes")) is int
         and type(a.get("workflow_run", {}).get("id")) is int, "Exact producer artifact differs")
    return selected[0]["id"]


def portable_bytes(path, pin):
    p = pin["producer"]
    need(path.lstat().st_size == p["artifact_bytes"] <= 1 << 30,
         "Original artifact size differs from bounded pin")
    need(record(path) == dict(bytes=p["artifact_bytes"], sha256=p["artifact_sha256"]),
         "Original artifact bytes differ from pin/API")
    with zipfile.ZipFile(path) as archive:
        items, names, total = archive.infolist(), set(), 0
        need(0 < len(items) <= 50000, "Artifact inventory bound")
        for item in items:
            name = item.filename.rstrip("/")
            parts = PurePosixPath(name)
            need(name and "\\" not in name and not parts.is_absolute()
                 and parts.as_posix() == name and not {".", ".."}.intersection(parts.parts)
                 and item.orig_filename == item.filename and name.casefold() not in names,
                 "Unsafe or duplicate artifact member")
            names.add(name.casefold())
            total += item.file_size
            need(not item.flag_bits & 1 and item.compress_type in (0, 8)
                 and stat.S_IFMT(item.external_attr >> 16) in (0, stat.S_IFREG, stat.S_IFDIR)
                 and item.file_size <= 256 << 20 and total <= 2 << 30, "Artifact member/expansion bound")
        matches = [i for i in items if i.filename == PACKAGE and not i.is_dir()]
        need(len(matches) == 1, "Exact Portable member missing or duplicated")
        need(archive.testzip() is None, "Artifact member CRC failed")
        raw = archive.read(matches[0])
    need(len(raw) == pin["portable"]["bytes"] and digest(raw) == pin["portable"]["sha256"],
         "Portable bytes differ from external pin")
    return raw


def contract_module():
    sys.path.insert(0, str(ROOT / "Release3187Package"))
    import rust_contract
    return rust_contract


def inspect_portable(raw, pin):
    contract = contract_module()
    value = contract.inspect_portable(raw, pin["portable"]["sha256"], pin["source_commit"], schema=contract.CURRENT_SCHEMA)
    need(len(value.files) == 15 and value.inventory_sha256 == pin["portable"]["inventory_sha256"]
         and digest(value.files["Pianino_Studio.exe"]) == pin["portable"]["exe_sha256"],
         "Exact fifteen-file Portable/EXE inventory differs")
    return value


def inventory(folder, files):
    entries = list(folder.rglob("*"))
    need({p.relative_to(folder).as_posix() for p in entries} == set(files) | {"fonts"},
         "Staged Portable inventory missing or extra members")
    for path in (folder, *entries):
        info = path.lstat()
        need(not path.is_symlink() and not getattr(info, "st_file_attributes", 0) & 0x400,
             "Staged Portable redirected member")
    wanted = {name: dict(bytes=len(raw), sha256=digest(raw)) for name, raw in sorted(files.items())}
    need({name: record(folder / name) for name in sorted(files)} == wanted, "Staged Portable bytes changed")
    return wanted


def plan():
    with (ROOT / "rust/progress/M1-hud/matrix.csv").open(encoding="utf-8-sig", newline="") as stream:
        rows = list(csv.DictReader(stream))
    result = [(r["texture"], int(r["tempo_percent"]), r["ceiling"].lower(), int(r["total_notes"])) for r in rows]
    need(len(result) == 100 and {r[:3] for r in result} == set(product(TEXTURES, SPEEDS, LEVELS)),
         "Exact source matrix coverage differs")
    return [r for texture in TEXTURES for r in result if r[0] == texture]


def lessons(value, grid, exe_sha, stdout, stderr, exit_code):
    need(type(exit_code) is int and exit_code == 0, "Actual native driver failed")
    need(set(value) == {"slot", "exe", "synthetic", "physical_input", "full_T35_accepted", "cases"}
         and value["slot"] == "A" and value["exe"] == exe_sha and value["synthetic"] is True
         and value["physical_input"] is False and value["full_T35_accepted"] is False,
         "Lesson scope or EXE receipt differs")
    rows = value["cases"]
    need(type(rows) is list and len(rows) == len(grid) == 100, "Missing or extra lesson case")
    for row, (texture, speed, level, notes) in zip(rows, grid, strict=True):
        need(set(row) == {"texture", "speed", "level", "notes", "human", "source", "start_to_probe_ms"}
             and (row["texture"], row["speed"], row["level"], row["notes"]) == (texture, speed, level, notes)
             and type(row["speed"]) is type(row["notes"]) is type(row["human"]) is int
             and 0 < row["human"] < notes and row["source"] == FIXTURES[texture]
             and type(row["start_to_probe_ms"]) in (int, float)
             and math.isfinite(row["start_to_probe_ms"]) and row["start_to_probe_ms"] > 0,
             "Lesson case identity, source or observed metric differs")
    lines = stdout.decode("utf-8", "strict").splitlines()
    need([l for l in lines if l.startswith("T35 ")] == [f"T35 A {t} {s} {l}" for t, s, l, _ in grid],
         "Actual driver coverage log differs")
    need([l for l in lines if l.startswith("PORTABLE_LESSONS_PASS")] ==
         [f"PORTABLE_LESSONS_PASS A 100 starts and stops {exe_sha}"]
         and b"Traceback (most recent call last)" not in stderr, "Native completion marker missing or ambiguous")
    return dict(cases=100, starts=100, stops=100, clean_exits=100, ignored=0,
                textures=5, speeds=4, levels=5, synthetic=True, physical_input=False,
                physical_sound=False, saved_review_return_exercised=False, full_T35_accepted=False)


def verify(output, work, pin, closure):
    raw = portable_bytes(work / "source-artifact.zip", pin)
    package = inspect_portable(raw, pin)
    wanted = inventory(work / "slots/Студия A", package.files)
    need(parse((output / "source-binding.json").read_bytes()) == closure, "Retained source binding drift")
    producer(parse((output / "producer-api.json").read_bytes()), pin, closure["proof_commit"])
    need(parse((output / "inventory-before.json").read_bytes()) == wanted, "Pre-launch inventory receipt drift")
    need(parse((output / "inventory-after.json").read_bytes()) == wanted, "Post-exit inventory receipt drift")
    for texture, sha in FIXTURES.items():
        need(digest((work / "slots/Уроки A" / (texture + ".mid")).read_bytes()) == sha,
             "Synthetic source changed after native driver")
    logs = {name: record(output / name) for name in ("lessons.json", "stdout.log", "stderr.log", "exit.json")}
    counts = lessons(parse((output / "lessons.json").read_bytes()), plan(), pin["portable"]["exe_sha256"],
                     (output / "stdout.log").read_bytes(), (output / "stderr.log").read_bytes(),
                     parse((output / "exit.json").read_bytes())["code"])
    return dict(schema="pianino.retained-lessons.result.v1", passed=True, **counts,
                source_commit=pin["source_commit"], source_tree=pin["source_tree"], proof_commit=closure["proof_commit"],
                producer=pin["producer"], portable=pin["portable"], portable_files=15,
                rebuilt=False, production_changed=False, fixture_sha256=FIXTURES, evidence=logs,
                source_binding=record(output / "source-binding.json"),
                producer_api=record(output / "producer-api.json"),
                inventory_before=record(output / "inventory-before.json"),
                inventory_after=record(output / "inventory-after.json"))


def run(work, output, pin, closure):
    need(sys.platform == "win32", "Actual native lesson driver requires Windows")
    need(not output.exists(), "Native evidence directory already exists")
    output.mkdir()
    write(output / "source-binding.json", closure)
    api = parse((work / "producer-api.json").read_bytes())
    producer(api, pin, closure["proof_commit"])
    write(output / "producer-api.json", api)
    raw = portable_bytes(work / "source-artifact.zip", pin)
    package = inspect_portable(raw, pin)
    archive = work / PACKAGE
    with archive.open("xb") as out:
        out.write(raw)
    slots = work / "slots"
    slots.mkdir()
    sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
    from portable_stock import stage_portable
    staged = stage_portable(archive, slots / "Студия A", pin["source_commit"])
    need(staged.sha256 == package.sha256, "Stager selected another Portable")
    write(output / "inventory-before.json", inventory(slots / "Студия A", package.files))
    command = [sys.executable, "-B", str(ROOT / SOURCE_FILES[0]), str(slots), "A", str(output / "lessons.json")]
    with (output / "stdout.log").open("xb") as stdout, (output / "stderr.log").open("xb") as stderr:
        process = subprocess.Popen(command, cwd=ROOT, stdout=stdout, stderr=stderr,
                                   env=dict(os.environ, PYTHONUTF8="1", PYTHONDONTWRITEBYTECODE="1"))
        try:
            code = process.wait(timeout=20 * 60)
        except subprocess.TimeoutExpired:
            subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                           capture_output=True, timeout=15, check=False)
            process.wait(timeout=15)
            code = "timeout"
    write(output / "exit.json", dict(code=code))
    write(output / "inventory-after.json", inventory(slots / "Студия A", package.files))
    need(code == 0, "Actual native lesson driver failed; inspect retained logs")
    result = verify(output, work, pin, closure)
    write(output / "result.json", result)
    print(json.dumps(dict(passed=True, cases=100, source_commit=pin["source_commit"], rebuilt=False)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("preflight", "run", "verify"))
    parser.add_argument("--proof-commit", required=True)
    parser.add_argument("--work", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    pin = pins(parse((ROOT / PIN_FILE).read_bytes()))
    closure = source_binding(ROOT, args.proof_commit, pin)
    if args.mode == "preflight":
        print(json.dumps(dict(pins_complete=True, frozen_helpers=len(SOURCE_FILES), proof_commit=args.proof_commit)))
        return
    need(args.work is not None and args.output is not None, "Work/output directories required")
    work, output = args.work.absolute(), args.output.absolute()
    if args.mode == "run":
        run(work, output, pin, closure)
    else:
        actual = verify(output, work, pin, closure)
        need(parse((output / "result.json").read_bytes()) == actual, "Retained aggregate/evidence drift")
        print(json.dumps(dict(independent_readback=True, cases=100, passed=True)))


if __name__ == "__main__":
    main()
