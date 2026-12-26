#!/usr/bin/env python3
"""Independent readback of the separate, optional owned-window trace."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess

from diagnostic_owned_windows import BOUNDS, MAX_CAPTURE_NS, MAX_CLASS_CHARS, REASONS

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.owned-window-trace.v1"
MAX_RECORD_BYTES = 512 * 1024
MAX_PROGRESS_BYTES = 64 * 1024 * 1024
MAX_TRACE_BYTES = 72 * 1024 * 1024
SOURCE_FILES = (".github/workflows/pianino-t34-authority-strict.yml",) + tuple("rust/baseline/tools/" + name for name in (
    "diagnostic_close_cycles.py", "diagnostic_cycle_receipt.py",
    "diagnostic_handle_types.py", "diagnostic_owned_windows.py",
    "diagnostic_owned_windows.md", "diagnostic_owned_windows_receipt.py",
    "diagnostic_window_trace.py", "portable_mixed_soak.py"))
POSITION = "after-last-retained-sample-before-next-owned-operation"
SCOPE = "bounded observable owned HWND metadata; not an atomic census or all USER objects"
TRACE_BOUNDS = dict(**BOUNDS, record_bytes=MAX_RECORD_BYTES,
                    progress_bytes=MAX_PROGRESS_BYTES, snapshots=1002)


def require(value, message):
    if not value:
        raise ValueError(message)


def integer(value, low=0, high=(1 << 64) - 1):
    return type(value) is int and low <= value <= high


def canonical(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True,
                      separators=(",", ":"), allow_nan=False).encode("utf-8")


def digest(value):
    return sha256(value).hexdigest()


def row_hash(value):
    return digest(canonical(value))


def pin(path, name):
    raw = path.read_bytes()
    return dict(file=name, bytes=len(raw), sha256=digest(raw))


def source_pins(commit):
    require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact source commit required")
    raw = subprocess.check_output(["git", "cat-file", "--batch"], cwd=ROOT,
        input="".join(f"{commit}:{name}\n" for name in SOURCE_FILES).encode(), timeout=15)
    require(len(raw) <= 2 * 1024 * 1024, "window observer source bound")
    rows, cursor = [], 0
    for name in SOURCE_FILES:
        end = raw.index(b"\n", cursor)
        header = raw[cursor:end].split()
        require(len(header) == 3 and header[1] == b"blob", "window observer uncommitted source")
        size, cursor = int(header[2]), end + 1
        require(0 < size <= MAX_RECORD_BYTES, "window observer source file bound")
        content = raw[cursor:cursor + size]
        require(len(content) == size and raw[cursor + size:cursor + size + 1] == b"\n",
                "window observer source stream")
        require((ROOT / name).read_bytes() == content, "window observer source changed: " + name)
        rows.append(dict(file=name, bytes=size, sha256=digest(content)))
        cursor += size + 1
    require(cursor == len(raw), "window observer trailing source bytes")
    return rows


def expected_keys(cycles, steady):
    count = 1000 if steady else 50
    require(len(cycles) == count, "window trace requires completed original workload")
    require(all(integer(row["index"], 1) for row in cycles)
            and [row["index"] for row in cycles] == list(range(1, count + 1)),
            "original cycle order differs")
    first = cycles[0]["client_pid"]
    require(integer(first, 1), "original client identity missing")
    if steady:
        require(all(row["client_pid"] == first for row in cycles), "steady client changed")
        return [(0, first)] + [(i, first) for i in range(1, count + 1)] + [(count, 0)]
    second = cycles[25]["client_pid"]
    require(integer(second, 1) and second != first, "short second client identity missing")
    require(all(row["client_pid"] == (first if row["index"] <= 25 else second)
                for row in cycles), "short client phases differ")
    return ([(0, first)] + [(i, first) for i in range(1, 26)] + [(25, 0), (25, second)]
            + [(i, second) for i in range(26, count + 1)] + [(count, 0)])


def validate_trace(trace, original, original_pin):
    require(set(trace) == {"schema", "commit", "mode", "diagnostic_only", "atomic_with_resources",
        "full_t34", "physical_acceptance", "scope", "bounds", "source_files", "process",
        "original_cycles", "progress", "original_passed", "original_error", "snapshots"},
        "window trace fields differ")
    require(trace["schema"] == SCHEMA and trace["commit"] == original["commit"],
            "window trace source identity differs")
    require(trace["diagnostic_only"] is True and trace["atomic_with_resources"] is False
            and trace["full_t34"] is False and trace["physical_acceptance"] is False,
            "window trace claim boundary differs")
    require(trace["scope"] == SCOPE and trace["bounds"] == TRACE_BOUNDS,
            "window trace metadata bounds differ")
    require(trace["original_cycles"] == original_pin, "window trace original bytes differ")
    require(trace["original_passed"] is original["passed"]
            and trace["original_error"] == original.get("error"),
            "window trace changed original result")
    require(trace["process"] == original["process"], "window trace process differs")
    process = original["process"]
    pid, owner = process["pid"], process["hwnd"]
    require(integer(pid, 1) and integer(owner, 1), "window trace invalid owner")
    require(trace["mode"] in ("short", "steady"), "window trace unknown mode")
    steady = trace["mode"] == "steady"
    require(original["cycle_schema"] == ("pianino.diagnostic-cycles.steady.v1" if steady
                                         else "pianino.diagnostic-cycles.v3"),
            "window trace workload mode differs")
    expected = expected_keys(original["cycles"], steady)
    snapshots = trace["snapshots"]
    require(type(snapshots) is list and len(snapshots) == len(expected),
            "window trace observation count differs")
    previous_finished, previous_windows, observed, refusals, deltas = 0, None, 0, [], []
    row_fields = {"hwnd", "pid", "tid", "class_name", "visible", "parent_hwnd", "owner_hwnd"}
    for ordinal, (snapshot, key) in enumerate(zip(snapshots, expected), 1):
        require(set(snapshot) == {"ordinal", "preceding_cycle", "preceding_cycle_sha256",
            "preceding_elapsed_ms", "uia_pid", "position", "panel_hwnd", "panel_live", "capture"},
            "window trace snapshot fields differ")
        require(len(canonical(snapshot)) <= MAX_RECORD_BYTES, "window trace record bound")
        require(type(snapshot["ordinal"]) is int and snapshot["ordinal"] == ordinal,
                "window trace ordinal differs")
        require((snapshot["preceding_cycle"], snapshot["uia_pid"]) == key
                and integer(snapshot["preceding_cycle"]) and integer(snapshot["uia_pid"]),
                "window trace client/sample order differs")
        require(snapshot["position"] == POSITION, "window trace atomicity label differs")
        previous = original["cycles"][key[0] - 1] if key[0] else None
        require(snapshot["preceding_cycle_sha256"] == (row_hash(previous) if previous else None)
                and snapshot["preceding_elapsed_ms"] == (previous["elapsed_ms"] if previous else None),
                "window trace preceding resource sample differs")
        require(integer(snapshot["panel_hwnd"], 1) and type(snapshot["panel_live"]) is bool,
                "window trace panel identity differs")
        if previous:
            require(snapshot["panel_hwnd"] == previous["panel"] and snapshot["panel_live"] is False,
                    "window trace preceding panel is not closed")
        else:
            require(snapshot["panel_live"] is True
                    and snapshot["panel_hwnd"] == original["cycles"][0]["panel"],
                    "initial window trace lost its owned modal")
        capture = snapshot["capture"]
        capture_fields = {"status", "windows", "pid", "owner_hwnd", "started_ns", "finished_ns",
                          "enumerated_candidates", "distinct_candidates"}
        require(set(capture) == capture_fields | ({"reason"} if capture["status"] == "refused" else set()),
                "window capture fields differ")
        require(capture["pid"] == pid and capture["owner_hwnd"] == owner,
                "window metadata owner differs")
        start, finish = capture["started_ns"], capture["finished_ns"]
        require(integer(start, previous_finished) and integer(finish, start),
                "window trace monotonic timestamps differ")
        previous_finished = finish
        candidates, distinct = capture["enumerated_candidates"], capture["distinct_candidates"]
        require(integer(candidates, 0, BOUNDS["candidates"] + 1)
                and integer(distinct, 0, candidates), "window enumeration count bound")
        windows = capture["windows"]
        require(type(windows) is list, "window metadata list missing")
        if capture["status"] == "refused":
            require(capture["reason"] in REASONS and windows == [],
                    "refused window snapshot retained partial metadata")
            refusals.append(dict(ordinal=ordinal, preceding_cycle=key[0], reason=capture["reason"]))
            previous_windows = None
            continue
        require(capture["status"] == "observed" and "reason" not in capture,
                "window metadata status differs")
        require(finish - start <= MAX_CAPTURE_NS and candidates <= BOUNDS["candidates"],
                "accepted window metadata exceeded bound")
        require(1 <= len(windows) <= min(distinct, BOUNDS["owned_windows"]), "owned window count bound")
        handles = []
        for row in windows:
            require(type(row) is dict and set(row) == row_fields,
                    "window metadata fields differ; titles/content are forbidden")
            require(integer(row["hwnd"], 1) and integer(row["pid"], 1) and row["pid"] == pid
                    and integer(row["tid"], 1), "window metadata foreign/stale identity")
            require(integer(row["parent_hwnd"]) and integer(row["owner_hwnd"])
                    and type(row["visible"]) is bool, "window metadata relation/visibility differs")
            name = row["class_name"]
            require(type(name) is str and "\0" not in name
                    and 0 < len(name.encode("utf-16-le")) // 2 < MAX_CLASS_CHARS - 1,
                    "window class absent or possibly truncated")
            handles.append(row["hwnd"])
        require(handles == sorted(set(handles)) and owner in handles,
                "window metadata duplicate handle or missing owner")
        require((snapshot["panel_hwnd"] in handles) is snapshot["panel_live"],
                "window panel metadata changed during observation")
        now = {row["hwnd"]: row for row in windows}
        if previous_windows is not None:
            added = [now[h] for h in sorted(now.keys() - previous_windows.keys())]
            removed = [previous_windows[h] for h in sorted(previous_windows.keys() - now.keys())]
            changed = [dict(before=previous_windows[h], after=now[h])
                       for h in sorted(now.keys() & previous_windows.keys())
                       if now[h] != previous_windows[h]]
            if added or removed or changed:
                deltas.append(dict(ordinal=ordinal, preceding_cycle=key[0], uia_pid=key[1],
                                   added=added, removed=removed, changed=changed))
        previous_windows, observed = now, observed + 1
    return dict(schema="pianino.owned-window-readback.v1", commit=trace["commit"],
        diagnostic_only=True, atomic_with_resources=False, scope=SCOPE,
        original_strict_screen_passed=original["passed"], original_error=original.get("error"),
        actual_cycles=len(original["cycles"]), snapshots=len(snapshots), observed=observed,
        refused=refusals, all_snapshots_observed=not refusals, window_deltas=deltas,
        source_owner_fault_proven=False, full_t34=False, physical_acceptance=False)


def load_json(raw):
    def pairs(items):
        result = {}
        for key, value in items:
            require(key not in result, "duplicate JSON metadata field")
            result[key] = value
        return result

    def constant(_):
        raise ValueError("non-finite JSON metadata")
    return json.loads(raw, object_pairs_hook=pairs, parse_constant=constant)


def verify(folder, commit, exe):
    from diagnostic_cycle_receipt import verify as original_verify
    folder, exe = Path(folder).resolve(strict=True), Path(exe).resolve(strict=True)
    trace_path, original_path = folder / "owned-window-trace.json", folder / "cycles.json"
    require(0 < trace_path.stat().st_size <= MAX_TRACE_BYTES, "window trace file bound")
    require(0 < original_path.stat().st_size <= MAX_PROGRESS_BYTES, "original cycle file bound")
    trace, original = load_json(trace_path.read_bytes()), load_json(original_path.read_bytes())
    require(trace["commit"] == commit and trace["source_files"] == source_pins(commit),
            "window observer source pins differ")
    require(trace["process"]["image_sha256"] == digest(exe.read_bytes()), "window trace EXE differs")
    original_result = original_verify(folder, commit, exe, steady=trace["mode"] == "steady", diagnose=True)
    result = validate_trace(trace, original, pin(original_path, "cycles.json"))
    progress = folder / "owned-window-progress.jsonl"
    require(0 < progress.stat().st_size <= MAX_PROGRESS_BYTES, "window progress byte bound")
    require(trace["progress"] == pin(progress, progress.name), "window progress bytes differ")
    raw_rows = progress.read_bytes().splitlines()
    require(len(raw_rows) == len(trace["snapshots"]) and all(len(row) <= MAX_RECORD_BYTES for row in raw_rows),
            "window progress record bound")
    require([load_json(row) for row in raw_rows] == trace["snapshots"], "window progress differs")
    require(original_result["strict_screen_passed"] is result["original_strict_screen_passed"],
            "window observer changed original strict result")
    result["source_files_verified"] = len(SOURCE_FILES)
    result["original_independent_readback"] = original_result
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("folder", "commit", "exe"):
        parser.add_argument(key)
    args = parser.parse_args()
    print(json.dumps(verify(args.folder, args.commit, args.exe), ensure_ascii=False, sort_keys=True))
