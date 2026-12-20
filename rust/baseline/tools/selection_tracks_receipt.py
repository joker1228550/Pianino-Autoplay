"""Independent UIA/byte readback for the group picker and track rack.

The bounded fixture has ten sequential notes in five SMF tracks. Reading this
receipt never executes the tested PE and never imports a user music corpus.
"""
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import sys

from accessibility_receipt import parse_json, require, tree
from browser_receipt import png_pixels
from draft_profile_native_receipt import FLAGS, checked, sources as profile_sources
from legacy_recovery_fixture import sources as legacy_sources

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.selection-tracks.native.v1"
SUBDIR = "selection-tracks"
METRICS = (0, 30, 31, 33, 37, 38, 39, 42, 43, 60, 61, 62, 63,
           64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 76, 77,
           78, 79, 80, 81, 82, 83, 84, 85, 86, 87,
           185, 186, 187, 188, 189, 315)
FRAMES = {"selection.png": (880, 520), "selection-wide.png": (960, 600),
          "bookmarks.png": (880, 520), "batch.png": (880, 520),
          "tracks.png": (880, 520), "tracks-workspace.png": (880, 520)}
FRAME_STEPS = {"selection.png": "selection_marked", "selection-wide.png": "selection_wide",
               "bookmarks.png": "bookmark_loaded", "batch.png": "batch_changed",
               "tracks.png": "tracks_changed", "tracks-workspace.png": "legacy_imported"}
READ_ONLY = ("31", "37", "38", "39", "42", "60", "61", "64", "65", "66", "67", "68",
             "69", "70", "74", "76", "77", "80", "83", "185", "186", "187", "188", "189")
STEPS = (
    "tiny_studio", "tiny_source", "selection_initial", "selection_marked",
    "selection_all", "selection_bottom", "selection_read_0", "selection_read_1",
    "selection_revealed", "selection_wide", "selection_compact", "selection_range",
    "bookmarks_open", "bookmarks_stored", "bookmark_other_slot", "bookmark_return_slot",
    "bookmark_confirmation", "bookmark_cleared", "bookmark_loaded", "batch_open",
    "batch_changed", "batch_applied", "batch_saved", "batch_undone", "batch_undo_saved",
    "tracks_initial", "tracks_bottom", "tracks_read_0", "tracks_read_1", "tracks_revealed",
    "tracks_changed", "tracks_other_slot", "tracks_slot_loaded", "tracks_cancelled",
    "tracks_cancel_saved", "tracks_reopened", "tracks_rebuilt", "tracks_applied",
    "tracks_saved", "tracks_undone", "tracks_undo_saved", "legacy_studio", "legacy_source",
    "legacy_tracks", "legacy_keyboard", "legacy_archive", "legacy_workspace",
    "legacy_preset", "legacy_imported", "legacy_slots", "legacy_conflict_refused",
    "legacy_cancelled", "legacy_cancel_saved",
)
STALE = "System.Windows.Automation.ElementNotAvailableException"
NEGATIVE = {
    "selection_required": ("System.InvalidOperationException",),
    "stale_bookmark_slot": (STALE,), "stale_selection": (STALE,),
    "octave_out_of_range": ("System.ArgumentException", "System.ArgumentOutOfRangeException"),
    "track_required": ("System.InvalidOperationException",),
    "stale_track_slot": (STALE,), "stale_cancelled_voice": (STALE,),
    "stale_closed_voice": (STALE,), "stale_layer_voice": (STALE,),
}


def digest(raw):
    return sha256(raw).hexdigest()


def sources():
    return tuple(dict.fromkeys((*profile_sources(),
        "rust/baseline/tools/selection_tracks_window.py",
        "rust/baseline/tools/selection_tracks_receipt.py",
        # Transitive local imports of the actual driver and reader (including
        # the reused Win32/UIA helpers), not just their top-level source files.
        "rust/baseline/tools/accessibility_fixture.py",
        "rust/baseline/tools/browser_lifecycle.py",
        "rust/baseline/tools/diagnostic_disk.py",
        "rust/baseline/tools/preparation_settings_receipt.py",
        "rust/baseline/tools/package_portable.py",
        "rust/fixtures/t05-streams.autoplay",
        ".github/workflows/pianino-editor-focused.yml",
        ".github/workflows/pianino-rust3187-reference.yml")))


def vlq(value):
    out = [value & 127]
    while value > 127:
        value >>= 7
        out.append((value & 127) | 128)
    return bytes(reversed(out))


def tiny_midi():
    tracks = []
    for track in range(5):
        notes = b""
        for ordinal in range(2):
            pitch, velocity = 48 + 4 * track + ordinal, 70 + 2 * track + ordinal
            delta = track * 192 if ordinal == 0 else 0
            notes += vlq(delta) + bytes((0x90 | track, pitch, velocity))
            notes += vlq(96) + bytes((0x80 | track, pitch, 0))
        notes += b"\0\xff\x2f\0"
        tracks.append(b"MTrk" + struct.pack(">I", len(notes)) + notes)
    return b"MThd" + struct.pack(">IHHH", 6, 1, 5, 96) + b"".join(tracks)


def wrapper(source, name, kind=b"MIDI"):
    name = name.encode("utf-8")
    body = b"PNPROJ01" + kind + struct.pack("<4I", 1, len(name), len(source), 0)
    body += sha256(source).digest() + name + source
    return body + sha256(body).digest()


def note_id(index):
    # Each track has on/off/on/off/EOT. NoteId.ordinal counts every event.
    return f"selection.note.{index // 2}.{2 * (index % 2)}"


def decode_mix(raw):
    if not raw:
        return dict(mask=0, current=dict(light=False, muted=[], octaves=[]), slots={})
    require(7 <= len(raw) <= 1024, "Q mixer size")
    mask = struct.unpack_from("<H", raw)[0]
    position, mixes = 2, []
    for _ in range(1 + mask.bit_count()):
        require(position + 5 <= len(raw), "Q truncated mixer")
        light, muted_count, octave_count = struct.unpack_from("<BHH", raw, position)
        position += 5
        require(light in (0, 1) and muted_count <= 5 and octave_count <= 5
                and position + 2 * muted_count + 3 * octave_count <= len(raw), "Q mixer bounds")
        muted = [struct.unpack_from("<H", raw, position + 2 * i)[0] for i in range(muted_count)]
        position += 2 * muted_count
        octaves = [list(struct.unpack_from("<Hb", raw, position + 3 * i)) for i in range(octave_count)]
        position += 3 * octave_count
        require(muted == sorted(set(muted)) and all(0 <= i < 5 for i in muted)
                and [i for i, _ in octaves] == sorted({i for i, _ in octaves})
                and all(0 <= i < 5 and shift in (-3, -2, -1, 1, 2, 3) for i, shift in octaves),
                "Q mixer stable voice identities")
        mixes.append(dict(light=bool(light), muted=muted, octaves=octaves))
    require(position == len(raw), "Q mixer trailing data")
    slots = {str(index): mixes.pop(1) for index in range(16) if mask & (1 << index)}
    return dict(mask=mask, current=mixes[0], slots=slots)


def project(raw):
    """Decode only the small tested PN01/02/04 MIDI family, independently."""
    require(type(raw) is bytes and 92 <= len(raw) <= 16384 and raw[:8] in
            (b"PNPROJ01", b"PNPROJ02", b"PNPROJ04") and raw[8:12] == b"MIDI"
            and raw[-32:] == sha256(raw[:-32]).digest(), "Q project envelope")
    mapping, name_len, source_len, count = struct.unpack_from("<4I", raw, 12)
    require(mapping == 1 and 1 <= name_len <= 64 and source_len == len(tiny_midi())
            and count <= 10 and 60 + name_len + source_len + 30 * count <= len(raw) - 32,
            "Q project lengths")
    name = raw[60:60 + name_len].decode("utf-8")
    source = raw[60 + name_len:60 + name_len + source_len]
    require(name == "q-tiny.mid" and source == tiny_midi() and raw[28:60] == sha256(source).digest(),
            "Q project original source changed")
    position, edits = 60 + name_len + source_len, []
    ids = {(track, event) for track in range(5) for event in (0, 2)}
    for _ in range(count):
        track, ordinal, grid, strength, velocity, length, offset, transpose, flags = struct.unpack_from(
            "<HIIBBQqbB", raw, position)
        position += 30
        require((track, ordinal) in ids and (not edits or [track, ordinal] > edits[-1]["id"])
                and strength <= 100 and velocity <= 127 and -36 <= transpose <= 36 and flags <= 3,
                "Q project edit identity/range")
        edits.append(dict(id=[track, ordinal], grid=grid, strength=strength, velocity=velocity,
                          length=length, offset=offset, transpose=transpose, flags=flags))
    suffix = raw[position:-32]
    marks = {}
    if raw[:8] == b"PNPROJ04":
        require(len(suffix) >= 12, "Q bookmark header")
        size = struct.unpack_from("<I", suffix)[0]
        require(size <= 1024 and len(suffix) >= 10 + size, "Q bookmark mixer size")
        mix = decode_mix(suffix[4:4 + size])
        notes, occupied = struct.unpack_from("<IH", suffix, 4 + size)
        require(notes == 10 and occupied != 0 and len(suffix) == 10 + size + 2 * occupied.bit_count(),
                "Q bookmark original count/occupancy")
        position = 10 + size
        for slot in range(16):
            if occupied & (1 << slot):
                bits = int.from_bytes(suffix[position:position + 2], "little")
                position += 2
                require(0 < bits < 1 << 10, "Q bookmark padding/empty slot")
                marks[str(slot)] = [index for index in range(10) if bits & (1 << index)]
    elif raw[:8] == b"PNPROJ02":
        mix = decode_mix(suffix)
        require(suffix, "Q empty PN02 mixer")
    else:
        require(not suffix, "Q PN01 trailing data")
        mix = decode_mix(b"")
    return dict(sha256=digest(raw), schema=raw[:8].decode(), source_sha256=digest(source),
                edits=edits, bookmarks=marks, mixer=mix)


def geometry(nodes, size):
    root = nodes["pianino.studio"]["bounds"]
    require(tuple(root[2:]) == tuple(size), "Q actual owned client dimensions")
    rx, ry, width, height = root
    for name, row in nodes.items():
        if row["offscreen"]:
            continue
        x, y, w, h = row["bounds"]
        require(rx <= x and ry <= y and x + w <= rx + width and y + h <= ry + height,
                "Q visible control clipped: " + name)
        if row["parent"] in nodes and row["parent"] != "pianino.studio":
            px, py, pw, ph = nodes[row["parent"]]["bounds"]
            require(px <= x and py <= y and x + w <= px + pw and y + h <= py + ph,
                    "Q child geometry escaped its painted parent: " + name)
    # A parent list/row naturally contains its children. Sibling interactive
    # controls must not overlap each other, except a row's own contained fields.
    active = [(name, row) for name, row in nodes.items() if not row["offscreen"]
              and row["control_type"] in (50000, 50002, 50015)]
    for i, (name, a) in enumerate(active):
        x, y, w, h = a["bounds"]
        for other, b in active[:i]:
            if a["parent"] != b["parent"]:
                continue
            bx, by, bw, bh = b["bounds"]
            require(x + w <= bx or bx + bw <= x or y + h <= by or by + bh <= y,
                    "Q sibling controls overlap: " + name + "/" + other)


def verify(path, exe, worker, commit):
    path = Path(path)
    receipt = path if path.name == "check.json" else path / SUBDIR / "check.json"
    root, report = receipt.parent, parse_json(receipt.read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit) and report.get("passed") is True,
            "Q exact source/status")
    require(report.get("exe_sha256") == digest(Path(exe).read_bytes())
            and report.get("worker_sha256") == digest(Path(worker).read_bytes()), "Q executable identity")
    inputs_raw = (root.parent.parent / "inputs.json").read_bytes()
    inputs = parse_json(inputs_raw)
    require(digest(inputs_raw) == report.get("inputs_sha256") and all(inputs.get(k) == report.get(k)
            for k in ("commit", "exe_sha256", "worker_sha256", "bank_sha256", "midi_sha256")),
            "Q pinned input identity")
    require(all(report.get(k) is False for k in FLAGS) and report.get("keyboard") == [],
            "Q physical/production claim or hidden keyboard action")
    source_rows = report.get("source_files", [])
    require([r.get("file") for r in source_rows] == list(sources()), "Q source closure")
    for row in source_rows:
        require(row.get("sha256") == digest((ROOT / row["file"]).read_bytes()), "Q changed source: " + row["file"])
    files = report.get("files", [])
    require(len(files) == len({r.get("file") for r in files}), "Q duplicate retained file")
    data = {row["file"]: checked(root, row) for row in files}
    expected_files = {"tiny-original.mid", "tiny-after.mid", "tiny-base.pianino",
        "batch-applied.pianino", "batch-undone.pianino", "tracks-cancelled.pianino",
        "tracks-applied.pianino", "tracks-undone.pianino", "legacy-before.autoplay",
        "legacy-after.autoplay", "legacy-base.pianino", "legacy-cancelled.pianino"}
    require(set(data) == expected_files, "Q retained output coverage")
    require(data["tiny-original.mid"] == data["tiny-after.mid"] == tiny_midi()
            and data["tiny-base.pianino"] == wrapper(tiny_midi(), "q-tiny.mid"), "Q tiny input changed")
    decoded = {name: project(data[name]) for name in expected_files if name.endswith(".pianino")
               and not name.startswith("legacy")}
    marked = decoded["batch-undone.pianino"]
    require(marked["bookmarks"] == {"0": [1, 2]} and not marked["edits"]
            and marked["mixer"] == decode_mix(b""), "Q exact bookmark group")
    batch = decoded["batch-applied.pianino"]
    edits = [dict(id=identity, grid=0, strength=0, velocity=velocity,
                  length=0, offset=0, transpose=0, flags=0)
             for identity, velocity in (([0, 2], 72), ([1, 0], 73))]
    require(batch["bookmarks"] == marked["bookmarks"] and batch["mixer"] == marked["mixer"]
            and batch["edits"] == edits, "Q batch did not apply only two stable IDs")
    require(data["tracks-cancelled.pianino"] == data["tracks-undone.pianino"] == data["batch-undone.pianino"],
            "Q Cancel/Undo did not preserve exact applied base")
    tracks = decoded["tracks-applied.pianino"]
    mix = dict(light=True, muted=[1], octaves=[[0, 1]])
    require(not tracks["edits"] and tracks["bookmarks"] == marked["bookmarks"]
            and tracks["mixer"] == dict(mask=1, current=mix, slots={"0": mix}),
            "Q track application changed wrong voice/slot/bookmark")
    legacy = legacy_sources()["trash"]
    require(data["legacy-before.autoplay"] == data["legacy-after.autoplay"] == legacy
            and data["legacy-base.pianino"] == data["legacy-cancelled.pianino"] ==
                wrapper(legacy, "q-legacy.autoplay", b"NOTE"), "Q cancelled source change altered legacy source")
    return verify_ui(root, report, decoded, source_rows)


def verify_ui(root, report, decoded, source_rows):
    lines = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(raw) for raw in lines]
    commands = report.get("commands", [])
    require(replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and len(replies) == len(commands) + 1 and 1 <= len(commands) <= 256
            and report.get("client_exit") == 0, "Q actual UIA transcript")
    actions, labels = {}, set()
    for index, (command, reply) in enumerate(zip(commands, replies[1:]), 1):
        label = command.get("label")
        require(isinstance(label, str) and label not in labels and command.get("ordinal") == index
                and command.get("response_sha256") == digest(lines[index])
                and command.get("response_bytes") == len(lines[index]), "Q bound UIA reply")
        labels.add(label); actions[label] = command["request"]
        if label in NEGATIVE:
            require(reply.get("ok") is False and reply.get("error") in NEGATIVE[label], "Q wrong UIA refusal: " + label)
        else:
            require(reply.get("ok") is True, "Q UIA command failed: " + label)
    require(set(NEGATIVE) <= labels, "Q stale/invalid coverage")
    owners = report.get("processes", [])
    require([row.get("label") for row in owners] == ["tiny", "legacy"] and report.get("clean_exits") == 2
            and all(type(row.get("pid")) is int and row["pid"] > 0
                    and type(row.get("hwnd")) is int and row["hwnd"] > 0 for row in owners)
            and len({row["pid"] for row in owners}) == 2, "Q owned process lifetime")
    require(report.get("process_exits") == [dict(label=row["label"], pid=row["pid"], code=0) for row in owners],
            "Q clean process exit identity")
    by_owner = {row["label"]: row for row in owners}
    owner_at, bindings, kept, current_owner = {}, [], {}, None
    for ordinal, command in enumerate(commands, 1):
        request = command["request"]
        if request.get("op") == "bind":
            require(len(bindings) < len(owners), "Q unexpected additional UIA owner")
            owner = owners[len(bindings)]
            require(command["label"] == owner["label"] + "_bind"
                    and request == dict(op="bind", pid=owner["pid"], hwnd=owner["hwnd"]),
                    "Q actual UIA bind differs from owned HWND")
            bindings.append(owner["label"])
            current_owner = (owner["pid"], owner["hwnd"])
        require(current_owner is not None, "Q command preceded the first owned binding")
        owner_at[ordinal] = current_owner
        if request.get("op") == "keep":
            value, key = replies[ordinal].get("result", {}), request.get("key")
            require(isinstance(key, str) and key not in kept and len(kept) < 16
                    and value.get("automation_id") == request.get("id")
                    and value.get("process_id") == current_owner[0], "Q retained element escaped its actual owner")
            if key in ("current-note", "current-voice", "second-voice", "layer-voice"):
                require(value.get("retained_selection_item") is True
                        and value.get("retained_scroll_item") is True, "Q stale action did not retain its real pattern")
            kept[key] = (request["id"], current_owner)
        elif str(request.get("op", "")).startswith("retained"):
            require(request.get("key") in kept, "Q retained action had no live acquisition")
    require(bindings == ["tiny", "legacy"], "Q missing owned UIA bind")
    observations = report.get("observations", [])
    require([row.get("step") for row in observations] == list(STEPS), "Q observation coverage/order")
    by_step, views, last = {}, {}, 0
    for row in observations:
        step, ordinal = row["step"], row["command"]
        owner = by_owner.get(row["process"], {})
        require((row["pid"], row["hwnd"]) == (owner.get("pid"), owner.get("hwnd"))
                and type(ordinal) is int and last < ordinal <= len(commands)
                and owner_at[ordinal] == (row["pid"], row["hwnd"])
                and commands[ordinal - 1]["request"] == {"op": "snapshot"}, "Q observation owner/reply")
        last = ordinal
        require(set(row["values"]) == {str(key) for key in METRICS}
                and all(type(value) is int for value in row["values"].values())
                and row["values"]["0"] == row["values"]["43"] == 0, "Q unexpected playback or metric set")
        nodes = tree(replies[ordinal]["result"], row["pid"])
        geometry(nodes, (960, 600) if step == "selection_wide" else (880, 520))
        by_step[step], views[step] = row, nodes
    def values(step, **expected):
        require(all(by_step[step]["values"][key] == value for key, value in expected.items()),
                "Q metric transition: " + step)
    def current(step, container, identity):
        node = views[step].get(container, {})
        require(node.get("selection") == [identity] and node.get("multiple_selection") is False
                and node.get("selection_required") is True and "текущ" in node.get("name", "").lower(),
                "Q current-item single selection: " + step)
    values("selection_initial", **{"31": 0, "60": 1, "83": 1, "38": 0, "42": 0})
    current("selection_marked", "selection.notes", note_id(1))
    values("selection_marked", **{"31": 1, "60": 2, "83": 5, "38": 0, "42": 0})
    for index in range(3):
        row = views["selection_marked"][note_id(index) + ".marked"]
        require(10015 in row["patterns"] and row["toggle"] == int(index in (0, 2)), "Q membership independent of cursor")
    values("selection_all", **{"60": 10, "83": 1023})
    current("selection_bottom", "selection.notes", note_id(1))
    require(views["selection_bottom"][note_id(1)]["offscreen"] is True
            and views["selection_revealed"][note_id(1)]["offscreen"] is False
            and views["selection_bottom"]["selection.notes"]["scroll"]["vertical_percent"] == 100,
            "Q independent selection scrolling")
    values("selection_range", **{"31": 2, "60": 2, "62": 1, "83": 6})
    # 37 is the saved-snapshot flag; 42 is the number of explicit note edits.
    # A bookmark changes project state without creating a note edit.
    values("bookmarks_stored", **{"79": 1, "80": 1, "81": 2, "82": 0, "37": 0, "38": 1, "42": 0})
    require(views["bookmark_other_slot"]["selection.action.load"]["enabled"] is False
            and views["bookmark_other_slot"]["selection.action.erase"]["enabled"] is False,
            "Q empty bookmark slot exposed destructive action")
    values("bookmark_confirmation", **{"82": 1, "80": 1})
    values("bookmark_cleared", **{"60": 0, "83": 0, "80": 1})
    values("bookmark_loaded", **{"60": 2, "83": 6, "82": 0})
    require("source.field.velocity" in views["batch_changed"]
            and views["batch_changed"]["source.field.velocity"]["help"] == "+1", "Q reused batch editor")
    values("batch_applied", **{"61": 0, "37": 0, "38": 1, "42": 2})
    for step, edits in (("batch_saved", 2), ("batch_undo_saved", 0),
            ("tracks_cancel_saved", 0), ("tracks_saved", 0),
            ("tracks_undo_saved", 0), ("legacy_cancel_saved", 0)):
        values(step, **{"37": 1, "42": edits})
        require("Проект .pianino сохранён" in views[step].get("screen.status", {}).get("name", ""),
                "Q saved file lacks actual completed Save status: " + step)
    current("tracks_bottom", "tracks.voices", "tracks.voice.0")
    require(views["tracks_bottom"]["tracks.voice.0"]["offscreen"] is True
            and views["tracks_revealed"]["tracks.voice.0"]["offscreen"] is False, "Q independent rack scrolling")
    values("tracks_changed", **{"65": 4, "66": 0, "67": 1, "68": 1, "69": 1, "70": 10, "64": 1})
    current("tracks_changed", "tracks.voices", "tracks.voice.0")
    require(views["tracks_changed"]["tracks.voice.1.enabled"]["toggle"] == 0
            and views["tracks_changed"]["tracks.voice.0.octave"]["range"][:3] == [1, -3, 3],
            "Q actual voice toggle/range")
    values("tracks_cancelled", **{"64": 0, "42": 0, "70": 10})
    values("tracks_applied", **{"64": 0, "74": 1, "70": 8, "71": 60})
    values("tracks_undone", **{"64": 0, "74": 0, "70": 10, "71": 48})
    values("legacy_keyboard", **{"64": 1, "77": 0, "76": 0})
    require(views["legacy_keyboard"]["tracks.voices"]["selection"] == []
            and views["legacy_keyboard"]["tracks.voices"]["selection_required"] is False,
            "Q keyboard source pretends to have MIDI voices")
    values("legacy_archive", **{"77": 2, "76": 0, "84": 0})
    require(views["legacy_workspace"]["tracks.action.workspace"]["toggle"] == 1
            and "tracks.preset" in views["legacy_workspace"] and "tracks.cue" in views["legacy_workspace"],
            "Q archived workspace controls absent")
    values("legacy_imported", **{"67": -1, "77": 2, "76": 0})
    values("legacy_conflict_refused", **{"67": -1, "77": 2, "76": 0, "63": 1})
    values("legacy_cancelled", **{"64": 0, "76": 0, "42": 0, "38": 0})
    for interval, start, end in zip(report.get("read_only", []),
            ("selection_all", "tracks_initial"), ("selection_revealed", "tracks_revealed")):
        require(interval.get("start") == start and interval.get("end") == end
                and interval.get("before") == interval.get("after"), "Q read-only scope wrote history/session")
        a = by_step[start]["values"]
        for step in STEPS[STEPS.index(start):STEPS.index(end) + 1]:
            require(all(a[key] == by_step[step]["values"][key] for key in READ_ONLY),
                    "Q Scroll/query changed cursor/marks/save state/edits/history/epoch: " + step)
    require(len(report.get("read_only", [])) == 2, "Q read-only interval coverage")
    validate_actions(actions)
    captures = report.get("captures", [])
    require(len(captures) == len(FRAMES) and {row.get("file") for row in captures} == set(FRAMES), "Q frame coverage")
    for row in captures:
        path = root / row["file"]
        require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= 8 * 1024 * 1024,
                "Q missing/redirected/large frame")
        raw = path.read_bytes()
        width, height, pixels = png_pixels(raw, FRAMES[row["file"]])
        observation = by_step.get(row.get("step"), {})
        require(digest(raw) == row.get("sha256") and (row.get("width"), row.get("height")) == (width, height)
                and row.get("step") == FRAME_STEPS[row["file"]]
                and row.get("capture") == "PrintWindow owned client" and row.get("dpi") == 96
                and (row.get("pid"), row.get("hwnd"), row.get("command")) ==
                    (observation.get("pid"), observation.get("hwnd"), observation.get("command"))
                and len(set(zip(pixels[0::3], pixels[1::3], pixels[2::3]))) >= 8, "Q actual frame owner/reply/bytes")
    require(not report.get("cleanup_errors"), "Q owned cleanup failed")
    return dict(schema=SCHEMA, passed=True, commit=report["commit"],
        exe_sha256=report["exe_sha256"], worker_sha256=report["worker_sha256"],
        bank_sha256=report["bank_sha256"], midi_sha256=report["midi_sha256"],
        source_files=len(source_rows), observations=len(STEPS), uia_commands=len(commands),
        frames=len(captures), clean_exits=2, projects=decoded, read_only_intervals=2,
        physical_input=False, physical_sound=False, full_user_corpus=False,
        narrator_manual=False, production_acceptance=False)


def validate_actions(actions):
    required = {
        "open_selection": ("invoke", "source.command.4352"),
        "mark_second_target": ("toggle", note_id(2) + ".marked"),
        "choose_current": ("select", note_id(1)),
        "mark_all": ("invoke", "selection.action.all"),
        "selection_bottom_action": ("scroll-percent", "selection.notes"),
        "selection_reveal_action": ("retained-scroll-item", "current-note"),
        "bookmark_store": ("invoke", "selection.action.store"),
        "bookmark_load": ("invoke", "selection.action.load"),
        "open_batch": ("invoke", "selection.action.edit"),
        "batch_velocity": ("invoke", "source.command.4101"),
        "batch_apply": ("invoke", "source.action.apply"),
        "batch_undo": ("invoke", "source.action.undo"),
        "open_tracks": ("invoke", "source.command.4608"),
        "tracks_bottom_action": ("scroll-percent", "tracks.voices"),
        "tracks_reveal_action": ("retained-scroll-item", "current-voice"),
        "track_disable": ("toggle", "tracks.voice.1.enabled"),
        "track_current": ("select", "tracks.voice.0"),
        "track_octave": ("range", "tracks.voice.0.octave"),
        "track_light": ("toggle", "tracks.action.light"),
        "track_store": ("invoke", "tracks.action.store"),
        "track_cancel": ("invoke", "tracks.action.cancel"),
        "track_apply": ("invoke", "tracks.action.apply"),
        "track_undo": ("invoke", "source.action.undo"),
        "legacy_keyboard_action": ("select", "tracks.source.0"),
        "legacy_archive_action": ("select", "tracks.source.2"),
        "legacy_workspace_action": ("toggle", "tracks.action.workspace"),
        "legacy_import": ("invoke", "tracks.action.import"),
        "legacy_conflict": ("select", "tracks.source.0"),
        "selection_required": ("remove-selection", note_id(1)),
        "stale_bookmark_slot": ("retained", "bookmark-store"),
        "stale_selection": ("retained-select", "current-note"),
        "octave_out_of_range": ("range", "tracks.voice.0.octave"),
        "track_required": ("remove-selection", "tracks.voice.0"),
        "stale_track_slot": ("retained", "track-store"),
        "stale_cancelled_voice": ("retained-select", "current-voice"),
        "stale_closed_voice": ("retained-select", "second-voice"),
        "stale_layer_voice": ("retained-select", "layer-voice"),
    }
    for label, (op, identity) in required.items():
        request = actions.get(label, {})
        require(request.get("op") == op and request.get("key" if op.startswith("retained") else "id") == identity,
                "Q missing real product action: " + label)
    require(actions["octave_out_of_range"].get("number") == 4
            and actions["track_octave"].get("number") == 1,
            "Q valid/invalid octave requests differ")


def self_test():
    original = wrapper(tiny_midi(), "q-tiny.mid")
    value = project(original)
    require(not value["edits"] and not value["bookmarks"], "Q initial reader fixture")
    marked = bytearray(original[:-32]); marked[:8] = b"PNPROJ04"
    marked += struct.pack("<IIH", 0, 10, 1) + b"\x06\0"
    marked = bytes(marked) + sha256(marked).digest()
    require(project(marked)["bookmarks"] == {"0": [1, 2]}, "Q reader bookmark bitmap")
    rejected = 0
    for offset, replacement in ((0, ord("X")), (28, 0), (len(marked) - 33, 128)):
        bad = bytearray(marked[:-32]); bad[offset] = replacement
        bad = bytes(bad) + sha256(bad).digest()
        try:
            project(bad)
        except ValueError:
            rejected += 1
    require(rejected == 3, "Q reader did not reject schema/original/padding changes")
    print(json.dumps(dict(schema=SCHEMA, self_test=True, rejected=rejected)))


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    else:
        require(len(sys.argv) == 5, "usage: selection_tracks_receipt.py ROOT EXE WORKER COMMIT")
        print(json.dumps(verify(*sys.argv[1:]), ensure_ascii=False, sort_keys=True))
