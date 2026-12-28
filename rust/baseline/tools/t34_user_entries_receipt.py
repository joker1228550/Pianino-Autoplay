#!/usr/bin/env python3
"""Read the continuous four-API entry control; never infer returned objects.

Only two pre-existing retained fixture owners and serialized calls are covered.
This reader reuses the already qualified raw-field/stack parser, independently
reconstructs the new debugger commands, and does not import its observer.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess

from t34_user_receipt import (APIS, HEX, MAX_FRAME, PLAN, checked, digest, fixture_ready,
    image_size, integer, json_value, lines, one_marker, parse_entry, parse_stack,
    prefix, require)

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.t34-user-entries.control.v1"
API_ORDER = ("CreateMenu", "DestroyMenu", "CreateAcceleratorTableW", "DestroyAcceleratorTable")
FALSE_FLAGS = ("returned_values_observed", "allocation_lifetimes_attributed", "studio_executed",
    "studio_attribution_proven", "strict_t34_accepted", "concurrent_capture_qualified",
    "new_thread_capture_qualified", "kernel_adapter_qualified", "numeric_reuse_qualified")
SOURCES = ("rust/baseline/tools/t34_user_fixture.rs", "rust/baseline/tools/t34_user_observer.py",
    "rust/baseline/tools/t34_user_receipt.py", "rust/baseline/tools/test_t34_user_receipt.py",
    "rust/baseline/tools/t34_user_entries_window.py", "rust/baseline/tools/t34_user_entries_receipt.py",
    "rust/baseline/tools/test_t34_user_entries_receipt.py", ".github/workflows/pianino-t34-user-entries.yml")


def source_binding(commit):
    require(type(commit) is str and re.fullmatch(r"[0-9a-f]{40}", commit), "exact entry-control commit")
    result = []
    for name in SOURCES:
        raw = (ROOT / name).read_bytes()
        recorded = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT)
        require(raw == recorded, "entry-control source differs from committed bytes")
        result.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    return result


def fixture_contract(ready, replies, entries, done):
    """Validate independent fixture probes, without inventing return registers."""
    require(len(replies) == len(entries) == len(PLAN), "entry-control fixture call count")
    live, created, previous = {}, 0, -1
    baseline = ready["user_baseline"]
    for ordinal, ((lane, operation, slot), row, entry) in enumerate(zip(PLAN, replies, entries), 1):
        require(row.get("ordinal") == ordinal and row.get("lane") == lane and row.get("operation") == operation
                and row.get("slot") == slot and row.get("tid") == ready["owner_tids"][lane]
                and row.get("user_before") == baseline + len(live)
                and integer(row.get("elapsed_ns"), previous + 1), "fixture call/owner/baseline differs")
        previous = row["elapsed_ns"]
        if operation.endswith("_create"):
            handle = row.get("handle")
            require(integer(handle, 1) and row.get("result") == handle and row.get("valid") is True
                    and row.get("probe") == 1 and handle not in [value[1] for value in live.values()],
                    "fixture did not independently probe a distinct live object")
            if operation == "accelerator_create":
                require(entry["rcx"] > 0 and entry["rcx"] % 4 == 0 and entry["rdx"] == 1,
                        "actual accelerator entry buffer differs")
            live[slot] = (lane, handle); created += 1
        elif operation.endswith("_destroy"):
            require(slot in live and live[slot][0] == lane, "destroy belongs to a different fixture owner")
            _, handle = live.pop(slot)
            require(row.get("handle") == entry["rcx"] == handle and row.get("result") == 1
                    and row.get("valid") is False and row.get("probe") == (-1 if operation == "menu_destroy" else 0),
                    "actual destroy entry differs from independent object invalidity")
        else:
            require(row.get("handle") == row.get("result") == entry["rcx"] == row.get("probe") == 0
                    and row.get("valid") is False, "actual invalid destroy fixture differs")
        require(row.get("user_after") == baseline + len(live)
                and row.get("remaining") == sum(owner == lane for owner, _ in live.values()),
                "fixture native USER balance/owner count differs")
    require(not live and created == 5 and done == dict(done=True, operations=len(PLAN), owners_joined=2,
            user_before_join=baseline, user_after_join=done.get("user_after_join"))
            and integer(done.get("user_after_join"), 0, baseline), "fixture owners/objects did not finish")
    return created


def expected_commands(nonce):
    """Independent reconstruction: all four entry probes stay armed until detach."""
    def quote(value):
        return '"' + value.replace("\\", "\\\\").replace('"', '\\"') + '"'
    arm = [".expr /s masm", "bc *", "r @$t0 = 0"]
    for slot, api in enumerate(API_ORDER):
        action = ('r @$t0 = @$t0 + 1; '
            f'.printf "{prefix(nonce, "ENTRY")} %u {api} %x %x %p %p %p %p %p %p\\n", '
            '@$t0, @$tpid, @$tid, @rsp, @rip, @rcx, @rdx, @r8, poi(@rsp); '
            f'.echo {prefix(nonce, "STACK")}; knL 0x40; '
            f'.printf "{prefix(nonce, "ENTRY_DONE")} %u\\n", @$t0; gc')
        arm.append(f"ba{slot} e1 user32!{api} " + quote(action))
    arm.append("bl")
    return (("attach", [".expr /s masm", ".inline 0", "version", ".reload /f t34_user_fixture.exe",
              "lm m t34_user_fixture", f'.printf "{prefix(nonce, "ATTACHED")} %x\\n", @$tpid']),
            ("continuous-arm", arm), ("detach", ["bc *", "bl"]))


def breakpoint_rows(raw):
    found = []
    for line in lines(raw):
        if re.match(r"^[0-9]+\s+[ed]\s+", line):
            found.append(line)
    return found


def capture_contract(root, report, ready, image):
    captures = report.get("captures")
    require(type(captures) is list and len(captures) == 3, "continuous probe was rearmed or interrupted")
    support = report.get("supporting_files")
    require(type(support) is list and len(support) == 3
            and {row.get("file") for row in support} == {"debugger-version.txt", "cdb.stdout.raw", "cdb.commands.jsonl"},
            "entry-control supporting inventory")
    files = {row["file"]: checked(root, row, 8 * 1024 * 1024) for row in support}
    stdout, expected_wire, spans = files["cdb.stdout.raw"], [], []
    nonce = report["nonce"]
    for ordinal, (capture, (label, body)) in enumerate(zip(captures, expected_commands(nonce)), 1):
        require(capture.get("ordinal") == ordinal and capture.get("label") == label, "continuous probe phase order")
        expected = "\n".join([f'.echo {prefix(nonce, "BEGIN")} {ordinal}', *body,
                             f'.echo {prefix(nonce, "END")} {ordinal}', ""])
        require(checked(root, capture["command"]).decode("ascii") == expected,
                "continuous hardware command changed authority or disarmed an entry probe")
        raw = checked(root, capture["reply"]); observed = lines(raw)
        bounds = [line for line in observed if re.match(r"^PN_USER_[0-9a-f]{32}_(?:BEGIN|END)(?:\s|$)", line)]
        require(bounds == [prefix(nonce, "BEGIN") + f" {ordinal}", prefix(nonce, "END") + f" {ordinal}"],
                "continuous command framing")
        spans.append((capture["span"], raw))
        if label == "attach":
            require(one_marker(raw, nonce, "ATTACHED") == [f'{ready["pid"]:x}'], "entry debugger attached to another process")
            modules = []
            for line in observed:
                match = re.fullmatch(r"(" + HEX + r")\s+(" + HEX + r")\s+t34_user_fixture(?:\s+.*)?", line)
                if match: modules.append(tuple(int(match[i].replace("`", ""), 16) for i in (1, 2)))
            require(modules == [image], "continuous control module differs")
            continue
        expected_wire.append(expected)
        if label == "continuous-arm":
            actual = breakpoint_rows(raw)
            require(len(actual) == 4, "four actual hardware probes were not continuously armed")
            for slot, (line, api) in enumerate(zip(actual, API_ORDER)):
                match = re.match(rf"^{slot}\s+e\s+({HEX})\s+e\s+1\s+0001\s+\(0001\)\s+0:\*\*\*\*\s+USER32!{api}(?:\s|$)", line, re.I)
                require(match is not None and int(match[1].replace("`", ""), 16) == ready["apis"][api],
                        "actual hardware probe slot/address/type differs")
            expected_wire.append("g\n")
            spans.extend((call["span"], checked(root, call["entry"])) for call in report["calls"])
        else:
            require(not breakpoint_rows(raw), "entry probes remained armed at detach")
            expected_wire.append("qd\n")
    wire = [json_value(row) for row in files["cdb.commands.jsonl"].splitlines()]
    require(len(wire) == len(expected_wire) == 4, "continuous observation has extra debugger input")
    previous = -1
    for row, command in zip(wire, expected_wire):
        require(set(row) == {"at_ns", "command"} and integer(row["at_ns"], previous + 1)
                and row["command"] == command, "continuous debugger input/order differs")
        previous = row["at_ns"]
    previous = 0
    for span, raw in spans:
        require(type(span) is list and len(span) == 2 and integer(span[0], previous, len(stdout))
                and integer(span[1], span[0] + 1, len(stdout)) and stdout[span[0]:span[1]] == raw,
                "continuous native observation missing/reordered in complete stdout")
        previous = span[1]
    # Full output, not selected snippets, must contain exactly these entries.
    all_lines = lines(stdout)
    require(all(not line.startswith("PN_USER_") or line.startswith("PN_USER_" + nonce + "_") for line in all_lines),
            "foreign continuous trace marker")
    actual_entries = [line.split()[1:3] for line in all_lines if line.startswith(prefix(nonce, "ENTRY") + " ")]
    require(actual_entries == [[str(i), APIS[operation]] for i, (_, operation, _) in enumerate(PLAN, 1)],
            "missing or additional automatic API-entry event")
    require(sum(line.startswith(prefix(nonce, "ENTRY_DONE") + " ") for line in all_lines) == len(PLAN)
            and sum(line == prefix(nonce, "STACK") for line in all_lines) == len(PLAN)
            and not any(line.startswith(prefix(nonce, "RETURN") + " ") for line in all_lines),
            "continuous entry trace incomplete or mixed with return capture")


def verify(root, commit):
    root = Path(root).resolve(strict=True)
    report = json_value((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("status") == "complete"
            and report.get("entry_control_qualified") is True and report.get("execution_completed") is True
            and report.get("cleanup_errors") == [] and report.get("job_closed") is True and "failure" not in report
            and all(report.get(flag) is False for flag in FALSE_FLAGS), "continuous entry control incomplete/overstated")
    require(report.get("commit") == commit and report.get("source_files") == source_binding(commit),
            "continuous entry-control exact source binding")
    process = report["process"]
    require(process.get("exit_code") == 0 and process.get("debugger_detached") is True
            and type(process.get("args")) is list and len(process["args"]) == 2
            and process["args"][1] == "--owned-user-fixture-v1"
            and Path(process["args"][0].replace("\\", "/")).name == "t34_user_fixture.exe", "continuous control owned normal exit")
    exe = checked(root, report["fixture_exe"], 32 * 1024 * 1024)
    require(digest(exe) == process.get("image_sha256"), "continuous control retained image differs")
    fixture = [json_value(line) for line in checked(root, report["fixture_transcript"]).splitlines()]
    require(len(fixture) == len(PLAN) + 2, "continuous fixture transcript count")
    ready = fixture_ready(fixture[0], process["pid"])
    require(process.get("created_filetime") == ready["created_filetime"], "continuous fixture retained birth differs")
    image = (ready["image_base"], ready["image_base"] + image_size(exe))
    require(type(report.get("calls")) is list and len(report["calls"]) == len(PLAN), "continuous native entries missing")
    entries = []
    for ordinal, (call, (lane, operation, _)) in enumerate(zip(report["calls"], PLAN), 1):
        api = APIS[operation]
        require(call.get("ordinal") == ordinal and call.get("api") == api, "continuous API event order differs")
        raw = checked(root, call["entry"])
        entry = parse_entry(raw, report["nonce"], ordinal, api, ready["pid"], ready["owner_tids"][lane], ready["apis"][api], image)
        parse_stack(raw, report["nonce"], entry)
        entries.append(entry)
    created = fixture_contract(ready, fixture[1:-1], entries, fixture[-1])
    capture_contract(root, report, ready, image)
    require(report.get("capture_kind") == "continuous-hardware-api-entries" and report.get("debugger_exit_code") == 0
            and report.get("debugger", {}).get("installed_only") is True, "continuous debugger mode differs")
    return dict(schema=SCHEMA, commit=commit, continuous_entry_control_qualified=True,
        observed_api_entries=len(entries), retained_existing_owner_threads=2, continuously_armed_apis=list(API_ORDER),
        independently_probed_fixture_objects=created, scope="serialized existing fixture owners; entry events only",
        **dict.fromkeys(FALSE_FLAGS, False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path); parser.add_argument("commit")
    args = parser.parse_args()
    print(json.dumps(verify(args.root, args.commit), indent=2))
