"""Read the native P03 note/hand route from retained UIA, metrics and pixels.

This reader never executes the application. The source assignment and take
owner are compared independently of score counters and exercise draft data.
"""
import argparse
import json
from pathlib import Path, PureWindowsPath
import re
import subprocess

from accessibility_receipt import parse_json, require
from appearance_receipt import checked
from assist_owner_receipt import geometry
from browser_receipt import png_pixels
from r2_personal_assist_receipt import (ROOT, checked_binary, preferences, preview,
    source_tree, skill_bytes)
from r2_personal_assist_inputs import (BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI,
    fixture_bytes, variant_bytes)
from score_fragment_receipt import (FLAGS, SOURCE_METRICS, button, digest, library_song,
    source_binding as fragment_sources, transcript)

SCHEMA = "pianino.learning-hands.native.v2"
PROCESS = "learning-hands"
PREVIOUS = "learning.exercise.note.previous"
NEXT = "learning.exercise.note.next"
FLIP = "learning.exercise.note.hand"
BASE_HANDS = [0, 1, 1, 1, 1, 1, 1, 1, 1]
RATE, END, FIRST_END = 44100, 211680, 176400
CAPTURES = {"learning-hands-880x520.png": ("flipped", 880, 520),
    "learning-hands-1366x768.png": ("wide-note", 1366, 768)}
FILES = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
    "source-after.mid", "variant-after.mid", "corrupt-after.mid", "skill-after.json", "preferences-after.bin")
ACTIONS = (
    (PROCESS+"-bind", "bind", None),
    (PROCESS+"-open-library", "invoke", "home.music"),
    (PROCESS+"-open-song", "invoke", "library.song.43"),
    ("learn", "invoke", "studio.learn.fragment"),
    ("setup", "invoke", "learning.assist"), ("panel-bind", "bind-native-settings", None),
    ("level", "select-index", "1001"), ("speed", "select-index", "1003"),
    ("prepare", "invoke", "1006"), ("prepare-rebind", "bind", None),
    ("whole", "invoke", "learning.exercise.whole"),
    ("next", "invoke", NEXT), ("previous", "invoke", PREVIOUS), ("next-again", "invoke", NEXT),
    ("flip-note", "invoke", FLIP), ("focus-note", "focus", FLIP),
    ("profile", "invoke", "learning.tab.profile"), ("exercises", "invoke", "learning.tab.exercises"),
    ("draft-speed", "invoke", "learning.exercise.speed"), ("draft-target", "invoke", "learning.exercise.target"),
    ("draft-count", "invoke", "learning.exercise.count"), ("focus-draft", "focus", FLIP),
    ("keep-settings-hand", "keep", FLIP), ("navigate-settings", "invoke", "navigation.settings"),
    ("settings-learning", "invoke", "navigation.learning"), ("stale-settings-hand", "retained-invoke", None),
    ("keep-studio-hand", "keep", FLIP), ("navigate-studio", "invoke", "navigation.studio"),
    ("studio-learning", "invoke", "navigation.learning"), ("stale-studio-hand", "retained-invoke", None),
    ("keep-back-hand", "keep", FLIP),
    ("back", "invoke", "learning.back"), ("reopen", "invoke", "studio.learn.fragment"),
    ("stale-back-hand", "retained-invoke", None),
    ("keep-escape-hand", "keep", FLIP), ("escape-learning", "invoke", "studio.learn.fragment"),
    ("stale-escape-hand", "retained-invoke", None),
    ("keep-old-hand", "keep", FLIP), ("replacement-setup", "invoke", "learning.assist"),
    ("replacement-bind", "bind-native-settings", None), ("replacement-speed", "select-index", "1003"),
    ("replacement-prepare", "invoke", "1006"), ("replacement-prepare-rebind", "bind", None),
    ("stale-hand", "retained-invoke", None), ("final-back", "invoke", "learning.back"),
    ("client_quit", "quit", None),
)
BOUNDARIES = dict((
    (PROCESS+"-home", PROCESS+"-bind"), (PROCESS+"-library", PROCESS+"-open-library"),
    (PROCESS+"-studio", PROCESS+"-open-song"), ("unprepared", "learn"), ("choices", "speed"),
    ("prepared", "prepare-rebind"), ("whole", "whole"), ("second", "next"),
    ("first-returned", "previous"), ("second-again", "next-again"), ("flipped", "flip-note"),
    *((step, "focus-note") for step in ("focused", "keyboard-next", "keyboard-flipped", "keyboard-previous",
        "keyboard-restored", "last-note")),
    ("profile", "profile"), ("returned-exercise", "exercises"), ("wide-note", "exercises"),
    ("draft-tempo", "draft-speed"), ("draft-target", "draft-target"), ("draft-complete", "draft-count"),
    ("draft-focused", "focus-draft"), ("settings-away", "navigate-settings"),
    ("settings-returned", "settings-learning"), ("settings-stale-refused", "stale-settings-hand"),
    ("studio-away", "navigate-studio"), ("studio-returned", "studio-learning"),
    ("studio-stale-refused", "stale-studio-hand"),
    ("source-returned", "back"), ("reopened", "reopen"), ("back-stale-refused", "stale-back-hand"),
    ("escape-ready", "keep-escape-hand"), ("escape-away", "keep-escape-hand"),
    ("escape-returned", "escape-learning"), ("escape-stale-refused", "stale-escape-hand"),
    ("replacement-choices", "replacement-speed"),
    ("replacement-prepared", "replacement-prepare-rebind"), ("stale-refused", "stale-hand"),
    ("source-final", "final-back"),
))
STEPS = tuple(BOUNDARIES)
FIRST = BASE_HANDS.copy(); FIRST[1] = 0
SECOND = FIRST.copy(); SECOND[2] = 0
FINAL = BASE_HANDS.copy(); FINAL[2] = 0
EDITED_STEPS = ("draft-complete", "draft-focused", "settings-returned", "settings-stale-refused",
    "studio-returned", "studio-stale-refused", "reopened", "back-stale-refused", "escape-ready",
    "escape-returned", "escape-stale-refused", "replacement-choices")
FOCUSED_STEPS = ("focused", "keyboard-next", "keyboard-flipped", "keyboard-previous", "keyboard-restored", "last-note",
    "draft-focused", "settings-returned", "settings-stale-refused", "studio-returned", "studio-stale-refused",
    "reopened", "back-stale-refused", "escape-ready", "escape-returned", "escape-stale-refused")
RETAINED_KEYS = {"keep-old-hand": "old-hand", "stale-hand": "old-hand", **{
    prefix+destination+"-hand": destination+"-hand"
    for destination in ("settings", "studio", "back", "escape") for prefix in ("keep-", "stale-")}}
# Selected absolute note, local hand map, onset count, Part enum, exact range end.
DRAFTS = {
    "prepared": (0, BASE_HANDS, 7, 0, FIRST_END),
    "whole": (0, BASE_HANDS, 9, 0, END), "second": (1, BASE_HANDS, 9, 0, END),
    "first-returned": (0, BASE_HANDS, 9, 0, END), "second-again": (1, BASE_HANDS, 9, 0, END),
    "flipped": (1, FIRST, 9, 2, END), "focused": (1, FIRST, 9, 2, END),
    "keyboard-next": (2, FIRST, 9, 2, END), "keyboard-flipped": (2, SECOND, 9, 2, END),
    "keyboard-previous": (1, SECOND, 9, 2, END), "keyboard-restored": (1, FINAL, 9, 2, END),
    "last-note": (8, FINAL, 9, 2, END), "profile": (8, FINAL, 9, 2, END),
    "returned-exercise": (8, FINAL, 9, 2, END), "wide-note": (8, FINAL, 9, 2, END),
    **{step: (8, FINAL, 9, 2, END) for step in ("draft-tempo", "draft-target", *EDITED_STEPS)},
    "replacement-prepared": (0, BASE_HANDS, 7, 0, FIRST_END),
    "stale-refused": (0, BASE_HANDS, 7, 0, FIRST_END),
}
DRAFT_SETTINGS = {step: (85 if step in ("replacement-prepared", "stale-refused") else 70, 0, 0) for step in DRAFTS}
DRAFT_SETTINGS.update({"draft-tempo": (85, 0, 0), "draft-target": (85, 100, 0),
    **{step: (85, 100, 1) for step in EDITED_STEPS}})


def source_binding(commit):
    rows = fragment_sources(commit)
    for name in (*("rust/baseline/tools/"+name for name in (
            "learning_hands_window.py", "learning_hands_receipt.py", "test_learning_hands_receipt.py")),
            "rust/crates/neon/src/training/learning_draft.rs", "rust/crates/neon/src/training/learning_draft/tests.rs"):
        raw = (ROOT/name).read_bytes()
        require(raw == subprocess.check_output(["git", "show", commit+":"+name], cwd=ROOT),
                "uncommitted P03 hands proof source: "+name)
        rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    return rows


def note_data(index):
    require(type(index) is int and 0 <= index < 9, "P03 fixture note bound")
    start = 0 if index == 0 else 22050 + 26460*(index-1)
    return ("C2" if index == 0 else "C4", start, END if index == 0 else start+4410)


def exercise_surface(nodes, selected, hands, count=9):
    pitch, start, end = note_data(selected)
    require(type(count) is int and selected < count <= 9 and len(hands) == 9
            and all(type(hand) is int and hand in (0, 1) for hand in hands), "P03 local note map")
    hand, other = ("правая", "левая") if hands[selected] else ("левая", "правая")
    help_text = (f"Нота {selected+1} из {count}: {pitch}, {start/RATE:.3f}–{end/RATE:.3f} с исходной партии; рука: {hand}. "
        "Стрелки вверх и вниз выбирают ноту. Enter или пробел на кнопке смены руки меняет её только в упражнении. "
        "Исходная попытка сохраняется; запуск — отдельно.")
    for identity, enabled, name in ((PREVIOUS, selected > 0, "Предыдущая нота"),
            (NEXT, selected+1 < count, "Следующая нота"), (FLIP, True, f"{pitch} · {hand} → {other}")):
        row = button(nodes, identity, enabled)
        require(row.get("name") == name and row.get("help") == help_text and row.get("focusable") is True,
                "P03 note identity, source timing or keyboard help differs: "+identity)
    require(nodes.get("learning.tab.exercises", {}).get("selected") is True,
            "P03 hand controls escaped their visible Exercises tab")


def settings_surface(nodes, speed, target, count_in):
    for identity, name in (("learning.exercise.speed", f"Темп: {speed}%"),
            ("learning.exercise.target", f"Цель: {target}%" if target else "Цель: выкл."),
            ("learning.exercise.count", "Отсчёт: 3 секунды" if count_in else "Отсчёт: выкл.")):
        require(button(nodes, identity).get("name") == name,
                "P03 displayed draft tempo/target/count differs: "+identity)


def navigation_surface(nodes, step):
    require(not any(identity.startswith("learning.") for identity in nodes),
            "P03 hidden lesson providers escaped navigation: "+step)
    if step == "settings-away":
        require(button(nodes, "navigation.settings").get("selected") is True,
                "P03 did not navigate to real Settings")
        button(nodes, "settings.appearance")
    else:
        require(button(nodes, "studio.mode.semi").get("selected") is True,
                "P03 did not return to its original Studio mode")
        button(nodes, "studio.play")


def command_contract(commands):
    require([(r.get("label"), r.get("request", {}).get("op"), r.get("request", {}).get("id"))
             for r in commands if r.get("request", {}).get("op") != "snapshot"] == list(ACTIONS),
            "P03 exact UIA action sequence")
    for row in commands:
        request, label = row["request"], row["label"]
        op = request["op"]
        if op == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", label)
            require(request == dict(op="snapshot") and match is not None and match[1] in STEPS
                    and int(match[2]) < 20, "P03 snapshot bound")
        elif op in ("invoke", "focus", "select-index"):
            number = (2 if label == "replacement-speed" else 1) if op == "select-index" else 0
            require(set(request) == {"op", "id", "text", "number"} and request["text"] == ""
                    and type(request["number"]) in (int, float) and request["number"] == number,
                    "P03 action payload")
        elif op in ("bind", "bind-native-settings"):
            require(set(request) == {"op", "pid", "hwnd"}
                    and all(type(request[k]) is int and request[k] > 0 for k in ("pid", "hwnd")),
                    "P03 native owner binding")
        elif op in ("keep", "retained-invoke"):
            require(request["key"] == RETAINED_KEYS[label]
                    and set(request) == ({"op", "key", "id"} if op == "keep" else {"op", "key"}),
                    "P03 retained note action identity")
        else:
            require(request == dict(op="quit"), "P03 unknown operation")


def observation_order(rows, commands):
    require([r.get("step") for r in rows] == list(STEPS), "P03 exact observation sequence")
    previous = 0
    for row in rows:
        ordinal, step = row.get("command"), row["step"]
        require(type(ordinal) is int and previous < ordinal <= len(commands), "P03 reused observation")
        command = commands[ordinal-1]
        require(command["request"] == dict(op="snapshot") and command["label"].startswith(step+"-snapshot-"),
                "P03 observation rebound")
        prior = [r["label"] for r in commands[:ordinal-1] if r["request"]["op"] != "snapshot"]
        require(prior and prior[-1] == BOUNDARIES[step], "P03 crossed action boundary")
        previous = ordinal
    return {r["step"]: r for r in rows}


def source_contract(by_step):
    owners = [by_step[step]["notes"]["owner"] for step in ("prepared", "replacement-prepared")]
    require(all(type(owner) is int and owner > 0 for owner in owners) and owners[0] != owners[1],
            "P03 explicit replacement did not create a distinct take owner")
    for index, step in enumerate(STEPS):
        row, prepared = by_step[step], index >= STEPS.index("prepared")
        values, notes = row.get("values", {}), row.get("notes", {})
        require(set(values) == {str(k) for k in SOURCE_METRICS} and all(type(v) is int for v in values.values())
                and row.get("phase") == "Ready" and row.get("game_open") == 0
                and row.get("document_metrics") == {"18": 0, "19": 0}
                and all(values[str(k)] == 0 for k in (0, 1, 2, 3, 7, 20, 43))
                and values["981"] == int(prepared) and notes.get("active") == (0 if prepared else -1),
                "P03 silently sought, edited, scored, prepared or started the source: "+step)
        require(set(notes) == {"selected", "owner", "active", "desk", "range", "part", "speed", "target", "count_in", "hands", "assigned"}
                and all(type(notes[k]) is int for k in ("selected", "owner", "active", "desk", "part", "speed", "target", "count_in"))
                and isinstance(notes["range"], list) and len(notes["range"]) == 2
                and all(type(v) is int for v in notes["range"])
                and (notes["hands"] is None or isinstance(notes["hands"], list) and len(notes["hands"]) == 9
                     and all(type(v) is int and v in (0, 1) for v in notes["hands"]))
                and notes["count_in"] in (0, 1), "P03 actual note metric shape")
        if prepared:
            replaced = index >= STEPS.index("replacement-prepared")
            baseline = by_step["replacement-prepared" if replaced else "prepared"]
            assigned = notes.get("assigned")
            require(isinstance(assigned, list) and len(assigned) == 9 and 0 in assigned and 1 in assigned
                    and all(type(v) is int and v in (0, 1) for v in assigned)
                    and assigned == baseline["notes"]["assigned"] and notes["owner"] == owners[int(replaced)]
                    and values["5"] == (85 if replaced else 70)
                    and all(values[k] == baseline["values"][k] for k in ("8", "9", "11", "29", "316")),
                    "P03 changed the source ownership map, take, level or speed: "+step)
        else:
            require(notes["owner"] == -1 and notes["assigned"] is None, "P03 prepared before explicit setup")
        if index < STEPS.index(PROCESS+"-studio"):
            require(values["315"] == 1, "P03 loaded before explicit library choice")
        else:
            require(row.get("project_sha256") == digest(fixture_bytes()) and values["70"] == 9
                    and values["315"] == 0 and values["286"] == 43 and values["316"] > END,
                    "P03 replaced its source document")
        if step in DRAFTS:
            selected, hands, _, part, end = DRAFTS[step]
            speed, target, count_in = DRAFT_SETTINGS[step]
            expected = dict(selected=selected, hands=hands, part=part, range=[0, end], desk=2,
                speed=speed, target=target, count_in=count_in)
        else:
            expected = dict(selected=-1, hands=None, part=0, range=[0, 0], desk=0, speed=0, target=0, count_in=0)
        require(all(notes[k] == value for k, value in expected.items()), "P03 local draft/selection mutation differs: "+step)


def key_contract(report, by_step, owner):
    expected = [("note-down", 40, "focused"), ("note-space", 32, "keyboard-next"),
        ("note-up", 38, "keyboard-flipped"), ("note-enter", 13, "keyboard-previous"),
        *(("last-note-"+str(i), 40, "keyboard-restored") for i in range(2, 9)),
        ("leave-escape", 27, "escape-ready")]
    require(len(report.get("owned_keys", [])) == len(expected), "P03 owned key count")
    for row, (label, key, step) in zip(report["owned_keys"], expected, strict=True):
        require(row == dict(label=label, key=key, process=PROCESS, pid=owner["pid"], hwnd=owner["hwnd"],
            command=by_step[step]["command"], physical=False,
            messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]),
            "P03 keyboard operation escaped its owner or observation boundary")


def selected_pixels(raw, size, nodes, selected):
    width, height, rgb = png_pixels(raw, size)
    require(len(set(zip(rgb[0::3], rgb[1::3], rgb[2::3]))) >= 24, "P03 actual pixels are blank")
    rx, ry, _, _ = nodes["pianino.studio"]["bounds"]
    mx, my, mw, _ = nodes["learning.material"]["bounds"]
    values = (mx-rx-14, my-ry-3, mw+320)
    require(all(type(v) in (int, float) and int(v) == v for v in values), "P03 96 DPI material geometry")
    card_x, card_y, card_width = map(int, values)
    short = height < 680
    left, top, span = card_x+40, card_y+(119 if short else 135), card_width-56
    tall = max(height-94-(38 if short else 76)-top-12, 16)
    require(0 <= left < left+span <= width and 0 <= top < top+tall <= height, "P03 actual roll bounds")
    _, start, end = note_data(selected)
    x = left + start*span//END
    right = min(left+span, max(x+2, left+end*span//END))
    pitch = 36 if selected == 0 else 60
    y = top+tall-4-(pitch-36)*(tall-8)//48
    colors = [tuple(rgb[(yy*width+xx)*3:(yy*width+xx)*3+3])
        for yy in range(max(top, y-5), min(top+tall, y+5))
        for xx in range(max(left, x-2), min(left+span, right+2))]
    require(colors.count((243, 246, 255)) >= 4, "P03 selected source note has no visible white outline")


def verify(root, commit):
    root = Path(root)
    report = parse_json((root/"check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and report.get("tree") == source_tree(commit) and report.get("execution_completed") is True
            and report.get("clean_exits") == 1 and report.get("cleanup_errors") == [] and "failure" not in report
            and all(report.get(k) is False for k in FLAGS) and report.get("fixture_clocked_output") is True
            and report.get("synthetic_bank") is True and type(report.get("elapsed_ms")) is int
            and 0 < report["elapsed_ms"] <= 240000, "P03 execution/scope/budget")
    require(report.get("source_files") == source_binding(commit), "P03 exact source binding")
    files = {r["file"]: checked(root, r) for r in report["files"]}
    require(set(files) == set(FILES) and len(files) == len(report["files"]), "P03 retained file inventory")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes(), "P03 changed original inputs")
    require(preferences(files["preferences-after.bin"]) == dict(level=1, fixed=True, speed=85)
            and len(files["preferences-after.bin"]) == 16, "P03 explicit replacement preference")
    inputs = parse_json(files["focused-inputs.json"])
    require(inputs.get("commit") == commit and inputs.get("tree") == report["tree"]
            and inputs.get("exe_sha256") == report.get("exe_sha256")
            and inputs.get("bank_sha256") == report.get("bank_sha256") == BANK_SHA256
            and inputs.get("midi_sha256") == digest(fixture_bytes()), "P03 current binary/input binding")
    checked_binary(root.parent/"bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent/"bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners, attempts = report.get("processes", []), report.get("launch_attempts", [])
    require(len(owners) == len(attempts) == 1, "P03 ordinary isolated process count")
    owner, attempt = owners[0], attempts[0]
    args = owner.get("args")
    require(owner.get("label") == PROCESS and all(type(owner.get(k)) is int and owner[k] > 0 for k in ("pid", "hwnd"))
            and isinstance(args, list) and len(args) == 6 and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
            and PureWindowsPath(args[0]).name == "pianino-neon.exe"
            and all(attempt.get(k) == owner[k] for k in ("label", "pid", "args"))
            and attempt.get("ci_bank_fixture") == CI_BANK_FIXTURE, "P03 process owner/fixture")
    for stream in ("stdout", "stderr"):
        name = PROCESS+"-"+stream+".log"
        require(attempt.get(stream) == name and (root/name).is_file()
                and (root/name).stat().st_size <= 4*1024*1024, "P03 startup logs")
    require(report.get("process_exits") == [dict(label=PROCESS, pid=owner["pid"], code=0)], "P03 clean process exit")
    snapshots = transcript(root, report, owner, contract=command_contract)
    by_step = observation_order(report["observations"], report["commands"])
    source_contract(by_step)
    key_contract(report, by_step, owner)
    for index, step in enumerate(STEPS):
        row = by_step[step]
        require(row["command"] in snapshots and row.get("process") == PROCESS
                and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"], "P03 observation owner")
        nodes, kind, bound = snapshots[row["command"]]
        size = [1366, 768] if index >= STEPS.index("wide-note") else [880, 520]
        require(row.get("kind") == kind and row.get("size") == size, "P03 actual viewport/owner kind")
        geometry(nodes, size if kind == "studio" else None)
        if step == PROCESS+"-library": library_song(nodes, "library.song.43")
        if kind == "panel":
            require(step in ("choices", "replacement-choices") and row.get("panel_hwnd") == bound
                    and row.get("panel_owner") == owner["hwnd"] and row.get("parent_enabled") is False,
                    "P03 native Assist escaped its disabled parent")
            preview(nodes, 1, 1, 2 if step == "replacement-choices" else 1, False, False)
        elif step in DRAFTS and step != "profile":
            selected, hands, count, _, _ = DRAFTS[step]
            exercise_surface(nodes, selected, hands, count)
            settings_surface(nodes, *DRAFT_SETTINGS[step])
            if step in FOCUSED_STEPS:
                require(nodes[FLIP].get("focused") is True,
                        "P03 keyboard lost its actual selected-note focus: " + step)
        elif step == "profile":
            require(nodes.get("learning.tab.profile", {}).get("selected") is True
                    and not any(name in nodes for name in (PREVIOUS, NEXT, FLIP)), "P03 hidden Exercises actions remained exposed")
        elif step in ("settings-away", "studio-away", "source-returned", "escape-away", "source-final"):
            navigation_surface(nodes, step)
    captures = report.get("captures", [])
    require([r.get("file") for r in captures] == list(CAPTURES), "P03 capture inventory")
    for capture in captures:
        step, width, height = CAPTURES[capture["file"]]
        row = by_step[step]
        require(capture.get("step") == step and capture.get("command") == row["command"]
                and capture.get("pid") == owner["pid"] and capture.get("hwnd") == owner["hwnd"]
                and capture.get("capture_hwnd") == owner["hwnd"] and capture.get("dpi") == 96
                and capture.get("width") == width and capture.get("height") == height, "P03 capture identity")
        selected_pixels(checked(root, capture), (width, height), snapshots[row["command"]][0], DRAFTS[step][0])
    return dict(schema=SCHEMA, passed=True, commit=commit, tree=report["tree"], previous_and_next=True,
        per_note_hand_edit=True, keyboard_up_down_space_enter=True, exact_source_note_help=True,
        actual_selected_note_pixels=True, tab_return_preserves_draft=True,
        source_assignment_and_score_preserved=True, explicit_replacement_rejects_stale_action=True,
        settings_and_studio_return_preserve_draft=True, back_and_escape_return_preserve_draft=True,
        navigation_retires_stale_controls=True, navigation_restores_note_focus=True,
        draft_tempo_target_count_preserved=True, captures=len(captures), exercise_started=False,
        physical_input=False, physical_sound=False, native_manual_narrator=False, full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    encoded = json.dumps(verify(args.folder, args.commit), ensure_ascii=False, indent=2)+"\n"
    if args.output: args.output.write_text(encoded, encoding="utf-8", newline="\n")
    print(encoded, end="")


if __name__ == "__main__": main()
