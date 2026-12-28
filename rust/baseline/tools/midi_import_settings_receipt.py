"""Bind native future-MIDI-arrangement proof to its exact source and package."""
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import re
import struct

from browser_receipt import png_pixels, require
from studio_action_point import bound_point
from preparation_settings_receipt import FIELDS, DESKTOP

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.midi-import-settings.native.v1"
SOURCE_FILES = (
    "rust/crates/neon/src/win/native_checkboxes.rs",
    "rust/crates/neon/src/main.rs", "rust/crates/neon/src/win.rs",
    "rust/crates/neon/src/canvas.rs", "rust/crates/neon/src/layer.rs",
    "rust/crates/neon/src/bin/pianino-profile.rs", "rust/crates/neon/src/legacy_settings.rs",
    "rust/crates/neon/src/desktop_settings.rs", "rust/crates/neon/src/desktop_settings/disk.rs",
    "rust/crates/neon/src/midi_import_settings.rs", "rust/crates/neon/src/midi_import_settings/tests.rs",
    "rust/crates/neon/src/notes.rs", "rust/crates/neon/src/notes/loading.rs",
    "rust/crates/neon/src/notes/loading/selection.rs", "rust/crates/neon/src/notes/tracks.rs",
    "rust/crates/neon/src/notes/writing.rs", "rust/crates/neon/src/win/document/loading.rs",
    "rust/crates/neon/src/win/document.rs", "rust/crates/neon/src/win/source.rs",
    "rust/crates/neon/src/shortcuts.rs", "rust/crates/neon/src/canvas/shortcuts.rs",
    "rust/crates/neon/src/win/shortcuts.rs", "rust/crates/neon/src/win/midi_import_settings.rs",
    "rust/crates/neon/src/win/settings_lifetime.rs",
    "rust/crates/neon/src/win/midi_import_settings/theme.rs",
    "rust/crates/midi/src/editor.rs", "rust/crates/midi/src/mix.rs", "rust/crates/midi/src/tracks.rs",
    "rust/crates/midi/src/project_file.rs", "rust/crates/midi/src/project_file/mixer.rs",
    "rust/baseline/tools/midi_import_settings_window.py",
    "rust/baseline/tools/midi_import_settings_receipt.py",
    "rust/baseline/tools/test_midi_import_settings_receipt.py",
    "rust/baseline/tools/preparation_settings_receipt.py",
    "rust/baseline/tools/browser_window.py", "rust/baseline/tools/browser_receipt.py",
    "rust/baseline/tools/recognition_window.py",
    "rust/baseline/tools/studio_action_point.py",
    "rust/baseline/tools/test_studio_action_point.py",
    "rust/baseline/tools/accessibility_client.ps1",
    "rust/baseline/tools/accessibility_client.cs",
    "rust/baseline/tools/accessibility_fixture.py",
    "rust/baseline/tools/accessibility_window.py",
    "rust/baseline/tools/accessibility_receipt.py",
    "rust/baseline/tools/midi_output_receipt.py",
)
FRAMES = {
    "midi-import-settings-review.png": (680, 490),
    "midi-import-settings-saved.png": (680, 490),
    "midi-import-settings-source-changed.png": (680, 490),
    "midi-import-settings-bounds.png": (880, 520),
    "midi-import-settings-corrupt.png": (680, 490),
}
POINTER_SEQUENCE = (
    (1, "shortcuts"), (1, "midi-import"), (1, "midi-import"), (1, "midi-import"),
    (1, "shortcuts"), (1, "midi-import"),
    (2, "shortcuts"), (2, "midi-import"), (2, "shortcuts"), (2, "midi-import"),
    (2, "shortcuts"), (2, "midi-import"),
    (3, "shortcuts"), (3, "midi-import"), (3, "midi-import"),
)
POINTER_POINTS = {"shortcuts": "studio.controls", "midi-import": [415, 357]}


def owned_pointer_contract(rows, processes, sequence, points, root=None, schema=SCHEMA):
    """Shared MIDI/timing owner contract; each reader supplies its exact route."""
    launches = tuple(dict.fromkeys(launch for launch, _ in sequence))
    require(launches and launches == tuple(range(1, len(launches) + 1)),
            "settings pointer route has invalid launches")
    require(isinstance(processes, list) and len(processes) == len(launches)
            and all(type(pid) is int and pid > 0 for pid in processes)
            and len(set(processes)) == len(launches), "settings pointer processes differ")
    require(isinstance(rows, list) and len(rows) == len(sequence),
            "settings pointer sequence incomplete or repeated")
    owners = {}
    for ordinal, (row, (launch, action)) in enumerate(zip(rows, sequence), 1):
        require(isinstance(row, dict) and row.get("ordinal") == ordinal
                and row.get("launch") == launch and row.get("action") == action,
                "settings pointer order differs")
        require(all(type(row.get(key)) is int for key in ("ordinal", "launch", "pid", "hwnd", "dpi", "frame", "audition"))
                and row["pid"] == processes[launch - 1] and row["hwnd"] > 0
                and row.get("class") == "Pianino.Neon.Preview.M1"
                and row.get("client") == [880, 520]
                and all(type(value) is int for value in row["client"]) and row["dpi"] == 96
                and row.get("visible") is True and row.get("enabled") is True
                and row["frame"] == row["audition"] == 0,
                "settings pointer owner or geometry differs")
        require(owners.setdefault(launch, row["hwnd"]) == row["hwnd"],
                "settings pointer changed HWND within a launch")
        expected = (bound_point(row, root, schema, points[action])
                    if isinstance(points[action], str) else points[action])
        require(row.get("point") == expected
                and all(type(value) is int for value in row["point"])
                and row.get("dispatch") == "PostMessageW" and row.get("physical") is False,
                "settings pointer dispatch differs")
        x, y = expected
        point = x | y << 16
        messages = row.get("messages")
        require(isinstance(messages, list) and len(messages) == 3,
                "settings pointer pair missing or repeated")
        for observed, (message, flag) in zip(messages, ((0x200, 0), (0x201, 1), (0x202, 0))):
            require(isinstance(observed, dict)
                    and all(type(observed.get(key)) is int for key in ("message", "wp", "lp"))
                    and observed == dict(message=message, wp=flag, lp=point, queued=True)
                    and observed.get("queued") is True,
                    "settings pointer message was not queued exactly once")
    return len(rows)


def pointer_contract(rows, processes, root=None):
    return owned_pointer_contract(rows, processes, POINTER_SEQUENCE, POINTER_POINTS, root, SCHEMA)


EXPECTED = (
    ("legacy_review", {2:1, 3:0, 4:0, 5:0, 6:0, 7:1, 8:0, 9:0, 10:0}),
    ("legacy_draft", {3:0, 4:1, 5:0, 6:0, 8:1, 9:0, 10:0}),
    ("cancel_reopened", {3:0, 4:0, 5:0, 6:0, 8:0, 9:0, 10:0}),
    ("save_refused", {3:0, 4:1, 5:0, 6:0, 8:1, 9:0, 10:1}),
    ("saved", {3:0, 4:1, 5:0, 6:1, 8:0, 9:1, 10:0}),
    ("reset_draft", {3:0, 4:0, 5:0, 6:1, 8:0, 9:1, 10:0}),
    ("reset_cancelled", {3:0, 4:1, 5:0, 6:1, 8:0, 9:0, 10:0}),
    ("source_changed", {3:0, 4:1, 5:0, 6:1, 8:1, 9:0, 10:1}),
    ("second_manual_saved", {3:0, 4:2, 5:0, 6:2, 8:0, 9:1, 10:0}),
    ("same_profile_restart", {3:0, 4:2, 5:0, 6:2, 7:1, 8:0, 9:0, 10:0}),
    ("automatic_saved", {3:1, 4:2, 5:1, 6:2, 8:0, 9:1, 10:0}),
    ("bounds_choice", {3:0, 4:3, 5:0, 6:3, 8:0, 9:1, 10:0}),
    ("corrupt_settings_visible", {2:0, 3:-1, 4:-1, 5:-1, 6:-1, 7:0, 8:0, 9:0, 10:1}),
    ("separate_profile_defaults", {2:1, 3:0, 4:0, 5:0, 6:0, 7:0, 8:0, 9:0, 10:0}),
    ("cas_draft", {3:0, 4:1, 5:0, 6:0, 8:0, 9:0, 10:0}),
    ("cas_refused", {3:0, 4:1, 5:0, 6:0, 8:0, 9:0, 10:1}),
    ("reset_saved", {3:0, 4:0, 5:0, 6:0, 8:0, 9:1, 10:0}),
)
MAIN_KEYS = (37, 38, 47, 70, 71, 74, 690, 692, 694, 695, 697)
MAIN_EXPECTED = (
    ("before_settings", {37:0, 38:0, 47:24, 70:3, 71:24, 74:0, 690:0, 692:1, 694:0, 695:3, 697:1}),
    ("after_settings", {37:0, 38:0, 47:24, 70:3, 71:24, 74:0, 690:0, 692:1, 694:0, 695:3, 697:1}),
    ("next_import", {37:0, 38:1, 47:24, 70:3, 71:36, 74:1, 690:0, 692:2, 694:0, 695:1, 697:1}),
    ("arrangement_saved", {37:1, 47:24, 70:3, 71:36, 74:1, 690:0, 692:2, 694:0, 695:1, 697:1}),
    ("saved_project_unaffected", {37:1, 38:0, 47:24, 70:3, 71:36, 74:1, 690:0, 692:3, 694:0, 695:1, 697:1}),
    ("restart_new_raw", {37:0, 38:1, 47:24, 70:3, 71:48, 74:1, 690:0, 692:1, 694:0, 695:3, 697:1}),
    ("captured_automatic", {37:0, 38:1, 47:24, 70:3, 71:36, 74:1, 690:0, 692:2, 694:0, 695:1, 697:1}),
    ("following_manual", {37:0, 38:1, 47:24, 70:3, 71:48, 74:1, 690:0, 692:3, 694:0, 695:1, 697:1}),
    ("out_of_range_refused", {37:0, 38:0, 47:24, 70:3, 71:24, 74:0, 690:0, 692:3, 694:1, 695:1, 697:3}),
    ("damaged_profile_refused", {37:0, 38:0, 47:24, 70:3, 71:24, 74:0, 690:0, 692:3, 694:2, 695:1, 697:3}),
    ("fresh_profile", {37:0, 38:0, 47:24, 70:3, 71:24, 74:0, 690:0, 692:1, 694:0, 695:3, 697:1}),
)


def legacy_bytes(automatic=False, octave=1):
    values = {"AutoMidiOctave": "review:" + str(automatic).lower(), "MidiOctaveOffset": f"review:{octave}"}
    rows = ["PIANINO-SETTINGS-REVIEW-1", "scope=shortcuts-and-empty-queue-options",
            "release=3.18.4.0", "backup=1", "unknown=0", "playback=absent"]
    rows += [key + "=" + values.get(key, "absent") for key in FIELDS]
    rows += ["active-jobs=excluded", "remaining-profile-data=deferred"]
    return ("\n".join(rows) + "\n").encode()


def settings_bytes(automatic, octave):
    require(type(automatic) is bool and -3 <= octave <= 3, "invalid MIDI defaults fixture")
    return b"PNMIMP1\0" + bytes([int(automatic), octave + 3])


def midi_bytes(notes=((0, 24), (0, 36), (9, 35))):
    track = b"".join(bytes((0, 0x90 | channel, pitch, 90, 96, 0x80 | channel, pitch, 0)) for channel, pitch in notes)
    track += b"\0\xff\x2f\0"
    return b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk" + struct.pack(">I", len(track)) + track


MIDI = midi_bytes()
OVERFLOW = midi_bytes(((0, 127), (9, 35)))


def project_bytes():
    name = "Этюд 🎵.mid".encode()
    # SMF-0 uses channel-derived source IDs: melodic channel 1 is 10000.
    # Octave +1; no sparse note edits, percussion shift or saved slots.
    mix = struct.pack("<HBHHHb", 0, 0, 0, 1, 10000, 1)
    payload = (b"PNPROJ02MIDI" + struct.pack("<4I", 1, len(name), len(MIDI), 0)
               + sha256(MIDI).digest() + name + MIDI + mix)
    return payload + sha256(payload).digest()


FILES = {
    "midi-import-settings-saved.v1": settings_bytes(False, 1),
    "midi-import-settings-second.v1": settings_bytes(False, 2),
    "midi-import-settings-desktop.v1": DESKTOP,
    "midi-import-settings-legacy.v1": legacy_bytes(),
    "midi-import-settings-changed-legacy.v1": legacy_bytes(True, -2),
    "midi-import-settings-competing.v1": settings_bytes(False, -1),
    "midi-import-settings-corrupt.v1": b"future MIDI import schema",
    "midi-import-settings-source.mid": MIDI,
    "midi-import-settings-overflow.mid": OVERFLOW,
    "midi-import-settings-arrangement.pianino": project_bytes(),
}


def checked(root, row, maximum):
    name = row.get("file")
    require(isinstance(name, str) and Path(name).name == name and name not in (".", ".."), "invalid MIDI-import evidence path")
    path = root / name
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= maximum, f"missing MIDI-import file: {name}")
    data = path.read_bytes()
    require(sha256(data).hexdigest() == row.get("sha256"), f"MIDI-import hash differs: {name}")
    return data


def verify(path, exe, commit):
    path = Path(path)
    receipt = path if path.name == "midi-import-settings-check.json" else path / "midi-import-settings-check.json"
    require(receipt.is_file() and receipt.stat().st_size <= 256 * 1024, "MIDI-import receipt missing or large")
    report = json.loads(receipt.read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and re.fullmatch(r"[0-9a-f]{40}", commit), "MIDI-import source identity differs")
    require(report.get("exe_sha256") == sha256(Path(exe).read_bytes()).hexdigest(), "MIDI-import EXE differs")
    main = json.loads((receipt.parent / "window-check.json").read_bytes())
    require(all(report.get(key) == main.get(key) for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256")), "MIDI-import package differs")
    require(report.get("passed") is True and report.get("clean_exits") == 3, "MIDI-import scenario incomplete")
    require(all(report.get(key) is False for key in ("physical_input", "physical_sound", "physical_game", "production_acceptance", "full_legacy_adapter_parity")), "MIDI-import claim exceeds observed scope")
    count = 0
    for field, expected, keys in (("observations", EXPECTED, range(1, 12)), ("main_observations", MAIN_EXPECTED, MAIN_KEYS)):
        rows = report.get(field)
        require(isinstance(rows, list) and len(rows) == len(expected), f"MIDI-import {field} incomplete")
        for row, (step, values) in zip(rows, expected):
            require(row.get("step") == step and row.get("frame") == 0 and row.get("audition") == 0, f"unexpected MIDI-import state: {step}")
            observed = row.get("values", {})
            require(set(observed) == {str(key) for key in keys} and all(type(value) is int for value in observed.values()), "MIDI-import metric shape differs")
            for key, value in values.items():
                require(observed[str(key)] == value, f"MIDI-import metric {step}/{key} differs")
                count += 1
            if field == "main_observations":
                require(row.get("source_sha256") == sha256(MIDI).hexdigest(), "MIDI-import changed the live source")
                continue
            require(observed["1"] == 1 and observed["11"] == 96, "MIDI-import native panel identity differs")
            labels = row.get("labels", {})
            require(set(labels) == {str(key) for key in range(1011, 1017)} and all(isinstance(v, str) and 0 < len(v) <= 4096 for v in labels.values()), "MIDI-import labels missing")
            mode = "Недоступно" if not observed["2"] else ("Автоматически" if observed["5"] else "Вручную")
            octave = "Недоступно" if not observed["2"] else ("−3 октавы", "−2 октавы", "−1 октава", "Без переноса", "+1 октава", "+2 октавы", "+3 октавы")[observed["6"] + 3]
            require(labels["1011"] == mode and labels["1012"] == octave, "MIDI-import current values are not visible")
            hint = {"legacy_review":"Отмена", "legacy_draft":"черновик", "save_refused":"midi-import-settings.v1.writing", "saved":"только при новом импорте MIDI", "source_changed":"Прежние настройки изменились", "corrupt_settings_visible":"повреждён", "cas_refused":"Профиль или параметры уже изменились", "reset_draft":"сброшен"}.get(step)
            require(hint is None or hint in labels["1015"], f"MIDI-import status differs: {step}")
            if step == "legacy_review":
                require(labels["1013"] == "Вручную" and labels["1014"] == "+1 октава" and "3.18.4.0" in labels["1016"] and "резервная копия" in labels["1016"], "MIDI-import legacy values/source are not visible")
    for key in ("desktop_unchanged", "legacy_cancel_unchanged", "source_changed_refused", "cas_preserved_competing", "restart_pid_changed", "source_midi_unchanged", "saved_arrangement_preserved", "pending_defaults_captured", "reset_cancel_unchanged", "profile_isolation"):
        require(report.get(key) is True, f"MIDI-import evidence missing: {key}")
    sources = report.get("source_files", [])
    require([row.get("file") for row in sources] == list(SOURCE_FILES), "MIDI-import source manifest differs")
    for row in sources:
        source = ROOT / row["file"]
        require(source.is_file() and not source.is_symlink() and sha256(source.read_bytes()).hexdigest() == row.get("sha256"), f"MIDI-import source differs: {row['file']}")
    processes = report.get("processes", [])
    require(isinstance(processes, list) and len(processes) == 3 and len(set(processes)) == 3
            and all(type(pid) is int and pid > 0 for pid in processes), "MIDI-import owned processes differ")
    pointers = pointer_contract(report.get("pointers"), processes, receipt.parent)
    captures = report.get("captures", [])
    require([row.get("file") for row in captures] == list(FRAMES), "MIDI-import capture inventory differs")
    for row in captures:
        data = checked(receipt.parent, row, 4 * 1024 * 1024)
        width, height, rgb = png_pixels(data, frame_size=FRAMES[row["file"]])
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        require(row.get("width") == width and row.get("height") == height and row.get("colors") == len(colors) and len(colors) >= 16, "MIDI-import capture differs")
        geometry = row.get("geometry", {})
        require(geometry.get("client") == [width, height] and geometry.get("dpi") == 96, "MIDI-import geometry differs")
        if width == 680:
            require(row.get("capture_flags") in (1, 3) and geometry.get("controls") == 22
                    and geometry.get("overlaps") == 0 and geometry.get("labels_fitted") == 22,
                    "MIDI-import native controls differ")
        else:
            require(row.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes"
                    and row.get("matched_pixels") == width * height and row.get("same_owner_capture") is True
                    and row.get("foreground") is True and row.get("visible") is True
                    and type(row.get("owner_pid")) is int and row["owner_pid"] == processes[1]
                    and row.get("theme") == "neon" and colors[(8, 9, 20)] > 1000,
                    "MIDI-import Studio capture origin, owner or palette differs")
            raster = {}
            for label in ("direct", "submitted"):
                part = row.get(label, {})
                require(part.get("file") == str(Path(row["file"]).with_suffix(f".{label}.bgra"))
                        and part.get("bytes") == width * height * 4, "MIDI-import raw capture inventory differs")
                raster[label] = checked(receipt.parent, part, width * height * 4)
            raw = raster["direct"]
            require(len(raw) == width * height * 4 and raw == raster["submitted"],
                    "MIDI-import native destination differs from submitted bytes")
            actual = bytearray(width * height * 3)
            actual[0::3], actual[1::3], actual[2::3] = raw[2::4], raw[1::4], raw[0::4]
            require(rgb == actual, "MIDI-import PNG differs from the actual native destination")
    files = report.get("files", [])
    require([row.get("file") for row in files] == list(FILES), "MIDI-import file inventory differs")
    for row in files:
        require(checked(receipt.parent, row, 16_384) == FILES[row["file"]], f"MIDI-import retained bytes differ: {row['file']}")
    return dict(schema=SCHEMA, commit=commit, exe_sha256=report["exe_sha256"], observations=len(EXPECTED), main_observations=len(MAIN_EXPECTED), checked_values=count, captures=len(FRAMES), files=len(FILES), pointers=pointers, clean_exits=3, passed=True, receipt_sha256=sha256(receipt.read_bytes()).hexdigest())
