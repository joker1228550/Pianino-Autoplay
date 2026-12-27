"""Independent retained-byte readback for confirmed document clear."""
import argparse
import json
from pathlib import Path, PureWindowsPath
import re
import subprocess

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from browser_receipt import png_pixels
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, fixture_bytes, variant_bytes
from r2_personal_assist_receipt import ROOT, checked_binary, source_tree, skill_bytes
from score_fragment_receipt import stale_refusal
from search_rehearsal_receipt import FILES, FLAGS, button, digest, owned_surface, source_binding as base_sources

SCHEMA, PROCESS = "pianino.clear-document.native.v1", "clear-document"
CONFIRM, CANCEL = "studio.clear.confirm", "studio.clear.cancel"
STEPS = (PROCESS + "-home", PROCESS + "-library", PROCESS + "-studio", "cued",
         "first-menu", "first-confirmation", "cancel-focused", "cancelled", "second-menu", "second-confirmation",
         "stale-refused", "escaped", "final-menu", "final-confirmation", "outside-retained",
         "confirm-focused", "cleared", "home-retained")
CONFIRMATIONS = {"first-confirmation", "cancel-focused", "second-confirmation", "stale-refused", "final-confirmation",
                 "outside-retained", "confirm-focused"}
ACTIONS = (
    (PROCESS + "-bind", "bind", None),
    (PROCESS + "-open-library", "invoke", "home.music"),
    (PROCESS + "-open-song", "invoke", "library.song.43"),
    ("cue", "range", "studio.seek"),
    ("first-menu", "invoke", "workspace.more"),
    ("first-open", "invoke", "studio.clear"),
    ("keep-old-confirm", "keep", CONFIRM),
    ("focus-cancel", "focus", CANCEL),
    ("second-menu", "invoke", "workspace.more"),
    ("second-open", "invoke", "studio.clear"),
    ("stale-confirm", "retained-invoke", None),
    ("final-menu", "invoke", "workspace.more"),
    ("final-open", "invoke", "studio.clear"),
    ("focus-confirm", "focus", CONFIRM),
    ("stale-after-clear", "retained-invoke", None),
    ("client_quit", "quit", None),
)
BOUNDARIES = {
    PROCESS + "-home": PROCESS + "-bind", PROCESS + "-library": PROCESS + "-open-library",
    PROCESS + "-studio": PROCESS + "-open-song", "cued": "cue",
    "first-menu": "first-menu", "first-confirmation": "first-open",
    "cancel-focused": "focus-cancel", "cancelled": "focus-cancel",
    "second-menu": "second-menu", "second-confirmation": "second-open",
    "stale-refused": "stale-confirm", "escaped": "stale-confirm",
    "final-menu": "final-menu", "final-confirmation": "final-open", "outside-retained": "final-open",
    "confirm-focused": "focus-confirm", "cleared": "focus-confirm", "home-retained": "stale-after-clear",
}


def command_contract(commands):
    require([(row.get("label"), row.get("request", {}).get("op"), row.get("request", {}).get("id"))
             for row in commands if row.get("request", {}).get("op") != "snapshot"] == list(ACTIONS),
            "clear exact action sequence differs")
    for row in commands:
        request, label = row["request"], row["label"]
        op = request["op"]
        if op == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-(\d+)", label)
            require(request == dict(op="snapshot") and match is not None and match[1] in STEPS
                    and int(match[2]) < 20, "clear snapshot bound")
        elif op in ("invoke", "focus", "range"):
            require(set(request) == {"op", "id", "text", "number"} and request["text"] == ""
                    and type(request["number"]) in (int, float)
                    and request["number"] == (1.25 if label == "cue" else 0), "clear action payload differs")
        elif op == "bind":
            require(set(request) == {"op", "pid", "hwnd"}
                    and all(type(request[k]) is int and request[k] > 0 for k in ("pid", "hwnd")), "clear bind payload")
        elif op in ("keep", "retained-invoke"):
            require(request.get("key") == "old-clear-confirm"
                    and set(request) == ({"op", "id", "key"} if op == "keep" else {"op", "key"}),
                    "clear retained provider payload")
        else:
            require(request == dict(op="quit"), "clear unexpected operation")


def observation_order(rows, commands):
    require(tuple(row.get("step") for row in rows) == STEPS, "clear observation order")
    previous = 0
    for row in rows:
        ordinal, step = row.get("command"), row["step"]
        require(type(ordinal) is int and previous < ordinal <= len(commands), "clear reused observation")
        command = commands[ordinal - 1]
        require(command["request"] == dict(op="snapshot") and command["label"].startswith(step + "-snapshot-"),
                "clear observation rebound")
        prior = [item["label"] for item in commands[:ordinal - 1] if item["request"]["op"] != "snapshot"]
        require(prior and prior[-1] == BOUNDARIES[step], "clear observation crossed action boundary")
        previous = ordinal
    return {row["step"]: row for row in rows}


def input_contract(report, rows, owner):
    keys = (("cancel-enter", 13, "cancel-focused", "cancelled"),
            ("cancel-escape", 27, "stale-refused", "escaped"),
            ("confirm-enter", 13, "confirm-focused", "cleared"))
    require(len(report.get("owned_keys", [])) == len(keys), "clear owned keyboard count differs")
    for record, (step, key, before, after) in zip(report["owned_keys"], keys):
        require(record == dict(step=step, key=key, process=PROCESS, pid=owner["pid"], hwnd=owner["hwnd"],
            command=rows[before]["command"], physical=False,
            messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]), "clear keyboard owner/boundary differs")
        require(all(row["request"] == dict(op="snapshot") and row["label"].startswith(after + "-snapshot-")
                    for row in report["commands"][rows[before]["command"]:rows[after]["command"]]),
                "clear keyboard crossed another operation")
    require(report.get("pointer") == [dict(step="outside-pointer", point=[4, 100], pid=owner["pid"],
        hwnd=owner["hwnd"], command=rows["final-confirmation"]["command"], physical=False,
        messages=[[0x200, 0], [0x201, 1], [0x202, 0]])], "clear outside pointer owner/boundary differs")


def source_binding(commit):
    rows = base_sources(commit)
    known = {row["file"] for row in rows}
    names = ["rust/baseline/tools/" + name for name in
             ("clear_document_window.py", "clear_document_receipt.py", "test_clear_document_receipt.py")]
    names += ["rust/crates/neon/src/" + name for name in
              ("win/workspace/clear.rs", "win/workspace/clear/tests.rs", "win/workspace.rs",
               "canvas/workspace.rs", "win/document.rs", "win/versions.rs", "win/accessibility/scene.rs")]
    names += [".github/workflows/pianino-c9.yml"]
    for name in names:
        if name not in known:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT),
                    "uncommitted clear source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    return rows


def confirmation(nodes):
    button(nodes, CANCEL)
    button(nodes, CONFIRM)
    require(not any(name in nodes for name in ("studio.play", "studio.seek", "workspace.more", "home.music")),
            "covered document still exposes actions")
    actionable = {name for name, row in nodes.items() if 10000 in row.get("patterns", [])}
    require(actionable == {CONFIRM, CANCEL}, "clear action inventory differs")
    require(any("Файлы библиотеки сохранятся" in row.get("name", "") for row in nodes.values()),
            "clear preservation explanation missing")


def recovery_payload(raw):
    require(len(raw) >= 95 and raw[:8] == b"PNRCOV01", "recovery header missing")
    size = int.from_bytes(raw[24:28], "little")
    title_len = int.from_bytes(raw[61:63], "little")
    head = 63 + title_len
    require(0 < title_len <= 4096 and head + 32 + size == len(raw), "recovery bounds differ")
    require(size > 0 and raw[63:head].decode("utf-8"), "recovery project or title missing")
    require(raw[28] == 2 and bytes.fromhex(digest(raw[:head])) == raw[head:head + 32],
            "recovery reason or header checksum differs")
    payload = raw[head + 32:]
    require(bytes.fromhex(digest(payload)) == raw[29:61], "recovery payload checksum differs")
    return payload


def verify(root, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("execution_completed") is True and report.get("clean_exits") == 1
            and report.get("cleanup_errors") == [] and "failure" not in report
            and all(report.get(key) is False for key in FLAGS)
            and report.get("fixture_clocked_output") is True and report.get("synthetic_bank") is True
            and type(report.get("elapsed_ms")) is int and 0 < report["elapsed_ms"] <= 240000,
            "clear execution, scope or deadline differs")
    require(report.get("source_files") == source_binding(commit), "clear source binding differs")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    require(set(files) == set(FILES) | {"recovery-0.pnversion"} and len(files) == len(report["files"]), "clear retained file inventory")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes()
            and files["library-before.pnlib"] == files["library-after.pnlib"], "clear changed source/profile/library bytes")
    require(report.get("recovery") == ["recovery-0.pnversion"] and fixture_bytes() in recovery_payload(files["recovery-0.pnversion"]),
            "clear recovery does not retain the original exercise")
    inputs = parse_json(files["focused-inputs.json"])
    require(inputs.get("commit") == commit and inputs.get("tree") == report["tree"]
            and inputs.get("exe_sha256") == report.get("exe_sha256")
            and inputs.get("bank_sha256") == report.get("bank_sha256") == BANK_SHA256
            and inputs.get("midi_sha256") == digest(fixture_bytes()), "clear release binding differs")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent / "bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners = report.get("processes", [])
    require(len(owners) == len(report.get("launch_attempts", [])) == 1, "clear process inventory")
    owner = owners[0]
    require(owner.get("label") == PROCESS and all(type(owner.get(k)) is int and owner[k] > 0 for k in ("pid", "hwnd")), "clear process identity")
    attempt, args = report["launch_attempts"][0], owner.get("args")
    require(type(args) is list and len(args) == 6 and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
            and PureWindowsPath(args[0]).name == "pianino-neon.exe"
            and all(attempt.get(key) == owner[key] for key in ("label", "pid", "args"))
            and attempt.get("ci_bank_fixture") == CI_BANK_FIXTURE, "clear launch ownership differs")
    for stream in ("stdout", "stderr"):
        name = PROCESS + "-" + stream + ".log"
        require(attempt.get(stream) == name and (root / name).is_file() and (root / name).stat().st_size <= 4 * 1024 * 1024,
                "clear original startup log missing")
    require(report.get("process_exits") == [dict(label=PROCESS, pid=owner["pid"], code=0)], "clear native exit missing")
    lines = checked(root, report["transcript"]).splitlines(keepends=True)
    commands = report["commands"]
    command_contract(commands)
    require(len(lines) == len(commands) + 1 and report.get("client_exit") == 0
            and parse_json(lines[0]) == report.get("client") == dict(ready=True, apartment="MTA", api="System.Windows.Automation"), "clear actual UIA transcript")
    snapshots, labels, bound, refusals = {}, set(), False, set()
    for ordinal, (command, line) in enumerate(zip(commands, lines[1:]), 1):
        require(command.get("ordinal") == ordinal and command["label"] not in labels
                and command.get("response_bytes") == len(line) and command.get("response_sha256") == digest(line), "clear command receipt bytes")
        labels.add(command["label"])
        request, reply = command["request"], parse_json(line)
        op, result = request["op"], reply.get("result")
        if op == "retained-invoke":
            require(command["label"] in ("stale-confirm", "stale-after-clear") and request.get("key") == "old-clear-confirm", "unplanned stale command")
            stale_refusal(reply)
            refusals.add(command["label"])
            continue
        if op == "snapshot" and reply.get("ok") is False:
            stale_refusal(reply)
            continue
        require(reply.get("ok") is True, "clear actual UIA operation failed")
        if op == "bind":
            require(not bound and request["pid"] == result.get("process_id") == owner["pid"]
                    and request["hwnd"] == result.get("native_window_handle") == owner["hwnd"], "clear UIA owner binding")
            bound = True
        elif op == "snapshot":
            require(bound, "clear snapshot before bind")
            snapshots[ordinal] = tree(result, owner["pid"])
        elif op == "keep":
            require(bound and result.get("automation_id") == CONFIRM and result.get("retained_invoke") is True
                    and result.get("process_id") == owner["pid"], "clear actual retained provider")
        else:
            require(bound and result is True, "clear unowned operation")
    require(refusals == {"stale-confirm", "stale-after-clear"}, "clear stale refusals missing")
    observations = report["observations"]
    by_step = observation_order(observations, commands)
    loaded = observations[3]
    for row in observations:
        require(row.get("command") in snapshots and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"]
                and row.get("size") == [880, 520] and row.get("phase") == "Ready" and row.get("game_open") == 0
                and row["values"]["43"] == row["values"]["981"] == 0, "clear observation owner or silent state")
        nodes = snapshots[row["command"]]
        geometry(nodes, row["size"])
        owned_surface(nodes, owner)
        if row["step"] in CONFIRMATIONS:
            confirmation(nodes)
        if row["step"] in ("first-confirmation", "cancel-focused", "second-confirmation", "final-confirmation"):
            require(nodes[CANCEL].get("focused") is True, "clear initial focus is not Cancel")
        if row["step"] == "confirm-focused":
            require(nodes[CONFIRM].get("focused") is True, "clear did not explicitly focus Confirm")
        if row["step"] in ("cleared", "home-retained"):
            require("home.music" in nodes and "studio.play" not in nodes and row["values"]["70"] == 0
                    and row["values"]["0"] == 0 and row["values"]["315"] == 1, "clear did not produce empty stopped Home")
        elif STEPS.index(row["step"]) >= 3:
            require(row["project_sha256"] == loaded["project_sha256"] and row["values"]["0"] == loaded["values"]["0"]
                    and row["values"]["70"] == 9 and row["values"]["286"] == 43, "clear changed document before confirmation")
    input_contract(report, by_step, owner)
    captures = report.get("captures", [])
    require(len(captures) == 1 and captures[0].get("file") == "clear-document-880x520.png"
            and captures[0].get("step") == "first-confirmation" and captures[0].get("capture_hwnd") == owner["hwnd"]
            and captures[0].get("command") == by_step["first-confirmation"]["command"]
            and captures[0].get("pid") == owner["pid"] and captures[0].get("hwnd") == owner["hwnd"]
            and captures[0].get("width") == 880 and captures[0].get("height") == 520
            and captures[0].get("dpi") == 96, "clear screenshot identity")
    width, height, pixels = png_pixels(checked(root, captures[0]), (880, 520))
    require((width, height) == (880, 520) and len(set(pixels)) > 4, "clear rendered screenshot is empty")
    return dict(schema=SCHEMA, commit=commit, tree=report["tree"], passed=True, observations=len(observations),
                actual_uia=True, original_files_preserved=True, recovery_retained=True,
                full_tz_accepted=False, physical_acceptance=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    result = verify(args.root, args.commit)
    text = json.dumps(result, ensure_ascii=False, indent=2) + "\n"
    if args.output:
        args.output.write_text(text, encoding="utf-8", newline="\n")
    else:
        print(text, end="")


if __name__ == "__main__":
    main()
