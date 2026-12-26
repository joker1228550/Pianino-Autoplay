"""Independent retained-byte reader for main-score selection and Learning.

The reader checks the native UIA transcript, source-frame telemetry, owned
pointer/key boundaries and actual compact pixels. It never executes a PE.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import re
import subprocess

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import PANEL_CLASS, choice_contract, geometry
from browser_receipt import png_pixels
from r2_personal_assist_receipt import (FLAGS as PERSONAL_FLAGS, ROOT, checked_binary,
    native_tree, preferences, preview, source_binding as personal_sources, source_tree, skill_bytes)
from r2_personal_assist_inputs import (BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI,
    fixture_bytes, variant_bytes)

SCHEMA = "pianino.score-fragment.native.v1"
PROCESS = "score-fragment"
FRAGMENT = "studio.fragment.surface"
CUE = 55125
RATE = 44100
END = 211680
FLAGS = (*PERSONAL_FLAGS, "midi_input_opened", "exercise_started", "native_manual_narrator")
SOURCE_METRICS = (0, 1, 2, 3, 5, 7, 8, 9, 11, 20, 29, 43, 70, 140, 141, 286,
    315, 316, 400, 402, 404, 690, 691, 692, 693, 694, 695, 697, 719, 790, 791, 792, 793, 981)
CAPTURES = {"score-fragment-880x520.png": "reverse-compact",
            "score-fragment-learning-880x520.png": "keyboard-learning"}
FILES = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
    "source-after.mid", "variant-after.mid", "corrupt-after.mid", "skill-after.json",
    "preferences-after.bin", "library-before.pnlib", "library-after.pnlib")
EXTRA_SOURCES = tuple("rust/baseline/tools/" + name for name in (
    "score_fragment_window.py", "score_fragment_receipt.py", "test_score_fragment_receipt.py",
    "attempt_review_window.py", "accessibility_receipt.py", "appearance_receipt.py",
    "browser_receipt.py", "browser_window.py", "midi_output_receipt.py")) + tuple(
    "rust/crates/neon/src/" + name for name in (
        "main.rs", "score_fragment.rs", "win/workspace/fragment.rs", "win/playback.rs",
        "accessibility.rs", "win/accessibility.rs", "win/accessibility/provider.rs"))

ACTIONS = (
    (PROCESS + "-bind", "bind", None),
    (PROCESS + "-open-library", "invoke", "home.music"),
    (PROCESS + "-open-song", "invoke", "library.song.43"),
    ("cue-source", "range", "studio.seek"),
    ("learn-auto", "invoke", "studio.learn.fragment"),
    ("back-auto", "invoke", "learning.back"),
    ("learn-auto-again", "invoke", "studio.learn.fragment"),
    ("assist-open", "invoke", "learning.assist"),
    ("assist-panel-bind", "bind-native-settings", None),
    ("assist-level", "select-index", "1001"),
    ("assist-speed", "select-index", "1003"),
    ("assist-prepare", "invoke", "1006"),
    ("assist-prepare-rebind", "bind", None),
    ("prepared-back", "invoke", "learning.back"),
    ("focus-keyboard", "focus", FRAGMENT),
    ("keyboard-back", "invoke", "learning.back"),
    ("focus-clear", "focus", FRAGMENT),
    ("keep-old-score", "keep", FRAGMENT),
    ("keep-old-learn", "keep", "studio.learn.fragment"),
    ("open-variant", "invoke", "studio.compact.song.44"),
    ("stale-score", "retained", None),
    ("stale-learn", "retained-invoke", None),
    ("reopen-original", "invoke", "studio.compact.song.43"),
    ("client_quit", "quit", None),
)
BOUNDARIES = dict((
    (PROCESS + "-home", PROCESS + "-bind"),
    (PROCESS + "-library", PROCESS + "-open-library"),
    (PROCESS + "-studio", PROCESS + "-open-song"),
    *((step, "cue-source") for step in ("cued", "click-down", "click-focused", "auto-draft",
        "auto-selected", "escape-draft", "escape-cancelled")),
    ("auto-learning", "learn-auto"), ("auto-returned", "back-auto"),
    ("auto-learning-again", "learn-auto-again"), ("assist-choices", "assist-speed"),
    ("prepared-learning", "assist-prepare-rebind"), ("prepared-studio", "prepared-back"),
    *((step, "prepared-back") for step in ("prepared-idle", "reverse-draft", "reverse-selected", "reverse-compact")),
    *((step, "focus-keyboard") for step in ("keyboard-focused", "keyboard-shifted", "keyboard-learning")),
    ("keyboard-returned", "keyboard-back"),
    *((step, "focus-clear") for step in ("clear-focused", "cleared", "keyboard-created", "source-wide")),
    ("replaced", "open-variant"), ("stale-rejected", "stale-learn"),
    ("reopened", "reopen-original"),
))
STEPS = tuple(BOUNDARIES)
LEARNING = {"auto-learning": False, "auto-learning-again": False,
            "prepared-learning": True, "keyboard-learning": True}
NO_PANE = {PROCESS + "-home", PROCESS + "-library", "assist-choices", *LEARNING}


def digest(raw):
    return sha256(raw).hexdigest()


def source_binding(commit):
    rows = personal_sources(commit)
    known = {r["file"] for r in rows}
    for name in EXTRA_SOURCES:
        if name not in known:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT),
                    "uncommitted score fragment proof source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
            known.add(name)
    return rows


def button(nodes, name, enabled=True):
    row = nodes.get(name, {})
    require(row.get("control_type") == 50000 and 10000 in row.get("patterns", [])
            and row.get("enabled") is enabled and row.get("offscreen") is False,
            "score fragment button unavailable: " + name)
    return row


def library_song(nodes, identity):
    titles = {"library.song.43": "Original nine-note exercise", "library.song.44": "Variant nine-note exercise"}
    row = nodes.get(identity, {})
    require(identity in titles and row.get("name") == titles[identity]
            and row.get("control_type") == 50007 and row.get("focusable") is True
            and row.get("enabled") is True and row.get("offscreen") is False
            and all(pattern in row.get("patterns", []) for pattern in (10000, 10010, 10017))
            and row.get("parent") == row.get("selection_container") == "library.list",
            "score fragment library item unavailable: " + identity)
    return row


def compact_song(nodes, identity):
    titles = {"studio.compact.song.43": "Original nine-note exercise", "studio.compact.song.44": "Variant nine-note exercise"}
    row = nodes.get(identity, {})
    require(identity in titles and row.get("name") == titles[identity]
            and row.get("control_type") == 50007 and row.get("focusable") is True
            and row.get("enabled") is True and row.get("offscreen") is False
            and all(pattern in row.get("patterns", []) for pattern in (10000, 10010, 10017))
            and row.get("parent") == row.get("selection_container") == "studio.compact",
            "score compact source item unavailable: "+identity)
    return row


def owned_surface(nodes, owner):
    root = nodes.get("pianino.studio", {})
    require(type(owner.get("pid")) is int and owner["pid"] > 0
            and type(owner.get("hwnd")) is int and owner["hwnd"] > 0
            and root.get("process_id") == owner["pid"]
            and root.get("native_window_handle") == owner["hwnd"] and root.get("parent") == "",
            "score snapshot escaped its actual owned Studio HWND")


def fragment_surface(nodes, selected=(-1, -1), speed=100, enabled=True):
    row = nodes.get(FRAGMENT, {})
    require(row.get("control_type") == 50033 and row.get("focusable") is True
            and row.get("enabled") is enabled and row.get("offscreen") is False
            and 10000 not in row.get("patterns", []),
            "score selection is not the accessible non-invoking focus surface")
    help_text = row.get("help", "")
    require(f"Скорость отображения {speed} %." in help_text
            and all(word in help_text for word in ("Стрелки", "Shift", "Ctrl+A", "Escape", "Enter")),
            "score selection lacks its actual source speed or keyboard alternative")
    if selected == (-1, -1):
        require("Выделите фрагмент" in row.get("name", "") and "Начало " not in help_text,
                "score incorrectly announces a committed/draft range")
    else:
        require(0 <= selected[0] < selected[1] <= END
                and f"Начало {selected[0]/RATE:.3f} с, конец {selected[1]/RATE:.3f} с исходной партии." in help_text
                and row.get("name", "").startswith("Фрагмент "),
                "score Help rounded or scaled the wrong source interval")
    return row


def learning_surface(nodes, prepared):
    button(nodes, "learning.back")
    button(nodes, "learning.exercise.choose", prepared)
    button(nodes, "learning.exercise.start", prepared)
    require(nodes.get("learning.tab.exercises", {}).get("selected") is True
            and FRAGMENT not in nodes
            and not any(key in nodes for key in ("studio.play", "studio.pause", "studio.stop")),
            "Learn did not open the actual Exercises owner")
    if prepared:
        button(nodes, "learning.exercise.whole")
    else:
        require(button(nodes, "learning.assist").get("focused") is True
                and nodes.get("learning.exercise.setup-required", {}).get("name")
                    == "Откройте «Настроить помощь», затем выберите фрагмент.",
                "unprepared selected source bypassed explicit Assist setup")


def stale_refusal(reply):
    require(reply.get("ok") is False and reply.get("hresult") == -2147220991
            and reply.get("error") == "System.Windows.Automation.ElementNotAvailableException",
            "retained score/source action survived replacement or failed for another reason")


def pointer_target(nodes, row, percent, speed):
    """Independent inverse of the displayed ten-second, source-scaled axis."""
    require(type(percent) is int and 0 <= percent < 100 and speed in (70, 100), "pointer test bound")
    rx, ry, _, _ = nodes["pianino.studio"]["bounds"]
    x, y, width, height = nodes[FRAGMENT]["bounds"]
    values = (x-rx, y-ry, width, height)
    require(all(type(v) in (int, float) and int(v) == v for v in values)
            and width > 100 and height >= 20, "score native pointer geometry is not integral at 96 DPI")
    left, top, width, height = (int(v) for v in values)
    point = (left + width * percent // 100, top + height // 2)
    offset = min(max(row["values"]["0"] - 2 * RATE, 0), max(row["values"]["316"] - 10 * RATE, 0))
    display = offset + 10 * RATE * (point[0] - left) // width
    source = min((display * speed + 50) // 100, END)
    return point, source


def command_contract(commands):
    require([(r.get("label"), r.get("request", {}).get("op"), r.get("request", {}).get("id"))
             for r in commands if r.get("request", {}).get("op") != "snapshot"] == list(ACTIONS),
            "score fragment exact action sequence")
    for row in commands:
        request, label = row["request"], row["label"]
        op = request["op"]
        if op == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", label)
            require(request == dict(op="snapshot") and match is not None and match[1] in STEPS
                    and int(match[2]) < 20, "score snapshot bound")
        elif op in ("invoke", "focus", "range", "select-index"):
            number = 1.25 if op == "range" else 1 if op == "select-index" else 0
            require(set(request) == {"op", "id", "text", "number"} and request["text"] == ""
                    and type(request["number"]) in (int, float) and request["number"] == number,
                    "score action payload")
        elif op in ("bind", "bind-native-settings"):
            require(set(request) == {"op", "pid", "hwnd"}
                    and all(type(request[k]) is int and request[k] > 0 for k in ("pid", "hwnd")),
                    "score native binding payload")
        elif op in ("keep", "retained", "retained-invoke"):
            key = "old-score" if "score" in label else "old-learn"
            require(request["key"] == key and set(request) == ({"op", "key", "id"} if op == "keep" else {"op", "key"}),
                    "score retained source identity")
        else:
            require(request == dict(op="quit"), "unexpected score operation")


def observation_order(rows, commands):
    require([r.get("step") for r in rows] == list(STEPS), "score exact observation sequence")
    previous = 0
    for row in rows:
        ordinal, step = row.get("command"), row["step"]
        require(type(ordinal) is int and previous < ordinal <= len(commands), "score reused observation")
        command = commands[ordinal - 1]
        require(command["request"] == dict(op="snapshot")
                and command["label"].startswith(step + "-snapshot-"), "score observation rebound")
        prior = [r["label"] for r in commands[:ordinal-1] if r["request"]["op"] != "snapshot"]
        require(prior and prior[-1] == BOUNDARIES[step], "score observation crossed action boundary")
        previous = ordinal
    return {r["step"]: r for r in rows}


def ranges(by_step, snapshots):
    def at(step, percent, speed):
        row = by_step[step]
        return pointer_target(snapshots[row["command"]][0], row, percent, speed)[1]
    automatic = (at("cued", 10, 100), at("cued", 25, 100))
    draft = (at("cued", 20, 100), at("cued", 35, 100))
    reverse = (at("prepared-idle", 20, 70), at("prepared-idle", 40, 70))
    shifted = tuple(value + RATE for value in reverse)
    anchor = 0
    created = (anchor + RATE, anchor + 2 * RATE)
    require(all(0 <= a < b <= END for a, b in (automatic, draft, reverse, shifted, created))
            and automatic != draft and automatic != reverse and reverse != shifted,
            "score fixture ranges do not distinguish the actual operations")
    return automatic, draft, reverse, shifted, created


def selection_contract(by_step, snapshots):
    automatic, draft, reverse, shifted, created = ranges(by_step, snapshots)
    selected = (-1, -1)
    for step in STEPS:
        if step == "auto-selected": selected = automatic
        if step == "reverse-selected": selected = reverse
        if step == "keyboard-shifted": selected = shifted
        if step in ("cleared", "replaced"): selected = (-1, -1)
        if step == "keyboard-created": selected = created
        captured = step in ("click-down", "auto-draft", "escape-draft", "reverse-draft")
        draft_range = {"auto-draft": automatic, "escape-draft": draft, "reverse-draft": reverse}.get(step, selected)
        row = by_step[step]
        expected = dict(zip((str(k) for k in range(20, 25)), (*selected, int(captured), *draft_range), strict=True))
        require(row.get("fragment") == expected and all(type(v) is int for v in row["fragment"].values()),
                "score click/preview/commit/cancel/source binding mismatch: " + step)
        nodes = snapshots[row["command"]][0]
        prepared = STEPS.index("prepared-learning") <= STEPS.index(step)
        if step not in NO_PANE:
            fragment_surface(nodes, draft_range, 70 if prepared else 100, not captured)
        if step in LEARNING:
            learning_surface(nodes, LEARNING[step])
            if LEARNING[step]:
                require(row["exercise"] == {"12": 2, "14": selected[0], "15": selected[1], "18": 70},
                        "Learn reset, rounded or retimed the exact source range")
        elif step != "assist-choices":
            require(row["exercise"] == {"12": 0, "14": 0, "15": 0, "18": 0},
                    "score kept an exercise outside its owner")
    for step in ("keyboard-focused", "clear-focused"):
        require(snapshots[by_step[step]["command"]][0][FRAGMENT].get("focused") is True,
                "keyboard path did not focus the actual score surface")
    return dict(automatic=list(automatic), reverse_at_70_percent=list(reverse), keyboard_shift=list(shifted))


def input_contract(report, by_step, snapshots, owner):
    pointer_expected = (
        ("click-down", 0x201, "cued", "cued", 10, 100, 1),
        ("click-up", 0x202, "click-down", "cued", 10, 100, 0),
        ("auto-down", 0x201, "click-focused", "cued", 10, 100, 1),
        ("auto-move", 0x200, "click-focused", "cued", 25, 100, 1),
        ("auto-up", 0x202, "auto-draft", "cued", 25, 100, 0),
        ("escape-down", 0x201, "auto-selected", "cued", 20, 100, 1),
        ("escape-move", 0x200, "auto-selected", "cued", 35, 100, 1),
        ("reverse-down", 0x201, "prepared-idle", "prepared-idle", 40, 70, 1),
        ("reverse-move", 0x200, "prepared-idle", "prepared-idle", 20, 70, 1),
        ("reverse-up", 0x202, "reverse-draft", "prepared-idle", 20, 70, 0),
    )
    require(len(report.get("pointer", [])) == len(pointer_expected), "score pointer operation count")
    for row, (label, message, before, base, percent, speed, wp) in zip(report["pointer"], pointer_expected, strict=True):
        reference = by_step[base]
        point, _ = pointer_target(snapshots[reference["command"]][0], reference, percent, speed)
        require(row == dict(label=label, message=message, point=list(point), wp=wp, pid=owner["pid"],
            hwnd=owner["hwnd"], command=by_step[before]["command"], physical=False),
            "score pointer escaped its native surface or observed input boundary")
    keys = (("escape-draft", 27, "escape-draft"), ("shift-range", 39, "keyboard-focused"),
            ("learn-keyboard", 13, "keyboard-shifted"), ("clear-range", 27, "clear-focused"),
            ("create-range", 39, "cleared"))
    require(len(report.get("owned_keys", [])) == len(keys), "score keyboard operation count")
    for row, (label, key, before) in zip(report["owned_keys"], keys, strict=True):
        require(row == dict(label=label, key=key, process=PROCESS, pid=owner["pid"], hwnd=owner["hwnd"],
            command=by_step[before]["command"], physical=False,
            messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]),
            "score keyboard operation was repeated or targeted another owner")


def source_contract(by_step):
    for index, step in enumerate(STEPS):
        row = by_step[step]
        values = row.get("values", {})
        require(set(values) == {str(k) for k in SOURCE_METRICS}
                and all(type(v) is int for v in values.values())
                and row.get("phase") == "Ready" and row.get("game_open") == 0
                and row.get("document_metrics") == {"18": 0, "19": 0}
                and all(values[str(k)] == 0 for k in (1, 2, 3, 7, 20, 43)),
                "score selection edited, started or scored its source: " + step)
        prepared = STEPS.index("prepared-learning") <= index
        require(values["981"] == int(prepared) and row.get("take_active") == (0 if prepared else -1),
                "score silently prepared/started a take")
        if index < STEPS.index(PROCESS + "-studio"):
            require(values["0"] == 0 and values["315"] == 1, "score loaded/started before explicit library choice")
            continue
        source = "variant" if STEPS.index("replaced") <= index < STEPS.index("reopened") else "original"
        expected_hash = digest(variant_bytes() if source == "variant" else fixture_bytes())
        require(row.get("project_sha256") == expected_hash and values["70"] == 9 and values["315"] == 0
                and values["286"] == (44 if source == "variant" else 43), "score selected another source")
        frame = CUE if STEPS.index("cued") <= index < STEPS.index("prepared-learning") else 0
        require(values["0"] == frame, "score selection/learning changed the exact player cue")
        baseline = by_step["prepared-learning" if prepared else PROCESS + "-studio"]["values"]
        require(values["316"] == baseline["316"] and values["316"] > END,
                "score selection replaced or retimed the player")
        if prepared:
            require(values["5"] == 70 and all(values[k] == baseline[k] for k in ("8", "9", "11", "29")),
                    "score handoff changed the original prepared attempt")


def compact_pixels(raw, nodes=None, row=None):
    width, height, rgb = png_pixels(raw, (880, 520))
    colors = len(set(zip(rgb[0::3], rgb[1::3], rgb[2::3])))
    require(colors >= 24, "score compact pixels are blank")
    if nodes is not None:
        rx, ry, _, _ = nodes["pianino.studio"]["bounds"]
        x, y, span, tall = nodes[FRAGMENT]["bounds"]
        left, top, span, tall = (int(value) for value in (x-rx, y-ry, span, tall))
        require(0 <= left < left+span <= width and 0 <= top < top+tall <= height, "score raster surface bound")
        for frame in (row["fragment"]["20"], row["fragment"]["21"]):
            display = (frame * 100 + 35) // 70
            boundary = left + display * span // (10 * RATE)
            column = [tuple(rgb[(yy*width+xx)*3:(yy*width+xx)*3+3])
                      for yy in range(top+20, top+tall-3)
                      for xx in (boundary-1, boundary)]
            require(column.count((170, 135, 255)) >= max(4, tall-25),
                    "actual compact score does not paint both selected boundaries")
    return width, height, colors


def retained_invocation(result, request):
    require(result.get("retained_invoke") is (request["id"] != FRAGMENT), "score retained pattern")


def transcript(root, report, owner, contract=command_contract, retained=retained_invocation):
    commands = report["commands"]
    contract(commands)
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    require(len(replies) == len(commands)+1 and report.get("client_exit") == 0
            and replies[0] == report.get("client") == dict(ready=True, apartment="MTA", api="System.Windows.Automation"),
            "score actual cross-process UIA transcript")
    kind, bound_hwnd, snapshots, labels = None, None, {}, set()
    for ordinal, (row, reply, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        require(row.get("ordinal") == ordinal and row["label"] not in labels
                and row.get("response_bytes") == len(line) and row.get("response_sha256") == digest(line),
                "score exact native command/response bytes")
        labels.add(row["label"])
        request, result = row["request"], reply.get("result")
        op = request["op"]
        if op in ("retained", "retained-invoke", "retained-toggle"):
            stale_refusal(reply)
            continue
        if op == "snapshot" and reply.get("ok") is False:
            stale_refusal(reply)
            continue
        require(reply.get("ok") is True, "score native action failed")
        if op == "bind":
            require(request["pid"] == result.get("process_id") == owner["pid"]
                    and request["hwnd"] == result.get("native_window_handle") == owner["hwnd"]
                    and result.get("automation_id") == "pianino.studio", "score UIA owner binding")
            kind, bound_hwnd = "studio", owner["hwnd"]
        elif op == "bind-native-settings":
            require(kind == "studio" and request["pid"] == result.get("process_id") == owner["pid"]
                    and result.get("native_window_handle") == request["hwnd"]
                    and request["hwnd"] != owner["hwnd"] and result.get("class_name") == PANEL_CLASS,
                    "score Assist native owner binding")
            kind, bound_hwnd = "panel", request["hwnd"]
        elif op == "snapshot":
            require(kind is not None, "score unbound snapshot")
            read = native_tree if kind == "panel" else tree
            nodes = read(result, owner["pid"])
            if kind == "studio": owned_surface(nodes, owner)
            snapshots[ordinal] = nodes, kind, bound_hwnd
        elif op == "select-index":
            require(kind == "panel" and result.get("process_id") == owner["pid"], "score unowned native choice")
            choice_contract(result, request["id"], request["number"])
        elif op == "keep":
            require(kind == "studio" and result.get("process_id") == owner["pid"]
                    and result.get("automation_id") == request["id"], "score retained identity")
            retained(result, request)
        else:
            require(kind is not None and result is True, "score unowned native action")
    return snapshots


def verify(root, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and report.get("tree") == source_tree(commit) and report.get("execution_completed") is True
            and report.get("clean_exits") == 1 and report.get("cleanup_errors") == [] and "failure" not in report
            and all(report.get(k) is False for k in FLAGS) and report.get("fixture_clocked_output") is True
            and report.get("synthetic_bank") is True and type(report.get("elapsed_ms")) is int
            and 0 < report["elapsed_ms"] <= 240000, "score fragment execution/scope/budget")
    require(report.get("source_files") == source_binding(commit), "score exact source binding")
    files = {r["file"]: checked(root, r) for r in report["files"]}
    require(set(files) == set(FILES) and len(files) == len(report["files"]), "score retained file inventory")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes()
            and files["library-before.pnlib"] == files["library-after.pnlib"], "score changed original inputs")
    require(preferences(files["preferences-after.bin"]) == dict(level=1, fixed=True, speed=70)
            and len(files["preferences-after.bin"]) == 16, "score did not retain its explicit unmeasured preparation")
    inputs = parse_json(files["focused-inputs.json"])
    require(inputs.get("commit") == commit and inputs.get("tree") == report["tree"]
            and inputs.get("exe_sha256") == report.get("exe_sha256")
            and inputs.get("bank_sha256") == report.get("bank_sha256") == BANK_SHA256
            and inputs.get("midi_sha256") == digest(fixture_bytes()), "score current executable/input binding")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent / "bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners, attempts = report.get("processes", []), report.get("launch_attempts", [])
    require(len(owners) == len(attempts) == 1, "score ordinary isolated process count")
    owner, attempt = owners[0], attempts[0]
    args = owner.get("args")
    require(owner.get("label") == PROCESS and all(type(owner.get(k)) is int and owner[k] > 0 for k in ("pid", "hwnd"))
            and isinstance(args, list) and len(args) == 6 and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
            and PureWindowsPath(args[0]).name == "pianino-neon.exe"
            and all(attempt.get(k) == owner[k] for k in ("label", "pid", "args"))
            and attempt.get("ci_bank_fixture") == CI_BANK_FIXTURE, "score launch owner/fixture")
    for stream in ("stdout", "stderr"):
        name = PROCESS + "-" + stream + ".log"
        require(attempt.get(stream) == name and (root / name).is_file()
                and (root / name).stat().st_size <= 4*1024*1024, "score startup logs")
    require(report.get("process_exits") == [dict(label=PROCESS, pid=owner["pid"], code=0)], "score clean process exit")
    snapshots = transcript(root, report, owner)
    by_step = observation_order(report["observations"], report["commands"])
    for index, step in enumerate(STEPS):
        row = by_step[step]
        ordinal = row["command"]
        require(ordinal in snapshots and row.get("process") == PROCESS and row.get("pid") == owner["pid"]
                and row.get("hwnd") == owner["hwnd"], "score observation native owner")
        nodes, kind, bound = snapshots[ordinal]
        compact = STEPS.index("reverse-compact") <= index < STEPS.index("source-wide")
        require(row.get("kind") == kind and row.get("size") == ([880, 520] if compact else [1366, 768]),
                "score actual viewport/owner kind")
        geometry(nodes, row["size"] if kind == "studio" else None)
        if step == PROCESS + "-library":
            library_song(nodes, "library.song.43")
        if step in ("source-wide", "replaced", "stale-rejected", "reopened"):
            compact_song(nodes, "studio.compact.song.44")
            compact_song(nodes, "studio.compact.song.43")
        if step == "prepared-idle":
            require("studio.seek" not in nodes, "prepared scored take exposes a seek command")
        if kind == "panel":
            require(step == "assist-choices" and row.get("panel_hwnd") == bound
                    and row.get("panel_owner") == owner["hwnd"] and row.get("parent_enabled") is False,
                    "score Assist did not retain its actual disabled parent")
            preview(nodes, 1, 1, 1, False, False)
    source_contract(by_step)
    selected = selection_contract(by_step, snapshots)
    input_contract(report, by_step, snapshots, owner)
    captures = report.get("captures", [])
    require([r.get("file") for r in captures] == list(CAPTURES), "score compact capture inventory")
    for capture in captures:
        step = CAPTURES[capture["file"]]
        row = by_step[step]
        require(capture.get("step") == step and capture.get("command") == row["command"]
                and capture.get("pid") == owner["pid"] and capture.get("hwnd") == owner["hwnd"]
                and capture.get("capture_hwnd") == owner["hwnd"] and capture.get("dpi") == 96
                and capture.get("width") == 880 and capture.get("height") == 520, "score capture identity")
        compact_pixels(checked(root, capture), snapshots[row["command"]][0] if step == "reverse-compact" else None, row)
    return dict(schema=SCHEMA, passed=True, commit=commit, tree=report["tree"], selected_source_frames=selected,
        click_only_focus=True, captured_preview_and_escape_preserve_commit=True,
        bidirectional_mouse_at_70_percent=True, accessible_keyboard_choice=True,
        exact_learning_handoff=True, automatic_choice_binds_only_after_explicit_setup=True,
        source_cue_preserved=True, replaced_and_reopened_source_rejected=True, captures=len(captures),
        exercise_started=False, physical_input=False, physical_sound=False, native_manual_narrator=False,
        full_tz_accepted=False)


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
