"""Bind Full/Setup/owner routes to exact retained M0 Portables.

This adapter prepares and rereads bytes. Existing native controllers/readers
remain authoritative. Fixture Full is unconfigured; no personal installer,
publisher release, physical device or complete specification is accepted here.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import subprocess
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / ".github/scripts"))
import rust_full_receipt as full
import rust_owner_handoff_receipt as handoff
import rust_owner_return_receipt as returning

common, contract = full.common, full.contract
need, exact, parse = common.require, common.exact, common.parse_json
REPOSITORY = "joker1228550/Pianino-Autoplay"
PIN_FILE = "rust/progress/owner_retained/input.json"
WORKFLOW = ".github/workflows/pianino-retained-owner.yml"
# Exact proof corrections for the pinned current library/Updates contracts.
# Their complete committed bytes are bound as CI sources, never import shadows.
READER_FIX_FILES = (
    ".github/scripts/rust_full_music.py",
    ".github/scripts/test_rust_full_receipt.py",
    ".github/scripts/rust_owner_return_receipt.py",
)
CI_FILES = (
    WORKFLOW, PIN_FILE, "rust/progress/owner_retained/retained.py",
    "rust/progress/owner_retained/test_retained.py", "rust/progress/owner_retained/README.md",
    full.PIN_SOURCE, handoff.PIN_SOURCE, returning.PIN_SOURCE, *READER_FIX_FILES,
)
IMPORT_DIRS = (".github/scripts", "Release3187Package", "rust/baseline/tools",
               "rust/progress/owner_retained")
LEGACY_FILES = tuple(sorted((set(full.sources()) | set(handoff.sources()) | set(returning.sources())
    | {p.relative_to(ROOT).as_posix() for directory in IMPORT_DIRS[:3]
       for p in (ROOT / directory).rglob("*.py")}) - set(CI_FILES)))
PACKAGE = "Pianino_Studio_3.18.7_Rust_Portable.zip"
FIXTURE_FILES = {
    "full-fixture.json": 16384,
    "resources/current-bundle/current-bundle.json": 512 << 10,
    "resources/current-bundle/current.pianino.zip": 256 << 20,
}
PREPARED_FILES = ("portable-A.zip", "portable-B.zip", "producer-A.json", "producer-B.json", *FIXTURE_FILES)
CASES = ("full", "handoff", "return")
PROOF_NAMES = dict(full="rust-full-native.json", handoff="rust-owner-handoff-native.json",
                   **{"return": "rust-owner-return-native.json"})


def digest(raw):
    return sha256(raw).hexdigest()


def record(path):
    meta = path.lstat()
    need(stat.S_ISREG(meta.st_mode) and not getattr(meta, "st_file_attributes", 0) & 0x400,
         "Input/evidence is not an ordinary file")
    count, hasher = 0, sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            count += len(chunk)
            hasher.update(chunk)
    need(count == meta.st_size, "Input/evidence changed during read")
    return dict(bytes=count, sha256=hasher.hexdigest())


def read_json(path, maximum=2 << 20):
    need(0 < record(path)["bytes"] <= maximum, "JSON input size bound")
    return parse(path.read_bytes())


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("x", encoding="utf-8", newline="\n") as target:
        json.dump(value, target, ensure_ascii=False, indent=2, sort_keys=True, allow_nan=False)
        target.write("\n")


def identity(value, length=64):
    need(type(value) is str and re.fullmatch("[a-f0-9]{" + str(length) + "}", value) is not None
         and value != "0" * length, "Missing or invalid published SHA pin")


def pins(value):
    need(type(value) is dict and value.get("binding_state") == "bound",
         "Owner inputs are UNBOUND; bind actual final M0 artifacts before artifact access")
    exact(set(value), {"schema", "binding_state", "scope", "repository", "product_commit",
                      "product_tree", "slots", "fixture"}, "owner input fields")
    exact([value["schema"], value["scope"], value["repository"]],
          ["pianino.retained-owner.inputs.v1", "internal-software-fixture-only", REPOSITORY], "owner input identity")
    identity(value["product_commit"], 40); identity(value["product_tree"], 40)
    exact(set(value["slots"]), {"A", "B"}, "two actual application slots")
    for selected in value["slots"].values():
        exact(set(selected), {"source_commit", "source_tree", "sequence", "producer", "portable"}, "slot fields")
        identity(selected["source_commit"], 40); identity(selected["source_tree"], 40)
        p, z = selected["producer"], selected["portable"]
        exact(set(p), {"run_id", "run_attempt", "workflow_path", "native_job_id", "artifact_id",
                       "artifact_name", "artifact_bytes", "artifact_sha256"}, "producer fields")
        exact(set(z), {"bytes", "sha256", "exe_sha256", "inventory_sha256"}, "Portable fields")
        for number, maximum in ((selected["sequence"], (1 << 63) - 1), (p["run_id"], 1 << 53),
                (p["run_attempt"], 1000), (p["native_job_id"], 1 << 53), (p["artifact_id"], 1 << 53),
                (p["artifact_bytes"], 1 << 30), (z["bytes"], contract.MAX_ZIP)):
            need(type(number) is int and 0 < number <= maximum, "Invalid published integer pin")
        exact([p["workflow_path"], p["artifact_name"]],
              [handoff.SOURCE_WORKFLOW, f'windows-piano-proof-{p["run_id"]}-{p["run_attempt"]}'],
              "exact M0 workflow and attempt")
        for hashed in (p["artifact_sha256"], z["sha256"], z["exe_sha256"], z["inventory_sha256"]):
            identity(hashed)
    a, b = value["slots"]["A"], value["slots"]["B"]
    exact([value["product_commit"], value["product_tree"]], [b["source_commit"], b["source_tree"]],
          "current application source")
    need(a["sequence"] + 1 == b["sequence"], "Internal sequences must be consecutive")
    need(a["source_commit"] != b["source_commit"] and a["producer"]["run_id"] != b["producer"]["run_id"],
         "Repeated source or producer")
    need(a["portable"]["sha256"] != b["portable"]["sha256"]
         and a["portable"]["exe_sha256"] != b["portable"]["exe_sha256"], "Repeated application bytes")
    exact(set(value["fixture"]), set(FIXTURE_FILES), "exact original fixture inputs")
    for name, row in value["fixture"].items():
        exact(set(row), {"bytes", "sha256"}, "fixture pin fields")
        need(type(row["bytes"]) is int and 0 < row["bytes"] <= FIXTURE_FILES[name], "Fixture byte bound")
        identity(row["sha256"])
    return value


def legacy_pins(pin):
    slots = {slot: dict(commit=row["source_commit"], portable_sha256=row["portable"]["sha256"],
                        run_id=row["producer"]["run_id"], run_attempt=row["producer"]["run_attempt"],
                        sequence=row["sequence"]) for slot, row in pin["slots"].items()}
    return {
        full.PIN_SOURCE: dict(schema=full.PIN_SCHEMA, slots=slots),
        handoff.PIN_SOURCE: dict(schema=handoff.PIN_SCHEMA, slots={"C": slots["B"]}),
        returning.PIN_SOURCE: dict(schema=returning.PIN_SCHEMA, slots=slots),
    }


def published_pins(root, pin):
    documents = legacy_pins(pin)
    for path, expected in documents.items():
        exact(read_json(root / path, 8192), expected, "published unchanged reader pins: " + path)
    full.pins_value(documents[full.PIN_SOURCE])
    handoff.pins_value(documents[handoff.PIN_SOURCE])
    returning.pins_value(documents[returning.PIN_SOURCE])
    return documents


def git(root, *args, data=None):
    return subprocess.run(["git", "-C", str(root), *args], input=data,
                          check=True, capture_output=True, timeout=30).stdout


def source_files(root, commit, names):
    need(len(names) == len(set(names)) and 0 < len(names) <= 5000, "Bounded unique source closure")
    need(all("\n" not in name and "\r" not in name for name in names), "Source path contains a line separator")
    tree = git(root, "ls-tree", "-r", "-z", "--full-tree", commit)
    need(len(tree) <= 16 << 20, "Source tree listing bound")
    blobs = {}
    for entry in tree.rstrip(b"\0").split(b"\0"):
        fields, name = entry.split(b"\t", 1)
        path = name.decode("utf-8")
        if path not in names:
            continue
        mode, kind, blob = fields.decode("ascii").split()
        need(mode in ("100644", "100755") and kind == "blob", "Source is not an ordinary Git blob")
        need(path not in blobs, "Duplicate source tree path")
        blobs[path] = blob
    exact(set(blobs), set(names), "Complete Git source tree")
    # stdin avoids Windows' command-line limit for the complete Rust/import closure.
    stream = git(root, "cat-file", "--batch", data="".join(commit + ":" + name + "\n" for name in names).encode())
    need(0 < len(stream) <= 64 << 20, "Bounded source blob stream")
    rows, cursor = [], 0
    for name in names:
        end = stream.find(b"\n", cursor)
        need(end >= cursor, "Missing source blob header")
        fields = stream[cursor:end].decode("ascii").split()
        need(len(fields) == 3 and fields[0] == blobs[name] and fields[1] == "blob"
             and re.fullmatch(r"0|[1-9][0-9]*", fields[2]) is not None, "Wrong source blob identity")
        size = int(fields[2])
        need(0 <= size <= 16 << 20, "Source blob size bound")
        cursor = end + 1
        raw = stream[cursor:cursor + size]
        need(len(raw) == size and stream[cursor + size:cursor + size + 1] == b"\n", "Truncated source blob")
        cursor += size + 1
        exact(record(root / name), dict(bytes=size, sha256=digest(raw)), "source differs from Git: " + name)
        rows.append(dict(path=name, bytes=size, sha256=digest(raw), git_blob=blobs[name]))
    exact(cursor, len(stream), "No extra source blob bytes")
    return rows


def source_binding(root, commit, pin):
    identity(commit, 40)
    exact(git(root, "rev-parse", "HEAD").decode().strip(), commit, "proof HEAD")
    need(not git(root, "diff", "HEAD", "--name-only").strip(), "Dirty tracked source/index")
    need(not git(root, "ls-files", "--others", "--exclude-standard").strip(), "Untracked source input")
    need(not git(root, "ls-files", "--others", "--ignored", "--exclude-standard", "--", *IMPORT_DIRS).strip(),
         "Ignored import input may shadow a bound reader")
    product = pin["product_commit"]
    git(root, "merge-base", "--is-ancestor", product, commit)
    exact(set(git(root, "diff", "--name-only", product, commit).decode().splitlines()), set(CI_FILES),
          "exact eleven-file proof successor")
    for slot, row in pin["slots"].items():
        exact(git(root, "rev-parse", row["source_commit"] + "^{tree}").decode().strip(),
              row["source_tree"], "actual source tree " + slot)
    published_pins(root, pin)
    legacy = source_files(root, product, LEGACY_FILES)
    exact(source_files(root, commit, LEGACY_FILES), legacy, "unchanged original reader/native/import sources")
    return dict(product_commit=product, product_tree=pin["product_tree"], proof_commit=commit,
                proof_tree=git(root, "rev-parse", "HEAD^{tree}").decode().strip(),
                clean_inputs=True, legacy_sources=legacy, ci_sources=source_files(root, commit, CI_FILES))


def producer(value, selected, commit, slot):
    p = selected["producer"]
    exact(set(value), {"schema", "repository", "proof_commit", "slot", "run", "jobs", "artifact"}, "API envelope fields")
    exact([value["schema"], value["repository"], value["proof_commit"], value["slot"]],
          ["pianino.retained-owner.producer.v1", REPOSITORY, commit, slot], "API envelope identity")
    exact(value["run"], dict(id=p["run_id"], run_attempt=p["run_attempt"], head_sha=selected["source_commit"],
          tree_id=selected["source_tree"], path=p["workflow_path"], status="completed", conclusion="success",
          repository=REPOSITORY, head_repository=REPOSITORY), "actual successful M0 run")
    jobs, ids = value["jobs"], set()
    need(type(jobs) is list and 0 < len(jobs) <= 100, "Producer jobs missing or unbounded")
    for row in jobs:
        exact(set(row), {"id", "name", "status", "conclusion"}, "producer job fields")
        need(type(row["id"]) is int and 0 < row["id"] < 1 << 53 and row["id"] not in ids,
             "Invalid or duplicate producer job ID")
        need(type(row["name"]) is str and 0 < len(row["name"]) <= 200 and row["status"] == "completed"
             and row["conclusion"] in ("success", "skipped"), "Incomplete producer job")
        ids.add(row["id"])
    exact([row for row in jobs if row["name"] == "verify"],
          [dict(id=p["native_job_id"], name="verify", status="completed", conclusion="success")], "actual native M0 job")
    exact(value["artifact"], dict(id=p["artifact_id"], name=p["artifact_name"], size_in_bytes=p["artifact_bytes"],
          digest="sha256:" + p["artifact_sha256"], expired=False,
          workflow_run=dict(id=p["run_id"], head_sha=selected["source_commit"])), "exact original artifact")
    return value


def legacy_origin(api, mode):
    run, artifact = api["run"], api["artifact"]
    schemas = dict(full="pianino.rust-full.artifact.v1", handoff="pianino.rust-owner.transport.artifact.v1",
                   **{"return": "pianino.rust-owner.return.artifact.v1"})
    return dict(schema=schemas[mode], proof_commit=api["proof_commit"], repository=api["repository"],
        source_commit=run["head_sha"], run_id=run["id"], run_attempt=run["run_attempt"], workflow_path=run["path"],
        source_status=run["status"], source_conclusion=run["conclusion"],
        artifact=dict(id=artifact["id"], name=artifact["name"], source_run_id=artifact["workflow_run"]["id"],
            source_commit=artifact["workflow_run"]["head_sha"], bytes=artifact["size_in_bytes"],
            sha256=artifact["digest"].removeprefix("sha256:"), api_digest=artifact["digest"], expired=False))


def archive_members(path, selected, extra):
    p = selected["producer"]
    exact(record(path), dict(bytes=p["artifact_bytes"], sha256=p["artifact_sha256"]), "original artifact bytes")
    wanted = {PACKAGE: selected["portable"]["bytes"], **{name: row["bytes"] for name, row in extra.items()}}
    with zipfile.ZipFile(path) as archive:
        items, names, total = archive.infolist(), set(), 0
        need(0 < len(items) <= 10000, "Original artifact inventory bound")
        for item in items:
            name = item.filename.rstrip("/")
            parts = PurePosixPath(name)
            need(name and "\\" not in name and ":" not in name and not parts.is_absolute()
                 and parts.as_posix() == name and not {".", ".."}.intersection(parts.parts)
                 and item.orig_filename == item.filename and name.casefold() not in names,
                 "Unsafe or duplicate original artifact member")
            names.add(name.casefold())
            total += item.file_size
            need(not item.flag_bits & 1 and item.compress_type in (0, 8)
                 and stat.S_IFMT(item.external_attr >> 16) in (0, stat.S_IFREG, stat.S_IFDIR)
                 and item.file_size <= 256 << 20 and total <= 2 << 30, "Original artifact member/expansion bound")
        result = {}
        for name, count in wanted.items():
            found = [row for row in items if row.filename == name and not row.is_dir()]
            need(len(found) == 1 and found[0].file_size == count, "Exact original member absent or different")
            result[name] = archive.read(found[0])
        need(archive.testzip() is None, "Original artifact CRC failure")
    for name, row in extra.items():
        exact(dict(bytes=len(result[name]), sha256=digest(result[name])), row, "original fixture bytes")
    return result


def inspect_portable(raw, selected):
    p = selected["portable"]
    value = contract.inspect_portable(raw, p["sha256"], selected["source_commit"], schema=common.CURRENT_SCHEMA)
    exact([len(raw), len(value.files), value.inventory_sha256, digest(value.files["Pianino_Studio.exe"])],
          [p["bytes"], 15, p["inventory_sha256"], p["exe_sha256"]], "original fifteen-file Portable")
    return value


def inspect_fixture(files, package):
    exact(contract.read_json(package.files["build.json"]).get("current_bundle_scope"),
          full.music.SCOPE, "original synthetic Full scope")
    manifest, archive = (files[name] for name in list(FIXTURE_FILES)[1:])
    full.public_resources(manifest, archive)
    full.resources.inspect_resources(package.files["build.json"], manifest, archive)
    return parse(files["full-fixture.json"])


def input_manifest(folder):
    entries = list(folder.rglob("*"))
    allowed = set(PREPARED_FILES) | {"binding.json", "resources", "resources/current-bundle"}
    exact({p.relative_to(folder).as_posix() for p in entries}, allowed, "prepared input inventory")
    for path in (folder, *entries):
        meta = path.lstat()
        need(not path.is_symlink() and not getattr(meta, "st_file_attributes", 0) & 0x400, "Redirected prepared input")
    return {name: record(folder / name) for name in sorted(PREPARED_FILES)}


def prepare(work, output, commit):
    pin = pins(read_json(ROOT / PIN_FILE, 16384))
    source = source_binding(ROOT, commit, pin)
    need(not output.exists(), "Prepared output must be new")
    files, apis, packages = {}, {}, {}
    for slot, selected in pin["slots"].items():
        api = producer(read_json(work / ("producer-" + slot + ".json")), selected, commit, slot)
        apis[slot] = api
        extra = pin["fixture"] if slot == "B" else {}
        selected_files = archive_members(work / ("source-" + slot + ".zip"), selected, extra)
        raw = selected_files.pop(PACKAGE)
        packages[slot] = inspect_portable(raw, selected)
        files["portable-" + slot + ".zip"] = raw
        files.update(selected_files)
    inspect_fixture(files, packages["B"])
    output.mkdir(parents=True)
    for name, raw in files.items():
        path = output / name
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("xb") as target:
            target.write(raw)
    for slot, api in apis.items():
        write(output / ("producer-" + slot + ".json"), api)
    binding = dict(schema="pianino.retained-owner.binding.v1", proof_commit=commit, pins=pin, source=source,
        files={name: record(output / name) for name in sorted(PREPARED_FILES)},
        original_artifact_sha_and_crc_verified_in_prepare=True, application_recompiled=False,
        personal_full_accepted=False, publisher_release_accepted=False)
    write(output / "binding.json", binding)
    verify_inputs(output, commit)
    return binding


def verify_inputs(folder, commit):
    pin = pins(read_json(ROOT / PIN_FILE, 16384))
    source = source_binding(ROOT, commit, pin)
    binding = read_json(folder / "binding.json", 4 << 20)
    expected = dict(schema="pianino.retained-owner.binding.v1", proof_commit=commit, pins=pin, source=source,
        files=input_manifest(folder), original_artifact_sha_and_crc_verified_in_prepare=True,
        application_recompiled=False, personal_full_accepted=False, publisher_release_accepted=False)
    exact(binding, expected, "independent prepared input binding")
    packages = {}
    for slot, selected in pin["slots"].items():
        producer(read_json(folder / ("producer-" + slot + ".json")), selected, commit, slot)
        packages[slot] = inspect_portable((folder / ("portable-" + slot + ".zip")).read_bytes(), selected)
    for name, row in pin["fixture"].items():
        exact(record(folder / name), row, "independently pinned original fixture")
    inspect_fixture({name: (folder / name).read_bytes() for name in FIXTURE_FILES}, packages["B"])
    return binding


def stage(folder, destination, commit, mode):
    binding = verify_inputs(folder, commit)
    need(mode in CASES and not destination.exists(), "Fresh known native route directory required")
    target = destination / "input"
    target.mkdir(parents=True)
    slots = "B" if mode == "handoff" else "AB"
    for slot in slots:
        name = PACKAGE if mode == "handoff" else "portable-" + slot + ".zip"
        shutil.copyfile(folder / ("portable-" + slot + ".zip"), target / name)
        api = read_json(folder / ("producer-" + slot + ".json"))
        meta = "artifact.json" if mode == "handoff" else "artifact-" + slot + ".json"
        write(target / meta, legacy_origin(api, mode))
    if mode == "full":
        for name in FIXTURE_FILES:
            path = target / name
            path.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(folder / name, path)
    write(destination / "retained-input-binding.json", binding)
    return dict(staged=True, mode=mode, application_recompiled=False)


def verify_case(folder, native, commit, mode):
    binding = verify_inputs(folder, commit)
    exact(read_json(native / "retained-input-binding.json", 4 << 20), binding, "native route input binding")
    path = native / "proof" / PROOF_NAMES[mode]
    value = read_json(path)
    modules = dict(full=full, handoff=handoff, **{"return": returning})
    module = modules[mode]
    if mode == "full":
        summary = full.verify_document(path.parent, value, commit)
        controls = full.negative_controls(path.parent, value, commit)
        origins = value["artifacts"]
    elif mode == "handoff":
        summary = handoff.verify(path, commit)
        controls = handoff.negative_controls(path, commit)
        origins = {"B": value["artifact_origin"]}
    else:
        summary = returning.verify(path, commit)
        controls = returning.negative_controls(path, commit)
        origins = value["artifact_origins"]
    for slot, row in origins.items():
        actual = parse(common.load_file(path.parent, row, 16384))
        expected = legacy_origin(read_json(folder / ("producer-" + slot + ".json")), mode)
        exact(actual, expected, "native proof keeps independently bound artifact origin")
    return dict(schema="pianino.retained-owner.case.v1", case=mode, passed=True, proof_commit=commit,
        input_binding=record(folder / "binding.json"), source=binding["source"],
        native_summary=summary, negative_controls=controls, application_recompiled=False,
        personal_full_accepted=False, publisher_release_accepted=False, full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("preflight", "prepare", "verify-inputs", "stage", "verify-case"))
    parser.add_argument("--proof-commit", required=True)
    for name in ("work", "input", "output", "native", "destination"):
        parser.add_argument("--" + name, type=Path)
    parser.add_argument("--case", choices=CASES)
    args = parser.parse_args()
    pin = pins(read_json(ROOT / PIN_FILE, 16384))
    if args.mode == "preflight":
        source = source_binding(ROOT, args.proof_commit, pin)
        result = dict(pins_complete=True, proof_commit=args.proof_commit,
                      unchanged_sources=len(source["legacy_sources"]), ci_files=len(source["ci_sources"]))
    elif args.mode == "prepare":
        need(args.work is not None and args.output is not None, "Work/output required")
        prepare(args.work, args.output, args.proof_commit)
        result = dict(prepared=True, application_recompiled=False)
    elif args.mode == "verify-inputs":
        need(args.input is not None, "Prepared input required")
        verify_inputs(args.input, args.proof_commit)
        result = dict(inputs_verified=True, application_recompiled=False)
    elif args.mode == "stage":
        need(args.input is not None and args.destination is not None and args.case is not None, "Native stage arguments required")
        result = stage(args.input, args.destination, args.proof_commit, args.case)
    else:
        need(args.input is not None and args.native is not None and args.case is not None and args.output is not None,
             "Case readback arguments required")
        result = verify_case(args.input, args.native, args.proof_commit, args.case)
        write(args.output, result)
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
