"""Bounded hardware-breakpoint commands and raw native observations.

No software breakpoint, target-memory write, DLL patch, injected call, symbol
download or inferred return value is part of this protocol. Native calibration
must establish the hardware/conditional-command semantics before Studio use.
"""
from __future__ import annotations

import hashlib
import re

APIS = ("NtCreateEvent", "NtClose", "NtDuplicateObject")
SLOTS = {name: index for index, name in enumerate(APIS)}
RETURN_SLOT = 3
MAX_FRAMES = 64
MAX_FRAME_BYTES = 256 << 10
MAX_EVENTS = 128
U64 = (1 << 64) - 1
NONCE = re.compile(r"[0-9a-f]{32}\Z")
HEX = r"(?:0x)?[0-9a-fA-F`]+"
PROMPT = re.compile(r"^\s*[0-9]+:[0-9a-fA-F]+>\s*")
BAD = re.compile(r"(?im)(?:syntax error|unrecognized command|unknown command|"
                 r"numeric expression missing|operand error|"
                 r"could not (?:resolve|insert)|unable to (?:resolve|insert|read)|"
                 r"couldn't resolve|no runnable debuggees|too many data breakpoints|"
                 r"warning:.*(?:stack|unwind)|following frames may be wrong)")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def integer(value, low, high, message):
    require(type(value) is int and low <= value <= high, message)
    return value


def number(value):
    require(type(value) is str and re.fullmatch(HEX, value), "invalid native hexadecimal value")
    return int(value.replace("`", ""), 16)


def lines(raw):
    require(type(raw) is bytes and 0 < len(raw) <= MAX_FRAME_BYTES, "native frame byte bound")
    return [output_line(line) for line in raw.decode("latin-1").splitlines()]


def output_line(line):
    # CDB emits another prompt after a silent command without necessarily
    # inserting a newline. Only complete leading prompt tokens are removed;
    # an echoed '.echo TAG' or '.printf TAG' remains command text.
    for _ in range(16):
        match = PROMPT.match(line)
        if match is None:
            return line.strip()
        line = line[match.end():]
    require(PROMPT.match(line) is None, "native prompt prefix bound")
    return line.strip()


def tag(nonce, kind):
    require(type(nonce) is str and NONCE.fullmatch(nonce), "invalid capture nonce")
    require(kind in ("ENTRY", "RETURN", "BEGIN", "END", "REGISTER", "STACK", "ARMED"),
            "unknown observation kind")
    return "PN_ALLOC_" + nonce + "_" + kind


def command_frame(raw, nonce, ordinal):
    integer(ordinal, 1, 256, "command ordinal bound")
    observed = lines(raw)
    begin, end = tag(nonce, "BEGIN") + f" {ordinal}", tag(nonce, "END") + f" {ordinal}"
    markers = [line for line in observed if re.match(r"^PN_ALLOC_[0-9a-f]{32}_(?:BEGIN|END)(?:\s|$)", line)]
    require(markers == [begin, end], "command output markers absent, repeated, extra or out of order")
    require(not BAD.search(raw.decode("latin-1")), "native CDB command unsupported")
    return observed


def quoted_breakpoint_body(body):
    # ba's outer CommandString consumes C escapes before .printf parses its
    # inner format. Preserve the literal backslash in \n through that layer;
    # a single escape becomes command whitespace and joins debugger text to
    # the observation. Raw entry/return field counts remain exact.
    require(type(body) is str and "\n" not in body and "\r" not in body,
            "breakpoint body must remain one command line")
    return '"' + body.replace("\\", "\\\\").replace('"', '\\"') + '"'


def check_native(raw):
    require(type(raw) is bytes and len(raw) <= MAX_FRAME_BYTES, "native diagnostic byte bound")
    error = BAD.search(raw.decode("latin-1"))
    require(error is None, "native CDB command unsupported: " + (error.group(0) if error else ""))


def arm_commands(nonce, owner_tid, handles):
    # Both .if and .printf arguments use the chosen evaluator. Bind MASM in
    # each exact arm receipt, including the tracked-handle boolean union.
    return [".expr /s masm", "bc *",
            *(entry_command(nonce, api, owner_tid, handles) for api in APIS), "bl"]


def htrace_acknowledged(raw, enabled):
    require(type(enabled) is bool, "explicit handle-tracing state required")
    check_native(raw)
    observed = lines(raw)
    expected = "Handle tracing " + ("enabled." if enabled else "disabled.")
    opposite = "Handle tracing " + ("disabled." if enabled else "enabled.")
    require(observed.count(expected) == 1 and opposite not in observed,
            "handle-tracing state acknowledgement absent, repeated or conflicting")


def entry_command(nonce, api, owner_tid, handles=()):
    """Three hardware slots; only selected calls stop the owned process."""
    require(api in APIS, "unknown entry API")
    integer(owner_tid, 1, 0xffffffff, "invalid owner TID")
    require(type(handles) in (tuple, list) and len(handles) <= MAX_EVENTS
            and len(set(handles)) == len(handles), "tracked handle bound/duplicates")
    for value in handles:
        integer(value, 1, U64 - 1, "invalid tracked handle")
    if api == "NtCreateEvent":
        condition = f"(@$tid == 0x{owner_tid:x})"
    else:
        register = "@rcx" if api == "NtClose" else "@rdx"
        condition = " or ".join(f"({register} == 0x{value:x})" for value in handles) or "0"
    extra = ("poi(@rsp+0x28)", "poi(@rsp+0x30)", "poi(@rsp+0x38)") \
        if api == "NtDuplicateObject" else (("poi(@rsp+0x28)", "0", "0")
                                             if api == "NtCreateEvent" else ("0", "0", "0"))
    fields = "@$tpid, @$tid, @rsp, @rip, @rcx, @rdx, @r8, @r9, " + ", ".join(extra) + ", poi(@rsp)"
    output = f'.printf "{tag(nonce, "ENTRY")} {api} %x %x %p %p %p %p %p %p %p %p %p %p\\n", {fields}'
    # The breakpoint persists. A mismatching thread executes gc; it must not
    # consume a one-shot return breakpoint belonging to another invocation.
    body = f'.if ({condition}) {{ {output}; }} .else {{ gc; }}'
    return f'ba{SLOTS[api]} e1 ntdll!{api} ' + quoted_breakpoint_body(body)


def parse_entry(raw, nonce, expected_pid):
    prefix = tag(nonce, "ENTRY")
    found = [line for line in lines(raw) if line.startswith(prefix + " ")]
    require(len(found) == 1 and not BAD.search(raw.decode("latin-1")), "entry absent, repeated or refused")
    fields = found[0].split()
    require(len(fields) == 14 and fields[1] in APIS, "entry field count/API")
    values = [number(value) for value in fields[2:]]
    keys = ("pid", "tid", "rsp", "rip", "rcx", "rdx", "r8", "r9", "a5", "a6", "a7", "return_address")
    row = dict(zip(keys, values), api=fields[1])
    require(row["pid"] == expected_pid, "foreign entry PID")
    integer(row["tid"], 1, 0xffffffff, "invalid entry TID")
    for key in ("rsp", "rip", "return_address"):
        integer(row[key], 1, (1 << 63) - 1, "invalid entry " + key)
    require(row["rsp"] % 8 == 0, "unaligned entry stack")
    row["out_pointer"] = row["rcx"] if row["api"] == "NtCreateEvent" else row["r9"] if row["api"] == "NtDuplicateObject" else 0
    if row["api"] == "NtCreateEvent":
        integer(row["out_pointer"], 1, (1 << 63) - 1, "invalid Event output pointer")
    return row


def return_command(nonce, entry, *, guard_tid=None, guard_rsp=None):
    """A caller-site hardware stop, gated by PID, TID and post-RET RSP."""
    api = entry["api"]
    require(api in APIS, "unknown return API")
    if api == "NtDuplicateObject":
        require(entry["rcx"] == U64 and entry["r8"] == U64,
                "unqualified duplicate process/output route")
    tid = entry["tid"] if guard_tid is None else guard_tid
    rsp = entry["rsp"] + 8 if guard_rsp is None else guard_rsp
    integer(tid, 1, 0xffffffff, "invalid return TID")
    integer(rsp, 1, (1 << 63) - 1, "invalid return stack")
    condition = f'(@$tpid == 0x{entry["pid"]:x}) and (@$tid == 0x{tid:x}) and (@rsp == 0x{rsp:x})'
    prefix = tag(nonce, "RETURN") + " " + api
    common = ' @$tpid, @$tid, @rsp, @rip, @eax'
    pointer = entry["out_pointer"]
    if pointer:
        output = (f'.if ((@eax & 0x80000000) == 0) {{ .printf "{prefix} %x %x %p %p %x 1 %p\\n",'
                  + common + f', poi(0x{pointer:x}); }} .else {{ .printf "{prefix} %x %x %p %p %x 0 0\\n",'
                  + common + '; }')
    else:
        output = f'.printf "{prefix} %x %x %p %p %x 0 0\\n",' + common
    body = f'.if ({condition}) {{ {output}; }} .else {{ gc; }}'
    return f'ba{RETURN_SLOT} e1 0x{entry["return_address"]:x} ' + quoted_breakpoint_body(body)


def parse_return(raw, nonce, entry):
    prefix = tag(nonce, "RETURN")
    found = [line for line in lines(raw) if line.startswith(prefix + " ")]
    require(len(found) == 1 and not BAD.search(raw.decode("latin-1")), "return absent, repeated or refused")
    fields = found[0].split()
    require(len(fields) == 9 and fields[1] == entry["api"], "return field count/API")
    values = [number(value) for value in fields[2:]]
    row = dict(zip(("pid", "tid", "rsp", "rip", "status", "out_read", "handle"), values), api=fields[1])
    require(row["pid"] == entry["pid"] and row["tid"] == entry["tid"]
            and row["rsp"] == entry["rsp"] + 8 and row["rip"] == entry["return_address"],
            "return does not belong to the entry invocation")
    integer(row["status"], 0, 0xffffffff, "return NTSTATUS bound")
    success = row["status"] < 0x80000000
    require(row["out_read"] == int(success and bool(entry["out_pointer"])), "unexpected output-pointer read")
    if row["out_read"]:
        integer(row["handle"], 1, U64 - 1, "successful return lacks actual handle")
    else:
        require(row["handle"] == 0, "fabricated failed/void output handle")
    row["out_read"] = bool(row["out_read"])
    row["success"] = success
    return row


def stack_commands(nonce):
    # Compiler-described inline frames have no distinct call, RET or SP.
    # Disable that display before requesting the 64 physical unwind frames.
    # Keep the command in the exact raw receipt; never reinterpret an inline
    # display row as a native address or silently remove/renumber captured rows.
    return [".inline 0", ".echo " + tag(nonce, "STACK"), "knL 0x40"]


def parse_stack(raw, nonce, entry):
    observed = lines(raw)
    marker = tag(nonce, "STACK")
    require(observed.count(marker) == 1, "live-stack marker absent or repeated")
    body = observed[observed.index(marker) + 1:]
    require(not BAD.search("\n".join(body)), "live stack unavailable or unreliable")
    pattern = re.compile(r"^([0-9a-fA-F]{2,})\s+(" + HEX + r")\s+(" + HEX + r")\s+(.+)$")
    result = []
    for line in body:
        match = pattern.fullmatch(line)
        if not match:
            continue
        index, sp, ret = (number(match[n]) for n in (1, 2, 3))
        require(index == len(result) and len(result) < MAX_FRAMES, "stack ordinal/depth bound")
        require(sp >= entry["rsp"] and (not result or sp > result[-1]["stack_pointer"]),
                "nonmonotonic live stack")
        require(0 <= ret < (1 << 63) and 0 < len(match[4]) <= 512, "stack return/text bound")
        result.append({"index": index, "stack_pointer": sp, "return_address": ret,
                       "pc": entry["rip"] if not result else result[-1]["return_address"],
                       "display": match[4]})
    require(result and result[0]["stack_pointer"] == entry["rsp"], "live stack entry differs")
    require(result[-1]["return_address"] == 0,
            "live stack depth limit reached" if len(result) == MAX_FRAMES else "live stack termination unproven")
    return {"requested_frames": MAX_FRAMES, "observed_frames": len(result),
            "zero_return_terminator_observed": True, "frames": result,
            "symbol_ownership_proven": False, "private_symbol_resolution_proven": False}


def raw_record(raw):
    require(type(raw) is bytes and len(raw) <= MAX_FRAME_BYTES, "raw observation byte bound")
    return {"bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}
