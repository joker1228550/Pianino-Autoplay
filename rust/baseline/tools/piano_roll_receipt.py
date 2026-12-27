"""Independent tiny MIDI/PN01/PN09 and owned-window direct-edit receipt reader.

No Windows executable is run by this reader. The fixture has two original
attacks on two channels; all expected edits use those immutable source IDs.
"""
import argparse
import copy
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import tempfile

from accessibility_receipt import parse_json, require, tree
from accessibility_versions_fixture import decode_version
from appearance_receipt import ROOT, checked, digest, origin, sources as appearance_sources
from browser_receipt import png_pixels
from draft_recovery_receipt import session_pin
from score_fragment_receipt import button, owned_surface

SCHEMA = "pianino.piano-roll.native.v1"
SUBDIR = "piano-roll"
CI = 0x816b
SIZE = (880, 520)
FLAGS = ("physical_input", "physical_sound", "physical_game", "narrator_manual",
         "full_corpus", "all_surfaces", "os_settings_changed", "production_acceptance")
METRICS = (0, 30, 31, 32, 34, 37, 38, 39, 40, 41, 42, 43, 60, 61, 63,
           70, 187, 188, 281, 315, 690, 695, 697)
ROLL_KEYS = tuple(range(13))
PITCH_VIEW_KEYS = (13, 14, 15, 16)
PITCH_ZOOM_STEPS = (
    ("pitch_baseline", None, (48, 72, 0, 3840)),
    ("pitch_close", "roll.pitch-zoom.in", (54, 66, 0, 3840)),
    ("pitch_original", "roll.pitch-zoom.out", (48, 72, 0, 3840)),
    ("pitch_wide", "roll.pitch-zoom.out", (36, 84, 0, 3840)),
    ("pitch_higher", "roll.higher", (48, 96, 0, 3840)),
    ("pitch_lower", "roll.lower", (36, 84, 0, 3840)),
    ("pitch_wider", "roll.pitch-zoom.out", (12, 108, 0, 3840)),
    ("pitch_full", "roll.pitch-zoom.out", (0, 127, 0, 3840)),
    ("pitch_time_close", "roll.zoom.in", (0, 127, 0, 1920)),
    ("pitch_time_return", "roll.zoom.out", (0, 127, 0, 3840)),
    ("pitch_return_wider", "roll.pitch-zoom.in", (12, 108, 0, 3840)),
    ("pitch_return_wide", "roll.pitch-zoom.in", (36, 84, 0, 3840)),
    ("pitch_return", "roll.pitch-zoom.in", (48, 72, 0, 3840)),
)
PITCH_FRAMES = ("pitch_close", "pitch_full")
PITCH_REFUSALS = {
    "pitch_min_refused": "roll.pitch-zoom.in",
    "pitch_max_refused": "roll.pitch-zoom.out",
    "pitch_lower_refused": "roll.lower",
    "pitch_higher_refused": "roll.higher",
}
IDS = ((0, 0), (0, 1))
NOTES = ((510, 1110, 60), (630, 1110, 64))
STEPS = ("single_card", "roll_open", "motion0", "pending0", "cancel0", "pending50",
         "cancel50", "pending100", "repeat_forward", "repeat_back", "keyboard_forward", "keyboard_back", "escape_preserved",
         "focus_preserved", "resize_preserved", "applied100", "undo100", "redo100",
         "group_pending", "group_applied", "group_undone", "start_pending", "start_cancelled",
         "end_pending", "end_applied", "end_undone", "invalid_refused", "invalid_cancelled",
         "recovery_pending", "recovery_offer", "recovery_restored", "recovery_applied", "recovery_undone")
FRAMES = ("roll_open", "motion0", "pending50", "pending100", "group_pending",
          "start_pending", "end_pending", "recovery_restored")
SAVED = ("applied100", "undo100", "redo100", "group_applied", "group_undone",
         "end_applied", "end_undone", "recovery_restored", "recovery_applied", "recovery_undone")
# label, dx, dy, completed observation; the three capture cancellations have
# no Up because the owned window receives Escape/focus-loss/resize instead.
GESTURES = (("snap0", 0, -7, "pending0"), ("snap50", 0, -7, "pending50"),
            ("snap100", 0, -7, "pending100"), ("repeat_forward", 12, 0, "repeat_forward"),
            ("repeat_back", -12, 0, "repeat_back"), ("escape", 12, -7, "escape_preserved"),
            ("focus", 12, -7, "focus_preserved"), ("resize", 12, -7, "resize_preserved"),
            ("group", 24, -7, "group_pending"), ("start", 12, 0, "start_pending"),
            ("end", 24, 0, "end_pending"), ("invalid", 400, 0, "invalid_refused"),
            ("recovery", 12, -7, "recovery_pending"))
CAPTURE_CANCELS = ("escape", "focus", "resize")
APPLIED_KEYS = ("31", "32", "34", "37", "38", "39", "40", "41", "42", "70")
# label, preceding stable observation, count, mode, snap, pending/cancel stages
BASELINES = (
    ("single", "single_card", 1, 0, 0, ("roll_open", "motion0", "pending0", "cancel0")),
    ("snap50", "cancel0", 1, 0, 50, ("pending50", "cancel50")),
    ("snap100", "cancel50", 1, 0, 100, ("pending100", "repeat_forward", "repeat_back",
        "keyboard_forward", "keyboard_back", "escape_preserved", "focus_preserved", "resize_preserved")),
    ("group", "redo100", 2, 0, 0, ("group_pending",)),
    ("start", "group_undone", 1, 1, 0, ("start_pending", "start_cancelled")),
    ("end", "start_cancelled", 1, 2, 0, ("end_pending",)),
    ("invalid", "end_undone", 1, 1, 0, ("invalid_refused", "invalid_cancelled")),
    ("recovery", "invalid_cancelled", 2, 0, 0, ("recovery_pending",)),
)


def fixture_bytes():
    events = bytes((0x83, 0x7e, 0x90, 60, 90, 120, 0x91, 64, 80, 0x83, 0x60,
                    0x80, 60, 0, 0, 0x81, 64, 0, 0, 0xff, 0x2f, 0))
    return b"MThd" + struct.pack(">IHHH", 6, 0, 1, 480) + b"MTrk" + struct.pack(">I", len(events)) + events


def sources():
    return tuple(dict.fromkeys((*appearance_sources(), *(
        "rust/baseline/tools/" + name for name in ("piano_roll_window.py", "piano_roll_receipt.py",
        "accessibility_versions_fixture.py", "draft_recovery_receipt.py", "score_fragment_receipt.py",
        "test_piano_roll_entry.py", "test_piano_roll_pitch_zoom.py")),
        ".github/workflows/pianino-piano-roll-focused.yml")))


def project(raw):
    require(type(raw) is bytes and 92 <= len(raw) <= 8192 and raw[:12] == b"PNPROJ01MIDI"
            and raw[-32:] == sha256(raw[:-32]).digest(), "roll applied project envelope")
    version, name_size, source_size, count = struct.unpack_from("<4I", raw, 12)
    require(version == 1 and 1 <= name_size <= 128 and source_size == len(fixture_bytes())
            and count <= 2 and len(raw) == 92 + name_size + source_size + count * 30,
            "roll applied project lengths")
    name = raw[60:60+name_size].decode("utf-8")
    require(name and not any(c in name for c in "/\\:") and all(ord(c) >= 32 for c in name),
            "roll applied project basename")
    end = 60 + name_size + source_size
    require(raw[60+name_size:end] == fixture_bytes() and raw[28:60] == sha256(fixture_bytes()).digest(),
            "roll original MIDI identity")
    edits = []
    for index in range(count):
        track, ordinal, grid, strength, velocity, length, offset, transpose, flags = struct.unpack_from(
            "<HIIBBQqbB", raw, end + 30 * index)
        require((track, ordinal) in IDS and (not edits or [track, ordinal] > edits[-1]["id"])
                and grid == strength == velocity == flags == 0 and -36 <= transpose <= 36,
                "roll applied edit identity/untouched fields")
        edits.append(dict(id=[track, ordinal], length=length, offset=offset, transpose=transpose))
    return dict(name=name, edits=edits, sha256=digest(raw))


def pending(raw):
    require(type(raw) is bytes and 173 <= len(raw) <= 16384 and raw[:12] == b"PNPROJ09EDIT"
            and raw[-32:] == sha256(raw[:-32]).digest(), "roll pending envelope")
    schema, base_size, state_size, reserved = struct.unpack_from("<4I", raw, 12)
    require(schema == 1 and reserved == 0 and 92 <= base_size <= 8192
            and state_size in (49, 55) and len(raw) == 124 + base_size + state_size,
            "roll pending lengths")
    base = raw[92:92+base_size]
    parsed = project(base)
    require(raw[28:60] == base[28:60] and raw[60:92] == sha256(base).digest(), "roll pending base identity")
    state = raw[92+base_size:-32]
    tag, layer, a, b = struct.unpack_from("<4B", state)
    cursor = struct.unpack_from("<HI", state, 4)
    field, marks, slot, reserved = state[10:14]
    anchor = struct.unpack_from("<HI", state, 14)
    count = struct.unpack_from("<I", state, 20)[0]
    strength, grid, velocity, length, offset, transpose, included, free = struct.unpack_from("<BIhiihBB", state, 24)
    require(tag == 2 and layer == a == b == marks == slot == reserved == 0
            and cursor == anchor == IDS[0] and count in (1, 2) and field in (3, 4)
            and state_size == 43 + 6 * count and strength == grid == velocity == included == free == 0
            and -36 <= transpose <= 36, "roll typed pending Batch fields")
    selected = [struct.unpack_from("<HI", state, 43 + 6*i) for i in range(count)]
    require(selected == list(IDS[:count]), "roll pending stable selected IDs")
    return dict(base=parsed, base_bytes=base, selected=[list(i) for i in selected], field=field,
                offset=offset, length=length, transpose=transpose, cursor=list(cursor), anchor=list(anchor))


def edited(offset=0, transpose=0, length=0, second=None):
    first = dict(id=[0, 0], offset=offset, transpose=transpose, length=length)
    rows = [first] if offset or transpose or length else []
    if second is not None:
        rows.append(dict(id=[0, 1], offset=second[0], transpose=second[1], length=second[2]))
    return rows


def expected_edits(step):
    if step == "undo100": return []
    if step == "group_applied": return edited(92, 2, second=(122, 1, 0))
    if step == "end_applied": return edited(-30, 1, 722)
    if step == "recovery_applied": return edited(31, 2, second=(61, 1, 0))
    return edited(-30, 1)


def geometry(nodes):
    rx, ry, rw, rh = nodes["pianino.studio"]["bounds"]
    require((rw, rh) == SIZE, "roll actual client geometry")
    for key, node in nodes.items():
        if key == "pianino.studio" or node["offscreen"]: continue
        x, y, w, h = node["bounds"]
        require(w > 0 and h > 0 and rx <= x and ry <= y and x+w <= rx+rw+1 and y+h <= ry+rh+1,
                "roll control outside client: " + key)
        if node["parent"] in nodes and node["parent"] != "pianino.studio":
            px, py, pw, ph = nodes[node["parent"]]["bounds"]
            require(px <= x and py <= y and x+w <= px+pw+1 and y+h <= py+ph+1,
                    "roll child outside shared surface: " + key)
    interactive = [(k, n) for k,n in nodes.items() if not n["offscreen"]
                   and n["control_type"] in (50000,50002,50007)]
    for i,(key,node) in enumerate(interactive):
        x,y,w,h=node["bounds"]
        for other,prior in interactive[:i]:
            if node["parent"] != prior["parent"]: continue
            a,b,c,d=prior["bounds"]
            require(x+w <= a or a+c <= x or y+h <= b or b+d <= y,
                    "roll interactive siblings overlap: " + key + "/" + other)


def expected_roll(step):
    # enabled, capture, count, kind, snap, changed, start, end, pitch
    table = {
        "roll_open": (0,1,0,0,0,None),
        "motion0": (1,1,0,0,0,(510,1110,61)),
        "pending0": (0,1,0,0,1,(510,1110,61)),
        "pending50": (0,1,0,50,1,(495,1095,61)),
        "pending100": (0,1,0,100,1,(480,1080,61)),
        "repeat_forward": (0,1,0,100,1,(600,1200,61)),
        "repeat_back": (0,1,0,100,1,(480,1080,61)),
        "keyboard_forward": (0,1,0,100,1,(600,1200,61)),
        "keyboard_back": (0,1,0,100,1,(480,1080,61)),
        "escape_preserved": (0,1,0,100,1,(480,1080,61)),
        "focus_preserved": (0,1,0,100,1,(480,1080,61)),
        "resize_preserved": (0,1,0,100,1,(480,1080,61)),
        "group_pending": (0,2,0,0,1,(602,1202,62)),
        "start_pending": (0,1,1,0,1,(541,1080,61)),
        "end_pending": (0,1,2,0,1,(480,1202,61)),
        "invalid_refused": (0,1,1,0,0,None),
        "recovery_pending": (0,2,0,0,1,(541,1141,62)),
    }
    if step not in table: return {"0": 0, **{str(k):-1 for k in ROLL_KEYS if k}}
    captured,count,kind,snap,changed,note=table[step]
    return {"0":1,"1":captured,"2":count,"3":kind,"4":snap,"5":120,"6":changed,
            "8":0,"9":1,"10":-1 if note is None else note[0],
            "11":-1 if note is None else note[1],"12":-1 if note is None else note[2]}


def startup_contract(value):
    # Shared PowerShell/C# cold bootstrap has its own bounded budget. The
    # Client's ordinary cross-process requests still use their 12-second limit.
    require(isinstance(value,dict)
        and set(value)=={"phase","timeout_ms","startup_ms","pid","exit_code","ready"}
        and value.get("phase")=="client-bootstrap"
        and type(value.get("timeout_ms")) is int and value["timeout_ms"]==45000
        and type(value.get("startup_ms")) is int and 0<=value["startup_ms"]<=45000
        and type(value.get("pid")) is int and value["pid"]>0
        and value.get("ready") is True and value.get("exit_code") is None,
        "roll bounded UIA bootstrap")


def is_invoke_request(request, identity):
    return (isinstance(identity, str) and bool(identity)
            and request == dict(op="invoke", id=identity, text="", number=0)
            and type(request.get("number")) is int)


def pitch_zoom_contract(rows, snapshots, commands, reference, following, owner):
    """Bind view-only zoom to live UIA commands while a real edit is pending."""
    require(isinstance(rows, list) and [row.get("step") for row in rows] ==
            [step for step, _, _ in PITCH_ZOOM_STEPS], "pitch zoom complete sequence")
    previous = reference["command"]
    result = {}
    for row, (step, action, expected) in zip(rows, PITCH_ZOOM_STEPS):
        ordinal = row.get("command")
        require(type(ordinal) is int and previous < ordinal < following["command"]
                and ordinal in snapshots, "pitch zoom observation order")
        label, bound, nodes = snapshots[ordinal]
        require(label.startswith(step + "_snapshot_") and bound == owner
                and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"],
                "pitch zoom exact owner/snapshot")
        if action is not None:
            preceding = [command for command in commands[previous:ordinal - 1]
                         if command["request"].get("op") != "snapshot"]
            require(preceding and preceding[-1]["label"] == step + "_action"
                    and is_invoke_request(preceding[-1]["request"], action),
                    "pitch zoom action boundary")
        require(row.get("view") == list(expected) and
                all(type(value) is int for value in row["view"]), "pitch zoom actual viewport")
        require(row.get("roll") == reference["roll"]
                and all(type(value) is int for value in row["roll"].values()),
                "pitch zoom changed pending operation")
        values = row.get("values", {})
        require(set(values) == {str(key) for key in METRICS}
                and all(type(value) is int for value in values.values())
                and all(values[key] == reference["values"][key]
                        for key in (*APPLIED_KEYS, "0", "30", "43", "60", "61")),
                "pitch zoom changed applied source/history/transport")
        require(row.get("source_sha256") == digest(fixture_bytes()), "pitch zoom mutated source")
        geometry(nodes)
        low, high, start, stop = expected
        def pitch_name(value):
            return ("C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B")[value % 12] + str(value // 12 - 1)
        require(f"Видимая высота: {pitch_name(low)}–{pitch_name(high)}. Время: {start}–{stop} тиков."
                in nodes.get("roll.surface", {}).get("help", ""), "pitch zoom accessible range")
        for identity, enabled, name in (
            ("roll.pitch-zoom.in", high - low > 12, "Увеличить масштаб высоты"),
            ("roll.pitch-zoom.out", high - low < 127, "Уменьшить масштаб высоты"),
            ("roll.lower", low > 0, "Показать более низкие ноты"),
            ("roll.higher", high < 127, "Показать более высокие ноты"),
        ):
            node = nodes.get(identity, {})
            require(node.get("control_type") == 50000 and node.get("name") == name
                    and node.get("enabled") is enabled and node.get("offscreen") is False
                    and 10000 in node.get("patterns", []), "pitch zoom current control: " + identity)
        note = nodes.get("roll.note.0.0", {})
        require(note.get("offscreen") is False and
                note.get("name", "").startswith("C#4 · тики 480–1080 ·"),
                "pitch zoom lost or edited selected note")
        result[step] = nodes
        previous = ordinal
    baseline = result["pitch_baseline"]["roll.note.0.0"]["bounds"]
    for step, _, (_, _, _, stop) in PITCH_ZOOM_STEPS:
        bounds = result[step]["roll.note.0.0"]["bounds"]
        if stop == 3840:
            require((bounds[0], bounds[2]) == (baseline[0], baseline[2]),
                    "pitch zoom changed horizontal note geometry")
    require(result["pitch_close"]["roll.note.0.0"]["bounds"][3] > baseline[3]
            and result["pitch_full"]["roll.note.0.0"]["bounds"][3] < baseline[3]
            and result["pitch_return"]["roll.note.0.0"]["bounds"] == baseline,
            "pitch zoom painted geometry did not scale and return")
    full = result["pitch_full"]["roll.note.0.0"]["bounds"]
    time_close = result["pitch_time_close"]["roll.note.0.0"]["bounds"]
    require((time_close[1], time_close[3]) == (full[1], full[3])
            and time_close[0] > full[0] and time_close[2] > full[2]
            and result["pitch_time_return"]["roll.note.0.0"]["bounds"] == full,
            "time zoom changed pitch geometry or failed to return")
    return result


def invoke_readiness(commands, snapshots, command_owner, owners):
    """Every positive Invoke uses its immediately preceding owned visible tree."""
    positive = []
    for command in commands:
        request = command["request"]
        if request.get("op") != "invoke" or command["label"] in PITCH_REFUSALS:
            continue
        ordinal, label = command["ordinal"], command["label"]
        require(ordinal - 1 in snapshots, "roll Invoke lacks its live target read")
        prior_label, owner, nodes = snapshots[ordinal - 1]
        require(owner == command_owner[ordinal] and
                re.fullmatch(re.escape(label) + r"_ready_snapshot_[0-9]+", prior_label),
                "roll Invoke reused another action or owner snapshot")
        require(is_invoke_request(request, request.get("id")),
                "roll Invoke wire fields differ")
        owned_surface(nodes, owner)
        geometry(nodes)
        button(nodes, request.get("id"))
        positive.append((command, owner, nodes))
    require(len(owners) == 2 and len(positive) >= 3 and
            [(row[0]["label"], row[0]["request"]["id"]) for row in positive[:2]] ==
            [("source_more", "workspace.more"), ("source_open", "studio.source")],
            "roll did not open the R2 editor through More")
    require(all(row[1] == owners[0] for row in positive[:2]) and
            "studio.source" not in positive[0][2] and "workspace.more" in positive[1][2],
            "roll R2 editor menu ownership or visibility differs")
    restart = [row for row in positive if row[1] == owners[1]]
    require(restart and restart[0][0]["label"] == "recovery_music" and
            restart[0][0]["request"]["id"] == "studio.music",
            "roll recovery did not enter the visible composition library")
    return len(positive)


def pointer_stream(messages, owner, snapshots, observations):
    """Bind every actual mouse message to its fresh UIA hit rectangle."""
    expected_count=sum(2 if label in CAPTURE_CANCELS else 3 for label,_,_,_ in GESTURES)
    require(type(messages) is list and len(messages)==expected_count,"roll complete pointer stream")
    cursor=0;previous=0
    for label,dx,dy,step in GESTURES:
        phases=(("down",0x201,1),("move",0x200,1))
        if label not in CAPTURE_CANCELS: phases+=(("up",0x202,0),)
        rows=messages[cursor:cursor+len(phases)];cursor+=len(phases)
        ordinal=rows[0].get("command")
        require(type(ordinal) is int and ordinal>previous and ordinal in snapshots,
                "roll pointer target snapshot order: "+label)
        snapshot_label,snapshot_owner,nodes=snapshots[ordinal]
        require(snapshot_owner==owner and snapshot_label.startswith(label+"_target_snapshot_")
                and "roll.surface" in nodes and "roll.note.0.0" in nodes,
                "roll pointer target snapshot: "+label)
        geometry(nodes)
        note=nodes["roll.note.0.0"];require(note["offscreen"] is False,"roll pointer target hidden")
        rx,ry,rw,rh=nodes["pianino.studio"]["bounds"];x,y,w,h=note["bounds"]
        start=[int(x-rx+w/2),int(y-ry+h/2)];end=[start[0]+dx,start[1]+dy]
        require(0<=start[0]<rw and 0<=start[1]<rh
                and x<=rx+start[0]<x+w and y<=ry+start[1]<y+h,"roll pointer missed selected note")
        for row,(phase,message,wp) in zip(rows,phases):
            command=observations["motion0"]["command"] if label=="snap0" and phase=="up" else ordinal
            point=row.get("point")
            require(row.get("label")==label+"_"+phase and type(row.get("message")) is int
                and row["message"]==message and type(row.get("wp")) is int and row["wp"]==wp
                and row.get("pid")==owner["pid"] and row.get("hwnd")==owner["hwnd"]
                and row.get("physical") is False and type(row.get("command")) is int
                and row["command"]==command and type(point) is list and len(point)==2
                and all(type(v) is int and -32768<=v<=32767 for v in point)
                and point==(start if phase=="down" else end),"roll exact pointer event: "+label+"_"+phase)
            require(command in snapshots and snapshots[command][1]==owner
                and ordinal<=command<observations[step]["command"],"roll pointer/observation order: "+label)
        previous=rows[-1]["command"]


def applied_stages(baselines, owner, snapshots, observations):
    """Pending operations preserve the measured applied owner and history."""
    require([r.get("label") for r in baselines]==[b[0] for b in BASELINES],"roll baseline coverage")
    by_label={r["label"]:r for r in baselines}
    for row,(label,prior,count,kind,snap,steps) in zip(baselines,BASELINES):
        ordinal=row.get("command");values=row.get("values",{});roll=row.get("roll",{})
        require(type(ordinal) is int and ordinal in snapshots and snapshots[ordinal][1]==owner
            and snapshots[ordinal][0].startswith(label+"_baseline_snapshot_")
            and row.get("pid")==owner["pid"] and row.get("hwnd")==owner["hwnd"]
            and observations[prior]["command"]<ordinal<observations[steps[0]]["command"],"roll applied baseline owner/order")
        require(set(values)=={str(k) for k in METRICS} and all(type(v) is int for v in values.values())
            and set(roll)=={str(k) for k in ROLL_KEYS} and all(type(v) is int for v in roll.values())
            and row.get("source_sha256")==digest(fixture_bytes()),"roll baseline metric/source identity")
        expected={"0":1,"1":0,"2":count,"3":kind,"4":snap,"5":120,"6":0,
                  "8":0,"9":1,"10":-1,"11":-1,"12":-1}
        require(all(roll[k]==v for k,v in expected.items()) and roll["7"]>=0
            and values["30"]==2 and values["0"]==values["43"]==0
            and all(values[k]==observations[prior]["values"][k] for k in APPLIED_KEYS),
            "roll opening changed applied project/history: "+label)
        nodes=snapshots[ordinal][2];geometry(nodes)
        require("roll.surface" in nodes and nodes["roll.apply"]["enabled"] is False
            and nodes["roll.snaps"].get("selection")==["roll.snap."+str(snap)]
            and nodes["roll.modes"].get("selection")==["roll."+("move","start","end")[kind]],
            "roll baseline is not the unchanged visible modal")
        for step in steps:
            observation=observations[step]
            require(all(observation["values"][k]==values[k] for k in APPLIED_KEYS)
                and observation.get("source_sha256")==row["source_sha256"],
                "roll pending/cancel changed applied project/history: "+step)
            if observation["roll"]["0"]:
                require(observation["roll"]["7"]==roll["7"],"roll pending advanced revision: "+step)
    for after,before in (("snap50","single"),("snap100","snap50"),("end","start"),("recovery","invalid")):
        require(by_label[after]["roll"]["7"]==by_label[before]["roll"]["7"],"roll Cancel advanced applied revision")
    # Every completed edit/Undo has independent saved bytes below; these live
    # history and current-note values additionally exclude premature Apply.
    states={
        "single_card":(0,0,0,510,600,0,0), "applied100":(1,0,1,480,600,1,-30),
        "undo100":(0,1,0,510,600,0,0), "redo100":(1,0,1,480,600,1,-30),
        "group_applied":(1,0,2,602,600,2,92), "group_undone":(1,1,1,480,600,1,-30),
        "end_applied":(1,0,1,480,722,1,-30), "end_undone":(1,1,1,480,600,1,-30),
        "recovery_offer":(0,0,0,510,600,0,0), "recovery_restored":(0,0,1,480,600,1,-30),
        "recovery_applied":(1,0,2,541,600,2,31), "recovery_undone":(0,1,1,480,600,1,-30),
    }
    for step,wanted in states.items():
        values=observations[step]["values"]
        require(tuple(values[k] for k in ("38","39","42","32","34","40","41"))==wanted,
                "roll applied/Undo state: "+step)
    restored=observations["recovery_restored"]["values"]
    require((restored["30"],restored["60"],restored["61"])==(2,2,1),"roll recovery applied a pending draft")


def verify(path, exe, bank, commit, *, require_main_window=False):
    path=Path(path); path=path if path.name=="check.json" else path/"check.json"
    root=path.parent; report=parse_json(path.read_bytes())
    require(report.get("schema")==SCHEMA and report.get("passed") is True
            and report.get("commit")==commit and re.fullmatch(r"[0-9a-f]{40}",commit), "roll source/status")
    bound=origin(root,report,exe,bank,commit)
    require(not require_main_window or bound,"focused roll proof is not a main Portable gate")
    require(all(report.get(k) is False for k in FLAGS) and report.get("cleanup_errors")==[],"roll scope/cleanup")
    require([r.get("file") for r in report.get("source_files",[])]==list(sources()),"roll source closure")
    for row in report["source_files"]:
        raw=(ROOT/row["file"]).read_bytes()
        require(len(raw)==row.get("bytes") and digest(raw)==row.get("sha256"),"roll exact source: "+row["file"])
    require(checked(root,report.get("fixture",{}))==fixture_bytes()
            and report.get("fixture_after_sha256")==digest(fixture_bytes()),"roll source MIDI mutated")
    owners=report.get("processes",[])
    require([r.get("label") for r in owners]==["edit","restart"] and all(r.get("ci") is True
        and type(r.get("pid")) is int and r["pid"]>0 and type(r.get("hwnd")) is int and r["hwnd"]>0 for r in owners),"roll owners")
    require(report.get("clean_exits")==2 and report.get("process_exits")==[
        dict(label=o["label"],pid=o["pid"],code=0) for o in owners],"roll clean exits")
    startup_contract(report.get("client_startup"))
    lines=checked(root,report.get("transcript",{})).splitlines(keepends=True)
    replies=[parse_json(line) for line in lines]; commands=report.get("commands",[])
    require(1<=len(commands)<=256 and len(replies)==len(commands)+1
        and replies[0]==dict(ready=True,apartment="MTA",api="System.Windows.Automation")
        and report.get("client")==replies[0] and report.get("client_exit")==0,"roll UIA transcript")
    owner=None; binding=0; command_owner={}; snapshots={}; labels=set()
    for i,row in enumerate(commands,1):
        request=row.get("request",{}); op=request.get("op")
        require(row.get("ordinal")==i and row.get("label") not in labels and row.get("response_bytes")==len(lines[i])
            and row.get("response_sha256")==digest(lines[i]),"roll exact UIA command/reply")
        labels.add(row["label"])
        require(op in ("bind","snapshot","invoke","select","keep","retained","retained-invoke","quit"),"roll UIA operation")
        if row["label"]=="stale_roll_apply":
            require(op=="retained" and request.get("key")=="old-roll-apply" and replies[i].get("ok") is False
                and replies[i].get("error")=="System.Windows.Automation.ElementNotAvailableException","roll stale command refusal")
        elif row["label"]=="mode_change_refused":
            require(op=="select" and request.get("id")=="roll.start" and replies[i].get("ok") is False
                and replies[i].get("error")=="System.Windows.Automation.ElementNotEnabledException","roll mode refusal")
        elif row["label"]=="pitch_keep":
            require(request==dict(op="keep",id="roll.pitch-zoom.out",key="old-pitch-zoom")
                    and replies[i].get("ok") is True
                    and replies[i].get("result",{}).get("retained_invoke") is True,
                    "pitch zoom live Invoke pattern retained")
        elif row["label"]=="pitch_stale":
            require(request==dict(op="retained-invoke",key="old-pitch-zoom")
                    and replies[i].get("ok") is False
                    and replies[i].get("error")=="System.Windows.Automation.ElementNotAvailableException",
                    "pitch zoom retained Invoke refusal")
        elif row["label"] in PITCH_REFUSALS:
            require(is_invoke_request(request,PITCH_REFUSALS[row["label"]])
                    and replies[i].get("ok") is False
                    and replies[i].get("error")=="System.Windows.Automation.ElementNotEnabledException",
                    "pitch zoom disabled boundary refusal")
        else: require(replies[i].get("ok") is True,"roll UIA call failed")
        if op=="bind":
            require(binding<len(owners),"roll extra owner binding"); owner=owners[binding];binding+=1
            require(request.get("pid")==owner["pid"] and request.get("hwnd")==owner["hwnd"],"roll UIA owner")
        command_owner[i]=owner
        if op=="snapshot":
            require(owner is not None,"roll snapshot before binding")
            nodes=tree(replies[i]["result"],owner["pid"]);require(nodes,"roll owned snapshot")
            owned_surface(nodes,owner)
            snapshots[i]=(row["label"],owner,nodes)
    require(binding==2 and commands[-1]["request"]["op"]=="quit"
        and {"stale_roll_apply","mode_change_refused","pitch_keep","pitch_stale",*PITCH_REFUSALS}<=labels,
        "roll lifecycle coverage")
    ready_invokes=invoke_readiness(commands,snapshots,command_owner,owners)
    observations=report.get("observations",[]); frames=report.get("captures",[])
    require([r.get("step") for r in observations]==list(STEPS)
        and [r.get("step") for r in frames]==list(FRAMES),"roll stages/frame coverage")
    frame_map={r["step"]:r for r in frames}; nodes_by_step={}
    for row in observations:
        step=row["step"]; owner=owners[int(step.startswith("recovery_") and step!="recovery_pending")]
        ordinal=row.get("command")
        require(type(ordinal) is int and 1<=ordinal<=len(commands) and command_owner[ordinal]==owner
            and row.get("pid")==owner["pid"] and row.get("hwnd")==owner["hwnd"]
            and commands[ordinal-1]["request"]["op"]=="snapshot"
            and commands[ordinal-1]["label"].startswith(step+"_snapshot_"),"roll observation owner")
        nodes=tree(replies[ordinal]["result"],owner["pid"]); nodes_by_step[step]=nodes; geometry(nodes)
        metrics=row.get("values",{}); roll=row.get("roll",{})
        require(set(metrics)=={str(k) for k in METRICS} and all(type(v) is int for v in metrics.values())
            and metrics["0"]==metrics["43"]==0 and metrics["70"]==2,"roll playback/count changed")
        require(row.get("source_sha256")==digest(fixture_bytes()),"roll original MIDI changed at "+step)
        require(set(roll)=={str(k) for k in ROLL_KEYS} and all(type(v) is int for v in roll.values()),"roll metric keys")
        expected=expected_roll(step)
        require(all(roll[k]==v for k,v in expected.items()),"roll gesture state: "+step)
        require(row.get("high_contrast")==0,"roll fixture requires observed Neon palette")
        if roll["0"]:
            require(metrics["30"]==2 and "roll.surface" in nodes and len([k for k in nodes if k.startswith("roll.note.")])==roll["2"],"roll visible original IDs")
            require(nodes["roll.snaps"].get("selection")==["roll.snap."+str(roll["4"])]
                and nodes["roll.modes"].get("selection")==["roll."+("move","start","end")[roll["3"]]],"roll visible grid/mode")
            if roll["10"]>=0:
                require(nodes["roll.note.0.0"]["name"].startswith(
                    f"{('C','C#','D','D#','E','F','F#','G','G#','A','A#','B')[roll['12']%12]}{roll['12']//12-1} · тики {roll['10']}–{roll['11']} ·"),"roll note semantic preview")
            for index,kind in enumerate(("move","start","end")):
                require(nodes["roll."+kind]["enabled"]==bool(not roll["1"] and (not roll["6"] or index==roll["3"])),
                    "roll mode enabled state disagrees with pending operation")
        else: require("roll.surface" not in nodes,"roll modal remained after exit")
        if step in frame_map:
            frame=frame_map[step]
            require(frame.get("command")==ordinal and frame.get("pid")==owner["pid"] and frame.get("hwnd")==owner["hwnd"]
                and frame.get("file")==step+".png" and (frame.get("width"),frame.get("height"))==SIZE
                and frame.get("dpi")==96 and frame.get("capture")=="WM_PRINTCLIENT/owned destination; exact submitted bytes","roll exact frame binding")
            raw=checked(root,frame);_,_,rgb=png_pixels(raw,SIZE)
            require(frame.get("colors")==len(set(zip(rgb[0::3],rgb[1::3],rgb[2::3])))>=8,"roll blank frame")
            rx,ry,_,_=nodes["pianino.studio"]["bounds"]
            for key,node in nodes.items():
                if not key.startswith("roll.note."): continue
                x,y,w,h=node["bounds"];x=int(x-rx+w/2);y=int(y-ry+h/2)
                pixel=3*(y*SIZE[0]+x)
                require(tuple(rgb[pixel:pixel+3])==(68,255,223),"roll ghost pixel disagrees with UIA: "+key)
    require([r.get("step") for r in report.get("files",[])]==list(SAVED),"roll saved/readback coverage")
    decoded={}
    for row in report["files"]:
        raw=checked(root,row);step=row["step"]
        if step=="recovery_restored":
            value=pending(raw); require(value["selected"]==[[0,0],[0,1]] and
                (value["offset"],value["length"],value["transpose"])==(61,0,1)
                and value["base"]["edits"]==edited(-30,1),"roll exact restored unapplied operation")
            decoded[step]=value;continue
        value=project(raw);require(value["edits"]==expected_edits(step),"roll applied bytes: "+step);decoded[step]=value
    require(len({decoded[k]["sha256"] for k in ("applied100","redo100","group_undone","end_undone","recovery_undone")})==1,
            "roll one-step undo did not restore exact prior applied bytes")
    version=decode_version(checked(root,report.get("pending_version",{})))
    pin=session_pin(checked(root,report.get("pending_session",{})))
    restored=checked(root,next(r for r in report["files"] if r["step"]=="recovery_restored"))
    require(version["payload"]==restored and pin["digest"]==version["digest"] and version["reason"]==3,
            "roll close/restart immutable recovery binding")
    observation_map={r["step"]:r for r in observations}
    pitch_rows=report.get("pitch_zoom")
    pitch_nodes=pitch_zoom_contract(pitch_rows,snapshots,commands,
        observation_map["pending100"],observation_map["repeat_forward"],owners[0])
    pitch_map={row["step"]:row for row in pitch_rows}
    by_label={row["label"]:row["ordinal"] for row in commands}
    require(pitch_map["pitch_baseline"]["command"] < by_label["pitch_keep"]
            < by_label["pitch_close_action"] < pitch_map["pitch_close"]["command"]
            < by_label["pitch_stale"] < by_label["pitch_min_refused"]
            < by_label["pitch_original_action"], "pitch zoom stale/limit ordering")
    require(pitch_map["pitch_full"]["command"] < by_label["pitch_max_refused"]
            < by_label["pitch_lower_refused"] < by_label["pitch_higher_refused"]
            < by_label["pitch_time_close_action"], "pitch zoom full-range refusal ordering")
    pitch_frames=report.get("pitch_zoom_frames",[])
    require([frame.get("step") for frame in pitch_frames]==list(PITCH_FRAMES),
            "pitch zoom captured close and full ranges")
    for frame in pitch_frames:
        step=frame["step"]; row=pitch_map[step]; nodes=pitch_nodes[step]
        require(frame.get("command")==row["command"] and frame.get("pid")==owners[0]["pid"]
                and frame.get("hwnd")==owners[0]["hwnd"] and frame.get("file")==step+".png"
                and (frame.get("width"),frame.get("height"))==SIZE and frame.get("dpi")==96
                and frame.get("capture")=="WM_PRINTCLIENT/owned destination; exact submitted bytes",
                "pitch zoom exact frame binding")
        _,_,rgb=png_pixels(checked(root,frame),SIZE)
        require(frame.get("colors")==len(set(zip(rgb[0::3],rgb[1::3],rgb[2::3])))>=8,
                "pitch zoom blank frame")
        rx,ry,_,_=nodes["pianino.studio"]["bounds"]
        x,y,w,h=nodes["roll.note.0.0"]["bounds"]
        pixel=3*(int(y-ry+h/2)*SIZE[0]+int(x-rx+w/2))
        require(tuple(rgb[pixel:pixel+3])==(68,255,223), "pitch zoom ghost pixel differs from UIA")
    applied_stages(report.get("baselines",[]),owners[0],snapshots,observation_map)
    messages=report.get("pointer",[])
    pointer_stream(messages,owners[0],snapshots,observation_map)
    cancellations=report.get("capture_cancellations",[])
    require([r.get("kind") for r in cancellations]==list(CAPTURE_CANCELS)
        and all(r.get("before")==1 and r.get("after")==0 and r.get("pid")==owners[0]["pid"]
                and r.get("hwnd")==owners[0]["hwnd"] for r in cancellations),"roll capture cancellation ownership")
    focus=cancellations[1]
    require(type(focus.get("auxiliary_pid")) is int and focus["auxiliary_pid"]==report.get("controller_pid")
        and focus.get("auxiliary_hwnd",0)>0 and focus.get("observed_foreground")==focus["auxiliary_hwnd"]
        and focus.get("returned_foreground")==owners[0]["hwnd"],"roll actual owned focus excursion")
    for label,hwnd,pid in (("outbound_focus",focus["auxiliary_hwnd"],focus["auxiliary_pid"]),
                           ("inbound_focus",owners[0]["hwnd"],owners[0]["pid"])):
        observed=focus[label]
        require(set(observed)=={"hwnd","pid","requests","elapsed_ms"}
                and observed["hwnd"]==hwnd and observed["pid"]==pid
                and type(observed["requests"]) is int and 0<=observed["requests"]<=8
                and type(observed["elapsed_ms"]) is int and 0<=observed["elapsed_ms"]<=4500,
                "roll foreground transition bound or owner")
    require(cancellations[2].get("sizes")==[[940,560],[880,520]],"roll actual resize cancellation")
    keyboard=report.get("keyboard",[])
    require([(r.get("label"),r.get("key")) for r in keyboard]==[("keyboard_forward",0x27),("keyboard_back",0x25),("escape",27)]
        and all(r.get("pid")==owners[0]["pid"] and r.get("hwnd")==owners[0]["hwnd"] and r.get("physical") is False
                and command_owner.get(r.get("command"))==owners[0] for r in keyboard),"roll actual owned keyboard equivalence")
    require(all(nodes_by_step[s]["source.action.piano-roll"]["enabled"] is True for s in ("single_card","cancel0","cancel50","start_cancelled","invalid_cancelled")),"roll cancelled source card")
    return dict(schema=SCHEMA,passed=True,commit=commit,exe_sha256=report["exe_sha256"],bank_sha256=report["bank_sha256"],
        main_window_bound=bound,origin=report["origin"],observations=len(observations),commands=len(commands),frames=len(frames),
        clean_exits=2,pointer_messages=len(messages),applied_baselines=len(report["baselines"]),
        client_startup_ms=report["client_startup"]["startup_ms"],client_startup_budget_ms=45000,
        original_ids=[list(i) for i in IDS],snap_strengths=[0,50,100],
        one_undo=True,pending_recovery=True,pitch_zoom_observations=len(pitch_rows),
        pitch_zoom_frames=len(pitch_frames),pitch_zoom_stale_and_boundaries=True,
        r2_editor_entry=True,owned_ready_invokes=ready_invokes,
        receipt_sha256=digest(path.read_bytes()))


def negative_controls(path,exe,bank,commit):
    path=Path(path);path=path if path.name=="check.json" else path/"check.json"
    verify(path,exe,bank,commit)
    report=parse_json(path.read_bytes()); controls=[]
    def point_change(report,label):
        next(r for r in report["pointer"] if r["label"]==label)["point"][0]+=1
    def without(report,label):
        report["pointer"]=[r for r in report["pointer"] if r["label"]!=label]
    def observation(report,step):return next(r for r in report["observations"] if r["step"]==step)
    mutations={
        "wrong_bootstrap_budget":lambda r:r["client_startup"].__setitem__("timeout_ms",12000),
        "bootstrap_deadline_exceeded":lambda r:r["client_startup"].__setitem__("startup_ms",45001),
        "bootstrap_not_ready":lambda r:r["client_startup"].__setitem__("ready",False),
        "bootstrap_process_exited":lambda r:r["client_startup"].__setitem__("exit_code",0),
        "bootstrap_owner_absent":lambda r:r["client_startup"].__setitem__("pid",0),
        "wrong_pointer_owner":lambda r:r["pointer"][0].__setitem__("pid",r["pointer"][0]["pid"]+1),
        "missing_pointer_move":lambda r:without(r,"snap0_move"),
        "missing_pointer_up":lambda r:without(r,"snap0_up"),
        "wrong_pointer_target":lambda r:point_change(r,"snap0_down"),
        "wrong_pointer_motion":lambda r:point_change(r,"snap0_move"),
        "wrong_pointer_release":lambda r:point_change(r,"snap0_up"),
        "wrong_pointer_buttons":lambda r:r["pointer"][0].__setitem__("wp",0),
        "wrong_pointer_order":lambda r:r["pointer"].__setitem__(slice(0,2),r["pointer"][1::-1]),
        "applied_during_motion":lambda r:observation(r,"motion0")["values"].__setitem__("42",1),
        "group_premature_apply":lambda r:observation(r,"group_pending")["values"].__setitem__("42",2),
        "end_pending_revision":lambda r:observation(r,"end_pending")["roll"].__setitem__(
            "7",observation(r,"end_pending")["roll"]["7"]+1),
        "source_mutated_while_pending":lambda r:observation(r,"recovery_pending").__setitem__("source_sha256","0"*64),
        "undo_history_not_restored":lambda r:observation(r,"undo100")["values"].__setitem__("38",1),
        "snap_drift":lambda r:observation(r,"repeat_back")["roll"].__setitem__("10",465),
        "wrong_frame_owner":lambda r:r["captures"][0].__setitem__("pid",r["captures"][0]["pid"]+1),
        "capture_not_released":lambda r:r["capture_cancellations"][0].__setitem__("after",1),
        "wrong_returned_foreground":lambda r:r["capture_cancellations"][1].__setitem__("returned_foreground",0),
        "wrong_focus_transition_pid":lambda r:r["capture_cancellations"][1]["inbound_focus"].__setitem__("pid",0),
        "excessive_foreground_requests":lambda r:r["capture_cancellations"][1]["inbound_focus"].__setitem__("requests",9),
        "foreground_deadline_exceeded":lambda r:r["capture_cancellations"][1]["outbound_focus"].__setitem__("elapsed_ms",4501),
        "physical_claim":lambda r:r.__setitem__("physical_input",True),
        "missing_pitch_stage":lambda r:r["pitch_zoom"].pop(),
        "pitch_changed_pending":lambda r:r["pitch_zoom"][1]["roll"].__setitem__("12",62),
        "pitch_changed_time":lambda r:r["pitch_zoom"][1]["view"].__setitem__(3,1920),
        "pitch_changed_history":lambda r:r["pitch_zoom"][1]["values"].__setitem__("38",1),
        "pitch_wrong_owner":lambda r:r["pitch_zoom"][1].__setitem__("pid",0),
        "pitch_missing_frame":lambda r:r["pitch_zoom_frames"].pop(),
        "pitch_wrong_frame_binding":lambda r:r["pitch_zoom_frames"][0].__setitem__("command",1),
    }
    with tempfile.TemporaryDirectory(prefix="pianino-roll-negative-") as folder:
        target=Path(folder)
        for p in path.parent.iterdir():
            if p.is_file() and p.name!="check.json": (target/p.name).write_bytes(p.read_bytes())
        for name,mutate in mutations.items():
            value=copy.deepcopy(report);mutate(value);(target/"check.json").write_text(json.dumps(value),encoding="utf-8")
            try: verify(target,exe,bank,commit)
            except (ValueError,AssertionError,KeyError): controls.append(name)
            else: raise ValueError("roll negative accepted: "+name)
    return controls


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for key in ("path","exe","bank","commit"):parser.add_argument(key)
    parser.add_argument("--require-main-window",action="store_true");parser.add_argument("--negative-controls",action="store_true")
    args=parser.parse_args();result=verify(args.path,args.exe,args.bank,args.commit,require_main_window=args.require_main_window)
    if args.negative_controls:result["negative_controls"]=negative_controls(args.path,args.exe,args.bank,args.commit)
    print(json.dumps(result,ensure_ascii=False))


if __name__=="__main__":main()
