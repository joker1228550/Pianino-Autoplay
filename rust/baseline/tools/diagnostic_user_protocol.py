"""Bounded x64 USER entry/return protocol; no target strings or memory dumps.

The debugger prints numbers.  Pairing happens in the controller and is replayed
independently from the retained raw output by the reader.  A return breakpoint
belongs to a return PC, not to one call or one thread.
"""
from collections import Counter
import hashlib
import json
import re


PRODUCT = "3c561e2fd6fc40672778194826e55873c55a9edc"
PRODUCT_RUN = 51999963938
PRODUCT_ARTIFACT = "authority-strict-short-51999963938-1"
PRODUCT_ARTIFACT_ID = 17931734393
PRODUCT_ARTIFACT_BYTES = 93736883
PRODUCT_ARTIFACT_SHA256 = "f07b1a54916303f0fc3c107dd52f37e7b226c578a360a10cda625304bf03b83c"
SCHEMA = "pianino.user-api-trace.v1"
BOUNDS = dict(events=2048, pending=64, thread_depth=32, return_pcs=32,
              raw_bytes=8 * 1024 * 1024, command_bytes=2 * 1024 * 1024,
              seconds=45, first_cycle=20, last_cycle=30, checkpoints=16)

# No name/resource-string pointer is dereferenced.  Only destruction handles
# and the helper's two numeric tags are copied from RCX.  Shared Load* handles
# are deliberately a different category from a create operation.
APIS = (
    (1, "user32!CreateMenu", "menu-create", "0"),
    (2, "user32!CreatePopupMenu", "menu-create", "0"),
    (3, "user32!DestroyMenu", "menu-destroy", "@rcx"),
    (4, "user32!CreateIconIndirect", "image-create", "0"),
    (5, "user32!CreateCursor", "image-create", "0"),
    (6, "user32!DestroyIcon", "image-destroy", "@rcx"),
    (7, "user32!DestroyCursor", "image-destroy", "@rcx"),
    (8, "user32!LoadIconW", "image-shared-acquisition", "0"),
    (9, "user32!LoadCursorW", "image-shared-acquisition", "0"),
    (10, "user32!CreateCaret", "caret-create", "0"),
    (11, "user32!DestroyCaret", "caret-destroy", "0"),
)
HELPER_APIS = (
    (101, "diagnostic_user_helper!pn_user_outer", "probe-outer", "@rcx"),
    (102, "diagnostic_user_helper!pn_user_inner", "probe-inner", "@rcx"),
)
HEX = r"[0-9a-fA-F`]{1,17}"
PROMPT = re.compile(r"^(?:[ \t]*[0-9a-fA-F]+:[0-9a-fA-F]+>[ \t]*)+")
MODULE = re.compile(r"^\s*(%s)\s+(%s)\s+([A-Za-z0-9_.$-]{1,96})\s+.*$" % (HEX, HEX))
ERROR = re.compile(r"syntax error|could(?:n.t| not) resolve|unable to resolve|"
                   r"memory access error|invalid register|breakpoint.*failed|"
                   r"unable to (?:insert|set) breakpoint|bad register|operand error", re.I)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def integer(value, low=0, high=(1 << 64) - 1):
    return type(value) is int and low <= value <= high


def canonical(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True,
                      separators=(",", ":"), allow_nan=False).encode("utf-8")


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def number(raw):
    require(re.fullmatch(HEX, raw) is not None, "invalid debugger numeric field")
    value = int(raw.replace("`", ""), 16)
    require(integer(value), "debugger number exceeds x64")
    return value


def output_line(raw):
    """Remove leading prompts; displayed .printf/.echo commands are not output.

    Non-echoed stdin commands can leave several CDB prompts on one line before
    the next real output record.  Strip only this consecutive prefix, never
    prompt-shaped text after a command, marker or any other output.
    """
    return PROMPT.sub("", raw.decode("ascii", errors="replace").rstrip("\r\n"))


def token(nonce):
    require(re.fullmatch(r"[0-9a-f]{32}", nonce) is not None, "invalid debugger nonce")
    return "PNUSER_" + nonce


def quote(command):
    require("\n" not in command and "\r" not in command, "multiline breakpoint command")
    return '"' + command.replace("\\", "\\\\").replace('"', '\\"') + '"'


def entry_command(nonce, group):
    body = ('.printf "' + token(nonce) + ' E %x %x %p %p %p ' +
            str(group["id"]) + ' %p\\n", @$tpid, @$tid, @rip, @rsp, poi(@rsp), ' + group["argument"])
    return f'bp{group["id"]} 0x{group["address"]:x} ' + quote(body)


def return_command(nonce, ident, pc, pairs, *, update=False):
    require(integer(ident, 64, 95) and integer(pc, 1) and type(update) is bool
            and len(pairs) <= BOUNDS["pending"] and (update or bool(pairs)),
            "return breakpoint bound")
    pairs = sorted(set(pairs))
    require(all(integer(tid, 1, 0xffffffff) and integer(rsp, 8) for tid, rsp in pairs),
            "invalid return breakpoint identity")
    # The selected evaluator is MASM.  Its comparisons return 0/1, so its
    # documented bitwise 'and'/'or' combine them without C++ &&/|| syntax.
    condition = " or ".join(f"((@$tid == 0x{tid:x}) and (@rsp == 0x{rsp:x}))" for tid, rsp in pairs) or "0"
    body = (f'.if ({condition}) {{.printf "' + token(nonce) +
            ' R %x %x %p %p %p\\n", @$tpid, @$tid, @rip, @rsp, @rax} .else {.printf "' + token(nonce) +
            ' I %x %x %p %p %p\\n", @$tpid, @$tid, @rip, @rsp, @rax; gc}')
    # Retain every observed PC/ID until detach.  No live frame means .if (0),
    # so an inactive hit emits only I then gc, never an accepted return.
    # No /1: another thread may reach the same code address first.
    prefix = f"bs {ident}" if update else f"bp{ident} 0x{pc:x}"
    return prefix + " " + quote(body)


def prompt_command(nonce):
    return ".pcmd -s " + quote('.printf "' + token(nonce) +
        ' P %x %x %p %p\\n", @$tpid, @$tid, @rip, @rsp')


def initial_commands(nonce, helper=False):
    mark = token(nonce)
    expected = APIS + (HELPER_APIS if helper else ())
    # CDB may emit a lazy-load checksum warning while evaluating a .printf
    # argument, after its prefix has already been printed.  Resolve only our
    # fixed export expressions before the framed numeric records.  No symbol
    # server, temporary register, target string or call is involved.
    # Without breakpoint synchronization another thread can cross a shared
    # PC during the debugger's temporary remove/single-step/reinsert window.
    # This changes diagnostic scheduling only; its original budget still applies.
    lines = [".expr /s masm", "n 16", ".bpsync 1", "sxi out", "sxi ld", "sxi ud", "sxi ct", "sxi et",
             "? ntdll!DbgBreakPoint"] + ["? " + api[1] for api in expected]
    lines += [f".echo {mark} BEGIN", f'.printf "{mark} PID %x\\n", @$tpid',
             f'.printf "{mark} BREAK %p\\n", ntdll!DbgBreakPoint']
    for ident, symbol, _, _ in expected:
        lines.append(f'.printf "{mark} SYMBOL {ident} %p\\n", {symbol}')
    lines += [f".echo {mark} MODULES", "lm", f".echo {mark} END"]
    return ("\n".join(lines) + "\n").encode("ascii")


def parse_initial(raw, nonce, pid, helper=False):
    require(len(raw) <= BOUNDS["raw_bytes"], "debugger bootstrap byte bound")
    mark = token(nonce)
    lines = [output_line(line) for line in raw.splitlines()]
    require(lines.count(mark + " BEGIN") == lines.count(mark + " END") == 1,
            "missing or repeated actual bootstrap markers")
    a, b = lines.index(mark + " BEGIN"), lines.index(mark + " END")
    require(a < b and not any(ERROR.search(line) for line in lines[a:b + 1]),
            "debugger bootstrap command failure")
    body = lines[a + 1:b]
    require(body.count(mark + " MODULES") == 1, "missing actual module boundary")
    boundary = body.index(mark + " MODULES")
    fields = [line for line in body[:boundary] if line.startswith(mark + " ")]
    expected = APIS + (HELPER_APIS if helper else ())
    require(len(fields) == len(expected) + 2, "debugger symbol record count")
    require(fields[0] == f"{mark} PID {pid:x}", "debugger attached to another process")
    require(fields[1].startswith(mark + " BREAK "), "missing owned interrupt address")
    interrupt = number(fields[1].split()[-1])
    symbols = {}
    for line, api in zip(fields[2:], expected):
        pieces = line.split()
        require(len(pieces) == 4 and pieces[:3] == [mark, "SYMBOL", str(api[0])],
                "debugger API symbol identity/order differs")
        address = number(pieces[-1])
        require(address > 0, "unresolved USER API")
        symbols[api[0]] = address
    modules = []
    for line in body[boundary + 1:]:
        match = MODULE.fullmatch(line)
        if match:
            begin, end, name = number(match[1]), number(match[2]), match[3]
            require(0 < begin < end and end - begin <= 2**32, "invalid owned module extent")
            modules.append(dict(begin=begin, end=end, name=name))
    require(1 <= len(modules) <= 256 and len({m["begin"] for m in modules}) == len(modules),
            "owned module inventory bound")
    modules.sort(key=lambda m: m["begin"])
    require(all(a["end"] <= b["begin"] for a, b in zip(modules, modules[1:])),
            "overlapping owned modules")
    groups = []
    for api in expected:
        ident, symbol, kind, argument = api
        address = symbols[ident]
        owner = next((m for m in modules if m["begin"] <= address < m["end"]), None)
        require(owner is not None, "API address is outside the observed module map")
        aliases = next((g for g in groups if g["address"] == address), None)
        if aliases is not None:
            require((aliases["kind"], aliases["argument"]) == (kind, argument),
                    "API alias has an incompatible numeric contract")
            aliases["apis"].append(ident)
        else:
            groups.append(dict(id=len(groups), address=address, apis=[ident], kind=kind,
                               argument=argument, module=owner["name"], offset=address-owner["begin"]))
    require(len(groups) < 32, "entry breakpoint limit")
    require(any(m["name"].lower() == "ntdll" and m["begin"] <= interrupt < m["end"]
                for m in modules), "interrupt address not in owned ntdll")
    return dict(pid=pid, interrupt=interrupt, groups=groups, modules=modules)


def parse_event(line, nonce):
    text = output_line(line)
    prefix = token(nonce) + " "
    if not text.startswith(prefix):
        return None
    parts = text[len(prefix):].split()
    if not parts or parts[0] not in ("E", "R", "P", "I"):
        return None
    kind = parts[0]
    require(len(parts) == {"E": 8, "R": 6, "P": 5, "I": 6}[kind], "malformed debugger event")
    values = list(map(number, parts[1:]))
    result = dict(type=kind, pid=values[0], tid=values[1], pc=values[2], rsp=values[3])
    if kind == "E":
        # Group IDs are emitted as literal decimal text, not by printf.
        require(parts[6].isdecimal(), "invalid entry group")
        result.update(return_pc=values[4], group=int(parts[6]), argument=values[6])
    if kind in ("R", "I"):
        result["rax"] = values[4]
    return result


class Correlator:
    """Exact per-thread LIFO matching, including explicit shared tail returns."""
    def __init__(self, initial):
        self.initial = initial
        self.groups = {g["id"]: g for g in initial["groups"]}
        self.stacks, self.events, self.calls = {}, [], []
        self.inactive_hits = []
        self.seen_return_pcs = set()
        self.max_pending = self.max_depth = self.max_threads = 0

    def pending(self):
        return [call for stack in self.stacks.values() for call in stack]

    def returns(self):
        result = {}
        for call in self.pending():
            result.setdefault(call["return_pc"], set()).add((call["tid"], call["entry_rsp"] + 8))
        require(len(result) <= BOUNDS["return_pcs"], "simultaneous return PC bound")
        return result

    def inactive(self, event):
        """Observe conditional gc without inventing or consuming a return."""
        require(event["type"] == "I" and event["pid"] == self.initial["pid"],
                "inactive hit process/type differs")
        require(integer(event["tid"], 1, 0xffffffff) and integer(event["pc"], 1)
                and integer(event["rsp"], 8) and event["rsp"] % 8 == 0 and integer(event["rax"]),
                "invalid inactive x64 hit identity")
        require(event["pc"] in self.seen_return_pcs, "inactive hit at an uninstalled return PC")
        require((event["tid"], event["rsp"]) not in self.returns().get(event["pc"], set()),
                "CDB rejected an active return pair")
        require(len(self.events) + len(self.inactive_hits) < BOUNDS["events"], "USER event limit exceeded")
        record = dict(event, ordinal=len(self.inactive_hits)+1, after_event=len(self.events))
        self.inactive_hits.append(record)
        return record

    def apply(self, event):
        require(event["type"] in ("E", "R") and event["pid"] == self.initial["pid"],
                "event process/type differs")
        require(integer(event["tid"], 1, 0xffffffff) and integer(event["pc"], 1)
                and integer(event["rsp"], 8) and event["rsp"] % 8 == 0,
                "invalid x64 event identity")
        require(len(self.events) + len(self.inactive_hits) < BOUNDS["events"], "USER event limit exceeded")
        event = dict(event, ordinal=len(self.events) + 1)
        stack = self.stacks.setdefault(event["tid"], [])
        if event["type"] == "E":
            group = self.groups.get(event["group"])
            require(group is not None and event["pc"] == group["address"], "entry API/PC differs")
            require(integer(event["return_pc"], 1) and integer(event["argument"]),
                    "invalid return PC/argument")
            require(group["argument"] != "0" or event["argument"] == 0,
                    "unexpected target argument retained")
            require(event["return_pc"] not in {g["address"] for g in self.groups.values()},
                    "return PC collides with an entry breakpoint")
            require(len(self.seen_return_pcs | {event["return_pc"]}) <= BOUNDS["return_pcs"],
                    "distinct return PC session bound")
            require(len(stack) < BOUNDS["thread_depth"] and len(self.pending()) < BOUNDS["pending"],
                    "nested USER call bound")
            shared = bool(stack and (stack[-1]["entry_rsp"], stack[-1]["return_pc"]) ==
                          (event["rsp"], event["return_pc"]))
            if stack:
                require(shared or event["rsp"] < stack[-1]["entry_rsp"],
                        "entry stack unwound past an unfinished call")
                require(not shared or all(c["group"] != group["id"] for c in stack
                    if (c["entry_rsp"], c["return_pc"]) == (event["rsp"], event["return_pc"])),
                    "ambiguous repeated tail entry")
            call = dict(id=len(self.calls)+1, group=group["id"], tid=event["tid"],
                entry=event["ordinal"], entry_rsp=event["rsp"], return_pc=event["return_pc"],
                argument=event["argument"], parent=stack[-1]["id"] if stack else None,
                shared_tail_parent=stack[-1]["id"] if shared else None,
                returned=None, rax=None)
            caller = next((m for m in self.initial["modules"]
                           if m["begin"] <= event["return_pc"] < m["end"]), None)
            call.update(caller_module=caller["name"] if caller else None,
                        caller_offset=event["return_pc"]-caller["begin"] if caller else None)
            self.calls.append(call)
            stack.append(call)
            self.seen_return_pcs.add(event["return_pc"])
            self.max_depth = max(self.max_depth, len(stack))
            self.max_pending = max(self.max_pending, len(self.pending()))
            self.max_threads = max(self.max_threads, sum(bool(s) for s in self.stacks.values()))
            self.returns()
        else:
            require(integer(event["rax"]), "invalid x64 return value")
            require(stack and (stack[-1]["return_pc"], stack[-1]["entry_rsp"] + 8) ==
                    (event["pc"], event["rsp"]), "return does not match this thread's top TID/RSP/PC")
            while stack and (stack[-1]["return_pc"], stack[-1]["entry_rsp"] + 8) == (event["pc"], event["rsp"]):
                call = stack.pop()
                call.update(returned=event["ordinal"], rax=event["rax"])
                if call["shared_tail_parent"] is None:
                    break
        self.events.append(event)
        return event

    def finish(self):
        require(not self.pending(), "trace ended with unfinished USER calls")
        require(all(c["returned"] is not None for c in self.calls), "missing actual return observation")
        return dict(events=len(self.events), calls=len(self.calls), max_pending=self.max_pending,
                    max_thread_depth=self.max_depth, simultaneous_threads=self.max_threads,
                    inactive_hits=len(self.inactive_hits), trace_markers=len(self.events)+len(self.inactive_hits))

    def interval(self, begin, end):
        require(integer(begin, 0, len(self.events)) and integer(end, begin, len(self.events)),
                "invalid trace interval")
        calls, observed = Counter(), Counter()
        unique, shared = set(), 0
        for call in self.calls:
            if call["returned"] is not None and begin < call["returned"] <= end:
                kind = self.groups[call["group"]]["kind"]
                # BOOL is EAX, not unspecified upper RAX bits.  Create/load
                # handle returns use all 64 bits.  This is not a leak count.
                value = call["rax"] & 0xffffffff if kind.endswith("destroy") or kind == "caret-create" else call["rax"]
                key = kind + ("-success" if value else "-failure")
                calls[key] += 1
                shared += call["shared_tail_parent"] is not None
                identity = call["returned"], key
                if identity not in unique:
                    observed[key] += 1
                    unique.add(identity)
        return dict(api_call_returns=dict(sorted(calls.items())),
                    observed_return_categories=dict(sorted(observed.items())),
                    shared_tail_calls=shared)

    def sites(self, begin, end):
        """Observed API return sites, never an inferred resource allocation count."""
        self.interval(begin, end)  # Apply the same exact bounds.
        result = {}
        for call in self.calls:
            if call["returned"] is None or not begin < call["returned"] <= end:
                continue
            group = self.groups[call["group"]]
            key = group["kind"], call["caller_module"], call["caller_offset"]
            row = result.setdefault(key, dict(category=key[0], module=key[1], offset=key[2],
                api_call_returns=0, return_ordinals=set(), tids=set()))
            row["api_call_returns"] += 1
            row["return_ordinals"].add(call["returned"])
            row["tids"].add(call["tid"])
        return [dict(category=row["category"], module=row["module"], offset=row["offset"],
                     api_call_returns=row["api_call_returns"],
                     observed_returns=len(row["return_ordinals"]), tids=sorted(row["tids"]))
                for _, row in sorted(result.items(), key=lambda item: (item[0][0], item[0][1] or "", item[0][2] or -1))]
