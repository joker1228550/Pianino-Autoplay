#!/usr/bin/env python3
"""Independent readback of a diagnostic client handoff; never accepts T34."""
import argparse
import importlib.util
import json
from pathlib import Path
import re
import subprocess
import sys

from diagnostic_object_census_receipt import canonical, digest, integer, parse, pin, read_bounded, row_hash, source_pins
from diagnostic_owned_windows import BOUNDS as WINDOW_BOUNDS, MAX_CAPTURE_NS, MAX_CLASS_CHARS, REASONS

ROOT = Path(__file__).resolve().parents[3]
PRODUCT = "3749a5b3943d98d479a0bae825d34b231060470b"
EXE_SHA256 = "1c99db0c48ef55df2cb653b7e7e31daa363a69302ba0ec7f3f3167df3e6e55fa"
REFERENCE_SHA256 = "192b897c76c97ff476e6ddf13d2ddbcca0e7e6aef1e1abdf69859bf6d967ec57"
SCHEMA = "pianino.client-boundary.v1"
CLASS = "Pianino.Neon.Diagnostics"
PHASES = ("before_quit", "quit_ack", "wait_returned", "quiet_150ms", "quiet_500ms", "client_ready",
          "owner_bind_26", "find_26", "query_26", "open_26", "panel_bind_26", "close_26", "cycle26_settled")
MAX_RECORD_BYTES, MAX_TRACE_BYTES = 512 * 1024, 8 * 1024 * 1024
BOUNDS = dict(records=13, record_bytes=MAX_RECORD_BYTES, trace_bytes=MAX_TRACE_BYTES,
              sample_ns=1_000_000_000, window_ns=60_000_000_000, quiet_lateness_ns=2_000_000_000,
              windows=WINDOW_BOUNDS)
COLLECTOR_FILES = (".github/workflows/pianino-t34-object-census.yml",) + tuple("rust/baseline/tools/" + name for name in (
    "diagnostic_client_boundary.py", "diagnostic_client_boundary_window.py", "diagnostic_client_boundary_receipt.py",
    "test_diagnostic_client_boundary.py", "diagnostic_client_boundary.md", "diagnostic_owned_windows.py",
    "diagnostic_object_census.py", "diagnostic_object_census_receipt.py"))
WORKLOAD_FILES = tuple("rust/baseline/tools/" + name for name in (
    "diagnostic_close_cycles.py", "diagnostic_cycle_receipt.py", "diagnostic_handle_types.py",
    "diagnostic_export_window.py", "diagnostic_export_receipt.py", "portable_mixed_soak.py",
    "accessibility_window.py", "accessibility_client.cs", "accessibility_client.ps1"))


def require(value, message):
    if not value:
        raise ValueError(message)


def sessions(original):
    return (original, original["cycle_uia_second"])


def guard_cached_sources(workload_root, pins, modules=None):
    """Even identical Python bytes can have a different ROOT via __file__."""
    modules = sys.modules if modules is None else modules
    root = Path(workload_root).resolve(strict=True)
    for row in pins:
        if not row["file"].endswith(".py"):
            continue
        module = modules.get(Path(row["file"]).stem)
        if module is None:
            continue
        source = getattr(module, "__file__", None)
        require(source is not None and Path(source).resolve(strict=True) == root / row["file"],
                "cached original helper belongs to another checkout: " + row["file"])
        raw = read_bounded(source, MAX_RECORD_BYTES)
        require(pin(raw, row["file"]) == row, "cached original helper bytes differ: " + row["file"])


def normalized_actions(original):
    result = []
    for session in sessions(original):
        commands = []
        for row in session["commands"]:
            request = dict(row["request"])
            if request.get("op") in ("bind", "bind-native-settings"):
                require(request.get("pid") == original["process"]["pid"], "foreign command process")
                if request["op"] == "bind":
                    require(request.get("hwnd") == original["process"]["hwnd"], "foreign command owner")
                    request["hwnd"] = "OWNER"
                else:
                    label = row["label"]
                    require(label == "diagnostics_bind" or re.fullmatch(r"panel_bind_\d+", label), "unknown native binding")
                    index = 1 if label == "diagnostics_bind" else int(label.rsplit("_", 1)[1])
                    require(1 <= index <= 50 and request.get("hwnd") == original["cycles"][index - 1]["panel"],
                            "foreign command panel")
                    request["hwnd"] = "PANEL:" + str(index)
                request["pid"] = "STUDIO"
            commands.append(dict(ordinal=row["ordinal"], label=row["label"], request=request))
        result.append(commands)
    return result


def command_anchor(original, phase):
    if phase == "client_ready":
        return None
    session = 1 if phase in PHASES[:5] else 2
    label = "close_25" if phase == "before_quit" else "client_quit" if session == 1 else "close_26" if phase == "cycle26_settled" else phase
    owner = original if session == 1 else original["cycle_uia_second"]
    rows = [r for r in owner["commands"] if r["label"] == label]
    require(len(rows) == 1, "missing or duplicate original boundary action")
    row = rows[0]
    return dict(session=session, ordinal=row["ordinal"], label=label,
                request_sha256=row_hash(row["request"]), response_sha256=row["response_sha256"], response_bytes=row["response_bytes"])


def validate_windows(value, identity, start, finish):
    fields = {"status", "windows", "pid", "owner_hwnd", "started_ns", "finished_ns", "enumerated_candidates", "distinct_candidates"}
    refused = value.get("status") == "refused"
    require(set(value) == fields | ({"reason"} if refused else set()), "window fields differ")
    require(value["pid"] == identity["pid"] and value["owner_hwnd"] == identity["owner_hwnd"], "foreign window observation")
    require(integer(value["started_ns"], start, finish) and integer(value["finished_ns"], value["started_ns"], finish), "window times differ")
    require(integer(value["enumerated_candidates"]) and integer(value["distinct_candidates"], 0, value["enumerated_candidates"]), "window candidate count differs")
    if refused:
        require(value["reason"] in REASONS and value["windows"] == [], "invalid window refusal")
        return None
    require(value["status"] == "observed" and value["finished_ns"] - value["started_ns"] <= MAX_CAPTURE_NS
            and value["enumerated_candidates"] <= WINDOW_BOUNDS["candidates"], "window bound differs")
    rows = value["windows"]
    require(type(rows) is list and 1 <= len(rows) <= min(value["distinct_candidates"], WINDOW_BOUNDS["owned_windows"]), "window count differs")
    for r in rows:
        require(set(r) == {"hwnd", "pid", "tid", "class_name", "visible", "parent_hwnd", "owner_hwnd"}, "extra window content")
        require(integer(r["hwnd"], 1) and r["pid"] == identity["pid"] and integer(r["tid"], 1)
                and integer(r["parent_hwnd"]) and integer(r["owner_hwnd"]) and type(r["visible"]) is bool, "invalid window owner")
        require(type(r["class_name"]) is str and "\0" not in r["class_name"]
                and 0 < len(r["class_name"].encode("utf-16-le")) // 2 < MAX_CLASS_CHARS - 1, "invalid window class")
    handles = [r["hwnd"] for r in rows]
    require(handles == sorted(set(handles)) and identity["owner_hwnd"] in handles, "window identity duplicated or missing")
    panels = [r["hwnd"] for r in rows if r["class_name"] == CLASS]
    require(len(panels) <= 1, "multiple diagnostic panels")
    return panels


def validate_trace(trace, original, reference):
    require(set(trace) == {"schema", "collector_commit", "workload_commit", "exe_sha256", "collector_sources", "workload_sources",
        "diagnostic_only", "instrumented_run", "atomic_with_resources", "full_t34", "root_cause_proven", "bounds", "identity", "clients",
        "reference", "original_cycles", "progress", "original_passed", "original_error", "snapshots"}, "boundary trace fields differ")
    require(trace["schema"] == SCHEMA and trace["workload_commit"] == original["commit"] == reference["commit"] == PRODUCT
            and re.fullmatch(r"[0-9a-f]{40}", trace["collector_commit"])
            and trace["exe_sha256"] == original["exe_sha256"] == reference["exe_sha256"] == EXE_SHA256, "source/product identity differs")
    require(trace["diagnostic_only"] is True and trace["instrumented_run"] is True and trace["atomic_with_resources"] is False
            and trace["full_t34"] is False and trace["root_cause_proven"] is False and trace["bounds"] == BOUNDS, "diagnostic claim/bounds changed")
    require(trace["original_passed"] is original["passed"] and trace["original_error"] == original.get("error"), "original outcome changed")
    require(len(original["cycles"]) == len(reference["cycles"]) == 50
            and normalized_actions(original) == normalized_actions(reference), "original UIA operation stream substituted")
    identity = trace["identity"]
    require(set(identity) == {"pid", "created_100ns", "owner_hwnd", "exe_sha256"}
            and identity["pid"] == original["process"]["pid"] and integer(identity["pid"], 1, 0xffffffff)
            and identity["owner_hwnd"] == original["process"]["hwnd"] and integer(identity["owner_hwnd"], 1)
            and integer(identity["created_100ns"], 1) and identity["exe_sha256"] == EXE_SHA256, "Studio identity differs")
    clients = trace["clients"]
    require(type(clients) is list and len(clients) == 2, "missing client identities")
    for client, session in zip(clients, sessions(original)):
        require(set(client) == {"pid", "created_100ns"} and integer(client["pid"], 1, 0xffffffff)
                and client["pid"] == session["client_startup"]["pid"] and integer(client["created_100ns"], 1), "client identity differs")
    require(clients[0]["pid"] != clients[1]["pid"] and clients[0]["created_100ns"] < clients[1]["created_100ns"], "client lifetime order differs")
    records = trace["snapshots"]
    require(type(records) is list and len(records) == len(PHASES), "missing boundary phase")
    previous, waited, refused, deltas = 0, None, [], []
    for ordinal, (row, phase) in enumerate(zip(records, PHASES), 1):
        require(set(row) == {"ordinal", "phase", "started_ns", "finished_ns", "identity", "client", "wait_returned_ns", "preceding_cycle",
            "preceding_cycle_sha256", "command", "resources", "handle_types", "windows", "panel_alive", "panel_hwnd"}, "boundary record fields differ")
        require(type(row["ordinal"]) is int and row["ordinal"] == ordinal and row["phase"] == phase, "boundary phase order differs")
        require(row["identity"] == identity, "boundary Studio identity changed")
        client_index = 0 if ordinal <= 5 else 1
        require(set(row["client"]) == {"pid", "created_100ns", "exit_code"}
                and {k: row["client"][k] for k in ("pid", "created_100ns")} == clients[client_index], "boundary client changed")
        code = row["client"]["exit_code"]
        require((code is None or type(code) is int and code == 0) if phase == "quit_ack"
                else (type(code) is int and code == 0) if ordinal in (3, 4, 5) else code is None, "client exit state differs")
        cycle = 26 if phase == "cycle26_settled" else 25
        require(type(row["preceding_cycle"]) is int and row["preceding_cycle"] == cycle
                and row["preceding_cycle_sha256"] == row_hash(original["cycles"][cycle - 1])
                and row["command"] == command_anchor(original, phase), "boundary operation/sample binding differs")
        start, finish = row["started_ns"], row["finished_ns"]
        # A bounded native observation can begin and finish within one Windows
        # monotonic clock tick. Equal readings report no measurable elapsed
        # time; they are not evidence of a reversed clock or a zero-cost call.
        # Keep every ordering, quiet-delay and maximum-duration bound intact.
        require(integer(start, max(1, previous)) and integer(finish, start)
                and finish - start <= BOUNDS["sample_ns"] and len(canonical(row)) <= MAX_RECORD_BYTES, "boundary time/byte bound differs")
        if phase == "wait_returned":
            waited = row["wait_returned_ns"]
            require(integer(waited, previous, start), "actual wait timestamp missing")
        elif phase in ("quiet_150ms", "quiet_500ms"):
            delay = 150_000_000 if phase == "quiet_150ms" else 500_000_000
            require(row["wait_returned_ns"] == waited and delay <= start - waited <= delay + BOUNDS["quiet_lateness_ns"], "quiet deadline differs")
        else:
            require(row["wait_returned_ns"] is None, "unexpected wait timestamp")
        previous = finish
        resources = row["resources"]
        require(set(resources) == {"private_bytes", "working_set_bytes", "handles", "gdi", "user_objects", "cpu_100ns"}
                and all(integer(v) for v in resources.values()) and resources["private_bytes"] > 0, "invalid raw resources")
        types = row["handle_types"]
        status = types.get("status")
        if status == "observed":
            require(set(types) == {"status", "count", "by_type"} and integer(types["count"], 1, 16384)
                    and type(types["by_type"]) is dict and all(re.fullmatch(r"[1-9][0-9]{0,4}", k) and int(k) <= 65535
                    and integer(v, 1) for k, v in types["by_type"].items()) and sum(types["by_type"].values()) == types["count"], "invalid handle histogram")
        else:
            require(status in ("unavailable", "invalid-snapshot", "bounded-refusal")
                    and set(types) == ({"status", "ntstatus"} if status == "unavailable" else {"status"})
                    and (status != "unavailable" or re.fullmatch(r"[0-9a-f]{8}", types["ntstatus"])), "invalid handle refusal")
            refused.append(dict(phase=phase, component="handle_types", status=status))
        panels = validate_windows(row["windows"], identity, start, finish)
        if panels is None:
            require(row["panel_alive"] is None and row["panel_hwnd"] is None, "refused windows promoted to observation")
            refused.append(dict(phase=phase, component="windows", status="refused"))
        else:
            require(row["panel_alive"] is bool(panels) and row["panel_hwnd"] == (panels[0] if panels else None), "panel liveness differs")
            if phase not in ("open_26", "panel_bind_26", "close_26"):
                require(not panels, "panel unexpectedly live at quiet boundary")
            if phase == "panel_bind_26":
                require(bool(panels), "bound native panel missing")
            if panels:
                require(panels[0] == original["cycles"][25]["panel"], "foreign live panel")
        if ordinal > 1:
            old = records[ordinal - 2]["resources"]
            deltas.append(dict(phase=phase, **{k: resources[k] - old[k] for k in ("handles", "gdi", "user_objects")}))
    require(previous - records[0]["started_ns"] <= BOUNDS["window_ns"], "boundary window deadline exceeded")
    return dict(schema=SCHEMA, collector_commit=trace["collector_commit"], workload_commit=PRODUCT, exe_sha256=EXE_SHA256,
                diagnostic_reader_passed=True, instrumented_run=True, atomic_with_resources=False, full_t34=False, root_cause_proven=False,
                original_screen_passed=original["passed"], original_resource_gate_unchanged=True,
                all_snapshots_observed=not refused, refusals=refused, deltas=deltas)


def validate_finalization(value, original):
    require(set(value) == {"schema", "workload_error", "finalization_errors"}
            and value["schema"] == "pianino.client-boundary-finalize.v1"
            and value["workload_error"] == original.get("error")
            and value["finalization_errors"] == [], "boundary finalization failed or original exception changed")


def verify(folder, collector_commit, workload_root, exe, reference):
    folder, workload_root = Path(folder).resolve(strict=True), Path(workload_root).resolve(strict=True)
    trace = parse(read_bounded(folder / "client-boundary.json", MAX_TRACE_BYTES))
    original_raw = read_bounded(folder / "cycles.json", MAX_TRACE_BYTES)
    reference_raw = read_bounded(reference, MAX_TRACE_BYTES)
    require(digest(reference_raw) == REFERENCE_SHA256
            and read_bounded(folder / "client-boundary-reference.json", MAX_TRACE_BYTES) == reference_raw, "retained reference bytes differ")
    original, known = parse(original_raw), parse(reference_raw)
    validate_finalization(parse(read_bounded(folder / "client-boundary-finalize.json", 16 * 1024)), original)
    require(trace["collector_commit"] == collector_commit
            and trace["collector_sources"] == source_pins(ROOT, collector_commit, COLLECTOR_FILES)
            and trace["workload_sources"] == source_pins(workload_root, PRODUCT, WORKLOAD_FILES), "exact boundary source pins differ")
    for key in ("worker_sha256", "bank_sha256", "source_files"):
        require(original[key] == known[key], "retained Portable/source differs: " + key)
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=workload_root, timeout=10).decode().strip() == PRODUCT, "original checkout differs")
    guard_cached_sources(workload_root, trace["workload_sources"] + known["source_files"])
    sys.path.insert(0, str(workload_root / "rust/baseline/tools"))
    spec = importlib.util.spec_from_file_location("_boundary_original_reader", workload_root / "rust/baseline/tools/diagnostic_cycle_receipt.py")
    reader = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(reader)
    strict = reader.verify(folder, PRODUCT, exe, steady=False, diagnose=True)
    progress = read_bounded(folder / "client-boundary-progress.jsonl", MAX_TRACE_BYTES)
    require(trace["original_cycles"] == pin(original_raw, "cycles.json")
            and trace["reference"] == pin(reference_raw, "client-boundary-reference.json")
            and trace["progress"] == pin(progress, "client-boundary-progress.jsonl")
            and [parse(line) for line in progress.splitlines()] == trace["snapshots"], "raw progress/outcome binding differs")
    result = validate_trace(trace, original, known)
    require(result["original_screen_passed"] is strict["passed"], "strict reader outcome differs")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("folder", "collector_commit", "workload_root", "exe", "reference"):
        parser.add_argument(name)
    args = parser.parse_args()
    print(json.dumps(verify(args.folder, args.collector_commit, args.workload_root, args.exe, args.reference), sort_keys=True))
