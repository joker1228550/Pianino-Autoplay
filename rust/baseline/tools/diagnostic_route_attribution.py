#!/usr/bin/env python3
"""Independent readback of matched owned-window resource observations.

Three real routes differ only in ordinary input / custom UIA / native child
UIA usage. This localizes correlations; it does not accept T24/T34, declare
a leak fixed, identify foreign handles or replace the original strict screens.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re

from diagnostic_cycle_receipt import require, validate_detail, screen_summary, histogram_delta

SCHEMA = "pianino.diagnostic-route-attribution.v1"
ARMS = ("native", "main-uia", "full-uia")
ISOLATION_ARMS = ("native", "bind-native", "search-uia", "invoke-uia",
                  "main-uia-reuse", "main-uia")
CHILD_ARMS = ("native", "main-uia", "child-bind-only", "full-uia")
ALL_ARMS = tuple(dict.fromkeys(ARMS + ISOLATION_ARMS + CHILD_ARMS + ("main-uia-watch",)))
KNOWN_TYPES = ("Event", "Mutant", "Semaphore", "Timer", "Section",
               "IoCompletion", "Job", "Process", "Thread", "File")


def route_plan(arm):
    require(arm in ALL_ARMS, "Unknown owned route")
    # Watch uses the exact reuse route, with one explicit subscription.
    if arm == "main-uia-watch":
        arm = "main-uia-reuse"
    return dict(client=arm != "native",
                home_uia=arm in ("main-uia", "full-uia", "main-uia-reuse", "child-bind-only"),
                rebind=arm not in ("native", "main-uia-reuse"),
                search=arm in ("search-uia", "main-uia", "full-uia", "main-uia-reuse", "child-bind-only"),
                invoke=arm in ("invoke-uia", "main-uia", "full-uia", "main-uia-reuse", "child-bind-only"),
                child_bind=arm in ("child-bind-only", "full-uia"),
                child=arm == "full-uia")


def calibrated_types(report):
    require(type(report) is dict and set(report) == {"status", "types"}
            and report["status"] == "observed"
            and type(report["types"]) is dict
            and set(report["types"]) == set(KNOWN_TYPES),
            "Incomplete known-handle calibration")
    values = list(report["types"].values())
    require(all(type(v) is int and 0 < v <= 65535 for v in values)
            and len(set(values)) == len(values), "Ambiguous handle calibration")
    return report["types"]


def named_delta(delta, calibration):
    if delta is None:
        return None
    names = {str(v): k for k, v in calibrated_types(calibration).items()}
    return {names.get(key, "unclassified-" + key): value
            for key, value in delta.items()}
PHASES = ("before", "search", "opened", "bound", "closed", "settled")
COUNT = 50
KEYS = ("private_bytes", "working_set_bytes", "handles", "gdi", "user_objects", "cpu_100ns")
QUERY = "диагностика отчёт"


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def read(path, limit):
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= limit,
            "missing or unbounded route evidence")
    return path.read_bytes()


def check_phases(rows, pid, owner):
    require(type(pid) is int and pid > 0 and type(owner) is int and owner > 0,
            "invalid owner identity")
    require(len(rows) == COUNT * len(PHASES), "incomplete matched route")
    groups = []
    previous_time = previous_cpu = -1
    previous_providers = None
    fields = set(KEYS) | {"cycle", "phase", "pid", "owner", "panel", "owner_enabled",
                           "panel_exists", "elapsed_ms", "providers", "handle_types"}
    for index in range(1, COUNT + 1):
        group = rows[(index-1)*len(PHASES):index*len(PHASES)]
        panel = group[2]["panel"]
        require(type(panel) is int and panel > 0 and panel != owner, "wrong modal HWND")
        for j, (phase, row) in enumerate(zip(PHASES, group)):
            require(set(row) == fields and row["cycle"] == index and row["phase"] == phase
                    and row["pid"] == pid and row["owner"] == owner
                    and row["panel"] == (0 if j < 2 else panel)
                    and row["panel_exists"] is (j in (2, 3))
                    and row["owner_enabled"] is (j not in (2, 3)),
                    "wrong native modal identity or state")
            require(all(type(row[k]) is int and row[k] >= 0 for k in KEYS)
                    and row["private_bytes"] > 0 and row["handles"] > 0
                    and type(row["elapsed_ms"]) is int and row["elapsed_ms"] >= previous_time
                    and row["cpu_100ns"] >= previous_cpu, "invalid resource counter")
            counters = validate_detail(row)
            if previous_providers is not None:
                require(all(counters[k] >= previous_providers[k] for k in
                            ("created", "dropped", "disconnected", "disconnect_failed")),
                        "provider lifetime went backwards")
            previous_providers = counters
            previous_time, previous_cpu = row["elapsed_ms"], row["cpu_100ns"]
        groups.append(group)
    return groups


def transcript(folder, report, arm, pid, owner, groups):
    plan = route_plan(arm)
    if not plan["client"]:
        require("uia" not in report, "native-only arm created an owned UIA client")
        return
    session = report["uia"]
    commands = session["commands"]
    require(session["client_exit"] == 0 and type(session["client_startup"]["pid"]) is int
            and session["client_startup"]["pid"] > 0, "unconfirmed UIA client")
    raw = read(folder / "accessibility-client-transcript.jsonl", 32*1024*1024)
    require(len(raw) == session["transcript"]["bytes"]
            and digest(raw) == session["transcript"]["sha256"], "changed UIA transcript")
    lines = raw.splitlines(keepends=True)
    expected = [("home-bind", "bind", {"hwnd": owner, "pid": pid})]
    if plan["home_uia"]:
        expected.append(("home-controls", "invoke", {"id": "home.controls"}))
    if arm == "main-uia-watch":
        expected.append(("subscribe", "watch-values-and-names", {}))
    for index, group in enumerate(groups, 1):
        if plan["rebind"]:
            expected.append((f"bind-{index}", "bind", {"hwnd": owner, "pid": pid}))
        if plan["search"]:
            expected += [(f"find-{index}", "invoke", {"id": "controls.find"}),
                         (f"query-{index}", "set-value", {"id": "controls.find", "text": QUERY})]
        if plan["invoke"]:
            expected.append((f"open-{index}", "invoke", {"id": "controls.open-diagnostics"}))
        if plan["child_bind"]:
            expected.append((f"panel-{index}", "bind-native-settings",
                             {"hwnd": group[2]["panel"], "pid": pid}))
        if plan["child"]:
            expected.append((f"close-{index}", "invoke", {"id": "114"}))
    if arm == "main-uia-watch":
        expected += [("observed-events", "events", {}), ("unsubscribe", "unwatch", {})]
    expected.append(("client_quit", "quit", {}))
    require(len(commands) == len(expected) and len(lines) == len(commands)+1
            and json.loads(lines[0])["ready"] is True, "incomplete route transcript")
    for ordinal, (command, wanted, line) in enumerate(zip(commands, expected, lines[1:]), 1):
        label, op, fields = wanted
        require(command["ordinal"] == ordinal and command["label"] == label
                and command["request"]["op"] == op
                and all(command["request"].get(k) == v for k, v in fields.items())
                and command["response_bytes"] == len(line)
                and command["response_sha256"] == digest(line)
                and json.loads(line).get("ok") is True,
                "changed actual UIA action or result")


def summarize(groups, resources):
    settled = [g[-1] for g in groups]
    exact, strict = screen_summary(settled, resources)
    stable = groups[3:]
    import statistics
    changes = []
    for i, (a, b) in enumerate(zip(PHASES, PHASES[1:])):
        diffs = [g[i+1]["handles"] - g[i]["handles"] for g in stable]
        changes.append(dict(transition=a+" -> "+b, median=statistics.median(diffs),
                            minimum=min(diffs), maximum=max(diffs),
                            positive=sum(d>0 for d in diffs), negative=sum(d<0 for d in diffs)))
    return dict(resources=exact, strict_screen_passed=strict,
                settled_handle_type_delta=histogram_delta(stable[0][-1], stable[-1][-1]),
                provider_lifetime=settled[-1]["providers"], phase_handle_changes=changes,
                root_cause_proven=False, full_T24_accepted=False, full_T34_accepted=False)


def verify(folder, commit, exe, arm, round_index):
    folder = Path(folder)
    raw = read(folder / "route.json", 4*1024*1024)
    report = json.loads(raw)
    require(re.fullmatch(r"[0-9a-f]{40}", commit) and report["commit"] == commit
            and report["route_schema"] == SCHEMA and report["arm"] == arm
            and report["round"] == round_index and report["measurement_complete"] is True
            and report["passed"] is False and report["process_exit"] == 0
            and report["diagnostic_only"] is True and report["full_T34_accepted"] is False
            and report["full_T24_accepted"] is False, "invalid diagnostic-only route receipt")
    process = report["process"]
    require(report["exe_sha256"] == digest(Path(exe).read_bytes()) == process["image_sha256"],
            "wrong actual executable")
    pid, owner = process["pid"], process["hwnd"]
    rows = report["phases"]
    raw_rows = read(folder / "route-progress.jsonl", 4*1024*1024)
    require([json.loads(line) for line in raw_rows.splitlines()] == rows,
            "changed retained route samples")
    groups = check_phases(rows, pid, owner)
    transcript(folder, report, arm, pid, owner, groups)
    result = summarize(groups, report["resources"])
    if "type_calibration" in report:
        result["type_calibration"] = calibrated_types(report["type_calibration"])
        result["calibrated_handle_delta"] = named_delta(
            result["settled_handle_type_delta"], report["type_calibration"])
        event_type = str(result["type_calibration"]["Event"])
        import statistics
        phase_events = []
        for i, (a, b) in enumerate(zip(PHASES, PHASES[1:])):
            changes = []
            for group in groups[3:]:
                delta = histogram_delta(group[i], group[i+1])
                require(delta is not None, "Missing calibrated phase histogram")
                changes.append(delta.get(event_type, 0))
            phase_events.append(dict(transition=a+" -> "+b,
                median=statistics.median(changes), minimum=min(changes),
                maximum=max(changes), positive=sum(v>0 for v in changes),
                negative=sum(v<0 for v in changes)))
        result["calibrated_event_phase_changes"] = phase_events
    require(report["strict_screen_passed"] is result["strict_screen_passed"],
            "strict screen status changed")
    return dict(arm=arm, round=round_index, pid=pid, owner=owner,
                cycles=COUNT, report_sha256=digest(raw), **result)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("commit")
    p.add_argument("exe", type=Path)
    modes = p.add_mutually_exclusive_group()
    modes.add_argument("--isolation", action="store_true")
    modes.add_argument("--child-isolation", action="store_true")
    args = p.parse_args()
    results = []
    arms = CHILD_ARMS if args.child_isolation else (ISOLATION_ARMS if args.isolation else ARMS)
    for round_index in (1, 2):
        order = arms if round_index == 1 else tuple(reversed(arms))
        for arm in order:
            results.append(verify(args.folder / f"round-{round_index}-{arm}" / "diagnostic-export",
                                  args.commit, args.exe, arm, round_index))
    require(len({r["pid"] for r in results}) == len(results), "reused process identity")
    if args.isolation or args.child_isolation:
        require(all("type_calibration" in r and r["calibrated_handle_delta"] is not None
                    for r in results), "Missing calibrated native handle evidence")
        require(all(r["type_calibration"] == results[0]["type_calibration"] for r in results),
                "Calibration differed on the same runner")
    comparisons = []
    if args.child_isolation:
        for round_index in (1, 2):
            by_arm = {r["arm"]: r for r in results if r["round"] == round_index}
            for left, right in (("native", "main-uia"), ("main-uia", "child-bind-only"),
                                ("child-bind-only", "full-uia")):
                a, b = by_arm[left], by_arm[right]
                before = a["calibrated_handle_delta"].get("Event", 0)
                after = b["calibrated_handle_delta"].get("Event", 0)
                comparisons.append(dict(round=round_index, control=left, candidate=right,
                    settled_event_delta_control=before, settled_event_delta_candidate=after,
                    difference=after-before,
                    interpretation="observed association only"))
    print(json.dumps(dict(schema=SCHEMA, commit=args.commit, results=results,
                          comparisons=comparisons, diagnostic_only=True, root_cause_proven=False,
                          full_T24_accepted=False, full_T34_accepted=False), sort_keys=True))


if __name__ == "__main__":
    main()
