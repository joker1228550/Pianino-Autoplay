#!/usr/bin/env python3
"""Read a narrow Studio USER entry window without claiming allocation coverage."""
import argparse
import json
from pathlib import Path
import re
import subprocess

from diagnostic_cycle_receipt import verify as verify_cycles
from t34_user_boundary_inputs import PIN, ROOT, verify_origin
from t34_user_entries_receipt import API_ORDER, breakpoint_rows, expected_commands
from t34_user_receipt import (HEX, checked, digest, image_size, integer, json_value, lines, number,
    one_marker, parse_stack, prefix, require)

SCHEMA = "pianino.t34-user-boundary.entries.v1"
FALSE_FLAGS = ("returned_values_observed", "allocation_lifetimes_attributed", "studio_attribution_proven",
    "strict_t34_accepted", "complete_api_coverage", "concurrent_capture_qualified",
    "new_thread_capture_qualified", "api_absence_proven", "kernel_adapter_qualified",
    "numeric_reuse_qualified", "module_lifetime_at_entry_proven", "m0_binary_identity", "delivered_portable_identity")
SOURCES = ("rust/baseline/tools/t34_user_boundary_input.json", "rust/baseline/tools/t34_user_boundary_inputs.py",
    "rust/baseline/tools/t34_user_boundary_window.py", "rust/baseline/tools/t34_user_boundary_receipt.py",
    "rust/baseline/tools/test_t34_user_boundary_receipt.py", ".github/workflows/pianino-t34-user-boundary.yml",
    "rust/baseline/tools/diagnostic_export_window.py", "rust/baseline/tools/diagnostic_export_receipt.py",
    "rust/baseline/tools/diagnostic_handle_types.py", "rust/baseline/tools/diagnostic_search.py",
    "rust/baseline/tools/accessibility_window.py", "rust/baseline/tools/recognition_window.py",
    "rust/baseline/tools/browser_window.py", "rust/baseline/tools/draft_transfer_inputs.py")
PHASES = (("before_exit", 25), ("after_exit", 25), ("after_new_client", 25), ("cycle", 26))
RESOURCE_KEYS = ("private_bytes", "working_set_bytes", "handles", "gdi", "user_objects", "cpu_100ns")
MAX_ENTRIES = 64


def source_binding(commit):
    require(type(commit) is str and re.fullmatch(r"[0-9a-f]{40}", commit), "exact boundary observer commit")
    pin = json_value(PIN.read_bytes())
    frozen = pin["entry_qualified_sources"] + pin["strict_workload_sources"]
    for row in frozen:
        raw = (ROOT / row["file"]).read_bytes()
        require(row == dict(file=row["file"], bytes=len(raw), sha256=digest(raw)),
                "qualified entry source or original strict workload changed")
    result = []
    for name in sorted(set(SOURCES) | {row["file"] for row in frozen}):
        raw = (ROOT / name).read_bytes()
        require(raw == subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT),
                "boundary observer source differs from committed bytes")
        result.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    return result


def counter_prefix(nonce):
    prefix(nonce, "ENTRY")  # validate the shared nonce without expanding its protocol.
    return "PN_BOUNDARY_" + nonce + "_COUNT"


def commands(nonce):
    # Only the attach inventory and terminal inventory differ from the native
    # entry control. The continuously armed breakpoint body is byte-identical.
    attach = [".expr /s masm", ".inline 0", "version", ".reload /f pianino-neon.exe", "lm o", "~"]
    attach += [f"x user32!{api}" for api in API_ORDER]
    attach.append(f'.printf "{prefix(nonce, "ATTACHED")} %x\\n", @$tpid')
    detach = ["bc *", "bl", f'.printf "{counter_prefix(nonce)} %u\\n", @$t0', "lm o", "~"]
    return (("attach", attach), ("continuous-arm", expected_commands(nonce)[1][1]), ("detach", detach))


def modules(raw):
    physical = lines(raw)
    require(not any("unloaded modules" in line.lower() for line in physical), "inventory is not loaded-only")
    headers = [i for i, line in enumerate(physical) if re.fullmatch(r"start\s+end\s+module name", line)]
    require(len(headers) == 1, "unique loaded module table header required")
    row_pattern = r"(" + HEX + r")\s+(" + HEX + r")\s+([A-Za-z0-9_.-]{1,128})(?:\s+.*)?"
    result = []
    tail = physical[headers[0] + 1:]
    ended = False
    for index, line in enumerate(tail):
        # The attach frame includes CDB's startup break/disassembly before
        # lm o. Only its actual table is module evidence. Both echoed and
        # non-echoed command modes end that table at the thread inventory.
        if line == "~" or re.match(r"[.#]?\s*[0-9]+\s+Id:\s*", line, re.I):
            require(not any(re.fullmatch(row_pattern, value) for value in tail[index:]),
                    "loaded module row outside its table")
            ended = True
            break
        match = re.fullmatch(row_pattern, line)
        require(match is not None, "malformed loaded module table row")
        start, end = number(match[1]), number(match[2])
        require(0 < start < end < 1 << 63 and len(result) < 512, "bounded loaded module range")
        result.append(dict(start=start, end=end, module=match[3]))
    require(ended, "loaded module table lacks thread boundary")
    require(result and len({row["start"] for row in result}) == len(result), "loaded module inventory absent/duplicated")
    result.sort(key=lambda row: row["start"])
    require(all(a["end"] <= b["start"] for a, b in zip(result, result[1:])), "loaded module ranges overlap")
    return result


def threads(raw, pid):
    result = []
    for line in lines(raw):
        match = re.fullmatch(r"[.#]?\s*[0-9]+\s+Id:\s*(" + HEX + r")\.(" + HEX
            + r")\s+Suspend:\s*[0-9]+\s+Teb:?\s*" + HEX + r"\s+Unfrozen(?:\s+.*)?", line, re.I)
        if match:
            require(number(match[1]) == pid and integer(number(match[2]), 1, 0xffffffff), "thread inventory belongs to another process")
            result.append(number(match[2]))
        elif re.search(r"\bId:", line, re.I):
            raise ValueError("unrecognized or frozen debugger thread inventory")
    require(result and len(result) <= 256 and len(set(result)) == len(result), "bounded actual thread inventory absent/duplicated")
    return sorted(result)


def exports(raw):
    result = {}
    for api in API_ORDER:
        found = []
        for line in lines(raw):
            match = re.fullmatch(r"(" + HEX + rf")\s+USER32!{api}(?:\s+.*)?", line, re.I)
            if match: found.append(number(match[1]))
        require(len(found) == 1, "exact actual USER export absent/duplicated")
        result[api] = found[0]
    require(len(set(result.values())) == 4, "USER entry exports alias")
    return result


def containing(address, inventory):
    found = [row for row in inventory if row["start"] <= address < row["end"]]
    require(len(found) == 1, "native caller/stack address outside retained loaded modules")
    return dict(module=found[0]["module"], offset=address - found[0]["start"])


def entry_blocks(stdout, nonce):
    """Keep original complete byte ranges; never join broken native fields."""
    result, start, ordinal, at = [], None, None, 0
    for physical in stdout.splitlines(keepends=True):
        complete = physical.endswith((b"\n", b"\r"))
        if not complete:
            require(b"PN_USER_" not in physical, "partial native entry marker at EOF")
            break
        observed = lines(physical)
        require(len(observed) == 1, "native physical line framing")
        line = observed[0]
        if line.startswith(prefix(nonce, "ENTRY") + " "):
            require(start is None and len(result) < MAX_ENTRIES, "overlapping or unbounded native entry block")
            fields = line.split()
            require(len(fields) >= 3 and fields[1] == str(len(result) + 1), "native entry counter gap")
            start, ordinal = at, len(result) + 1
        if line.startswith(prefix(nonce, "ENTRY_DONE") + " "):
            require(start is not None and line == prefix(nonce, "ENTRY_DONE") + f" {ordinal}", "native entry completion gap")
            end = at + len(physical); raw = stdout[start:end]
            result.append((raw, [start, end])); start = ordinal = None
        at += len(physical)
    require(start is None, "unfinished native API entry/stack")
    return result


def parse_studio_entry(raw, nonce, ordinal, pid, tids, addresses, inventory):
    require(one_marker(raw, nonce, "ENTRY_DONE") == [str(ordinal)], "Studio entry incomplete")
    fields = one_marker(raw, nonce, "ENTRY")
    require(len(fields) == 10 and fields[0] == str(ordinal) and fields[1] in API_ORDER, "Studio entry counter/API differs")
    api = fields[1]
    row = dict(zip(("pid", "tid", "rsp", "rip", "rcx", "rdx", "r8", "return_address"), map(number, fields[2:])))
    require(row["pid"] == pid and row["tid"] in tids and row["rip"] == addresses[api],
            "Studio API entry process/thread/export differs")
    require(integer(row["rsp"], 1, (1 << 63) - 9) and row["rsp"] % 8 == 0, "Studio entry stack pointer differs")
    caller = containing(row["return_address"], inventory)
    stack = parse_stack(raw, nonce, row)
    for frame in stack:
        if frame["return_address"]: containing(frame["return_address"], inventory)
    return dict(ordinal=ordinal, api=api, registers=row,
                caller=dict(caller, basis="bookend loaded-module candidate; lifetime at entry not proven"),
                stack=stack, stack_symbols="display only; no function attribution")


def sample_contract(rows, cycles, pid):
    require(type(rows) is list and len(rows) == len(PHASES), "boundary resources missing/extra")
    previous = -1
    for row, (phase, index) in zip(rows, PHASES):
        expected = cycles["cycles"][25] if phase == "cycle" else cycles["client_transition"][phase]
        require(row.get("phase") == phase and row.get("index") == index and row.get("pid") == pid
                and integer(row.get("at_ns"), previous + 1), "boundary resource phase/process/order differs")
        require(row.get("strict_sample") == {key: expected[key] for key in row["strict_sample"]}
                and set(row["strict_sample"]) == set(RESOURCE_KEYS) | {"providers", "handle_types"},
                "boundary sample differs from actual strict-cycle record")
        direct = row.get("direct_sample")
        require(type(direct) is dict and set(direct) == set(RESOURCE_KEYS)
                and all(integer(value) for value in direct.values()) and direct["private_bytes"] > 0,
                "bounded direct owned-process resource sample absent")
        previous = row["at_ns"]


def resource_point(row, process):
    require(type(row) is dict and set(row) == {"pid", "created_filetime", "at_ns", "resources"}
            and row["pid"] == process["pid"] and row["created_filetime"] == process["created_filetime"]
            and integer(row["at_ns"], 1), "owned direct resource point identity/time differs")
    require(type(row["resources"]) is dict and set(row["resources"]) == set(RESOURCE_KEYS)
            and all(integer(value) for value in row["resources"].values()) and row["resources"]["private_bytes"] > 0,
            "owned direct resource point counters differ")


def verify(folder, commit, exe):
    folder = Path(folder).resolve(strict=True); root = folder / "user-entry-window"
    report = json_value((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("capture_completed") is True
            and report.get("studio_executed") is True and report.get("cleanup_errors") == []
            and report.get("job_closed") is True and "failure" not in report
            and all(report.get(flag) is False for flag in FALSE_FLAGS),
            "Studio boundary capture incomplete/overstated")
    require(report.get("commit") == commit and report.get("source_files") == source_binding(commit), "Studio entry source binding")
    origin = verify_origin(folder.parent.parent, commit)
    require(digest(Path(exe).read_bytes()) == origin["binaries"]["pianino-neon.exe"]["sha256"], "different matrix PE supplied")
    # This existing diagnostic mode validates all 50 cycles and recomputes the
    # original strict screen while retaining its real PASS/FAIL. It never admits it.
    strict = verify_cycles(folder, commit, exe, diagnose=True)
    cycles = json_value((folder / "cycles.json").read_bytes())
    process = report["process"]; pid = cycles["process"]["pid"]
    require(process.get("pid") == pid and process.get("hwnd") == cycles["process"]["hwnd"]
            and process.get("image_sha256") == cycles["exe_sha256"] and integer(process.get("created_filetime"), 1)
            and process.get("created_filetime_after_capture") == process["created_filetime"]
            and process.get("exit_code") == 0 and process.get("debugger_detached") is True,
            "retained Studio process identity or normal exit differs")
    require(report.get("binary_origin") == origin and report.get("debugger_exit_code") == 0
            and report.get("debugger", {}).get("installed_only") is True
            and report.get("capture_kind") == "continuous-hardware-api-entries", "Studio entry observer mode differs")
    sample_contract(report.get("samples"), cycles, pid)
    captures = report.get("captures")
    require(type(captures) is list and len(captures) == 3, "Studio entry probes interrupted/rearmed")
    nonce = report["nonce"]
    support = report.get("supporting_files")
    require(type(support) is list and len(support) == 3 and {row.get("file") for row in support}
            == {"debugger-version.txt", "cdb.stdout.raw", "cdb.commands.jsonl"}, "Studio debugger evidence inventory")
    files = {row["file"]: checked(root, row, 8 * 1024 * 1024) for row in support}
    stdout = files["cdb.stdout.raw"]; expected_wire, raw_frames = [], []
    for ordinal, (capture, (label, body)) in enumerate(zip(captures, commands(nonce)), 1):
        require(capture.get("ordinal") == ordinal and capture.get("label") == label, "Studio debugger phase order")
        expected = "\n".join([f'.echo {prefix(nonce, "BEGIN")} {ordinal}', *body,
                             f'.echo {prefix(nonce, "END")} {ordinal}', ""])
        require(checked(root, capture["command"]).decode("ascii") == expected, "Studio debugger command changed authority")
        raw = checked(root, capture["reply"]); raw_frames.append(raw)
        bounds = [line for line in lines(raw) if re.match(r"^PN_USER_[0-9a-f]{32}_(?:BEGIN|END)(?:\s|$)", line)]
        require(bounds == [prefix(nonce, "BEGIN") + f" {ordinal}", prefix(nonce, "END") + f" {ordinal}"], "Studio debugger command framing")
        if ordinal > 1: expected_wire.extend([expected, "g\n" if ordinal == 2 else "qd\n"])
    before_modules, after_modules = modules(raw_frames[0]), modules(raw_frames[2])
    before_threads, after_threads = threads(raw_frames[0], pid), threads(raw_frames[2], pid)
    require(process.get("main_tid") in before_threads, "owned main-window thread absent from actual debugger inventory")
    require(one_marker(raw_frames[0], nonce, "ATTACHED") == [f"{pid:x}"], "debugger attached to another Studio")
    addresses = exports(raw_frames[0])
    studio_images = [[row for row in inventory if row["module"].lower().replace("-", "_") == "pianino_neon"]
                     for inventory in (before_modules, after_modules)]
    require(len(studio_images[0]) == len(studio_images[1]) == 1 and studio_images[0] == studio_images[1]
            and studio_images[0][0]["end"] - studio_images[0][0]["start"] == image_size(Path(exe).read_bytes()),
            "actual loaded Studio PE range differs from retained matrix image")
    require(all(containing(address, before_modules)["module"].lower() == "user32" for address in addresses.values()),
            "actual USER entry export outside loaded USER32")
    armed = breakpoint_rows(raw_frames[1]); require(len(armed) == 4, "Studio four actual hardware probes missing")
    for slot, (line, api) in enumerate(zip(armed, API_ORDER)):
        match = re.match(rf"^{slot}\s+e\s+({HEX})\s+e\s+1\s+0001\s+\(0001\)\s+0:\*\*\*\*\s+USER32!{api}(?:\s|$)", line, re.I)
        require(match is not None and number(match[1]) == addresses[api], "Studio actual breakpoint slot/address/type differs")
    require(not breakpoint_rows(raw_frames[2]), "Studio probes remained armed at detach")
    final_count = [line.split()[-1] for line in lines(raw_frames[2]) if line.startswith(counter_prefix(nonce) + " ")]
    require(len(final_count) == 1 and re.fullmatch(r"0|[1-9][0-9]*", final_count[0]), "actual final entry counter absent/invalid")
    blocks = entry_blocks(stdout, nonce)
    require(int(final_count[0]) == len(blocks), "automatic entry count differs from complete stdout")
    inventory = {tuple(row.values()): row for row in before_modules + after_modules}
    module_rows = list(inventory.values())
    # Identical ranges seen twice are one module; changed/reused ranges are
    # ambiguous and refuse caller attribution instead of choosing a name.
    values = sorted(module_rows, key=lambda row: row["start"])
    require(all(a["end"] <= b["start"] for a, b in zip(values, values[1:])), "ambiguous module lifetime/range across capture")
    entries = [parse_studio_entry(raw, nonce, i, pid, set(before_threads) | set(after_threads), addresses, values)
               for i, (raw, _) in enumerate(blocks, 1)]
    spans = [(captures[0]["span"], raw_frames[0]), (captures[1]["span"], raw_frames[1]),
             *((span, raw) for raw, span in blocks), (captures[2]["span"], raw_frames[2])]
    previous = 0
    for span, raw in spans:
        require(type(span) is list and len(span) == 2 and integer(span[0], previous, len(stdout))
                and integer(span[1], span[0] + 1, len(stdout)) and stdout[span[0]:span[1]] == raw,
                "Studio capture gap/overlap or changed complete-stream span")
        previous = span[1]
    wire = [json_value(row) for row in files["cdb.commands.jsonl"].splitlines()]
    require(len(wire) == len(expected_wire) == 4, "Studio continuous capture has extra debugger input")
    previous = -1
    for row, expected in zip(wire, expected_wire):
        require(set(row) == {"at_ns", "command"} and integer(row["at_ns"], previous + 1)
                and row["command"] == expected, "Studio debugger actual input/time order differs")
        previous = row["at_ns"]
    for name in ("armed_resource_baseline", "detached_resources"):
        resource_point(report[name], process)
    samples = report["samples"]
    require(samples[0]["at_ns"] < wire[0]["at_ns"] < wire[1]["at_ns"]
            < report["armed_resource_baseline"]["at_ns"] < samples[1]["at_ns"]
            < samples[2]["at_ns"] < samples[3]["at_ns"] < wire[2]["at_ns"]
            < wire[3]["at_ns"] < report["detached_resources"]["at_ns"],
            "capture arm/disarm does not enclose the actual client boundary resource observations")
    all_lines = lines(stdout)
    require(all(not line.startswith("PN_USER_") or line.startswith("PN_USER_" + nonce + "_") for line in all_lines)
            and all(not line.startswith("PN_BOUNDARY_") or line.startswith(counter_prefix(nonce) + " ") for line in all_lines)
            and not any(line.startswith(prefix(nonce, "RETURN") + " ") for line in all_lines), "foreign/return capture in entry-only Studio stream")
    return dict(schema=SCHEMA, commit=commit, diagnostic_only=True, continuous_capture_checked=True,
        binary_origin=origin, entry_events=entries, observed_api_entry_count=len(entries),
        scope="aggregate before client.finish25 through first cycle26; four APIs only",
        threads_before=before_threads, threads_after=after_threads,
        thread_ids_added=sorted(set(after_threads) - set(before_threads)),
        thread_ids_missing=sorted(set(before_threads) - set(after_threads)),
        thread_inventory_scope="observed numeric IDs, including debugger intervention; not retained thread lifetimes",
        modules_before=before_modules, modules_after=after_modules,
        resources=samples, armed_resource_baseline=report["armed_resource_baseline"],
        detached_resources=report["detached_resources"], strict_screen_passed=strict["strict_screen_passed"],
        strict_screen=strict, per_subphase_entry_attribution=False, studio_executed=True,
        zero_entries_mean="no recorded entries in this limited observer; never proof of API or USER-allocation absence",
        **dict.fromkeys(FALSE_FLAGS, False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("folder", "commit", "exe"): parser.add_argument(name)
    args = parser.parse_args()
    print(json.dumps(verify(args.folder, args.commit, args.exe), indent=2))
