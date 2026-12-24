#!/usr/bin/env python3
"""Independent reader of paired real Workspace page navigation evidence.

A scoped T34 diagnostic, not a replacement for the original modal/physical gate.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re

from accessibility_receipt import parse_json, require, tree
from diagnostic_cycle_receipt import screen_summary, validate_detail

PAGES = ("studio", "music", "midi", "notes", "import", "recognition",
         "preview", "training", "overlay", "settings", "help")
CARDS = {"preview": "workspace.preview.sound", "help": "workspace.help.instructions"}
SCHEMA = "pianino.workspace.common-cycles.v1"
COMMON = ("studio.play", "studio.pause", "studio.stop", "studio.volume", "studio.seek",
          "workspace.notifications")


def identities(nodes):
    return [nodes[ident]["runtime_id"] for ident in COMMON]


def rail_identities(nodes):
    return [nodes["workspace." + page]["runtime_id"] for page in PAGES]


def verify_arm(root, commit, count, arm):
    root = Path(root)
    data = parse_json((root / "common-cycles.json").read_bytes())
    require(data["schema"] == SCHEMA and data["commit"] == commit
            and data["count"] == count and data["arm"] == arm
            and data["complete"] is True and data["clean_exits"] == 1
            and data["client_exit"] == 0 and data["full_T34_accepted"] is False
            and data["physical_audio"] is False and data["physical_game"] is False,
            "wrong/incomplete owned common control proof")
    raw = (root / "accessibility-client-transcript.jsonl").read_bytes()
    require(data["transcript"] == dict(file="accessibility-client-transcript.jsonl",
                                      bytes=len(raw), sha256=sha256(raw).hexdigest()),
            "transcript hash differs")
    lines = raw.splitlines(keepends=True)
    commands = data["commands"]
    require(len(lines) == len(commands) + 1 and len(commands) <= 8192,
            "transcript command count differs")
    require(parse_json(lines[0]) == dict(ready=True, apartment="MTA",
                                      api="System.Windows.Automation"),
            "missing real client bootstrap")
    for i, command in enumerate(commands, 1):
        require(command["ordinal"] == i and command["response_bytes"] == len(lines[i])
                and command["response_sha256"] == sha256(lines[i]).hexdigest(),
                "transcript command binding differs")
    require(commands[0]["request"] == dict(op="bind", hwnd=data["hwnd"], pid=data["pid"])
            and commands[-1]["request"] == dict(op="quit"),
            "missing exact bind or quit")
    def snapshot(ordinal):
        require(0 < ordinal < len(lines) and commands[ordinal-1]["request"] == dict(op="snapshot"),
                "expected a real snapshot")
        response = parse_json(lines[ordinal])
        require(response["ok"] is True, "failed snapshot used as evidence")
        return tree(response["result"], data["pid"])
    prior = snapshot(data["initial_snapshot"])
    require(CARDS["preview"] in prior, "missing initial Preview")
    previous_ids = identities(prior)
    rail_ids = rail_identities(prior)
    previous_cards = {"preview": prior[CARDS["preview"]]["runtime_id"]}
    previous_ordinal = data["initial_snapshot"]
    rows = data["cycles"]
    require(len(rows) == count, "missing settled cycles")
    prev_counters = validate_detail(data["baseline"])
    replaced = 0
    for index, row in enumerate(rows, 1):
        require(row["index"] == index and row["pid"] == data["pid"]
                and row["hwnd"] == data["hwnd"] and row["frame"] == 0
                and row["audition"] == 0 and row["phase"] == 0
                and row["run_id"] == data["initial_run_id"],
                "navigation changed transport or owned process")
        for page, ordinal in zip(("help", "preview"), row["snapshots"], strict=True):
            require(ordinal > previous_ordinal, "out-of-order snapshot")
            between = commands[previous_ordinal:ordinal-1]
            invoked = [c for c in between if c["request"]["op"] == "invoke"]
            require(len(invoked) == 1 and invoked[0]["request"]["id"] == "workspace." + page
                    and parse_json(lines[invoked[0]["ordinal"]])["ok"] is True,
                    "page was not opened by real UIA Invoke")
            nodes = snapshot(ordinal)
            require(nodes.get(CARDS[page], {}).get("enabled") is True
                    and CARDS["preview" if page == "help" else "help"] not in nodes,
                    "destination or owner boundary differs")
            require(rail_identities(nodes) == rail_ids, "both arms must retain the rail")
            current_ids = identities(nodes)
            changed = sum(a != b for a, b in zip(previous_ids, current_ids, strict=True))
            require(changed == (len(COMMON) if arm == "reference" else 0),
                    "common transport/notification runtime identity behavior differs")
            replaced += changed
            card = nodes[CARDS[page]]["runtime_id"]
            require(card != previous_cards.get(page), "stale central page card retained")
            previous_cards[page] = card
            previous_ids, previous_ordinal = current_ids, ordinal
        counters = validate_detail(row)
        require(all(counters[k] >= prev_counters[k]
                    for k in ("created", "dropped", "disconnected", "disconnect_failed"))
                and counters["disconnect_failed"] == 0 and counters["retired"] == 0,
                "nonmonotonic or unretired provider counters")
        prev_counters = counters
    require(replaced == data["common_replacements"], "common replacement count differs")
    summary, strict = screen_summary(rows, data["resources"])
    require(strict == data["strict_screen_passed"], "strict screen result differs")
    return dict(arm=arm, count=count, exe_sha256=data["exe_sha256"],
                bank_sha256=data["bank_sha256"], midi_sha256=data["midi_sha256"],
                common_replacements=replaced, resources=summary, strict_screen_passed=strict,
                provider_created=rows[-1]["providers"]["created"]-data["baseline"]["providers"]["created"],
                provider_disconnected=rows[-1]["providers"]["disconnected"]-data["baseline"]["providers"]["disconnected"])


def verify(root, commit, count):
    require(re.fullmatch(r"[0-9a-f]{40}", commit) and count in (50, 1000), "invalid proof request")
    reference, stable = [verify_arm(Path(root)/arm, commit, count, arm)
                         for arm in ("reference", "stable")]
    for key in ("exe_sha256", "bank_sha256", "midi_sha256"):
        require(reference[key] == stable[key], "paired exact inputs differ")
    require(reference["common_replacements"] == count * 2 * len(COMMON)
            and stable["common_replacements"] == 0, "paired identity reduction differs")
    return dict(schema=SCHEMA, commit=commit, reference=reference, stable=stable,
                avoided_common_identity_replacements=count*2*len(COMMON),
                measured_provider_creation_reduction=reference["provider_created"]-stable["provider_created"],
                measured_provider_disconnect_reduction=reference["provider_disconnected"]-stable["provider_disconnected"],
                full_T34_accepted=False)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder")
    p.add_argument("commit")
    p.add_argument("count", type=int, choices=(50, 1000))
    p.add_argument("--diagnose", action="store_true")
    args = p.parse_args()
    result = verify(args.folder, args.commit, args.count)
    print(json.dumps(result, sort_keys=True))
    if not args.diagnose:
        require(result["stable"]["strict_screen_passed"], "unchanged scoped resource screen failed")
