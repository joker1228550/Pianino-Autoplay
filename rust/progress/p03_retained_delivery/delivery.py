"""Read the exact retained P03 proof on both OSes; never execute PE or UIA."""
import argparse
import importlib
from hashlib import sha256
import json
from pathlib import Path, PurePosixPath
import re
import stat
import subprocess
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[3]
BASE = "620845487f9fd72e17284a052bbbb013c0fcff45"
TREE = "94ef8ef768d1de2dd71e0684eb2223e9dc5e510f"
RUN = 51790747324
REPO = "joker1228550/Pianino-Autoplay"
PIN = "rust/progress/p03_retained_delivery/input.json"
FILES = (".github/workflows/pianino-p03-retained-delivery.yml", PIN,
         "rust/progress/p03_retained_delivery/delivery.py",
         "rust/progress/p03_retained_delivery/test_delivery.py",
         "rust/progress/p03_retained_delivery/inventory_adapter.py",
         "rust/progress/p03_retained_delivery/test_inventory_adapter.py")
PRODUCT = "934dd23f07d90e4fc9f4ef4d8bef770670bcd4bb"
PRODUCT_TREE = "1dd6ca17f6eb93c059d4810620bd1ccaebe52058"
FAILURE_STEP = "Offline delivery readback without any PE or UIA execution"
NATIVE_STEPS = ("One retained process with calibration and both Return routes",
                "Reread actual Windows source native evidence and immutable Portable")


def need(value, why):
    if not value:
        raise ValueError(why)


def exact(value, expected, why):
    need(type(value) is type(expected), why + " type differs")
    if isinstance(expected, dict):
        need(value.keys() == expected.keys(), why + " fields differ")
        for key in expected:
            exact(value[key], expected[key], why + "." + key)
    elif isinstance(expected, list):
        need(len(value) == len(expected), why + " length differs")
        for left, right in zip(value, expected):
            exact(left, right, why)
    else:
        need(value == expected, why + " differs")


def digest(value):
    return sha256(value).hexdigest()


def parse(raw):
    need(type(raw) is bytes and len(raw) <= 8 << 20, "JSON byte bound")
    def pairs(rows):
        result = {}
        for key, value in rows:
            need(key not in result, "Duplicate JSON field")
            result[key] = value
        return result
    return json.loads(raw, object_pairs_hook=pairs,
                      parse_constant=lambda _: need(False, "Nonfinite JSON"))


def read(path, maximum, *, empty=False):
    info = path.lstat()
    need(stat.S_ISREG(info.st_mode) and not getattr(info, "st_file_attributes", 0) & 0x400
         and (0 if empty else 1) <= info.st_size <= maximum, "Nonordinary or unbounded file")
    value = path.read_bytes()
    need(len(value) == info.st_size, "File length changed")
    return value


def record(path):
    value = read(path, 128 << 20, empty=True)
    return dict(bytes=len(value), sha256=digest(value))


def save(path, value):
    with path.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(value, stream, ensure_ascii=False, indent=2, allow_nan=False)
        stream.write("\n")


def git(root, *args):
    return subprocess.run(["git", "-C", str(root), *args], check=True,
                          capture_output=True, timeout=30).stdout


def pins():
    value = parse(read(ROOT / PIN, 64 << 10))
    exact({k: value[k] for k in ("schema", "scope", "repository", "original_commit", "original_tree",
                               "original_run", "original_attempt", "original_conclusion",
                               "product_commit", "product_tree")},
          dict(schema="pianino.p03-delivery.inputs.v1", scope="readback-only-no-native-replay",
               repository=REPO, original_commit=BASE, original_tree=TREE, original_run=RUN,
               original_attempt=1, original_conclusion="failure", product_commit=PRODUCT,
               product_tree=PRODUCT_TREE), "Fixed original proof")
    exact(value["source_counts"], dict(product=835, old_unique=846, original_proof=6, original_unique=852),
          "Original source coverage")
    exact({k: value["jobs"][k]["conclusion"] for k in ("controls", "native", "readback")},
          dict(controls="success", native="success", readback="failure"), "Original outcomes")
    exact(value["failure"]["step"], FAILURE_STEP, "Original failure step")
    exact(value["failure"]["error"], "Produced inventory drift/missing file", "Original failure text")
    return value


def original_modules(original):
    """Import only the separately checked original checkout in this process."""
    original = original.resolve()
    need(git(original, "rev-parse", "HEAD").decode().strip() == BASE
         and git(original, "rev-parse", "HEAD^{tree}").decode().strip() == TREE, "Original source HEAD/tree differs")
    folder = original / "rust/progress/p03_retained_return"
    sys.path.insert(0, str(folder))
    retained = importlib.import_module("retained")
    receipt = importlib.import_module("receipt")
    need(Path(retained.__file__).resolve() == folder / "retained.py"
         and Path(receipt.__file__).resolve() == folder / "receipt.py", "Original reader provider differs")
    closure = retained.source_binding(original, BASE)
    exact([len(closure[k]) for k in ("product_sources", "frozen_helpers", "proof_files")],
          [835, 846, 6], "Original source closure")
    return retained, receipt, closure


def source(root, commit, original):
    need(re.fullmatch("[a-f0-9]{40}", commit or "") is not None, "Exact reader commit required")
    need(git(root, "rev-parse", "HEAD").decode().strip() == commit, "Reader HEAD differs")
    need(not git(root, "diff", "HEAD", "--name-only").strip()
         and not git(root, "ls-files", "--others", "--exclude-standard").strip(), "Dirty or untracked reader source")
    git(root, "merge-base", "--is-ancestor", BASE, commit)
    need(set(git(root, "diff", "--name-only", BASE, commit).decode().splitlines()) == set(FILES),
         "Delivery successor changed existing sources")
    own_dir = root / "rust/progress/p03_retained_delivery"
    need({p.relative_to(root).as_posix() for p in own_dir.rglob("*") if p.is_file()}
         == {n for n in FILES if n.startswith("rust/")}, "Delivery import closure differs")
    retained, _, original_source = original_modules(original)
    retained.clean_inputs(root)
    need(not git(root, "ls-files", "--others", "--ignored", "--exclude-standard", "--", str(own_dir.relative_to(root))).strip(),
         "Ignored delivery import")
    original_names = tuple(dict.fromkeys(row["path"] for key in ("frozen_helpers", "proof_files") for row in original_source[key]))
    need(len(original_names) == 852, "Original unique source count differs")
    old_rows = retained.committed_files(root, BASE, original_names)
    new_rows = retained.committed_files(root, commit, FILES)
    return dict(schema="pianino.p03-delivery.source.v1", commit=commit,
                tree=git(root, "rev-parse", "HEAD^{tree}").decode().strip(), original_commit=BASE,
                original_tree=TREE, original_files=old_rows, reader_files=new_rows,
                unique_source_files=858, original_source=original_source)


def producer(value, pin, commit):
    exact({k: value[k] for k in ("schema", "reader_commit", "repository")},
          dict(schema="pianino.p03-delivery.producer.v1", reader_commit=commit, repository=REPO), "Producer envelope")
    exact(value["run"], dict(id=RUN, run_attempt=1, head_sha=BASE, tree_id=TREE,
          path=pin["original_workflow"], status="completed", conclusion="failure",
          repository=REPO, head_repository=REPO), "Original failed run")
    exact(value["artifact"], pin["artifact"], "Original artifact")
    jobs = value["jobs"]
    need(type(jobs) is list and len(jobs) == 3 and {j["name"] for j in jobs} == {"controls", "native", "readback"},
         "Original job set differs")
    for job in jobs:
        exact({k: job[k] for k in ("id", "status", "conclusion")},
              dict(id=pin["jobs"][job["name"]]["id"], status="completed", conclusion=pin["jobs"][job["name"]]["conclusion"]),
              "Original job outcome")
        need(type(job["steps"]) is list and all(type(s) is dict and set(s) == {"name", "status", "conclusion"}
             and all(type(s[k]) is str for k in s) for s in job["steps"]), "Original step fields differ")
    native = next(j for j in jobs if j["name"] == "native")
    for name in NATIVE_STEPS:
        rows = [s for s in native["steps"] if s["name"] == name]
        exact(rows, [dict(name=name, status="completed", conclusion="success")], "Original actual native step")
    failed = [(j["name"], s["name"]) for j in jobs for s in j["steps"] if s["conclusion"] == "failure"]
    exact(failed, [("readback", FAILURE_STEP)], "Original failure scope")
    return value


def inspect_archive(path, expected, directory):
    """Exact ZIP and bounded safe extraction; no source or executable launch."""
    value = read(path, expected["size_in_bytes"])
    exact(dict(bytes=len(value), digest="sha256:" + digest(value)),
          dict(bytes=expected["size_in_bytes"], digest=expected["digest"]), "Original archive bytes")
    need(not directory.exists(), "Fresh artifact extraction required")
    names, entries, total = set(), [], 0
    with zipfile.ZipFile(path) as archive:
        members = archive.infolist()
        need(0 < len(members) <= 512, "Artifact entry bound")
        for item in members:
            name = item.filename.rstrip("/"); relative = PurePosixPath(name)
            need(name and "\\" not in name and ":" not in name and not relative.is_absolute()
                 and relative.as_posix() == name and not {".", ".."}.intersection(relative.parts)
                 and name.casefold() not in names and item.orig_filename == item.filename, "Unsafe or duplicate artifact path")
            names.add(name.casefold()); total += item.file_size
            need(not item.flag_bits & 1 and item.compress_type in (0, 8)
                 and stat.S_IFMT(item.external_attr >> 16) in (0, stat.S_IFREG, stat.S_IFDIR)
                 and item.file_size <= 128 << 20 and total <= 192 << 20, "Artifact expansion/type bound")
        directory.mkdir()
        for item in members:
            if item.is_dir():
                continue
            data = archive.read(item)
            target = directory / item.filename
            target.parent.mkdir(parents=True, exist_ok=True)
            with target.open("xb") as stream:
                stream.write(data)
            entries.append(dict(file=item.filename, bytes=len(data), sha256=digest(data)))
    return dict(artifact=expected, files=entries, expanded_bytes=total, crc_verified=True)


def verify_payload(unpacked, original, pin, source_value):
    """All old validators run; only inventory path ordering is adapted."""
    from inventory_adapter import windows_inventory
    retained, receipt, closure = original_modules(original)
    exact(closure, source_value["original_source"], "Original source before verification")
    proof = unpacked / "proof"
    native = read(proof / "native/native.json", 8 << 20)
    saved_result = read(proof / "result.json", 8 << 20)
    exact(dict(bytes=len(native), sha256=digest(native)), pin["native_json"], "Retained native JSON bytes")
    exact(dict(bytes=len(saved_result), sha256=digest(saved_result)), pin["windows_result"], "Retained Windows result bytes")
    need(saved_result == read(unpacked / "windows-readback.json", 8 << 20), "Original Windows result/readback bytes differ")
    original_inventory = receipt.inventory
    with windows_inventory(receipt):
        result = retained.verify(unpacked / "work", proof,
                                 retained.legacy.pins(retained.bounded_json(original / retained.legacy.PIN_FILE)), closure)
    need(receipt.inventory is original_inventory, "Original inventory function was not restored")
    exact(result, parse(saved_result), "Full original native result")
    exact(result["proof_run"], dict(schema="pianino.retained-return.invocation.v1", proof_commit=BASE,
          product_commit=PRODUCT, run_id=RUN, run_attempt=1), "Original actual native run")
    exact({k: result["native"][k] for k in pin["required_native"]}, pin["required_native"], "Required actual native coverage")
    exact(retained.source_binding(original, BASE), closure, "Original source after verification")
    need(native == read(proof / "native/native.json", 8 << 20) and saved_result == read(proof / "result.json", 8 << 20),
         "Original reports changed during readback")
    return result


def verify(work, original, output, reader_commit, source_value, pin):
    need(not output.exists(), "Fresh delivery output required")
    output.mkdir()
    save(output / "source-binding.json", source_value)
    metadata = producer(parse(read(work / "producer-api.json", 2 << 20)), pin, reader_commit)
    save(output / "producer-api.json", metadata)
    save(output / "pins.json", pin)
    archive = inspect_archive(work / "native.zip", pin["artifact"], work / "unpacked")
    save(output / "archive-readback.json", archive)
    original_result = verify_payload(work / "unpacked", original, pin, source_value)
    save(output / "verified-original-result.json", original_result)
    exact(source(ROOT, reader_commit, original), source_value, "Delivery source after verification")
    for row in source_value["reader_files"]:
        target = output / "reader-source" / row["path"]
        target.parent.mkdir(parents=True, exist_ok=True)
        with target.open("xb") as stream:
            stream.write(read(ROOT / row["path"], 2 << 20))
    result = dict(schema="pianino.p03-retained.corrected-delivery.v1", passed=True,
        scope="readback-only-no-native-replay", reader_source=source_value,
        original_run=RUN, original_commit=BASE, original_overall_conclusion="failure",
        original_native_job_conclusion="success", original_delivery_job_conclusion="failure",
        original_failure_preserved=pin["failure"], original_failure_log_refetched_here=False,
        original_artifact=pin["artifact"], original_source_files_verified=852, new_source_files_verified=6,
        portable_files=15, native_summary=original_result["native"],
        original_windows_result=pin["windows_result"], original_native_json=pin["native_json"],
        original_source_and_reports_unchanged=True, full_original_envelope_verified=True,
        inventory_order="explicit-PureWindowsPath-relative", native_files_reordered_on_disk=False,
        native_or_uia_executions_here=0, application_rebuilt=False,
        prior_T35_matrix_repeated=False, physical_input=False, physical_sound=False, full_acceptance=False)
    save(output / "result.json", result)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("preflight", "verify"))
    parser.add_argument("--reader-commit", required=True)
    parser.add_argument("--original", type=Path, required=True)
    parser.add_argument("--work", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--receipt", type=Path)
    args = parser.parse_args()
    original = args.original.resolve()
    need(original != ROOT.resolve(), "Separate original checkout required")
    pin = pins()
    source_value = source(ROOT, args.reader_commit, original)
    if args.mode == "preflight":
        value = dict(passed=True, unique_source_files=858, original_commit=BASE,
                     reader_commit=args.reader_commit, source=source_value)
        if args.receipt:
            save(args.receipt, value)
        else:
            print(json.dumps(value, ensure_ascii=False))
        return
    need(args.work is not None and args.output is not None, "Work/output required")
    work, output = args.work.resolve(), args.output.resolve()
    need(all(base != output and base not in output.parents and base != work and base not in work.parents
             for base in (ROOT.resolve(), original)), "Input/output inside a source checkout")
    try:
        value = verify(work, original, output, args.reader_commit, source_value, pin)
        print(json.dumps(dict(passed=True, original_run=RUN, native=value["native_summary"], native_repeated=False), ensure_ascii=False))
    except BaseException as error:
        if output.is_dir() and not (output / "failure.json").exists():
            save(output / "failure.json", dict(passed=False, error=f"{type(error).__name__}: {error}"[:2048],
                original_run=RUN, original_failure_preserved=True, native_repeated=False, full_acceptance=False))
        raise


if __name__ == "__main__":
    main()
