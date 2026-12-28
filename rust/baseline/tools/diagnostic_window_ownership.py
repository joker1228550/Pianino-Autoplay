#!/usr/bin/env python3
"""Independent readback of original T34 cycles plus owned USER-window facts."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import subprocess

from diagnostic_cycle_receipt import require, verify as verify_cycles
from diagnostic_windows import (CAPTURE_SCOPE, CREATE, DESTROY, MAX_ACTIONS,
                                MAX_ENUMERATED, MAX_EVENTS, MAX_WINDOWS)

SCHEMA = "pianino.t34-owned-windows.v1"
ROOT = Path(__file__).resolve().parents[3]
SOURCES = (
    "rust/baseline/tools/diagnostic_close_cycles.py",
    "rust/baseline/tools/diagnostic_cycle_receipt.py",
    "rust/baseline/tools/diagnostic_windows.py",
    "rust/baseline/tools/diagnostic_window_ownership.py",
    "rust/baseline/tools/diagnostic_window_ownership_window.py",
    ".github/workflows/pianino-t34-window-ownership.yml",
)
RESOURCE_KEYS = ("private_bytes", "working_set_bytes", "handles", "gdi",
                 "user_objects", "cpu_100ns", "handle_types", "providers")


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def parse_json(raw):
    def unique(pairs):
        result = {}
        for key, value in pairs:
            require(key not in result, "duplicate window observation JSON key")
            result[key] = value
        return result

    def nonfinite(_):
        raise ValueError("nonfinite window observation JSON number")

    return json.loads(raw, object_pairs_hook=unique, parse_constant=nonfinite)


def integer(value, minimum=0, maximum=2**64-1):
    return type(value) is int and minimum <= value <= maximum


def source_rows(commit):
    result = []
    for name in SOURCES:
        raw = (ROOT / name).read_bytes()
        pinned = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT, timeout=20)
        require(raw == pinned, "window observer source is not the exact commit: " + name)
        result.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    return result


def file_row(path):
    raw = path.read_bytes()
    return dict(file=path.name, bytes=len(raw), sha256=digest(raw))


def read_rows(folder, record, name, limit):
    path = folder / name
    require(record.get("file") == name and path.is_file() and not path.is_symlink()
            and 0 < path.stat().st_size <= limit, "window observation file bound/name")
    raw = path.read_bytes()
    require(record == dict(file=name, bytes=len(raw), sha256=digest(raw)),
            "window observation file bytes differ")
    return [parse_json(line) for line in raw.splitlines()]


def expected_samples(evidence, steady):
    result = [("baseline", 0, evidence["baseline"])]
    for index, cycle in enumerate(evidence["cycles"], 1):
        if not steady and index == 26:
            for phase in ("before_exit", "after_exit", "after_new_client"):
                result.append((phase, 25, evidence["client_transition"][phase]))
        result.append(("cycle", index, {key: cycle[key] for key in RESOURCE_KEYS}))
    for phase in ("before_final_exit", "after_final_exit"):
        result.append((phase, len(evidence["cycles"]), evidence["client_transition"][phase]))
    return result


def check_samples(rows, evidence, steady):
    expected = expected_samples(evidence, steady)
    require(len(rows) == len(expected), "window sample count differs from exact cycle workload")
    pid = evidence["process"]["pid"]
    previous = 0
    for number, (row, (phase, index, resources)) in enumerate(zip(rows, expected), 1):
        require(set(row) == {"ordinal", "phase", "index", "pid", "start_us", "end_us",
                             "resources", "user_objects_after", "snapshot"}
                and integer(row["ordinal"], 1) and row["ordinal"] == number
                and row["phase"] == phase and integer(row["index"]) and row["index"] == index
                and row["pid"] == pid
                and json.dumps(row["resources"], sort_keys=True) == json.dumps(resources, sort_keys=True),
                "window observation is not the actual retained resource sample")
        require(integer(row["start_us"], previous, 1_200_000_000)
                and integer(row["end_us"], row["start_us"], 1_200_000_000)
                and integer(row["user_objects_after"], 1, 65535), "window sample clock/resource bound")
        previous = row["end_us"]
        snapshot = row["snapshot"]
        if snapshot.get("status") == "unavailable":
            require(set(snapshot) == {"status", "windows", "error"} and snapshot["windows"] == []
                    and isinstance(snapshot["error"], str) and 0 < len(snapshot["error"]) <= 256,
                    "invalid unavailable window inventory")
            continue
        require(set(snapshot) == {"status", "windows", "enumerated"}
                and snapshot["status"] == "observed"
                and integer(snapshot["enumerated"], 1, MAX_ENUMERATED)
                and 0 < len(snapshot["windows"]) <= MAX_WINDOWS,
                "window enumeration status or bound")
        seen = set()
        for window in snapshot["windows"]:
            require(set(window) == {"hwnd", "pid", "tid", "kind", "class_name", "parent", "owner", "visible"}
                    and integer(window["hwnd"], 1) and window["hwnd"] not in seen
                    and window["pid"] == pid and integer(window["tid"], 1, 2**32-1)
                    and window["kind"] in ("desktop", "message")
                    and isinstance(window["class_name"], str) and 0 < len(window["class_name"]) < 255
                    and "\x00" not in window["class_name"]
                    and integer(window["parent"]) and integer(window["owner"])
                    and type(window["visible"]) is bool,
                    "foreign, duplicate or malformed owned window")
            seen.add(window["hwnd"])
        require(evidence["process"]["hwnd"] in seen,
                "observed inventory omits the retained main Studio window")
    return rows


def check_events(events, pid):
    require(0 < len(events) <= MAX_EVENTS, "observed native window event bound")
    previous = 0
    for number, event in enumerate(events, 1):
        require(set(event) == {"ordinal", "pid", "tid", "hwnd", "event", "native_ms", "observed_us"}
                and integer(event["ordinal"], 1) and event["ordinal"] == number and event["pid"] == pid
                and integer(event["hwnd"], 1) and integer(event["tid"], 1, 2**32-1)
                and event["event"] in (CREATE, DESTROY)
                and integer(event["native_ms"], 0, 2**32-1)
                and integer(event["observed_us"], previous, 1_230_000_000),
                "foreign, reordered or malformed window event")
        previous = event["observed_us"]
    return events


def check_actions(actions, evidence, steady):
    sessions = [evidence] if steady else [evidence, evidence["cycle_uia_second"]]
    expected = [command for session in sessions for command in session["commands"]
                if command["label"] == "close_1" or command["label"].startswith(
                    ("owner_bind_", "find_", "query_", "open_", "panel_bind_", "close_"))]
    require(len(actions) == len(expected) <= MAX_ACTIONS, "window action coverage differs")
    previous = 0
    for index, (action, command) in enumerate(zip(actions, expected), 1):
        require(set(action) == {"ordinal", "label", "operation", "start_us", "end_us", "succeeded"}
                and integer(action["ordinal"], 1) and action["ordinal"] == index and action["label"] == command["label"]
                and action["operation"] == command["request"]["op"] and action["succeeded"] is True
                and integer(action["start_us"], previous, 1_200_000_000)
                and integer(action["end_us"], action["start_us"], 1_200_000_000),
                "window action does not match the independently read UIA transcript")
        previous = action["end_us"]


def observation_key(window):
    # Includes the observed thread/class/parent, but HWND reuse can still
    # occur between samples. This is never called a kernel object identity.
    return tuple(window[key] for key in ("hwnd", "tid", "class_name", "kind", "parent", "owner"))


def summarize(rows, events, actions):
    changes = []
    for before, after in zip(rows, rows[1:]):
        user_delta = after["resources"]["user_objects"] - before["resources"]["user_objects"]
        both_observed = all(row["snapshot"]["status"] == "observed" for row in (before, after))
        a = {observation_key(window): window for window in before["snapshot"]["windows"]}
        b = {observation_key(window): window for window in after["snapshot"]["windows"]}
        added = [b[key] for key in sorted(b.keys() - a.keys())] if both_observed else None
        removed = [a[key] for key in sorted(a.keys() - b.keys())] if both_observed else None
        if not user_delta and not added and not removed:
            continue
        interval_events = [event for event in events
                           if before["end_us"] <= event["observed_us"] <= after["end_us"]]
        changed_handles = {window["hwnd"] for window in (added or []) + (removed or [])}
        relevant = [event for event in interval_events if event["hwnd"] in changed_handles]
        overlap_actions = [action["label"] for action in actions
                           if action["end_us"] >= before["end_us"]
                           and action["start_us"] <= after["end_us"]]
        changes.append(dict(before=dict(phase=before["phase"], index=before["index"]),
                            after=dict(phase=after["phase"], index=after["index"]),
                            user_delta=user_delta, added=added, removed=removed,
                            matching_delivered_events=relevant, overlapping_actions=overlap_actions,
                            resource_counts_stable_during_snapshots=all(
                                row["resources"]["user_objects"] == row["user_objects_after"]
                                for row in (before, after))))
    return dict(changes=changes,
                observed_snapshots=sum(row["snapshot"]["status"] == "observed" for row in rows),
                unavailable_snapshots=sum(row["snapshot"]["status"] != "observed" for row in rows),
                event_counts={str(key): value for key, value in sorted(Counter(event["event"] for event in events).items())},
                root_cause_proven=False, user_objects_are_not_equated_with_windows=True,
                hwnd_reuse_can_occur=True, event_delivery_is_asynchronous=True)


def verify(folder, commit, exe, *, steady=False):
    folder = Path(folder)
    original = verify_cycles(folder, commit, exe, steady=steady, diagnose=True)
    evidence = parse_json((folder / "cycles.json").read_text(encoding="utf-8"))
    receipt_path = folder / "window-ownership.json"
    require(receipt_path.is_file() and not receipt_path.is_symlink()
            and 0 < receipt_path.stat().st_size <= 4*1024*1024, "window ownership receipt bound")
    receipt = parse_json(receipt_path.read_text(encoding="utf-8"))
    require(receipt.get("schema") == SCHEMA and receipt.get("commit") == commit
            and receipt.get("steady") is steady and receipt.get("process") == evidence["process"]
            and receipt.get("source_files") == source_rows(commit), "window ownership source/process differs")
    observer = receipt["observer"]
    require(observer.get("pid") == evidence["process"]["pid"] and observer.get("scope") == CAPTURE_SCOPE
            and observer.get("hook_installed") is True and observer.get("hook_removed") is True
            and observer.get("observer_thread_stopped") is True and observer.get("event_overflow") is False
            and integer(observer.get("barrier_requested_us"), 0, 1_230_000_000)
            and integer(observer.get("barrier_observed_us"), observer["barrier_requested_us"], 1_230_000_000)
            and observer.get("observed_process_exit") == 0 and observer.get("error") is None,
            "window event observer did not own and release its bounded scope")
    rows = check_samples(read_rows(folder, receipt["samples"], "window-samples.jsonl", 32*1024*1024),
                         evidence, steady)
    events = check_events(read_rows(folder, receipt["events"], "window-events.jsonl", 32*1024*1024),
                          evidence["process"]["pid"])
    require(observer.get("sample_count") == len(rows) and observer.get("event_count") == len(events),
            "window observation manifest count differs")
    check_actions(observer["actions"], evidence, steady)
    panels = {cycle["panel"] for cycle in evidence["cycles"]}
    panel_events = Counter(event["event"] for event in events if event["hwnd"] in panels)
    require(panel_events[DESTROY] >= original["cycles"] and panel_events[CREATE] >= original["cycles"] - 1,
            "window observer did not see the actual repeated native panels")
    return dict(schema=SCHEMA, commit=commit, diagnostic_only=True,
                original_strict_screen=original,
                windows=summarize(rows, events, observer["actions"]),
                native_panel_event_counts={str(key): value for key, value in sorted(panel_events.items())},
                full_t34=False, physical_acceptance=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("folder", "commit", "exe"):
        parser.add_argument(name)
    parser.add_argument("--steady", action="store_true")
    args = parser.parse_args()
    print(json.dumps(verify(args.folder, args.commit, args.exe, steady=args.steady),
                     ensure_ascii=False, sort_keys=True))
