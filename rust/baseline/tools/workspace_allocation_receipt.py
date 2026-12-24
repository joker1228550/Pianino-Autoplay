#!/usr/bin/env python3
"""Independent readback of scoped exact-size Rust allocation attribution."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import statistics

from accessibility_receipt import parse_json, require, tree
from diagnostic_cycle_receipt import screen_summary, validate_detail

SCHEMA = "pianino.workspace.allocation-attribution.v1"
ARMS = ("pointer", "pointer-snapshot", "uia-invoke")
PAGES = {"preview": 6, "help": 10}
CARDS = {"preview": "workspace.preview.sound", "help": "workspace.help.instructions"}
FIELDS = ("live_bytes", "live_blocks", "allocations", "deallocations", "reallocations",
          "total_allocated_bytes", "total_freed_bytes", "peak_bytes")


def validate_alloc(row):
    a = row["rust"]
    require(set(a) == set(FIELDS) and all(type(v) is int and 0 <= v < 2**63 for v in a.values()),
            "invalid allocation counters")
    require(a["allocations"] - a["deallocations"] == a["live_blocks"]
            and a["total_allocated_bytes"] - a["total_freed_bytes"] == a["live_bytes"]
            and a["peak_bytes"] >= a["live_bytes"], "incoherent Rust allocation sample")
    return a


def verify_arm(folder, commit, count, arm):
    d = parse_json((folder / "allocation.json").read_bytes())
    require(d["schema"] == SCHEMA and d["commit"] == commit and d["arm"] == arm
            and d["count"] == count and d["complete"] is True and d["clean_exits"] == 1
            and d["physical_game"] is False and d["physical_audio"] is False
            and d["full_T34_accepted"] is False, "wrong or incomplete attribution arm")
    commands = d["commands"]
    if arm == "pointer":
        require(not commands and "transcript" not in d, "native-only arm opened an explicit UIA client")
        lines = []
    else:
        require(d["client_exit"] == 0, "UIA client did not exit cleanly")
        raw = (folder / "accessibility-client-transcript.jsonl").read_bytes()
        require(d["transcript"] == dict(file="accessibility-client-transcript.jsonl",
                                      bytes=len(raw), sha256=sha256(raw).hexdigest()),
                "transcript binding differs")
        lines = raw.splitlines(keepends=True)
        require(len(lines) == len(commands) + 1 and len(commands) <= 8192,
                "transcript count differs")
        require(parse_json(lines[0]) == dict(ready=True, apartment="MTA",
                                             api="System.Windows.Automation"), "missing real client")
        for i, command in enumerate(commands, 1):
            require(command["ordinal"] == i and command["response_bytes"] == len(lines[i])
                    and command["response_sha256"] == sha256(lines[i]).hexdigest(),
                    "transcript command binding differs")
        require(commands[0]["request"] == dict(op="bind", hwnd=d["hwnd"], pid=d["pid"])
                and commands[-1]["request"] == dict(op="quit"), "wrong bind or quit")

    seen = set()
    def visit(record, page, previous):
        require(record["page"] == page and record["before"] == previous
                and record["after"] == PAGES[page], "actual page transition differs")
        method = "invoke" if arm == "uia-invoke" else "pointer"
        require(record["method"] == method, "wrong route arm")
        if method == "pointer":
            require(record["invoke"] is None and len(record["point"]) == 2
                    and all(type(v) is int for v in record["point"])
                    and 0 <= record["point"][0] < 1440 and 0 <= record["point"][1] < 810,
                    "invalid native hit geometry")
        else:
            i = record["invoke"]
            require(type(i) is int and i not in seen and 1 < i < len(lines)
                    and commands[i-1]["request"]["op"] == "invoke"
                    and commands[i-1]["request"]["id"] == "workspace."+page
                    and parse_json(lines[i])["ok"] is True, "missing actual UIA invocation")
            seen.add(i)
        if arm == "pointer":
            require(record["snapshot"] is None, "native-only arm has a UIA observation")
        else:
            i = record["snapshot"]
            require(type(i) is int and i not in seen and 1 < i < len(lines)
                    and commands[i-1]["request"] == dict(op="snapshot"), "missing actual UIA snapshot")
            response = parse_json(lines[i])
            require(response["ok"] is True, "snapshot failed")
            nodes = tree(response["result"], d["pid"])
            require(nodes.get(CARDS[page], {}).get("enabled") is True
                    and CARDS["preview" if page == "help" else "help"] not in nodes,
                    "semantic destination differs")
            seen.add(i)

    visit(d["initial"], "preview", 0)
    rows = d["cycles"]
    require(len(rows) == count, "cycle count differs")
    prev = validate_alloc(d["baseline"])
    last_providers = validate_detail(d["baseline"])
    for i, row in enumerate(rows, 1):
        require(row["index"] == i and row["pid"] == d["pid"] and row["hwnd"] == d["hwnd"]
                and row["frame"] == 0 and row["audition"] == 0 and row["phase"] == 0
                and row["run_id"] == d["initial_run_id"], "navigation changed player or owner")
        visit(row["visits"][0], "help", PAGES["preview"])
        visit(row["visits"][1], "preview", PAGES["help"])
        a = validate_alloc(row)
        for k in ("allocations", "deallocations", "reallocations", "total_allocated_bytes",
                  "total_freed_bytes", "peak_bytes"):
            require(a[k] >= prev[k], "allocation counter went backwards")
        counters = validate_detail(row)
        require(counters["disconnect_failed"] == 0 and counters["retired"] == 0
                and all(counters[k] >= last_providers[k] for k in
                        ("created", "dropped", "disconnected")),
                "provider retirement differs")
        prev, last_providers = a, counters
    if commands:
        require(seen == {i for i, c in enumerate(commands, 1)
                        if c["request"]["op"] in ("invoke", "snapshot")
                        and parse_json(lines[i]).get("ok") is True}
                or all(commands[i-1]["request"]["op"] == "snapshot" for i in
                       ({i for i, c in enumerate(commands, 1)
                         if c["request"]["op"] in ("invoke", "snapshot")} - seen)),
                "unattributed UIA mutation")
    resources, strict = screen_summary(rows, d["resources"])
    require(strict == d["strict_screen_passed"], "strict resource readback differs")
    settled = rows[3:]
    first, last = settled[:3], settled[-3:]
    med = lambda data, key: statistics.median(x["rust"][key] for x in data)
    live = [med(first, "live_bytes"), med(last, "live_bytes")]
    blocks = [med(first, "live_blocks"), med(last, "live_blocks")]
    private = [resources["baseline"]["private_bytes"], resources["final"]["private_bytes"]]
    return dict(arm=arm, count=count, exe_sha256=d["exe_sha256"], bank_sha256=d["bank_sha256"],
                midi_sha256=d["midi_sha256"], resources=resources, strict_screen_passed=strict,
                rust_live_bytes=live, rust_live_blocks=blocks,
                private_delta=private[1]-private[0], rust_live_delta=live[1]-live[0],
                private_minus_requested_delta=(private[1]-private[0])-(live[1]-live[0]),
                provider_creations=rows[-1]["providers"]["created"]-d["baseline"]["providers"]["created"],
                total_requested_bytes=rows[-1]["rust"]["total_allocated_bytes"]-
                    d["baseline"]["rust"]["total_allocated_bytes"])


def verify(root, commit, count):
    root = Path(root)
    arms = [verify_arm(root / arm, commit, count, arm) for arm in ARMS]
    require(all(len({a[k] for a in arms}) == 1 for k in
                ("exe_sha256", "bank_sha256", "midi_sha256")), "controlled inputs differ")
    return dict(schema=SCHEMA, commit=commit, count=count, arms=arms, full_T34_accepted=False,
                caveat="Rust requested live bytes exclude native allocation, allocator retention and system mappings.")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("folder")
    p.add_argument("commit")
    p.add_argument("count", type=int, choices=(50, 1000))
    p.add_argument("--diagnose", action="store_true")
    a = p.parse_args()
    result = verify(a.folder, a.commit, a.count)
    print(json.dumps(result, sort_keys=True))
    if not a.diagnose:
        require(all(x["strict_screen_passed"] for x in result["arms"]), "unchanged scoped resource screen failed")
