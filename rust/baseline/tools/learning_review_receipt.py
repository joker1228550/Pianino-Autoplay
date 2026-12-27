"""Independent P04 reader: native events, source timing and retained UIA/PNG bytes.

It never executes the application or infers human/physical musical acceptance.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import re
import subprocess
import struct

from accessibility_receipt import parse_json, require
from appearance_receipt import checked
from assist_owner_receipt import geometry
from browser_receipt import png_pixels
from r2_personal_assist_receipt import (ROOT, FLAGS as BASE_FLAGS, checked_binary,
    canonical_preferences, preview, source_tree, skill_bytes)
from r2_personal_assist_inputs import (BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI,
    fixture_bytes, variant_bytes)
from score_fragment_receipt import (button, digest, library_song, source_binding as fragment_sources, transcript)
from attempt_review_receipt import decode_detail, expected_context

SCHEMA = "pianino.learning-review.native.v3"
PROCESS = "learning-review"
TIMELINE = "learning.review.timeline"
FLAGS = (*BASE_FLAGS, "midi_input_opened", "native_manual_narrator", "forced_completion")
RATE, END, FIRST_END = 44100, 211680, 176400
MISSING_TIME = -(1 << 63)
ASSIGNED = [0, 1, 0, 1, 0, 1, 0, 1, 0]
CAPTURES = {"learning-review-880x520.png": ("second-problem", 880, 520),
    "learning-review-1366x768.png": ("wide-problem", 1366, 768)}
FILES = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
    "source-after.mid", "variant-after.mid", "corrupt-after.mid", "skill-after.json", "preferences-after.bin",
    "saved-review.pnreview")
ACTIONS = (
    (PROCESS+"-bind", "bind", None), (PROCESS+"-open-library", "invoke", "home.music"),
    (PROCESS+"-open-song", "invoke", "library.song.43"),
    ("learn", "invoke", "studio.learn.fragment"), ("setup", "invoke", "learning.assist"),
    ("panel-bind", "bind-native-settings", None), ("mode", "select-index", "1001"),
    ("ceiling", "select-index", "1002"), ("speed", "select-index", "1003"),
    ("select-profile", "invoke", "1009"), ("prepare", "invoke", "1006"), ("prepare-rebind", "bind", None),
    ("source-back", "invoke", "learning.back"), ("source-play", "invoke", "studio.play"),
    ("learn-result", "invoke", "studio.learn.fragment"), ("result-review", "invoke", "learning.review"),
    ("next-note", "invoke", "learning.review.note.next"), ("last-note", "invoke", "learning.review.note.last"),
    ("first-note", "invoke", "learning.review.note.first"), ("focus-timeline", "focus", TIMELINE),
    ("problem-one", "invoke", "learning.review.problem.0"),
    ("problem-next", "invoke", "learning.review.problem.next"),
    ("problem-previous", "invoke", "learning.review.problem.previous"),
    ("problem-two", "invoke", "learning.review.problem.1"),
    ("keep-old-review", "keep", "learning.review.all"),
    ("repeat-problem", "invoke", "learning.exercise.repeat"),
    ("start-repeat", "invoke", "learning.exercise.start"),
    ("clip-review", "invoke", "learning.tab.review"),
    ("keep-clip-review", "keep", "learning.review.all"),
    ("return-exercise", "invoke", "learning.review.return"),
    ("stale-clip-review", "retained-invoke", None),
    ("navigation-repeat", "invoke", "learning.exercise.repeat"),
    ("navigation-start", "invoke", "learning.exercise.start"),
    ("navigation-clip-review", "invoke", "learning.tab.review"),
    ("keep-navigation-review", "keep", "learning.review.all"),
    ("navigate-settings", "invoke", "navigation.settings"),
    ("settings-return", "invoke", "navigation.learning"),
    ("stale-navigation-review", "retained-invoke", None),
    ("original-review", "invoke", "learning.review.all"), ("stale-review", "retained-invoke", None),
    ("repeat-whole", "invoke", "learning.review.repeat-take"), ("whole-review", "invoke", "learning.review"),
    ("save-current", "invoke", "learning.review.save"),
    ("client_quit", "quit", None),
)
BOUNDARIES = dict((
    (PROCESS+"-home", PROCESS+"-bind"), (PROCESS+"-library", PROCESS+"-open-library"),
    (PROCESS+"-studio", PROCESS+"-open-song"), ("unprepared", "learn"), ("choices", "select-profile"),
    ("prepared", "prepare-rebind"), ("source-ready", "source-back"),
    ("source-playing", "source-play"), ("source-finished", "source-play"),
    ("result-exercise", "learn-result"), ("all", "result-review"), ("second-note", "next-note"),
    ("last-note", "last-note"), ("first-note", "first-note"),
    *((step, "focus-timeline") for step in ("timeline-focused", "key-right", "key-end", "key-home",
        "key-second-problem", "key-all-notes", "pointer-last")),
    ("first-problem", "problem-one"), ("next-problem", "problem-next"),
    ("previous-problem", "problem-previous"), ("second-problem", "problem-two"), ("wide-problem", "problem-two"),
    ("repeat-setup", "repeat-problem"), ("repeat-playing", "start-repeat"), ("repeat-finished", "start-repeat"),
    ("clip-all", "clip-review"), ("original-restored", "return-exercise"),
    ("clip-stale-refused", "stale-clip-review"),
    ("navigation-repeat-setup", "navigation-repeat"), ("navigation-repeat-playing", "navigation-start"),
    ("navigation-repeat-finished", "navigation-start"), ("navigation-clip-all", "navigation-clip-review"),
    ("navigation-settings", "navigate-settings"), ("navigation-restored", "settings-return"),
    ("navigation-stale-refused", "stale-navigation-review"),
    ("original-all", "original-review"), ("stale-refused", "stale-review"),
    ("whole-setup", "repeat-whole"), ("whole-all", "whole-review"), ("saved", "save-current"),
))
STEPS = tuple(BOUNDARIES)
# Selected problem (-1 means all), cursor (-1 means last).
VIEWS = {"all": (-1, 0), "second-note": (-1, 1), "last-note": (-1, -1), "first-note": (-1, 0),
    "timeline-focused": (-1, 0), "key-right": (-1, 1), "key-end": (-1, -1), "key-home": (-1, 0),
    "key-second-problem": (1, 0), "key-all-notes": (-1, 0), "pointer-last": (-1, -1),
    "first-problem": (0, 0), "next-problem": (1, 0), "previous-problem": (0, 0),
    "second-problem": (1, 0), "wide-problem": (1, 0), "clip-all": (-1, 0),
    "original-restored": (1, 0), "clip-stale-refused": (1, 0),
    "navigation-clip-all": (-1, 0), "navigation-restored": (1, 0), "navigation-stale-refused": (1, 0),
    "original-all": (-1, 0), "stale-refused": (-1, 0), "whole-all": (-1, 0), "saved": (-1, 0)}
KEYS = (("right", 39, "timeline-focused"), ("end", 35, "key-right"), ("home", 36, "key-end"),
    ("second-problem", 50, "key-home"), ("all-notes", 48, "key-second-problem"))
PLAYING = ("source-playing", "repeat-playing", "navigation-repeat-playing")
CLIP_VIEWS = ("clip-all", "navigation-clip-all")
COMPLETED_CLIPS = ("repeat-finished", "navigation-repeat-finished", *CLIP_VIEWS)
CLIP_STEPS = ("repeat-playing", "navigation-repeat-playing", *COMPLETED_CLIPS)
RESTORED = ("original-restored", "clip-stale-refused", "navigation-restored", "navigation-stale-refused")
RETAINED_KEYS = {"keep-old-review": "old-review", "stale-review": "old-review",
    "keep-clip-review": "old-clip-review", "stale-clip-review": "old-clip-review",
    "keep-navigation-review": "navigation-clip-review", "stale-navigation-review": "navigation-clip-review"}


def source_binding(commit):
    rows = fragment_sources(commit)
    known = {r["file"] for r in rows}
    files = ["rust/baseline/tools/"+name for name in
        ("learning_review_window.py", "learning_review_receipt.py", "test_learning_review_receipt.py",
         "attempt_review_receipt.py")]
    files += ["rust/crates/neon/src/"+name for name in
        ("desk.rs", "desk/review.rs", "training.rs", "training/clip_tests.rs", "win.rs", "win/workspace.rs",
         "training/learning_draft.rs", "training/learning_draft/tests.rs",
         "win/workspace/learning.rs", "win/workspace/learning/review.rs", "win/accessibility/scene.rs",
         "canvas/workspace/learning.rs", "canvas/workspace/learning/review.rs", "training/setup.rs")]
    files.append("rust/crates/preview/src/practice/session/archive.rs")
    for name in files:
        if name in known: continue
        raw = (ROOT/name).read_bytes()
        require(raw == subprocess.check_output(["git", "show", commit+":"+name], cwd=ROOT),
                "uncommitted P04 source: "+name)
        rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    return rows


def command_contract(commands):
    require([(r.get("label"), r.get("request", {}).get("op"), r.get("request", {}).get("id"))
             for r in commands if r.get("request", {}).get("op") != "snapshot"] == list(ACTIONS),
            "P04 exact native action sequence")
    for row in commands:
        request, label = row["request"], row["label"]
        op = request["op"]
        if op == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", label)
            require(request == dict(op="snapshot") and match is not None and match[1] in STEPS
                    and int(match[2]) < 20, "P04 snapshot bound")
        elif op in ("invoke", "focus", "select-index"):
            number = {"mode": 5, "ceiling": 4, "speed": 1}[label] if op == "select-index" else 0
            require(set(request) == {"op", "id", "text", "number"} and request["text"] == ""
                    and type(request["number"]) in (int, float)
                    and request["number"] == number, "P04 action payload")
        elif op in ("bind", "bind-native-settings"):
            require(set(request) == {"op", "pid", "hwnd"}
                    and all(type(request[k]) is int and request[k] > 0 for k in ("pid", "hwnd")), "P04 owner binding")
        elif op in ("keep", "retained-invoke"):
            key = RETAINED_KEYS[label]
            require(request["key"] == key
                    and set(request) == ({"op", "key", "id"} if op == "keep" else {"op", "key"}),
                    "P04 retained control identity")
        else: require(request == dict(op="quit"), "P04 unexpected native operation")


def observation_order(rows, commands):
    require([r.get("step") for r in rows] == list(STEPS), "P04 exact observation sequence")
    previous = 0
    for row in rows:
        ordinal, step = row.get("command"), row["step"]
        require(type(ordinal) is int and previous < ordinal <= len(commands), "P04 reused observation")
        command = commands[ordinal-1]
        require(command["request"] == dict(op="snapshot") and command["label"].startswith(step+"-snapshot-"),
                "P04 observation rebound")
        prior = [r["label"] for r in commands[:ordinal-1] if r["request"]["op"] != "snapshot"]
        require(prior and prior[-1] == BOUNDARIES[step], "P04 observation crossed an action")
        previous = ordinal
    return {r["step"]: r for r in rows}


def scaled(frame): return (frame*100+35)//70


def missed_events(events, assigned, origin=0):
    require(isinstance(assigned, list) and len(assigned) == 9
            and all(type(v) is int and v in (0, 1) for v in assigned), "P04 ownership map shape")
    expected = [scaled((0 if i == 0 else 22050+26460*(i-1))-origin)
                for i, human in enumerate(assigned) if human]
    require(isinstance(events, list) and len(events) == len(expected) and expected,
            "P04 actual missed attacks differ from the selected ownership map")
    ids = set()
    for event, frame in zip(events, expected, strict=True):
        require(isinstance(event, list) and len(event) == 7 and all(type(v) is int for v in event)
                and event[0] >= 0 and event[0] not in ids and event[1:] == [frame, -1, 60, -1, MISSING_TIME, 3],
                "P04 missing attack was invented, retimed, duplicated or scored as a hit")
        ids.add(event[0])


def source_contract(by_step):
    baseline = by_step["source-finished"]
    source = baseline["review"]
    require(type(source["owner"]) is int and source["owner"] > 0 and source["assigned"] == ASSIGNED,
            "P04 source take did not acquire its exact selected measured profile")
    missed_events(source["events"], source["assigned"])
    values = baseline["values"]
    require(values["1"] == values["2"] == values["3"] == 0 and values["7"] == values["8"] == values["20"] == 4
            and values["5"] == 70 and values["9"] == values["11"] == 4 and values["29"] == 0
            and values["0"] == values["316"] and values["316"] > scaled(END),
            "P04 actual source score/profile differs")
    for index, step in enumerate(STEPS):
        row, review, values = by_step[step], by_step[step]["review"], by_step[step]["values"]
        require(row["game_open"] == 0 and values["43"] == 0 and row["document_metrics"] == {"18": 0, "19": 0},
                "P04 edited the document or opened game/audition output")
        if index >= STEPS.index(PROCESS+"-studio"):
            require(row["project_sha256"] == digest(fixture_bytes()) and values["70"] == 9 and values["286"] == 43,
                    "P04 changed the exact source document")
        if index >= STEPS.index("prepared"):
            require(review["owner"] == source["owner"] and values["981"] == 1, "P04 source owner changed")
            require(values["5"] == 70 and values["9"] == values["11"] == 4 and values["29"] == 0
                    and review["timing"][1] == 1, "P04 changed the measured adaptive profile")
        else:
            require(review["events"] == [] and review["owner"] == -1 and review["assigned"] is None,
                    "P04 prepared or scored before the explicit action")
        if step in PLAYING:
            require(row["phase"] == "Playing", "P04 missing actual playback interval")
        elif index >= STEPS.index("source-finished"):
            require(row["phase"] == "Finished" and review["active"] == 0, "P04 review used a running or incomplete take")
            require(review["timing"] == [12250, 1, 0], "P04 frozen fractional calibration or synthetic provenance changed")
        if STEPS.index("source-finished") <= index and step not in CLIP_STEPS:
            require(review["events"] == source["events"] and review["assigned"] == source["assigned"]
                    and all(values[k] == baseline["values"][k] for k in
                        ("0", "1", "2", "3", "5", "7", "8", "9", "11", "20", "29", "316")),
                    "P04 navigation/repeat/return changed the original score, clock or assignment: "+step)
        if step in COMPLETED_CLIPS:
            expected = [int(bool(human) and (0 if i == 0 else 22050+26460*(i-1)) >= FIRST_END)
                        for i, human in enumerate(source["assigned"])]
            require(review["assigned"] == expected and sum(expected) > 0 and review["events"] != source["events"],
                    "P04 repeat did not use the exact selected original interval")
            missed_events(review["events"], expected, FIRST_END)
            require(values["1"] == values["2"] == values["3"] == 0
                    and values["7"] == values["8"] == values["20"] == sum(expected)
                    and values["0"] == values["316"] == scaled(END-FIRST_END),
                    "P04 repeat was not scored through its own natural completion")
        if step in ("repeat-setup", "navigation-repeat-setup"):
            require(review["draft"] == [2, FIRST_END, END, 0, 70, 0], "P04 exact repeat settings/return range")
        if step in RESTORED:
            require(review["draft"] == [1, FIRST_END, END, 0, 70, 0],
                    "P04 source review did not restore its prior fragment without reopening setup")
        if step == "whole-setup":
            require(review["draft"] == [2, 0, END, 0, 70, 0], "P04 whole-take range/tempo/count-in changed")
        if step == "navigation-settings":
            require(review["draft"] == [0]*6 and all(review[k] == -2 for k in ("selected", "cursor", "count", "problems"))
                    and review["range"] == [-2, -2] and review["event"] == [-2]*4,
                    "P04 Settings kept an exposed or nested lesson owner")
    for step, (selected, cursor) in VIEWS.items():
        row, clip = by_step[step], step in CLIP_VIEWS
        data = row["review"]
        interval = [FIRST_END, END] if clip or selected == 1 else [0, FIRST_END] if selected == 0 else [0, END]
        events = data["events"] if selected == -1 else [e for e in data["events"]
            if scaled(interval[0]) <= e[1] < scaled(interval[1])]
        cursor = len(events)-1 if cursor == -1 else cursor
        expected_event = events[cursor]
        require(data["selected"] == selected and data["cursor"] == cursor and data["count"] == len(events)
                and data["range"] == interval and data["problems"] == (1 if clip else 2)
                and data["event"] == [expected_event[0], expected_event[1], -1, MISSING_TIME],
                "P04 selected problem/note is not its retained measured event: "+step)


def review_surface(nodes, row=None):
    surface = nodes.get(TIMELINE, {})
    require(surface.get("control_type") == 50033 and surface.get("enabled") is True
            and surface.get("focusable") is True and surface.get("offscreen") is False
            and 10000 not in surface.get("patterns", []), "P04 measured timeline has no focusable non-invoking surface")
    require(nodes.get("learning.tab.review", {}).get("selected") is True, "P04 review tab is not actually selected")
    for text in ("Влево", "вверх", "Home", "End", "0 — все", "Enter", "не запускает"):
        require(text in surface.get("help", ""), "P04 missing keyboard alternative")
    if row is None: return
    d = row["review"]
    for identity, enabled, name in (
        ("learning.review.all", True, "Все ноты"),
        *((f"learning.review.problem.{i}", i < d["problems"], f"Фрагмент {i+1}") for i in range(3)),
        ("learning.review.problem.previous", d["selected"] != 0, "Предыдущий участок"),
        ("learning.review.problem.next", d["selected"] < d["problems"]-1, "Следующий участок"),
        ("learning.review.note.first", d["cursor"] > 0, "Первая нота разбора"),
        ("learning.review.note.previous", d["cursor"] > 0, "Предыдущая нота разбора"),
        ("learning.review.note.next", d["cursor"]+1 < d["count"], "Следующая нота разбора"),
        ("learning.review.note.last", d["cursor"]+1 < d["count"], "Последняя нота разбора")):
        node = button(nodes, identity, enabled)
        require(node.get("name") == name, "P04 unnamed navigation command: "+identity)
    require(nodes["learning.review.all"].get("selected") is (d["selected"] == -1)
            and all(nodes[f"learning.review.problem.{i}"].get("selected") is (d["selected"] == i) for i in range(3)),
            "P04 selected problem differs from visible selection")
    button(nodes, "learning.exercise.repeat", d["selected"] >= 0)
    button(nodes, "learning.review.exercise")
    button(nodes, "learning.review.repeat-take")
    require("learning.material" not in nodes, "P04 title overlaps the result summary")
    event = d["event"]
    require(nodes.get("learning.review.detail", {}).get("name") == f"Ожидалось: C4 · {event[1]/RATE:.3f} с · сыграно: —"
            and nodes.get("learning.review.timing", {}).get("name") == "Пропуск · отклонение: — (нет измеренной пары атак)",
            "P04 missing timing was displayed as a measurement")
    count = row["values"]["20"]
    require(nodes.get("learning.review.summary", {}).get("name") ==
            f"Очки 0 · сыграно 0 из {count} · пропуски {count} · лишние 0 · точность 0.0%",
            "P04 visible score differs from the measured source")
    require(f"Нота {d['cursor']+1} из {d['count']}." in surface["help"]
            and f"Участок {d['range'][0]/RATE:.3f}–{d['range'][1]/RATE:.3f} с исходной партии; темп 70 %." in surface["help"],
            "P04 help lost its exact original-frame owner or selected note")


def return_surface(nodes, step):
    if step in CLIP_STEPS:
        control = button(nodes, "learning.review.return", step not in PLAYING)
        require(control.get("name") == "К исходному разбору" and "learning.back" not in nodes,
                "P04 return did not occupy the existing transport position")
    elif step in ("repeat-setup", "navigation-repeat-setup", *RESTORED, "original-all"):
        require("learning.review.return" not in nodes, "P04 stale return survived its source owner")
        button(nodes, "learning.back")
    elif step == "navigation-settings":
        require(not any(name.startswith("learning.") for name in nodes),
                "P04 hidden review controls remained in Settings")
        require(button(nodes, "navigation.settings").get("selected") is True,
                "P04 completed repeat did not enter actual Settings")
        button(nodes, "settings.appearance")


def saved_context():
    context = expected_context(fixture_bytes())
    keymap = [None] * 128
    pitch = 36
    for position, key in enumerate(b"1234567890QWERTYUIOPASDFGHJKLZXCVBNM"):
        keymap[pitch] = (key, 0, position)
        pitch += 1
        if pitch <= 96 and pitch % 12 in (1, 3, 6, 8, 10):
            keymap[pitch] = (key, 1, position)
            pitch += 1
    require(pitch == 97, "P04 independent Virtual Piano key coverage")
    data = bytearray(b"Pianino.AttemptInput.v1\0\1")
    for key in keymap:
        data.append(int(key is not None))
        if key is not None: data.extend(struct.pack("<iii", *key))
    skill = b"Pianino.SkillIdentity.v1\0" + struct.pack("<ddd iII", 1., 1000., 12.25, 1, 1, 0)
    data.extend(struct.pack("<qQBI", 0, 0, 1, len(skill)) + skill)
    context["input"] = sha256(data).digest()
    return context


def saved_contract(detail, baseline):
    snapshot, p = detail["snapshot"], detail["snapshot"]["plan"]
    require(detail["context"] == saved_context() and snapshot["outcome"] == 1
            and snapshot["reached_frame"] == baseline["values"]["0"], "P04 saved take context or clock changed")
    require((p["source_duration"], p["start"], p["end"], p["speed"], p["ceiling"], p["level"], p["mode"],
             p["offset_ms"], p["timing_identity"]) == (END, 0, END, 70, 4, 4, 1, 12.25, 0)
            and [int(p["targets"][index]["human"]) for index in p["mapping"]] == ASSIGNED,
            "P04 saved musical settings or actual ownership changed")
    events = [[e["id"], e["expected_frame"] if e["expected_frame"] is not None else -1,
        e["actual_frame"] if e["actual_frame"] is not None else -1,
        e["expected_pitch"] if e["expected_pitch"] is not None else -1,
        e["actual_pitch"] if e["actual_pitch"] is not None else -1,
        MISSING_TIME if e["error_ms"] is None else round(e["error_ms"]*1000), e["grade"]]
        for e in snapshot["events"]]
    require(events == baseline["review"]["events"]
            and snapshot["score"] == dict(points=0, combo=0, best_combo=0, results=[0, 0, 0, 4, 0]),
            "P04 saved details differ from original completed events/score")


def input_contract(report, by_step, snapshots, owner):
    require(len(report.get("owned_keys", [])) == len(KEYS), "P04 owned key count")
    for row, (label, key, step) in zip(report["owned_keys"], KEYS, strict=True):
        require(row == dict(label=label, key=key, process=PROCESS, pid=owner["pid"], hwnd=owner["hwnd"],
            command=by_step[step]["command"], physical=False,
            messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]),
            "P04 keyboard operation escaped its owner or observation boundary")
    row = by_step["key-all-notes"]
    nodes = snapshots[row["command"]][0]
    rx, ry, _, _ = nodes["pianino.studio"]["bounds"]
    x, y, width, height = nodes[TIMELINE]["bounds"]
    point = [round(x-rx+width-2), round(y-ry+height/2)]
    expected = [dict(label=label, message=message, point=point, wp=wp,
        process=PROCESS, pid=owner["pid"], hwnd=owner["hwnd"], command=row["command"], physical=False)
        for label, message, wp in (("last-down", 0x201, 1), ("last-up", 0x202, 0))]
    require(report.get("pointer") == expected, "P04 pointer is not inside the observed owned timeline")


def timeline_pixels(raw, size, nodes):
    width, height, rgb = png_pixels(raw, size)
    require(len(set(zip(rgb[0::3], rgb[1::3], rgb[2::3]))) >= 24, "P04 retained image is blank")
    rx, ry, _, _ = nodes["pianino.studio"]["bounds"]
    x, y, w, h = nodes[TIMELINE]["bounds"]
    bounds = (x-rx, y-ry, w, h)
    require(all(type(v) in (int, float) and int(v) == v for v in bounds), "P04 exact 96 DPI timeline geometry")
    x, y, w, h = map(int, bounds)
    require(0 <= x < x+w <= width and 0 <= y < y+h <= height and w > 20 and h >= 24, "P04 timeline outside client")
    colors = [tuple(rgb[(yy*width+xx)*3:(yy*width+xx)*3+3])
        for yy in range(y+2, y+h-2) for xx in range(x+2, x+w-2)]
    require(colors.count((243, 246, 255)) >= 8, "P04 measured selected attack is not visible")


def verify(root, commit):
    root = Path(root)
    report = parse_json((root/"check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and report.get("tree") == source_tree(commit) and report.get("execution_completed") is True
            and report.get("clean_exits") == 1 and report.get("cleanup_errors") == [] and "failure" not in report
            and all(report.get(k) is False for k in FLAGS) and report.get("fixture_clocked_output") is True
            and report.get("synthetic_bank") is True and type(report.get("elapsed_ms")) is int
            and 0 < report["elapsed_ms"] <= 240000, "P04 execution/scope/budget")
    require(report.get("source_files") == source_binding(commit), "P04 exact source binding")
    files = {r["file"]: checked(root, r) for r in report["files"]}
    require(set(files) == set(FILES) and len(files) == len(report["files"]), "P04 retained file inventory")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes(), "P04 changed original inputs")
    require(canonical_preferences(files["preferences-after.bin"], skill_bytes())
            == dict(level=4, fixed=False, speed=70), "P04 source settings/profile changed")
    inputs = parse_json(files["focused-inputs.json"])
    require(inputs.get("commit") == commit and inputs.get("tree") == report["tree"]
            and inputs.get("exe_sha256") == report.get("exe_sha256")
            and inputs.get("bank_sha256") == report.get("bank_sha256") == BANK_SHA256
            and inputs.get("midi_sha256") == digest(fixture_bytes()), "P04 current binary/input binding")
    checked_binary(root.parent/"bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent/"bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners, attempts = report.get("processes", []), report.get("launch_attempts", [])
    require(len(owners) == len(attempts) == 1, "P04 isolated process count")
    owner, attempt = owners[0], attempts[0]
    args = owner.get("args")
    require(owner.get("label") == PROCESS and all(type(owner.get(k)) is int and owner[k] > 0 for k in ("pid", "hwnd"))
            and isinstance(args, list) and len(args) == 6 and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
            and PureWindowsPath(args[0]).name == "pianino-neon.exe" and PureWindowsPath(args[5]).name == "piano.bin"
            and all(PureWindowsPath(args[i]).is_absolute() for i in (0, 5))
            and all(attempt.get(k) == owner[k] for k in ("label", "pid", "args"))
            and attempt.get("ci_bank_fixture") == CI_BANK_FIXTURE, "P04 process owner/fixture")
    for stream in ("stdout", "stderr"):
        name = PROCESS+"-"+stream+".log"
        require(attempt.get(stream) == name and (root/name).is_file()
                and (root/name).stat().st_size <= 4*1024*1024, "P04 startup logs")
    require(report.get("process_exits") == [dict(label=PROCESS, pid=owner["pid"], code=0)], "P04 clean process exit")
    snapshots = transcript(root, report, owner, contract=command_contract)
    by_step = observation_order(report["observations"], report["commands"])
    source_contract(by_step)
    saved_contract(decode_detail(files["saved-review.pnreview"]), by_step["source-finished"])
    input_contract(report, by_step, snapshots, owner)
    for index, step in enumerate(STEPS):
        row = by_step[step]
        require(row["command"] in snapshots and row.get("process") == PROCESS
                and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"], "P04 observation owner")
        nodes, kind, bound = snapshots[row["command"]]
        size = [1366, 768] if index >= STEPS.index("wide-problem") else [880, 520]
        require(row.get("kind") == kind and row.get("size") == size, "P04 actual viewport/owner kind")
        geometry(nodes, size if kind == "studio" else None)
        if step == PROCESS+"-library": library_song(nodes, "library.song.43")
        if kind == "panel":
            require(step == "choices" and row.get("panel_hwnd") == bound
                    and row.get("panel_owner") == owner["hwnd"] and row.get("parent_enabled") is False,
                    "P04 native Assist escaped its disabled parent")
            preview(nodes, 5, 4, 1, True, True)
        if step in VIEWS: review_surface(nodes, row)
        return_surface(nodes, step)
        if step in ("repeat-setup", "navigation-repeat-setup", "whole-setup"):
            require(nodes.get("learning.tab.exercises", {}).get("selected") is True
                    and TIMELINE not in nodes, "P04 repeat did not open the actual exercise controls")
        if step == "saved":
            button(nodes, "learning.review.save", False)
            require(nodes.get("learning.status", {}).get("name") ==
                "Разбор сохранён. Он доступен после повторного открытия", "P04 save completion is not visible")
        if step.startswith("key-") or step in ("timeline-focused", "pointer-last", "original-restored", "clip-stale-refused"):
            require(nodes[TIMELINE].get("focused") is True, "P04 keyboard/pointer lost its timeline focus")
    captures = report.get("captures", [])
    require([r.get("file") for r in captures] == list(CAPTURES), "P04 capture inventory")
    for capture in captures:
        step, width, height = CAPTURES[capture["file"]]
        row = by_step[step]
        require(capture.get("step") == step and capture.get("command") == row["command"]
                and capture.get("pid") == owner["pid"] and capture.get("hwnd") == owner["hwnd"]
                and capture.get("capture_hwnd") == owner["hwnd"] and capture.get("dpi") == 96
                and capture.get("width") == width and capture.get("height") == height, "P04 capture identity")
        timeline_pixels(checked(root, capture), (width, height), snapshots[row["command"]][0])
    return dict(schema=SCHEMA, passed=True, commit=commit, tree=report["tree"],
        actual_completed_source=True, measured_missing_attacks=True, inline_problem_navigation=True,
        exact_synthetic_profile_and_frozen_offset=True,
        keyboard_and_pointer_navigation=True, actual_selected_attack_pixels=True,
        repeat_original_frame_interval=True, actual_completed_repeat=True, original_score_and_events_restored=True,
        original_problem_and_cursor_restored=True, explicit_parent_review_return=True,
        completed_repeat_navigation_restores_parent=True, hidden_review_has_no_live_controls=True,
        whole_take_repeat_setup=True, saved_exact_completed_detail=True,
        stale_review_refused=True, stale_clip_review_refused=True, stale_navigation_review_refused=True,
        captures=len(captures), physical_input=False,
        physical_sound=False, native_manual_narrator=False, full_tz_accepted=False)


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
