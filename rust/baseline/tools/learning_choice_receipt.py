"""Read exact direct-Learning choices; a baseline must reproduce one specific defect."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re

from accessibility_receipt import parse_json, require
from appearance_receipt import checked
from assist_owner_receipt import LEVELS, MODES, SPEEDS, native_tree

BASELINE = "a99f22cc8a9f564f4229f5d0d4263c61ecf56e72"
DEFAULT = (True, 2, 100)
CASES = (("fixed-easy-85", (True, 1, 85)), ("adaptive-hard-70", (False, 3, 70)))


def choice(value):
    require(isinstance(value, (list, tuple)) and len(value) == 3
            and type(value[0]) is bool and type(value[1]) is int and 0 <= value[1] <= 4
            and type(value[2]) is int and value[2] in (50, 70, 85, 100), "Invalid Assist choice")
    return tuple(value)


def stored_selection(raw, layout):
    require(layout in ("studio", "virtual") and type(raw) is bytes,
            "Unknown preference layout or bytes")
    width = (4 if len(raw) == 16 and raw[:8] == b"PNASST1\0" else
             5 if len(raw) == 18 and raw[:8] == b"PNASST2\0" else 0)
    require(width != 0, "The accepted preference is not an exact supported format")
    result = []
    for at in (8, 8 + width):
        fields = raw[at:at + width]
        present, fixed, level, speed = fields[:4]
        if present == 0:
            require(fields == bytes(width), "Absent preference slot carries data")
            result.append(None)
        else:
            require(present == 1 and fixed in (0, 1), "Malformed preference slot")
            hints = fields[4] if width == 5 else 1
            require(hints in (0, 1), "Malformed preference feedback flag")
            result.append((*choice((bool(fixed), level, speed)), bool(hints)))
    return result[layout == "virtual"]


def stored_choice(raw, layout):
    selected = stored_selection(raw, layout)
    return selected[:3] if selected is not None else None


def native_choice(nodes):
    def selected(control, allowed):
        row = nodes.get(str(control), {})
        names = row.get("selection_names")
        require(isinstance(names, list) and len(names) == 1 and names[0] in allowed,
                "Missing actual native selection: " + str(control))
        return allowed.index(names[0])
    mode = selected(1001, MODES)
    ceiling = selected(1002, LEVELS) if mode == 5 else mode
    speed = (50, 70, 85, 100)[selected(1003, SPEEDS)]
    require(nodes.get("1006", {}).get("enabled") is True, "A failed plan is not the baseline defect")
    return choice((mode != 5, ceiling, speed))


def validate_case(row, mode, accepted, after, nodes):
    require(mode in ("baseline", "candidate"), "Unknown Learning proof mode")
    wanted = choice(row.get("expected"))
    saved = stored_choice(accepted, row.get("layout"))
    require((saved == wanted or saved is None and wanted == DEFAULT) and accepted == after,
            "Learning did not retain the exact accepted preference bytes")
    actual = native_choice(nodes)
    target = DEFAULT if mode == "baseline" else wanted
    require(mode != "baseline" or wanted != DEFAULT, "A default preference cannot expose this defect")
    require(actual == target, f"Learning choice differs: accepted={wanted}, actual={actual}, mode={mode}")
    prepared = row.get("prepared", {})
    require(choice(prepared.get("choice")) == target and prepared.get("desk_speed") == target[2],
            "Native settings do not match the actual prepared Session and Desk")
    for key, expected in dict(frame=0, run_id=0, phase=0, training=1, audition=0).items():
        require(type(prepared.get(key)) is int and prepared[key] == expected,
                "Learning entry started or replaced transport: " + key)
    require(prepared.get("game") in (-1, 0), "Learning entry started a game route")
    before, returned = row.get("source_before"), row.get("source_after")
    require(isinstance(before, list) and len(before) == 5
            and all(type(value) is int for value in before)
            and 0 < before[0] < before[1] and before[2:] == [0, 0, 0]
            and returned == before, "Cancel did not return the exact idle source and cue")
    require(row.get("source_before_sha256") == row.get("source_after_sha256")
            and re.fullmatch(r"[0-9a-f]{64}", row.get("source_before_sha256", "")),
            "Learning changed the original MIDI")
    require(type(row.get("owner_pid")) is int and row["owner_pid"] > 0
            and type(row.get("owner_hwnd")) is int and row["owner_hwnd"] > 0,
            "Learning observation lacks its live native owner")
    return actual


def verify(root):
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == "pianino.learning-choice.native.v1"
            and report.get("execution_completed") is True and report.get("passed") is True
            and not report.get("failure") and not report.get("cleanup_errors"),
            "Learning choice proof did not complete cleanly")
    mode = report.get("mode")
    require(mode in ("baseline", "candidate"), "Learning mode missing")
    require(re.fullmatch(r"[0-9a-f]{40}", report.get("product_commit", ""))
            and re.fullmatch(r"[0-9a-f]{40}", report.get("harness_commit", "")),
            "Product and harness source identities are missing")
    require(report["product_commit"] == (BASELINE if mode == "baseline" else report["harness_commit"]),
            "Wrong baseline/candidate product source")
    require(report.get("product_source_unchanged") is True and report.get("product_source_files")
            and report.get("harness_source_files"), "Exact source inputs were not retained")
    inputs = parse_json(checked(root, report.get("inputs_receipt", {})))
    require(inputs.get("commit") == report["product_commit"]
            and inputs.get("exe_sha256") == report.get("exe_sha256")
            and inputs.get("bank_sha256") == report.get("bank_sha256")
            and inputs.get("full_corpus") is False and inputs.get("user_playlist") is False,
            "Product binary/assets are not bound to the requested source-only build")
    for name, field in (("pianino-neon.exe", "exe_sha256"), ("pianino-profile.exe", "worker_sha256")):
        retained = root.parent / "bin" / name
        require(retained.is_file() and not retained.is_symlink()
                and sha256(retained.read_bytes()).hexdigest() == inputs.get(field),
                "Retained tested executable differs: " + name)
    for name in ("physical_input", "physical_sound", "physical_game", "full_tz_accepted",
                 "production_acceptance", "forced_completion"):
        require(report.get(name) is False, "Software proof claims broader acceptance: " + name)
    commands = report.get("commands", [])
    raw = checked(root, report.get("transcript", {})).splitlines(keepends=True)
    require(1 <= len(commands) <= 8192 and len(raw) == len(commands) + 1
            and parse_json(raw[0]) == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and report.get("client_exit") == 0, "Native command transcript is incomplete")
    replies = {}
    labels = set()
    for ordinal, (command, line) in enumerate(zip(commands, raw[1:]), 1):
        require(command.get("ordinal") == ordinal and command.get("label") not in labels
                and command.get("response_bytes") == len(line)
                and command.get("response_sha256") == sha256(line).hexdigest(),
                "Native command/reply identity changed")
        labels.add(command.get("label"))
        replies[ordinal] = parse_json(line)
    rows = report.get("learning_choices", [])
    require(len(rows) == len(CASES) and [row.get("case") for row in rows] == [c[0] for c in CASES],
            "Both distinct accepted choices must be tested")
    for row, (_, expected) in zip(rows, CASES):
        require(choice(row.get("expected")) == expected and row.get("layout") == "studio",
                "The defined before/after scenario changed")
        ordinal = row.get("panel_snapshot")
        require(type(ordinal) is int and 1 <= ordinal <= len(commands)
                and commands[ordinal - 1]["request"].get("op") == "snapshot"
                and replies[ordinal].get("ok") is True, "Selected native dialog snapshot is missing")
        nodes = native_tree(replies[ordinal]["result"], row["owner_pid"])
        accepted = checked(root, row["preference_before"])
        after = checked(root, row["preference_after"])
        validate_case(row, mode, accepted, after, nodes)
        start, stop, entry = (row.get(name) for name in ("accepted_start", "accepted_stop", "learning_entry"))
        require(all(type(value) is int for value in (start, stop, entry))
                and 0 < start < stop < entry < ordinal, "The accepted choice did not precede fresh Learning")
        for number, identity in ((start, "1006"), (stop, "studio.stop"), (entry, "learning.step.2")):
            require(commands[number - 1]["request"].get("op") == "invoke"
                    and commands[number - 1]["request"].get("id") == identity
                    and replies[number].get("ok") is True, "Missing real accepted UI action")
        require(row.get("seed_pid", 0) > 0 and row["seed_pid"] != row["owner_pid"],
                "Restored choice was not tested after an application restart")
        seeded = row.get("seed_panel_snapshot")
        require(type(seeded) is int and 0 < seeded < start
                and commands[seeded - 1]["request"].get("op") == "snapshot"
                and replies[seeded].get("ok") is True
                and native_choice(native_tree(replies[seeded]["result"], row["seed_pid"])) == expected,
                "The earlier accepted native dialog did not contain this choice")
        owners = [p for p in report.get("processes", []) if p.get("label") == row["case"]]
        seeds = [p for p in report.get("processes", []) if p.get("label") == row["case"] + "-accept"]
        require(len(owners) == len(seeds) == 1
                and owners[0].get("pid") == row["owner_pid"]
                and owners[0].get("hwnd") == row["owner_hwnd"]
                and seeds[0].get("pid") == row["seed_pid"], "Native source owner identity changed")
        for process in (*owners, *seeds):
            exits = [e for e in report.get("process_exits", []) if e.get("label") == process["label"]]
            require(len(exits) == 1 and exits[0].get("pid") == process["pid"]
                    and type(exits[0].get("code")) is int and exits[0]["code"] == 0,
                    "Observed native process did not exit cleanly")
    return dict(schema="pianino.learning-choice.readback.v1", passed=True, mode=mode,
                product_commit=report["product_commit"], harness_commit=report["harness_commit"],
                cases=len(rows), baseline_defect_reproduced=mode == "baseline",
                physical_input=False, physical_sound=False, full_tz_accepted=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    result = verify(args.root.resolve(strict=True))
    encoded = json.dumps(result, ensure_ascii=False, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded, encoding="utf-8")
    print(encoded)
