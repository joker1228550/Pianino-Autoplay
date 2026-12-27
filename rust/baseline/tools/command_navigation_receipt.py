"""Read K01 navigation from exact owned-window observations and retained bytes."""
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
from shortcut_confirmation_receipt import clear_confirmation
from search_rehearsal_receipt import (CUE, DIRTY_REASON, FILES, FLAGS, PREFERENCES, SOURCE_METRICS,
    binding_state, button, digest, owned_surface, refused_open, source_binding as search_sources,
    source_unchanged, stopped_rehearsal)

SCHEMA, PROCESS = "pianino.command-navigation.native.v1", "command-navigation"
OPEN, RESULT = "controls.search.open", "controls.search.result"
CLEAR, CLOSE = "controls.search.clear", "controls.search.close"
NOTES, VERSIONS = "Ноты и источник", "Версии и восстановление"
CAPTURES = {"command-search-880x520.png": "notes-ready", "command-source-880x520.png": "notes-open"}
ACTIONS = (
    (PROCESS + "-bind", "bind", None),
    (PROCESS + "-open-library", "invoke", "home.music"),
    (PROCESS + "-open-song", "invoke", "library.song.43"),
    ("cue", "range", "studio.seek"),
    ("focus-origin", "focus", "workspace.controls"),
    ("open-controls", "invoke", "workspace.controls"),
    ("empty-draft", "invoke", "controls.empty"),
    ("confirm-empty-draft", "invoke", "controls.empty.confirm"),
    ("dirty-find", "invoke", "controls.find"),
    ("dirty-query", "set-value", "controls.find"),
    ("dirty-refusal", "invoke", OPEN),
    ("leave-dirty-find", "invoke", "controls.cancel"),
    ("undo-draft", "invoke", "controls.undo"),
    ("find", "invoke", "controls.find"),
    ("notes-query", "set-value", "controls.find"),
    ("keep-notes-open", "keep", OPEN),
    ("versions-query", "set-value", "controls.find"),
    ("stale-notes-open", "retained-invoke", None),
    ("notes-query-again", "set-value", "controls.find"),
    ("focus-open", "focus", OPEN),
    ("notes-back", "invoke", "source.action.back"),
    ("clear", "invoke", CLEAR),
    ("close-search", "invoke", CLOSE),
    ("client_quit", "quit", None),
)
BOUNDARIES = {
    PROCESS + "-home": PROCESS + "-bind",
    PROCESS + "-library": PROCESS + "-open-library",
    PROCESS + "-studio": PROCESS + "-open-song",
    "cued": "cue", "origin-focused": "focus-origin", "controls": "open-controls",
    "empty-confirmation": "empty-draft", "empty": "confirm-empty-draft",
    "dirty-find": "dirty-find", "dirty-ready": "dirty-query",
    "dirty-refused": "dirty-refusal", "dirty-controls": "leave-dirty-find",
    "draft-restored": "undo-draft", "find": "find", "notes-ready": "notes-query",
    "versions-ready": "versions-query", "stale-refused": "stale-notes-open",
    "versions-open": "stale-notes-open", "versions-returned": "stale-notes-open",
    "notes-ready-again": "notes-query-again", "notes-focused": "focus-open",
    "notes-open": "focus-open", "notes-returned": "notes-back",
    "categories": "clear", "origin-returned": "close-search",
}
STEPS = tuple(BOUNDARIES)
SEARCHES = {
    "dirty-ready": ("ноты", NOTES, False), "dirty-refused": ("ноты", NOTES, False),
    **dict.fromkeys(("notes-ready", "notes-ready-again", "notes-focused", "notes-returned"), ("ноты", NOTES, True)),
    **dict.fromkeys(("versions-ready", "stale-refused", "versions-returned"), ("версии", VERSIONS, True)),
}
DIRTY = {"empty", "dirty-find", "dirty-ready", "dirty-refused", "dirty-controls"}
EDITOR = set(STEPS[STEPS.index("controls"):]) - {"versions-open", "notes-open", "origin-returned"}


def source_binding(commit):
    rows = search_sources(commit)
    known = {row["file"] for row in rows}
    names = ["rust/baseline/tools/" + name for name in
             ("command_navigation_window.py", "command_navigation_receipt.py", "test_command_navigation_receipt.py")]
    names += ["rust/crates/neon/src/" + name for name in
              ("win/shortcuts.rs", "win/shortcuts/navigation.rs", "win/shortcuts/navigation/tests.rs",
               "shortcuts/destinations.rs", "canvas/shortcuts.rs",
               "win/accessibility/scene.rs", "win/accessibility/actions.rs", "win/versions.rs", "win/source.rs")]
    names += [".github/workflows/pianino-c9.yml"]
    for name in names:
        if name in known:
            continue
        raw = (ROOT / name).read_bytes()
        require(raw == subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT),
                "uncommitted command navigation source: " + name)
        rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
        known.add(name)
    return rows


def editable_query(nodes, query):
    edit = nodes.get("controls.find", {})
    require(edit.get("control_type") == 50004 and 10002 in edit.get("patterns", [])
            and edit.get("value") == query and edit.get("value_readonly") is False
            and edit.get("enabled") is True and edit.get("offscreen") is False,
            "K01 editable query differs")


def search_surface(nodes, query, title=None, enabled=True):
    editable_query(nodes, query)
    opened = button(nodes, OPEN, enabled)
    result = nodes.get(RESULT, {})
    require(result.get("offscreen") is False and result.get("name")
            and result.get("control_type") == 50020, "K01 destination description missing")
    require(opened.get("name", "").startswith("Открыть: ") and "→" in opened.get("help", ""),
            "K01 destination path missing")
    if title is not None:
        require(opened["name"] == "Открыть: " + title
                and title in result["name"], "K01 selected destination differs")
    if not enabled:
        require(DIRTY_REASON in opened.get("help", ""), "K01 dirty-draft refusal missing")
    button(nodes, CLEAR)
    button(nodes, CLOSE)
    require("source.action.back" not in nodes and "versions.action.back" not in nodes,
            "K01 result already opened its destination")


def categories_surface(nodes):
    editable_query(nodes, "")
    button(nodes, CLEAR)
    button(nodes, CLOSE)
    for identity in ("controls.group.0", "controls.group.1", "controls.bind.0"):
        button(nodes, identity)
    require(OPEN not in nodes and RESULT not in nodes and "source.action.back" not in nodes
            and "versions.action.back" not in nodes, "K01 clear did not restore binding categories")


def destination_surface(nodes, destination):
    identity = "source.action.back" if destination == NOTES else "versions.action.back"
    button(nodes, identity)
    require(OPEN not in nodes and "controls.find" not in nodes, "K01 editor still exposed over destination")


def command_contract(commands):
    require([(row.get("label"), row.get("request", {}).get("op"), row.get("request", {}).get("id"))
             for row in commands if row.get("request", {}).get("op") != "snapshot"] == list(ACTIONS),
            "K01 exact action sequence differs")
    queries = {"dirty-query": "ноты", "notes-query": "ноты", "versions-query": "версии", "notes-query-again": "ноты"}
    for row in commands:
        label, request = row["label"], row["request"]
        op = request["op"]
        if op == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-(\d+)", label)
            require(request == dict(op="snapshot") and match is not None and match[1] in STEPS
                    and int(match[2]) < 20, "K01 snapshot bound")
        elif op in ("invoke", "focus", "range", "set-value"):
            require(set(request) == {"op", "id", "text", "number"}
                    and request["text"] == queries.get(label, "")
                    and type(request["number"]) in (int, float)
                    and request["number"] == (1.25 if label == "cue" else 0), "K01 action payload differs")
        elif op == "bind":
            require(set(request) == {"op", "pid", "hwnd"}
                    and all(type(request[k]) is int and request[k] > 0 for k in ("pid", "hwnd")), "K01 bind payload")
        elif op in ("keep", "retained-invoke"):
            require(request.get("key") == "old-notes-open"
                    and set(request) == ({"op", "id", "key"} if op == "keep" else {"op", "key"}),
                    "K01 retained destination payload")
        else:
            require(request == dict(op="quit"), "K01 unexpected operation")


def observation_order(rows, commands):
    require([row.get("step") for row in rows] == list(STEPS), "K01 exact observation sequence differs")
    previous = 0
    for row in rows:
        ordinal, step = row.get("command"), row["step"]
        require(type(ordinal) is int and previous < ordinal <= len(commands), "K01 reused observation")
        command = commands[ordinal - 1]
        require(command["request"] == dict(op="snapshot") and command["label"].startswith(step + "-snapshot-"),
                "K01 observation rebound")
        prior = [item["label"] for item in commands[:ordinal - 1] if item["request"]["op"] != "snapshot"]
        require(prior and prior[-1] == BOUNDARIES[step], "K01 observation crossed action boundary")
        previous = ordinal
    return {row["step"]: row for row in rows}


def transcript(root, report, owner):
    commands = report["commands"]
    command_contract(commands)
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    require(len(replies) == len(commands) + 1 and report.get("client_exit") == 0
            and replies[0] == report.get("client") == dict(ready=True, apartment="MTA", api="System.Windows.Automation"),
            "K01 actual UIA transcript differs")
    bound, snapshots, labels = False, {}, set()
    for ordinal, (command, reply, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        require(command.get("ordinal") == ordinal and command["label"] not in labels
                and command.get("response_bytes") == len(line) and command.get("response_sha256") == digest(line),
                "K01 command/reply bytes differ")
        labels.add(command["label"])
        request, result = command["request"], reply.get("result")
        if command["label"] == "dirty-refusal":
            refused_open(reply)
            continue
        if request["op"] == "retained-invoke" or request["op"] == "snapshot" and reply.get("ok") is False:
            stale_refusal(reply)
            continue
        require(reply.get("ok") is True, "K01 native operation failed")
        if request["op"] == "bind":
            require(request["pid"] == result.get("process_id") == owner["pid"]
                    and request["hwnd"] == result.get("native_window_handle") == owner["hwnd"]
                    and result.get("automation_id") == "pianino.studio", "K01 owner binding differs")
            bound = True
        elif request["op"] == "snapshot":
            require(bound, "K01 unbound snapshot")
            snapshots[ordinal] = tree(result, owner["pid"])
            owned_surface(snapshots[ordinal], owner)
        elif request["op"] == "keep":
            require(bound and result.get("process_id") == owner["pid"]
                    and result.get("automation_id") == OPEN and result.get("retained_invoke") is True,
                    "K01 did not retain actual Open provider")
        else:
            require(bound and result is True, "K01 unowned native response")
    return snapshots


def returned(before, after, before_nodes, after_nodes):
    require(before["saved_bindings"] == after["saved_bindings"]
            and before["draft_bindings"] == after["draft_bindings"], "K01 return replaced bindings")
    for key in ("121", "123", "124", "126", "127", "128", "130", "132", "134", "135", "136", "137", "138", "139"):
        require(before["preferences"][key] == after["preferences"][key], "K01 return lost query/selection context: " + key)
    before_focus = {key for key, row in before_nodes.items() if key != "pianino.studio" and row.get("focused") is True}
    after_focus = {key for key, row in after_nodes.items() if key != "pianino.studio" and row.get("focused") is True}
    require(before_focus and before_focus == after_focus, "K01 return lost actual focused control")


def input_contract(report, rows, snapshots, owner):
    keys = (("versions-enter", 13, "stale-refused", "versions-open"),
            ("versions-escape", 27, "versions-open", "versions-returned"))
    require(len(report.get("owned_keys", [])) == len(keys), "K01 owned keyboard count differs")
    for record, (step, key, before, after) in zip(report["owned_keys"], keys):
        require(record == dict(step=step, key=key, process=PROCESS, pid=owner["pid"], hwnd=owner["hwnd"],
            command=rows[before]["command"], physical=False,
            messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]), "K01 keyboard owner/boundary differs")
        require(all(row["request"] == dict(op="snapshot") and row["label"].startswith(after + "-snapshot-")
                    for row in report["commands"][rows[before]["command"]:rows[after]["command"]]),
                "K01 keyboard crossed another operation")
    nodes = snapshots[rows["notes-focused"]["command"]]
    rx, ry, _, _ = nodes["pianino.studio"]["bounds"]
    x, y, width, height = nodes[OPEN]["bounds"]
    point = [int(x - rx + width // 2), int(y - ry + height // 2)]
    require(0 <= point[0] < 880 and 0 <= point[1] < 520, "K01 click is outside client")
    require(report.get("pointer") == [dict(label="notes-pointer", id=OPEN, point=point, pid=owner["pid"],
        hwnd=owner["hwnd"], command=rows["notes-focused"]["command"], physical=False,
        messages=[[0x200, 0], [0x201, 1], [0x202, 0]])], "K01 pointer owner/boundary differs")


def verify(root, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("execution_completed") is True and report.get("clean_exits") == 1
            and report.get("cleanup_errors") == [] and "failure" not in report
            and all(report.get(key) is False for key in FLAGS)
            and report.get("fixture_clocked_output") is True and report.get("synthetic_bank") is True
            and type(report.get("elapsed_ms")) is int and 0 < report["elapsed_ms"] <= 240000,
            "K01 execution, budget or scope differs")
    require(report.get("source_files") == source_binding(commit), "K01 exact sources differ")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    require(set(files) == set(FILES) and len(files) == len(report["files"]), "K01 retained file inventory differs")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes()
            and files["library-before.pnlib"] == files["library-after.pnlib"], "K01 changed source/profile/library bytes")
    inputs = parse_json(files["focused-inputs.json"])
    require(inputs.get("commit") == commit and inputs.get("tree") == report["tree"]
            and inputs.get("exe_sha256") == report.get("exe_sha256")
            and inputs.get("bank_sha256") == report.get("bank_sha256") == BANK_SHA256
            and inputs.get("midi_sha256") == digest(fixture_bytes()), "K01 retained release/input binding differs")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent / "bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners, attempts = report.get("processes", []), report.get("launch_attempts", [])
    require(len(owners) == len(attempts) == 1, "K01 process inventory differs")
    owner, attempt = owners[0], attempts[0]
    args = owner.get("args")
    require(owner.get("label") == PROCESS and all(type(owner.get(key)) is int and owner[key] > 0 for key in ("pid", "hwnd"))
            and type(args) is list and len(args) == 6 and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
            and PureWindowsPath(args[0]).name == "pianino-neon.exe"
            and all(attempt.get(key) == owner[key] for key in ("label", "pid", "args"))
            and attempt.get("ci_bank_fixture") == CI_BANK_FIXTURE, "K01 launch ownership differs")
    for stream in ("stdout", "stderr"):
        name = PROCESS + "-" + stream + ".log"
        require(attempt.get(stream) == name and (root / name).is_file() and (root / name).stat().st_size <= 4 * 1024 * 1024,
                "K01 original startup log missing")
    require(report.get("process_exits") == [dict(label=PROCESS, pid=owner["pid"], code=0)], "K01 clean exit missing")
    snapshots = transcript(root, report, owner)
    rows = observation_order(report["observations"], report["commands"])
    original = rows["controls"]["saved_bindings"]
    require(original[:3] == [113, 114, 115], "K01 original transport bindings differ")
    loaded = rows[PROCESS + "-studio"]
    require(loaded["values"]["286"] == 43 and loaded["values"]["70"] == 9 and loaded["values"]["316"] > 0,
            "K01 original local source missing")
    for index, step in enumerate(STEPS):
        row = rows[step]
        require(row.get("command") in snapshots and row.get("process") == PROCESS and row.get("pid") == owner["pid"]
                and row.get("hwnd") == owner["hwnd"] and row.get("kind") == "studio" and row.get("size") == [880, 520],
                "K01 observation ownership/viewport differs")
        nodes = snapshots[row["command"]]
        geometry(nodes, row["size"])
        require(set(row.get("values", {})) == {str(key) for key in SOURCE_METRICS}
                and all(type(value) is int for value in row["values"].values())
                and row.get("phase") == "Ready" and row.get("game_open") == 0
                and row["values"]["43"] == row["values"]["981"] == 0, "K01 started output/training/game")
        stopped_rehearsal(row.get("rehearsal", {}), 0)
        binding_state(row, original, opened=step in EDITOR, dirty=step in DIRTY)
        if step == "empty-confirmation":
            clear_confirmation(nodes, sum(key != 0 for key in original), len(original))
        if step in SEARCHES:
            search_surface(nodes, *SEARCHES[step])
        if step == "categories":
            categories_surface(nodes)
        if step == "notes-open":
            destination_surface(nodes, NOTES)
        if step == "versions-open":
            destination_surface(nodes, VERSIONS)
        if index >= STEPS.index(PROCESS + "-studio"):
            source_unchanged(loaded, row, CUE if index >= STEPS.index("cued") else 0)
    for before, after in (("stale-refused", "versions-returned"), ("notes-focused", "notes-returned")):
        returned(rows[before], rows[after], snapshots[rows[before]["command"]], snapshots[rows[after]["command"]])
    for step in ("origin-focused", "origin-returned"):
        require(snapshots[rows[step]["command"]].get("workspace.controls", {}).get("focused") is True,
                "K01 close lost originating actual focus")
    require(OPEN not in snapshots[rows["origin-returned"]["command"]], "K01 close left editor visible")
    input_contract(report, rows, snapshots, owner)
    captures = report.get("captures", [])
    require([row.get("file") for row in captures] == list(CAPTURES), "K01 exact capture inventory differs")
    for capture in captures:
        step = CAPTURES[capture["file"]]
        require(capture.get("step") == step and capture.get("command") == rows[step]["command"]
                and capture.get("pid") == owner["pid"] and capture.get("hwnd") == owner["hwnd"]
                and capture.get("capture_hwnd") == owner["hwnd"] and capture.get("dpi") == 96
                and capture.get("width") == 880 and capture.get("height") == 520, "K01 capture ownership differs")
        _, _, rgb = png_pixels(checked(root, capture), (880, 520))
        require(len(set(zip(rgb[0::3], rgb[1::3], rgb[2::3]))) >= 24, "K01 actual raster is blank")
    return dict(schema=SCHEMA, commit=commit, tree=report["tree"], passed=True,
                explicit_keyboard_pointer_uia_navigation=True, stale_destination_refused=True,
                dirty_bindings_refused=True, exact_search_return=True, actual_origin_focus_restored=True,
                source_cue_bindings_and_library_preserved=True, captures=len(captures),
                physical_input=False, physical_sound=False, native_manual_narrator=False, full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    result = json.dumps(verify(args.folder, args.commit), ensure_ascii=False, indent=2) + "\n"
    if args.output:
        args.output.write_text(result, encoding="utf-8", newline="\n")
    print(result, end="")


if __name__ == "__main__":
    main()
