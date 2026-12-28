"""Independent readback of captured Thread references and unchanged T34."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

import diagnostic_thread_ownership as threads
from diagnostic_thread_handles import MAX_HANDLES, MAX_THREAD_HANDLES, SCOPE

require, integer, file_row = threads.require, threads.integer, threads.file_row
SCHEMA = "pianino.t34-thread-references.v1"
QUAL_SCHEMA = "pianino.t34-thread-reference-qualification.v1"
NEW_SOURCES = (
    "rust/baseline/tools/diagnostic_thread_handles.py",
    "rust/baseline/tools/diagnostic_thread_handle_ownership.py",
    "rust/baseline/tools/t34_thread_handle_qualification.py",
    "rust/baseline/tools/diagnostic_thread_handle_ownership_window.py",
    "rust/baseline/tools/test_diagnostic_thread_handles.py",
    ".github/workflows/pianino-t34-thread-references.yml",
)
ENTRY_KEYS = {"source_handle", "enumerated_access", "enumerated_attributes"}


def source_rows(commit):
    result = threads.source_rows(commit)
    for name in NEW_SOURCES:
        raw = (threads.ROOT / name).read_bytes()
        frozen = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=threads.ROOT, timeout=20)
        require(raw == frozen, "Thread reference source changed: " + name)
        result.append(dict(file=name, bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest()))
    return result


def check_entry(entry):
    require(type(entry) is dict and set(entry) == ENTRY_KEYS
            and integer(entry["source_handle"], 1, (1 << 63)-1)
            and integer(entry["enumerated_access"], 0, 0xffffffff)
            and integer(entry["enumerated_attributes"], 0, 0xffffffff), "source Thread slot fields")


def check_table(value, thread_type):
    require(type(value) is dict and set(value) == {"total_handles", "thread_type_index", "entries"}
            and integer(value["total_handles"], 1, MAX_HANDLES)
            and value["thread_type_index"] == thread_type and type(value["thread_type_index"]) is int
            and type(value["entries"]) is list and len(value["entries"]) <= min(MAX_THREAD_HANDLES, value["total_handles"]),
            "bounded same-run Thread table")
    for entry in value["entries"]:
        check_entry(entry)
    handles = [e["source_handle"] for e in value["entries"]]
    require(handles == sorted(set(handles)), "duplicate or unordered source slots")


def check_gui(value):
    require(type(value) is dict, "captured GUI state")
    if value.get("status") == "observed":
        require(set(value) == {"status", "flags", "windows"} and integer(value["flags"], 0, 0xffffffff)
                and type(value["windows"]) is dict and set(value["windows"]) == threads.GUI_KEYS
                and all(integer(x) for x in value["windows"].values()), "captured GUI fields")
    else:
        require(set(value) == {"status", "winerror"} and value["status"] == "unavailable"
                and integer(value["winerror"], 0, 0xffffffff), "GUI error is not a no-queue proof")


def check_comparison(value, same):
    require(type(value) is dict and set(value) == {"same_object", "winerror"}
            and value["same_object"] is same and integer(value["winerror"], 0, 0xffffffff),
            "kernel object comparison differs")


def check_snapshot(value, pid, thread_type, start, end):
    require(type(value) is dict and value.get("status") in ("observed", "unavailable")
            and integer(value.get("acquired_duplicates"))
            and value.get("acquired_duplicates") == value.get("closed_duplicates"), "duplicate handle cleanup")
    if value["status"] == "unavailable":
        require(set(value) == {"status", "references", "error", "acquired_duplicates", "closed_duplicates"}
                and value["references"] == [] and threads.error_text(value["error"]), "unavailable source table")
        return
    require(set(value) == {"status", "table_before", "table_after", "references", "acquired_duplicates", "closed_duplicates"},
            "source table observation fields")
    check_table(value["table_before"], thread_type)
    check_table(value["table_after"], thread_type)
    before, after = value["table_before"]["entries"], value["table_after"]["entries"]
    by_handle = {e["source_handle"]:e for e in after}
    require(type(value["references"]) is list and len(value["references"]) == len(before),
            "source Thread captures omitted or added")
    previous = start
    for row, entry in zip(value["references"], before):
        common = ENTRY_KEYS | {"start_ns", "end_ns", "source_slot_after", "status"}
        require(type(row) is dict and all(row.get(k) == entry[k] for k in ENTRY_KEYS)
                and integer(row.get("start_ns"), previous, end)
                and integer(row.get("end_ns"), row["start_ns"], end), "source capture clock/slot binding")
        previous = row["end_ns"]
        observed = by_handle.get(row["source_handle"])
        expected_slot = ("not_in_thread_table" if observed is None else
                         "same_numeric_fields" if observed == entry else "changed_numeric_fields")
        require(row["source_slot_after"] == expected_slot, "numeric slot reobservation differs")
        status = row["status"]
        if status == "unavailable":
            require(set(row) == common | {"error"} and threads.error_text(row["error"]),
                    "failed capture exposes unverified metadata")
            continue
        if status == "changed_or_unavailable":
            require(set(row) == common | {"comparison", "reason"} and threads.error_text(row["reason"]),
                    "changed source object exposes earlier identity")
            check_comparison(row["comparison"], False)
            continue
        require(status in ("own_thread", "foreign_owner") and set(row) == common | {"comparison", "captured"},
                "captured Thread status/fields")
        check_comparison(row["comparison"], True)
        captured = row["captured"]
        if status == "foreign_owner":
            require(type(captured) is dict and set(captured) == {"owner_pid"}
                    and integer(captured["owner_pid"], 1, 0xffffffff) and captured["owner_pid"] != pid,
                    "foreign Thread metadata exceeds owner PID")
            continue
        require(type(captured) is dict and set(captured) == {"pid", "tid", "created_filetime", "lifetime", "exit_filetime", "gui"}
                and captured["pid"] == pid and integer(captured["tid"], 1, 0xffffffff)
                and integer(captured["created_filetime"], 1), "captured own Thread identity")
        if captured["lifetime"] == "live":
            require(captured["exit_filetime"] is None, "live Thread exposes undefined exit FILETIME")
            check_gui(captured["gui"])
        else:
            require(captured["lifetime"] in ("exited", "retired_during_capture") and captured["gui"] is None
                    and integer(captured["exit_filetime"], captured["created_filetime"]),
                    "signaled Thread lifetime/GUI claim")


def check_observer(value, owner_session, samples, thread_type):
    require(type(value) is dict and set(value) == {"process", "session", "scope", "samples", "thread_type_index",
            "process_handle_closed", "acquired_duplicates", "closed_duplicates", "maximum_simultaneous_duplicates"}
            and value["session"] == owner_session and value["scope"] == SCOPE
            and value["samples"] == samples and type(value["samples"]) is int
            and value["thread_type_index"] == thread_type and value["process_handle_closed"] is True
            and integer(value["acquired_duplicates"]) and value["acquired_duplicates"] == value["closed_duplicates"]
            and integer(value["maximum_simultaneous_duplicates"], 1 if value["acquired_duplicates"] else 0, 2)
            and (value["acquired_duplicates"] != 0 or value["maximum_simultaneous_duplicates"] == 0),
            "Thread reference observer scope/cleanup")
    return threads.process(value["process"])


def check_rows(rows, expected, target, owner_session, thread_type, initial_copies=0):
    require(len(rows) == len(expected), "Thread reference phases differ from original workload")
    previous, copies = owner_session["origin_ns"], initial_copies
    for ordinal, (row, (phase, index, resources)) in enumerate(zip(rows, expected), 1):
        require(type(row) is dict and set(row) == {"ordinal", "phase", "index", "pid", "process_created_filetime", "start_ns", "end_ns",
                "resources", "counters_before", "counters_after", "snapshot"}
                and row["ordinal"] == ordinal and type(row["ordinal"]) is int and row["phase"] == phase
                and row["index"] == index and type(row["index"]) is int and row["resources"] == resources
                and row["pid"] == target["pid"] and row["process_created_filetime"] == target["created_filetime"]
                and integer(row["start_ns"], previous) and integer(row["end_ns"], row["start_ns"])
                and row["end_ns"]-row["start_ns"] < 6_000_000_000, "Thread reference sample binding/budget")
        for key in ("counters_before", "counters_after"):
            require(type(row[key]) is dict and set(row[key]) == threads.COUNTERS
                    and all(integer(n) for n in row[key].values()), "Thread reference resource bracket")
        check_snapshot(row["snapshot"], target["pid"], thread_type, row["start_ns"], row["end_ns"])
        require(row["snapshot"]["acquired_duplicates"] >= copies, "duplicate acquisition count went backwards")
        previous, copies = row["end_ns"], row["snapshot"]["acquired_duplicates"]
    return copies


def check_native_fixture(native, rows, target, probe):
    require(len(native) == 6, "native Thread handle fixture phases incomplete")
    ready = native[0]
    base = ready.get("threads")
    require(type(base) is list and len(base) == 2 and [r.get("lane") for r in base] == [1, 2]
            and len({r["tid"] for r in base}) == 2 and len({r["original_handle"] for r in base}) == 2
            and ready["pid"] == target["pid"] and ready["process_created_filetime"] == target["created_filetime"],
            "native source Thread owners/slots differ")
    for index, (phase, note) in enumerate(zip(threads.PHASES, native)):
        require(note.get("schema") == threads.FIXTURE_SCHEMA and note.get("phase") == phase
                and all(note.get(k) == ready[k] for k in ("pid", "main_tid", "process_created_filetime"))
                and note.get("handles_closed") is (index == 5) and len(note.get("threads", [])) == 2
                and integer(note.get("user_objects"), 0, 18000), "native source handle phase differs")
        captures = {} if index == 5 else {r["source_handle"]:r for r in rows[index]["snapshot"]["references"]}
        if index < 5:
            require(rows[index]["snapshot"]["status"] == "observed"
                    and rows[index]["counters_before"] == rows[index]["counters_after"]
                    and rows[index]["counters_before"]["user_objects"] == note["user_objects"],
                    "native source observer changed counters or missed capture")
        for lane, (initial, thread) in enumerate(zip(base, note["threads"]), 1):
            exited, queued = index >= lane+2, index >= lane
            require(thread.get("lane") == lane and thread.get("worker_lane") == lane
                    and all(thread.get(k) == initial[k] for k in ("tid", "created_filetime", "original_handle", "expected_start_pc"))
                    and all(integer(thread[k], 1) for k in ("tid", "created_filetime", "original_handle", "expected_start_pc"))
                    and thread.get("worker_tid") == initial["tid"] and thread.get("exited") is exited
                    and thread.get("native_exit_code") == (0 if exited else 259)
                    and thread.get("queue_requested") is queued and thread.get("queue_initialized") is queued
                    and thread.get("handle") == (0 if index == 5 else initial["original_handle"]),
                    "native retained source Thread identity/lifetime differs")
            if index == 5:
                continue
            actual = captures.get(initial["original_handle"])
            require(actual is not None and actual["status"] == "own_thread" and actual["source_slot_after"] == "same_numeric_fields",
                    "known native source Thread reference not captured")
            captured = actual["captured"]
            require(captured["tid"] == initial["tid"] and captured["created_filetime"] == initial["created_filetime"]
                    and captured["lifetime"] == ("exited" if exited else "live"), "retained native Thread lifetime was not observed")
            if not exited:
                require(captured["gui"]["status"] == ("observed" if queued else "unavailable"),
                        "captured native Thread queue transition differs")
    require(native[-1]["user_objects"] == ready["user_objects"], "native source USER baseline did not return")
    require(type(probe) is dict and set(probe) == {"first_source", "second_source", "first", "repeated", "different", "same", "other", "acquired_duplicates", "closed_duplicates"}
            and probe["first_source"] == base[0]["original_handle"] and probe["second_source"] == base[1]["original_handle"]
            and probe["acquired_duplicates"] == probe["closed_duplicates"] == 3, "native object-comparison probe")
    check_comparison(probe["same"], True)
    check_comparison(probe["other"], False)
    for key, thread in (("first", base[0]), ("repeated", base[0]), ("different", base[1])):
        identity = probe[key]
        require(type(identity) is dict and set(identity) == {"pid", "tid", "created_filetime", "signaled", "exit_filetime"}
                and identity == dict(pid=target["pid"], tid=thread["tid"], created_filetime=thread["created_filetime"],
                                     signaled=False, exit_filetime=None), "native comparison used other objects")


def verify_qualification(folder, previous_folder, commit, source_files=None):
    folder, previous_folder = Path(folder), Path(previous_folder)
    previous = threads.verify_qualification(previous_folder, commit)
    report = threads.parse_json((folder / "thread-handle-qualification.json").read_bytes())
    require(type(report) is dict and set(report) == {"schema", "commit", "source_files", "session", "thread_qualification",
            "fixture_exe", "passed", "process_exit", "cleanup_errors", "commands", "studio_executed", "root_cause_proven",
            "strict_t34_accepted", "physical_acceptance", "fixture_type_input", "fixture_thread_type", "probe_counters_before",
            "comparison_probe", "probe_counters_after", "observer", "fixture_transcript", "samples", "stderr", "ended_ns"}
            and report.get("schema") == QUAL_SCHEMA and report.get("commit") == commit and report.get("passed") is True
            and report.get("source_files") == (source_rows(commit) if source_files is None else source_files)
            and report.get("thread_qualification") == file_row(previous_folder / "thread-qualification.json")
            and report.get("process_exit") == 0 and report.get("cleanup_errors") == []
            and all(report.get(k) is False for k in ("studio_executed", "root_cause_proven", "strict_t34_accepted", "physical_acceptance")),
            "native Thread reference qualification incomplete or overstated")
    session = threads.session(report["session"])
    require(session == previous["session"], "Thread reference controller differs from native Thread qualification")
    kind = previous["thread_type_index"]
    target = check_observer(report["observer"], session, 5, kind)
    require((target["pid"], target["created_filetime"]) !=
            (previous["fixture_process"]["pid"], previous["fixture_process"]["created_filetime"]),
            "source reference fixture replayed the earlier process generation")
    fixture = folder / "t34_thread_fixture.exe"
    require(report["fixture_exe"] == file_row(fixture) and target["image_sha256"] == previous["fixture_process"]["image_sha256"]
            and report["fixture_exe"]["sha256"] == target["image_sha256"], "Thread reference fixture executable differs")
    native = threads.read_rows(folder, report["fixture_transcript"], "thread-fixture.jsonl", 65536)
    rows = threads.read_rows(folder, report["samples"], "thread-handle-samples.jsonl", 8*1024*1024)
    expected = [(phase, index, {"fixture_user_objects":note["user_objects"]})
                for index, (phase, note) in enumerate(zip(threads.PHASES[:-1], native))]
    copies = check_rows(rows, expected, target, session, kind, initial_copies=3)
    require(copies == report["observer"]["acquired_duplicates"], "native reference cleanup count differs")
    check_native_fixture(native, rows, target, report["comparison_probe"])
    require(report["probe_counters_before"] == report["probe_counters_after"]
            and report["probe_counters_before"] == rows[0]["counters_before"], "comparison probe changed source counters")
    require(report["fixture_thread_type"] == {"status":"observed", "types":{"Thread":kind}}
            and report["fixture_type_input"] == dict(pid=target["pid"], created_filetime=target["created_filetime"],
                handle=native[0]["threads"][0]["original_handle"], tid=native[0]["threads"][0]["tid"],
                thread_created_filetime=native[0]["threads"][0]["created_filetime"]), "Thread type used another source handle")
    previous_raw = threads.parse_json((previous_folder / "thread-qualification.json").read_bytes())
    require(rows[0]["start_ns"] > previous_raw["ended_ns"]
            and integer(report.get("ended_ns"), rows[-1]["end_ns"])
            and report["ended_ns"]-session["origin_ns"] < 120_000_000_000, "Thread reference qualification ordering/budget")
    commands = report["commands"]
    require(type(commands) is list and len(commands) == 5, "native Thread reference command count")
    for index, command in enumerate(commands):
        require(set(command) == {"command", "expected_phase", "at_ns"} and command["command"] == "next"
                and command["expected_phase"] == threads.PHASES[index+1]
                and integer(command["at_ns"], rows[index]["end_ns"], rows[index+1]["start_ns"] if index < 4 else report["ended_ns"]),
                "source Thread phase command order")
    stderr = folder / "thread-fixture.stderr.txt"
    require(stderr.read_bytes() == b"" and report["stderr"] == file_row(stderr), "native source fixture stderr differs")
    return dict(schema=QUAL_SCHEMA, commit=commit, session=session, fixture_process=target,
        thread_type_index=kind, qualified_owned_source_handles=2, retained_exited_threads_observed=2,
        same_object_comparison_observed=True, different_objects_comparison_observed=True,
        sample_count=5, ended_ns=report["ended_ns"], source_slot_lifetime_proven=False,
        numeric_source_reuse_qualified=False, foreign_thread_lifecycle_qualified=False,
        studio_executed=False, root_cause_proven=False, strict_t34_accepted=False)


def summarize(rows):
    result, previous = [], None
    cycles = max(row["index"] for row in rows if row["phase"] == "cycle")
    median_sources = {4, 5, 6, cycles-2, cycles-1, cycles}
    unavailable = unknown = 0
    for row in rows:
        snapshot = row["snapshot"]
        categories = {"own_live":[], "own_exited":[], "retired_during_capture":[], "foreign_owner":[], "unknown":[]}
        for ref in snapshot["references"]:
            if ref["status"] == "own_thread":
                state = ref["captured"]["lifetime"]
                key = {"live":"own_live", "exited":"own_exited", "retired_during_capture":"retired_during_capture"}[state]
                categories[key].append(dict(source_handle=ref["source_handle"], **ref["captured"],
                    source_slot_after=ref["source_slot_after"]))
            elif ref["status"] == "foreign_owner":
                categories["foreign_owner"].append(dict(source_handle=ref["source_handle"], **ref["captured"]))
            else:
                categories["unknown"].append(dict(source_handle=ref["source_handle"], status=ref["status"]))
        unavailable += int(snapshot["status"] != "observed")
        unknown += int(bool(categories["unknown"]))
        current = dict(status=snapshot["status"], categories=categories,
            original_resources={k:row["resources"][k] for k in threads.COUNTERS},
            stable_counter_brackets={k:row["resources"][k] for k in threads.COUNTERS} == row["counters_before"] == row["counters_after"])
        if current != previous or row["phase"] != "cycle" or row["index"] in median_sources:
            result.append(dict(phase=row["phase"], index=row["index"], **current))
        previous = current
    return dict(phases=result, sample_count=len(rows), unavailable_samples=unavailable,
        samples_with_unknown_references=unknown, strict_median_source_cycles=sorted(median_sources),
        source_slots_are_not_object_identities=True,
        no_source_slot_continuity_proven=True, duplicate_can_temporarily_extend_object_lifetime=True,
        allocation_callsite_proven=False, foreign_thread_metadata_limited_to_owner_pid=True)


def check_studio_claims(report):
    require(type(report) is dict and set(report) == {"schema", "commit", "steady", "source_files", "observer", "qualification", "samples", "root_cause_proven", "strict_t34_accepted", "physical_acceptance"}
            and all(report[k] is False for k in ("root_cause_proven", "strict_t34_accepted", "physical_acceptance")),
            "raw Thread reference claims exceed diagnostic scope")


def verify(folder, thread_qualification, handle_qualification, commit, exe, steady=False):
    folder = Path(folder)
    original = threads.verify(folder, thread_qualification, commit, exe, steady=steady)
    qualified = verify_qualification(handle_qualification, thread_qualification, commit)
    report = threads.parse_json((folder / "thread-handle-ownership.json").read_bytes())
    check_studio_claims(report)
    require(report["schema"] == SCHEMA and report["commit"] == commit and report["steady"] is steady
            and report["source_files"] == source_rows(commit)
            and report["qualification"] == file_row(Path(handle_qualification) / "thread-handle-qualification.json")
            and all(report[k] is False for k in ("root_cause_proven", "strict_t34_accepted", "physical_acceptance")),
            "raw Thread reference scope/source differs")
    target = check_observer(report["observer"], qualified["session"], 1003 if steady else 56, qualified["thread_type_index"])
    evidence = threads.parse_json((folder / "cycles.json").read_bytes())
    previous = threads.parse_json((folder / "thread-ownership.json").read_bytes())
    require(target == previous["observer"]["process"], "Thread references target another process generation/image")
    rows = threads.read_rows(folder, report["samples"], "thread-handle-samples.jsonl", 64*1024*1024)
    copies = check_rows(rows, threads.expected_samples(evidence, steady), target, qualified["session"], qualified["thread_type_index"])
    require(copies == report["observer"]["acquired_duplicates"] and rows[0]["start_ns"] > qualified["ended_ns"],
            "source Thread capture cleanup/qualification differs")
    thread_rows = threads.read_rows(folder, previous["samples"], "thread-samples.jsonl", 64*1024*1024)
    require(all(a["start_ns"] >= b["end_ns"] for a,b in zip(rows,thread_rows)),
            "source reference capture predates the original same-phase Thread observation")
    return dict(schema=SCHEMA, commit=commit, qualification=qualified, original_threads=original,
                observations=summarize(rows), root_cause_proven=False, strict_t34_accepted=False, physical_acceptance=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)
    qual = modes.add_parser("qualification")
    for name in ("folder", "previous_folder", "commit"):
        qual.add_argument(name)
    studio = modes.add_parser("studio")
    for name in ("folder", "thread_qualification", "handle_qualification", "commit", "exe"):
        studio.add_argument(name)
    studio.add_argument("--steady", action="store_true")
    args = parser.parse_args()
    result = (verify_qualification(args.folder, args.previous_folder, args.commit) if args.mode == "qualification" else
        verify(args.folder, args.thread_qualification, args.handle_qualification, args.commit, args.exe, args.steady))
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))
