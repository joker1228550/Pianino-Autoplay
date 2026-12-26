"""Independent readback of the actual owned-window MIDI-only lifecycle.

This reader executes no retained PE. The exact shared probe invocation, raw
receiver events, source schedule, final helper marker and joined result must
agree. It does not establish physical keyboard, sound or game acceptance.
"""
from __future__ import annotations

from hashlib import sha256
from pathlib import Path

from unified_r2_assist_probe import bounded, integer, need, parse, verify_invocation


CASES = ("pause-seek-complete", "stop-owned-key", "drop-owned-key",
         "focus-loss", "stop-before-start")
DURATION = 92611
SCANS = (20, 21)
FIXTURE = dict(music_scans=list(SCANS), plan_total=4, duration=DURATION, hold_ms=500)
PHASES = ("Preparing", "AwaitingStart", "Playing", "Paused", "Seeking", "Cleaning", "Closed")
SNAPSHOT_FIELDS = {"phase", "frame", "duration", "timing", "completed", "cleanup_confirmed",
                   "helper_keys_clean", "helper_final_ack", "error"}
TIMING_FIELDS = {"total", "processed", "delivered", "skipped", "restored",
                 "max_due_lag_frames", "deadline_failed"}
CASE_FIELDS = {"name", "elapsed_ms", "worker_joined", "result_ok", "result_error",
               "observed_down", "held_before_action", "final_target_held", "final_alternate_held",
               "final_global_keys_up", "transitions", "final", "target_events", "alternate_events", "pause"}
PAUSE_FIELDS = {"frame", "after_wait_frame", "held_before", "held_after",
                "event_count_before_wait", "event_count_after_wait", "seek_before_frame", "seek_after_frame",
                "event_count_before_seek", "event_count_after_seek", "seek_ticket_changed", "resumed"}


def snapshot(row, *, initial=False):
    need(type(row) is dict and set(row) == SNAPSHOT_FIELDS and row.get("phase") in PHASES,
         "MIDI lifecycle snapshot shape differs")
    need(integer(row["frame"], 0, DURATION)
         and type(row["duration"]) is int
         and (row["duration"] == DURATION or initial and row["phase"] == "Preparing"
              and row["duration"] == 0 and row["frame"] == 0),
         "MIDI source clock or immutable duration differs")
    need(all(type(row[key]) is bool for key in
             ("completed", "cleanup_confirmed", "helper_keys_clean", "helper_final_ack"))
         and (row["error"] is None or type(row["error"]) is str and row["error"]),
         "MIDI lifecycle flags or error are malformed")
    if row["phase"] != "Closed":
        need(not row["completed"] and not row["cleanup_confirmed"] and not row["helper_final_ack"],
             "MIDI completion preceded the final helper exchange")
    timing = row["timing"]
    if row["phase"] in ("Preparing", "AwaitingStart"):
        need(row["frame"] == 0 and timing is None,
             "MIDI source clock or delivery counters advanced before Start")
    if timing is not None:
        need(type(timing) is dict and set(timing) == TIMING_FIELDS
             and type(timing["total"]) is int and timing["total"] == 4
             and integer(timing["processed"], 0, 4) and integer(timing["delivered"], 0, 5)
             and timing["skipped"] == 0 and type(timing["skipped"]) is int
             and timing["restored"] == 0 and type(timing["restored"]) is int
             and integer(timing["max_due_lag_frames"], 0, 3969)
             and timing["deadline_failed"] is False,
             "MIDI scheduled delivery counters or deadline differ")


def receiver_events(rows, *, alternate):
    need(type(rows) is list and len(rows) <= 8, "MIDI receiver trace is absent or oversized")
    previous = 0
    for sequence, event in enumerate(rows, 1):
        need(type(event) is dict and set(event) == {"sequence", "scan", "edge", "extra", "qpc_100ns"}
             and type(event["sequence"]) is int and event["sequence"] == sequence
             and type(event["scan"]) is int and event["scan"] in SCANS
             and event["edge"] in ("down", "up")
             and type(event["extra"]) is int and event["extra"] == 0
             and integer(event["qpc_100ns"], 1) and event["qpc_100ns"] >= previous,
             "MIDI receiver event differs from production musical input")
        need(not alternate or event["edge"] == "up", "MIDI Down reached the alternate window")
        previous = event["qpc_100ns"]
    return rows


def key_lifecycle(target, alternate):
    # Focus loss can route a mandatory release to the now-foreground owned
    # receiver. Neither window may invent ownership or gain another Down.
    events = sorted((*target, *alternate), key=lambda event: event["qpc_100ns"])
    held = set()
    downs = 0
    for event in events:
        key = event["scan"]
        if event["edge"] == "down":
            need(key not in held, "MIDI repeated Down without release")
            held.add(key)
            downs += 1
        else:
            need(key in held, "MIDI release has no preceding accepted Down")
            held.remove(key)
    need(not held, "MIDI native trace ends with an unreleased key")
    return downs


def case(row, name, root):
    need(type(row) is dict and set(row) == CASE_FIELDS and row["name"] == name,
         "MIDI case is missing, duplicated or malformed")
    need(integer(row["elapsed_ms"], 1, 30000) and row["worker_joined"] is True
         and row["final_target_held"] == 0 and type(row["final_target_held"]) is int
         and row["final_alternate_held"] == 0 and type(row["final_alternate_held"]) is int
         and row["final_global_keys_up"] is True,
         "MIDI case did not join its worker and release both owned targets")
    rows = row["transitions"]
    need(type(rows) is list and 3 <= len(rows) <= 9, "MIDI lifecycle trace is incomplete")
    for index, item in enumerate(rows):
        snapshot(item, initial=index == 0)
    need(rows[0]["phase"] in ("Preparing", "AwaitingStart") and rows[-1]["phase"] == "Closed",
         "MIDI initial or joined terminal state differs")
    expected = ["AwaitingStart"]
    if name != "stop-before-start":
        expected += ["Playing"]
        expected += ["Paused", "Paused", "Playing"] if name == CASES[0] else ["Playing"]
    expected += ["Closed"]
    actual = [item["phase"] for item in rows[1:]]
    if len(actual) >= 2 and actual[-2] == "Cleaning":
        actual.pop(-2)
    need(actual == expected, "MIDI lifecycle transition order differs")
    for index in range(1, len(rows)):
        # The explicit acknowledged seek is the only permitted backward
        # source-clock edge. Equal clock values are normal while paused.
        if name == CASES[0] and index == 4:
            continue
        need(rows[index]["frame"] >= rows[index - 1]["frame"],
             "MIDI source clock regressed outside the acknowledged seek")
    final = row["final"]
    need(final == rows[-1] and all(final[key] is True for key in
         ("cleanup_confirmed", "helper_keys_clean", "helper_final_ack")),
         "MIDI final snapshot or actual helper cleanup is unconfirmed")
    completed, failed = name == CASES[0], name == "focus-loss"
    need(final["completed"] is completed and row["result_ok"] is (not failed),
         "MIDI Stop, completion or real focus failure was reclassified")
    if failed:
        need(type(row["result_error"]) is str and row["result_error"]
             and final["error"] == row["result_error"], "MIDI focus failure was hidden")
    else:
        need(row["result_error"] is None and final["error"] is None,
             "MIDI returned or published a hidden worker error")
    target = receiver_events(row["target_events"], alternate=False)
    alternate = receiver_events(row["alternate_events"], alternate=True)
    need(failed or alternate == [], "MIDI output reached an unselected receiver")
    downs = key_lifecycle(target, alternate)
    if name == "stop-before-start":
        need(row["observed_down"] is False and row["held_before_action"] == 0
             and type(row["held_before_action"]) is int and not target and not alternate
             and all(item["frame"] == 0 and item["timing"] is None for item in rows),
             "MIDI cancelled preparation emitted or consumed a musical event")
    else:
        need(row["observed_down"] is True and row["held_before_action"] == 1
             and type(row["held_before_action"]) is int and downs > 0
             and type(final["timing"]) is dict
             and downs <= final["timing"]["delivered"] <= len(target) + len(alternate),
             "MIDI accepted Down was not observed or counted at finalization")
        need(final["frame"] == DURATION if completed else final["frame"] < DURATION,
             "MIDI terminal frame does not match the requested operation")
    if completed:
        pause = row["pause"]
        need(type(pause) is dict and set(pause) == PAUSE_FIELDS
             and integer(pause["frame"], 1, 22050)
             and integer(pause["after_wait_frame"], 1, 22050)
             and integer(pause["seek_before_frame"], 1, 22050)
             and pause["frame"] == pause["after_wait_frame"] == pause["seek_before_frame"] == rows[3]["frame"]
             and pause["seek_after_frame"] == 0 and type(pause["seek_after_frame"]) is int
             and rows[4]["frame"] == 0 and rows[5]["frame"] < 22050
             and pause["held_before"] == 1 and type(pause["held_before"]) is int
             and pause["held_after"] == 0 and type(pause["held_after"]) is int
             and all(type(pause[key]) is int and pause[key] == 2 for key in
                     ("event_count_before_wait", "event_count_after_wait", "event_count_before_seek", "event_count_after_seek"))
             and pause["seek_ticket_changed"] is True and pause["resumed"] is True,
             "MIDI paused/seek state advanced its clock, emitted an edge or reused a stale ticket")
        need(final["timing"]["processed"] == 4 and final["timing"]["delivered"] == 5
             and [(event["scan"], event["edge"]) for event in target] ==
                 [(20, "down"), (20, "up"), (20, "down"), (20, "up"), (21, "down"), (21, "up")],
             "MIDI seek replay, pause release or delivery accounting differs")
    else:
        need(row["pause"] is None and [item["frame"] for item in rows] == sorted(item["frame"] for item in rows),
             "MIDI non-seek case introduced pause data or a regressing clock")
        if name != "stop-before-start":
            # Stop/Drop/focus loss cannot replace the source's first note,
            # skip it or replay it. Cleanup may supply the last Up, but all
            # accepted Down events must still be the exact source prefix.
            down_scans = [event["scan"] for event in target if event["edge"] == "down"]
            need(down_scans == list(SCANS[:len(down_scans)]),
                 "MIDI interruption did not retain the actual source-note prefix")
    need(bounded(root / "midi" / name / "active-session.p09", 9) == b"PNP09S01C",
         "MIDI independent helper did not retain its final clean recovery marker")


def read_native(raw, root):
    value = parse(raw)
    need(type(value) is dict and set(value) == {"schema", "scope", "physical_input_acceptance",
         "real_game_acceptance", "target_pid", "target_title", "alternate_pid", "alternate_title", "fixture", "cases", "failures"}
         and value["schema"] == "pianino-midi-native-probe-v1"
         and value["scope"] == "owned Windows child targets and original synthetic notes"
         and value["physical_input_acceptance"] is False and value["real_game_acceptance"] is False
         and value["failures"] == [], "MIDI native probe failed or promoted its acceptance")
    need(all(integer(value[key], 1, (1 << 32) - 1) for key in ("target_pid", "alternate_pid"))
         and value["target_pid"] != value["alternate_pid"]
         and all(type(value[key]) is str and value[key].startswith("GTA V Pianino owned Assist ")
                 for key in ("target_title", "alternate_title"))
         and value["target_title"] != value["alternate_title"], "MIDI owned target identities are not distinct")
    fixture = value["fixture"]
    need(type(fixture) is dict and fixture == FIXTURE and set(fixture) == set(FIXTURE)
         and all(type(fixture[key]) is int for key in ("plan_total", "duration", "hold_ms"))
         and type(fixture["music_scans"]) is list and all(type(scan) is int for scan in fixture["music_scans"]),
         "MIDI original fixture schedule differs")
    need(type(value["cases"]) is list and len(value["cases"]) == len(CASES), "MIDI native cases are incomplete")
    for row, name in zip(value["cases"], CASES):
        case(row, name, root)
    return dict(case_names=list(CASES), source_schedule_checked=True, accepted_down_accounting_checked=True,
                pause_seek_resume_checked=True, drop_join_checked=True, helper_final_checked=True,
                independent_clean_markers_checked=True, unselected_down_refused=True)


def verify(directory: Path, commit: str):
    probe_sha256 = verify_invocation(directory, commit)
    raw = bounded(directory / "native/midi-native.json", 1 << 20)
    result = read_native(raw, directory / "native")
    return dict(schema="pianino.unified-r2.midi-native-readback.v1", passed=True, commit=commit,
                probe_sha256=probe_sha256, receipt_sha256=sha256(raw).hexdigest(), **result,
                physical_input=False, physical_sound=False, physical_game=False, production_acceptance=False)
