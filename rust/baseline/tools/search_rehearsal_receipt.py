"""Read S01/K01 navigation without preparing Training or opening a MIDI input."""
import argparse
from hashlib import sha256
import json
import math
from pathlib import Path, PureWindowsPath
import re
import subprocess

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from browser_receipt import png_pixels
from r2_personal_assist_receipt import (FLAGS as PERSONAL_FLAGS, ROOT, checked_binary,
    source_binding as personal_sources, source_tree, skill_bytes)
from r2_personal_assist_inputs import (BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI,
    fixture_bytes, variant_bytes)
from shortcut_confirmation_receipt import clear_confirmation

SCHEMA = "pianino.search-rehearsal.native.v2"
PROCESS = "search-rehearsal"
CUE = 55125
FLAGS = (*PERSONAL_FLAGS, "midi_input_opened", "rehearsal_monitor_started",
         "rehearsal_take_started", "rehearsal_file_saved", "shortcut_profile_saved",
         "native_manual_narrator")
PREFERENCES = tuple(range(120, 140))
REHEARSAL = tuple(range(60, 77))
SOURCE_METRICS = (0, 1, 2, 3, 5, 7, 8, 9, 11, 20, 29, 43, 70, 140, 141, 286,
    315, 316, 400, 402, 404, 690, 691, 692, 693, 694, 695, 697, 719, 790, 791, 792, 793, 981)
HOME_REASON = "Сначала откройте композицию в Студии"
DIRTY_REASON = "Сначала сохраните или отмените изменения клавиш"
DESTINATION = "Обучение → MIDI-репетиция"
FRAGMENT_HINT = "Откройте «Настроить помощь», затем выберите фрагмент."
CAPTURE = "search-rehearsal-880x520.png"


def compact_pixels(data):
    """Decode the actual K01 viewport, including every RGB scanline and CRC."""
    width, height, rgb = png_pixels(data, (880, 520))
    colors = len(set(zip(rgb[0::3], rgb[1::3], rgb[2::3])))
    require(colors >= 24, "search actual compact pixels")
    return width, height, colors


FILES = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
    "source-after.mid", "variant-after.mid", "corrupt-after.mid", "skill-after.json",
    "library-before.pnlib", "library-after.pnlib")
EXTRA_SOURCES = tuple("rust/baseline/tools/" + name for name in (
    "search_rehearsal_window.py", "search_rehearsal_receipt.py", "test_search_rehearsal_receipt.py",
    "shortcut_confirmation_receipt.py", "test_shortcut_confirmation_receipt.py",
    "attempt_review_window.py", "accessibility_receipt.py", "appearance_receipt.py",
    "browser_receipt.py", "browser_window.py", "midi_output_receipt.py")) + tuple(
    "rust/crates/neon/src/" + name for name in (
        "shortcuts.rs", "shortcuts/confirmation.rs", "shortcut_bindings.rs", "shortcut_key.rs", "canvas/shortcuts.rs", "canvas/rehearsal.rs",
        "canvas/accessibility.rs", "win/rehearsal.rs", "win/playback.rs", "accessibility.rs",
        "win/accessibility.rs", "win/accessibility/provider.rs", "win/accessibility/ffi.rs")) + (
    ".github/scripts/unified_r2_package.py",)

STEPS = (
    "home-wide", "home-settings", "home-controls", "home-find", "home-pedal", "home-refused",
    "home-controls-returned", "home-settings-returned", PROCESS + "-home", PROCESS + "-library",
    PROCESS + "-studio", "cued", "exercise-unprepared", "exercise-returned",
    "loaded-controls", "empty-confirmation", "empty-draft", "dirty-find",
    "dirty-pedal", "dirty-refused", "empty-controls", "undo-restored", "pedal-find", "pedal-ready",
    "pedal-compact", "pedal-open", "pedal-returned", "take-ready", "take-selected", "take-open",
    "take-returned", "take-wide", "final-controls", "final-studio",
)
ACTIONS = (
    (PROCESS + "-bind", "bind", None),
    ("home-open-settings", "invoke", "navigation.settings"),
    ("home-open-controls", "invoke", "settings.shortcuts"),
    ("home-find-action", "invoke", "controls.find"),
    ("home-pedal-query", "set-value", "controls.find"),
    ("home-refuse-open", "invoke", "controls.open-rehearsal"),
    ("home-leave-find", "invoke", "controls.cancel"),
    ("home-close-controls", "invoke", "controls.cancel"),
    ("home-return", "invoke", "navigation.studio"),
    (PROCESS + "-open-library", "invoke", "home.music"),
    (PROCESS + "-open-song", "invoke", "library.song.43"),
    ("cue-source", "range", "studio.seek"),
    ("open-unprepared-fragment", "invoke", "studio.learn.fragment"),
    ("return-unprepared-fragment", "invoke", "learning.back"),
    ("loaded-open-controls", "invoke", "workspace.controls"),
    ("empty-bindings", "invoke", "controls.empty"),
    ("confirm-empty-bindings", "invoke", "controls.empty.confirm"),
    ("dirty-find-action", "invoke", "controls.find"),
    ("dirty-pedal-query", "set-value", "controls.find"),
    ("dirty-refuse-open", "invoke", "controls.open-rehearsal"),
    ("dirty-leave-find", "invoke", "controls.cancel"),
    ("undo-empty", "invoke", "controls.undo"),
    ("pedal-find-action", "invoke", "controls.find"),
    ("pedal-query", "set-value", "controls.find"),
    ("pedal-open-invoke", "invoke", "controls.open-rehearsal"),
    ("pedal-back", "invoke", "rehearsal.back"),
    ("take-query", "set-value", "controls.find"),
    ("take-back", "invoke", "rehearsal.back"),
    ("final-leave-find", "invoke", "controls.cancel"),
    ("final-close-controls", "invoke", "controls.cancel"),
    ("client_quit", "quit", None),
)
BOUNDARIES = dict(zip(STEPS, (
    PROCESS + "-bind", "home-open-settings", "home-open-controls", "home-find-action",
    "home-pedal-query", "home-refuse-open", "home-leave-find", "home-close-controls", "home-return",
    PROCESS + "-open-library", PROCESS + "-open-song", "cue-source",
    "open-unprepared-fragment", "return-unprepared-fragment",
    "loaded-open-controls", "empty-bindings", "confirm-empty-bindings", "dirty-find-action", "dirty-pedal-query",
    "dirty-refuse-open", "dirty-leave-find", "undo-empty", "pedal-find-action", "pedal-query",
    "pedal-query", "pedal-open-invoke", "pedal-back", "take-query", "take-query", "take-query",
    "take-back", "take-back", "final-leave-find", "final-close-controls",
), strict=True))
SEARCHES = {
    "home-pedal": ("педаль", 0, False, HOME_REASON),
    "home-refused": ("педаль", 0, False, HOME_REASON),
    "dirty-pedal": ("педаль", 0, False, DIRTY_REASON),
    "dirty-refused": ("педаль", 0, False, DIRTY_REASON),
    **{name: ("педаль", 0, True, None) for name in ("pedal-ready", "pedal-compact", "pedal-returned")},
    "take-ready": ("дубль", 0, True, None),
    **{name: ("дубль", 1, True, None) for name in ("take-selected", "take-returned", "take-wide")},
}
OPEN_STEPS = ("pedal-open", "take-open")
DIRTY_STEPS = ("empty-draft", "dirty-find", "dirty-pedal", "dirty-refused", "empty-controls")
EDITOR_STEPS = ("home-controls", "home-find", "home-pedal", "home-refused", "home-controls-returned",
    "loaded-controls", "empty-confirmation", *DIRTY_STEPS, "undo-restored", "pedal-find", "pedal-ready", "pedal-compact",
    "pedal-returned", "take-ready", "take-selected", "take-returned", "take-wide", "final-controls")


def digest(raw):
    return sha256(raw).hexdigest()


def source_binding(commit):
    rows = personal_sources(commit)
    known = {r["file"] for r in rows}
    for name in EXTRA_SOURCES:
        if name not in known:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT),
                    "uncommitted search-rehearsal proof source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
            known.add(name)
    return rows


def button(nodes, name, enabled=True):
    row = nodes.get(name, {})
    require(row.get("control_type") == 50000 and 10000 in row.get("patterns", [])
            and row.get("enabled") is enabled and row.get("offscreen") is False,
            "search-rehearsal button unavailable: " + name)
    return row


def owned_surface(nodes, owner):
    root = nodes.get("pianino.studio", {})
    require(type(owner.get("pid")) is int and owner["pid"] > 0
            and type(owner.get("hwnd")) is int and owner["hwnd"] > 0
            and root.get("process_id") == owner["pid"]
            and root.get("native_window_handle") == owner["hwnd"]
            and root.get("parent") == "", "search snapshot escaped the owned Studio HWND")


def search_surface(nodes, query, enabled, reason=None):
    edit = nodes.get("controls.find", {})
    require(edit.get("control_type") == 50004 and 10002 in edit.get("patterns", [])
            and edit.get("value") == query and edit.get("value_readonly") is False
            and edit.get("enabled") is True and edit.get("offscreen") is False,
            "search query is not the actual editable ValuePattern")
    opened = button(nodes, "controls.open-rehearsal", enabled)
    require(opened.get("name") == "Открыть MIDI-репетицию"
            and DESTINATION in opened.get("help", ""), "search destination path missing")
    require(reason is None or reason in opened.get("help", ""), "search refusal reason missing")
    require(any(name.startswith("controls.bind.") for name in nodes),
            "search replaced the separate binding controls")
    require(not any(name.startswith("rehearsal.") for name in nodes), "search already entered rehearsal")


def rehearsal_surface(nodes):
    back = button(nodes, "rehearsal.back")
    require(back.get("name") == "К поиску  Esc"
            and back.get("help") == "Вернуться к тому же запросу и выбранному результату поиска.",
            "rehearsal does not identify its retained search return")
    status = nodes.get("rehearsal.status", {})
    require(status.get("control_type") == 50020 and status.get("name")
            and status.get("offscreen") is False, "rehearsal first-stage status missing")
    require({name for name in nodes if name.startswith("rehearsal.")} ==
            {"rehearsal.back", "rehearsal.status"}, "unexpected rehearsal action surface")
    require(not any(name.startswith(("controls.", "studio.play", "studio.pause", "studio.stop"))
                    for name in nodes), "rehearsal exposes the retained editor or transport")


def stopped_rehearsal(values, stage):
    require(set(values) == {str(k) for k in REHEARSAL} and all(type(v) is int for v in values.values()),
            "rehearsal actual metric inventory/types")
    expected = {str(k): 0 for k in REHEARSAL}
    expected.update({"60": stage, "71": 1, "72": 1, "76": -1})
    require(values == expected, "search started monitor, take, playback, or changed MIDI preferences")


def binding_state(row, original, *, opened, dirty=False):
    values = row.get("preferences", {})
    require(set(values) == {str(k) for k in PREFERENCES}
            and all(type(v) is int for v in values.values()), "shortcut metric inventory/types")
    saved, draft = row.get("saved_bindings"), row.get("draft_bindings")
    require(isinstance(saved, list) and 3 <= len(saved) <= 256
            and all(type(v) is int and 0 <= v <= 511 for v in saved)
            and values["127"] == len(saved) and values["121"] == sum(v != 0 for v in saved)
            and values["122"] == saved[0] and saved == original,
            "search changed live shortcut bindings")
    require(values["120"] == int(opened) and values["139"] == int(dirty)
            and values["124"] == -1 and values["129"] == values["131"] == 0,
            "search changed editor activity or captured a shortcut")
    if opened:
        expected = [0] * len(saved) if dirty else saved
        require(isinstance(draft, list) and all(type(v) is int for v in draft)
                and draft == expected and values["123"] == sum(v != 0 for v in expected)
                and values["126"] == expected[0], "search changed or committed the draft")
    else:
        require(draft is None and values["123"] == values["126"] == -1,
                "parked/closed editor remained live")
    require(row.get("shortcut_files") == [] and row.get("take_files") == [],
            "search wrote a shortcuts profile or a MIDI take")


def returned_search(before, after, nodes):
    for field in ("saved_bindings", "draft_bindings"):
        require(before[field] == after[field], "rehearsal return replaced binding state")
    for key in ("121", "123", "124", "126", "127", "128", "130", "132", "133", "134", "135", "136", "137", "138", "139"):
        require(before["preferences"][key] == after["preferences"][key],
                "rehearsal return lost search cursor/context: " + key)
    query, _, _, _ = SEARCHES[after["step"]]
    search_surface(nodes, query, True)
    require(after["preferences"]["133"] == 1, "rehearsal return lost search focus")


def source_unchanged(before, after, frame):
    require(after["phase"] == "Ready" and after["values"]["0"] == frame,
            "search navigation started playback or moved the source")
    require(after["project_sha256"] == before["project_sha256"]
            and re.fullmatch(r"[0-9a-f]{64}", after["project_sha256"])
            and after["document_metrics"] == before["document_metrics"]
            and all(after["values"][k] == before["values"][k] for k in ("70", "286", "316")),
            "search navigation replaced or edited the source")


def cue_slider(nodes):
    row = nodes.get("studio.seek", {})
    value = row.get("range", [])
    require(row.get("control_type") == 50015 and 10003 in row.get("patterns", [])
            and row.get("enabled") is True and row.get("offscreen") is False
            and row.get("range_readonly") is False and len(value) == 5
            and all(type(v) in (int, float) and math.isfinite(v) for v in value)
            and value[0] == 1.25 and value[1] == 0 and value[2] > 1.25,
            "search lost the exact actionable 1.25 second cue")


def auto_fragment_entry(nodes):
    cue_slider(nodes)
    button(nodes, "studio.learn.fragment")
    require(nodes.get("studio.mode.automatic", {}).get("selected") is True
            and nodes.get("studio.mode.semi", {}).get("selected") is False
            and nodes.get("studio.mode.manual", {}).get("selected") is False,
            "fragment entry replaced the original Automatic mode")


def unprepared_fragment(nodes):
    setup = button(nodes, "learning.assist")
    button(nodes, "learning.back")
    button(nodes, "learning.exercise.choose", False)
    button(nodes, "learning.exercise.start", False)
    require(setup.get("focused") is True
            and nodes.get("learning.tab.exercises", {}).get("selected") is True,
            "unprepared fragment did not focus explicit setup in Exercises")
    hint = nodes.get("learning.exercise.setup-required", {})
    require(hint.get("control_type") == 50020 and hint.get("name") == FRAGMENT_HINT
            and hint.get("offscreen") is False,
            "unprepared fragment has no visible accessible next step")
    require(not any(name in nodes for name in ("studio.play", "studio.pause", "studio.stop")),
            "unprepared fragment exposes the hidden Studio transport")


def refused_open(reply):
    require(reply.get("ok") is False and reply.get("hresult") == -2147220992
            and reply.get("error") == "System.Windows.Automation.ElementNotEnabledException",
            "disabled rehearsal search action was accepted or failed for an unrelated reason")


def command_contract(commands):
    require([(r.get("label"), r.get("request", {}).get("op"), r.get("request", {}).get("id"))
             for r in commands if r.get("request", {}).get("op") != "snapshot"] == list(ACTIONS),
            "search-rehearsal exact action sequence")
    for row in commands:
        request, label = row["request"], row["label"]
        if request["op"] == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", label)
            require(request == dict(op="snapshot") and match is not None and match[1] in STEPS
                    and int(match[2]) < 20, "search snapshot bound")
        elif request["op"] in ("invoke", "set-value", "range"):
            text = "дубль" if label == "take-query" else "педаль" if request["op"] == "set-value" else ""
            number = 1.25 if request["op"] == "range" else 0
            require(set(request) == {"op", "id", "text", "number"} and request["text"] == text
                    and type(request["number"]) in (int, float) and request["number"] == number,
                    "search action payload")
        elif request["op"] == "bind":
            require(set(request) == {"op", "pid", "hwnd"}
                    and all(type(request[k]) is int and request[k] > 0 for k in ("pid", "hwnd")),
                    "search bind payload")
        else:
            require(request == dict(op="quit"), "unexpected search operation")


def observation_order(rows, commands):
    require([r.get("step") for r in rows] == list(STEPS), "search exact observation sequence")
    previous = 0
    for row in rows:
        ordinal, step = row.get("command"), row["step"]
        require(type(ordinal) is int and previous < ordinal <= len(commands), "search reused observation")
        command = commands[ordinal - 1]
        require(command["request"] == dict(op="snapshot")
                and command["label"].startswith(step + "-snapshot-"), "search observation rebound")
        prior = [r["label"] for r in commands[:ordinal - 1] if r["request"]["op"] != "snapshot"]
        require(prior and prior[-1] == BOUNDARIES[step], "search observation crossed action boundary")
        previous = ordinal
    return {r["step"]: r for r in rows}


def keyboard_boundaries(keys, by_step, commands, owner):
    expected = (("take-down", 40, "take-ready", "take-selected"),
                ("take-enter", 13, "take-selected", "take-open"))
    require(len(keys) == len(expected), "search ordinary keyboard operation count")
    for row, (step, key, before, after) in zip(keys, expected, strict=True):
        ordinal, end = by_step[before]["command"], by_step[after]["command"]
        require(row == dict(step=step, key=key, process=PROCESS, pid=owner["pid"], hwnd=owner["hwnd"],
                    command=ordinal, physical=False,
                    messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]),
                "search Enter/Down was repeated or did not target the actual owner")
        require(all(r["request"] == dict(op="snapshot")
                    and r["label"].startswith(after + "-snapshot-") for r in commands[ordinal:end]),
                "search keyboard result crossed a different operation")


def verify(root, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and report.get("tree") == source_tree(commit) and report.get("execution_completed") is True
            and report.get("clean_exits") == 1 and report.get("cleanup_errors") == []
            and "failure" not in report and all(report.get(k) is False for k in FLAGS)
            and report.get("fixture_clocked_output") is True and report.get("synthetic_bank") is True
            and type(report.get("elapsed_ms")) is int and 0 < report["elapsed_ms"] <= 180000,
            "search-rehearsal execution/scope/budget")
    require(report.get("source_files") == source_binding(commit), "search exact source binding")
    files = {r["file"]: checked(root, r) for r in report["files"]}
    require(set(files) == set(FILES) and len(files) == len(report["files"]), "search retained files")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes()
            and files["library-before.pnlib"] == files["library-after.pnlib"], "search changed local inputs")
    inputs = parse_json(files["focused-inputs.json"])
    require(inputs.get("commit") == commit and inputs.get("tree") == report["tree"]
            and inputs.get("exe_sha256") == report.get("exe_sha256")
            and inputs.get("bank_sha256") == report.get("bank_sha256") == BANK_SHA256
            and inputs.get("midi_sha256") == digest(fixture_bytes()), "search current executable/input binding")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent / "bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners, attempts = report.get("processes", []), report.get("launch_attempts", [])
    require(len(owners) == len(attempts) == 1, "search ordinary isolated process count")
    owner, attempt = owners[0], attempts[0]
    args = owner.get("args")
    require(owner.get("label") == PROCESS and all(type(owner.get(k)) is int and owner[k] > 0
            for k in ("pid", "hwnd")) and isinstance(args, list) and len(args) == 6
            and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
            and PureWindowsPath(args[0]).name == "pianino-neon.exe"
            and all(attempt.get(k) == owner[k] for k in ("label", "pid", "args"))
            and attempt.get("ci_bank_fixture") == CI_BANK_FIXTURE, "search launch owner/fixture")
    for stream in ("stdout", "stderr"):
        name = PROCESS + "-" + stream + ".log"
        require(attempt.get(stream) == name and (root / name).is_file()
                and (root / name).stat().st_size <= 4*1024*1024, "search startup logs")
    require(report.get("process_exits") == [dict(label=PROCESS, pid=owner["pid"], code=0)],
            "search process did not exit cleanly")
    commands = report["commands"]
    command_contract(commands)
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    require(len(replies) == len(commands) + 1 and report.get("client_exit") == 0
            and replies[0] == report.get("client") == dict(ready=True, apartment="MTA", api="System.Windows.Automation"),
            "search actual UIA transcript")
    bound, snapshots, labels = False, {}, set()
    for ordinal, (row, reply, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        require(row.get("ordinal") == ordinal and row["label"] not in labels
                and row.get("response_bytes") == len(line) and row.get("response_sha256") == digest(line),
                "search exact command/response bytes")
        labels.add(row["label"])
        request, result = row["request"], reply.get("result")
        if row["label"] in ("home-refuse-open", "dirty-refuse-open"):
            refused_open(reply)
            continue
        if request["op"] == "snapshot" and reply.get("ok") is False:
            require(reply.get("error") == "System.Windows.Automation.ElementNotAvailableException"
                    and reply.get("hresult") == -2147220991, "unrelated search snapshot error")
            continue
        require(reply.get("ok") is True, "search native action failed")
        if request["op"] == "bind":
            require(request["pid"] == result.get("process_id") == owner["pid"]
                    and request["hwnd"] == result.get("native_window_handle") == owner["hwnd"]
                    and result.get("automation_id") == "pianino.studio", "search UIA owner binding")
            bound = True
        elif request["op"] == "snapshot":
            require(bound, "search unbound snapshot")
            snapshots[ordinal] = tree(result, owner["pid"])
            owned_surface(snapshots[ordinal], owner)
        else:
            require(bound and result is True, "search action response")
    rows = report["observations"]
    by_step = observation_order(rows, commands)
    original = by_step["home-controls"]["saved_bindings"]
    require(original[:3] == [113, 114, 115], "search base transport bindings")
    loaded = by_step[PROCESS + "-studio"]
    require(loaded["values"]["286"] == 43 and loaded["values"]["70"] == 9
            and loaded["values"]["316"] > 0 and loaded["values"]["0"] == 0,
            "search missing original loaded Auto source")
    for index, row in enumerate(rows):
        step, ordinal = row["step"], row["command"]
        require(ordinal in snapshots and row.get("process") == PROCESS and row.get("pid") == owner["pid"]
                and row.get("hwnd") == owner["hwnd"] and row.get("kind") == "studio",
                "search observation owner")
        expected_size = [880, 520] if STEPS.index("pedal-compact") <= index < STEPS.index("take-wide") else [1366, 768]
        require(row.get("size") == expected_size, "search actual viewport")
        nodes = snapshots[ordinal]
        geometry(nodes, row["size"])
        require(set(row.get("values", {})) == {str(k) for k in SOURCE_METRICS}
                and all(type(v) is int for v in row["values"].values())
                and set(row.get("document_metrics", {})) == {"18", "19"}
                and all(type(v) is int for v in row["document_metrics"].values()), "search source metric inventory")
        require(row["phase"] == "Ready" and row.get("game_open") == 0
                and row["values"]["43"] == row["values"]["981"] == 0, "search started output/practice/game")
        stopped_rehearsal(row.get("rehearsal", {}), int(step in OPEN_STEPS))
        binding_state(row, original, opened=step in EDITOR_STEPS, dirty=step in DIRTY_STEPS)
        if step == "empty-confirmation":
            clear_confirmation(nodes, sum(key != 0 for key in original), len(original))
        if step in SEARCHES:
            query, cursor, available, reason = SEARCHES[step]
            search_surface(nodes, query, available, reason)
            require(row["preferences"]["133"] == 1 and row["preferences"]["138"] == cursor
                    and row["preferences"]["132"] == row["preferences"]["136"] == (1 if query == "педаль" else 2)
                    and row["preferences"]["135"] == 0, "search result cursor/count")
        if step in OPEN_STEPS:
            rehearsal_surface(nodes)
        if step == "exercise-unprepared":
            unprepared_fragment(nodes)
        if step in ("cued", "exercise-returned"):
            auto_fragment_entry(nodes)
        if index >= STEPS.index(PROCESS + "-studio"):
            source_unchanged(loaded, row, CUE if index >= STEPS.index("cued") else 0)
        elif index < STEPS.index(PROCESS + "-library"):
            require(row["values"]["315"] == 1 and row["values"]["0"] == 0,
                    "Home search loaded or started a composition")
    for before, after in (("pedal-compact", "pedal-returned"), ("take-selected", "take-returned")):
        returned_search(by_step[before], by_step[after], snapshots[by_step[after]["command"]])
    cue_slider(snapshots[by_step["cued"]["command"]])
    cue_slider(snapshots[by_step["final-studio"]["command"]])
    keyboard_boundaries(report.get("owned_keys", []), by_step, commands, owner)
    captures = report.get("captures", [])
    require(len(captures) == 1, "search compact capture inventory")
    capture = captures[0]
    require(capture.get("file") == CAPTURE and capture.get("step") == "pedal-compact"
            and capture.get("command") == by_step["pedal-compact"]["command"]
            and capture.get("pid") == owner["pid"] and capture.get("hwnd") == owner["hwnd"]
            and capture.get("capture_hwnd") == owner["hwnd"] and capture.get("dpi") == 96
            and capture.get("width") == 880 and capture.get("height") == 520,
            "search capture not bound to owned compact result")
    compact_pixels(checked(root, capture))
    return dict(schema=SCHEMA, passed=True, commit=commit, tree=report["tree"],
        home_and_dirty_refusals=True, exact_shortcut_draft_preserved=True,
        explicit_uia_navigation=True, single_enter_opens_only_stage_one=True,
        retained_search_query_and_cursor=True, source_cue_preserved=True, captures=1,
        unprepared_fragment_navigation=True, fragment_return_preserves_automatic=True,
        midi_input_opened=False, physical_audio=False, native_manual_narrator=False, full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    result = verify(args.folder, args.commit)
    encoded = json.dumps(result, ensure_ascii=False, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded, encoding="utf-8", newline="\n")
    print(encoded, end="")


if __name__ == "__main__":
    main()
