#!/usr/bin/env python3
"""Independent, bounded readback of optional T34 PSS metadata.

An observed type/index correspondence and a thread start module do not prove
which component allocated a handle. This reader never accepts T34.
"""
import argparse
from collections import Counter
from hashlib import sha256
import importlib.util
import json
from pathlib import Path
import re
import subprocess
import sys

from diagnostic_object_census import (
    BOUNDS, CAPTURE_FLAGS, CHILD_TIMEOUT_SECONDS, MAX_CAPTURE_NS, MAX_HANDLES,
    MAX_MODULES, MAX_MODULE_UNITS, MAX_NAME_UNITS, MAX_RECORD_BYTES, MAX_THREADS,
    REASONS, PSS_HANDLE_HAVE_TYPE, PSS_OBJECT_TYPES, canonical, integer, require,
    safe_name, thread_modules, type_correspondence,
)

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.owned-object-census.v2"
POSITION = "after-existing-client-transition-resource-sample-before-next-workload-operation"
SCOPE = "owned PSS metadata; adjacent handle correspondence and thread start module, not allocation ownership"
PHASES = ("before_exit", "after_exit", "after_new_client", "before_final_exit", "after_final_exit")
MAX_TRACE_BYTES = 16 * 1024 * 1024
MAX_PROGRESS_BYTES = 12 * 1024 * 1024
MAX_ORIGINAL_BYTES = 8 * 1024 * 1024
MAX_CHILD_WALL_NS = (CHILD_TIMEOUT_SECONDS + 2) * 1_000_000_000
COLLECTOR_FILES = tuple("rust/baseline/tools/" + name for name in (
    "diagnostic_object_census.py", "diagnostic_object_census_receipt.py",
    "diagnostic_object_census_window.py", "diagnostic_object_census.md",
    "test_diagnostic_object_census.py"))
WORKLOAD_FILES = tuple("rust/baseline/tools/" + name for name in (
    "diagnostic_close_cycles.py", "diagnostic_cycle_receipt.py", "diagnostic_handle_types.py",
    "diagnostic_export_window.py", "diagnostic_export_receipt.py", "portable_mixed_soak.py"))


def digest(raw):
    return sha256(raw).hexdigest()


def row_hash(value):
    return digest(canonical(value))


def pin(raw, name):
    return dict(file=name, bytes=len(raw), sha256=digest(raw))


def parse(raw):
    def unique(pairs):
        value = {}
        for key, item in pairs:
            require(key not in value, "duplicate census JSON key")
            value[key] = item
        return value

    def invalid(_):
        raise ValueError("nonfinite census JSON")

    return json.loads(raw, object_pairs_hook=unique, parse_constant=invalid)


def read_bounded(path, maximum):
    path = Path(path)
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= maximum,
            "missing, linked or oversized census input")
    with path.open("rb") as source:
        raw = source.read(maximum + 1)
    require(0 < len(raw) <= maximum, "census input grew beyond its bound")
    return raw


def source_pins(root, commit, names):
    root = Path(root)
    require(type(commit) is str and re.fullmatch("[0-9a-f]{40}", commit), "exact census source commit required")
    stream = subprocess.check_output(["git", "cat-file", "--batch"], cwd=root,
        input="".join(f"{commit}:{name}\n" for name in names).encode(), timeout=15)
    require(len(stream) <= 4 * 1024 * 1024, "census source stream bound")
    result, cursor = [], 0
    for name in names:
        end = stream.index(b"\n", cursor)
        header = stream[cursor:end].split()
        require(len(header) == 3 and header[1] == b"blob", "uncommitted census source")
        size, cursor = int(header[2]), end + 1
        require(0 < size <= MAX_RECORD_BYTES, "census source file bound")
        content = stream[cursor:cursor + size]
        require(len(content) == size and stream[cursor + size:cursor + size + 1] == b"\n",
                "census source stream differs")
        require(read_bounded(root / name, MAX_RECORD_BYTES) == content,
                "census source changed: " + name)
        result.append(pin(content, name))
        cursor += size + 1
    require(cursor == len(stream), "trailing census source bytes")
    return result


def validate_refusal(value, reasons=REASONS):
    require(type(value) is dict and set(value) == {"status", "reason", "code"}
            and value["status"] == "refused" and value["reason"] in reasons
            and (value["code"] is None or integer(value["code"], 0, 0xffffffff)),
            "invalid explicit census refusal")


def sorted_rows(rows, limit, key, fields, label):
    require(type(rows) is list and 0 < len(rows) <= limit, label + " count bound")
    require(all(type(row) is dict and set(row) == fields for row in rows),
            label + " fields differ; extra paths/content forbidden")
    values = [row[key] for row in rows]
    require(all(integer(value, 1) for value in values) and values == sorted(set(values)),
            label + " invalid/duplicate/unsorted identity")


def handle_rows(value):
    if value.get("status") == "refused":
        validate_refusal(value, {"handle-bound", "handle-query", "handle-layout"})
        return None
    require(set(value) == {"status", "rows"} and value["status"] == "observed",
            "invalid handle snapshot status")
    rows = value["rows"]
    sorted_rows(rows, MAX_HANDLES, "handle", {"handle", "type_index"}, "handle")
    require(all(integer(row["type_index"], 1, 65535) for row in rows), "invalid NT type index")
    return rows


def validate_capture(value, identity):
    require(type(value) is dict and len(canonical(value)) <= MAX_RECORD_BYTES, "census capture byte bound")
    if value.get("status") == "refused":
        validate_refusal(value)
        return dict(status="refused", reason=value["reason"], code=value["code"])
    require(set(value) == {"status", "identity", "capture_flags", "pointer_bits", "capture_ns",
            "before", "after", "pss_handles", "threads", "modules"}
            and value["status"] == "observed" and value["identity"] == identity
            and value["capture_flags"] == CAPTURE_FLAGS and type(value["capture_flags"]) is int
            and value["pointer_bits"] == 64 and type(value["pointer_bits"]) is int
            and integer(value["capture_ns"], 1, MAX_CAPTURE_NS), "census scope, owner, flags or duration differs")
    before, after = handle_rows(value["before"]), handle_rows(value["after"])
    pss = value["pss_handles"]
    sorted_rows(pss, MAX_HANDLES, "handle", {"handle", "flags", "object_type", "type_name"}, "PSS handle")
    for row in pss:
        require(integer(row["flags"], 0, 0x0f), "unsupported PSS handle flags")
        if row["flags"] & PSS_HANDLE_HAVE_TYPE:
            require(integer(row["object_type"], 0, 6), "invalid documented PSS object type")
        else:
            require(row["object_type"] is None, "PSS object type has no validity flag")
        require(row["type_name"] == PSS_OBJECT_TYPES.get(row["object_type"]),
                "PSS type label does not match documented object type")
    names = type_correspondence(before, pss, after) if before is not None and after is not None else None
    threads = value["threads"]
    sorted_rows(threads, MAX_THREADS, "tid",
                {"pid", "tid", "created_100ns", "start_address", "terminated"}, "thread")
    require(all(integer(row["pid"], 1, 0xffffffff) and row["pid"] == identity["pid"]
                and integer(row["tid"], 1, 0xffffffff) and integer(row["created_100ns"], identity["created_100ns"])
                and integer(row["start_address"]) and type(row["terminated"]) is bool for row in threads),
            "foreign thread, recycled identity or invalid start address")
    modules = value["modules"]
    if modules.get("status") == "refused":
        validate_refusal(modules, {"module-bound", "module-query", "module-layout", "module-changed"})
        mapped = [dict(**row, module_name=None, module_base=None, module_offset=None,
                       module_status="module-snapshot-unavailable") for row in threads]
    else:
        require(set(modules) == {"status", "rows"} and modules["status"] == "observed",
                "invalid module observation")
        rows = modules["rows"]
        sorted_rows(rows, MAX_MODULES, "base", {"base", "size", "name"}, "module")
        require(all(integer(row["size"], 1, 0xffffffff) and row["base"] + row["size"] < 1 << 64
                    and safe_name(row["name"], MAX_MODULE_UNITS) for row in rows),
                "invalid module bounds/basename; full paths forbidden")
        require(all(a["base"] + a["size"] <= b["base"] for a, b in zip(rows, rows[1:])),
                "overlapping or ambiguous module ranges")
        mapped = thread_modules(threads, rows)
    histogram = lambda rows: dict(sorted(Counter(str(row["type_index"]) for row in rows).items(),
                                        key=lambda item: int(item[0]))) if rows is not None else None
    return dict(status="observed", type_index_names=names,
                type_mapping_basis="documented PSS ObjectType with HAVE_TYPE and same handle value/index in adjacent NT snapshots; not atomic object identity",
                before_by_type=histogram(before), after_by_type=histogram(after),
                pss_handles=len(pss), unnamed_pss_handles=sum(row["type_name"] is None for row in pss),
                threads=mapped, module_status=modules["status"], root_cause_proven=False)


def expected_phases(original, steady):
    cycles = original["cycles"]
    count = 1000 if steady else 50
    require(len(cycles) == count, "census requires the unchanged completed workload")
    first = cycles[0]["client_pid"]
    if steady:
        return [("before_final_exit", count, first), ("after_final_exit", count, 0)]
    second = cycles[25]["client_pid"]
    require(first != second, "short census requires the original second client")
    return [("before_exit", 25, first), ("after_exit", 25, 0), ("after_new_client", 25, second),
            ("before_final_exit", count, second), ("after_final_exit", count, 0)]


def validate_trace(trace, original, original_pin, reference_pin):
    require(type(trace) is dict and set(trace) == {"schema", "collector_commit", "workload_commit", "mode",
        "diagnostic_only", "instrumented_run", "atomic_with_resources", "full_t34", "root_cause_proven",
        "scope", "position", "bounds", "collector_sources", "workload_sources", "identity", "process",
        "reference", "original_cycles", "progress", "original_passed", "original_error", "snapshots"},
        "census trace fields differ")
    require(trace["schema"] == SCHEMA and trace["workload_commit"] == original["commit"]
            and re.fullmatch("[0-9a-f]{40}", trace["collector_commit"]), "census source identity differs")
    require(trace["diagnostic_only"] is True and trace["instrumented_run"] is True
            and trace["atomic_with_resources"] is False and trace["full_t34"] is False
            and trace["root_cause_proven"] is False, "census cannot accept T34 or an allocation cause")
    require(trace["scope"] == SCOPE and trace["position"] == POSITION and trace["bounds"] == BOUNDS,
            "census scope/bounds changed")
    require(trace["original_cycles"] == original_pin and trace["reference"] == reference_pin
            and trace["original_passed"] is original["passed"]
            and trace["original_error"] == original.get("error") and trace["process"] == original["process"],
            "census altered original workload, result or executable reference")
    identity = trace["identity"]
    require(type(identity) is dict and set(identity) == {"pid", "created_100ns", "owner_hwnd", "exe_sha256"}
            and integer(identity["pid"], 1, 0xffffffff) and identity["pid"] == original["process"]["pid"]
            and integer(identity["created_100ns"], 1) and integer(identity["owner_hwnd"], 1)
            and identity["owner_hwnd"] == original["process"]["hwnd"]
            and identity["exe_sha256"] == original["exe_sha256"], "census target identity differs")
    require(trace["mode"] in ("short", "steady"), "census mode differs")
    steady = trace["mode"] == "steady"
    require(original["cycle_schema"] == ("pianino.diagnostic-cycles.steady.v1" if steady
                                         else "pianino.diagnostic-cycles.v3"), "census workload mode differs")
    expected = expected_phases(original, steady)
    snapshots = trace["snapshots"]
    require(type(snapshots) is list and len(snapshots) == len(expected), "census transition count differs")
    previous_finish, result = 0, []
    for ordinal, (sample, (phase, count, client)) in enumerate(zip(snapshots, expected), 1):
        require(type(sample) is dict and set(sample) == {"ordinal", "phase", "preceding_cycle", "uia_pid",
            "resource_sha256", "started_ns", "finished_ns", "capture"}, "census transition fields differ")
        require(type(sample["ordinal"]) is int and sample["ordinal"] == ordinal
                and sample["phase"] == phase and type(sample["preceding_cycle"]) is int
                and sample["preceding_cycle"] == count and integer(sample["uia_pid"], 0, 0xffffffff)
                and sample["uia_pid"] == client, "census transition order/owner differs")
        require(sample["resource_sha256"] == row_hash(original["client_transition"][phase]),
                "census is detached from the exact existing resource point")
        start, finish = sample["started_ns"], sample["finished_ns"]
        require(integer(start, previous_finish) and integer(finish, start + 1)
                and finish - start <= MAX_CHILD_WALL_NS, "census child deadline differs")
        require(len(canonical(sample)) <= MAX_RECORD_BYTES, "census transition byte bound")
        previous_finish = finish
        result.append(dict(phase=phase, **validate_capture(sample["capture"], identity)))
    return result


def verify(folder, collector_commit, workload_root, exe, reference):
    root, workload_root = Path(folder).resolve(strict=True), Path(workload_root).resolve(strict=True)
    trace = parse(read_bounded(root / "object-census.json", MAX_TRACE_BYTES))
    original_raw = read_bounded(root / "cycles.json", MAX_ORIGINAL_BYTES)
    reference_raw = read_bounded(reference, MAX_ORIGINAL_BYTES)
    original, known = parse(original_raw), parse(reference_raw)
    retained_reference = read_bounded(root / "object-census-reference.json", MAX_ORIGINAL_BYTES)
    require(retained_reference == reference_raw, "census reference is not the supplied original bytes")
    require(trace["collector_commit"] == collector_commit and trace["workload_commit"] == known["commit"]
            and original["commit"] == known["commit"] and re.fullmatch("[0-9a-f]{40}", known["commit"]),
            "census workload is not the referenced source")
    require(original["exe_sha256"] == known["exe_sha256"] == known["process"]["image_sha256"]
            and original["worker_sha256"] == known["worker_sha256"]
            and original["bank_sha256"] == known["bank_sha256"]
            and original["source_files"] == known["source_files"], "census changed the referenced Portable/source")
    require(trace["collector_sources"] == source_pins(ROOT, collector_commit, COLLECTOR_FILES)
            and trace["workload_sources"] == source_pins(workload_root, known["commit"], WORKLOAD_FILES),
            "census exact source pins differ")
    # Execute only the independently pinned original Python reader. It reads
    # original transcripts/resources and never executes the EXE on Linux.
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=workload_root,
            timeout=10).decode().strip() == known["commit"], "census original checkout differs")
    sys.path.insert(0, str(workload_root / "rust/baseline/tools"))
    source = workload_root / "rust/baseline/tools/diagnostic_cycle_receipt.py"
    spec = importlib.util.spec_from_file_location("_census_original_reader", source)
    reader = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(reader)
    strict = reader.verify(root, known["commit"], exe, steady=trace["mode"] == "steady", diagnose=True)
    progress_raw = read_bounded(root / "object-census-progress.jsonl", MAX_PROGRESS_BYTES)
    require(trace["progress"] == pin(progress_raw, "object-census-progress.jsonl")
            and [parse(line) for line in progress_raw.splitlines()] == trace["snapshots"],
            "census progress/final trace differs")
    observations = validate_trace(trace, original, pin(original_raw, "cycles.json"),
                                  pin(reference_raw, "object-census-reference.json"))
    return dict(schema=SCHEMA, diagnostic_reader_passed=True, collector_commit=collector_commit,
        workload_commit=known["commit"], exe_sha256=original["exe_sha256"], snapshots=observations,
        original_screen_passed=strict["passed"], original_resource_gate_unchanged=True,
        instrumented_run=True, atomic_with_resources=False, root_cause_proven=False, full_t34=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("folder", "collector_commit", "workload_root", "exe", "reference"):
        parser.add_argument(name)
    args = parser.parse_args()
    print(json.dumps(verify(args.folder, args.collector_commit, args.workload_root,
                            args.exe, args.reference), ensure_ascii=False, sort_keys=True))
