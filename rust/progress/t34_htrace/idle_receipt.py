"""Detached verification of the single resource-only idle counterfactual."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import sys

from binding import PRODUCT, RUN, harness_binding, require, retained_binding, sha, source_binding
from idle import summarize_idle, valid_anchor, validate_resources, validate_window
from idle_capture import FILETIME_UNIX_OFFSET_100NS, IDLE_PHASES
from protocol import require_helper_trace
from receipt import HELPER_PHASES, frames, raw_file, read_json, verify_arm


def times(before, after):
    valid_anchor(before)
    valid_anchor(after)
    require(before["monotonic_ns"] <= after["monotonic_ns"], "diagnostic clock order differs")
    return before["monotonic_ns"], after["monotonic_ns"]


def verify_creation(record, pid):
    require(type(record["pid"]) is int and record["pid"] == pid
            and type(record["created_filetime_100ns"]) is int
            and FILETIME_UNIX_OFFSET_100NS <= record["created_filetime_100ns"] < 2**64
            and type(record["created_utc_unix_ns"]) is int
            and record["created_utc_unix_ns"] ==
                (record["created_filetime_100ns"] - FILETIME_UNIX_OFFSET_100NS) * 100,
            "actual creation FILETIME differs")
    valid_anchor(record["observed_at"])
    require(record["created_utc_unix_ns"] <= record["observed_at"]["utc_unix_ns"],
            "process creation follows its actual clock observation")


def verify_idle(data, repo):
    sys.path.insert(0, str(Path(repo) / "rust/baseline/tools"))
    from diagnostic_cycle_receipt import validate_detail

    require(data["idle_schema"] == "pianino.t34-idle-arm.v1"
            and data["comparative_performance_accepted"] is False
            and data["same_vm_match_to_prior_run"] is False, "idle experiment identity differs")
    idle = data["idle"]
    require(idle["status"] == "complete" and idle["pid"] == data["process"]["pid"]
            and idle["owner_hwnd"] == data["process"]["hwnd"]
            and data["client_pids"] == [idle["client_pid"]]
            and type(idle["commands_before"]) is int and idle["commands_before"] == 38
            and type(idle["commands_after"]) is int and idle["commands_after"] == 38
            and all(type(idle[k]) is int and idle[k] == 0 for k in
                    ("explicit_uia_requests_in_window", "target_messages_in_window", "debugger_operations_in_window")),
            "idle identity or no-command boundary differs")
    window = idle["window"]
    measured = validate_window(window)
    start, end = window["start"]["monotonic_ns"], window["end"]["monotonic_ns"]
    pre, post = idle["before_boundary"], idle["after_boundary"]
    pre_begin, pre_end = times(pre["begin"], pre["end"])
    post_begin, post_end = times(post["begin"], post["end"])
    require(pre_end <= start <= end <= post_begin, "native provider reads overlap idle")
    for boundary in (pre, post):
        validate_detail(boundary["detail"])
        validate_resources({k: v for k, v in boundary["detail"].items() if k != "providers"})

    anchors = data["idle_anchors"]
    names = ("launch_begin", "client_bootstrap_begin", "client_bootstrap_end", "first_bind_begin",
             "first_bind_end", "launch_end", "attach_begin", "attach_complete_stopped", "resumed_observation_complete")
    require(set(anchors) == set(names), "idle clock anchor inventory differs")
    previous = None
    for name in names:
        valid_anchor(anchors[name])
        if previous is not None:
            times(previous, anchors[name])
        previous = anchors[name]
    require(previous["monotonic_ns"] <= pre_begin, "idle began before resumed observation")
    verify_creation(data["client_creation"], idle["client_pid"])
    verify_creation(data["process_creation"], idle["pid"])
    for record, before, after in ((data["client_creation"], "client_bootstrap_begin", "client_bootstrap_end"),
                                  (data["process_creation"], "launch_begin", "launch_end")):
        require(anchors[before]["utc_unix_ns"] <= record["created_utc_unix_ns"]
                <= anchors[after]["utc_unix_ns"], "process creation outside its launch clock bracket")
    times(anchors["client_bootstrap_end"], data["client_creation"]["observed_at"])
    times(data["client_creation"]["observed_at"], anchors["first_bind_begin"])
    times(anchors["launch_end"], data["process_creation"]["observed_at"])
    times(data["process_creation"]["observed_at"], anchors["attach_begin"])

    commands, timeline = data["commands"], data["uia_timeline"]
    require(len(commands) == len(timeline) == 303, "idle UIA timeline count differs")
    previous_end = 0
    for command, row in zip(commands, timeline):
        a, b = times(row["before"], row["after"])
        require(a >= previous_end and row["response_received"] is True
                and row["ordinal"] == command["ordinal"] and row["label"] == command["label"]
                and row["op"] == command["request"]["op"] and row["client_pid"] == idle["client_pid"]
                and row["response_sha256"] == command["response_sha256"], "idle UIA timeline binding differs")
        require(not (a < end and b > start), "explicit UIA request overlaps idle window")
        previous_end = b
    require(timeline[37]["label"] == "close_6" and timeline[37]["after"]["monotonic_ns"] <= pre_begin
            and timeline[38]["label"] == "owner_bind_7" and timeline[38]["before"]["monotonic_ns"] >= post_end,
            "idle did not occur between close_6 and owner_bind_7")
    require(anchors["first_bind_begin"] == timeline[0]["before"]
            and anchors["first_bind_end"] == timeline[0]["after"], "first-bind anchor differs from actual call")

    debug = data["debugger_timeline"]
    require([row["phase"] for row in debug] == list(IDLE_PHASES), "idle debugger timeline differs")
    previous_end = anchors["resumed_observation_complete"]["monotonic_ns"]
    for checkpoint, row in zip(data["checkpoints"], debug):
        a, b = times(row["before"], row["after"])
        require(a >= previous_end and row["frame"] == checkpoint["frame"]
                and row["frame_sha256"] == checkpoint["frame_sha256"], "idle debugger frame timing differs")
        require(not (a < end and b > start), "debugger operation overlaps idle window")
        previous_end = b
    require(debug[1]["after"]["monotonic_ns"] <= pre_begin
            and debug[2]["before"]["monotonic_ns"] >= post_end, "idle debugger boundary differs")
    require(data["transition"]["replaced"] is False and data["transition"]["exit_ms"] == 0
            and data["transition"]["ready_ms"] == 0, "idle experiment changed its retained client")
    summary = summarize_idle(window, pre["detail"]["providers"], post["detail"]["providers"])
    require(summary == idle["summary"], "idle observed summary differs")
    return {**summary, "measured_window": measured, "commands_at_both_boundaries": 38,
            "explicit_uia_requests_in_window": 0, "client_pid": idle["client_pid"], "pid": idle["pid"],
            "providers_before": pre["detail"]["providers"], "providers_after": post["detail"]["providers"],
            "start": window["start"], "end": window["end"]}


def verify(output, retained, repo, proof_commit):
    root = Path(output)
    result = read_json(root, "result.json")
    require(result["schema"] == "pianino.t34-idle.v1" and result["status"] == "complete",
            "idle diagnostic unavailable, incomplete or failed")
    require(result["product_commit"] == PRODUCT and result["proof_commit"] == proof_commit
            and result["original_strict_run"] == RUN and result["diagnostic_only"] is True
            and result["strict_gate_unchanged"] is True and all(result[k] is False for k in
                ("root_cause_proven", "full_T34_accepted", "build_performed", "installation_performed",
                 "comparative_performance_accepted", "same_vm_match_to_prior_run")), "idle acceptance claims differ")
    require(result["retained"] == retained_binding(retained) and result["source"] == source_binding(repo)
            and result["harness_manifest"] == harness_binding(repo)
            and result["harness_files"] == {p.name: sha(p) for p in sorted(Path(__file__).parent.glob("*.py"))},
            "idle input or source closure differs")
    debugger = read_json(root, "debugger-availability.json")
    require(debugger == result["debugger"] and debugger["status"] == "available"
            and debugger["binaries_executed"] is True and debugger["installation_performed"] is False
            and re.fullmatch(r"[0-9a-f]{64}", debugger["sha256"]), "idle debugger was not actually available")
    helper = read_json(root, "helper-result.json")
    require(helper == result["helper"] and helper["status"] == "complete" and helper["clean_exit"] == 0
            and helper["normal_detach"] is True and helper["open_stack_observed"] is True
            and helper["close_stack_observed"] is True, "idle actual helper failed")
    helper_frames = frames(root / "helper-debugger", helper["pid"], helper["image_sha256"], HELPER_PHASES)
    require_helper_trace(helper_frames[2], helper_frames[3], helper["handle"])
    messages = [json.loads(line) for line in raw_file(root / "helper", "transcript.jsonl", 64 * 1024).splitlines()]
    require(len(messages) == 7 and messages[0]["pid"] == helper["pid"] and messages[0]["ready"] is True
            and messages[2]["handle"] == helper["handle"] and all(row.get("ok") is True and row["ordinal"] == index
            for index, row in enumerate(messages[1:], 1)), "idle helper IPC proof differs")
    arm = result["arm"]
    name = "reuse/diagnostic-export/htrace-arm.json"
    raw = raw_file(root, name, 32 * 1024 * 1024)
    require(arm["file"] == name and arm["status"] == "complete"
            and arm["sha256"] == hashlib.sha256(raw).hexdigest(), "idle arm binding differs")
    ordinary = verify_arm(root / "reuse/diagnostic-export", "reuse", proof_commit, repo, phases=IDLE_PHASES)
    return {"schema": "pianino.t34-idle.readback.v1", "status": "complete", "product_commit": PRODUCT,
            "proof_commit": proof_commit, "diagnostic_only": True, "root_cause_proven": False,
            "full_T34_accepted": False, "comparative_performance_accepted": False,
            "strict_gate_unchanged": True, "arm": ordinary, "idle": verify_idle(json.loads(raw), repo)}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("output", "retained", "repo", "proof_commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    print(json.dumps(verify(args.output, args.retained, args.repo, args.proof_commit), sort_keys=True))
