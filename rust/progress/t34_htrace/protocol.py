"""Bounded CDB framing and handle trace parsing, independent of Windows APIs."""
import hashlib
import re

from binding import require

MAX_PHASE_BYTES = 8 * 1024 * 1024
MAX_LOG_BYTES = 64 * 1024 * 1024
MAX_RECORDS = 16384
TOKEN = re.compile(r"[0-9a-f]{32}\Z")
PHASE = re.compile(r"[a-z][a-z0-9_]{0,39}\Z")
HEX = r"(?:0x)?[0-9A-Fa-f`]+"
TRACE = re.compile(r"^\s*(?:##\s*)?Handle\s*(?:=\s*)?(" + HEX + r")\s*-\s*(OPEN|CLOSE|BAD REFERENCE)\s*:?\s*$")
HANDLE = re.compile(r"^\s*Handle\s+(" + HEX + r")\s*$")
TYPE = re.compile(r"^\s*Type\s+(\S(?:[^\r\n]{0,62}\S)?)\s*$")
STACK = re.compile(r"^\s*(?:##\s*)?((?:0x)?[0-9A-Fa-f`]{8,20})(?::|\s+)\s*(.+)$")
FATAL = re.compile(r"(?im)(?:No export\s+htrace|not a valid extension|"
                   r"handle tracing (?:is )?not enabled|unable to (?:read|query) handle trac|"
                   r"(?:unrecognized|unknown) (?:command|extension)|syntax error|invalid command)")
PROMPT = re.compile(r"^\s*[0-9]+:[0-9a-fA-F]+>\s*")


def number(text):
    return int(text.replace("`", ""), 16)


def output_line(line):
    # Redirected CDB can leave its prompt on the output line. Removing only
    # this fixed prompt never turns '.echo TOKEN' into an observed TOKEN.
    return PROMPT.sub("", line, count=1).strip()


def markers(nonce, ordinal, phase):
    require(TOKEN.fullmatch(nonce) is not None and PHASE.fullmatch(phase) is not None
            and type(ordinal) is int and 1 <= ordinal <= 32, "invalid CDB frame identity")
    stem = f"PN_HTRACE_{nonce}_{ordinal:02d}_{phase}"
    return stem + "_BEGIN", stem + "_PID", stem + "_END"


def commands(nonce, ordinal, phase, body):
    begin, pid, end = markers(nonce, ordinal, phase)
    require(isinstance(body, (list, tuple)) and 1 <= len(body) <= 8
            and all(isinstance(line, str) and "\n" not in line and "\r" not in line
                    and len(line) <= 256 for line in body), "invalid CDB command list")
    return (".echo " + begin + "\n.printf \"" + pid + " %x\\n\", @$tpid\n"
            + "\n".join(body) + "\n.echo " + end + "\n").encode("ascii")


def complete(raw, nonce, ordinal, phase):
    _, _, end = markers(nonce, ordinal, phase)
    return any(output_line(line) == end for line in raw.decode("latin-1").splitlines())


def parse_frame(raw, nonce, ordinal, phase, expected_pid):
    require(isinstance(raw, bytes) and 0 < len(raw) <= MAX_PHASE_BYTES, "CDB phase byte bound")
    require(type(expected_pid) is int and 0 < expected_pid <= 0xffffffff, "invalid target PID")
    begin, pid_marker, end = markers(nonce, ordinal, phase)
    # Only exact output lines count. A debugger prompt echoing '.echo END'
    # cannot complete a frame, and a prior frame cannot satisfy a new wait.
    lines = [output_line(line) for line in raw.decode("latin-1").splitlines()]
    starts = [i for i, line in enumerate(lines) if line.strip() == begin]
    ends = [i for i, line in enumerate(lines) if line.strip() == end]
    require(len(starts) == len(ends) == 1 and starts[0] < ends[0], "incomplete or duplicate CDB frame")
    body = lines[starts[0] + 1:ends[0]]
    identities = [line.strip()[len(pid_marker) + 1:] for line in body
                  if line.strip().startswith(pid_marker + " ")]
    require(len(identities) == 1 and re.fullmatch(HEX, identities[0]) is not None
            and number(identities[0]) == expected_pid, "CDB target PID differs")
    require(not FATAL.search("\n".join(body)), "CDB handle tracing command failed")
    records, types = [], {}
    active = None
    current_handle = None
    for line in body:
        match = TRACE.fullmatch(line)
        if match:
            require(current_handle is None, "current handle type is missing")
            require(len(records) < MAX_RECORDS, "handle trace record bound")
            active = {"handle": number(match[1]), "operation": match[2], "stack": []}
            require(0 < active["handle"] <= 2**64 - 1, "invalid traced handle")
            records.append(active)
            current_handle = None
            continue
        match = HANDLE.fullmatch(line)
        if match:
            require(current_handle is None, "current handle type is missing")
            current_handle = number(match[1])
            require(0 < current_handle <= 2**64 - 1, "invalid current handle")
            active = None
            continue
        match = TYPE.fullmatch(line)
        if match and current_handle is not None:
            require(all(32 <= ord(char) <= 126 for char in match[1]), "invalid current handle type")
            require(current_handle not in types, "duplicate current handle listing")
            types[current_handle] = match[1]
            current_handle = None
            continue
        if current_handle is not None and line.startswith("Type"):
            require(False, "invalid current handle type")
        match = STACK.fullmatch(line)
        if match and active is not None:
            require(len(active["stack"]) < 64, "handle stack depth bound")
            active["stack"].append({"address": number(match[1]), "text": match[2]})
    require(current_handle is None, "current handle type is missing")
    require(len(types) <= MAX_RECORDS, "current handle bound")
    return {"ordinal": ordinal, "phase": phase, "pid": expected_pid,
            "bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest(),
            "records": records, "handle_types": {str(k): v for k, v in types.items()},
            "root_cause_proven": False}


def require_helper_trace(opened, closed, handle):
    require(opened["handle_types"].get(str(handle)) == "Event", "helper Event not observed")
    for result, operation in ((opened, "OPEN"), (closed, "CLOSE")):
        require(any(row["handle"] == handle and row["operation"] == operation
                    and row["stack"] for row in result["records"]),
                "missing actual helper " + operation + " stack")
