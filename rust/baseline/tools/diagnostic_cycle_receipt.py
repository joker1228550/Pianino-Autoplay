#!/usr/bin/env python3
"""Independent Linux/Windows reader for an exact fifty-cycle T34 diagnostic proof."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import statistics

def require(condition, message):
    if not condition:
        raise ValueError(message)

def digest(raw):
    return hashlib.sha256(raw).hexdigest()

def validate_detail(row):
    counters = row["providers"]
    require(set(counters) == {"created","dropped","disconnected","disconnect_failed","registry","retired","last_error"}
            and all(type(v) is int and 0 <= v <= 10_000_000 for k,v in counters.items() if k!="last_error")
            and type(counters["last_error"]) is int and -2**31 <= counters["last_error"] <= 0
            and (counters["disconnect_failed"] == 0) == (counters["last_error"] == 0)
            and counters["dropped"] <= counters["created"]
            and counters["disconnected"] + counters["disconnect_failed"] <= counters["created"]
            and counters["registry"] + counters["retired"] <= counters["created"]-counters["dropped"],
            "invalid owned provider lifetime counters")
    types = row["handle_types"]
    require(types["status"] in ("observed","unavailable","invalid-snapshot","bounded-refusal"),
            "unknown handle query status")
    if types["status"] == "observed":
        require(set(types)=={"status","count","by_type"}
                and 0 < types["count"] <= 16384
                and all(k.isdecimal() and 0<int(k)<=65535 and type(v) is int and v>0
                        for k,v in types["by_type"].items())
                and sum(types["by_type"].values()) == types["count"],
                "invalid bounded handle histogram")
    return counters


def verify(folder, commit, exe):
    root = Path(folder)
    e = json.loads((root / "cycles.json").read_text(encoding="utf-8"))
    require(re.fullmatch(r"[0-9a-f]{40}", commit) and e["commit"] == commit and
            e["cycle_schema"] == "pianino.diagnostic-cycles.v3" and e["passed"] is True,
            "wrong commit, schema or failed proof")
    require(e["process_exit"] == 0 and e["studio_exit_before_cleanup"] == 0 and e["client_exit"] == 0,
            "unclean process exit")
    require(e["exe_sha256"] == digest(Path(exe).read_bytes()) == e["process"]["image_sha256"],
            "owned executable bytes differ")
    cycles = e["cycles"]
    require(len(cycles) == 50, "cycle bound")
    sessions = (e, e["cycle_uia_second"])
    for session, directory in zip(sessions, (root, root / "cycle-uia-2")):
        commands = session["commands"]
        require(len(commands) < 256 and session["client_exit"] == 0, "UIA session bound or exit")
        raw = (directory / "accessibility-client-transcript.jsonl").read_bytes()
        require(digest(raw) == session["transcript"]["sha256"] and len(raw) == session["transcript"]["bytes"],
                "transcript digest differs")
        lines = raw.splitlines(keepends=True)
        require(len(lines) == len(commands)+1 and json.loads(lines[0])["ready"] is True,
                "UIA transcript count/bootstrap")
        for n, (command, line) in enumerate(zip(commands, lines[1:]), 1):
            require(command["ordinal"] == n and command["response_bytes"] == len(line) and
                    command["response_sha256"] == digest(line) and json.loads(line).get("ok") is True,
                    f"UIA response mismatch {n}")
    pid, owner = e["process"]["pid"], e["process"]["hwnd"]
    keys = ("private_bytes", "working_set_bytes", "handles", "gdi", "user_objects", "cpu_100ns")
    require(all(sum(c["label"].startswith("close_") for c in s["commands"]) == 25 for s in sessions),
            "exact close count per client missing")
    previous_cpu = e["baseline"]["cpu_100ns"]
    previous = validate_detail(e["baseline"])
    transitions = e["client_transition"]
    require(set(transitions)=={"before_exit","after_exit","after_new_client",
                              "before_final_exit","after_final_exit"},
            "missing actual client-lifetime observations")
    for row in transitions.values():
        validate_detail(row)
    for index, cycle in enumerate(cycles, 1):
        session_index = 0 if index <= 25 else 1
        commands = sessions[session_index]["commands"]
        require(cycle["session"] == session_index + 1 and 1 <= cycle["command"] <= len(commands),
                "wrong transcript session or ordinal")
        cmd = commands[cycle["command"]-1]
        require(cycle["index"] == index and cycle["pid"] == pid and cycle["owner"] == owner and
                cycle["panel"] not in (0, owner) and cycle["owner_enabled"] is True and
                cycle["panel_destroyed"] is True and cycle["command"] == cmd["ordinal"] and
                cycle["owner_guard_checked"] is (index % 10 == 0) and
                cycle["stale_close_checked"] is (index % 10 == 0) and
                cmd["label"] == f"close_{index}" and cmd["request"]["op"] == "invoke" and
                cmd["request"]["id"] == "114",
                f"wrong owner or close action {index}")
        require(all(type(cycle[k]) is int and cycle[k] >= 0 for k in keys)
                and cycle["private_bytes"] > 0 and cycle["close_ms"] >= 0 and
                cycle["cpu_100ns"] >= previous_cpu, f"invalid counters {index}")
        previous_cpu = cycle["cpu_100ns"]
        counts = validate_detail(cycle)
        require(all(counts[k]>=previous[k] for k in
                    ("created","dropped","disconnected","disconnect_failed")),
                "provider lifetime counter went backwards")
        previous=counts
        if index > 1:
            prior = commands[cmd["ordinal"]-6:cmd["ordinal"]-1]
            require([c["label"] for c in prior] == [f"owner_bind_{index}", f"find_{index}", f"query_{index}", f"open_{index}", f"panel_bind_{index}"]
                    and prior[0]["request"]["hwnd"] == owner and prior[4]["request"]["hwnd"] == cycle["panel"]
                    and prior[1]["request"]["id"] == "controls.find" and prior[2]["request"]["text"] == "диагностика отчёт",
                    f"reopen identity mismatch {index}")
    stable = cycles[3:]
    before = {k:statistics.median(c[k] for c in stable[:3]) for k in keys[:-1]}
    after = {k:statistics.median(c[k] for c in stable[-3:]) for k in keys[:-1]}
    growth = (after["private_bytes"]-before["private_bytes"])/before["private_bytes"]
    require(before == e["resources"]["baseline"] and after == e["resources"]["final"] and
            abs(growth-e["resources"]["private_growth"]) < 1e-12 and growth <= .10 and
            all(after[k] <= before[k] for k in ("handles","gdi","user_objects")),
            "recomputed settled resource limit failed")
    return dict(schema=e["cycle_schema"], commit=commit, passed=True, cycles=50, one_pid=True,
                owner_guard_checks=5, stale_close_checks=5,
                close_ms_max=max(c["close_ms"] for c in cycles), private_growth=growth,
                handle_medians_before={k:before[k] for k in ("handles","gdi","user_objects")},
                handle_medians_after={k:after[k] for k in ("handles","gdi","user_objects")},
                provider_lifetime=cycles[-1]["providers"],
                client_transition=transitions,
                physical_acceptance=False, full_t34=False)

if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder"); p.add_argument("commit"); p.add_argument("exe")
    a = p.parse_args()
    print(json.dumps(verify(a.folder,a.commit,a.exe), sort_keys=True))
