"""Independent readback of thread identity, native controls and unchanged T34.

The source-bound observer reports sampled state, not resource causality. Thread
absence between samples is never upgraded to an observed exit or cleanup.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

from diagnostic_window_ownership import (expected_samples, file_row, integer,
    parse_json, read_rows, verify as verify_windows)
from diagnostic_threads import MAX_ENUMERATED, MAX_IMAGE, MAX_THREADS, SCOPE

SCHEMA = "pianino.t34-owned-threads.v1"
QUAL_SCHEMA = "pianino.t34-thread-qualification.v1"
FIXTURE_SCHEMA = "pianino.t34-owned-thread.fixture.v1"
PHASES = ("threads-ready", "queue-a", "queue-b", "exit-a", "both-exited", "handles-closed")
ROOT = Path(__file__).resolve().parents[3]
SOURCES = (
    "rust/baseline/tools/diagnostic_threads.py",
    "rust/baseline/tools/diagnostic_thread_ownership.py",
    "rust/baseline/tools/diagnostic_thread_ownership_window.py",
    "rust/baseline/tools/t34_thread_fixture.rs",
    "rust/baseline/tools/t34_thread_qualification.py",
    "rust/baseline/tools/test_diagnostic_threads.py",
    "rust/baseline/tools/diagnostic_handle_types.py",
    "rust/baseline/tools/t34_user_observer.py",
    "rust/baseline/tools/t34_user_receipt.py",
    ".github/workflows/pianino-t34-thread-ownership.yml",
)
GUI_KEYS = {"active", "focus", "capture", "menu", "move", "caret"}
COUNTERS = {"handles", "gdi", "user_objects"}


def require(value, reason):
    if not value:
        raise ValueError(reason)


def source_rows(commit):
    require(isinstance(commit, str) and re.fullmatch(r"[0-9a-f]{40}", commit), "exact thread source commit")
    result = []
    for name in SOURCES:
        raw = (ROOT / name).read_bytes()
        frozen = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT, timeout=20)
        require(raw == frozen, "thread source differs from commit: " + name)
        result.append(dict(file=name, bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest()))
    return result


def error_text(value):
    return isinstance(value, str) and 0 < len(value) <= 256


def session(value):
    require(type(value) is dict and set(value) == {"pid", "created_filetime", "nonce", "origin_ns"}
            and integer(value["pid"], 1, 0xffffffff) and integer(value["created_filetime"], 1)
            and isinstance(value["nonce"], str) and re.fullmatch(r"[0-9a-f]{32}", value["nonce"])
            and integer(value["origin_ns"], 1), "observer session identity")
    return value


def process(value):
    require(type(value) is dict and set(value) == {"pid", "created_filetime", "image_sha256"}
            and integer(value["pid"], 1, 0xffffffff) and integer(value["created_filetime"], 1)
            and isinstance(value["image_sha256"], str) and re.fullmatch(r"[0-9a-f]{64}", value["image_sha256"]),
            "retained thread target identity")
    return value


def check_snapshot(value, pid):
    require(type(value) is dict and value.get("status") in ("observed", "unavailable")
            and integer(value.get("enumerated"), 0, MAX_ENUMERATED)
            and integer(value.get("opened_threads"))
            and value.get("opened_threads") == value.get("closed_threads"),
            "thread sample handle cleanup/bound")
    if value["status"] == "unavailable":
        require(set(value) == {"status", "enumerated", "threads", "error", "opened_threads", "closed_threads"}
                and value["threads"] == [] and error_text(value["error"]), "unavailable thread snapshot")
        return value
    require(set(value) == {"status", "enumerated", "threads", "opened_threads", "closed_threads"}
            and type(value["threads"]) is list and 0 < len(value["threads"]) <= MAX_THREADS,
            "owned thread snapshot fields")
    seen = set()
    for row in value["threads"]:
        require(type(row) is dict and integer(row.get("tid"), 1, 0xffffffff) and row["tid"] not in seen,
                "duplicate/invalid sampled TID")
        seen.add(row["tid"])
        if row.get("status") == "unavailable":
            require(set(row) == {"status", "tid", "error"} and error_text(row["error"]),
                    "unavailable thread exposes unverified identity")
            continue
        require(row.get("pid") == pid and integer(row.get("created_filetime"), 1),
                "foreign or unidentified retained thread")
        if row.get("status") == "retired_during_sample":
            require(set(row) == {"status", "tid", "pid", "created_filetime", "exit_filetime"}
                    and integer(row["exit_filetime"], row["created_filetime"]),
                    "retired thread receipt")
            continue
        require(set(row) == {"status", "tid", "pid", "created_filetime", "start", "gui", "module"}
                and row["status"] == "observed", "unexpected sampled thread state")
        start = row["start"]
        require(type(start) is dict, "thread start record")
        if start.get("status") == "observed":
            require(set(start) == {"status", "pc"} and integer(start["pc"], 1, (1 << 63)-1), "thread start PC")
        else:
            require(set(start) == {"status", "ntstatus", "returned_bytes"}
                    and start["status"] == "unavailable" and integer(start["ntstatus"], 0, 0xffffffff)
                    and integer(start["returned_bytes"], 0, 0xffffffff), "unavailable thread start query")
        gui = row["gui"]
        require(type(gui) is dict, "thread GUI record")
        if gui.get("status") == "observed":
            require(set(gui) == {"status", "flags", "windows"} and integer(gui["flags"], 0, 0xffffffff)
                    and type(gui["windows"]) is dict and set(gui["windows"]) == GUI_KEYS
                    and all(integer(h) for h in gui["windows"].values()), "native GUI state fields")
        else:
            require(set(gui) == {"status", "winerror"} and gui["status"] == "unavailable"
                    and integer(gui["winerror"], 0, 0xffffffff), "GUI query failure is not a non-GUI proof")
        module = row["module"]
        require(type(module) is dict, "thread start module record")
        if module.get("status") == "observed":
            require(set(module) == {"status", "base", "bytes", "name", "path", "rva",
                                   "image_sha256", "image_bytes", "disk_identity_only"}
                    and start["status"] == "observed" and integer(module["base"], 1)
                    and integer(module["bytes"], 1, 1 << 32)
                    and integer(module["rva"], 0, module["bytes"]-1)
                    and module["base"] + module["rva"] == start["pc"]
                    and integer(module["image_bytes"], 1, MAX_IMAGE)
                    and isinstance(module["image_sha256"], str) and re.fullmatch(r"[0-9a-f]{64}", module["image_sha256"])
                    and all(isinstance(module[k], str) and 0 < len(module[k]) < 32768 and "\x00" not in module[k]
                            for k in ("name", "path")) and module["disk_identity_only"] is True,
                    "module range/disk observation overstated")
        else:
            require(set(module) == {"status", "reason"} and module["status"] == "unavailable"
                    and error_text(module["reason"]), "unavailable start module")
    require([r["tid"] for r in value["threads"]] == sorted(seen), "thread sample order")
    return value


def check_rows(rows, expected, identity, owner_session):
    require(len(rows) == len(expected), "thread phases do not match the original workload")
    previous, opened = owner_session["origin_ns"], 0
    for ordinal, (row, (phase, index, resources)) in enumerate(zip(rows, expected), 1):
        require(set(row) == {"ordinal", "phase", "index", "pid", "process_created_filetime", "start_ns", "end_ns",
                             "resources", "counters_before", "counters_after", "snapshot"}
                and row["ordinal"] == ordinal and row["phase"] == phase and row["index"] == index
                and type(row["ordinal"]) is int and type(row["index"]) is int
                and row["pid"] == identity["pid"] and row["process_created_filetime"] == identity["created_filetime"]
                and json.dumps(row["resources"], sort_keys=True) == json.dumps(resources, sort_keys=True)
                and integer(row["start_ns"], previous) and integer(row["end_ns"], row["start_ns"]),
                "thread phase, target, original counters or clock differs")
        previous = row["end_ns"]
        for key in ("counters_before", "counters_after"):
            require(type(row[key]) is dict and set(row[key]) == COUNTERS
                    and all(integer(n, 0, 1 << 32) for n in row[key].values()), "thread counter bracket")
        check_snapshot(row["snapshot"], identity["pid"])
        require(row["snapshot"]["opened_threads"] >= opened, "thread handle accounting went backwards")
        opened = row["snapshot"]["opened_threads"]
    return rows


def observer(value, owner_session, count):
    require(type(value) is dict and set(value) == {"process", "session", "scope", "samples", "process_handle_closed",
            "opened_threads", "closed_threads", "thread_handles_retained_between_samples"}
            and value["session"] == owner_session and value["scope"] == SCOPE and value["samples"] == count
            and value["process_handle_closed"] is True
            and integer(value["opened_threads"]) and value["opened_threads"] == value["closed_threads"]
            and value["thread_handles_retained_between_samples"] is False, "thread observer scope/cleanup")
    return process(value["process"])


def check_fixture(native, rows, target, fixture_sha256):
    require(len(native) == len(PHASES), "native thread fixture phases incomplete")
    ready = native[0]
    fixed = ("pid", "main_tid", "process_created_filetime")
    base = ready["threads"]
    require(len(base) == 2 and [t["lane"] for t in base] == [1, 2]
            and len({t["tid"] for t in base}) == 2 and len({t["expected_start_pc"] for t in base}) == 2,
            "fixture distinct native thread owners/entry points")
    require(integer(ready.get("main_tid"), 1, 0xffffffff)
            and ready["main_tid"] not in {t["tid"] for t in base}, "fixture main/native owner separation")
    require(ready["pid"] == target["pid"] and ready["process_created_filetime"] == target["created_filetime"]
            and target["image_sha256"] == fixture_sha256, "native fixture process/image binding")
    for index, (phase, note) in enumerate(zip(PHASES, native)):
        require(note.get("schema") == FIXTURE_SCHEMA and note.get("phase") == phase
                and all(note.get(k) == ready[k] for k in fixed)
                and integer(note.get("user_objects"), 0, 18000)
                and note.get("handles_closed") is (index == 5) and len(note.get("threads", [])) == 2,
                "native fixture phase/owner/cleanup differs")
        sampled = {} if index == 5 else {r["tid"]:r for r in rows[index]["snapshot"]["threads"]}
        if index < 5:
            require(rows[index]["snapshot"]["status"] == "observed"
                    and rows[index]["counters_before"]["user_objects"] == note["user_objects"]
                    and rows[index]["counters_after"]["user_objects"] == note["user_objects"],
                    "fixture observer changed USER count or failed its sample")
            main = sampled.get(ready["main_tid"])
            require(main is not None and main["status"] == "observed" and main["gui"]["status"] == "observed",
                    "fixture main GUI baseline unavailable")
        for lane, (initial, thread) in enumerate(zip(base, note["threads"]), 1):
            queued, exited = index >= lane, index >= lane+2
            require(thread.get("lane") == lane and thread.get("worker_lane") == lane
                    and all(thread.get(k) == initial[k] for k in ("tid", "created_filetime", "expected_start_pc", "original_handle"))
                    and all(integer(thread[k], 1) for k in ("tid", "created_filetime", "expected_start_pc", "original_handle"))
                    and thread.get("worker_tid") == initial["tid"]
                    and thread.get("queue_requested") is queued and thread.get("queue_initialized") is queued
                    and thread.get("exited") is exited and thread.get("native_exit_code") == (0 if exited else 259)
                    and thread.get("handle") == (0 if index == 5 else initial["original_handle"]),
                    "fixture thread lane/native identity/lifetime differs")
            if index == 5:
                continue
            actual = sampled.get(thread["tid"])
            if exited:
                require(actual is None or actual["status"] != "observed", "fixture exited thread reported live")
                continue
            require(actual is not None and actual["status"] == "observed"
                    and actual["created_filetime"] == thread["created_filetime"]
                    and actual["start"] == dict(status="observed", pc=thread["expected_start_pc"])
                    and actual["module"]["status"] == "observed"
                    and actual["module"]["image_sha256"] == fixture_sha256,
                    "native known thread entry/identity was not actually observed")
            require(actual["gui"]["status"] == ("observed" if queued else "unavailable"),
                    "native known input-queue transition was not observed")
    require(native[-1]["user_objects"] == native[0]["user_objects"], "fixture USER baseline did not return")
    return ready


def verify_qualification(folder, commit, source_files=None):
    folder = Path(folder)
    report = parse_json((folder / "thread-qualification.json").read_bytes())
    require(report.get("schema") == QUAL_SCHEMA and report.get("commit") == commit and report.get("passed") is True
            and report.get("source_files") == (source_rows(commit) if source_files is None else source_files)
            and report.get("process_exit") == 0 and report.get("cleanup_errors") == []
            and report.get("studio_executed") is False and report.get("root_cause_proven") is False
            and report.get("strict_t34_accepted") is False,
            "native thread qualification incomplete or overstated")
    owner_session = session(report["session"])
    target = observer(report["observer"], owner_session, 5)
    fixture = folder / "t34_thread_fixture.exe"
    require(file_row(fixture) == report["fixture_exe"], "retained thread fixture bytes differ")
    native = read_rows(folder, report["fixture_transcript"], "thread-fixture.jsonl", 65536)
    rows = read_rows(folder, report["samples"], "thread-samples.jsonl", 8*1024*1024)
    expected = [(phase, index, {"fixture_user_objects":note["user_objects"]})
                for index, (phase, note) in enumerate(zip(PHASES[:-1], native))]
    check_rows(rows, expected, target, owner_session)
    check_fixture(native, rows, target, report["fixture_exe"]["sha256"])
    require(integer(report.get("ended_ns"), rows[-1]["end_ns"])
            and report["ended_ns"] - owner_session["origin_ns"] < 120_000_000_000,
            "native thread qualification clock/budget")
    commands = report.get("commands")
    require(type(commands) is list and len(commands) == 5, "native thread fixture command count")
    for index, (command, phase) in enumerate(zip(commands, PHASES[1:])):
        require(set(command) == {"command", "expected_phase", "at_ns"}
                and command["command"] == "next" and command["expected_phase"] == phase
                and integer(command["at_ns"], rows[index]["end_ns"],
                    rows[index+1]["start_ns"] if index < 4 else report["ended_ns"]),
                "native fixture command/observation ordering")
    calibration, observed_type = report["local_types"], report["fixture_thread_type"]
    require(calibration.get("status") == observed_type.get("status") == "observed"
            and type(calibration.get("types")) is dict and "Thread" in calibration["types"]
            and all(integer(n, 1, 65535) for n in calibration["types"].values())
            and len(set(calibration["types"].values())) == len(calibration["types"])
            and observed_type.get("types") == {"Thread":calibration["types"]["Thread"]},
            "same-run owned native Thread type calibration differs")
    require(report.get("fixture_type_input") == dict(pid=native[0]["pid"],
            created_filetime=native[0]["process_created_filetime"], tid=native[0]["threads"][0]["tid"],
            thread_created_filetime=native[0]["threads"][0]["created_filetime"],
            handle=native[0]["threads"][0]["original_handle"]), "type calibration used another thread handle")
    stderr = folder / "thread-fixture.stderr.txt"
    require(stderr.read_bytes() == b"" and report["stderr"] == file_row(stderr), "native fixture stderr differs")
    return dict(schema=QUAL_SCHEMA, commit=commit, session=owner_session,
        fixture_process=target, thread_type_index=calibration["types"]["Thread"],
        qualified_native_threads=2, observed_queue_transitions=2, sample_count=5,
        started_ns=rows[0]["start_ns"], ended_ns=rows[-1]["end_ns"],
        thread_handles_retained_between_samples=False, numeric_tid_reuse_qualified=False,
        studio_executed=False, root_cause_proven=False, strict_t34_accepted=False)


def summarize(rows):
    changes = []
    for before, after in zip(rows, rows[1:]):
        def owners(row):
            return {(r["tid"], r["created_filetime"]):r for r in row["snapshot"]["threads"] if r["status"] == "observed"}
        left, right = owners(before), owners(after)
        known = all(row["snapshot"]["status"] == "observed"
                    and all(t["status"] == "observed" for t in row["snapshot"]["threads"]) for row in (before, after))
        entered, gone = sorted(right.keys()-left.keys()), sorted(left.keys()-right.keys())
        gui = [dict(tid=key[0], created_filetime=key[1], before=left[key]["gui"], after=right[key]["gui"])
               for key in sorted(left.keys() & right.keys()) if left[key]["gui"] != right[key]["gui"]]
        resource_delta = {k:after["resources"][k]-before["resources"][k] for k in COUNTERS}
        if entered or gone or gui or any(resource_delta.values()):
            changes.append(dict(before=dict(phase=before["phase"], index=before["index"]),
                after=dict(phase=after["phase"], index=after["index"]), resource_delta=resource_delta,
                appeared=[right[key] for key in entered] if known else None,
                disappeared=[left[key] for key in gone] if known else None,
                gui_changes=gui, all_enumerated_threads_observed=known,
                stable_counter_brackets=all({k:row["resources"][k] for k in COUNTERS} ==
                    row["counters_before"] == row["counters_after"] for row in (before, after))))
    return dict(changes=changes, disappeared_is_not_observed_exit=True,
                gui_failure_is_not_a_non_gui_proof=True, allocation_cause_proven=False,
                sampling_can_miss_transient_threads=True, loaded_image_bytes_verified=False, full_t34=False)


def check_studio_claims(report):
    require(type(report) is dict and set(report) == {"schema", "commit", "steady", "source_files", "observer",
            "qualification", "samples", "root_cause_proven", "strict_t34_accepted", "physical_acceptance"}
            and all(report.get(key) is False for key in ("root_cause_proven", "strict_t34_accepted", "physical_acceptance")),
            "raw thread observation claims exceed diagnostic scope")


def verify(folder, qualification, commit, exe, *, steady=False):
    folder, qualification = Path(folder), Path(qualification)
    windows = verify_windows(folder, commit, exe, steady=steady)
    sources = source_rows(commit)
    qualified = verify_qualification(qualification, commit, sources)
    report = parse_json((folder / "thread-ownership.json").read_bytes())
    check_studio_claims(report)
    evidence = parse_json((folder / "cycles.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("source_files") == sources
            and report.get("steady") is steady and report.get("qualification") == file_row(qualification / "thread-qualification.json"),
            "thread observer source/qualification differs")
    target = observer(report["observer"], qualified["session"], 1003 if steady else 56)
    require(target["pid"] == evidence["process"]["pid"] and target["image_sha256"] == evidence["exe_sha256"]
            and target["pid"] != qualified["fixture_process"]["pid"], "Studio thread target/image differs")
    rows = read_rows(folder, report["samples"], "thread-samples.jsonl", 64*1024*1024)
    check_rows(rows, expected_samples(evidence, steady), target, qualified["session"])
    require(rows[0]["start_ns"] > qualified["ended_ns"], "Studio observation predates same-run qualification")
    return dict(schema=SCHEMA, commit=commit, qualification=qualified, original_windows=windows,
                observations=summarize(rows), root_cause_proven=False, strict_t34_accepted=False,
                physical_acceptance=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)
    qualification = modes.add_parser("qualification")
    qualification.add_argument("folder")
    qualification.add_argument("commit")
    studio = modes.add_parser("studio")
    for name in ("folder", "qualification", "commit", "exe"):
        studio.add_argument(name)
    studio.add_argument("--steady", action="store_true")
    args = parser.parse_args()
    result = (verify_qualification(args.folder, args.commit) if args.mode == "qualification" else
              verify(args.folder, args.qualification, args.commit, args.exe, steady=args.steady))
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))
