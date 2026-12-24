#!/usr/bin/env python3
"""Independent bounded read-only UIA control; never a T34 acceptance test."""
import argparse
import json
from pathlib import Path
import re

from accessibility_receipt import tree
from diagnostic_api_counts import METRICS, validate
from diagnostic_cycle_receipt import validate_detail, screen_summary, histogram_delta
from diagnostic_route_attribution import calibrated_types, named_delta, digest, read, require, KEYS

FAMILIES = {"enumerate-only": "enumerate", "cached-properties": "properties",
            "cached-parents": "parents", "cached-patterns": "patterns"}
ARMS = ("native-idle", *FAMILIES, "snapshot-only")
COUNT = 50
SCHEMA = "pianino.diagnostic-stable-query-families.v1"
FIELDS = {"enumerate": (), "properties": ("name", "control_type", "enabled",
          "focusable", "offscreen", "help", "bounds"), "parents": ("parent",),
          "patterns": ("patterns",)}


def check_probe(value, pid, initial, family):
    require(set(value) == {"process_id", "nodes"} and value["process_id"] == pid
            and type(value["nodes"]) is list and len(value["nodes"]) == len(initial),
            "wrong read-only probe scope")
    fields = FIELDS[family]
    seen = set()
    for row in value["nodes"]:
        require(set(row) == {"automation_id", "runtime_id", *fields},
                "wrong read-only probe fields")
        name = row["automation_id"]
        require(name in initial and name not in seen
                and row["runtime_id"] == initial[name]["runtime_id"], "changed cached identity")
        seen.add(name)
        for field in fields:
            expected, actual = initial[name][field], row[field]
            if field == "patterns":
                require(type(actual) is list and sorted(actual) == sorted(expected),
                        "changed supported patterns")
            else:
                require(actual == expected, "changed stable property " + field)
    require(seen == set(initial), "incomplete stable read-only probe")
    return True


def identity(value, pid):
    nodes = tree(value, pid)
    return {name: node["runtime_id"] for name, node in nodes.items()}


def verify(folder, commit, exe, arm, round_index):
    raw = read(folder / "stable.json", 4 * 1024 * 1024)
    e = json.loads(raw)
    require(e["stable_schema"] == SCHEMA and e["commit"] == commit
            and re.fullmatch("[0-9a-f]{40}", commit) and e["arm"] == arm
            and e["round"] == round_index and e["measurement_complete"] is True
            and e["process_exit"] == 0 and e["passed"] is False
            and e["full_T34_accepted"] is False and e["diagnostic_only"] is True,
            "invalid stable-tree receipt")
    p = e["process"]
    require(e["exe_sha256"] == p["image_sha256"] == digest(Path(exe).read_bytes()),
            "wrong native executable")
    pid, owner = p["pid"], p["hwnd"]
    require(type(pid) is int and pid > 0 and type(owner) is int and owner > 0,
            "invalid owned process")
    rows = e["samples"]
    require(len(rows) == COUNT and rows == [
        json.loads(line) for line in read(folder / "stable-progress.jsonl", 4 * 1024 * 1024).splitlines()
    ], "incomplete or changed stable-tree samples")
    old = None
    for i, row in enumerate(rows, 1):
        require(row["cycle"] == i and row["phase"] == "settled" and row["pid"] == pid
                and row["owner"] == owner and row["owner_enabled"] is True
                and row["settings"] == 1 and row["modal_count"] == 0,
                "read-only scene changed")
        require(all(type(row[k]) is int and row[k] >= 0 for k in KEYS)
                and row["handles"] > 0 and row["private_bytes"] > 0
                and type(row["elapsed_ms"]) is int and row["elapsed_ms"] >= 0,
                "invalid resource sample")
        c = validate_detail(row)
        require(row["handle_types"]["status"] == "observed", "missing calibrated histogram")
        if old:
            require(row["elapsed_ms"] >= old["elapsed_ms"] and row["cpu_100ns"] >= old["cpu_100ns"]
                    and all(c[k] >= old["providers"][k] for k in
                            ("created", "dropped", "disconnected", "disconnect_failed")),
                    "nonmonotonic lifetime")
        old = row
    counters = [json.loads(line) for line in read(folder / "stable-api.jsonl", 4 * 1024 * 1024).splitlines()]
    validate(rows, counters)
    first, last = counters[0]["counters"], counters[-1]["counters"]
    delta = {k: last[k] - first[k] for k in METRICS}
    stable_ids = None
    initial = None
    if arm == "native-idle":
        require("uia" not in e, "native idle unexpectedly uses UIA")
    else:
        session = e["uia"]
        require(session["client_exit"] == 0 and session["client_startup"]["pid"] > 0,
                "unconfirmed real client exit")
        tr = read(folder / "accessibility-client-transcript.jsonl", 64 * 1024 * 1024)
        require(session["transcript"]["sha256"] == digest(tr)
                and session["transcript"]["bytes"] == len(tr), "changed transcript")
        lines = tr.splitlines(keepends=True)
        expected = [("initial-bind", "bind"), ("initial-tree", "snapshot")]
        if arm in FAMILIES:
            expected.append(("cache", "read-only-cache"))
        expected += [(f"read-{i}", "read-only-probe" if arm in FAMILIES else "snapshot")
                     for i in range(1, COUNT+1)]
        expected += [("final-tree", "snapshot"), ("client_quit", "quit")]
        commands = session["commands"]
        require(len(commands) == len(expected) and len(lines) == len(commands)+1
                and json.loads(lines[0])["ready"] is True, "incomplete read-only transcript")
        for n, (command, (label, op), line) in enumerate(zip(commands, expected, lines[1:]), 1):
            reply = json.loads(line)
            require(command["ordinal"] == n and command["label"] == label
                    and command["request"]["op"] == op and command["response_bytes"] == len(line)
                    and command["response_sha256"] == digest(line) and reply["ok"] is True,
                    "changed read-only command")
            if op == "bind":
                require(command["request"] == dict(op="bind", pid=pid, hwnd=owner),
                        "wrong owner bind")
            if op == "snapshot":
                ids = identity(reply["result"], pid)
                require(stable_ids is None or ids == stable_ids, "UIA runtime identities changed")
                stable_ids = ids
                if initial is None:
                    initial = tree(reply["result"], pid)
            elif op in ("read-only-cache", "read-only-probe"):
                family = "enumerate" if op == "read-only-cache" else FAMILIES[arm]
                require(command["request"] == (dict(op=op) if op == "read-only-cache"
                        else dict(op=op, family=family)), "wrong actual read family")
                check_probe(reply["result"], pid, initial, family)
        require(stable_ids and "controls.find" in stable_ids, "not an actual settings tree")
        require(delta["host_calls"] > 0 or delta["return_calls"] > 0,
                "no actual provider reads observed")
    summary, strict = screen_summary(rows, e["resources"])
    calibration = calibrated_types(e["type_calibration"])
    return dict(arm=arm, round=round_index, pid=pid, type_calibration=calibration,
                resources=summary, bounded_screen_passed=strict, tree_nodes=len(stable_ids or {}),
                provider_delta={k: rows[-1]["providers"][k]-rows[0]["providers"][k]
                                for k in ("created", "dropped", "disconnected", "disconnect_failed")},
                api_delta=delta, calibrated_handle_delta=named_delta(
                    histogram_delta(rows[3], rows[-1]), e["type_calibration"]),
                diagnostic_only=True, full_T34_accepted=False, root_cause_proven=False)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("commit")
    p.add_argument("exe", type=Path)
    a = p.parse_args()
    results = [verify(a.folder / f"round-{r}-{arm}" / "diagnostic-export", a.commit, a.exe, arm, r)
               for r in (1, 2) for arm in (ARMS if r == 1 else reversed(ARMS))]
    require(len({r["pid"] for r in results}) == 2 * len(ARMS), "reused process")
    require(all(r["type_calibration"] == results[0]["type_calibration"] for r in results),
            "changed calibration")
    print(json.dumps(dict(schema=SCHEMA, commit=a.commit, results=results,
                          diagnostic_only=True, full_T34_accepted=False, root_cause_proven=False),
                     sort_keys=True))


if __name__ == "__main__":
    main()
