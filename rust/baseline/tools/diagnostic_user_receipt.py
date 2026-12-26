"""Detached reader for the bounded USER diagnostic, separate from strict T34."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import sys

from diagnostic_user_protocol import (APIS, BOUNDS, PRODUCT, PRODUCT_ARTIFACT,
    PRODUCT_RUN, PRODUCT_ARTIFACT_ID, PRODUCT_ARTIFACT_BYTES, PRODUCT_ARTIFACT_SHA256,
    SCHEMA, Correlator, ERROR, canonical, digest, entry_command,
    initial_commands, integer, output_line, parse_event, parse_initial,
    prompt_command, require, return_command, token)

ROOT = Path(__file__).resolve().parents[3]
SOURCE_FILES = (".github/workflows/pianino-t34-user-trace.yml",) + tuple(
    "rust/baseline/tools/" + name for name in (
        "diagnostic_user_protocol.py", "diagnostic_user_controller.py", "diagnostic_user_trace.py",
        "diagnostic_user_receipt.py", "diagnostic_user_helper.c", "test_diagnostic_user_trace.py",
        "diagnostic_user_trace.md"))


def pin(path):
    raw = Path(path).read_bytes()
    return dict(bytes=len(raw), sha256=digest(raw))


def parse(raw):
    def pairs(items):
        result = {}
        for key, value in items:
            require(key not in result, "duplicate JSON field")
            result[key] = value
        return result
    return json.loads(raw, object_pairs_hook=pairs, parse_constant=lambda _: (_ for _ in ()).throw(ValueError("nonfinite JSON")))


def checked(root, name, expected=None, limit=BOUNDS["raw_bytes"]):
    require(isinstance(name, str) and name and "\\" not in name and ":" not in name
            and all(part not in ("", ".", "..") for part in name.split("/")), "unsafe retained relative file")
    root, path = Path(root), Path(root) / name
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= limit,
            "missing, linked or oversized trace file: " + name)
    for parent in path.parents:
        require(not parent.is_symlink(), "linked trace parent")
        if parent == root:
            break
    raw = path.read_bytes()
    if expected is not None:
        require(expected == dict(bytes=len(raw), sha256=digest(raw)), "retained USER bytes differ: " + name)
    return raw


def source_pins(commit):
    require(re.fullmatch(r"[0-9a-f]{40}", commit) is not None, "exact diagnostic commit required")
    result = []
    stream = subprocess.check_output(["git", "cat-file", "--batch"], cwd=ROOT, timeout=15,
        input="".join(f"{commit}:{name}\n" for name in SOURCE_FILES).encode())
    require(len(stream) <= 1024 * 1024, "USER diagnostic source bound")
    cursor = 0
    for name in SOURCE_FILES:
        end = stream.index(b"\n", cursor)
        fields = stream[cursor:end].split()
        require(len(fields) == 3 and fields[1] == b"blob", "uncommitted diagnostic source: " + name)
        size, cursor = int(fields[2]), end+1
        raw = stream[cursor:cursor+size]
        require(0 < size <= 256*1024 and len(raw) == size and stream[cursor+size:cursor+size+1] == b"\n"
                and not (ROOT/name).is_symlink() and (ROOT/name).read_bytes() == raw,
                "diagnostic source bytes differ: " + name)
        result.append(dict(file=name, bytes=size, sha256=digest(raw)))
        cursor += size+1
    require(cursor == len(stream), "trailing diagnostic source stream")
    return result


def return_updates(model, previous, nonce):
    """Rebuild the command transitions from events, without trusting the broker."""
    desired, commands, current = model.returns(), [], {}
    pcs = set(previous) | set(desired)
    require(len(pcs) <= BOUNDS["return_pcs"], "distinct return PC session bound")
    used = {item[0] for item in previous.values()}
    for pc in sorted(pcs):
        pairs = desired.get(pc, set())
        ident = previous[pc][0] if pc in previous else next(i for i in range(64, 96) if i not in used)
        used.add(ident)
        if pc not in previous or previous[pc][1] != pairs:
            commands.append(return_command(nonce, ident, pc, pairs, update=pc in previous))
        current[pc] = ident, pairs
    return current, commands


def replay_output(raw, nonce, initial, checkpoints):
    """Replay output markers and independently reconstruct every CDB command."""
    model = Correlator(initial)
    mark = token(nonce)
    lines = [output_line(line) for line in raw.splitlines()]
    require(lines.count(mark+" END") == 1, "missing actual bootstrap end")
    lines = lines[lines.index(mark+" END")+1:]
    command_lines = [prompt_command(nonce)] + [entry_command(nonce, g) for g in initial["groups"]]
    command_lines += [f'.printf "{mark} A 0 %x\\n", @$tpid', "g"]
    pending, stopped, first_ack, detached = None, False, False, False
    pending_commands, breakpoints, interrupts, checkpoint_index = [], {}, [], 1
    for line in lines:
        require(not ERROR.search(line), "actual debugger command error")
        if not line.startswith(mark+" "):
            continue
        require(not detached, "marker after detach")
        suffix = line[len(mark)+1:]
        event = parse_event((line+"\n").encode(), nonce)
        if event is not None:
            require(first_ack, "event before breakpoint installation acknowledgement")
            if event["type"] == "I":
                require(pending is None and not stopped, "inactive hit outside an acknowledged running state")
                model.inactive(event)
            elif event["type"] in ("E", "R"):
                require(pending is None and not stopped, "repeated or unresumed API event")
                pending = event
            else:
                require(not stopped and event["pid"] == initial["pid"], "invalid actual debugger stop")
                if pending is None:
                    require(event["pc"] in (initial["interrupt"], initial["interrupt"]+1),
                            "unexplained actual debugger stop")
                    interrupts.append(dict(event=len(model.events), **event))
                else:
                    require(all(event[k] == pending[k] for k in ("pid", "tid", "pc", "rsp")),
                            "actual stop differs from pending API marker")
                    model.apply(pending)
                    pending = None
                    breakpoints, pending_commands = return_updates(model, breakpoints, nonce)
                stopped = True
            continue
        fields = suffix.split()
        if fields and fields[0] == "A":
            require(len(fields) == 3 and fields[1].isdecimal() and int(fields[1]) == len(model.events)
                    and fields[2] == f"{initial['pid']:x}", "invalid command acknowledgement")
            if not first_ack:
                require(int(fields[1]) == 0, "invalid initial acknowledgement")
                first_ack = True
            else:
                require(stopped and pending is None, "acknowledgement without an actual stop")
                command_lines += pending_commands + [f'.printf "{mark} A {len(model.events)} %x\\n", @$tpid', "g"]
                pending_commands = []
                stopped = False
        elif fields and fields[0] == "C":
            require(stopped and pending is None and not model.pending(), "checkpoint with unresolved calls")
            require(len(fields) == 3 and fields[1] == str(checkpoint_index)
                    and fields[2] == f"{initial['pid']:x}" and checkpoint_index < len(checkpoints)-1,
                    "checkpoint ordinal/PID differs")
            require(checkpoints[checkpoint_index]["event"] == len(model.events), "checkpoint event boundary differs")
            command_lines += pending_commands + [f'.printf "{mark} C {checkpoint_index} %x\\n", @$tpid']
            pending_commands = []
            checkpoint_index += 1
        elif suffix == "DETACH":
            require(stopped and not pending and not model.pending() and not pending_commands,
                    "detach without a fully resolved stopped state")
            require(checkpoint_index == len(checkpoints)-1, "detach before required checkpoints")
            command_lines += ["bc *", ".bpsync 0", ".pcmd -c", f".echo {mark} DETACH", "qd"]
            detached = True
        else:
            raise ValueError("unexpected actual USER marker")
    require(first_ack and detached and pending is None, "incomplete debugger output")
    model.finish()
    return model, ("\n".join(command_lines)+"\n").encode("ascii"), interrupts


def replay_session(folder, image, *, helper=False):
    folder = Path(folder)
    session = parse(checked(folder, "session.json"))
    require(set(session) == {"schema", "nonce", "pid", "creation_filetime", "image", "helper", "bounds",
        "complete", "error", "normal_detach", "elapsed_ms", "initial", "calls", "events", "checkpoints",
        "interrupts", "pending_interrupt", "command_bytes", "files", "aborted", "cleanup_errors", "inactive_hits"},
        "USER session fields differ")
    require(session["schema"] == "pianino.user-debugger-session.v1" and session["helper"] is helper
            and session["bounds"] == BOUNDS and session["complete"] is True
            and session["normal_detach"] is True and session["error"] is None
            and session["aborted"] is False and session["cleanup_errors"] == []
            and session["pending_interrupt"] is False and integer(session["elapsed_ms"], 1, BOUNDS["seconds"]*1000),
            "USER session incomplete or outside bounds")
    require(integer(session["pid"], 1, 0xffffffff) and integer(session["creation_filetime"], 1),
            "invalid retained process identity")
    image_pin = pin(image)
    require(all(session["image"][key] == value for key, value in image_pin.items()), "traced image differs")
    require(set(session["files"]) == {"initial.cdb", "initial.raw", "commands.raw", "events.jsonl", "cdb.stdout.raw"},
            "USER session file closure differs")
    files = {name: checked(folder, name, expected) for name, expected in session["files"].items()}
    require(len(files["commands.raw"]) <= BOUNDS["command_bytes"], "retained command byte bound")
    require(files["initial.cdb"] == initial_commands(session["nonce"], helper), "debugger bootstrap commands changed")
    initial = parse_initial(files["initial.raw"], session["nonce"], session["pid"], helper)
    require(initial == session["initial"] and files["cdb.stdout.raw"].startswith(files["initial.raw"]),
            "module/API map differs from actual bootstrap output")
    points = session["checkpoints"]
    require(3 <= len(points) <= BOUNDS["checkpoints"] and points[0]["label"] == "after-attach"
            and points[-1]["label"] == "after-detach", "missing attach/detach boundary")
    last_time, last_event = 0, 0
    for i, point in enumerate(points):
        require(set(point) == {"label", "event", "paused", "pid", "creation_filetime", "user_objects", "monotonic_ns", "utc_ns"},
                "USER checkpoint fields differ")
        require(point["pid"] == session["pid"] and point["creation_filetime"] == session["creation_filetime"]
                and integer(point["event"], last_event, BOUNDS["events"])
                and integer(point["user_objects"], 0, 65536) and integer(point["utc_ns"], 1)
                and integer(point["monotonic_ns"], last_time+1)
                and point["paused"] is (i != len(points)-1), "USER checkpoint identity/order differs")
        last_time, last_event = point["monotonic_ns"], point["event"]
    model, commands, interrupts = replay_output(files["cdb.stdout.raw"], session["nonce"], initial, points)
    require(commands == files["commands.raw"] and len(commands) == session["command_bytes"],
            "executed debugger command sequence differs from raw events")
    require([parse(line) for line in files["events.jsonl"].splitlines()] == model.events
            and session["calls"] == model.calls and session["events"] == len(model.events)
            and session["interrupts"] == interrupts and session["inactive_hits"] == model.inactive_hits,
            "broker report differs from independent replay")
    require(points[0]["event"] == 0 and points[-1]["event"] == points[-2]["event"] == len(model.events),
            "attach/detach event closure differs")
    return session, model


def helper_contract(session, model, transcript):
    require(len(transcript) == 3, "helper transcript count")
    ready, result, bye = transcript
    require(set(result) == {"ok", "pid", "main_tid", "worker_tids", "results", "menus", "menu_destroyed",
        "icon", "cursor", "shared_icon", "shared_cursor", "icon_destroyed", "cursor_destroyed",
        "caret_created", "caret_destroyed"}, "helper numeric payload fields differ")
    pid = session["pid"]
    require(ready == dict(schema="pianino.user-helper.v1", ready=True, pid=pid)
            and bye == dict(bye=True, pid=pid) and result["ok"] is True and result["pid"] == pid,
            "actual helper handshake failed")
    tids = result["worker_tids"]
    require(len(tids) == 2 and len(set(tids)) == 2 and all(integer(tid, 1, 0xffffffff) for tid in tids)
            and result["main_tid"] not in tids and result["results"] == [1101, 1102],
            "helper thread/result identity differs")
    outer = [c for c in model.calls if model.groups[c["group"]]["kind"] == "probe-outer"]
    inner = [c for c in model.calls if model.groups[c["group"]]["kind"] == "probe-inner"]
    require(len(outer) == len(inner) == 2 and {c["argument"] for c in outer} == {1, 2}
            and {c["argument"] for c in inner} == {1, 2}
            and {c["tid"] for c in outer} == set(tids) and len({c["return_pc"] for c in outer}) == 1
            and max(c["entry"] for c in inner) < min(c["returned"] for c in inner),
            "helper did not exercise shared PC with interleaved nested frames")
    for a in outer:
        b = next(c for c in inner if c["tid"] == a["tid"])
        require(b["parent"] == a["id"] and b["argument"] == a["argument"]
                and b["rax"] == a["argument"]+100 and a["rax"] == a["argument"]+1100,
                "helper actual nested return pairing differs")
    def observed(api, *, tid=None, argument=None, value=None):
        return [c for c in model.calls if api in model.groups[c["group"]]["apis"]
            and (tid is None or c["tid"] == tid) and (argument is None or c["argument"] == argument)
            and (value is None or c["rax"] == value)]
    require(result["menu_destroyed"] == [1, 1], "helper menu cleanup failed")
    for tid, handle in zip(tids, result["menus"]):
        require(integer(handle, 1) and observed(2, tid=tid, value=handle)
                and any(c["rax"] & 0xffffffff for c in observed(3, tid=tid, argument=handle)),
                "helper menu actual create/destroy not observed")
    for key, create, destroy in (("icon", 4, 6), ("cursor", 5, 7)):
        require(integer(result[key], 1) and result[key+"_destroyed"] == 1
                and observed(create, tid=result["main_tid"], value=result[key])
                and any(c["rax"] & 0xffffffff for c in observed(destroy, tid=result["main_tid"], argument=result[key])),
                "helper image actual create/destroy not observed")
    for key, api in (("shared_icon", 8), ("shared_cursor", 9)):
        require(integer(result[key], 1) and observed(api, tid=result["main_tid"], value=result[key]),
                "helper shared image acquisition not observed")
    for key, api in (("caret_created", 10), ("caret_destroyed", 11)):
        require(result[key] == 1 and any(c["rax"] & 0xffffffff for c in observed(api, tid=result["main_tid"])),
                "helper actual caret lifecycle not observed")
    return dict(actual_nested_threads=2, shared_return_pc=True, menus=True, images=True, caret=True,
                independent_replay=True, full_user_coverage=False)


def product_source(path):
    path = Path(path).resolve(strict=True)
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=path, timeout=10).decode().strip() == PRODUCT,
            "product/workload checkout is not the exact retained revision")
    sys.path.insert(0, str(path / ".github/scripts"))
    sys.path.insert(0, str(path / "rust/baseline/tools"))
    return path


def verify(root, product_root, diagnostic_commit):
    root = Path(root).resolve(strict=True)
    product_source(product_root)
    from c9_retained_inputs import verify as verify_inputs
    from diagnostic_cycle_receipt import verify as verify_cycles
    inputs = verify_inputs(root / "proof/portable", root, PRODUCT)
    trace = parse(checked(root, "user-trace.json"))
    require(set(trace) == {"schema", "product_commit", "workload_source_commit", "diagnostic_commit", "bounds",
        "source_files", "diagnostic_only", "original_gate_unchanged", "root_cause_proven", "full_user_coverage",
        "product_rebuilt", "preflight_barrier", "origin", "original_short_cycles", "original_short_outcome",
        "instrumented_cycles", "original_workload_passed", "original_workload_error", "complete", "error",
        "before_attach", "cycle_points", "helper_exit", "helper_transcript"}, "USER trace fields differ")
    require(trace["schema"] == SCHEMA and trace["product_commit"] == trace["workload_source_commit"] == PRODUCT
            and trace["diagnostic_commit"] == diagnostic_commit and trace["source_files"] == source_pins(diagnostic_commit)
            and trace["bounds"] == BOUNDS and trace["preflight_barrier"] == "metric-133-before-single-initial-query"
            and trace["diagnostic_only"] is True and trace["original_gate_unchanged"] is True
            and trace["root_cause_proven"] is False and trace["full_user_coverage"] is False
            and trace["product_rebuilt"] is False, "USER diagnostic identity/scope differs")
    debugger = parse(checked(root, "debugger-availability.json"))
    require(debugger["schema"] == "pianino.user-debugger-inventory.v1" and debugger["status"] == "available"
            and debugger["installation_performed"] is False and debugger["platform"] == "win32"
            and isinstance(debugger["version"], str) and len(debugger["version"]) <= 65536
            and re.search(r"cdb version \d+\.\d+\.\d+\.\d+", debugger["version"], re.I),
            "installed debugger inventory unavailable")
    selected = [row for row in debugger["candidates"] if row["path"] == debugger["path"] and row["exists"] is True]
    require(len(selected) == 1 and all(selected[0][key] == debugger[key] for key in ("bytes", "sha256"))
            and re.fullmatch(r"[0-9a-f]{64}", debugger["sha256"]) is not None,
            "selected installed debugger identity differs")
    origin = parse(checked(root, "origin.json", trace["origin"]))
    require(origin["schema"] == "pianino.user-trace-product-origin.v1"
            and origin["run"]["id"] == PRODUCT_RUN and origin["run"]["head_sha"] == PRODUCT
            and origin["run"]["path"] == ".github/workflows/pianino-t34-authority-strict.yml"
            and origin["run"]["run_attempt"] == 1 and origin["artifact"]["name"] == PRODUCT_ARTIFACT
            and origin["artifact"]["id"] == PRODUCT_ARTIFACT_ID
            and origin["artifact"]["size_in_bytes"] == PRODUCT_ARTIFACT_BYTES
            and origin["artifact"]["digest"] == "sha256:"+PRODUCT_ARTIFACT_SHA256
            and origin["artifact"]["expired"] is False, "source artifact authority differs")
    original = parse(checked(root, "original-short-cycles.json", trace["original_short_cycles"]))
    require(original["commit"] == PRODUCT and original["exe_sha256"] == pin(root/"proof/bin/pianino-neon.exe")["sha256"]
            and original["passed"] is False and len(original.get("cycles", [])) == 0,
            "original 3c preflight failure was replaced or reclassified")
    original_outcome = dict(passed=False, cycles=0, error=original.get("error"))
    require(trace["original_short_outcome"] == original_outcome, "original source outcome changed")
    helper_session, helper_model = replay_session(root / "helper/debugger", root / "helper/diagnostic_user_helper.exe", helper=True)
    helper_lines = [parse(line) for line in checked(root / "helper", "transcript.jsonl", trace["helper_transcript"]).splitlines()]
    helper = helper_contract(helper_session, helper_model, helper_lines)
    helper_cleanup = parse(checked(root / "helper", "cleanup.json"))
    require(trace["helper_exit"] == 0 and helper_cleanup == dict(errors=[], exit_code=0),
            "helper exit or bounded cleanup not clean")
    folder = root / "proof/window/diagnostic-export"
    cycles_raw = checked(folder, "cycles.json", trace["instrumented_cycles"])
    cycles = parse(cycles_raw)
    # This diagnostic invocation uses the original reader and exact thresholds.
    # --diagnose retains a failed resource screen; it does not pass that gate.
    original_reader = verify_cycles(folder, PRODUCT, root / "proof/bin/pianino-neon.exe", diagnose=True)
    session, model = replay_session(folder / "user-debugger", root / "proof/bin/pianino-neon.exe")
    require(trace["complete"] is True and trace["error"] is None and trace["original_workload_passed"] == cycles["passed"]
            and trace["original_workload_error"] == cycles.get("error") and session["pid"] == cycles["process"]["pid"],
            "instrumented workload/tracer outcome differs")
    first, second = cycles["cycles"][0]["client_pid"], cycles["cycles"][25]["client_pid"]
    expected = [(i, first) for i in range(20, 26)] + [(25, 0), (25, second)] + [(i, second) for i in range(26, 31)]
    points = trace["cycle_points"]
    require([(p["cycle"], p["client_pid"]) for p in points] == expected,
            "USER window misses a cycle or old/none/new client handoff")
    require(len(session["checkpoints"]) == len(points)+1, "USER checkpoint/cycle count differs")
    for index, point in enumerate(points):
        row = cycles["cycles"][point["cycle"]-1]
        require(point["cycle_sha256"] == digest(canonical(row)) and point["checkpoint"] == index
                and point["original_user_objects"] == row["user_objects"], "USER snapshot not bound to original cycle")
        if index:
            require(session["checkpoints"][index]["label"] == f"cycle-{point['cycle']}-client-{point['client_pid']}",
                    "USER cycle checkpoint label differs")
    before = trace["before_attach"]
    require(set(before) == {"pid", "creation_filetime", "user_objects", "monotonic_ns", "utc_ns"}
            and before["pid"] == session["pid"] and before["creation_filetime"] == session["creation_filetime"]
            and integer(before["user_objects"], 0, 65536)
            and before["monotonic_ns"] < session["checkpoints"][0]["monotonic_ns"],
            "missing independent before-attach observation")
    intervals = []
    for a, b, pa, pb in zip(session["checkpoints"], session["checkpoints"][1:], points, points[1:]):
        intervals.append(dict(from_cycle=pa["cycle"], to_cycle=pb["cycle"],
            from_client=pa["client_pid"], to_client=pb["client_pid"],
            event_begin=a["event"], event_end=b["event"],
            user_delta=b["user_objects"]-a["user_objects"],
            return_sites=model.sites(a["event"], b["event"]), **model.interval(a["event"], b["event"])))
    return dict(schema="pianino.user-api-readback.v1", diagnostic_complete=True,
        product_commit=PRODUCT, diagnostic_commit=diagnostic_commit, product=inputs,
        original_short_outcome=original_outcome, instrumented_original_reader=original_reader,
        helper=helper, trace=model.finish(), intervals=intervals,
        attach_user_delta=session["checkpoints"][0]["user_objects"]-before["user_objects"],
        detach_user_delta=session["checkpoints"][-1]["user_objects"]-session["checkpoints"][-2]["user_objects"],
        debugger=dict(bytes=debugger["bytes"], sha256=debugger["sha256"], version=debugger["version"]),
        strict_t34_accepted=False, root_cause_proven=False, full_user_coverage=False,
        numeric_owned_process_only=True, product_rebuilt=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--product-source", type=Path, required=True)
    parser.add_argument("--diagnostic-commit", required=True)
    parser.add_argument("--report", type=Path)
    arguments = parser.parse_args()
    result = verify(arguments.root, arguments.product_source, arguments.diagnostic_commit)
    raw = canonical(result)+b"\n"
    if arguments.report:
        arguments.report.write_bytes(raw)
    print(raw.decode(), end="")
