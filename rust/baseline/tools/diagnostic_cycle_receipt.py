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


def flush_work_summary(evidence):
    """Read exact native CI counters without changing the resource gate."""
    keys = {"idle", "deferred", "wake_only", "batch", "listener"}
    require(set(evidence) == {"before", "after"}, "missing flush work observations")
    before, after = evidence["before"], evidence["after"]
    for sample in (before, after):
        require(set(sample) == keys and all(type(v) is int and 0 <= v < 2**63
                for v in sample.values()), "invalid native flush counters")
        require(sample["listener"] <= sample["batch"], "listener queried outside a batch")
    delta = {k: after[k] - before[k] for k in sorted(keys)}
    require(all(v >= 0 for v in delta.values()), "native flush counter went backwards")
    require(delta["idle"] > 0 and delta["batch"] > 0 and delta["listener"] > 0,
            "idle and active native paths were not both observed")
    require(delta["listener"] <= delta["batch"], "extra native listener queries")
    return dict(before=before, after=after, delta=delta,
                diagnostic_only=True, resource_gate_unchanged=True)


def wake_work_summary(evidence):
    keys = {"posted", "coalesced", "consumed", "failed", "outstanding"}
    require(set(evidence) == {"before", "after"}, "missing owned wake accounting")
    before, after = evidence["before"], evidence["after"]
    for row in (before, after):
        require(set(row) == keys and all(type(v) is int and 0 <= v < 2**63 for v in row.values())
                and row["outstanding"] in (0, 1)
                and row["posted"] - row["consumed"] == row["outstanding"],
                "more than one outstanding wake or invalid accounting")
    delta = {k: after[k] - before[k] for k in sorted(keys - {"outstanding"})}
    require(all(v >= 0 for v in delta.values()) and delta["posted"] > 0
            and delta["consumed"] > 0 and delta["failed"] == 0,
            "owned wake did not complete without posting failure")
    return dict(before=before, after=after, delta=delta,
                coalescing_observed=delta["coalesced"] > 0,
                resource_gate_unchanged=True)


def screen_summary(cycles, resources):
    """Recompute the existing screen, including its actual failed flags."""
    keys = ("private_bytes", "working_set_bytes", "handles", "gdi", "user_objects")
    require(len(cycles)>=9, "missing settled resource samples")
    stable=cycles[3:]
    before={k:statistics.median(c[k] for c in stable[:3]) for k in keys}
    after={k:statistics.median(c[k] for c in stable[-3:]) for k in keys}
    require(before["private_bytes"]>0, "invalid private memory baseline")
    growth=(after["private_bytes"]-before["private_bytes"])/before["private_bytes"]
    handle_pass=all(after[k]<=before[k] for k in ("handles","gdi","user_objects"))
    expected=dict(warmup_cycles=3, baseline=before, final=after, private_growth=growth,
                  private_growth_within_10_percent=growth<=.10,
                  handle_medians_not_increased=handle_pass,
                  measured_process_cpu_seconds=(cycles[-1]["cpu_100ns"]-cycles[0]["cpu_100ns"])/10_000_000)
    require(resources==expected, "recomputed resource receipt differs")
    return expected, growth<=.10 and handle_pass


def histogram_delta(before, after):
    a,b=before["handle_types"],after["handle_types"]
    if a["status"]!="observed" or b["status"]!="observed":
        return None
    a,b=a["by_type"],b["by_type"]
    return {k:b.get(k,0)-a.get(k,0) for k in sorted(set(a)|set(b),key=int)
            if a.get(k,0)!=b.get(k,0)}


def diagnose_growth(cycles, transitions):
    stable=cycles[3:]
    delta=histogram_delta(stable[0],stable[-1])
    changes=[(a,b) for a,b in zip(stable,stable[1:]) if
             any(a[k]!=b[k] for k in ("handles","gdi","user_objects"))]
    # Never turn numeric NT type indices into object names or claim that
    # an OS provider or application component is the cause.
    return dict(settled_handle_type_delta=delta, changed_cycle_pairs=len(changes),
                handle_increase_pairs=sum(b["handles"]>a["handles"] for a,b in changes),
                handle_decrease_pairs=sum(b["handles"]<a["handles"] for a,b in changes),
                largest_handle_increase=max((b["handles"]-a["handles"] for a,b in changes),default=0),
                live_providers_at_last=cycles[-1]["providers"]["created"]-cycles[-1]["providers"]["dropped"],
                registry_at_last=cycles[-1]["providers"]["registry"],
                retired_at_last=cycles[-1]["providers"]["retired"],
                provider_disconnect_failures=cycles[-1]["providers"]["disconnect_failed"],
                client_exit_type_delta=histogram_delta(transitions["before_final_exit"],transitions["after_final_exit"]),
                root_cause_proven=False)


def verify(folder, commit, exe, *, steady=False, diagnose=False):
    root = Path(folder)
    count = 1000 if steady else 50
    schema = "pianino.diagnostic-cycles.steady.v1" if steady else "pianino.diagnostic-cycles.v3"
    e = json.loads((root / "cycles.json").read_text(encoding="utf-8"))
    require(re.fullmatch(r"[0-9a-f]{40}", commit) and e["commit"] == commit and
            e["cycle_schema"] == schema and e["requested_cycles"] == count
            and type(e["passed"]) is bool,
            "wrong commit, schema or proof status")
    require(e["process_exit"] == 0 and e["studio_exit_before_cleanup"] == 0 and e["client_exit"] == 0,
            "unclean process exit")
    require(e["exe_sha256"] == digest(Path(exe).read_bytes()) == e["process"]["image_sha256"],
            "owned executable bytes differ")
    cycles = e["cycles"]
    require(len(cycles) == count, "cycle bound")
    progress = root / "cycle-progress.jsonl"
    require(progress.is_file() and not progress.is_symlink()
            and 0 < progress.stat().st_size <= 8*1024*1024,
            "bounded independently retained cycle progress")
    require([json.loads(line) for line in progress.read_bytes().splitlines()] == cycles,
            "cycle progress and final report differ")
    if steady:
        require("cycle_uia_second" not in e, "steady scenario restarted its UIA client")
    sessions = (e,) if steady else (e, e["cycle_uia_second"])
    directories = (root,) if steady else (root, root / "cycle-uia-2")
    for session, directory in zip(sessions, directories):
        commands = session["commands"]
        require(len(commands) < (8192 if steady else 256) and session["client_exit"] == 0,
                "UIA session bound or exit")
        require(type(session["client_startup"]["pid"]) is int and session["client_startup"]["pid"] > 0,
                "missing actual UIA client identity")
        transcript = directory / "accessibility-client-transcript.jsonl"
        require(transcript.is_file() and not transcript.is_symlink()
                and 0 < transcript.stat().st_size <= 32*1024*1024, "bounded actual transcript")
        raw = transcript.read_bytes()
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
    require(all(sum(c["label"].startswith("close_") for c in s["commands"]) ==
                (count if steady else 25) for s in sessions),
            "exact close count per client missing")
    require(len({s["client_startup"]["pid"] for s in sessions})==len(sessions),
            "UIA client PID reused")
    previous_cpu = e["baseline"]["cpu_100ns"]
    previous = validate_detail(e["baseline"])
    transitions = e["client_transition"]
    wanted={"before_final_exit","after_final_exit"}
    if not steady:
        wanted.update(("before_exit","after_exit","after_new_client"))
    require(set(transitions)==wanted, "missing actual client-lifetime observations")
    for row in transitions.values():
        validate_detail(row)
    elapsed = -1
    for index, cycle in enumerate(cycles, 1):
        session_index = 0 if steady or index <= 25 else 1
        commands = sessions[session_index]["commands"]
        require(cycle["session"] == session_index + 1 and 1 <= cycle["command"] <= len(commands)
                and cycle["client_pid"] == sessions[session_index]["client_startup"]["pid"]
                and type(cycle["elapsed_ms"]) is int and cycle["elapsed_ms"] > elapsed,
                "wrong transcript session, actual client or elapsed time")
        elapsed = cycle["elapsed_ms"]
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
    resources, passed=screen_summary(cycles,e["resources"])
    flush_work=flush_work_summary(e["flush_work"])
    require(e["passed"] is passed,"reported status contradicts strict resource screen")
    if not passed:
        require(e.get("error")=="ValueError: T34 short repeated-close resource screen exceeded limits",
                "not a completed strict resource refusal")
    before,after=resources["baseline"],resources["final"]
    result=dict(schema=e["cycle_schema"], commit=commit, passed=passed, cycles=count, one_pid=True,
                one_uia_client=steady, actual_elapsed_ms=elapsed,
                owner_guard_checks=count//10, stale_close_checks=count//10,
                close_ms_max=max(c["close_ms"] for c in cycles), private_growth=resources["private_growth"],
                handle_medians_before={k:before[k] for k in ("handles","gdi","user_objects")},
                handle_medians_after={k:after[k] for k in ("handles","gdi","user_objects")},
                provider_lifetime=cycles[-1]["providers"], client_transition=transitions,
                flush_work=flush_work,
                physical_acceptance=False, full_t34=False)
    if "wake_work" in e:
        result["wake_work"] = wake_work_summary(e["wake_work"])
    if diagnose:
        result["diagnosis"]=diagnose_growth(cycles,transitions)
        result["strict_screen_passed"]=passed
        result["diagnostic_only"]=True
    else:
        require(passed,"recomputed settled resource limit failed")
    return result


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder"); p.add_argument("commit"); p.add_argument("exe")
    p.add_argument("--steady", action="store_true")
    p.add_argument("--diagnose", action="store_true", help="read actual complete failed screen without accepting it")
    a = p.parse_args()
    print(json.dumps(verify(a.folder,a.commit,a.exe,steady=a.steady,diagnose=a.diagnose), sort_keys=True))
