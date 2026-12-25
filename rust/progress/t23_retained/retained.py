"""Bind retained M0 Portables to the unchanged internal Full/Update trial.

Only data preparation and detached readback live here. Native launch, signing,
recovery, profile preservation and all acceptance assertions remain in the
existing rust_candidate and Current helper sources. No publisher is involved.
"""
import argparse
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / ".github/scripts"))
sys.path.insert(0, str(ROOT / "Release3187Package"))
import portable_lessons_retained as retained_input
import rust_candidate as builder
import rust_candidate_receipt as proof

BASE = "1fd9b831237d701647808b6e73ddc881663e1d22"
PRODUCT = "934dd23f07d90e4fc9f4ef4d8bef770670bcd4bb"
REPOSITORY = "joker1228550/Pianino-Autoplay"
PIN_FILE = "rust/progress/t23_retained/input.json"
CI_FILES = (
    ".github/workflows/pianino-t23-retained-update.yml", PIN_FILE,
    "rust/progress/t23_retained/retained.py",
    "rust/progress/t23_retained/test_retained.py",
    "rust/progress/t23_retained/README.md",
)
# The unchanged candidate reader binds all runtime imports and native helper
# modules for these cfgs. Keep its closure, including fonts and fixture bytes.
LEGACY_FILES = (*proof.SOURCE_FILES, proof.EXPLICIT_WORKFLOW)
IMPORT_DIRS = (".github/scripts", "Release3187Package", "rust/baseline/tools",
               "rust/progress/t23_retained")
# The existing metadata test imports the Portable reader and its receipt
# modules. Bind a deterministic superset of every Python import in the three
# old helper directories, rather than silently omitting those test dependencies.
CONTROL_FILES = tuple(sorted({p.relative_to(ROOT).as_posix()
    for directory in IMPORT_DIRS[:3] for p in (ROOT / directory).rglob("*.py")
    if p.relative_to(ROOT).as_posix() not in LEGACY_FILES}))
EXPECTED_SOURCES = {
    "A": ("f08afa89a4e0721afde9e2f4a824d9fa8cfd5093",
          "2ea9656ccdd2c111f4ae0d157a7956e81bb4cb38", 51763062980, 21),
    "B": (PRODUCT, "1dd6ca17f6eb93c059d4810620bd1ccaebe52058", 51764298577, 22),
}
need, exact, digest = proof.require, proof.exact, proof.digest


def read_json(path, maximum=2 << 20):
    row = retained_input.record(path)
    need(0 < row["bytes"] <= maximum, "JSON size bound")
    return proof.parse_json(path.read_bytes())


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    retained_input.write(path, value)


def pins(value):
    need(type(value) is dict and set(value) == {"schema", "scope", "repository", "proof_base", "slots", "packages"},
         "Unexpected retained pin fields")
    exact({k: value[k] for k in ("schema", "scope", "repository", "proof_base")},
          dict(schema="pianino.t23-retained.inputs.v1", scope="internal-test-only",
               repository=REPOSITORY, proof_base=BASE), "retained pin identity")
    need(type(value["slots"]) is dict and set(value["slots"]) == {"A", "B"}, "Expected A and B")
    for slot, pin in value["slots"].items():
        need(type(pin) is dict and set(pin) == {"source_commit", "source_tree", "sequence", "producer", "portable"},
             "Unexpected retained slot fields")
        commit, tree, run, sequence = EXPECTED_SOURCES[slot]
        exact([pin["source_commit"], pin["source_tree"], pin["sequence"]],
              [commit, tree, sequence], "retained application source")
        producer, portable = pin["producer"], pin["portable"]
        need(type(producer) is dict and set(producer) == {
            "run_id", "run_attempt", "workflow_path", "native_job_id", "artifact_id",
            "artifact_name", "artifact_bytes", "artifact_sha256"}, "Unexpected producer pin fields")
        exact([producer["run_id"], producer["run_attempt"], producer["workflow_path"], producer["artifact_name"]],
              [run, 1, ".github/workflows/pianino-rust3187-reference.yml", f"windows-piano-proof-{run}-1"],
              "retained producer identity")
        need(type(portable) is dict and set(portable) == {"bytes", "sha256", "exe_sha256", "inventory_sha256"},
             "Unexpected Portable pin fields")
        for number, maximum in ((producer["native_job_id"], 1 << 53), (producer["artifact_id"], 1 << 53),
                                (producer["artifact_bytes"], 1 << 30), (portable["bytes"], 256 << 20)):
            need(type(number) is int and 0 < number <= maximum, "Invalid retained integer pin")
        for key in (producer["artifact_sha256"], portable["sha256"], portable["exe_sha256"], portable["inventory_sha256"]):
            proof.identity(key)
    need(value["slots"]["A"]["portable"]["sha256"] != value["slots"]["B"]["portable"]["sha256"],
         "Repeated Portable input")
    package_pins = value["packages"]
    need(type(package_pins) is dict
         and set(package_pins) == {*proof.PACKAGE_NAMES.values(), "rust-candidate-receipt.json"},
         "Missing exact locally reviewed package pins")
    for row in package_pins.values():
        need(type(row) is dict and set(row) == {"bytes", "sha256"}
             and type(row["bytes"]) is int and 0 < row["bytes"] <= 256 << 20, "Invalid package byte pin")
        proof.identity(row["sha256"])
    return value


def application_pins(pin, commit):
    document = dict(schema=proof.EXPLICIT_PINS_SCHEMA, scope="internal-test-only", proof_commit=commit,
                    slots={slot: dict(commit=p["source_commit"], portable_sha256=p["portable"]["sha256"],
                                      run_id=p["producer"]["run_id"], sequence=p["sequence"])
                           for slot, p in pin["slots"].items()})
    proof.validate_application_pins(json.dumps(document).encode(), commit)
    return document


def producer(value, pin, commit, slot):
    p = pin["producer"]
    need(type(value) is dict and set(value) == {"schema", "repository", "proof_commit", "slot", "run", "jobs", "artifact"},
         "Unexpected producer API envelope")
    exact({k: value[k] for k in ("schema", "repository", "proof_commit", "slot")},
          dict(schema="pianino.t23-retained.producer.v1", repository=REPOSITORY, proof_commit=commit, slot=slot),
          "producer envelope identity")
    exact(value["run"], dict(id=p["run_id"], run_attempt=1, head_sha=pin["source_commit"],
          tree_id=pin["source_tree"], path=p["workflow_path"], status="completed", conclusion="success",
          repository=REPOSITORY, head_repository=REPOSITORY), "producer run")
    jobs = value["jobs"]
    need(type(jobs) is list and 0 < len(jobs) <= 100, "Unbounded or absent producer jobs")
    ids = set()
    for job in jobs:
        need(type(job) is dict and set(job) == {"id", "name", "status", "conclusion"}, "Malformed producer job")
        need(type(job["id"]) is int and 0 < job["id"] < 1 << 53 and job["id"] not in ids,
             "Invalid or duplicate producer job id")
        ids.add(job["id"])
        need(type(job["name"]) is str and 0 < len(job["name"]) <= 200, "Invalid producer job name")
        need(job["status"] == "completed" and job["conclusion"] in ("success", "skipped"),
             "Incomplete or failed producer job")
    exact([job for job in jobs if job["name"] == "verify"],
          [dict(id=p["native_job_id"], name="verify", status="completed", conclusion="success")],
          "actual native M0 job")
    exact(value["artifact"], dict(id=p["artifact_id"], name=p["artifact_name"], size_in_bytes=p["artifact_bytes"],
          digest="sha256:" + p["artifact_sha256"], expired=False,
          workflow_run=dict(id=p["run_id"], head_sha=pin["source_commit"])), "producer artifact")
    return value


def source_binding(root, commit):
    proof.identity(commit, 40)
    git = lambda *args: retained_input.git(root, *args)
    need(git("rev-parse", "HEAD").decode().strip() == commit, "Proof HEAD differs")
    need(not git("diff", "HEAD", "--name-only").strip(), "Dirty source or index")
    need(not git("ls-files", "--others", "--exclude-standard").strip(), "Untracked source input")
    need(not git("ls-files", "--others", "--ignored", "--exclude-standard", "--", *IMPORT_DIRS).strip(),
         "Ignored import input may shadow a bound module")
    git("merge-base", "--is-ancestor", BASE, commit)
    need(git("rev-parse", BASE + "^").decode().strip() == PRODUCT, "Proof base is not the retained product successor")
    changed = set(git("diff", "--name-only", BASE, commit).decode().splitlines())
    need(changed == set(CI_FILES), "Proof changes more than its five CI files")
    for slot, (source, tree, _, _) in EXPECTED_SOURCES.items():
        need(git("rev-parse", source + "^{tree}").decode().strip() == tree, "Wrong retained source tree " + slot)
    legacy = retained_input.source_files(root, PRODUCT, LEGACY_FILES)
    exact(retained_input.source_files(root, commit, LEGACY_FILES), legacy, "unchanged native helper/import closure")
    controls = retained_input.source_files(root, BASE, CONTROL_FILES)
    exact(retained_input.source_files(root, commit, CONTROL_FILES), controls, "unchanged package controls/input reader")
    return dict(product_source_commit=PRODUCT, proof_base=BASE, proof_commit=commit,
                proof_tree=git("rev-parse", "HEAD^{tree}").decode().strip(), clean_inputs=True,
                import_directories=list(IMPORT_DIRS), legacy_sources=legacy, control_sources=controls,
                ci_sources=retained_input.source_files(root, commit, CI_FILES))


def inspect_portable(raw, pin):
    portable = builder.inspect_portable(raw, pin["portable"]["sha256"], pin["source_commit"],
                                       schema=builder.CURRENT_SCHEMA)
    need(len(portable.files) == 15 and len(raw) == pin["portable"]["bytes"]
         and portable.inventory_sha256 == pin["portable"]["inventory_sha256"]
         and digest(portable.files["Pianino_Studio.exe"]) == pin["portable"]["exe_sha256"],
         "Retained Portable payload or executable differs")
    return portable


def package_manifest(directory):
    names = {*proof.PACKAGE_NAMES.values(), "rust-candidate-receipt.json"}
    need({p.name for p in directory.iterdir()} == names, "Incomplete or extra package output")
    return {name: retained_input.record(directory / name) for name in sorted(names)}


def prepare(work, commit):
    pin = pins(read_json(ROOT / PIN_FILE, 8192))
    source = source_binding(ROOT, commit)
    output = work / "binding"
    need(not output.exists() and not (work / "portables").exists() and not (work / "packages").exists(),
         "Retained preparation output already exists")
    producers, portables = {}, {}
    for slot, selected in pin["slots"].items():
        producers[slot] = producer(read_json(work / ("producer-" + slot + ".json")), selected, commit, slot)
        portables[slot] = inspect_portable(retained_input.portable_bytes(work / ("source-" + slot + ".zip"), selected), selected)
    # Both immutable inputs are checked before creating any package output.
    output.mkdir()
    (work / "portables").mkdir()
    for slot, portable in portables.items():
        (work / "portables" / (slot + ".zip")).write_bytes(portable.raw)
        write_json(output / ("producer-" + slot + ".json"), producers[slot])
    explicit = application_pins(pin, commit)
    write_json(output / "application-pins.json", explicit)
    a, b = pin["slots"]["A"], pin["slots"]["B"]
    builder.build(work / "portables/A.zip", a["portable"]["sha256"], a["source_commit"],
                  work / "portables/B.zip", b["portable"]["sha256"], b["source_commit"],
                  a["sequence"], b["sequence"], work / "packages")
    exact(package_manifest(work / "packages"), pin["packages"], "locally reviewed deterministic package bytes")
    rows = [*source["legacy_sources"], *source["control_sources"], *source["ci_sources"]]
    need(len({row["path"] for row in rows}) == len(rows), "Duplicate source closure path")
    for row in rows:
        target = output / "source" / row["path"]
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes((ROOT / row["path"]).read_bytes())
    binding = dict(schema="pianino.t23-retained.binding.v1", scope="internal-test-only",
                   proof_commit=commit, pins=pin, source=source, packages=package_manifest(work / "packages"),
                   original_artifact_sha_and_crc_verified=True, portable_count=2, payload_files_per_portable=15,
                   application_rebuilt=False, native_execution_here=False, production_acceptance=False)
    write_json(output / "binding.json", binding)
    verify_binding(work, commit, source)
    return binding


def verify_binding(work, commit, source=None):
    pin = pins(read_json(ROOT / PIN_FILE, 8192))
    source = source_binding(ROOT, commit) if source is None else source
    output = work / "binding"
    binding = read_json(output / "binding.json")
    exact(package_manifest(work / "packages"), pin["packages"], "independently pinned package bytes")
    wanted = dict(schema="pianino.t23-retained.binding.v1", scope="internal-test-only", proof_commit=commit,
                  pins=pin, source=source, packages=package_manifest(work / "packages"),
                  original_artifact_sha_and_crc_verified=True, portable_count=2, payload_files_per_portable=15,
                  application_rebuilt=False, native_execution_here=False, production_acceptance=False)
    exact(binding, wanted, "independent retained binding")
    exact(read_json(output / "application-pins.json", 8192), application_pins(pin, commit), "independent explicit pins")
    for slot, selected in pin["slots"].items():
        producer(read_json(output / ("producer-" + slot + ".json")), selected, commit, slot)
    rows = [*source["legacy_sources"], *source["control_sources"], *source["ci_sources"]]
    for row in rows:
        path = output / "source" / row["path"]
        exact(retained_input.record(path), {key: row[key] for key in ("bytes", "sha256")}, "retained source bytes")
        need(path.read_bytes() == (ROOT / row["path"]).read_bytes(), "Retained source differs from checked-out HEAD")
    # Use the original explicit-pin admission contract. No monkey-patched pins,
    # expected counts, signatures, source list or native receipt assertions.
    proof.configure_application_pins(output / "application-pins.json", commit)
    packages = proof.package_inputs({role: work / "packages" / name for role, name in proof.PACKAGE_NAMES.items()})
    for slot, role in (("A", "previous_full"), ("B", "full")):
        inspect_portable(packages[role].portable.raw, pin["slots"][slot])
    return binding


def native_test_summary(raw):
    text = raw.decode("utf-8-sig")
    rows = re.findall(r"^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;", text, re.M)
    need(len(rows) == 1, "Missing or ambiguous native helper test summary")
    passed, failed, ignored, measured, filtered = map(int, rows[0])
    need(passed > 0 and (failed, ignored, measured, filtered) == (0, 0, 0, 0), "Empty or incomplete native helper tests")
    need(len(re.findall(r"^test .+ \.\.\. ok\r?$", text, re.M)) == passed
         and not re.search(r"^test .+ \.\.\. (FAILED|ignored)", text, re.M), "Native helper test rows differ")
    return dict(passed=passed, failed=failed, ignored=ignored)


def verify(work, commit):
    binding = verify_binding(work, commit)
    paths = {role: work / "packages" / name for role, name in proof.PACKAGE_NAMES.items()}
    summary = proof.verify(work / "proof/rust-candidate-check.json", paths, commit)
    exact(summary, read_json(work / "proof/rust-candidate-summary.json"), "unchanged native reader result")
    expected = dict(native_trials=13, observations=21, raw_states=37, job_crash_boundaries=3,
                    native_frames=3, clean_exits=10, profile_inventories=9, protected_profile_files=5)
    exact({k: summary[k] for k in expected}, expected, "required actual native coverage")
    helper_tests = native_test_summary((work / "helpers/native-tests.log").read_bytes())
    return dict(schema="pianino.t23-retained.delivery.v1", scope="internal-test-only", passed=True,
                proof_commit=commit, source=binding["source"], application_pins=application_pins(binding["pins"], commit),
                summary=summary, helper_tests=helper_tests, packages_before_after_unchanged=True,
                source_before_after_unchanged=True, detached_readback=True, application_rebuilt=False,
                publisher_key_used=False, private_key_exported=False, publisher_release_accepted=False,
                physical_input=False, physical_audio=False, full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("preflight", "prepare", "verify"))
    parser.add_argument("--proof-commit", required=True)
    parser.add_argument("--work", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.mode == "preflight":
        pins(read_json(ROOT / PIN_FILE, 8192))
        result = source_binding(ROOT, args.proof_commit)
    else:
        need(args.work is not None, "Retained work directory required")
        result = prepare(args.work, args.proof_commit) if args.mode == "prepare" else verify(args.work, args.proof_commit)
    if args.output is not None:
        write_json(args.output, result)
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
