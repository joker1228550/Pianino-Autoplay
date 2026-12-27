#!/usr/bin/env python3
"""Read bounded phase metadata beside the exact failed 9cda journal workload.

This is a diagnostic reader. A complete record stream, or a passing rerun,
does not accept T24/T34 or identify which component allocated a handle.
"""
import argparse
import ast
from hashlib import sha256
import importlib
import json
from pathlib import Path
import re
import subprocess
import sys
import zipfile

from diagnostic_handle_types import MAX_HANDLES, MAX_BYTES as HANDLE_BYTES
from diagnostic_owned_windows import BOUNDS as WINDOW_BOUNDS, REASONS as WINDOW_REASONS

ROOT = Path(__file__).resolve().parents[3]
PRODUCT = "9cda276a6ad8eef7e6799a9f121d89bab850c05d"
PRODUCT_TREE = "3e2583e85ebd4f9c61f29d88270c19100ad5f0d6"
REPOSITORY = "joker1228550/Pianino-Autoplay"
RUN, ATTEMPT, JOB, ARTIFACT = 52035672710, 1, 160893432348, 17946089415
OUTER_BYTES = 101485772
OUTER_SHA256 = "0209713aea0d379c6f7e01b7c6017e46447a8efc4461f786f90cb99b8f44b1dc"
PACKAGE = "Pianino_Studio_3.18.7_R2_Portable.zip"
PORTABLE_BYTES = 30965333
PORTABLE_SHA256 = "f77bdcd14dfbc8b94d6f22de38aaab57745870b63f09bbf6882e01661f8c477e"
EXE_SHA256 = "0d6ed3798d0c1d8b3d40e3f1a3a8b85e8a5dd9d3a3bec5197ed1a1c68d01dc3a"
REFERENCE_SHA256 = "3ee3615131b85715da98a88eb5c6d07f6e79481bbdf3ab335c7879690219aac2"
REFERENCE_SAMPLES_SHA256 = "5bbe2044262b04b997f7d2470dfeba984dae3dd95bdebd8a6402644b86b9f714"
SCHEMA = "pianino.journal-phase-census.v1"
INPUT_SCHEMA = "pianino.journal-phase-input.v1"
SECONDS, CYCLES = 60, 12
PHASES = ("before-start", "playing", "paused", "resumed", "stopped", "hud-open", "hud-cancelled")
POSITION = "existing-observe_phase-hook-before-next-original-workload-operation"
MAX_RECORD_BYTES, MAX_PROGRESS_BYTES, MAX_TRACE_BYTES = 256 << 10, 24 << 20, 32 << 20
MAX_RESULT_BYTES = 16 << 20
BOUNDS = dict(records=CYCLES * len(PHASES), record_bytes=MAX_RECORD_BYTES,
              progress_bytes=MAX_PROGRESS_BYTES, trace_bytes=MAX_TRACE_BYTES,
              sample_ns=1_000_000_000, handle_bytes=HANDLE_BYTES,
              handles=MAX_HANDLES, windows=WINDOW_BOUNDS)
SCOPE = dict(diagnostic_only=True, instrumented_run=True, atomic_with_resources=False,
             full_T24_accepted=False, full_T34_accepted=False, root_cause_proven=False,
             original_resource_gate_unchanged=True, product_rebuilt=False)
RESOURCE_FAILURE = "ValueError: Short resource screen exceeded limits; retain raw evidence"
COUNTERS = {"private_bytes", "working_set_bytes", "handles", "gdi", "user_objects", "cpu_100ns"}
TYPE_LABELS = {"Process", "Thread", "Event", "Mutant", "Semaphore", "Timer", "Section", "IoCompletion", "Job", "File"}
COLLECTOR_FILES = (
    ".github/workflows/pianino-journal-phase-census.yml",
    ".github/scripts/journal_phase_retained.js",
) + tuple("rust/baseline/tools/" + name for name in (
    "diagnostic_journal_phase_window.py", "diagnostic_journal_phase_receipt.py",
    "test_diagnostic_journal_phase.py", "diagnostic_journal_phase.md",
    "diagnostic_handle_types.py", "diagnostic_owned_windows.py"))
WORKLOAD_SEEDS = tuple("rust/baseline/tools/" + name for name in (
    "portable_journal_soak.py", "portable_journal_soak_receipt.py",
    "test_portable_journal_soak_receipt.py", "portable_mixed_soak.py", "portable_soak_receipt.py",
    "portable_zip_receipt.py", "text_scale_receipt.py", "desktop_settings_window.py",
    "browser_window.py", "browser_receipt.py", "accessibility_window.py", "accessibility_receipt.py",
    "accessibility_client.ps1", "accessibility_client.cs", "recognition_window.py",
    "diagnostic_export_window.py", "diagnostic_export_receipt.py", "diagnostic_resource_receipt.py")) + (
    ".github/scripts/portable_journal_retained.js", ".github/scripts/rust_candidate_receipt.py",
    ".github/workflows/pianino-portable-journal-soak.yml", ".github/workflows/pianino-portable-soak.yml",
    ".github/workflows/pianino-c9.yml", "Release3187Package/rust_contract.py",
    "rust/crates/neon/src/diagnostics.rs", "rust/crates/neon/src/diagnostics_resources.rs",
    "rust/crates/neon/src/win/diagnostic_export.rs")


def require(value, message):
    if not value:
        raise ValueError(message)


def integer(value, low=0, high=(1 << 63) - 1):
    return type(value) is int and low <= value <= high


def digest(raw):
    return sha256(raw).hexdigest()


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False).encode("utf-8")


def parse(raw):
    def unique(pairs):
        value = {}
        for key, item in pairs:
            require(key not in value, "duplicate diagnostic JSON key")
            value[key] = item
        return value

    def invalid(_):
        raise ValueError("nonfinite diagnostic JSON")

    return json.loads(raw, object_pairs_hook=unique, parse_constant=invalid)


def read_bounded(path, maximum):
    path = Path(path)
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= maximum,
            "missing, linked or oversized diagnostic input: " + path.name)
    with path.open("rb") as source:
        raw = source.read(maximum + 1)
    require(0 < len(raw) <= maximum, "diagnostic input grew beyond its bound")
    return raw


def pin(raw, name):
    return dict(file=name, bytes=len(raw), sha256=digest(raw))


def source_pins(root, commit, names):
    root = Path(root)
    require(type(commit) is str and re.fullmatch("[0-9a-f]{40}", commit)
            and subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, timeout=10).decode().strip() == commit,
            "diagnostic checkout commit differs")
    require(0 < len(names) <= 128 and len(set(names)) == len(names), "diagnostic source inventory bound")
    stream = subprocess.check_output(["git", "cat-file", "--batch"], cwd=root, timeout=20,
        input="".join(f"{commit}:{name}\n" for name in names).encode())
    require(len(stream) <= 8 << 20, "diagnostic source byte bound")
    cursor, records = 0, []
    for name in names:
        end = stream.index(b"\n", cursor)
        fields = stream[cursor:end].split()
        require(len(fields) == 3 and fields[1] == b"blob", "uncommitted diagnostic source: " + name)
        size, cursor = int(fields[2]), end + 1
        require(0 < size <= 512 << 10, "diagnostic source file bound")
        raw = stream[cursor:cursor + size]
        require(len(raw) == size and stream[cursor + size:cursor + size + 1] == b"\n"
                and read_bounded(root / name, 512 << 10) == raw,
                "diagnostic source bytes differ: " + name)
        records.append(pin(raw, name)); cursor += size + 1
    require(cursor == len(stream), "trailing diagnostic source bytes")
    return records


def workload_sources(root):
    """Pin the original closure, including local Python imports, before import."""
    root = Path(root).resolve(strict=True)
    names, pending = set(WORKLOAD_SEEDS), list(WORKLOAD_SEEDS)
    search = ("rust/baseline/tools", ".github/scripts", "Release3187Package")
    while pending:
        name = pending.pop()
        if not name.endswith(".py"):
            continue
        tree = ast.parse(read_bounded(root / name, 512 << 10))
        modules = set()
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                modules.update(alias.name.split(".")[0] for alias in node.names)
            elif isinstance(node, ast.ImportFrom) and node.level == 0 and node.module:
                modules.add(node.module.split(".")[0])
        for module in modules:
            for directory in search:
                path = directory + "/" + module + ".py"
                if (root / path).is_file() and path not in names:
                    names.add(path); pending.append(path)
                    require(len(names) <= 128, "original Python closure bound")
    return source_pins(root, PRODUCT, tuple(sorted(names)))


def guard_cached_sources(root, pins):
    root = Path(root).resolve(strict=True)
    for row in pins:
        if row["file"].endswith(".py"):
            module = sys.modules.get(Path(row["file"]).stem)
            if module is not None:
                source = getattr(module, "__file__", None)
                require(source is not None and Path(source).resolve(strict=True) == root / row["file"],
                        "cached original helper belongs to another checkout: " + row["file"])
                require(pin(read_bounded(source, 512 << 10), row["file"]) == row,
                        "cached original helper bytes differ")


def original_reader(root, pins):
    guard_cached_sources(root, pins)
    sys.path.insert(0, str(Path(root) / "rust/baseline/tools"))
    reader = importlib.import_module("portable_journal_soak_receipt")
    guard_cached_sources(root, pins)
    return reader


def producer_identity(run, artifact, job):
    """Normalize actual API fields; preserve the failed producer conclusion."""
    require(all(type(run.get(k)) is int for k in ("id", "run_attempt"))
            and all(type(job.get(k)) is int for k in ("id", "run_id", "run_attempt"))
            and run.get("id") == RUN and run.get("run_attempt") == ATTEMPT and run.get("head_sha") == PRODUCT
            and run.get("head_commit", {}).get("tree_id") == PRODUCT_TREE
            and run.get("path") == ".github/workflows/pianino-c9.yml"
            and run.get("status") == "completed" and run.get("conclusion") == "failure"
            and run.get("repository", {}).get("full_name") == REPOSITORY
            and run.get("head_repository", {}).get("full_name") == REPOSITORY,
            "wrong original failed producer")
    expected = dict(id=ARTIFACT, name=f"pianino-c9-portable-{PRODUCT}-{RUN}-{ATTEMPT}",
                    size_in_bytes=OUTER_BYTES, digest="sha256:" + OUTER_SHA256, expired=False)
    require(all(artifact.get(k) == v and type(artifact.get(k)) is type(v) for k, v in expected.items())
            and artifact.get("workflow_run", {}).get("id") == RUN
            and artifact.get("workflow_run", {}).get("head_sha") == PRODUCT,
            "wrong original artifact authority")
    require(job.get("id") == JOB and job.get("run_id") == RUN and job.get("run_attempt") == ATTEMPT
            and job.get("head_sha") == PRODUCT and job.get("name") == "native-portable"
            and job.get("status") == "completed" and job.get("conclusion") == "failure",
            "wrong original failed native-portable job")
    return dict(repository=REPOSITORY,
        run=dict(id=RUN, run_attempt=ATTEMPT, head_sha=PRODUCT, tree_id=PRODUCT_TREE,
                 path=run["path"], status=run["status"], conclusion=run["conclusion"]),
        job={k: job[k] for k in ("id", "run_id", "run_attempt", "head_sha", "name", "status", "conclusion")},
        artifact=dict(**expected, workflow_run=dict(id=RUN, head_sha=PRODUCT)))


def artifact_members(outer):
    raw = read_bounded(outer, OUTER_BYTES)
    require(len(raw) == OUTER_BYTES and digest(raw) == OUTER_SHA256, "exact original artifact bytes differ")
    import io
    expected = {PACKAGE: (PORTABLE_BYTES, PORTABLE_SHA256),
                "journal-smoke/result.json": (30300, REFERENCE_SHA256),
                "journal-smoke/samples.jsonl": (2972, REFERENCE_SAMPLES_SHA256)}
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        require(len(archive.infolist()) <= 4096, "original artifact member bound")
        names = archive.namelist()
        files = {}
        for name, (size, sha) in expected.items():
            require(names.count(name) == 1 and archive.getinfo(name).file_size == size,
                    "original artifact member inventory differs")
            value = archive.read(name)
            require(len(value) == size and digest(value) == sha, "original artifact member bytes differ")
            files[name] = value
    return files


def prepare(outer, api_root, output):
    api_root, output = Path(api_root), Path(output)
    producer = producer_identity(parse(read_bounded(api_root / "run.json", 1 << 20)),
        parse(read_bounded(api_root / "artifact.json", 1 << 20)),
        parse(read_bounded(api_root / "job.json", 1 << 20)))
    files = artifact_members(outer)
    value = dict(schema=INPUT_SCHEMA, producer=producer, product=PRODUCT, exe_sha256=EXE_SHA256,
                 outer=dict(bytes=OUTER_BYTES, sha256=OUTER_SHA256),
                 members=[pin(files[name], name) for name in sorted(files)], **SCOPE)
    output.mkdir()
    for source, target in ((PACKAGE, "candidate.zip"), ("journal-smoke/result.json", "original-result.json"),
                           ("journal-smoke/samples.jsonl", "original-samples.jsonl")):
        with (output / target).open("xb") as stream:
            stream.write(files[source])
    with (output / "input.json").open("xb") as stream:
        stream.write(canonical(value) + b"\n")
    return value


def checked_input(folder, reader):
    folder = Path(folder)
    value = parse(read_bounded(folder / "input.json", MAX_RECORD_BYTES))
    require(set(value) == {"schema", "producer", "product", "exe_sha256", "outer", "members", *SCOPE}
            and value["schema"] == INPUT_SCHEMA and value["product"] == PRODUCT
            and value["exe_sha256"] == EXE_SHA256 and all(value[k] is v for k, v in SCOPE.items())
            and value["outer"] == dict(bytes=OUTER_BYTES, sha256=OUTER_SHA256), "diagnostic input scope/binding differs")
    producer = value["producer"]
    require(type(producer) is dict and set(producer) == {"repository", "run", "job", "artifact"}
            and producer.get("repository") == REPOSITORY
            and producer.get("run") == dict(id=RUN, run_attempt=ATTEMPT, head_sha=PRODUCT, tree_id=PRODUCT_TREE,
                path=".github/workflows/pianino-c9.yml", status="completed", conclusion="failure")
            and producer.get("job") == dict(id=JOB, run_id=RUN, run_attempt=ATTEMPT, head_sha=PRODUCT,
                name="native-portable", status="completed", conclusion="failure")
            and producer.get("artifact") == dict(id=ARTIFACT, name=f"pianino-c9-portable-{PRODUCT}-{RUN}-{ATTEMPT}",
                size_in_bytes=OUTER_BYTES, digest="sha256:" + OUTER_SHA256, expired=False,
                workflow_run=dict(id=RUN, head_sha=PRODUCT)), "retained failed producer binding differs")
    portable = reader.portable_input(folder / "candidate.zip", PRODUCT)
    require(portable.sha256 == PORTABLE_SHA256 and len(portable.raw) == PORTABLE_BYTES
            and digest(portable.files["Pianino_Studio.exe"]) == EXE_SHA256, "retained product image changed")
    reference_raw = read_bounded(folder / "original-result.json", MAX_RESULT_BYTES)
    sample_raw = read_bounded(folder / "original-samples.jsonl", 8 << 20)
    require(digest(reference_raw) == REFERENCE_SHA256 and digest(sample_raw) == REFERENCE_SAMPLES_SHA256,
            "original failed reference bytes changed")
    members = {PACKAGE: portable.raw, "journal-smoke/result.json": reference_raw, "journal-smoke/samples.jsonl": sample_raw}
    require(value["members"] == [pin(members[n], n) for n in sorted(members)], "retained member bindings differ")
    reference = parse(reference_raw)
    stats = reader.inspect_samples([parse(line) for line in sample_raw.splitlines()], reference["pid"], SECONDS,
                                   development_smoke=True)
    require(reference["samples"] == [parse(line) for line in sample_raw.splitlines()]
            and reference["resources"] == stats and reference["passed"] is False
            and reference["failure"] == RESOURCE_FAILURE
            and stats["baseline"]["handles"] == 267 and stats["final"]["handles"] == 269
            and stats["handle_medians_not_increased"] is False,
            "original resource failure was replaced")
    return value, portable, reference


def screen_outcome(report, stats):
    passed = stats["private_growth_within_10_percent"] and stats["handle_medians_not_increased"]
    require(type(passed) is bool and report.get("resources") == stats and report.get("passed") is passed,
            "original resource outcome changed")
    require((passed and "failure" not in report) or (not passed and report.get("failure") == RESOURCE_FAILURE),
            "resource-only completion has another failure")
    return passed


def validate_counters(value):
    require(type(value) is dict and set(value) == COUNTERS
            and all(integer(v) for v in value.values())
            and all(value[k] > 0 for k in ("private_bytes", "working_set_bytes", "handles")),
            "phase process counters invalid")


def validate_types(value):
    require(type(value) is dict, "handle histogram missing")
    status = value.get("status")
    if status == "observed":
        require(set(value) == {"status", "count", "by_type"} and integer(value["count"], 1, MAX_HANDLES)
                and type(value["by_type"]) is dict and 0 < len(value["by_type"]) <= MAX_HANDLES,
                "handle histogram fields/count differ")
        require(all(type(k) is str and re.fullmatch("[1-9][0-9]{0,4}", k) and int(k) <= 65535
                    and integer(v, 1, MAX_HANDLES) for k, v in value["by_type"].items())
                and sum(value["by_type"].values()) == value["count"], "handle histogram sum/type differs")
    elif status == "unavailable":
        require(set(value) == {"status", "ntstatus"} and type(value["ntstatus"]) is str
                and re.fullmatch("[0-9a-f]{8}", value["ntstatus"]), "handle query refusal differs")
    else:
        require(set(value) == {"status"} and status in ("invalid-snapshot", "bounded-refusal"),
                "unknown handle histogram refusal")
    return status == "observed"


def validate_calibration(value):
    require(type(value) is dict, "missing type calibration")
    if value.get("status") == "observed":
        require(set(value) == {"status", "types"} and type(value["types"]) is dict
                and set(value["types"]) == TYPE_LABELS
                and all(integer(v, 1, 65535) for v in value["types"].values())
                and len(set(value["types"].values())) == len(TYPE_LABELS), "type calibration differs")
    elif value.get("status") == "refused":
        require(value == dict(status="refused", reason="calibration-unavailable"), "calibration refusal differs")
    elif value.get("status") == "invalid-calibration":
        require(set(value) == {"status"}, "calibration fields differ")
    else:
        validate_types(value)


def validate_windows(value, identity, started, finished):
    fields = {"status", "windows", "pid", "owner_hwnd", "started_ns", "finished_ns",
              "enumerated_candidates", "distinct_candidates"}
    require(type(value) is dict and value.get("status") in ("observed", "refused")
            and set(value) == fields | ({"reason"} if value.get("status") == "refused" else set())
            and value["pid"] == identity["pid"] and value["owner_hwnd"] == identity["owner_hwnd"]
            and integer(value["started_ns"], started, finished)
            and integer(value["finished_ns"], value["started_ns"], finished)
            and integer(value["enumerated_candidates"], 0, WINDOW_BOUNDS["candidates"] + 1)
            and integer(value["distinct_candidates"], 0, value["enumerated_candidates"]),
            "owned-window identity/clock/fields differ")
    if value["status"] == "refused":
        require(value["reason"] in WINDOW_REASONS and value["windows"] == [], "partial refused windows leaked")
        return False
    rows = value["windows"]
    require(type(rows) is list and 0 < len(rows) <= WINDOW_BOUNDS["owned_windows"]
            and value["finished_ns"] - value["started_ns"] <= WINDOW_BOUNDS["capture_ns"],
            "owned-window capture bound")
    keys = {"hwnd", "pid", "tid", "class_name", "visible", "parent_hwnd", "owner_hwnd"}
    for row in rows:
        require(type(row) is dict and set(row) == keys and integer(row["pid"], 1, 0xffffffff) and row["pid"] == identity["pid"]
                and integer(row["hwnd"], 1) and integer(row["tid"], 1, 0xffffffff)
                and integer(row["parent_hwnd"]) and integer(row["owner_hwnd"])
                and type(row["visible"]) is bool and type(row["class_name"]) is str
                and 0 < len(row["class_name"]) < WINDOW_BOUNDS["class_buffer_chars"]
                and not any(ord(ch) < 32 for ch in row["class_name"]), "foreign/extra owned-window metadata")
    hwnds = [r["hwnd"] for r in rows]
    require(hwnds == sorted(set(hwnds)) and identity["owner_hwnd"] in hwnds, "window order/owner missing")
    return True


def validate_trace(trace, report, progress):
    fields = {"schema", "collector_commit", "workload_commit", "collector_sources", "workload_sources",
              "bounds", "position", "identity", "origin_ns", "calibration", "input", "result", "progress",
              "package_after", "snapshots", "original_passed", "original_failure", *SCOPE}
    require(type(trace) is dict and set(trace) == fields and trace["schema"] == SCHEMA
            and trace["workload_commit"] == PRODUCT and trace["bounds"] == BOUNDS and trace["position"] == POSITION
            and all(trace[k] is v for k, v in SCOPE.items()), "phase diagnostic scope changed")
    require(trace["original_passed"] is report["passed"] and trace["original_failure"] == report.get("failure"),
            "original producer outcome overwritten")
    identity = trace["identity"]
    require(type(identity) is dict and set(identity) == {"pid", "created_100ns", "owner_hwnd", "exe_sha256"}
            and integer(identity["pid"], 1, 0xffffffff) and identity["pid"] == report["pid"]
            and identity["owner_hwnd"] == report["hwnd"] and integer(identity["owner_hwnd"], 1)
            and integer(identity["created_100ns"], 1) and identity["exe_sha256"] == EXE_SHA256
            and integer(trace["origin_ns"], 1), "phase retained identity absent")
    validate_calibration(trace["calibration"])
    require(trace["progress"] == pin(progress, "phase-progress.jsonl") and progress.endswith(b"\n"),
            "phase progress bytes differ")
    records = [parse(line) for line in progress.splitlines()]
    require(len(records) == CYCLES * len(PHASES) and records == trace["snapshots"]
            and len(report["samples"]) == CYCLES, "phase/cycle coverage incomplete")
    expected = [(cycle, phase) for cycle in range(1, CYCLES + 1) for phase in PHASES]
    previous, cpu = trace["origin_ns"], 0
    types_seen, windows_seen, adjacent_mismatch = 0, 0, 0
    records_fields = {"ordinal", "cycle", "phase", "started_ns", "finished_ns", "elapsed_start_ms", "elapsed_end_ms",
                      "identity", "before", "after", "handle_types", "windows"}
    for ordinal, (record, (cycle, phase)) in enumerate(zip(records, expected), 1):
        require(type(record) is dict and set(record) == records_fields
                and len(canonical(record)) + 1 <= MAX_RECORD_BYTES
                and integer(record["ordinal"], 1) and integer(record["cycle"], 1)
                and record["ordinal"] == ordinal and record["cycle"] == cycle and record["phase"] == phase
                and record["identity"] == identity, "phase identity/order/record fields differ")
        start, end = record["started_ns"], record["finished_ns"]
        require(integer(start, previous) and integer(end, start, start + BOUNDS["sample_ns"])
                and integer(record["elapsed_start_ms"], 0, SECONDS * 1000 + 15000)
                and integer(record["elapsed_end_ms"], record["elapsed_start_ms"], SECONDS * 1000 + 15000)
                and abs(record["elapsed_start_ms"] - (start - trace["origin_ns"]) / 1_000_000) <= 1
                and abs(record["elapsed_end_ms"] - (end - trace["origin_ns"]) / 1_000_000) <= 1,
                "phase clock/budget differs")
        for counter in (record["before"], record["after"]):
            validate_counters(counter)
            require(counter["cpu_100ns"] >= cpu, "phase process CPU moved backwards")
            cpu = counter["cpu_100ns"]
        types = validate_types(record["handle_types"])
        types_seen += types
        if types:
            adjacent_mismatch += not (record["before"]["handles"] == record["handle_types"]["count"] == record["after"]["handles"])
        windows_seen += validate_windows(record["windows"], identity, start, end)
        sample = report["samples"][cycle - 1]
        require(record["elapsed_end_ms"] <= sample["elapsed_ms"] + 1, "phase follows original settled sample")
        if phase == "before-start":
            require(abs(record["elapsed_start_ms"] - (sample["elapsed_ms"] - sample["action_ms"])) <= 2,
                    "phase changed original cycle start")
        previous = end
    return dict(records=len(records), handle_type_observations=types_seen, owned_window_observations=windows_seen,
                adjacent_handle_count_mismatches=adjacent_mismatch,
                phase_observer_seconds=sum(r["finished_ns"] - r["started_ns"] for r in records) / 1_000_000_000)


def validate_workload(reader, root, report, portable):
    """Reuse the original validators without rewriting a failed result to pass."""
    require(report.get("schema") == "pianino.portable.mixed-soak.v1" and report.get("journal_schema") == reader.SCHEMA
            and report.get("product_commit") == report.get("controller_commit") == PRODUCT
            and report.get("controller") == reader.source_binding(PRODUCT)
            and report.get("portable") == reader.zip_binding(portable)
            and report.get("limitations") == reader.LIMITATIONS and report.get("admission") is None
            and report.get("logger_enabled") is True and report.get("requested_seconds") == SECONDS
            and type(report.get("clean_exits")) is int and report["clean_exits"] == 1
            and report.get("cleanup_errors") == [], "original journal workload incomplete")
    require(all(report.get(key) is False for key in ("physical_audio", "physical_game", "full_T24_accepted", "clean_os_install_verified"))
            and report.get("diagnostic_only") is True and report.get("instrumented_run") is True
            and report.get("full_T34_accepted") is False and report.get("root_cause_proven") is False
            and report.get("original_resource_gate_unchanged") is True, "instrumented result claimed acceptance")
    expected_inventory = reader.inventory(portable.files)
    require(report.get("inventory_before") == expected_inventory
            and report.get("exe_sha256") == EXE_SHA256
            and report.get("worker_sha256") == digest(portable.files["pianino-profile.exe"]), "original package identity differs")
    samples_raw = read_bounded(root / "samples.jsonl", 8 << 20)
    samples = [parse(line) for line in samples_raw.splitlines()]
    require(samples == report.get("samples") and len(samples) == CYCLES, "original settled samples differ")
    stats = reader.inspect_samples(samples, report["pid"], SECONDS, development_smoke=True)
    require(type(report.get("elapsed_ms")) is int and SECONDS * 1000 - 1 <= report["elapsed_ms"] <= SECONDS * 1000 + 15000
            and samples[-1]["elapsed_ms"] <= report["elapsed_ms"], "original 60-second duration differs")
    passed = screen_outcome(report, stats)
    if passed:
        require(report.get("inventory_after") == expected_inventory and "partial_journal" not in report,
                "successful original package/terminal differs")
    else:
        require("inventory_after" not in report, "failed original result was completed after its failure")
        partial = report.get("partial_journal", {})
        require(partial.get("accepted") is False and type(partial.get("files")) is list,
                "failed original journal retention missing")
    fixture = reader.checked(root, report.get("fixture", {}), 4096)
    require(fixture == reader.fixture_bytes() and report.get("fixture_after_sha256") == digest(fixture), "existing exercise changed")
    journals = report.get("journal_files", [])
    require(type(journals) is list and len({Path(entry.get("file", "")).name for entry in journals}) == len(journals),
            "original journal inventory differs")
    raw, manual = reader.journal_bytes({Path(entry["file"]).name: reader.checked(root, entry, 4 << 20) for entry in journals},
                                      report["pid"], PRODUCT, SECONDS)
    resource = report.get("journal_resource", {})
    require(Path(resource.get("file", "")).name == manual["first_file"].replace(".pndiag", ".pnresource"),
            "original resource sidecar identity differs")
    lines, count = reader.resource_coverage(reader.checked(root, resource, 2 << 20), raw, SECONDS)
    archive_raw, marker = (reader.checked(root, report.get(key, {})) for key in ("journal_export", "journal_manifest"))
    require(report["journal_export"]["file"] == "journal-export/diagnostics.zip"
            and report["journal_manifest"]["file"] == "journal-export/diagnostics.manifest", "original export inventory differs")
    files = reader.archive_bytes(archive_raw, marker, False)
    reader.exported_journal(files, raw, lines, PRODUCT)
    reader.journal_transcript(report, reader.checked(root, report.get("transcript", {}), 8 << 20))
    reader.companion_export(root, report, files, archive_raw, marker)
    captures = report.get("captures", [])
    require(len(captures) == 1 and captures[0].get("file") == "soak-final.png", "original capture inventory differs")
    png = read_bounded(root / "soak-final.png", 8 << 20)
    require(digest(png) == captures[0].get("sha256"), "original capture bytes differ")
    reader.png_pixels(png, (880, 520))
    if not passed:
        originals = {Path(entry["file"]).name: reader.checked(root, entry, 4 << 20) for entry in [*journals, resource]}
        retained = {Path(entry["file"]).name: reader.checked(root, entry, 4 << 20) for entry in report["partial_journal"]["files"]}
        require(retained == originals, "failed retained journal bytes differ")
    return dict(original_resource_screen_passed=passed, resources=stats, real_journal_and_export=True,
                resource_samples=count, manual_journal=manual, settled_samples_sha256=digest(samples_raw))


def verify(folder, input_root, collector_commit, workload_root):
    folder, input_root, workload_root = (Path(p).resolve(strict=True) for p in (folder, input_root, workload_root))
    collector = source_pins(ROOT, collector_commit, COLLECTOR_FILES)
    workload = workload_sources(workload_root)
    reader = original_reader(workload_root, workload)
    inputs, portable, reference = checked_input(input_root, reader)
    trace = parse(read_bounded(folder / "phase-census.json", MAX_TRACE_BYTES))
    report_raw = read_bounded(folder / "result.json", MAX_RESULT_BYTES)
    report = parse(report_raw)
    require(trace.get("collector_commit") == report.get("collector_commit") == collector_commit
            and trace.get("collector_sources") == collector and trace.get("workload_sources") == workload
            and trace.get("input") == inputs and trace.get("result") == pin(report_raw, "result.json"),
            "diagnostic source/input/result binding differs")
    original = validate_workload(reader, folder, report, portable)
    require(trace.get("package_after") == reader.inventory(portable.files), "post-workload Portable changed")
    progress = read_bounded(folder / "phase-progress.jsonl", MAX_PROGRESS_BYTES)
    census = validate_trace(trace, report, progress)
    return dict(schema=SCHEMA, diagnostic_reader_passed=True, collector_commit=collector_commit,
                workload_commit=PRODUCT, portable_sha256=PORTABLE_SHA256, artifact_id=ARTIFACT,
                producer_run=RUN, original_reference_passed=reference["passed"], original_failure=report.get("failure"),
                reference_resources=reference["resources"], original_workload_complete=True,
                **SCOPE, **original, **census,
                report_sha256=digest(report_raw), phase_progress_sha256=digest(progress))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    prepare_args = sub.add_parser("prepare")
    for name in ("outer", "api-root", "output"):
        prepare_args.add_argument("--" + name, type=Path, required=True)
    check = sub.add_parser("verify")
    for name in ("folder", "input-root", "workload-root"):
        check.add_argument("--" + name, type=Path, required=True)
    check.add_argument("--collector-commit", required=True)
    args = parser.parse_args()
    value = (prepare(args.outer, args.api_root, args.output) if args.action == "prepare" else
             verify(args.folder, args.input_root, args.collector_commit, args.workload_root))
    print(json.dumps(value, sort_keys=True, allow_nan=False))


if __name__ == "__main__":
    main()
