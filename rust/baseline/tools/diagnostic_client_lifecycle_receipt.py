#!/usr/bin/env python3
"""Independent reader of a diagnostic-only UIA client lifecycle experiment."""
import argparse
import hashlib
import json
from pathlib import Path
from zipfile import ZipFile

from accessibility_receipt import tree
from diagnostic_cycle_receipt import require, validate_detail

COMMIT = "c835d2cd67910bec3d52ea1f858699866e7ba86c"
PORTABLE = "3efcfc7745d6d3b15f34c6063de82de441af20de8148115abfd0e3ef9921e296"
EXE = "472de9f5734bbf5ea6e522c1a68dd8caf2126a401f82f1fe05929f4d46f11db6"
SCHEMA = "pianino.uia-client-lifecycle.diagnostic.v1"
ARMS = ("idle", "unbound", "reuse-bound", "recreate-bound")
PHASES = ("before", "ready", "after-bind", "after-exit", "settled")
COUNT = 6
COUNTERS = ("handles", "gdi", "user_objects", "private_bytes", "working_set_bytes", "cpu_100ns")


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def identities(result, pid):
    return {name: node["runtime_id"] for name, node in tree(result, pid).items()}


def sessions_for(arm):
    seed = ["bind", "invoke", "snapshot", "quit"]
    expected = {"seed": seed}
    if arm == "reuse-bound":
        expected["reuse"] = ["bind", "snapshot"] * COUNT + ["quit"]
    elif arm in ("unbound", "recreate-bound"):
        for cycle in range(1, COUNT + 1):
            expected[f"client-{cycle}"] = (["bind", "snapshot"] if arm == "recreate-bound" else []) + ["quit"]
    return expected


def read_session(folder, session, expected, pid, hwnd):
    require(session["client_exit"] == 0 and session["client_startup"]["ready"] is True,
            "Client did not start and quit cleanly")
    raw = (folder / "accessibility-client-transcript.jsonl").read_bytes()
    require(len(raw) <= 8 * 1024 * 1024 and session["transcript"]["sha256"] == sha(raw)
            and session["transcript"]["bytes"] == len(raw), "Changed native transcript")
    lines = raw.splitlines(keepends=True)
    require(len(lines) == len(expected) + 1 and len(session["commands"]) == len(expected)
            and json.loads(lines[0])["ready"] is True, "Wrong native command inventory")
    snapshots = []
    for index, (line, row, op) in enumerate(zip(lines[1:], session["commands"], expected), 1):
        req = row["request"]
        reply = json.loads(line)
        require(row["ordinal"] == index and req["op"] == op and reply["ok"] is True
                and row["response_sha256"] == sha(line) and row["response_bytes"] == len(line),
                "Wrong native command receipt")
        if op == "bind":
            require(req == dict(op="bind", pid=pid, hwnd=hwnd), "Wrong native owner")
        elif op == "invoke":
            require(req.get("id") == "home.controls", "Unexpected product mutation")
        elif op == "snapshot":
            snapshots.append(identities(reply["result"], pid))
    return snapshots


def delta(a, b):
    return {key: b[key] - a[key] for key in COUNTERS}


def read_arm(folder, arm, round_number):
    e = json.loads((folder / "lifecycle.json").read_text(encoding="utf-8"))
    require(e["schema"] == SCHEMA and e["commit"] == COMMIT and e["exe_sha256"] == EXE
            and e["arm"] == arm and e["round"] == round_number and e["measurement_complete"] is True
            and e["diagnostic_only"] is True and e["full_T34_accepted"] is False
            and e["root_cause_proven"] is False and e["process_exit"] == 0, "Wrong diagnostic receipt")
    pid, hwnd = e["pid"], e["hwnd"]
    require(type(pid) is int and pid > 0 and type(hwnd) is int and hwnd > 0, "Wrong owned process")
    expected = sessions_for(arm)
    require(set(e["sessions"]) == set(expected), "Wrong client experiment arms")
    snapshots = []
    pids = []
    for name, ops in expected.items():
        session = e["sessions"][name]
        pids.append(session["client_startup"]["pid"])
        snapshots.extend(read_session(folder / name, session, ops, pid, hwnd))
    require(len(set(pids)) == len(pids) and all(p > 0 and p != pid for p in pids), "Client identity changed")
    require(snapshots and "controls.find" in snapshots[0] and all(x == snapshots[0] for x in snapshots),
            "Read-only stable tree changed runtime identities")
    rows = e["samples"]
    expected_rows = [(0, "seed-exit")] + [(cycle, phase) for cycle in range(1, COUNT+1)
                     for phase in PHASES] + [(COUNT, "final")]
    raw = (folder / "lifecycle-progress.jsonl").read_bytes()
    require(rows == [json.loads(line) for line in raw.splitlines()] and len(rows) == len(expected_rows),
            "Missing original process samples")
    for row, (cycle, phase) in zip(rows, expected_rows):
        require(row["cycle"] == cycle and row["phase"] == phase and row["pid"] == pid
                and row["hwnd"] == hwnd and row["owner_enabled"] is True and row["settings"] == 1
                and row["modal_count"] == 0 and all(type(row[k]) is int and row[k] >= 0 for k in COUNTERS),
                "Stable owned scene was changed")
        validate_detail(row)
        require(row["handle_types"]["status"] == "observed", "Missing numeric handle histogram")
    require(all(a["elapsed_ms"] <= b["elapsed_ms"] and a["cpu_100ns"] <= b["cpu_100ns"]
                for a,b in zip(rows, rows[1:])), "Nonmonotonic observations")
    # Compare measured phase deltas, not object identities or a relaxed T34 screen.
    key = str(e["type_calibration"]["types"]["Event"])
    def event(row):
        return row["handle_types"]["by_type"].get(key, 0)
    phases = []
    for i in range(COUNT):
        a,b,c,d,f = rows[1+i*5:6+i*5]
        phases.append(dict(cycle=i+1, ready=delta(a,b), bind=delta(b,c), exit=delta(c,d),
                           settled=delta(a,f), event_delta=[event(b)-event(a),event(c)-event(b),
                                                           event(d)-event(c),event(f)-event(a)]))
    return dict(arm=arm, round=round_number, pid=pid, client_count=len(pids),
                stable_nodes=len(snapshots[0]), commands=sum(len(x) for x in expected.values()),
                samples=len(rows), initial_handles=rows[0]["handles"], final_handles=rows[-1]["handles"],
                initial_events=event(rows[0]), final_events=event(rows[-1]),
                provider_created_delta=rows[-1]["providers"]["created"]-rows[0]["providers"]["created"],
                provider_dropped_delta=rows[-1]["providers"]["dropped"]-rows[0]["providers"]["dropped"],
                phases=phases, diagnostic_only=True, full_T34_accepted=False, root_cause_proven=False)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("portable", type=Path)
    args = p.parse_args()
    require(sha(args.portable.read_bytes()) == PORTABLE, "Wrong retained Portable")
    with ZipFile(args.portable) as z:
        require(z.testzip() is None and sha(z.read("Pianino_Studio.exe")) == EXE, "Wrong retained binary")
    results = [read_arm(args.root / f"round-{r}-{a}", a, r)
               for r in (1, 2) for a in ARMS]
    require(len({x["pid"] for x in results}) == len(results), "Reused Studio process")
    print(json.dumps(dict(schema=SCHEMA, commit=COMMIT, portable_sha256=PORTABLE, exe_sha256=EXE,
                          results=results, diagnostic_only=True, full_T34_accepted=False,
                          root_cause_proven=False), sort_keys=True))


if __name__ == "__main__":
    main()
