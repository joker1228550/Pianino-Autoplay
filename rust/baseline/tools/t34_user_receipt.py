"""Independent owned-USER fixture readback; never authorizes Studio capture.

The serial, two-owner fixture qualifies only four listed USER APIs. Kernel
allocator tracing, arbitrary concurrency and numeric reuse stay unqualified.
No imports from the observer, product runtime or historical allocation ledger.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import subprocess

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.t34-owned-user.native.v1"
APIS = {"menu_create": "CreateMenu", "menu_destroy": "DestroyMenu", "menu_invalid": "DestroyMenu",
        "accelerator_create": "CreateAcceleratorTableW", "accelerator_destroy": "DestroyAcceleratorTable",
        "accelerator_invalid": "DestroyAcceleratorTable"}
PLAN = ((0, "menu_create", 1), (1, "menu_create", 2),
        (0, "accelerator_create", 3), (1, "accelerator_create", 4),
        (1, "menu_destroy", 2), (0, "accelerator_destroy", 3),
        (0, "menu_destroy", 1), (1, "accelerator_destroy", 4),
        (1, "menu_create", 5), (1, "menu_destroy", 5),
        (0, "menu_invalid", 0), (1, "accelerator_invalid", 0))
SOURCES = ("rust/baseline/tools/t34_user_fixture.rs", "rust/baseline/tools/t34_user_observer.py",
           "rust/baseline/tools/t34_user_receipt.py", "rust/baseline/tools/test_t34_user_receipt.py",
           ".github/workflows/pianino-t34-user-fixture.yml")
FALSE_FLAGS = ("studio_executed", "studio_attribution_proven", "strict_t34_accepted",
               "kernel_adapter_qualified", "concurrent_capture_qualified", "numeric_reuse_qualified")
MAX_FRAME = 256 * 1024
HEX = r"[0-9a-fA-F`]+"
PROMPT = re.compile(r"^\s*[0-9]+:[0-9a-fA-F]+>\s*")
BAD = re.compile(r"(?im)(?:syntax error|unrecognized command|unknown command|numeric expression missing|"
                 r"operand error|could not (?:resolve|insert)|unable to (?:resolve|insert|read)|"
                 r"couldn't resolve|no runnable debuggees|too many data breakpoints|"
                 r"warning:.*(?:stack|unwind)|following frames may be wrong)")


def require(value, reason):
    if not value:
        raise ValueError(reason)


def integer(value, low=0, high=(1 << 64) - 1):
    return type(value) is int and low <= value <= high


def json_value(raw):
    def pairs(rows):
        out = {}
        for key, value in rows:
            require(key not in out, "duplicate JSON key")
            out[key] = value
        return out
    def bad(value):
        raise ValueError("non-finite JSON number: " + value)
    return json.loads(raw, object_pairs_hook=pairs, parse_constant=bad)


def digest(raw):
    return sha256(raw).hexdigest()


def checked(root, row, limit=MAX_FRAME):
    require(type(row) is dict and set(row) == {"file", "bytes", "sha256"}, "file receipt fields")
    name = row["file"]
    require(type(name) is str and re.fullmatch(r"[A-Za-z0-9_.-]+", name) and name not in (".", ".."), "file scope")
    path = root / name
    require(path.is_file() and not path.is_symlink() and integer(row["bytes"], 1, limit), "missing/bounded file")
    raw = path.read_bytes()
    require(len(raw) == row["bytes"] and digest(raw) == row["sha256"], "retained file changed")
    return raw


def source_binding(commit):
    require(type(commit) is str and re.fullmatch(r"[0-9a-f]{40}", commit), "exact source commit")
    rows = []
    for name in SOURCES:
        raw = (ROOT / name).read_bytes()
        require(raw == subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT), "dirty fixture source: " + name)
        rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    return rows


def number(text):
    require(re.fullmatch(HEX, text) is not None, "native hexadecimal field")
    return int(text.replace("`", ""), 16)


def lines(raw):
    require(type(raw) is bytes and 0 < len(raw) <= MAX_FRAME and not BAD.search(raw.decode("latin-1")), "native frame refused")
    result = []
    for value in raw.decode("latin-1").splitlines(keepends=True):
        # A pipe read may stop in the middle of a printed marker or prompt.
        # Only complete native output lines carry observation authority.
        if not value.endswith(("\r", "\n")): continue
        for _ in range(16):
            match = PROMPT.match(value)
            if match is None: break
            value = value[match.end():]
        require(PROMPT.match(value) is None, "native prompt nesting bound")
        result.append(value.strip())
    return result


def prefix(nonce, kind):
    require(type(nonce) is str and re.fullmatch(r"[0-9a-f]{32}", nonce), "capture nonce")
    require(kind in ("BEGIN", "END", "ENTRY", "RETURN", "ENTRY_DONE", "RETURN_DONE", "STACK", "ATTACHED"), "native marker kind")
    return "PN_USER_" + nonce + "_" + kind


def one_marker(raw, nonce, kind):
    expected = prefix(nonce, kind)
    found = [row for row in lines(raw) if row.startswith(expected + " ")]
    require(len(found) == 1, "native " + kind + " absent or duplicated")
    require(all(not row.startswith("PN_USER_") or row.startswith("PN_USER_" + nonce + "_") for row in lines(raw)), "foreign capture marker")
    return found[0].split()[1:]


def parse_entry(raw, nonce, ordinal, api, pid, tid, api_address, image):
    require(one_marker(raw, nonce, "ENTRY_DONE") == [str(ordinal)], "native entry record incomplete")
    fields = one_marker(raw, nonce, "ENTRY")
    require(len(fields) == 10 and fields[:2] == [str(ordinal), api], "native entry ordinal/API")
    row = dict(zip(("pid", "tid", "rsp", "rip", "rcx", "rdx", "r8", "return_address"), map(number, fields[2:])))
    require(row["pid"] == pid and row["tid"] == tid and row["rip"] == api_address,
            "native entry owner/API address")
    require(integer(row["rsp"], 1, (1 << 63) - 9) and row["rsp"] % 8 == 0
            and image[0] <= row["return_address"] < image[1], "native entry stack/caller image")
    return row


def parse_return(raw, nonce, ordinal, api, entry):
    require(one_marker(raw, nonce, "RETURN_DONE") == [str(ordinal)], "native return record incomplete")
    fields = one_marker(raw, nonce, "RETURN")
    require(len(fields) == 7 and fields[:2] == [str(ordinal), api], "native return ordinal/API")
    row = dict(zip(("pid", "tid", "rsp", "rip", "result"), map(number, fields[2:])))
    require(row["pid"] == entry["pid"] and row["tid"] == entry["tid"]
            and row["rsp"] == entry["rsp"] + 8 and row["rip"] == entry["return_address"],
            "return belongs to a different call/thread/stack")
    return row


def parse_stack(raw, nonce, entry):
    rows = lines(raw)
    marker = prefix(nonce, "STACK")
    require(rows.count(marker) == 1, "stack marker")
    frames = []
    pattern = re.compile(r"^(" + HEX + r")\s+(" + HEX + r")\s+(" + HEX + r")\s+(.+)$")
    for row in rows[rows.index(marker) + 1:]:
        match = pattern.fullmatch(row)
        if not match: continue
        index, sp, ret = (number(match[n]) for n in (1, 2, 3))
        require(index == len(frames) and len(frames) < 64 and sp >= entry["rsp"]
                and (not frames or sp > frames[-1]["sp"])
                and integer(ret, 0, (1 << 63) - 1) and len(match[4]) <= 512, "unreliable native stack")
        frames.append(dict(index=index, sp=sp, return_address=ret, display=match[4]))
    require(len(frames) >= 2 and frames[0]["sp"] == entry["rsp"]
            and frames[0]["return_address"] == entry["return_address"]
            and frames[-1]["return_address"] == 0, "native stack does not bind caller or terminate")
    return frames


def fixture_ready(row, pid):
    require(row.get("schema") == "pianino.owned-user-fixture.v1" and row.get("ready") is True
            and row.get("pid") == pid and integer(pid, 1, 0xffffffff), "fixture process bootstrap")
    tids = row.get("owner_tids")
    require(type(tids) is list and len(tids) == len(set(tids)) == 2
            and all(integer(tid, 1, 0xffffffff) for tid in tids)
            and integer(row.get("main_tid"), 1, 0xffffffff) and row["main_tid"] not in tids,
            "fixture owner threads")
    require(integer(row.get("created_filetime"), 1) and integer(row.get("image_base"), 1, (1 << 63) - 1)
            and integer(row.get("user_baseline"), 0, 18000), "fixture native identity/baseline")
    require(type(row.get("apis")) is dict and set(row["apis"]) == set(APIS.values())
            and all(integer(address, 1, (1 << 63) - 1) for address in row["apis"].values()), "fixture actual exports")
    return row


def lifecycle(ready, replies, traces):
    require(len(replies) == len(traces) == len(PLAN), "incomplete actual fixture calls")
    live, seen, generations, time_before = {}, set(), [], -1
    baseline = ready["user_baseline"]
    for ordinal, ((lane, operation, slot), row, trace) in enumerate(zip(PLAN, replies, traces), 1):
        require(row.get("ordinal") == ordinal and row.get("lane") == lane and row.get("operation") == operation
                and row.get("slot") == slot and row.get("tid") == ready["owner_tids"][lane], "fixture plan/thread/call mismatch")
        entry, returned = trace["entry"], trace["returned"]
        require(entry["tid"] == row["tid"] and returned["result"] == row.get("result")
                and integer(row.get("handle")) and type(row.get("valid")) is bool
                and type(row.get("probe")) is int and integer(row.get("elapsed_ns"), time_before + 1),
                "fixture/native returned result differs")
        time_before = row["elapsed_ns"]
        require(row.get("user_before") == baseline + len(live), "USER objects changed outside observed calls")
        if operation.endswith("_create"):
            handle = row["handle"]
            require(handle > 0 and returned["result"] == handle and row["valid"] and row["probe"] == 1
                    and handle not in {g["handle"] for g in live.values()} and slot not in live,
                    "creation lacks a distinct live native object")
            if operation == "accelerator_create":
                require(entry["rcx"] != 0 and entry["rcx"] % 4 == 0 and entry["rdx"] == 1,
                        "actual aligned accelerator table arguments")
            generation = dict(slot=slot, lane=lane, handle=handle, create=ordinal, reused_value=handle in seen)
            seen.add(handle); live[slot] = generation; generations.append(generation)
        elif operation.endswith("_destroy"):
            generation = live.pop(slot, None)
            require(generation is not None and generation["lane"] == lane and generation["handle"] == row["handle"]
                    and entry["rcx"] == row["handle"] and returned["result"] != 0 and not row["valid"]
                    and row["probe"] == (-1 if operation == "menu_destroy" else 0), "destruction/invalidity lacks original owner")
            generation["destroy"] = ordinal
        else:
            require(slot == row["handle"] == entry["rcx"] == returned["result"] == row["probe"] == 0
                    and row["valid"] is False, "invalid native destroy was accepted")
        require(row.get("user_after") == baseline + len(live)
                and row.get("remaining") == sum(g["lane"] == lane for g in live.values()), "native USER balance differs")
    require(not live and all("destroy" in generation for generation in generations), "unreleased USER object")
    return generations


def image_size(raw):
    require(len(raw) >= 512 and raw[:2] == b"MZ", "fixture PE image")
    pe = struct.unpack_from("<I", raw, 60)[0]
    require(pe + 88 <= len(raw) and raw[pe:pe + 4] == b"PE\0\0"
            and struct.unpack_from("<H", raw, pe + 4)[0] == 0x8664
            and struct.unpack_from("<H", raw, pe + 24)[0] == 0x20b, "fixture x64 PE")
    size = struct.unpack_from("<I", raw, pe + 80)[0]
    require(0 < size <= 64 * 1024 * 1024, "fixture image bound")
    return size


def capture_contract(root, report, ready, traces, image):
    """Bind every accepted observation to the actual bounded CDB byte stream.

    Check the transmitted command text independently. A software breakpoint,
    target call/write, missing disarm or extra command cannot be relabelled as
    the qualified hardware protocol by changing a report flag.
    """
    nonce = report["nonce"]
    captures = report.get("captures")
    require(type(captures) is list and len(captures) == 2 + 4 * len(PLAN), "debugger command inventory")
    support = report.get("supporting_files")
    require(type(support) is list and len(support) == 3
            and {row.get("file") for row in support} == {"debugger-version.txt", "cdb.stdout.raw", "cdb.commands.jsonl"},
            "debugger supporting evidence inventory")
    files = {row["file"]: checked(root, row, 8 * 1024 * 1024) for row in support}
    stdout = files["cdb.stdout.raw"]
    wire = [json_value(row) for row in files["cdb.commands.jsonl"].splitlines()]

    def quoted(value):
        return '"' + value.replace("\\", "\\\\").replace('"', '\\"') + '"'

    wanted = [("attach", [".expr /s masm", ".inline 0", "version", ".reload /f t34_user_fixture.exe", "lm m t34_user_fixture",
        f'.printf "{prefix(nonce, "ATTACHED")} %x\\n", @$tpid'])]
    for ordinal, ((_, operation, _), trace) in enumerate(zip(PLAN, traces), 1):
        api = APIS[operation]
        entry_text = (f'.printf "{prefix(nonce, "ENTRY")} {ordinal} {api} %x %x %p %p %p %p %p %p\\n", '
                      '@$tpid, @$tid, @rsp, @rip, @rcx, @rdx, @r8, poi(@rsp); '
                      f'.echo {prefix(nonce, "ENTRY_DONE")} {ordinal}')
        result = "@rax" if operation.endswith("_create") else "@eax"
        returned_text = (f'.printf "{prefix(nonce, "RETURN")} {ordinal} {api} %x %x %p %p %p\\n", '
                         '@$tpid, @$tid, @rsp, @rip, ' + result + '; '
                         f'.echo {prefix(nonce, "RETURN_DONE")} {ordinal}')
        wanted.extend(((f"arm-{ordinal}", [".expr /s masm", "bc *", f"ba0 e1 user32!{api} " + quoted(entry_text), "bl"]),
                       (f"stack-{ordinal}", [".inline 0", ".echo " + prefix(nonce, "STACK"), "knL 0x40"]),
                       (f"return-{ordinal}", ["bc *", f'ba0 e1 0x{trace["entry"]["return_address"]:x} ' + quoted(returned_text), "bl"]),
                       (f"clear-{ordinal}", ["bc *", "bl"])))
    wanted.append(("detach", ["bc *", "bl"]))
    transmitted, ordered_spans = [], []
    for index, (capture, (label, body)) in enumerate(zip(captures, wanted), 1):
        require(capture.get("ordinal") == index and capture.get("label") == label, "debugger phase order")
        expected = "\n".join([f'.echo {prefix(nonce, "BEGIN")} {index}', *body,
                              f'.echo {prefix(nonce, "END")} {index}', ""])
        command = checked(root, capture["command"]).decode("ascii")
        require(command == expected, "debugger command changed authority or breakpoint kind")
        raw = checked(root, capture["reply"])
        observed = lines(raw)
        bounds = [line for line in observed if re.match(r"^PN_USER_[0-9a-f]{32}_(?:BEGIN|END)(?:\s|$)", line)]
        require(bounds == [prefix(nonce, "BEGIN") + f" {index}", prefix(nonce, "END") + f" {index}"], "debugger command framing")
        ordered_spans.append((capture["span"], raw))
        if label == "attach":
            require(one_marker(raw, nonce, "ATTACHED") == [f'{ready["pid"]:x}'], "attached debugger process differs")
            modules = []
            for line in observed:
                match = re.fullmatch(r"(" + HEX + r")\s+(" + HEX + r")\s+t34_user_fixture(?:\s+.*)?", line)
                if match: modules.append((number(match[1]), number(match[2])))
            require(modules == [image], "actual debugger fixture module differs")
            continue
        transmitted.append(command)
        if label.startswith("arm-"):
            ordinal = int(label.split("-")[1]); call = report["calls"][ordinal - 1]
            transmitted.append("g\n")
            ordered_spans.append((call["entry_span"], checked(root, call["entry"])))
        elif label.startswith("return-"):
            ordinal = int(label.split("-")[1]); call = report["calls"][ordinal - 1]
            transmitted.append("g\n")
            ordered_spans.append((call["return_span"], checked(root, call["returned"])))
        elif label.startswith("clear-"):
            transmitted.append("g\n")
        elif label == "detach":
            transmitted.append("qd\n")
        elif label.startswith("stack-"):
            ordinal = int(label.split("-")[1])
            require(capture["reply"] == report["calls"][ordinal - 1]["stack"], "stack from another debugger phase")
    require(len(wire) == len(transmitted), "missing or extra debugger input")
    previous = -1
    for row, command in zip(wire, transmitted):
        require(set(row) == {"at_ns", "command"} and integer(row["at_ns"], previous + 1)
                and row["command"] == command, "actual debugger input differs from qualified commands")
        previous = row["at_ns"]
    previous = 0
    for span, raw in ordered_spans:
        require(type(span) is list and len(span) == 2 and integer(span[0], previous, len(stdout))
                and integer(span[1], span[0] + 1, len(stdout)) and stdout[span[0]:span[1]] == raw,
                "native observation missing/reordered in complete debugger output")
        previous = span[1]


def verify(root, commit):
    root = Path(root).resolve(strict=True)
    report = json_value((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("status") == "complete"
            and report.get("qualified") is True and report.get("execution_completed") is True
            and report.get("cleanup_errors") == [] and report.get("job_closed") is True and "failure" not in report
            and all(report.get(flag) is False for flag in FALSE_FLAGS), "USER qualification incomplete/overstated")
    require(report.get("commit") == commit and report.get("source_files") == source_binding(commit), "USER exact source binding")
    process = report["process"]
    require(process.get("exit_code") == 0 and process.get("debugger_detached") is True
            and process.get("args", [])[1:] == ["--owned-user-fixture-v1"]
            and len(process["args"]) == 2 and Path(process["args"][0].replace("\\", "/")).name == "t34_user_fixture.exe",
            "fixture launch/normal detached exit")
    exe = checked(root, report["fixture_exe"], 32 * 1024 * 1024)
    require(digest(exe) == process.get("image_sha256"), "actual owned fixture image differs")
    fixture = [json_value(line) for line in checked(root, report["fixture_transcript"]).splitlines()]
    require(len(fixture) == len(PLAN) + 2, "fixture transcript length")
    ready = fixture_ready(fixture[0], process["pid"])
    require(process.get("created_filetime") == ready["created_filetime"], "retained process creation changed")
    image = (ready["image_base"], ready["image_base"] + image_size(exe))
    require(fixture[-1] == dict(done=True, operations=len(PLAN), owners_joined=2,
                                user_before_join=ready["user_baseline"], user_after_join=fixture[-1].get("user_after_join"))
            and integer(fixture[-1]["user_after_join"], 0, ready["user_baseline"]), "fixture owners/objects did not drain")
    nonce = report["nonce"]
    calls = report.get("calls")
    require(type(calls) is list and len(calls) == len(PLAN), "native call trace count")
    traces = []
    for ordinal, (call, (lane, operation, slot)) in enumerate(zip(calls, PLAN), 1):
        api = APIS[operation]
        require(call.get("ordinal") == ordinal and call.get("api") == api, "trace call order/API")
        entry = parse_entry(checked(root, call["entry"]), nonce, ordinal, api, process["pid"],
                            ready["owner_tids"][lane], ready["apis"][api], image)
        returned = parse_return(checked(root, call["returned"]), nonce, ordinal, api, entry)
        if not operation.endswith("_create"):
            require(integer(returned["result"], 0, 0xffffffff), "Win32 BOOL return width")
        parse_stack(checked(root, call["stack"]), nonce, entry)
        traces.append(dict(entry=entry, returned=returned))
    generations = lifecycle(ready, fixture[1:-1], traces)
    capture_contract(root, report, ready, traces, image)
    require(report.get("capture_kind") == "hardware-execution-breakpoints"
            and report.get("debugger_exit_code") == 0 and report.get("debugger", {}).get("installed_only") is True,
            "unqualified observer/debugger mode")
    return dict(schema=SCHEMA, commit=commit, qualified_apis=sorted(set(APIS.values())),
                native_calls=len(PLAN), retained_owner_threads=2, balanced_objects=len(generations),
                invalid_native_destroys=2, actual_numeric_reuse_observed=any(g["reused_value"] for g in generations),
                scope="serialized owned menu/accelerator fixture only", **dict.fromkeys(FALSE_FLAGS, False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("commit")
    args = parser.parse_args()
    print(json.dumps(verify(args.root, args.commit), indent=2, ensure_ascii=False))
