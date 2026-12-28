"""Portable verification of explicit preparation preferences and their UI proof."""
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import re
import struct

from browser_receipt import png_pixels, require
from studio_action_point import bound_point

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.preparation-settings.native.v1"
SOURCE_FILES = (
    "rust/crates/neon/src/win/native_checkboxes.rs",
    "rust/crates/neon/src/lib.rs", "rust/crates/neon/src/main.rs",
    "rust/crates/neon/src/win.rs", "rust/crates/neon/src/legacy_settings.rs",
    "rust/crates/neon/src/bin/profile/settings_review.rs",
    "rust/crates/neon/src/desktop_settings.rs", "rust/crates/neon/src/desktop_settings/disk.rs",
    "rust/crates/neon/src/preparation_settings.rs", "rust/crates/neon/src/preparation_settings/tests.rs",
    "rust/crates/neon/src/shortcuts.rs", "rust/crates/neon/src/canvas/shortcuts.rs",
    "rust/crates/neon/src/win/shortcuts.rs", "rust/crates/neon/src/win/game.rs",
    "rust/crates/neon/src/win/preparation_settings.rs",
    "rust/crates/neon/src/win/preparation_settings/theme.rs",
    "rust/baseline/tools/preparation_settings_window.py",
    "rust/baseline/tools/preparation_settings_receipt.py",
    "rust/baseline/tools/test_preparation_settings_receipt.py",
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
FRAMES = ("preparation-settings-review.png", "preparation-settings-saved.png",
          "preparation-settings-source-changed.png", "preparation-settings-corrupt.png")
POINTER_SEQUENCE = (
    (1, "shortcuts"), (1, "preparation"), (1, "preparation"), (1, "preparation"),
    (2, "shortcuts"), (2, "preparation"), (2, "preparation"),
    (3, "shortcuts"), (3, "preparation"), (3, "preparation"),
    (3, "shortcuts"), (3, "preparation"),
)
POINTER_POINTS = {"shortcuts": "studio.controls", "preparation": [415, 313]}


def pointer_contract(rows, root=None):
    """Each owned action enters the outer queue once, never a sent-message retry."""
    require(isinstance(rows, list) and len(rows) == len(POINTER_SEQUENCE),
            "preparation pointer sequence incomplete or repeated")
    owners = {}
    for ordinal, (row, (launch, action)) in enumerate(zip(rows, POINTER_SEQUENCE), 1):
        require(isinstance(row, dict) and row.get("ordinal") == ordinal
                and row.get("launch") == launch and row.get("action") == action,
                "preparation pointer order differs")
        require(all(type(row.get(key)) is int for key in ("ordinal", "launch", "pid", "hwnd", "dpi", "frame", "audition"))
                and row["pid"] > 0 and row["hwnd"] > 0
                and row.get("class") == "Pianino.Neon.Preview.M1"
                and row.get("client") == [880, 520] and row["dpi"] == 96
                and row.get("visible") is True and row.get("enabled") is True
                and row["frame"] == row["audition"] == 0,
                "preparation pointer owner or geometry differs")
        owner = (row["pid"], row["hwnd"])
        require(owners.setdefault(launch, owner) == owner, "preparation pointer changed owner within a launch")
        expected = (bound_point(row, root, SCHEMA, POINTER_POINTS[action])
                    if action == "shortcuts" else POINTER_POINTS[action])
        require(row.get("point") == expected
                and all(type(value) is int for value in row["point"])
                and row.get("dispatch") == "PostMessageW" and row.get("physical") is False,
                "preparation pointer dispatch differs")
        x, y = expected
        point = x | y << 16
        messages = row.get("messages")
        require(isinstance(messages, list) and len(messages) == 3,
                "preparation pointer pair missing or repeated")
        for observed, (message, flag) in zip(messages, ((0x200, 0), (0x201, 1), (0x202, 0))):
            require(isinstance(observed, dict)
                    and all(type(observed.get(key)) is int for key in ("message", "wp", "lp"))
                    and observed == dict(message=message, wp=flag, lp=point, queued=True)
                    and observed.get("queued") is True,
                    "preparation pointer message was not queued exactly once")
    require(owners[1][0] != owners[2][0], "preparation restart reused its process")
    return len(rows)


EXPECTED = (
    ("legacy_review", {2:1, 3:0, 4:0, 5:0, 6:0, 7:1, 8:0, 9:0, 10:0}),
    ("legacy_draft", {3:1, 4:1, 5:0, 6:0, 8:1, 9:0, 10:0}),
    ("cancel_reopened", {3:0, 4:0, 5:0, 6:0, 8:0, 9:0, 10:0}),
    ("save_refused", {3:1, 4:1, 5:0, 6:0, 8:1, 9:0, 10:1}),
    ("saved", {3:1, 4:1, 5:1, 6:1, 8:0, 9:1, 10:0}),
    ("source_review", {3:1, 4:1, 5:1, 6:1, 7:1, 8:0, 9:0, 10:0}),
    ("source_draft", {3:1, 4:1, 5:1, 6:1, 8:1, 9:0, 10:0}),
    ("source_changed", {3:1, 4:1, 5:1, 6:1, 8:1, 9:0, 10:1}),
    ("same_profile_restart", {3:1, 4:1, 5:1, 6:1, 7:1, 8:0, 9:0, 10:0}),
    ("cas_draft", {3:0, 4:1, 5:1, 6:1, 8:0, 9:0, 10:0}),
    ("cas_refused", {3:0, 4:1, 5:1, 6:1, 8:0, 9:0, 10:1}),
    ("restored_explicit", {3:1, 4:1, 5:1, 6:1, 8:0, 9:1, 10:0}),
    ("separate_profile_defaults", {2:1, 3:0, 4:0, 5:0, 6:0, 7:0, 8:0, 9:0, 10:0}),
    ("corrupt_settings_visible", {2:0, 3:-1, 4:-1, 5:-1, 6:-1, 7:0, 8:0, 9:0, 10:1}),
    ("corrupt_legacy_visible", {2:1, 3:0, 4:0, 5:0, 6:0, 7:0, 8:0, 9:0, 10:1}),
)
MAIN_EXPECTED = (
    ("ready_before_settings", {100:0, 106:1, 108:0, 114:0, 115:0, 150:0}),
    ("ready_after_settings", {100:0, 106:1, 108:0, 114:0, 115:0, 150:0}),
    ("ready_reopened", {100:1, 101:1, 106:1, 114:0, 115:0, 150:0}),
    ("future_after_reset", {100:1, 101:1, 106:0, 114:1, 115:1, 150:1}),
    ("restart_before_preparation", {100:0, 106:0, 108:0, 114:0, 115:0, 150:-1}),
    ("restart_preparation", {100:1, 101:1, 106:0, 114:1, 115:1, 150:1}),
    ("separate_profile", {100:0, 106:0, 108:0, 114:0, 115:0, 150:-1}),
    ("corrupt_preparation_refused", {100:1, 101:0, 106:0, 109:1, 150:-1}),
)
FIELDS = (
    "SettingsMigrationVersion", "GetSongBpmApiKey", "SpeedMultiplier", "SingleKeyHoldMs",
    "ChordInternalDelayMs", "MaxNotesPerBurst", "BurstGapMs", "HasRunBefore", "StartHotkey",
    "StopHotkey", "PauseHotkey", "PauseHotkeyMigrationVersion31710", "LoopEnabled",
    "CustomizedPauseCharacters", "LastSongTitle", "LastSongSource", "LastSongSourceKind",
    "CurrentPlaylistEntryPath", "AutoMidiOctave", "MidiOctaveOffset", "ApplyTempoToCustomization",
    "DraftNotation", "OutputChoice", "LastExternalOutputRoute", "MidiOutputDeviceName",
    "AutoTuneKeyboard", "KeyboardMode", "TempoChangesExplicitlyAllowed",
)


def legacy_bytes(reliable=True, allow_slower=True):
    values = {"KeyboardMode": "review:" + ("ReliableInput" if reliable else "PreserveTempo"),
              "TempoChangesExplicitlyAllowed": "review:" + ("true" if allow_slower else "false")}
    rows = ["PIANINO-SETTINGS-REVIEW-1", "scope=shortcuts-and-empty-queue-options",
            "release=3.18.4.0", "backup=1", "unknown=0", "playback=absent"]
    rows += [key + "=" + values.get(key, "absent") for key in FIELDS]
    rows += ["active-jobs=excluded", "remaining-profile-data=deferred"]
    return ("\n".join(rows) + "\n").encode()


def settings_bytes(reliable, allow_slower):
    return b"PNPREP1\0" + bytes([int(reliable), int(allow_slower)])


DESKTOP = b"PNDESK1\0" + bytes([55, 45, 100, 245, 1, 55]) + struct.pack("<H", 9) + b"fixture-a"
FILES = {
    "preparation-settings-saved.v1": settings_bytes(True, True),
    "preparation-settings-desktop.v1": DESKTOP,
    "preparation-settings-legacy.v1": legacy_bytes(),
    "preparation-settings-changed-legacy.v1": legacy_bytes(False, False),
    "preparation-settings-competing.v1": settings_bytes(False, False),
    "preparation-settings-corrupt.v1": b"future preparation schema",
    "preparation-settings-corrupt-legacy.v1": b"PIANINO-SETTINGS-REVIEW-2\n",
}


def checked(root, row, maximum):
    name = row.get("file")
    require(isinstance(name, str) and Path(name).name == name and name not in (".", ".."), "invalid preparation evidence path")
    path = root / name
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= maximum, f"missing preparation file: {name}")
    data = path.read_bytes()
    require(sha256(data).hexdigest() == row.get("sha256"), f"preparation evidence hash differs: {name}")
    return data


def verify(path, exe, commit):
    path = Path(path)
    receipt = path if path.name == "preparation-settings-check.json" else path / "preparation-settings-check.json"
    require(receipt.is_file() and receipt.stat().st_size <= 256 * 1024, "preparation receipt missing or large")
    report = json.loads(receipt.read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and re.fullmatch(r"[0-9a-f]{40}", commit), "preparation source identity differs")
    require(report.get("exe_sha256") == sha256(Path(exe).read_bytes()).hexdigest(), "preparation EXE differs")
    main = json.loads((receipt.parent / "window-check.json").read_bytes())
    require(all(report.get(key) == main.get(key) for key in
                ("commit", "exe_sha256", "bank_sha256", "midi_sha256")), "preparation main proof identity differs")
    require(report.get("passed") is True and report.get("clean_exits") == 3, "preparation scenario incomplete")
    pointer_count = pointer_contract(report.get("pointers"), receipt.parent)
    require(all(report.get(key) is False for key in ("physical_input", "physical_sound", "physical_game", "production_acceptance")), "preparation claim exceeds scope")
    count = 0
    for field, expected, keys in (("observations", EXPECTED, range(1, 12)),
                                  ("main_observations", MAIN_EXPECTED, (100,101,106,108,109,111,114,115,150))):
        rows = report.get(field)
        require(isinstance(rows, list) and len(rows) == len(expected), f"preparation {field} incomplete")
        for row, (step, values) in zip(rows, expected):
            require(row.get("step") == step and row.get("frame") == 0 and row.get("audition") == 0, f"unexpected preparation state: {step}")
            observed = row.get("values", {})
            require(set(observed) == {str(key) for key in keys} and all(type(value) is int for value in observed.values()), "preparation metric shape differs")
            for key, value in values.items():
                require(observed[str(key)] == value, f"preparation metric {step}/{key} differs")
                count += 1
            if field == "observations":
                require(observed["1"] == 1 and observed["11"] == 96, "preparation native panel identity differs")
                labels = row.get("labels", {})
                require(set(labels) == {str(key) for key in range(1011, 1017)}
                        and all(isinstance(value, str) and 0 < len(value) <= 4096 for value in labels.values()),
                        "preparation visible labels missing")
                mode = {-1:"Недоступно", 0:"Сохранить темп", 1:"Надёжный ввод"}
                tempo = {-1:"Недоступно", 0:"Только исходный темп", 1:"Можно предложить замедление"}
                require(labels["1011"] == mode[observed["5"]] and labels["1012"] == tempo[observed["6"]],
                        "preparation current values are not visible")
                hint = {
                    "legacy_review":"Отмена", "legacy_draft":"черновик", "save_refused":"preparation-settings.v1.writing",
                    "saved":"только при новой подготовке", "source_changed":"Прежние настройки изменились",
                    "cas_refused":"Профиль или параметры уже изменились", "corrupt_settings_visible":"повреждён",
                    "corrupt_legacy_visible":"Журнал прежних настроек",
                }.get(step)
                require(hint is None or hint in labels["1015"], f"preparation visible status differs: {step}")
                if step == "legacy_review":
                    require(labels["1013"] == "Надёжный ввод" and labels["1014"] == "Можно предложить замедление"
                            and "3.18.4.0" in labels["1016"] and "резервная копия" in labels["1016"],
                            "legacy values or their source are not shown")
    main_rows = report["main_observations"]
    require(main_rows[0]["values"]["111"] == main_rows[1]["values"]["111"]
            and main_rows[0]["values"]["111"] > 0, "saving preferences changed the ready party")
    require(report.get("desktop_unchanged") is True and report.get("legacy_cancel_unchanged") is True
            and report.get("cas_preserved_competing") is True and report.get("restart_pid_changed") is True
            and report.get("source_midi_unchanged") is True,
            "preparation preservation or restart incomplete")
    sources = report.get("source_files", [])
    require([row.get("file") for row in sources] == list(SOURCE_FILES), "preparation source manifest differs")
    for row in sources:
        source = ROOT / row["file"]
        require(source.is_file() and not source.is_symlink() and sha256(source.read_bytes()).hexdigest() == row.get("sha256"), f"preparation source differs: {row['file']}")
    captures = report.get("captures", [])
    require([row.get("file") for row in captures] == list(FRAMES), "preparation capture inventory differs")
    for row in captures:
        data = checked(receipt.parent, row, 4 * 1024 * 1024)
        width, height, rgb = png_pixels(data, frame_size=(680, 430))
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        geometry = row.get("geometry", {})
        require(row.get("width") == width and row.get("height") == height and row.get("colors") == len(colors)
                and len(colors) >= 16 and row.get("capture_flags") in (1, 3)
                and geometry.get("client") == [680, 430] and geometry.get("dpi") == 96
                and geometry.get("controls") == 19 and geometry.get("overlaps") == 0
                and geometry.get("labels_fitted") == 19, "preparation image or controls differ")
    files = report.get("files", [])
    require([row.get("file") for row in files] == list(FILES), "preparation file inventory differs")
    for row in files:
        require(checked(receipt.parent, row, 16_384) == FILES[row["file"]], f"retained preparation bytes differ: {row['file']}")
    return dict(schema=SCHEMA, commit=commit, exe_sha256=report["exe_sha256"],
                observations=len(EXPECTED), main_observations=len(MAIN_EXPECTED), checked_values=count,
                captures=len(FRAMES), files=len(FILES), pointers=pointer_count, clean_exits=3, passed=True,
                receipt_sha256=sha256(receipt.read_bytes()).hexdigest())
