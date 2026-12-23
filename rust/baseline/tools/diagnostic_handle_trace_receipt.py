"""Strict offline parsing of actual CDB handle-trace sections.
Only owned synthetic test-process handles are examined. A stack observation
is not proof of an unbounded leak or authorization to close an OS handle.
"""
import re
from collections import Counter

LIMIT = 8 * 1024 * 1024
OPEN = re.compile(r"(?im)^\s*(?:##\s*)?Handle\s*(?:=\s*)?(?:0x)?([0-9a-f]+)\s*-\s*OPEN\s*:?\s*$")
HEADER = re.compile(r"(?im)^\s*(?:##\s*)?Handle\s*(?:=\s*)?(?:0x)?([0-9a-f]+)\s*-\s*(OPEN|CLOSE|BAD REFERENCE)\s*:?\s*$")
EVENT = re.compile(r"(?im)^\s*Handle\s+(?:0x)?([0-9a-f]+)\s*\r?\n\s*Type\s+Event\s*$")
FRAME = re.compile(r"(?im)^\s*(?:##\s*)?(?:0x)?[0-9a-f`]+\s*:\s*([a-z0-9_.-]+)(?:!|\+0x)")
MARKERS = ("PN_TRACE_BASE_EVENTS_BEGIN", "PN_TRACE_BASE_EVENTS_END",
           "PN_TRACE_ARMED", "PN_TRACE_FINAL_EVENTS_BEGIN", "PN_TRACE_FINAL_EVENTS_END",
           "PN_TRACE_DIFF_BEGIN", "PN_TRACE_DIFF_END", "PN_TRACE_DONE")


def require(ok, why):
    if not ok:
        raise ValueError(why)


def position(text, marker):
    matches = list(re.finditer(r"(?m)^\s*(?:\d+:[0-9a-fA-F]+>\s*)?" + re.escape(marker) + r"[ \t\r]*$", text))
    require(len(matches) == 1, "missing or repeated CDB marker " + marker)
    return matches[0]


def sections(raw):
    require(type(raw) is bytes and 0 < len(raw) <= LIMIT, "unbounded debugger output")
    text = raw.decode("utf-8", errors="replace")
    markers = [position(text, marker) for marker in MARKERS]
    require(all(a.end() < b.start() for a, b in zip(markers, markers[1:])), "debugger phase order")
    return [text[markers[a].end():markers[b].start()] for a,b in ((0,1),(3,4),(5,6))]


def analyze(raw):
    before, after, diff = sections(raw)
    initial = {int(m.group(1),16) for m in EVENT.finditer(before)}
    final = {int(m.group(1),16) for m in EVENT.finditer(after)}
    require(initial and final and len(initial) <= 16384 and len(final) <= 16384,
            "actual Event inventory unavailable")
    require(not re.search(r"(?im)^\s*(?:error\b|failed\b|unable to|not supported)", diff),
            "debugger trace unavailable")
    blocks = list(HEADER.finditer(diff))
    by_handle = {}
    for i, match in enumerate(blocks):
        if match.group(2).upper() != "OPEN":
            continue
        handle = int(match.group(1),16)
        if handle not in final:
            continue
        body = diff[match.end():blocks[i+1].start() if i+1<len(blocks) else len(diff)]
        modules = tuple(m.group(1).lower().removesuffix(".dll") for m in FRAME.finditer(body))
        by_handle.setdefault(handle, set()).update(modules)
    if not blocks:
        require(re.search(r"(?i)(no (?:new |open )?handles|(?:0x0|0)\s+(?:new\s+)?(?:handles|stack traces)|no differences)", diff),
                "unrecognized empty handle trace")
    counts = Counter(m for mods in by_handle.values() for m in mods)
    return dict(initial_events=len(initial), final_events=len(final),
                new_event_slots=len(final-initial), removed_event_slots=len(initial-final),
                traced_open_events=len(by_handle), resolved_event_stacks=sum(bool(v) for v in by_handle.values()),
                traced_new_event_slots=len(set(by_handle)&(final-initial)),
                module_occurrences=dict(sorted(counts.items())),
                root_cause_proven=False, strict_resource_acceptance=False), initial, final, by_handle
