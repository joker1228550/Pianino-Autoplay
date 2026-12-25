"""Detached reader for actual htrace bytes. Completion never accepts T34."""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import sys

from binding import (EXE_SHA, PRODUCT, RUN, harness_binding, require, retained_binding, sha, source_binding)
from protocol import MAX_LOG_BYTES, MAX_PHASE_BYTES, parse_frame, require_helper_trace
from stage_client import render_sources, source_receipt

PHASES = ("warmup_3", "baseline_6", "before_client_exit", "after_client_exit",
          "new_client_ready", "owner_rebound", "panel_rebound", "settled_26",
          "settled_50", "after_final_exit")
HELPER_PHASES = ("attached", "helper_baseline", "helper_open", "helper_closed", "detach")


def raw_file(root, name, limit):
    name = PurePosixPath(name)
    require(not name.is_absolute() and ".." not in name.parts and ":" not in str(name)
            and "\\" not in str(name), "unsafe diagnostic file reference")
    path = Path(root).joinpath(*name.parts)
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= limit,
            "missing or unbounded diagnostic file: " + str(name))
    return path.read_bytes()


def read_json(root, name, limit=32 * 1024 * 1024):
    return json.loads(raw_file(root, name, limit))


def frames(folder, pid, image, phases):
    data = read_json(folder, "frames.json")
    require(data["schema"] == "pianino.htrace-frames.v2" and data["pid"] == pid
            and data["image_sha256"] == image and data["detached"] is True
            and data["root_cause_proven"] is False and data["strict_gate_unchanged"] is True,
            "incomplete or wrong debugger target")
    require(len(data["frames"]) == len(phases), "debugger phase count")
    all_raw = raw_file(folder, "cdb.stdout.raw", MAX_LOG_BYTES)
    require(set(data["logs"]) == {"cdb.stdout.raw", "cdb.log", "initial.cdb"}, "debugger log inventory")
    for name, expected in data["logs"].items():
        raw = raw_file(folder, name, MAX_LOG_BYTES)
        require(expected == {"bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()},
                "debugger complete log differs")
    results = []
    position = 0
    for ordinal, (phase, frame) in enumerate(zip(phases, data["frames"]), 1):
        name = f"{ordinal:02d}-{phase}.raw"
        require(frame["file"] == name, "debugger raw phase identity")
        raw = raw_file(folder, name, MAX_PHASE_BYTES)
        found = all_raw.find(raw, position)
        require(found >= position, "phase is not in actual ordered CDB stdout")
        position = found + len(raw)
        observed = parse_frame(raw, data["nonce"], ordinal, phase, pid)
        require(frame == dict(observed, file=name), "reparsed debugger frame differs")
        results.append(observed)
    return results


def expected_labels(replaced):
    sessions = [["home_bind", "home_controls", "search", "query", "search_snapshot",
                 "open", "diagnostics_bind"]]
    for index in range(1, 51):
        if index == 26 and replaced:
            sessions[-1].append("client_quit")
            sessions.append([])
        if index > 1:
            sessions[-1].extend(f"{label}_{index}" for label in
                                ("owner_bind", "find", "query", "open", "panel_bind"))
        sessions[-1].append(f"close_{index}")
    sessions[-1].append("client_quit")
    return sessions


def transcript(root, evidence, expected, bound, repo):
    generated = render_sources(Path(repo) / "rust/baseline/tools")
    require(evidence["stage_client"] == source_receipt(generated), "diagnostic client source receipt differs")
    for name, raw in generated.items():
        require(raw_file(root, "stage-client-source/" + name, 128 * 1024) == raw,
                "actual generated diagnostic client differs")
    commands = evidence["commands"]
    require(len(commands) < bound and [row["label"] for row in commands] == expected
            and evidence["client_exit"] == 0, "actual UIA request sequence or exit differs")
    raw = raw_file(root, "accessibility-client-transcript.jsonl", 32 * 1024 * 1024)
    require(evidence["transcript"]["bytes"] == len(raw)
            and evidence["transcript"]["sha256"] == hashlib.sha256(raw).hexdigest(),
            "actual UIA transcript changed")
    lines = raw.splitlines(keepends=True)
    require(len(lines) == len(commands) + 1 and json.loads(lines[0])["ready"] is True,
            "UIA bootstrap or response count")
    for index, (row, line) in enumerate(zip(commands, lines[1:]), 1):
        require(row["ordinal"] == index and row["response_bytes"] == len(line)
                and row["response_sha256"] == hashlib.sha256(line).hexdigest()
                and json.loads(line).get("ok") is True, "actual UIA response binding differs")
    return len(commands)


def verify_arm(folder, arm, proof_commit, repo, *, phases=PHASES):
    sys.path.insert(0, str(Path(repo) / "rust/baseline/tools"))
    from diagnostic_cycle_receipt import validate_detail, screen_summary
    from diagnostic_export_receipt import sources

    data = read_json(folder, "htrace-arm.json")
    require(data["trace_schema"] == "pianino.t34-htrace-arm.v2"
            and data["trace_status"] == "complete" and data["arm"] == arm
            and data["commit"] == PRODUCT and data["proof_commit"] == proof_commit
            and data["exe_sha256"] == EXE_SHA == data["process"]["image_sha256"]
            and data["diagnostic_only"] is True and data["root_cause_proven"] is False
            and data["full_T34_accepted"] is False and data["normal_detach"] is True
            and data["process_exit"] == data["studio_exit_before_cleanup"] == 0
            and data["cleanup_errors"] == [] and data["original_strict_run"] == RUN,
            "arm is incomplete or claims product acceptance")
    pid, owner = data["process"]["pid"], data["process"]["hwnd"]
    require(type(pid) is int and pid > 0 and type(owner) is int and owner > 0, "arm ownership identity")
    require([row["file"] for row in data["source_files"]] == list(sources()), "base proof source set differs")
    for item in data["source_files"]:
        content = raw_file(repo, item["file"], 16 * 1024 * 1024)
        require(item["sha256"] == hashlib.sha256(content).hexdigest()
                and item["bytes"] == len(content), "base proof source identity differs")
    cycles = data["cycles"]
    require(len(cycles) == 50, "exact cycle count")
    progress = raw_file(folder, "cycle-progress.jsonl", 8 * 1024 * 1024)
    require([json.loads(line) for line in progress.splitlines()] == cycles, "raw progress differs")
    replaced = arm == "replace"
    sessions = [(data, folder)]
    if replaced:
        sessions.append((data["second_client"], Path(folder) / "second-client"))
    else:
        require("second_client" not in data, "matched control replaced its client")
    require(data["client_pids"] == [item["client_startup"]["pid"] for item, _ in sessions]
            and len(set(data["client_pids"])) == len(sessions), "actual client PID changed or reused")
    responses = sum(transcript(path, item, labels, 256 if replaced else 8192, repo)
                    for (item, path), labels in zip(sessions, expected_labels(replaced)))
    all_commands = {row["label"]: row for item, _ in sessions for row in item["commands"]
                    if row["label"] != "client_quit"}
    elapsed, cpu = -1, -1
    for index, cycle in enumerate(cycles, 1):
        wanted_client = data["client_pids"][1 if replaced and index >= 26 else 0]
        require(cycle["index"] == index and cycle["pid"] == pid and cycle["owner"] == owner
                and cycle["panel"] not in (0, owner) and cycle["owner_enabled"] is True
                and cycle["panel_destroyed"] is True and cycle["guarded"] is (index % 10 == 0)
                and cycle["client_pid"] == wanted_client
                and cycle["elapsed_ms"] > elapsed and cycle["cpu_100ns"] >= cpu,
                "actual cycle identity or clock differs")
        elapsed, cpu = cycle["elapsed_ms"], cycle["cpu_100ns"]
        validate_detail(cycle)
        close = all_commands[f"close_{index}"]["request"]
        require(close["op"] == "invoke" and close["id"] == "114", "ordinary close command differs")
        if index > 1:
            first = all_commands[f"owner_bind_{index}"]["request"]
            last = all_commands[f"panel_bind_{index}"]["request"]
            require(first["op"] == "bind" and first["pid"] == pid and first["hwnd"] == owner
                    and last["op"] == "bind-native-settings" and last["pid"] == pid
                    and last["hwnd"] == cycle["panel"], "ordinary reopen ownership differs")
    trace = frames(Path(folder) / "debugger", pid, EXE_SHA, ("attached",) + tuple(phases) + ("detach",))
    require([row["phase"] for row in data["checkpoints"]] == list(phases), "checkpoint sequence differs")
    for checkpoint, frame in zip(data["checkpoints"], trace[1:-1]):
        require(checkpoint["pid"] == pid and checkpoint["frame"] == f'{frame["ordinal"]:02d}-{frame["phase"]}.raw'
                and checkpoint["frame_sha256"] == frame["sha256"], "checkpoint trace binding differs")
        validate_detail(checkpoint["before"])
        validate_detail(checkpoint["after"])
    resources, screen_passed = screen_summary(cycles, data["resources"])
    transition = data["transition"]
    require(transition["replaced"] is replaced and 0 <= transition["exit_ms"] <= 11000
            and 0 <= transition["ready_ms"] <= 46000, "matched transition bound")
    return {"arm": arm, "pid": pid, "client_pids": data["client_pids"], "cycles": 50,
            "uia_responses": responses, "trace_frames": len(trace),
            "transition": transition, "resources": resources,
            "instrumented_screen_passed": screen_passed, "root_cause_proven": False,
            "phase_trace_records": {row["phase"]: len(row["records"]) for row in trace}}


def verify(output, retained, repo, proof_commit):
    root = Path(output)
    result = read_json(root, "result.json")
    require(result["schema"] == "pianino.t34-htrace.v2" and result["status"] == "complete",
            "diagnostic unavailable, incomplete or failed")
    require(result["product_commit"] == PRODUCT and result["proof_commit"] == proof_commit
            and result["diagnostic_only"] is True and result["strict_gate_unchanged"] is True
            and all(result[key] is False for key in ("root_cause_proven", "full_T34_accepted",
                    "build_performed", "installation_performed")), "diagnostic acceptance flags differ")
    require(result["retained"] == retained_binding(retained)
            and result["source"] == source_binding(repo), "retained or baseline source differs")
    require(result["harness_manifest"] == harness_binding(repo), "diagnostic source closure differs")
    require(result["harness_files"] == {p.name: sha(p) for p in sorted(Path(__file__).parent.glob("*.py"))},
            "diagnostic harness bytes differ")
    debugger = read_json(root, "debugger-availability.json")
    require(debugger == result["debugger"] and debugger["status"] == "available"
            and debugger["binaries_executed"] is True and debugger["installation_performed"] is False
            and re.fullmatch(r"[0-9a-f]{64}", debugger["sha256"]), "debugger not actually available")
    helper = read_json(root, "helper-result.json")
    require(helper == result["helper"] and helper["status"] == "complete"
            and helper["clean_exit"] == 0 and helper["normal_detach"] is True
            and helper["open_stack_observed"] is True and helper["close_stack_observed"] is True,
            "synthetic debugger protocol failed")
    helper_frames = frames(root / "helper-debugger", helper["pid"], helper["image_sha256"], HELPER_PHASES)
    require_helper_trace(helper_frames[2], helper_frames[3], helper["handle"])
    raw = raw_file(root / "helper", "transcript.jsonl", 64 * 1024)
    messages = [json.loads(line) for line in raw.splitlines()]
    require(len(messages) == 7 and messages[0]["pid"] == helper["pid"]
            and messages[0]["ready"] is True and messages[2]["handle"] == helper["handle"]
            and all(row.get("ok") is True and row["ordinal"] == index
                    for index, row in enumerate(messages[1:], 1)), "actual helper transcript differs")
    require([arm["arm"] for arm in result["arms"]] == ["replace", "reuse"], "matched arm set differs")
    arms = []
    for item in result["arms"]:
        name = item["arm"]
        require(item["status"] == "complete" and item["file"] == f"{name}/diagnostic-export/htrace-arm.json"
                and item["sha256"] == hashlib.sha256(raw_file(root, item["file"], 32 * 1024 * 1024)).hexdigest(),
                "arm result binding differs")
        arms.append(verify_arm(root / name / "diagnostic-export", name, proof_commit, repo))
    require(arms[0]["pid"] != arms[1]["pid"], "matched arms reused Studio PID")
    require(all(arms[0]["transition"][key] == arms[1]["transition"][key]
                for key in ("exit_ms", "ready_ms")), "control idle timing differs from actual replacement")
    return {"schema": "pianino.t34-htrace.readback.v2", "status": "complete",
            "product_commit": PRODUCT, "proof_commit": proof_commit,
            "arms": arms, "root_cause_proven": False, "full_T34_accepted": False,
            "original_strict_run": RUN, "strict_gate_unchanged": True,
            "diagnostic_only": True}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("output", "retained", "repo", "proof_commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    print(json.dumps(verify(args.output, args.retained, args.repo, args.proof_commit), sort_keys=True))
