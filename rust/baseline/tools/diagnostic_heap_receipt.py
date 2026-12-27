#!/usr/bin/env python3
"""Independent numeric readback of one PID-scoped heap ETW observation."""
import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

MAX_DECODED = 128 * 1024 * 1024
MAX_EVENTS = 1_000_000
MAX_STACK = 192
MAX_ETL = 256 * 1024 * 1024
MAX_CAPTURE_SECONDS = 60
MAX_REPORT_GROUPS = 1024
MAX_REPORT_BYTES = 16 * 1024 * 1024
BOUNDS = dict(etl_bytes=MAX_ETL, decoded_bytes=MAX_DECODED,
              events=MAX_EVENTS, stack_frames=MAX_STACK - 1,
              capture_seconds=MAX_CAPTURE_SECONDS, decoder_seconds=50,
              command_seconds=15, workload_cycles=50,
              report_groups_per_interval=MAX_REPORT_GROUPS, report_bytes=MAX_REPORT_BYTES)
SCHEMA = "pianino.heap-trace.v1"
COLLECTOR_FILES = tuple("rust/baseline/tools/" + name for name in (
    "diagnostic_heap_trace.py", "diagnostic_heap_receipt.py", "diagnostic_heap_helper.rs",
    "test_diagnostic_heap_trace.py", "diagnostic_heap_trace.md",
    "diagnostic_object_census.py", "diagnostic_object_census_receipt.py")) + (
    ".github/workflows/pianino-t34-heap-trace.yml",)


def require(value, message):
    if not value:
        raise ValueError(message)


def parse(raw):
    def pairs(items):
        result = {}
        for key, value in items:
            require(key not in result, "duplicate JSON key")
            result[key] = value
        return result
    return json.loads(raw, object_pairs_hook=pairs,
                      parse_constant=lambda value: (_ for _ in ()).throw(ValueError(value)))


def integer(value, minimum=0, maximum=(1 << 64) - 1):
    return type(value) is int and minimum <= value <= maximum


def pin(path):
    path = Path(path)
    digest = hashlib.sha256()
    size = 0
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            size += len(block)
            digest.update(block)
    return dict(bytes=size, sha256=digest.hexdigest())


def canonical(value):
    return json.dumps(value, sort_keys=True, ensure_ascii=False,
                      separators=(",", ":"), allow_nan=False).encode("utf-8")


def row_hash(value):
    return hashlib.sha256(canonical(value)).hexdigest()


def read_events(path, pid):
    path = Path(path)
    require(0 < path.stat().st_size <= MAX_DECODED, "decoded byte cap")
    records = []
    with path.open("rb") as source:
        for raw in source:
            require(len(raw) <= 16384 and len(records) < MAX_EVENTS + 2,
                    "decoded row/event cap")
            records.append(parse(raw))
    return decode_records(records, pid)


def decode_records(records, pid):
    require(integer(pid, 1, 0xffffffff) and len(records) >= 3, "missing owned events")
    header, complete = records[0], records[-1]
    require(type(header) is dict and header.get("kind") == "header"
            and integer(header.get("pid"), pid, pid)
            and integer(header.get("events_lost"), 0, 0)
            and integer(header.get("buffers_lost"), 0, 0)
            and integer(header.get("clock"), 1, 1) and integer(header.get("frequency"), 1)
            and integer(header.get("start_filetime"), 1)
            and integer(header.get("end_filetime"), header["start_filetime"] + 1,
                        header["start_filetime"] + MAX_CAPTURE_SECONDS * 10_000_000),
            "lost, foreign, unfinished or unsupported trace")
    require(type(complete) is dict and complete.get("kind") == "complete"
            and integer(complete.get("events"), 1, MAX_EVENTS)
            and integer(complete.get("heap_events"), 1, complete["events"])
            and integer(complete.get("stack_events"), 0, complete["events"])
            and integer(complete.get("metadata_events"), 0, complete["events"])
            and sum(complete[key] for key in ("heap_events", "stack_events", "metadata_events"))
                == complete["events"], "missing native completion/counts")
    stacks, operations = {}, []
    for row in records[1:-1]:
        require(type(row) is dict and integer(row.get("pid"), pid, pid)
                and integer(row.get("tid"), 1, 0xffffffff) and integer(row.get("qpc"), 1),
                "foreign PID, thread or timestamp")
        kind = row.get("kind")
        require(kind in ("stack", "alloc", "realloc", "free", "destroy"), "unknown event")
        frames = row.get("frames")
        require(type(frames) is list and len(frames) < MAX_STACK
                and all(integer(value, 1) for value in frames), "invalid/truncated stack")
        key = (pid, row["tid"], row["qpc"])
        if kind == "stack":
            require(frames and key not in stacks, "ambiguous, duplicate or empty stack")
            stacks[key] = tuple(frames)
            continue
        require(integer(row.get("heap"), 1), "invalid heap")
        if kind != "destroy":
            require(integer(row.get("address"), 1), "invalid allocation pointer")
        if kind in ("alloc", "realloc"):
            require(integer(row.get("size"), 1), "invalid allocation size")
        if kind == "realloc":
            require(integer(row.get("old_address"), 1) and integer(row.get("old_size"), 1),
                    "invalid realloc source")
        operations.append(dict(row))
    require(operations and len(operations) <= complete["heap_events"]
            and len(stacks) == complete["stack_events"], "decoded event count differs")
    # Heap operations are ordered by QPC; ties preserve the ETW delivery order.
    operations.sort(key=lambda row: row["qpc"])
    allocations, live, assigned = [], {}, set()
    unobserved_frees = 0
    for row in operations:
        kind = row["kind"]
        if kind == "destroy":
            for key in [key for key in live if key[0] == row["heap"]]:
                allocations[live.pop(key)]["freed_qpc"] = row["qpc"]
            continue
        key = (row["heap"], row.get("old_address", row["address"]))
        if kind in ("free", "realloc"):
            index = live.pop(key, None)
            if index is None:
                # Attach after warmup cannot reconstruct earlier allocations.
                unobserved_frees += 1
            else:
                if kind == "realloc":
                    require(allocations[index]["size"] == row["old_size"], "realloc size mismatch")
                allocations[index]["freed_qpc"] = row["qpc"]
        if kind in ("alloc", "realloc"):
            key = (row["heap"], row["address"])
            require(key not in live, "duplicate live allocation address")
            stack_key = (pid, row["tid"], row["qpc"])
            require(stack_key not in assigned, "ambiguous allocation stack timestamp")
            assigned.add(stack_key)
            separate = stacks.get(stack_key, ())
            inline = tuple(row["frames"])
            require(not (inline and separate) or inline == separate, "conflicting inline stack")
            frames = inline or separate
            allocations.append(dict(pid=pid, tid=row["tid"], heap=row["heap"],
                address=row["address"], size=row["size"], allocated_qpc=row["qpc"],
                freed_qpc=None, frames=frames))
            live[key] = len(allocations) - 1
    return dict(header=header, complete=complete, allocations=allocations,
                unknown_prior_frees=unobserved_frees,
                allocation_stacks_missing=sum(not row["frames"] for row in allocations))


def calibration(reader, ready, allocated):
    pid = ready.get("pid")
    require(integer(pid, 1, 0xffffffff) and integer(ready.get("tid"), 1, 0xffffffff)
            and ready.get("phase") == "ready" and allocated.get("phase") == "allocated"
            and allocated.get("pid") == pid and reader["header"]["pid"] == pid
            and ready.get("frequency") == reader["header"]["frequency"]
            and integer(allocated.get("heap"), 1), "helper identity differs")
    blocks = allocated.get("blocks")
    require(type(blocks) is list and len(blocks) == 3
            and [row.get("size") for row in blocks] == [8193, 12289, 4097]
            and [row.get("freed") for row in blocks] == [False, False, True]
            and [row.get("allocation_tag") for row in blocks] == [11, 11, 29]
            and all(type(row.get("freed")) is bool and integer(row.get("address"), 1)
                    and integer(row.get("allocation_tag"), 1)
                    and integer(row.get("before_qpc"), 1)
                    and integer(row.get("after_qpc"), row["before_qpc"]) for row in blocks),
            "helper allocation oracle differs")
    require(len({row["address"] for row in blocks}) == 3, "helper reused known address")
    extents = [ready.get("retained_extent"), ready.get("released_extent")]
    require(all(type(extent) is list and len(extent) == 2
                and integer(extent[0], 1) and integer(extent[1], extent[0] + 1)
                for extent in extents)
            and not (extents[0][0] < extents[1][1] and extents[1][0] < extents[0][1]),
            "helper function extents overlap or are invalid")
    for block in blocks:
        matched = [row for row in reader["allocations"]
            if row["heap"] == allocated.get("heap") and row["address"] == block["address"]
            and row["size"] == block["size"] and row["tid"] == ready["tid"]
            and block["before_qpc"] <= row["allocated_qpc"] <= block["after_qpc"]]
        require(len(matched) == 1, "known helper allocation absent/ambiguous")
        row = matched[0]
        require((row["freed_qpc"] is not None) == block["freed"], "helper free lifetime differs")
        start, end = extents[int(block["freed"])]
        require(any(start <= pc < end for pc in row["frames"]),
                "known helper allocation has no exact allocating-function stack")
    return dict(passed=True, known_allocations=3, retained_allocations=2,
                freed_allocations=1, retained_bytes=20482, exact_function_extents=True,
                allocation_tags_observed=True)


def helper_transcript(raw, ready, allocated):
    require(type(raw) is bytes and 0 < len(raw) <= 3 * 16384 and raw.endswith(b"\n"),
            "bounded complete helper transcript required")
    lines = raw.splitlines(keepends=True)
    require(len(lines) == 3 and all(0 < len(line) <= 16384 for line in lines),
            "helper transcript must have exactly three native responses")
    rows = [parse(line) for line in lines]
    expected = [ready, allocated, dict(phase="released", pid=ready.get("pid"))]
    require(canonical(rows) == canonical(expected),
            "native helper transcript differs from calibration or cleanup receipt")


def common_clock(helper, studio, ready):
    frequency = ready.get("frequency")
    require(integer(frequency, 1)
            and helper["header"]["frequency"] == frequency
            and studio["header"]["frequency"] == frequency,
            "native helper and owned Studio trace use different QPC clocks")


def snapshot_provenance(reader):
    complete = reader["complete"]
    count = complete.get("owned_snapshot_events")
    require(integer(count, 0, complete["heap_events"])
            and integer(complete.get("snapshot_properties_verified"), count, count),
            "native snapshot ownership/property validation missing")


def stack_report(reader, start, end, modules):
    require(integer(start, 1) and integer(end, start + 1), "invalid diagnostic interval")
    rows = [row for row in reader["allocations"] if start <= row["allocated_qpc"] <= end]
    outstanding = [row for row in rows if row["freed_qpc"] is None or row["freed_qpc"] > end]
    require(all(row["frames"] for row in outstanding), "outstanding allocation stack missing")
    grouped = defaultdict(lambda: dict(count=0, bytes=0))
    for row in outstanding:
        require(row["frames"] in grouped or len(grouped) < MAX_REPORT_GROUPS,
                "outstanding stack group cap")
        group = grouped[row["frames"]]
        group["count"] += 1
        group["bytes"] += row["size"]
    result, report_bytes = [], 0
    for frames, totals in sorted(grouped.items(), key=lambda item: (-item[1]["bytes"], item[0])):
        locations = []
        for pc in frames:
            matches = [module for module in modules if module["base"] <= pc < module["base"] + module["size"]]
            require(len(matches) <= 1, "ambiguous module range")
            module = matches[0] if matches else None
            locations.append(dict(pc=pc, module=module["name"] if module else None,
                rva=pc-module["base"] if module else None))
        group = dict(**totals, frames=locations)
        report_bytes += len(canonical(group))
        require(report_bytes < MAX_REPORT_BYTES, "outstanding stack report byte cap")
        result.append(group)
    return dict(start_qpc=start, end_qpc=end, allocations=len(rows),
        outstanding_allocations=len(outstanding), outstanding_bytes=sum(row["size"] for row in outstanding),
        stacks=result, unknown_prior_frees=reader["unknown_prior_frees"],
        allocation_stacks_missing=reader["allocation_stacks_missing"],
        attribution="actual allocation stack; module ranges observed at both boundaries; not allocator ownership or function symbols",
        coverage="Windows heap allocations created in the captured interval; not all private commit",
        root_cause_proven=False, full_t34=False)


def verify_xperf_help(inventory):
    """Require exact advertised options; -PidNewProcess is not a PID filter."""
    start = inventory.get("start_help", "")
    stackwalk = inventory.get("stackwalk_help", "")
    require(type(start) is str and type(stackwalk) is str
            and re.search(r"(?im)^\s*-heap\s+", start)
            and re.search(r"(?im)^\s*-pids\s+", start)
            and re.search(r"\bHeapAlloc\b", stackwalk, re.IGNORECASE)
            and re.search(r"\bHeapRealloc\b", stackwalk, re.IGNORECASE),
            "installed xperf lacks PID heap stacks")


def verify_commands(folder, receipt):
    """Reject a claimed success whose retained commands broaden the trace scope."""
    inventory = parse((folder / "xperf-inventory.json").read_bytes())
    require(inventory.get("installed_only") is True
            and inventory.get("installation_performed") is False
            and inventory.get("elevated") is True
            and inventory.get("status") == "supported", "installed/elevated preflight missing")
    for name in ("start", "stackwalk", "heap"):
        paths = [folder / ("xperf-help-" + name + suffix) for suffix in (".stdout", ".stderr")]
        require(sum(path.stat().st_size for path in paths) <= 1024 * 1024,
                "retained help output byte cap")
        output = "\n".join(path.read_text(encoding="utf-8", errors="replace") for path in paths)
        require(inventory.get(name + "_help") == output, "retained xperf help streams differ")
    verify_xperf_help(inventory)
    xperf, helper = inventory["path"], str(folder.parent / "diagnostic-heap-helper.exe")
    require(pin(Path(helper)) == receipt["helper_binary"], "retained helper binary differs")
    records = (folder / "heap-commands.jsonl").read_bytes()
    require(0 < len(records) <= 1024 * 1024, "command stream byte cap")
    rows = [parse(line) for line in records.splitlines()]
    require(0 < len(rows) <= 32 and all(integer(row.get("started_ns"), 1) for row in rows),
            "bounded command stream missing")
    require(all(a["started_ns"] < b["started_ns"] for a, b in zip(rows, rows[1:])),
            "command stream reordered")
    starts, stops, decodes, help_calls = {}, {}, {}, []
    sessions = {}
    for label, pid, name in (("helper", receipt["helper_ready"]["pid"], receipt["helper_trace_name"]),
                             ("studio", receipt["identity"]["pid"], receipt["trace_name"])):
        require(integer(pid, 1, 0xffffffff) and re.fullmatch(r"PianinoHeap_" + str(pid) + r"_[0-9a-f]{16}", name),
                "private session identity differs")
        sessions[label] = (pid, name)
    require(len(set(name for _, name in sessions.values())) == 2, "private sessions reused")
    for row in rows:
        args = row.get("args")
        require(type(args) is list and all(type(arg) is str for arg in args), "invalid command argv")
        if args and args[0] == xperf:
            if len(args) == 3 and args[1] == "-help" and args[2] in ("start", "stackwalk", "heap"):
                help_calls.append(args[2])
                continue
            if args == [xperf, "-loggers"]:
                continue
            label = next((label for label in sessions if row.get("label", "").startswith(label + "-")), None)
            require(label is not None, "unowned xperf command")
            pid, name = sessions[label]
            if len(args) > 1 and args[1] == "-start":
                expected = [xperf, "-start", name, "-heap", "-Pids", str(pid),
                    "-BufferSize", "1024", "-MinBuffers", "16", "-MaxBuffers", "16",
                    "-stackwalk", "HeapAlloc+HeapRealloc", "-ClockType", "PerfCounter",
                    "-FileMode", "Sequential", "-MaxFile", "256", "-f", str(folder / (label + ".etl"))]
                require(args == expected and label not in starts, "heap PID/scope/bounds changed")
                starts[label] = row["started_ns"]
            else:
                require(args == [xperf, "-stop", name] and label in starts and label not in stops,
                        "foreign, duplicate or implicit logger stop")
                stops[label] = row["started_ns"]
        else:
            label = row.get("label", "").removesuffix("-decode")
            require(label in sessions and row["label"] == label + "-decode", "unexpected diagnostic command")
            pid, _ = sessions[label]
            etl = receipt[label + "_etl"]
            require(etl in (label + ".etl", label + ".etl_" + str(pid)), "ETL path differs")
            require(args == [helper, "decode", str(folder / etl), str(pid),
                             str(folder / (label + "-events.jsonl"))]
                    and label in stops and label not in decodes, "owned decoder invocation differs")
            decodes[label] = row["started_ns"]
    require(help_calls == ["start", "stackwalk", "heap"] and
            starts.keys() == stops.keys() == decodes.keys() == sessions.keys(),
            "incomplete owned trace lifecycle")
    for label in sessions:
        require(starts[label] < stops[label] < decodes[label]
                and stops[label] - starts[label] < MAX_CAPTURE_SECONDS * 1_000_000_000,
                "trace command time cap")


def verify(folder, collector_root=None, workload_root=None, exe=None):
    folder = Path(folder)
    receipt = parse((folder / "heap-trace.json").read_bytes())
    require(receipt["schema"] == SCHEMA and receipt["diagnostic_only"] is True
            and receipt["instrumented_run"] is True and receipt["full_t34"] is False
            and receipt["root_cause_proven"] is False, "instrumented trace cannot accept T34")
    require(receipt["status"] == "observed", "heap observation incomplete/refused")
    require(receipt.get("kernel_logger_started") is False
            and receipt.get("foreign_sessions_stopped") is False
            and receipt.get("module_generations_proven") is False,
            "heap collection scope changed")
    require(receipt.get("bounds") == BOUNDS, "heap diagnostic bounds changed")
    require(all(value is not None for value in (collector_root, workload_root, exe)),
            "exact source checkouts and retained executable required")
    from diagnostic_object_census_receipt import WORKLOAD_FILES, source_pins
    require(source_pins(collector_root, receipt["collector_commit"], COLLECTOR_FILES)
                == receipt["collector_sources"]
            and source_pins(workload_root, receipt["workload_commit"], WORKLOAD_FILES)
                == receipt["workload_sources"], "heap source closure differs")
    required = {"cycles.json", "reference-cycles.json", "original-readback.json",
                "helper-events.jsonl", "studio-events.jsonl", "heap-markers.json", "heap-modules.json",
                "outstanding-stacks.json", "heap-commands.jsonl", "xperf-inventory.json",
                "helper-transcript.jsonl", receipt["helper_etl"], receipt["studio_etl"]}
    required.update("xperf-help-" + name + suffix for name in ("start", "stackwalk", "heap")
                    for suffix in (".stdout", ".stderr"))
    require(required <= receipt["files"].keys(), "missing retained heap evidence pin")
    for name, expected in receipt["files"].items():
        require(Path(name).name == name and not (folder / name).is_symlink()
                and pin(folder / name) == expected, "retained heap bytes changed")
        if name in (receipt["helper_etl"], receipt["studio_etl"]):
            require(0 < expected["bytes"] <= MAX_ETL, "retained ETL cap")
    verify_commands(folder, receipt)
    helper_transcript((folder / "helper-transcript.jsonl").read_bytes(),
                      receipt["helper_ready"], receipt["helper_allocated"])
    helper = read_events(folder / "helper-events.jsonl", receipt["helper_ready"]["pid"])
    snapshot_provenance(helper)
    require(calibration(helper, receipt["helper_ready"], receipt["helper_allocated"])
            == receipt["helper_validation"], "helper replay differs")
    original = parse((folder / "cycles.json").read_bytes())
    require(original["requested_cycles"] == 50 and len(original["cycles"]) == 50
            and original["passed"] == receipt["original_passed"]
            and original.get("error") == receipt["original_error"]
            and original["process"]["pid"] == receipt["identity"]["pid"]
            and original["exe_sha256"] == receipt["identity"]["exe_sha256"],
            "original workload/result changed")
    reference = parse((folder / "reference-cycles.json").read_bytes())
    require(reference["passed"] is False and receipt["reference_passed"] is False,
            "retained initial failure changed")
    for key in ("commit", "exe_sha256", "worker_sha256", "bank_sha256", "source_files"):
        require(original[key] == reference[key], "retained workload source/binary differs")
    output = subprocess.check_output([sys.executable, "-B", str(Path(workload_root) /
        "rust/baseline/tools/diagnostic_cycle_receipt.py"), str(folder), receipt["workload_commit"],
        str(exe), "--diagnose"], timeout=20)
    require(len(output) < 1024 * 1024 and parse(output) == parse((folder / "original-readback.json").read_bytes()),
            "unchanged original reader replay differs")
    markers = receipt["markers"]
    phases = ["settled_6", "before_exit", "after_exit", "after_new_client", "before_final_exit", "after_final_exit"]
    require([row["phase"] for row in markers] == phases, "missing/reordered heap marker")
    require(parse((folder / "heap-markers.json").read_bytes()) == markers,
            "independent marker stream differs")
    expected_rows = [original["cycles"][5]] + [original["client_transition"][phase] for phase in phases[1:]]
    counts = [6, 25, 25, 25, 50, 50]
    first, second = original["cycles"][0]["client_pid"], original["cycles"][25]["client_pid"]
    for marker, expected, count, client in zip(markers, expected_rows, counts,
                                              (first, first, 0, second, second, 0)):
        require(integer(marker.get("qpc"), 1) and marker["resource_sha256"] == row_hash(expected)
                and marker["preceding_cycle"] == count and marker["uia_pid"] == client,
                "original sample/marker differs")
    require(all(a["qpc"] < b["qpc"] for a, b in zip(markers, markers[1:])), "marker clock reversed")
    events = read_events(folder / "studio-events.jsonl", receipt["identity"]["pid"])
    snapshot_provenance(events)
    common_clock(helper, events, receipt["helper_ready"])
    module_maps = parse((folder / "heap-modules.json").read_bytes())
    require([row["phase"] for row in module_maps] == phases, "module boundary markers differ")
    for snapshot in module_maps:
        rows = snapshot["rows"]
        require(type(rows) is list and 0 < len(rows) <= 512
                and all(integer(row.get("base"), 1) and integer(row.get("size"), 1)
                        and isinstance(row.get("name"), str) and 0 < len(row["name"]) < 260
                        and not any(char in row["name"] for char in "\\/:\n\r") for row in rows)
                and all(a["base"] + a["size"] <= b["base"] for a, b in zip(rows, rows[1:])),
                "invalid/overlapping owned module ranges")
    stable = [row for row in module_maps[0]["rows"]
              if all(row in snapshot["rows"] for snapshot in module_maps)]
    require(stable == receipt["stable_modules"], "module boundary intersection differs")
    reports = build_reports(events, markers, stable)
    require(parse((folder / "outstanding-stacks.json").read_bytes()) == reports,
            "independent outstanding stack replay differs")
    return dict(status="observed", original_passed=original["passed"],
                actual_cycles=50, diagnostic_only=True, full_t34=False,
                root_cause_proven=False, helper_validation=receipt["helper_validation"],
                intervals={name: {key: report[key] for key in
                    ("allocations", "outstanding_allocations", "outstanding_bytes")}
                    for name, report in reports.items()})


def build_reports(reader, markers, modules):
    points = {row["phase"]: row["qpc"] for row in markers}
    reports = {}
    for name, start, end in (
        ("settled6_to_25", "settled_6", "before_exit"),
        ("client_handoff", "before_exit", "after_new_client"),
        ("second_client", "after_new_client", "before_final_exit"),
        ("retained_after_final_exit", "settled_6", "after_final_exit")):
        reports[name] = stack_report(reader, points[start], points[end], modules)
        require(len(canonical(reports)) < MAX_REPORT_BYTES, "combined stack report byte cap")
    return reports


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("folder", "collector_root", "workload_root", "exe"):
        parser.add_argument(name)
    args = parser.parse_args()
    print(json.dumps(verify(args.folder, args.collector_root, args.workload_root, args.exe),
                     ensure_ascii=False, sort_keys=True))
