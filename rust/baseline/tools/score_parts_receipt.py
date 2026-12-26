"""Independent retained-byte reader for P02's main-score visibility toggles."""
import argparse
import json
from pathlib import Path, PureWindowsPath
import re
import subprocess

from accessibility_receipt import parse_json, require
from appearance_receipt import checked
from assist_owner_receipt import geometry
from browser_receipt import png_pixels
from learning_hands_receipt import FILES, note_data, source_binding as hands_sources
from r2_personal_assist_inputs import (BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, fixture_bytes, variant_bytes)
from r2_personal_assist_receipt import ROOT, checked_binary, preferences, preview, source_tree, skill_bytes
from score_fragment_receipt import (FLAGS, FRAGMENT, SOURCE_METRICS, digest, library_song, transcript)

SCHEMA, PROCESS = "pianino.score-parts.native.v1", "score-parts"
HUMAN, PROGRAM = "studio.score.show-human", "studio.score.show-program"
EMPTY = "Ноты скрыты. Включите «Вы» или «Помощь» над партитурой."
CAPTURES = {
    "score-parts-both-880x520.png": ("prepared", 880, 520),
    "score-parts-human-880x520.png": ("human-only", 880, 520),
    "score-parts-hidden-880x520.png": ("both-hidden", 880, 520),
    "score-parts-program-880x520.png": ("program-only", 880, 520),
    "score-parts-program-1366x768.png": ("program-wide", 1366, 768),
}
ACTIONS = (
    (PROCESS+"-bind", "bind", None), (PROCESS+"-open-library", "invoke", "home.music"),
    (PROCESS+"-open-song", "invoke", "library.song.43"), ("setup", "invoke", "studio.mode.semi"),
    ("panel-bind", "bind-native-settings", None), ("level", "select-index", "1001"), ("speed", "select-index", "1003"),
    ("prepare", "invoke", "1006"), ("prepare-rebind", "bind", None),
    ("hide-program", "toggle", PROGRAM), ("focus-human", "focus", HUMAN), ("hide-human", "toggle", HUMAN),
    ("learn", "invoke", "studio.learn.fragment"), ("back", "invoke", "learning.back"),
    ("keep-old-take", "keep", HUMAN), ("replacement-setup", "invoke", "studio.skill.setup"),
    ("replacement-bind", "bind-native-settings", None), ("replacement-speed", "select-index", "1003"),
    ("replacement-prepare", "invoke", "1006"), ("replacement-prepare-rebind", "bind", None),
    ("stale-take", "retained-toggle", None), ("hide-new-program", "toggle", PROGRAM),
    ("keep-old-source", "keep", PROGRAM), ("source-more", "invoke", "workspace.more"),
    ("source-library", "invoke", "studio.music"), ("open-variant", "invoke", "library.song.44"),
    ("stale-source", "retained-toggle", None), ("reopen-more", "invoke", "workspace.more"),
    ("reopen-library", "invoke", "studio.music"), ("reopen-original", "invoke", "library.song.43"),
    ("client_quit", "quit", None),
)
BOUNDARIES = dict((
    (PROCESS+"-home", PROCESS+"-bind"), (PROCESS+"-library", PROCESS+"-open-library"),
    (PROCESS+"-studio", PROCESS+"-open-song"), ("choices", "speed"), ("prepared", "prepare-rebind"),
    ("human-only", "hide-program"), *((step, "focus-human") for step in
        ("human-focused", "both-hidden", "keyboard-restored", "pointer-restored")),
    ("program-only", "hide-human"), ("program-wide", "hide-human"), ("learning", "learn"), ("returned", "back"),
    ("replacement-choices", "replacement-speed"), ("replacement-prepared", "replacement-prepare-rebind"),
    ("stale-take-refused", "stale-take"), ("new-human-only", "hide-new-program"),
    ("source-menu", "source-more"), ("source-library", "source-library"),
    ("replaced-source", "open-variant"), ("stale-source-refused", "stale-source"),
    ("reopen-menu", "reopen-more"), ("reopen-library", "reopen-library"), ("reopened", "reopen-original"),
))
STEPS = tuple(BOUNDARIES)
NO_CONTROLS = {PROCESS+"-home", PROCESS+"-library", PROCESS+"-studio", "choices", "replacement-choices",
    "learning", "source-menu", "source-library", "reopen-menu", "reopen-library"}
SHOWN = dict.fromkeys(STEPS[:STEPS.index("prepared")], (-1, -1))
SHOWN.update(dict.fromkeys(STEPS[STEPS.index("prepared"):], (1, 1)))
SHOWN.update(dict.fromkeys(("human-only", "human-focused", "keyboard-restored", "new-human-only", "source-menu", "source-library"), (1, 0)))
SHOWN.update(dict.fromkeys(("program-only", "program-wide", "learning", "returned", "replacement-choices"), (0, 1)))
SHOWN["both-hidden"] = (0, 0)
TAKES = ("prepared", "replacement-prepared", "replaced-source", "reopened")


def source_binding(commit):
    rows = hands_sources(commit)
    known = {row["file"] for row in rows}
    names = tuple("rust/baseline/tools/"+name for name in
        ("score_parts_window.py", "score_parts_receipt.py", "test_score_parts_receipt.py")) + tuple(
        "rust/crates/neon/src/"+name for name in ("model.rs", "score_parts.rs", "win/workspace/parts.rs"))
    for name in names:
        if name in known: continue
        raw = (ROOT/name).read_bytes()
        require(raw == subprocess.check_output(["git", "show", commit+":"+name], cwd=ROOT),
                "uncommitted P02 visibility source: "+name)
        rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
        known.add(name)
    return rows


def part_surface(nodes, shown, assigned):
    require(len(shown) == 2 and all(type(v) is int and v in (0, 1) for v in shown)
            and len(assigned) == 9 and all(type(v) is int and v in (0, 1) for v in assigned), "P02 visible assignment shape")
    for index, (identity, name, description, count) in enumerate((
            (HUMAN, "Показать ваши ноты", "Ваша партия", sum(assigned)),
            (PROGRAM, "Показать помощь программы", "Сопровождение программы", len(assigned)-sum(assigned)))):
        row = nodes.get(identity, {})
        state = "показаны" if shown[index] else "скрыты"
        help_text = (f"{description}: {count} из 9 нот; на партитуре {state}. Enter или пробел меняет только показ нот. "
            "Звучание, назначение нот и исходная попытка сохраняются.")
        require(row.get("control_type") == 50002 and row.get("focusable") is True and row.get("enabled") is True
                and row.get("offscreen") is False and 10015 in row.get("patterns", []) and 10000 not in row.get("patterns", [])
                and type(row.get("toggle")) is int and row["toggle"] == shown[index]
                and row.get("name") == f"{name} · {count} нот" and row.get("help") == help_text,
                "P02 checkbox state, exact assignment count or keyboard help differs: "+identity)
    if not any(shown):
        row = nodes.get("studio.score.parts-hidden", {})
        require(row.get("control_type") == 50020 and row.get("name") == EMPTY and row.get("offscreen") is False
                and not row.get("patterns"), "P02 both-hidden state lacks explicit visible recovery guidance")
    else:
        require("studio.score.parts-hidden" not in nodes, "P02 stale empty guidance")


def retained_checkbox(result, request):
    require(request.get("id") in (HUMAN, PROGRAM) and result.get("control_type") == 50002
            and result.get("retained_invoke") is False and result.get("retained_toggle") is True
            and 10015 in result.get("patterns", []) and 10000 not in result.get("patterns", []),
            "P02 did not retain the actual checkbox Toggle pattern")


def command_contract(commands):
    require([(r.get("label"), r.get("request", {}).get("op"), r.get("request", {}).get("id"))
             for r in commands if r.get("request", {}).get("op") != "snapshot"] == list(ACTIONS), "P02 exact action sequence")
    for row in commands:
        request, label = row["request"], row["label"]
        op = request["op"]
        if op == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", label)
            require(request == dict(op="snapshot") and match is not None and match[1] in STEPS and int(match[2]) < 20,
                    "P02 snapshot bound")
        elif op in ("invoke", "focus", "toggle", "select-index"):
            number = (2 if label == "replacement-speed" else 1) if op == "select-index" else 0
            require(set(request) == {"op", "id", "text", "number"} and request["text"] == ""
                    and type(request["number"]) in (int, float) and request["number"] == number, "P02 action payload")
        elif op in ("bind", "bind-native-settings"):
            require(set(request) == {"op", "pid", "hwnd"}
                    and all(type(request[k]) is int and request[k] > 0 for k in ("pid", "hwnd")), "P02 binding payload")
        elif op in ("keep", "retained-toggle"):
            require(request["key"] == ("old-take" if "take" in label else "old-source")
                    and set(request) == ({"op", "id", "key"} if op == "keep" else {"op", "key"}), "P02 retained owner key")
        else: require(request == dict(op="quit"), "P02 unknown operation")


def observation_order(rows, commands):
    require([r.get("step") for r in rows] == list(STEPS), "P02 observation sequence")
    previous = 0
    for row in rows:
        ordinal, step = row.get("command"), row["step"]
        require(type(ordinal) is int and previous < ordinal <= len(commands), "P02 reused observation")
        command = commands[ordinal-1]
        require(command["request"] == dict(op="snapshot") and command["label"].startswith(step+"-snapshot-"), "P02 rebound observation")
        prior = [r["label"] for r in commands[:ordinal-1] if r["request"]["op"] != "snapshot"]
        require(prior and prior[-1] == BOUNDARIES[step], "P02 crossed action boundary")
        previous = ordinal
    return {r["step"]: r for r in rows}


def source_contract(rows):
    owners = [rows[step]["parts"]["owner"] for step in TAKES]
    require(len(set(owners)) == 4 and all(type(owner) is int and owner > 0 for owner in owners), "P02 replacements must have distinct take owners")
    for index, step in enumerate(STEPS):
        row, prepared = rows[step], index >= STEPS.index("prepared")
        values, parts = row.get("values", {}), row.get("parts", {})
        require(set(values) == {str(k) for k in SOURCE_METRICS} and all(type(v) is int for v in values.values())
                and row.get("phase") == "Ready" and row.get("game_open") == 0
                and row.get("document_metrics") == {"18": 0, "19": 0}
                and all(values[str(k)] == 0 for k in (0, 1, 2, 3, 7, 20, 43))
                and values["981"] == int(prepared), "P02 changed transport, cue, document or score: "+step)
        require(set(parts) == {"shown", "owner", "active", "assigned"} and parts["shown"] == list(SHOWN[step])
                and all(type(v) is int for v in parts["shown"]) and type(parts["owner"]) is int
                and type(parts["active"]) is int and parts["active"] == (0 if prepared else -1), "P02 view/active state differs: "+step)
        if prepared:
            stage = max(n for n, boundary in enumerate(TAKES) if index >= STEPS.index(boundary))
            baseline = rows[TAKES[stage]]
            assigned = parts["assigned"]
            require(isinstance(assigned, list) and len(assigned) == 9 and 0 in assigned and 1 in assigned
                    and all(type(v) is int and v in (0, 1) for v in assigned)
                    and assigned == baseline["parts"]["assigned"] and parts["owner"] == owners[stage]
                    and values["5"] == (70 if stage == 0 else 85)
                    and all(values[k] == baseline["values"][k] for k in ("8", "9", "11", "29", "316")),
                    "P02 mutated its current take or assignment instead of the view: "+step)
        else:
            require(parts["owner"] == -1 and parts["assigned"] is None, "P02 silently prepared a take")
        if index < STEPS.index(PROCESS+"-studio"):
            require(values["315"] == 1, "P02 loaded before explicit library choice")
        else:
            variant = STEPS.index("replaced-source") <= index < STEPS.index("reopened")
            require(values["315"] == 0 and values["70"] == 9 and values["286"] == (44 if variant else 43)
                    and row.get("project_sha256") == digest(variant_bytes() if variant else fixture_bytes())
                    and values["316"] > 211680, "P02 current document differs")


def input_contract(report, rows, snapshots, owner):
    keys = (("hide-human-space", 32, "human-focused"), ("restore-human-enter", 13, "both-hidden"))
    require(len(report.get("owned_keys", [])) == len(keys), "P02 keyboard count")
    for row, (label, key, before) in zip(report["owned_keys"], keys, strict=True):
        require(row == dict(label=label, key=key, process=PROCESS, pid=owner["pid"], hwnd=owner["hwnd"],
            command=rows[before]["command"], physical=False,
            messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]), "P02 keyboard owner/boundary")
    before = rows["keyboard-restored"]
    nodes = snapshots[before["command"]][0]
    rx, ry, _, _ = nodes["pianino.studio"]["bounds"]
    x, y, width, height = nodes[PROGRAM]["bounds"]
    require(all(type(v) in (int, float) and int(v) == v for v in (rx, ry, x, y, width, height)), "P02 owned pointer geometry")
    expected = dict(label="restore-program-click", id=PROGRAM, point=[int(x-rx+width//2), int(y-ry+height//2)],
        pid=owner["pid"], hwnd=owner["hwnd"], command=before["command"], physical=False,
        messages=[[0x200, 0], [0x201, 1], [0x202, 0]])
    require(report.get("pointer") == [expected], "P02 pointer was repeated or escaped the actual legend")


def note_pixel_targets(nodes):
    rx, ry, _, _ = nodes["pianino.studio"]["bounds"]
    x, y, width, height = nodes[FRAGMENT]["bounds"]
    require(all(type(v) in (int, float) and int(v) == v for v in (x-rx, y-ry, width, height)), "P02 score raster geometry")
    left, top, span, tall = map(int, (x-rx, y-ry, width, height))
    require(span > 200 and tall >= 31, "P02 score raster extent")
    result = []
    for index in range(9):
        _, start, end = note_data(index)
        # Actual chart is the fixed 70% preparation; no cue/seek is performed.
        start, end = (start*100+35)//70, (end*100+35)//70
        first = left+start*span//441000
        last = left+end*span//441000
        note_width = min(max(last-first-2, 3), left+span-first)
        pitch = 36 if index == 0 else 60
        row = top+tall-(pitch-33)*tall//30
        result.append((first+note_width//2, row, 89 if index == 0 else 93))
    return result


def visible_pixels(raw, size, nodes, shown, assigned):
    width, height, rgb = png_pixels(raw, size)
    require(len(set(zip(rgb[0::3], rgb[1::3], rgb[2::3]))) >= 24, "P02 blank actual raster")
    for index, (x, y, amount) in enumerate(note_pixel_targets(nodes)):
        require(1 <= x < width-1 and 0 <= y < height, "P02 source note sample bounds")
        color = (68, 255, 223) if assigned[index] else (170, 135, 255)
        fill = tuple((a*(100-amount)+b*amount)//100 for a, b in zip((20, 22, 43), color, strict=True))
        values = [tuple(rgb[(y*width+xx)*3:(y*width+xx)*3+3]) for xx in (x-1, x, x+1)]
        require((fill in values) == bool(shown[0 if assigned[index] else 1]),
                "P02 actual note pixels disagree with its source assignment/category: "+str(index))


def verify(root, commit):
    root = Path(root)
    report = parse_json((root/"check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("execution_completed") is True and report.get("clean_exits") == 1
            and report.get("cleanup_errors") == [] and "failure" not in report and all(report.get(k) is False for k in FLAGS)
            and report.get("fixture_clocked_output") is True and report.get("synthetic_bank") is True
            and type(report.get("elapsed_ms")) is int and 0 < report["elapsed_ms"] <= 240000, "P02 execution/scope/budget")
    require(report.get("source_files") == source_binding(commit), "P02 committed source binding")
    files = {r["file"]: checked(root, r) for r in report["files"]}
    require(set(files) == set(FILES) and len(files) == len(report["files"]), "P02 retained file inventory")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes(), "P02 changed original input bytes")
    require(preferences(files["preferences-after.bin"]) == dict(level=1, fixed=True, speed=85)
            and len(files["preferences-after.bin"]) == 16, "P02 explicit preparation preference")
    inputs = parse_json(files["focused-inputs.json"])
    require(inputs.get("commit") == commit and inputs.get("tree") == report["tree"]
            and inputs.get("exe_sha256") == report.get("exe_sha256")
            and inputs.get("bank_sha256") == report.get("bank_sha256") == BANK_SHA256
            and inputs.get("midi_sha256") == digest(fixture_bytes()), "P02 actual binary/input binding")
    checked_binary(root.parent/"bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent/"bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners, attempts = report.get("processes", []), report.get("launch_attempts", [])
    require(len(owners) == len(attempts) == 1, "P02 isolated process count")
    owner, attempt = owners[0], attempts[0]
    args = owner.get("args")
    require(owner.get("label") == PROCESS and all(type(owner.get(k)) is int and owner[k] > 0 for k in ("pid", "hwnd"))
            and isinstance(args, list) and len(args) == 6 and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
            and PureWindowsPath(args[0]).name == "pianino-neon.exe"
            and all(attempt.get(k) == owner[k] for k in ("label", "pid", "args"))
            and attempt.get("ci_bank_fixture") == CI_BANK_FIXTURE, "P02 launch owner/fixture")
    for stream in ("stdout", "stderr"):
        name = PROCESS+"-"+stream+".log"
        require(attempt.get(stream) == name and (root/name).is_file() and (root/name).stat().st_size <= 4*1024*1024, "P02 startup logs")
    require(report.get("process_exits") == [dict(label=PROCESS, pid=owner["pid"], code=0)], "P02 clean exit")
    snapshots = transcript(root, report, owner, contract=command_contract, retained=retained_checkbox)
    rows = observation_order(report["observations"], report["commands"])
    source_contract(rows)
    input_contract(report, rows, snapshots, owner)
    for index, step in enumerate(STEPS):
        row = rows[step]
        require(row["command"] in snapshots and row.get("process") == PROCESS and row.get("pid") == owner["pid"]
                and row.get("hwnd") == owner["hwnd"], "P02 observation owner")
        nodes, kind, bound = snapshots[row["command"]]
        size = [1366, 768] if index >= STEPS.index("program-wide") else [880, 520]
        require(row.get("kind") == kind and row.get("size") == size, "P02 actual viewport/owner kind")
        geometry(nodes, size if kind == "studio" else None)
        if kind == "panel":
            require(step in ("choices", "replacement-choices") and row.get("panel_hwnd") == bound
                    and row.get("panel_owner") == owner["hwnd"] and row.get("parent_enabled") is False, "P02 native panel owner")
            preview(nodes, 1, 1, 2 if step == "replacement-choices" else 1, False, False)
        elif step not in NO_CONTROLS:
            part_surface(nodes, SHOWN[step], row["parts"]["assigned"])
            if step in ("human-focused", "both-hidden", "keyboard-restored"):
                require(nodes[HUMAN].get("focused") is True, "P02 keyboard lost its actual checkbox focus")
        else:
            require(HUMAN not in nodes and PROGRAM not in nodes, "P02 hidden view checkboxes remained exposed")
        if step in (PROCESS+"-library", "source-library", "reopen-library"):
            library_song(nodes, "library.song.44" if step == "source-library" else "library.song.43")
    captures = report.get("captures", [])
    require([r.get("file") for r in captures] == list(CAPTURES), "P02 capture inventory")
    for capture in captures:
        step, width, height = CAPTURES[capture["file"]]
        row = rows[step]
        require(capture.get("step") == step and capture.get("command") == row["command"]
                and capture.get("pid") == owner["pid"] and capture.get("hwnd") == owner["hwnd"]
                and capture.get("capture_hwnd") == owner["hwnd"] and capture.get("dpi") == 96
                and capture.get("width") == width and capture.get("height") == height, "P02 capture identity")
        visible_pixels(checked(root, capture), (width, height), snapshots[row["command"]][0], SHOWN[step], row["parts"]["assigned"])
    return dict(schema=SCHEMA, passed=True, commit=commit, tree=report["tree"], default_both_visible=True,
        own_part_and_accompaniment_independent=True, exact_assignment_counts=True,
        actual_note_pixels_follow_assignment=True, both_hidden_guidance=True, keyboard_space_enter=True,
        owned_pointer_toggle=True, learning_return_preserves_view=True, exact_take_and_source_reset=True,
        retained_toggle_rejected=True, source_assignment_score_and_cue_preserved=True, captures=len(captures),
        exercise_started=False, physical_input=False, physical_sound=False, native_manual_narrator=False, full_tz_accepted=False)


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
