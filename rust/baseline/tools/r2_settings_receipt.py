"""Independent retained-byte checks for the real R2 Settings entry paths."""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import subprocess

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from browser_receipt import png_pixels
from r2_personal_assist_receipt import (FLAGS, PANEL_CLASS, ROOT, canonical_preferences, checked_binary, native_tree, prepared_start,
    source_binding as assist_sources, source_tree, skill_bytes, preferences, preview)
from r2_personal_assist_inputs import (CI_BANK_FIXTURE, BANK_SHA256, CORRUPT_MIDI, fixture_bytes, variant_bytes)

SCHEMA = "pianino.r2-settings.native.v1"
GENERAL = ("sound", "shortcuts", "appearance", "execution", "data", "updates", "notifications")
EXECUTION = ("preparation", "midi-import", "keyboard-timing", "playback", "back")
DRAWER = ("studio", "learning", "midi_catalog", "note_catalog", "import", "recognition", "settings", "help")
PANELS = {
    "home-updates": ("Pianino.Neon.Updates", True),
    "home-notifications": ("Pianino.Neon.Notifications.Settings", False),
    "home-preparation": ("Pianino.Neon.Preparation.Settings", False),
    "home-midi-import": ("Pianino.Neon.Midi.Import.Settings", False),
    "home-keyboard-timing": ("Pianino.Neon.Keyboard.Timing.Settings", False),
    "home-playback": ("Pianino.Neon.Playback.Settings", True),
    "assist-keyboard-timing": ("Pianino.Neon.Keyboard.Timing.Settings", False),
}
PROFILE_DIRECTORY = Path("work/profile/Local/PianinoStudio/NeonPreview")
PROFILES = {
    "PIANINO_PREPARATION_PROFILE": "preparation-settings.v1",
    "PIANINO_MIDI_IMPORT_PROFILE": "midi-import-settings.v1",
    "PIANINO_KEYBOARD_TIMING_PROFILE": "keyboard-timing-settings.v1",
    "PIANINO_PLAYBACK_PROFILE": "playback-settings.v1",
    "PIANINO_UPDATES_PROFILE": "update-settings.v1",
}
# Message, saved-count key, error key and controls available in a valid editor.
EDITORS = {
    "preparation": (0x8179, 9, 10, (1001, 1004, 1005)),
    "midi-import": (0x817b, 9, 10, (1001, 1004, 1005)),
    "keyboard-timing": (0x817c, 15, 16, (1001, 1011, 1012)),
    "playback": (0x817d, 8, 9, (1001, 1004, 1005)),
    "updates": (0x8181, 6, 8, (1001, 1004)),
}
CAPTURES = {
    "settings-home-880x520.png": ("home-settings", (880, 520)),
    "settings-execution-880x520.png": ("home-execution", (880, 520)),
    "settings-studio-1366x768.png": ("loaded-settings-wide", (1366, 768)),
    "settings-assist-880x520.png": ("assist-settings", (880, 520)),
    "settings-navigation-draft-1366x768.png": ("navigation-draft-compact", (1366, 768)),
    "settings-navigation-compact-1366x768.png": ("navigation-saved-studio", (1366, 768)),
}
RETAINED = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
            "source-after.mid", "skill-after.json", "assist-before.bin", "assist-after.bin",
            "navigation-saved.bin", "navigation-restarted.bin", "navigation-after.bin")
APPEARANCE_NAME = "appearance-settings.v1"
COMPACT_APPEARANCE = b"PNAPPR2\0" + bytes((125, 1))
NAVIGATION_EDITORS = {
    "navigation-draft-original": (100, False, 100, False),
    "navigation-draft-compact": (125, True, 100, False),
    "navigation-save-original": (100, False, 100, False),
    "navigation-save-draft": (125, True, 100, False),
    "close-settings-appearance": (125, True, 125, True),
    "close-settings-draft": (100, False, 125, True),
}
APPEARANCE_CHECKS = (
    ("navigation-labelled", False), ("navigation-draft-compact", False),
    ("navigation-cancelled-settings", False), ("navigation-saved-settings", True),
    ("close-settings-compact-wide", True), ("close-settings-draft", True),
    ("close-settings-page", True), ("after-settings", True),
)
NAVIGATION_ACTIONS = (
    ("navigation-open-settings", "navigation.settings"),
    ("navigation-open-draft", "settings.appearance"),
    ("navigation-draft-choice", "appearance.navigation.compact"),
    ("navigation-draft-scale", "appearance.scale.125"),
    ("navigation-draft-cancel", "appearance.cancel"),
    ("navigation-cancel-return", "navigation.studio"),
    ("navigation-save-settings", "navigation.settings"),
    ("navigation-save-editor", "settings.appearance"),
    ("navigation-save-choice", "appearance.navigation.compact"),
    ("navigation-save-scale", "appearance.scale.125"),
    ("navigation-save", "appearance.save"),
    ("navigation-save-return-navigation-menu", "navigation.menu"),
    ("navigation-save-return", "navigation.studio"),
    ("close-settings-open-navigation-menu", "navigation.menu"),
    ("close-settings-open", "navigation.settings"),
    ("close-settings-open-appearance", "settings.appearance"),
    ("close-settings-draft-labelled", "appearance.navigation.labelled"),
    ("close-settings-draft-normal", "appearance.scale.100"),
    ("close-settings-cancel-draft", "appearance.cancel"),
)
EXTRA_SOURCES = tuple("rust/baseline/tools/" + name for name in
    ("r2_settings_window.py", "r2_settings_receipt.py", "test_r2_settings_receipt.py")) + tuple(
    "rust/crates/neon/src/" + name for name in (
        "win/accessibility/sound.rs", "win/data.rs", "win/data/interaction.rs",
        "win/updates.rs", "win/updates/lifetime_tests.rs", "win/recognition.rs", "win/recognition/lifetime_tests.rs",
        "win/preparation_settings.rs", "win/midi_import_settings.rs",
        "win/keyboard_timing_settings.rs", "win/playback_settings.rs",
        "win/notifications/native.rs", "win/notice_bridge.rs", "appearance_settings.rs",
        "canvas/accessibility.rs", "canvas/shortcuts.rs", "canvas/text_scale.rs",
        "canvas/quick_music.rs", "win/appearance.rs", "win/accessibility/text_scale.rs",
        "appearance_settings/tests.rs"))


def digest(raw):
    return sha256(raw).hexdigest()


def source_binding(commit):
    rows = assist_sources(commit)
    known = {row["file"] for row in rows}
    for name in EXTRA_SOURCES:
        if name in known:
            continue
        raw = (ROOT / name).read_bytes()
        pinned = subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT)
        require(raw == pinned, "uncommitted Settings proof source: " + name)
        rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    return rows


def settings(nodes, *, home=False, execution=False):
    expected = EXECUTION if execution else GENERAL
    actual = {name for name in nodes if name.startswith("settings.")}
    require(actual == {"settings." + name for name in expected}, "Settings category inventory")
    for name in expected:
        row = nodes["settings." + name]
        require(row.get("control_type") == 50000 and 10000 in row.get("patterns", [])
                and row.get("offscreen") is False
                and row.get("enabled") is (not (home and name == "sound")), "Settings category availability: " + name)
    require("screen.status" in nodes and nodes["screen.status"]["name"], "Settings explanation missing")
    if home and not execution:
        require("композици" in nodes["settings.sound"].get("help", "").casefold()
                and "композици" in nodes["screen.status"]["name"].casefold(), "Home sound refusal explanation")
    require(not any(name.startswith(("studio.play", "studio.pause", "studio.stop", "studio.mode.", "piano."))
                    for name in nodes), "hidden Studio playback remains in Settings")


def settings_drawer(nodes, *, focused=None):
    """A visible compact drawer replaces the retained Settings interaction tree."""
    expected = {"navigation." + name for name in (*DRAWER, "menu")}
    require({name for name in nodes if name.startswith("navigation.")} == expected,
            "Settings drawer destination inventory")
    for name in expected:
        row = nodes[name]
        require(row.get("control_type") == 50000 and 10000 in row.get("patterns", [])
                and row.get("enabled") is True and row.get("offscreen") is False,
                "Settings drawer unavailable destination: " + name)
    require(nodes["navigation.settings"].get("selected") is True,
            "Settings drawer lost its retained section")
    require(not any(name.startswith(("settings.", "import.", "studio.", "piano.", "appearance.")) for name in nodes),
            "Settings drawer exposes covered body controls")
    if focused is not None:
        require(nodes.get(focused, {}).get("focused") is True,
                "Settings drawer keyboard focus left the visible navigation")


def settings_surface(nodes, *, wide):
    settings(nodes, home=True)
    expected = {"navigation." + name for name in DRAWER} if wide else {"navigation.menu"}
    require({name for name in nodes if name.startswith("navigation.")} == expected,
            "Settings resize retained an invisible drawer or navigation target")


def navigation_surface(nodes, *, compact, library=False):
    expected = {"navigation.menu"} if compact else {"navigation." + name for name in DRAWER}
    require({name for name in nodes if name.startswith("navigation.")} == expected,
            "Saved navigation choice does not match the actual visible rail/menu")
    for name in expected:
        row = nodes[name]
        require(row.get("enabled") is True and row.get("offscreen") is False
                and 10000 in row.get("patterns", []), "Navigation entry is not operable: " + name)
    if library:
        for name in ("studio.compact", "studio.compact.song.43", "studio.compact.more"):
            row = nodes.get(name, {})
            require(row.get("enabled") is True and row.get("offscreen") is False,
                    "Wide compact navigation hid the right composition list: " + name)
        root, sidebar = nodes["pianino.studio"]["bounds"], nodes["studio.compact"]["bounds"]
        require(sidebar[0] >= root[0] + root[2] / 2 and sidebar[2] > 0 and sidebar[3] > 0,
                "Wide composition list is not at the right of the Studio")


def navigation_editor(nodes, scale, compact, applied_scale, applied_compact):
    navigation_surface(nodes, compact=applied_compact)
    require(nodes.get("appearance.scales", {}).get("selection") == ["appearance.scale." + str(scale)]
            and nodes.get("appearance.navigation", {}).get("selection") ==
            ["appearance.navigation." + ("compact" if compact else "labelled")],
            "Appearance selection groups do not identify the selected draft")
    for value in (100, 110, 125):
        row = nodes.get("appearance.scale." + str(value), {})
        require(row.get("selected") is (value == scale) and row.get("enabled") is True
                and row.get("offscreen") is False and 10000 in row.get("patterns", []),
                "Appearance text-scale draft is missing or not selected")
    for name, selected in (("labelled", not compact), ("compact", compact)):
        row = nodes.get("appearance.navigation." + name, {})
        require(row.get("selected") is selected and row.get("enabled") is True
                and row.get("offscreen") is False and 10000 in row.get("patterns", [])
                and row.get("parent") == "appearance.navigation",
                "Appearance navigation choice is missing or not selected")
    for ident in ("appearance.cancel", "appearance.save"):
        row = nodes.get(ident, {})
        require(row.get("enabled") is True and row.get("offscreen") is False
                and 10000 in row.get("patterns", []), "Appearance has no explicit Save/Cancel")
    return {"31": applied_scale, "34": scale, "35": 1,
            "37": int(applied_compact), "38": int(compact)}


def appearance_file(root, *, saved):
    path = Path(root) / PROFILE_DIRECTORY / APPEARANCE_NAME
    require(not list(path.parent.glob(APPEARANCE_NAME + ".*")),
            "Appearance left a staging file")
    require(path.exists() is saved, "Appearance was published before explicit Save or lost afterward")
    raw = path.read_bytes() if saved else None
    require(raw is None or raw == COMPACT_APPEARANCE, "Appearance persisted a different navigation/text choice")
    return dict(exists=saved, bytes=len(raw) if raw is not None else 0,
                sha256=digest(raw) if raw is not None else None, staging_absent=True)


def navigation_actions(commands, observations):
    previous = 0
    for label, identity in NAVIGATION_ACTIONS:
        matches = [row for row in commands if row.get("label") == label]
        require(len(matches) == 1, "Navigation needs one exact explicit action: " + label)
        row = matches[0]
        request = row["request"]
        require(request == dict(op="invoke", id=identity)
                or (set(request) == {"op", "id", "text", "number"}
                    and request.get("op") == "invoke" and request.get("id") == identity
                    and request.get("text") == "" and type(request.get("number")) is int
                    and request["number"] == 0), "Navigation action payload differs: " + label)
        require(type(row["ordinal"]) is int and row["ordinal"] > previous,
                "Navigation Save/Cancel order differs")
        previous = row["ordinal"]
    by_label = {row["label"]: row for row in commands}
    first = by_label[NAVIGATION_ACTIONS[0][0]]["ordinal"]
    end = observations["close-settings-page"]["command"]
    require([row["label"] for row in commands if row["request"].get("op") == "invoke"
             and first <= row["ordinal"] < end] == [label for label, _ in NAVIGATION_ACTIONS],
            "Navigation sequence contains an unlisted action or extra Save")
    for action, before, after in (
        ("navigation-draft-cancel", "navigation-draft-compact", "navigation-cancelled-settings"),
        ("navigation-save", "navigation-save-draft", "navigation-saved-settings"),
        ("close-settings-cancel-draft", "close-settings-draft", "close-settings-page"),
    ):
        require(observations[before]["command"] < by_label[action]["ordinal"] < observations[after]["command"],
                "Appearance publication lacks its draft/action/result boundary")


def preserved(before, after):
    require(before["phase"] == after["phase"] == "Stopped", "Settings changed the stopped Assist phase")
    keys = ("0", "1", "2", "3", "5", "7", "8", "9", "11", "20", "29", "43", "70", "286", "404", "981")
    require(before["values"]["981"] == 1 and before["values"]["286"] == 43
            and before["values"]["404"] == 12250, "Settings had no measured Assist owner")
    require(all(before["values"][key] == after["values"][key] for key in keys),
            "Settings changed source, measured profile, choice or score")


def native_panel(row, owner, klass, modal):
    require(row["class"] == klass and row["pid"] == owner["pid"] and type(row["hwnd"]) is int
            and row["hwnd"] > 0 and row["hwnd"] != owner["hwnd"] and row["owner"] == owner["hwnd"]
            and row["parent_enabled"] is (not modal) and row["closed"] is True
            and row["parent_enabled_after"] is True and row["close_message"] == 0x10,
            "Settings native category ownership/close")


def editor_ready(row, category):
    message, saved, error, controls = EDITORS[category]
    editor = row.get("editor", {})
    require(editor.get("message") == message and editor.get("values") == {
        "1": 1, "2": 1, str(saved): 0, str(error): 0}, "Settings native editor unavailable/dirty")
    actual = editor.get("controls", [])
    require([control.get("id") for control in actual] == list(controls)
            and len({control.get("hwnd") for control in actual}) == len(controls),
            "Settings native editor controls missing")
    for control in actual:
        handle = control.get("hwnd")
        require(type(handle) is int and handle > 0 and handle != row["hwnd"]
                and control.get("pid") == row["pid"] and control.get("enabled") is True,
                "Settings native editor control unavailable/foreign")


def profiles_absent(root):
    directory = Path(root) / PROFILE_DIRECTORY
    require(directory.is_dir(), "Settings owned profile directory missing")
    require(all(not list(directory.glob(name + "*")) for name in PROFILES.values()),
            "Settings opening/cancellation wrote a profile or staging file")
    return list(PROFILES.values())


def verify(root, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and report.get("tree") == source_tree(commit) and report.get("execution_completed") is True
            and report.get("clean_exits") == 3 and report.get("cleanup_errors") == []
            and "failure" not in report and all(report.get(key) is False for key in FLAGS), "Settings execution/scope")
    require(report.get("source_files") == source_binding(commit), "Settings source identity")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    require(set(files) == set(RETAINED) and len(files) == len(report["files"]), "Settings retained inputs")
    require(files["source-after.mid"] == files["original.mid"] == fixture_bytes()
            and files["skill-after.json"] == files["skill-initial.json"] == skill_bytes()
            and files["variant.mid"] == variant_bytes() and files["corrupt.mid"] == CORRUPT_MIDI,
            "Settings changed its source/profile")
    require(files["assist-before.bin"] == files["assist-after.bin"]
            and canonical_preferences(files["assist-before.bin"], skill_bytes()) == dict(level=2, fixed=True, speed=100), "Settings changed Assist preferences")
    require(files["navigation-saved.bin"] == files["navigation-restarted.bin"] == files["navigation-after.bin"]
            == COMPACT_APPEARANCE, "Saved navigation/text choice did not survive restart/cancel")
    appearance_file(root, saved=True)
    inputs = parse_json(files["focused-inputs.json"])
    require(all(inputs.get(key) == report.get(key) for key in ("commit", "tree", "exe_sha256", "bank_sha256"))
            and inputs.get("bank_sha256") == BANK_SHA256 and inputs.get("ci_bank_fixture") == CI_BANK_FIXTURE,
            "Settings exact binary/input binding")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent / "bin", dict(file="piano.bin", sha256=BANK_SHA256, bytes=3984))
    processes = report.get("processes", [])
    require(len(processes) == 3 and [row["label"] for row in processes] == ["settings", "close-settings", "close-learning"]
            and len({row["pid"] for row in processes}) == 3
            and report.get("process_exits") == [dict(label=row["label"], pid=row["pid"], code=0) for row in processes],
            "Settings clean independent owner exits")
    process = processes[0]
    attempts = report.get("launch_attempts", [])
    require(len(attempts) == len(processes), "Settings launch attempt inventory")
    for attempt, owner in zip(attempts, processes):
        args = owner.get("args")
        require(isinstance(args, list) and len(args) == 6
                and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
                and PureWindowsPath(args[0]).name == "pianino-neon.exe"
                and all(attempt.get(key) == owner.get(key) for key in ("label", "pid", "args"))
                and attempt.get("ci_bank_fixture") == CI_BANK_FIXTURE,
                "Settings exact CI launch binding")
        profiles = attempt.get("settings_profiles", {})
        require(set(profiles) == set(PROFILES), "Settings profile environment missing")
        require(all(PureWindowsPath(profiles[key]).is_absolute()
                    and PureWindowsPath(profiles[key]).parts[-len(PROFILE_DIRECTORY.parts)-1:] ==
                    (*PROFILE_DIRECTORY.parts, name) for key, name in PROFILES.items()),
                    "Settings profile path escaped its owned fixture")
        require(profiles == attempts[0].get("settings_profiles"), "Settings profile changed across launches")
        for stream in ("stdout", "stderr"):
            name = owner["label"] + "-" + stream + ".log"
            require(attempt.get(stream) == name and (root/name).is_file()
                    and (root/name).stat().st_size <= 4*1024*1024, "Settings startup log missing or unbounded")
    require(report.get("settings_profile_checks") == [dict(step=step, absent=list(PROFILES.values()))
            for step in ("before-settings", "after-settings")], "Settings profile cancellation checks missing")
    profiles_absent(root)
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    commands = report["commands"]
    require(len(replies) == len(commands)+1 and replies[0] == report.get("client") == dict(
        ready=True, apartment="MTA", api="System.Windows.Automation") and report.get("client_exit") == 0,
        "Settings actual UIA transcript")
    snapshots, actions, labels = {}, {}, set()
    kind, bound_hwnd, bound_process = None, None, None
    for ordinal, (command, response, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        label, request = command["label"], command["request"]
        require(label not in labels and command["ordinal"] == ordinal and command["response_bytes"] == len(line)
                and command["response_sha256"] == digest(line), "Settings command identity")
        labels.add(label)
        op, result = request["op"], response.get("result")
        require(op in ("bind", "bind-native-settings", "snapshot", "invoke", "focus", "keep", "retained-invoke", "quit"), "Settings UIA operation")
        if op == "snapshot" and response.get("ok") is False:
            require(response.get("error") == "System.Windows.Automation.ElementNotAvailableException"
                    and response.get("hresult") == -2147220991, "Settings unrelated snapshot failure")
            continue
        if op == "retained-invoke":
            expected = {"hidden-play-refused": "hidden-play", "drawer-settings-refused": "hidden-settings",
                        "resize-menu-refused": "hidden-menu"}
            require(label in expected and request.get("key") == expected[label]
                    and response.get("ok") is False and response.get("error") in (
                        "System.Windows.Automation.ElementNotAvailableException", "System.Windows.Automation.ElementNotEnabledException"),
                    "Settings accepted retained covered control")
            continue
        require(response.get("ok") is True, "Settings native operation failed")
        if op in ("bind", "bind-native-settings"):
            owner = next((row for row in processes if row["pid"] == request.get("pid")), None)
            require(owner is not None and request.get("pid") == result.get("process_id") == owner["pid"]
                    and request.get("hwnd") == result.get("native_window_handle"), "Settings UIA owner")
            kind, bound_hwnd = ("studio" if op == "bind" else "panel"), request["hwnd"]
            require((kind == "studio" and bound_hwnd == owner["hwnd"] and result.get("automation_id") == "pianino.studio")
                    or (kind == "panel" and result.get("class_name") == PANEL_CLASS), "Settings unexpected UIA root")
            bound_process = owner
        elif op == "snapshot":
            require(kind is not None, "Settings snapshot without binding")
            snapshots[ordinal] = ((tree if kind == "studio" else native_tree)(result, bound_process["pid"]), kind, bound_hwnd, bound_process)
        elif op in ("invoke", "focus"):
            require(kind is not None and result is True, "Settings action without owned UIA binding")
            actions[label] = request["id"]
        elif op == "keep":
            expected = {"keep-loaded-play": ("studio.play", "hidden-play"),
                        "keep-settings-shortcuts": ("settings.shortcuts", "hidden-settings"),
                        "keep-drawer-menu": ("navigation.menu", "hidden-menu")}
            require(kind == "studio" and label in expected, "Settings unexpected retained control")
            identity, key = expected[label]
            require(request.get("id") == result.get("automation_id") == identity
                    and request.get("key") == key and result.get("process_id") == process["pid"],
                    "Settings retained wrong control")
    require(commands[-1]["request"] == dict(op="quit")
            and {"hidden-play-refused", "drawer-settings-refused", "resize-menu-refused"} <= labels,
            "Settings proof did not finish/refuse covered controls")
    observations = {row["step"]: row for row in report["observations"]}
    require(len(observations) == len(report["observations"]), "Settings duplicate observations")
    for row in observations.values():
        nodes, context, hwnd, owner = snapshots[row["command"]]
        require(row["pid"] == owner["pid"] and row["hwnd"] == owner["hwnd"] and row["kind"] == context
                and row["process"] == owner["label"] and (context != "panel" or row["panel_hwnd"] == hwnd), "Settings observation binding")
        geometry(nodes, row["size"] if context == "studio" else None)
        require(row["values"]["43"] == 0 and row["game_open"] == 0, "Settings started audition/game output")
        if row["step"] != "assist-playing":
            require(row["phase"] not in ("Playing", "CountIn"), "Settings unexpectedly started transport")
    navigation_actions(commands, observations)
    for step, choice in NAVIGATION_EDITORS.items():
        row = observations[step]
        require(row["size"] == [1366, 768]
                and row.get("appearance_metrics") == navigation_editor(snapshots[row["command"]][0], *choice),
                "Appearance draft/published choice mismatch: " + step)
    navigation_stages = (
        ("navigation-labelled", False, True, 100, [1366, 768]),
        ("navigation-cancelled-studio", False, True, 100, [1366, 768]),
        ("navigation-saved-settings", True, False, 125, [1366, 768]),
        ("navigation-saved-studio", True, True, 125, [1366, 768]),
        ("navigation-small", True, False, 125, [880, 520]),
        ("navigation-wide-restored", True, True, 125, [1366, 768]),
        ("close-settings-compact-wide", True, False, 125, [1366, 768]),
        ("close-settings-page", True, False, 125, [1366, 768]),
    )
    for step, compact, library, scale, size in navigation_stages:
        row = observations[step]
        navigation_surface(snapshots[row["command"]][0], compact=compact, library=library)
        require(row["size"] == size and row.get("appearance_metrics") ==
                {"31": scale, "34": 0, "35": 0, "37": int(compact), "38": -1},
                "Saved navigation/scale changed during resize or restart")
        if step.startswith("navigation-"):
            preserved(observations["assist-after-settings"], row)
    checks = report.get("appearance_checks", [])
    require(len(checks) == len(APPEARANCE_CHECKS), "Appearance publication checks missing")
    for check, (step, saved) in zip(checks, APPEARANCE_CHECKS):
        observed = observations[step] if step != "after-settings" else None
        expected = dict(step=step, command=observed["command"] if observed else len(commands)-1,
            process=observed["process"] if observed else "close-learning", pid=observed["pid"] if observed else None,
            exists=saved, bytes=len(COMPACT_APPEARANCE) if saved else 0,
            sha256=digest(COMPACT_APPEARANCE) if saved else None, staging_absent=True)
        require(check == expected, "Appearance publication was not tied to its exact observed boundary: " + step)
    general = ("home-settings", "home-shortcuts-returned", "home-appearance-returned", "home-data-returned",
               "home-updates-returned", "home-notifications-returned", "home-root-restored", "drawer-settings-restored",
               "outside-settings-restored", "outside-enter-keeps-settings", "settings-resize-wide",
               "settings-wide-restored", "settings-resize-compact")
    for step in general:
        row = observations[step]
        settings(snapshots[row["command"]][0], home=True)
        require(row["values"]["315"] == 1 and row["values"]["981"] == 0, "Settings Home created a source/take")
    for step, focused in (("settings-drawer", None), ("settings-drawer-tab", "navigation.midi_catalog"),
                          ("settings-outside-drawer", "navigation.midi_catalog"), ("settings-resize-drawer", "navigation.menu"),
                          ("appearance-drawer", None)):
        row = observations[step]
        settings_drawer(snapshots[row["command"]][0], focused=focused)
        require(row["values"]["315"] == 1 and row["values"]["981"] == 0,
                "Settings drawer created a source or Assist take")
    for step, wide in (("outside-settings-restored", False), ("outside-enter-keeps-settings", False),
                       ("settings-resize-wide", True), ("settings-resize-compact", False)):
        row = observations[step]
        settings_surface(snapshots[row["command"]][0], wide=wide)
        require(row["size"] == ([1366, 768] if wide else [880, 520]), "Settings drawer resize dimensions")
    wide = snapshots[observations["settings-resize-wide"]["command"]][0]
    x, y, width, height = wide["settings.shortcuts"]["bounds"]
    origin = wide["pianino.studio"]["bounds"]
    first_click = [int(x + width / 2 - origin[0]), int(y + height / 2 - origin[1])]
    require(report.get("owned_pointer") == [dict(step=step, pid=process["pid"], hwnd=process["hwnd"],
            size=size, point=point, messages=[0x200, 0x201, 0x202], physical=False)
            for step, size, point in (("settings-drawer-outside", [880, 520], [860, 510]),
                                     ("resize-first-click-shortcuts", [1366, 768], first_click))],
            "Settings drawer outside/first-wide-click evidence")
    for step in ("home-execution", "home-preparation-returned", "home-midi-import-returned",
                 "home-keyboard-timing-returned", "home-playback-returned", "assist-execution", "assist-keyboard-timing-returned"):
        row = observations[step]
        settings(snapshots[row["command"]][0], execution=True)
    for step in ("loaded-settings-wide", "hidden-play-unchanged", "hidden-keys-unchanged", "loaded-sound-returned",
                 "keyboard-settings-returned", "assist-settings", "assist-root-returned"):
        row = observations[step]
        settings(snapshots[row["command"]][0])
        require(row["values"]["286"] == 43 and row["values"]["70"] == 9, "Settings lost loaded composition")
    data = observations["home-data"]
    require(data.get("data_metrics") == [1, 0, 0, 0], "Settings Data entry started work")
    for step, identity in (("home-shortcuts", "controls.cancel"), ("home-appearance", "appearance.cancel"),
                          ("loaded-sound", "sound.cancel"), ("keyboard-appearance", "appearance.cancel"),
                          ("resize-shortcuts", "controls.cancel"), ("appearance-drawer-returned", "appearance.cancel")):
        require(identity in snapshots[observations[step]["command"]][0], "Settings category editor missing")
    focus = snapshots[observations["keyboard-tab"]["command"]][0]
    require(focus["settings.appearance"]["focused"] is True, "Settings Tab did not advance to Appearance")
    measured = observations["assist-preview"]
    preview(snapshots[measured["command"]][0], 2, 2, 3, True, True)
    require(measured["panel_metrics"]["9"] == measured["panel_metrics"]["10"] == 1,
            "Settings did not explicitly select a measured Assist profile")
    prepared_start(commands, observations, snapshots, "settings-assist")
    preserved(observations["assist-before-settings"], observations["assist-after-settings"])
    panels = {row["step"]: row for row in report.get("native_panels", [])}
    require(set(panels) == set(PANELS) and len(panels) == len(report["native_panels"]), "Settings native categories missing")
    for step, (klass, modal) in PANELS.items():
        row = panels[step]
        native_panel(row, process, klass, modal)
        category = step.split("-", 1)[1]
        if category in EDITORS:
            editor_ready(row, category)
        require(actions.get(step + "-open") == "settings." + step.split("-", 1)[1], "Settings native panel lacked explicit UIA entry")
    required_actions = {"home-open-settings": "navigation.settings", "home-open-execution": "settings.execution",
        "settings-drawer-open": "navigation.menu", "settings-drawer-focus": "navigation.learning",
        "outside-drawer-open": "navigation.menu", "outside-drawer-focus": "navigation.midi_catalog",
        "resize-drawer-open": "navigation.menu", "resize-drawer-focus": "navigation.menu",
        "appearance-drawer-open": "navigation.menu",
        "home-data-open": "settings.data", "loaded-open-settings": "navigation.settings",
        "loaded-return-studio": "navigation.studio", "assist-open-settings": "navigation.settings",
        "assist-open-execution": "settings.execution", "assist-return-root": "settings.back",
        "assist-return-studio": "navigation.studio", "keyboard-focus-shortcuts": "settings.shortcuts",
        "settings-assist-select-profile": "1009", "settings-assist-prepare": "1006", "settings-assist-start": "studio.play", "settings-assist-stop": "studio.stop",
        "close-settings-open": "navigation.settings", "close-learning-open": "navigation.learning"}
    required_actions.update(NAVIGATION_ACTIONS)
    require(all(actions.get(label) == ident for label, ident in required_actions.items()), "Settings required native action missing")
    keys = report.get("owned_keys", [])
    expected = [("settings-drawer-tab", 9), ("settings-drawer-escape", 27),
                ("outside-hidden-enter", 13), ("resize-shortcuts-escape", 27),
                ("appearance-drawer-escape", 27),
                ("home-data-back", 27), ("execution-escape", 27), ("home-escape", 27),
                ("hidden-start", 0x71), ("hidden-note", 0x41), ("keyboard-tab", 9),
                ("keyboard-enter", 13), ("keyboard-escape", 27)]
    require(keys == [dict(step=step, key=key, physical=False) for step, key in expected], "Settings owned keyboard sequence")
    closes = report.get("system_closes", [])
    require(len(closes) == 2, "Settings/Learning system close proof missing")
    for close, owner, section in zip(closes, processes[1:], ("settings", "learning")):
        step = "close-" + section + "-page"
        row = observations[step]
        nodes = snapshots[row["command"]][0]
        require(close == dict(step=step, process=owner["label"], pid=owner["pid"], hwnd=owner["hwnd"],
            message=0x104, key=0x73, lparam=1 | (1 << 29), code=0, physical=False)
            and row["values"]["315"] == 1 and row["values"]["981"] == 0,
            "Settings/Learning Alt+F4 did not close the owned idle process")
        if section == "settings":
            settings(nodes, home=True)
        else:
            require("learning.assess" in nodes and nodes["learning.assess"]["enabled"] is True,
                    "Learning was not the closed section")
    captures = {row["file"]: row for row in report.get("captures", [])}
    require(set(captures) == set(CAPTURES) and len(captures) == len(report["captures"]), "Settings actual capture set")
    for name, (step, size) in CAPTURES.items():
        row, observed = captures[name], observations[step]
        require(row["step"] == step and all(row.get(key) == observed.get(key) for key in
            ("command", "process", "pid", "hwnd", "kind")) and row["capture_hwnd"] == process["hwnd"]
            and row["dpi"] == 96 and (row["width"], row["height"]) == size, "Settings capture observation mismatch")
        width, height, pixels = png_pixels(checked(root, row), size)
        require((width, height) == size and len(set(zip(pixels[0::3], pixels[1::3], pixels[2::3]))) >= 8,
                "Settings actual frame dimensions/content")
    return dict(schema="pianino.r2-settings.readback.v1", commit=commit, tree=report["tree"], passed=True,
        category_return=True, hidden_play_refused=True, keyboard_navigation=True, measured_assist_preserved=True,
        settings_learning_alt_f4=True, drawer_isolation=True,
        navigation_choice_saved=True, navigation_cancel_preserved=True,
        navigation_restart_preserved=True, wide_compact_right_library=True,
        captures=list(CAPTURES), physical_input=False, physical_sound=False, full_tz_accepted=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    encoded = json.dumps(verify(args.root, args.commit), ensure_ascii=False, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded, encoding="utf-8", newline="\n")
    print(encoded)
