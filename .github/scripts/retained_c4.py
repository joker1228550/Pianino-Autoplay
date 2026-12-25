"""Shared retained C4 input binding; no rebuild, activation, model or music fetch.

This narrows the existing retained-lessons artifact/source/Portable guards for
multiple consumer proofs. Producer and strict native assertions stay unchanged.
"""
import argparse
import ast
from hashlib import sha256
import json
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
PIN_FILE = "rust/baseline/retained-c4.json"
CI_FILES = (
    ".github/scripts/retained_c4.py",
    ".github/scripts/retained_c4_download.js",
    ".github/scripts/portable_resources_retained.py",
    ".github/scripts/test_retained_c4.py",
    ".github/workflows/pianino-portable-resources-retained.yml",
    PIN_FILE,
)
SOURCE_FILES = (
    "rust/baseline/tools/diagnostic_close_cycles.py",
    "rust/baseline/tools/diagnostic_cycle_receipt.py",
    "rust/baseline/tools/diagnostic_export_window.py",
    "rust/baseline/tools/diagnostic_export_receipt.py",
    "rust/baseline/tools/portable_mixed_soak.py",
    "rust/baseline/tools/portable_zip_receipt.py",
    "rust/baseline/tools/portable_stock.py",
    "Release3187Package/rust_contract.py",
    ".github/scripts/rust_candidate_receipt.py",
)
IMPORT_DIRS = (".github/scripts", "Release3187Package", "rust/baseline/tools")

# Explicit successor to the failed ordinary-Assist capture. The original
# pin-only contract remains the default. This amendment has one source and
# one failed proof ancestor; it never changes the package or native assertions.
HOME_OBSERVATION_SOURCE = "7aa6df9a2e019d92c2da4829b996759d257d6737"
HOME_OBSERVATION_TREE = "bb843050286480d9034ab9c9a9184d1a3bcfc06a"
HOME_OBSERVATION_FAILED_PROOF = "591628392bd2fd5522038181df40509ceb208dd1"
HOME_OBSERVATION_FAILED_RUN = 51853010079
HOME_OBSERVATION_READER = "rust/baseline/tools/assist_owner_receipt.py"
HOME_OBSERVATION_FILES = (
    ".github/scripts/retained_c4.py",
    ".github/scripts/test_retained_c4.py",
    "rust/baseline/tools/assist_owner_window.py",
    "rust/baseline/tools/test_assist_owner_receipt.py",
    HOME_OBSERVATION_READER,
)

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
         and value["schema"] == "pianino.retained-c4.inputs.v1"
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


def reader_provenance_only(previous, current):
    """Allow only source_binding's body/docstring to differ in the reader."""
    trees = [ast.parse(raw, filename=HOME_OBSERVATION_READER, type_comments=True)
             for raw in (previous, current)]
    for tree in trees:
        matches = [node for node in tree.body
                   if isinstance(node, ast.FunctionDef) and node.name == "source_binding"]
        need(len(matches) == 1, "Home-observation reader must retain exactly one source_binding function")
        # Arguments, annotations, decorators, imports, constants, every other
        # function and every native assertion still participate in comparison.
        matches[0].body = []
    need(ast.dump(trees[0], include_attributes=False) == ast.dump(trees[1], include_attributes=False),
         "Home-observation reader changed outside source_binding provenance")


def home_observation_amendment(root, proof_commit, pin, changed):
    """Record the bounded harness successor without relabelling its failure.

    Home has no Training state and observes review_busy=-1. The capture's
    original unconditional expectation of zero therefore rejected Home before
    ordinary Assist admission. Training's busy checks and independent native
    assertions remain unchanged; the reader records the explicit harness
    provenance separately from the product source.
    """
    need(changed == {PIN_FILE, *HOME_OBSERVATION_FILES},
         "Retained proof must change only the final input pin after M0, or the exact Home-observation amendment files")
    need(pin["source_commit"] == HOME_OBSERVATION_SOURCE
         and pin["source_tree"] == HOME_OBSERVATION_TREE,
         "Home-observation amendment belongs to another product source")
    failed = HOME_OBSERVATION_FAILED_PROOF
    git(root, "merge-base", "--is-ancestor", failed, proof_commit)
    need(set(git(root, "diff", "--name-only", pin["source_commit"], failed).decode().splitlines()) == {PIN_FILE},
         "Home-observation failed proof did not use the original pin-only contract")
    old_pin = git(root, "show", failed + ":" + PIN_FILE)
    current_pin = git(root, "show", proof_commit + ":" + PIN_FILE)
    need(current_pin == old_pin and (root / PIN_FILE).read_bytes() == old_pin
         and parse(old_pin) == pin,
         "Home-observation amendment must retain the failed proof's literal input pin")
    changes = []
    for current in source_files(root, proof_commit, HOME_OBSERVATION_FILES):
        name = current["path"]
        old = git(root, "show", failed + ":" + name)
        previous = dict(git_blob=git(root, "rev-parse", failed + ":" + name).decode().strip(),
                        bytes=len(old), sha256=digest(old))
        if name == HOME_OBSERVATION_READER:
            reader_provenance_only(old, git(root, "show", proof_commit + ":" + name))
        now = {key: current[key] for key in ("git_blob", "bytes", "sha256")}
        need(previous != now, "Home-observation amendment lacks a declared harness change: " + name)
        changes.append(dict(path=name, previous=previous, current=now))
    return dict(schema="pianino.retained-c4.home-observation-amendment.v1",
                reason="Home has no Training state: review_busy=-1; retain Training busy checks and native assertions; bind amended harness provenance separately",
                previous_contract="pianino.retained-c4.pin-only.v1",
                failed_proof_commit=failed, failed_run_id=HOME_OBSERVATION_FAILED_RUN,
                failed_run_attempt=1, failed_run_conclusion="failure",
                original_failure_preserved=True, literal_input_pin_sha256=digest(old_pin),
                product_runtime_unchanged=True, workflows_unchanged=True,
                independent_native_assertions_unchanged=True, resource_thresholds_unchanged=True,
                reader_provenance=dict(path=HOME_OBSERVATION_READER, allowed_function="source_binding",
                                       ast_outside_function_identical=True),
                harness_changes=changes)


def source_binding(root, proof_commit, pin):
    identity(proof_commit, 40)
    need(git(root, "rev-parse", "HEAD").decode().strip() == proof_commit, "Proof HEAD differs")
    clean_inputs(root)
    source, tree = pin["source_commit"], pin["source_tree"]
    need(git(root, "rev-parse", source + "^{tree}").decode().strip() == tree, "Producer source tree differs")
    git(root, "merge-base", "--is-ancestor", source, proof_commit)
    changed = set(git(root, "diff", "--name-only", source, proof_commit).decode().splitlines())
    # Preserve the original pin-only contract. The one explicit successor
    # records the failed proof and every changed harness blob; runtime,
    # workflow, native assertion, resource and package changes remain forbidden.
    amendment = None if changed == {PIN_FILE} else home_observation_amendment(root, proof_commit, pin, changed)
    frozen = source_files(root, source, SOURCE_FILES)
    need(source_files(root, proof_commit, SOURCE_FILES) == frozen, "Helpers differ in proof HEAD")
    result = dict(source_commit=source, source_tree=tree, proof_commit=proof_commit,
                  proof_tree=git(root, "rev-parse", "HEAD^{tree}").decode().strip(),
                  clean_inputs=True, ignored_import_directories=list(IMPORT_DIRS),
                  frozen_helpers=frozen, proof_files=source_files(root, proof_commit, CI_FILES))
    if amendment is not None:
        result.update(source_contract="pianino.retained-c4.home-observation.v2", amendment=amendment)
    return result


def producer(value, pin, proof_commit):
    p = pin["producer"]
    need(type(value) is dict and set(value) == {"schema", "repository", "proof_commit", "run", "jobs", "artifact"}
         and value["schema"] == "pianino.retained-c4.producer.v1"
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


def expected_inventory(files):
    return {name: dict(bytes=len(raw), sha256=digest(raw)) for name, raw in sorted(files.items())}


def load_binding(proof_commit):
    pin = pins(parse((ROOT / PIN_FILE).read_bytes()))
    closure = source_binding(ROOT, proof_commit, pin)
    return pin, closure


def stage(work, output, pin, closure):
    """Validate the single original artifact and stage all unchanged payloads.

    Consumers must call finish_stage in their finally path, after owned process
    cleanup. Neither this function nor staged_inputs starts an executable.
    """
    need(not output.exists(), "Native evidence directory already exists")
    api = parse((work / "producer-api.json").read_bytes())
    producer(api, pin, closure["proof_commit"])
    raw = portable_bytes(work / "source-artifact.zip", pin)
    package = inspect_portable(raw, pin)
    output.mkdir()
    write(output / "source-binding.json", closure)
    write(output / "producer-api.json", api)
    archive = output / "portable.zip"
    with archive.open("xb") as stream:
        stream.write(raw)
    bundle = work / "bundle"
    sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
    from portable_stock import stage_portable
    staged = stage_portable(archive, bundle, pin["source_commit"])
    need(staged.sha256 == package.sha256, "Stager selected another Portable")
    write(output / "inventory-before.json", inventory(bundle, package.files))
    return package, bundle


def finish_stage(bundle, output, package):
    write(output / "inventory-after.json", inventory(bundle, package.files))


def staged_inputs(output, pin, closure):
    """Detached byte/source/API checks; never executes the Windows payload."""
    need(parse((output / "source-binding.json").read_bytes()) == closure, "Retained source binding drift")
    producer(parse((output / "producer-api.json").read_bytes()), pin, closure["proof_commit"])
    archive = output / "portable.zip"
    need(record(archive) == {k: pin["portable"][k] for k in ("bytes", "sha256")},
         "Retained Portable bytes differ from pinned original")
    package = inspect_portable(archive.read_bytes(), pin)
    wanted = expected_inventory(package.files)
    for name in ("inventory-before.json", "inventory-after.json"):
        need(parse((output / name).read_bytes()) == wanted, "Retained inventory drift: " + name)
    return package


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("preflight",))
    parser.add_argument("--proof-commit", required=True)
    args = parser.parse_args()
    pin, closure = load_binding(args.proof_commit)
    print(json.dumps(dict(pins_complete=True, source_commit=pin["source_commit"],
                          frozen_helpers=len(SOURCE_FILES), proof_commit=closure["proof_commit"])))


if __name__ == "__main__":
    main()

