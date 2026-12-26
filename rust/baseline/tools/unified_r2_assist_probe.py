"""Run the owned Windows Assist fixture and independently read its evidence.

The reader never runs the retained executable. Raw event sequences, zero human
score, pause frames, final recovery bytes and the exact runner exit are required.
This is software-only evidence, never physical keyboard or real-game acceptance.
"""
from __future__ import annotations

import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import stat
import subprocess
import sys
import time


CASES = ("adaptive-pause-complete", "fixed-complete", "stop-owned-key",
         "focus-loss", "drop-owned-key")
TAG = 0x5049414E
ORIGIN = 13230
DURATION = 127890
LIMIT_MS = 120000
GAP_MESSAGE = "Наблюдение клавиатуры задержалось; непрерывность Assist потеряна."
FAILURE_STAGES = ("setup", "await_start", "start_command", "await_playing", "pause", "resume",
                  "await_owned_key", "interrupt", "join", "target_cleanup", "case_validation")


def need(ok, message):
    if not ok:
        raise ValueError(message)


def integer(value, low=0, high=(1 << 63) - 1):
    return type(value) is int and low <= value <= high


def bounded(path, limit):
    metadata = path.lstat()
    need(stat.S_ISREG(metadata.st_mode) and not getattr(metadata, "st_file_attributes", 0) & 0x400
         and 0 < metadata.st_size <= limit, "Assist evidence is not an ordinary bounded file")
    raw = path.read_bytes()
    need(len(raw) == metadata.st_size, "Assist evidence changed during read")
    return raw


def parse(raw):
    def pairs(rows):
        result = {}
        for key, value in rows:
            need(key not in result, "Duplicate Assist evidence field")
            result[key] = value
        return result
    return json.loads(raw, object_pairs_hook=pairs,
                      parse_constant=lambda _: need(False, "Nonfinite Assist value"))


def write(path, value):
    with path.open("x", encoding="utf-8", newline="\n") as output:
        json.dump(value, output, ensure_ascii=False, indent=2, allow_nan=False)
        output.write("\n")


def identity(commit):
    need(type(commit) is str and re.fullmatch("[0-9a-f]{40}", commit)
         and commit != "0" * 40, "Assist exact source commit is required")


def target_edges(rows, *, tag, balanced):
    need(type(rows) is list and 1 <= len(rows) <= 256, "Assist target event trace is absent or oversized")
    held = set()
    previous = 0
    downs = 0
    for i, row in enumerate(rows, 1):
        need(type(row) is dict and row.get("sequence") == i and type(row["sequence"]) is int
             and integer(row.get("scan"), 1, 0x7f) and row.get("extra") == tag
             and type(row["extra"]) is int and integer(row.get("qpc_100ns"), 1)
             and row["qpc_100ns"] >= previous and row.get("edge") in ("down", "up"),
             "Invalid native Assist target edge")
        previous = row["qpc_100ns"]
        key = row["scan"]
        if row["edge"] == "down":
            need(key not in held, "Repeated injected Down without an owned Up")
            held.add(key)
            downs += 1
        else:
            need(key in held, "Native Assist target Up has no preceding Down")
            held.remove(key)
    need(downs > 0 and (not balanced or not held), "Native Assist target keys remain held")
    return downs


def observer(row):
    need(type(row) is dict, "Native physical-observer trace missing")
    clocks = [row.get(key) for key in ("requested_ns", "before_ns", "current_ns", "captured_ns")]
    need(all(integer(n, 1) for n in clocks) and clocks == sorted(clocks)
         and clocks[-1] > clocks[0], "Observer snapshot clock is not fresh and monotonic")
    seq = [row.get(key) for key in ("before_sequence", "current_sequence", "captured_sequence")]
    need(all(integer(n) for n in seq) and seq[1] == seq[0] + 1 and seq[2] == seq[0] + 2,
         "Observer current() consumed or lost the retained event sequence")
    need(row.get("event_count") == 2 and type(row["event_count"]) is int
         and row.get("origins") == ["Injected", "Injected"]
         and all(row.get(key) is True for key in ("current_nonconsuming", "synthetic_held_excluded",
                                                  "focus_return_rejected", "shutdown_ok"))
         and row.get("current_held_scan") is False and row.get("captured_held_scan") is False
         and type(row.get("focus_error")) is str and row["focus_error"],
         "Observer accepted injected ownership or a focus-return continuation")
    events = row.get("physical_events")
    need(type(events) is list and len(events) == 2, "Observer raw event records are missing")
    for i, event in enumerate(events):
        need(type(event) is dict and event.get("sequence") == seq[0] + i + 1
             and type(event["sequence"]) is int and integer(event.get("at_ns"), clocks[1], clocks[3])
             and event.get("scan") == 0x14 and type(event["scan"]) is int
             and event.get("edge") == ("Down" if i == 0 else "Up")
             and event.get("origin") == "Injected" and event.get("repeat") is False,
             "Observer raw synthetic event was lost, relabeled or reordered")
    need(events[0]["at_ns"] <= clocks[2] <= events[1]["at_ns"], "Nonconsuming snapshot is outside its edges")
    rows = row.get("target_events")
    target_edges(rows, tag=TAG, balanced=True)
    need(len(rows) == 2 and all(edge["scan"] == 0x14 for edge in rows), "Observer fixture reached another key")


def gap_observation(row):
    need(type(row) is dict, "Observer gap observation is not structured")
    if row.get("source") == "loop_interval":
        need(set(row) == {"source", "previous_ns", "current_ns", "interval_ns", "limit_ns"}
             and all(integer(row.get(key), 0, (1 << 64) - 1)
                     for key in ("previous_ns", "current_ns", "interval_ns", "limit_ns"))
             and row["current_ns"] >= row["previous_ns"]
             and row["interval_ns"] == row["current_ns"] - row["previous_ns"]
             and row["limit_ns"] == 50000000 and row["interval_ns"] > row["limit_ns"],
             "Observer loop gap lacks its exact interval or original 50 ms limit")
    elif row.get("source") == "packet_age":
        need(set(row) == {"source", "sampled_tick_ms", "packet_tick_ms", "age_ms", "limit_ms"}
             and all(integer(row.get(key), 0, (1 << 32) - 1)
                     for key in ("sampled_tick_ms", "packet_tick_ms", "age_ms", "limit_ms"))
             and row["age_ms"] == (row["sampled_tick_ms"] - row["packet_tick_ms"]) % (1 << 32)
             and row["limit_ms"] == 50 and row["age_ms"] > row["limit_ms"],
             "Observer packet gap lacks its exact wrapping age or original 50 ms limit")
    else:
        need(False, "Unknown observer gap source; no owner attribution is available")


def snapshot(row):
    need(type(row) is dict and row.get("phase") in
         ("Preparing", "AwaitingStart", "Playing", "Paused", "Cleaning", "Closed"),
         "Invalid native Assist lifecycle snapshot")
    need(row.get("duration") == DURATION and type(row["duration"]) is int
         and row.get("origin_frame") == ORIGIN and type(row["origin_frame"]) is int
         and integer(row.get("frame"), 0, DURATION)
         and row.get("assigned_total") == 1 and type(row["assigned_total"]) is int
         and integer(row.get("committed_phrases"), 0, 1)
         and integer(row.get("scheduled_edges"), 0, 8), "Assist immutable fixture dimensions changed")
    need(all(row.get(key) == 0 and type(row[key]) is int for key in ("hits", "wrong", "points"))
         and integer(row.get("misses"), 0, row["assigned_total"]),
         "Programmatic output was credited as a human hit or wrong physical key")
    need(all(type(row.get(key)) is bool for key in ("completed", "cleanup_confirmed", "helper_keys_clean",
              "helper_final_ack", "observer_started", "observer_stopped")), "Assist lifecycle flag has no boolean value")
    need(row.get("error") is None or type(row["error"]) is str and row["error"], "Malformed Assist error")
    need("observer_gap" in row, "Assist snapshot omitted the nullable observer gap observation")
    if row["observer_gap"] is not None:
        gap_observation(row["observer_gap"])
        need(row["observer_started"] is True and row["phase"] == "Closed"
             and type(row["error"]) is str and row["error"],
             "Observer gap was published as successful or before final observation")
    if row["phase"] != "Closed":
        need(row["completed"] is False and row["cleanup_confirmed"] is False
             and row["helper_final_ack"] is False, "Completion was published before final worker cleanup")


def case(row, name, root):
    need(type(row) is dict and row.get("name") == name and integer(row.get("elapsed_ms"), 1, 30000)
         and row.get("worker_joined") is True and row.get("final_target_held") == 0
         and type(row["final_target_held"]) is int and row.get("final_global_keys_up") is True,
         "Native Assist case did not finish, release its keys and join")
    rows = row.get("transitions")
    need(type(rows) is list and 4 <= len(rows) <= 8, "Native Assist transition trace is missing")
    for item in rows:
        snapshot(item)
    expected = ["AwaitingStart", "Playing"]
    if name == "adaptive-pause-complete":
        expected += ["Paused", "Playing"]
    elif name in CASES[2:]:
        expected += ["Playing"]
    expected += ["Closed"]
    phases = [item["phase"] for item in rows[1:]]
    # The asynchronous finalizer may publish Cleaning between the last
    # observed Playing and Closed. It is only admissible at that exact spot.
    if len(phases) >= 2 and phases[-2] == "Cleaning":
        phases.pop(-2)
    need(rows[0]["phase"] in ("Preparing", "AwaitingStart")
         and phases == expected, "Assist lifecycle order differs")
    final = row.get("final")
    need(final == rows[-1], "Assist final snapshot differs from the joined transition")
    need(all(item["observer_gap"] is None for item in rows),
         "An observer continuity failure cannot become a successful native case")
    need([item["frame"] for item in rows] == sorted(item["frame"] for item in rows)
         and all(final.get(key) is True for key in ("cleanup_confirmed", "helper_keys_clean",
                                                   "helper_final_ack", "observer_started", "observer_stopped"))
         and final["committed_phrases"] == 1 and final["scheduled_edges"] > 0,
         "Assist cleanup or actual accompaniment was not confirmed")
    completed = name in CASES[:2]
    failed = name == "focus-loss"
    need(final["completed"] is completed and row.get("result_ok") is (not failed), "Assist terminal result differs")
    if failed:
        need(type(row.get("result_error")) is str and row["result_error"]
             and type(final["error"]) is str and final["error"], "Focus loss was hidden as success")
    else:
        need(row.get("result_error") is None and final["error"] is None, "Assist worker failure was hidden")
    if completed:
        need(final["frame"] == DURATION and final["misses"] == final["assigned_total"],
             "Assist synthetic attempt ended early or gained human credit")
    else:
        need(0 < final["frame"] < DURATION, "Stop/drop/focus fixture did not interrupt a live attempt")
    if name == "adaptive-pause-complete":
        need(integer(row.get("pause_frame"), ORIGIN + 1, DURATION - 1)
             and row["pause_frame"] == row.get("paused_frame_after") == rows[3]["frame"]
             and rows[4]["frame"] >= rows[3]["frame"]
             and row.get("pause_target_held_before") == 1 and type(row["pause_target_held_before"]) is int
             and row.get("pause_target_held_after") == 0 and type(row["pause_target_held_after"]) is int,
             "Assist pause advanced its frame or did not release the actual owned key")
    else:
        need(row.get("pause_frame") is None and row.get("paused_frame_after") is None
             and row.get("pause_target_held_before") is None and row.get("pause_target_held_after") is None,
             "Unexpected pause data in native Assist case")
    target = row.get("target_events")
    target_edges(target, tag=0, balanced=not failed)
    if name == "adaptive-pause-complete":
        need(len(target) == 2 and final["scheduled_edges"] == 1,
             "Resume replayed a prior accepted accompaniment Down")
    need(bounded(root / name / "active-session.p09", 9) == b"PNP09S01C",
         "Independent helper did not write the final clean recovery marker")


def native_envelope(value):
    need(type(value) is dict and value.get("schema") == "pianino-assist-native-probe-v2"
         and value.get("physical_input_acceptance") is False and value.get("real_game_acceptance") is False
         and integer(value.get("target_pid"), 1, (1 << 32) - 1)
         and type(value.get("target_title")) is str
         and value["target_title"].startswith("GTA V Pianino owned Assist "),
         "Native Assist fixture failed or promoted its acceptance")


def read_native(raw, root):
    value = parse(raw)
    native_envelope(value)
    need(value.get("failures") == [] and "failed_case" in value and value["failed_case"] is None,
         "Native Assist fixture retained a failed case")
    observer(value.get("observer"))
    rows = value.get("cases")
    need(type(rows) is list and len(rows) == len(CASES), "Native Assist cases are missing or duplicated")
    for row, name in zip(rows, CASES):
        case(row, name, root)
    return dict(case_names=list(CASES), native_observer_checked=True, owned_helper_lifecycle_checked=True,
                injected_no_hits_checked=True, pause_resume_checked=True, fixed_adaptive_checked=True)


def read_failure(raw, root):
    """Describe an incomplete run without granting native acceptance."""
    value = parse(raw)
    native_envelope(value)
    observer(value.get("observer"))
    rows, failed, failures = value.get("cases"), value.get("failed_case"), value.get("failures")
    need(type(rows) is list and len(rows) < len(CASES), "Failed Assist run has no uncompleted case")
    for row, name in zip(rows, CASES):
        case(row, name, root)
    need(type(failed) is dict
         and set(failed) == {"name", "stage", "elapsed_ms", "error", "worker_joined", "result_ok",
                            "result_error", "transitions", "final"}
         and failed.get("name") == CASES[len(rows)] and failed.get("stage") in FAILURE_STAGES
         and integer(failed.get("elapsed_ms"), 0, LIMIT_MS)
         and type(failed.get("error")) is str and 0 < len(failed["error"]) <= 16384
         and failures == [failed["error"]], "Failed Assist case lost its exact name, stage or first error")
    transitions = failed["transitions"]
    need(type(transitions) is list and len(transitions) <= 8, "Failed Assist transitions are not bounded")
    for row in transitions:
        snapshot(row)
    need([row["frame"] for row in transitions] == sorted(row["frame"] for row in transitions),
         "Failed Assist snapshots went backwards")
    final = failed["final"]
    if final is None:
        need(failed["worker_joined"] is None and failed["result_ok"] is None
             and failed["result_error"] is None,
             "Unobserved early Assist cleanup was invented")
    else:
        snapshot(final)
        need(transitions and final == transitions[-1] and final["phase"] == "Closed"
             and failed["worker_joined"] is True and type(failed["result_ok"]) is bool
             and ((failed["result_ok"] is True and failed["result_error"] is None)
                  or (failed["result_ok"] is False and type(failed["result_error"]) is str
                      and failed["result_error"])), "Failed Assist join has no matching final snapshot")
        if final["helper_final_ack"]:
            need(bounded(root / failed["name"] / "active-session.p09", 9) == b"PNP09S01C",
                 "Failed Assist case claimed an unbound clean helper marker")
        if final["observer_gap"] is not None:
            need(failed["result_ok"] is False,
                 "Observer gap failure was erased by a successful joined result")
    return dict(completed_cases=[row["name"] for row in rows], failed_case=failed,
                target_pid=value["target_pid"], target_title=value["target_title"],
                observer_gap=final["observer_gap"] if final is not None else None,
                attribution="measured continuity check only; scheduling or delivery owner not established")


def run(directory, binary, commit):
    identity(commit)
    need(sys.platform == "win32" and directory.is_absolute() and not directory.exists(),
         "Assist probe needs actual Windows and a fresh absolute output directory")
    raw = bounded(binary, 64 << 20)
    need(raw[:2] == b"MZ", "Assist probe is not a Windows executable")
    directory.mkdir()
    retained = directory / "assist_native_probe.exe"
    retained.write_bytes(raw)
    write(directory / "invocation.json", dict(schema="pianino.unified-r2.assist-invocation.v1",
          commit=commit, exe_bytes=len(raw), exe_sha256=sha256(raw).hexdigest(),
          arguments=["native"], physical_input=False, physical_game=False))
    start, code = time.monotonic(), "not_started"
    try:
        with (directory / "stdout.log").open("xb") as out, (directory / "stderr.log").open("xb") as err:
            process = subprocess.Popen([str(retained), str(directory / "native")], stdout=out, stderr=err,
                                       cwd=directory)
            try:
                code = process.wait(timeout=LIMIT_MS / 1000)
            except subprocess.TimeoutExpired:
                subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                               capture_output=True, timeout=15, check=False)
                process.wait(timeout=15)
                code = "timeout"
    finally:
        write(directory / "exit.json", dict(code=code, elapsed_ms=round((time.monotonic() - start) * 1000)))
    if type(code) is not int or code != 0:
        try:
            diagnostic = diagnose(directory, commit)
        except Exception as error:
            diagnostic = dict(schema="pianino.unified-r2.assist-failure-diagnostic-error.v1",
                              passed=False, commit=commit, actual_exit=code,
                              diagnostic_error=str(error)[:1024], production_acceptance=False)
        try:
            write(directory / "failure-diagnostic.json", diagnostic)
        except OSError as error:
            # Preserve the actual nonzero probe result if retaining additional
            # diagnostic evidence itself fails. Never rerun the executable.
            print(f"Assist failure diagnostic could not be retained: {str(error)[:512]}", file=sys.stderr)
    need(type(code) is int and code == 0, "Actual Windows Assist probe failed; original evidence retained")


def invocation(directory, commit):
    """Read the byte-bound process receipt without changing its exit result."""
    identity(commit)
    invocation = parse(bounded(directory / "invocation.json", 16 << 10))
    binary = bounded(directory / "assist_native_probe.exe", 64 << 20)
    need(invocation == dict(schema="pianino.unified-r2.assist-invocation.v1", commit=commit,
                            exe_bytes=len(binary), exe_sha256=sha256(binary).hexdigest(), arguments=["native"],
                            physical_input=False, physical_game=False) and binary[:2] == b"MZ",
         "Assist native executable/source binding differs")
    exit_row = parse(bounded(directory / "exit.json", 16 << 10))
    need(type(exit_row) is dict, "Assist native exit receipt is not structured")
    return sha256(binary).hexdigest(), exit_row


def verify_invocation(directory, commit):
    """Require the shared owned probe's successful original exit."""
    probe_sha256, exit_row = invocation(directory, commit)
    need(exit_row.get("code") == 0 and type(exit_row["code"]) is int
         and integer(exit_row.get("elapsed_ms"), 1, LIMIT_MS), "Assist native probe failed or timed out")
    return probe_sha256


def verify(directory, commit):
    probe_sha256 = verify_invocation(directory, commit)
    raw = bounded(directory / "native/assist-native.json", 1 << 20)
    result = read_native(raw, directory / "native")
    return dict(schema="pianino.unified-r2.assist-native-readback.v2", passed=True, commit=commit,
                probe_sha256=probe_sha256, receipt_sha256=sha256(raw).hexdigest(), **result,
                physical_input=False, physical_game=False, production_acceptance=False)


def diagnose(directory, commit):
    probe_sha256, exit_row = invocation(directory, commit)
    need(type(exit_row.get("code")) is int and exit_row["code"] != 0
         and integer(exit_row.get("elapsed_ms"), 1, LIMIT_MS),
         "Failed Assist diagnosis requires its actual nonzero bounded exit")
    raw = bounded(directory / "native/assist-native.json", 1 << 20)
    result = read_failure(raw, directory / "native")
    return dict(schema="pianino.unified-r2.assist-failure-diagnostic.v1", passed=False, commit=commit,
                probe_sha256=probe_sha256, receipt_sha256=sha256(raw).hexdigest(), actual_exit=exit_row,
                **result, physical_input=False, physical_game=False, production_acceptance=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("run", "verify", "diagnose"))
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--binary", type=Path)
    args = parser.parse_args()
    if args.action == "run":
        need(args.binary is not None, "Assist probe binary path required")
        run(args.output.absolute(), args.binary.absolute(), args.commit)
    elif args.action == "verify":
        print(json.dumps(verify(args.output.absolute(), args.commit), ensure_ascii=False))
    else:
        print(json.dumps(diagnose(args.output.absolute(), args.commit), ensure_ascii=False))


if __name__ == "__main__":
    main()
