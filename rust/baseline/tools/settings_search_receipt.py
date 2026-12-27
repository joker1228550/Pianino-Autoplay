"""Independent readback of explicit command/settings discovery in native Studio.

Only retained observations and bytes are read. No PE, model or UI is executed.
The four destinations include three native dialogs and the existing Data canvas.
"""
from collections import Counter
from hashlib import sha256
from pathlib import Path
import re
import struct

from accessibility_receipt import parse_json, require, tree
from shortcut_confirmation_receipt import clear_confirmation
from browser_receipt import png_pixels

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.settings-search.native.v1"
DIAGNOSTIC_SCHEMA = "pianino.settings-search.diagnostic.v1"
SUBDIR = "settings-search"
SOURCE_FILES = (
    *("rust/crates/neon/src/" + name for name in (
        "main.rs", "lib.rs", "win.rs", "canvas.rs", "layer.rs", "shortcuts.rs",
        "shortcut_bindings.rs", "shortcut_key.rs", "shortcuts/confirmation.rs", "shortcuts/destinations.rs",
        "canvas/shortcuts.rs", "win/shortcuts.rs", "win/shortcuts/navigation.rs",
        "accessibility.rs", "accessibility/text.rs", "notes/pad/accessibility.rs",
        "canvas/accessibility.rs", "win/accessibility.rs",
        "win/accessibility/ffi.rs", "win/accessibility/provider.rs",
        "win/accessibility/scene.rs", "win/accessibility/actions.rs", "win/accessibility/provider/text.rs",
        "desktop_settings.rs", "desktop_settings/disk.rs", "legacy_settings.rs",
        "preparation_settings.rs", "win/preparation_settings.rs", "win/preparation_settings/theme.rs",
        "midi_import_settings.rs", "win/midi_import_settings.rs", "win/midi_import_settings/theme.rs",
        "keyboard_timing_settings.rs", "win/keyboard_timing_settings.rs", "win/keyboard_timing_settings/theme.rs",
        "win/native_checkboxes.rs", "win/data.rs", "win/data/interaction.rs", "canvas/data.rs",
        "win/document.rs", "win/document/loading.rs", "win/source.rs", "win/game.rs",
        "canvas/game.rs", "keys.rs", "notes.rs", "notes/loading.rs", "notes/tracks.rs",
    )),
    *("rust/crates/midi/src/" + name for name in (
        "project_file.rs", "project_file/mixer.rs", "editor.rs", "mix.rs", "tracks.rs",
    )),
    *("rust/baseline/tools/" + name for name in (
        "settings_search_window.py", "settings_search_receipt.py", "settings_search_tests.py",
        "shortcut_confirmation_receipt.py", "test_shortcut_confirmation_receipt.py",
        "desktop_settings_window.py", "desktop_settings_receipt.py",
        "browser_window.py", "browser_receipt.py", "browser_lifecycle.py", "recognition_window.py",
        "accessibility_window.py", "accessibility_receipt.py", "accessibility_fixture.py",
        "accessibility_client.cs", "accessibility_client.ps1",
    )),
    ".github/scripts/rust_candidate_receipt.py",
)

track = b"".join(bytes((0, 0x90 | channel, pitch, 90, 96, 0x80 | channel, pitch, 0))
                 for channel, pitch in ((0, 24), (0, 36), (9, 35))) + b"\0\xff\x2f\0"
MIDI = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk" + struct.pack(">I", len(track)) + track
name = "Этюд 🎵.mid".encode()
mix = struct.pack("<HBHHHb", 0, 0, 0, 1, 10000, 1)
project = (b"PNPROJ02MIDI" + struct.pack("<4I", 1, len(name), len(MIDI), 0)
           + sha256(MIDI).digest() + name + MIDI + mix)
PROJECT = project + sha256(project).digest()
BINDINGS = [113, 114, 115] + [0] * 70
shortcuts = b"PNSHORT1" + struct.pack("<53H", *BINDINGS[:53])
FIXTURES = {
    "source.mid": MIDI,
    "ready.pianino": PROJECT,
    "shortcuts.v1": shortcuts + sha256(shortcuts).digest(),
    "desktop-settings.v1": b"PNDESK1\0" + bytes((55, 45, 100, 245, 1, 55, 0, 0)),
    "preparation-settings.v1": b"PNPREP1\0\x01\x00",
    "midi-import-settings.v1": b"PNMIMP1\0\x00\x05",
    "keyboard-timing-settings.v1": b"PNTIME1\0\x00" + struct.pack("<4H", 35, 6, 4, 12),
}
ABSENT = ("settings-review.v1", "preparation-settings.v1.writing",
          "midi-import-settings.v1.writing", "keyboard-timing-settings.v1.writing")
DOC_KEYS = (37, 38, 39, 40, 41, 42, 47, 70, 71, 74)
METRICS = (0, 43, *DOC_KEYS, 120, 121, 123, 124, 125, 127, 129, 132, 133, 134,
           135, 136, 137, 138, 139)
GAME_KEYS = (100, 101, 104, 105, 106, 108, 109, 110, 111, 150, 350, 357, 358)
DATA_KEYS = (0, 1, 2, 3, 4, 5, 6)
DIRTY_MESSAGE = "Сначала сохраните или отмените изменения клавиш"
DESTINATIONS = {
    "midi": dict(query="ИМПОРТ   октава", setting=2, identity="controls.open-midi-import", title="Импорт MIDI",
                 window_class="Pianino.Neon.Midi.Import.Settings", caption="Pianino Studio · Импорт MIDI",
                 size=[680, 490], metric=0x817b, cancel=1005,
                 values={1:1, 2:1, 3:0, 4:2, 5:0, 6:2, 7:0, 8:0, 9:0, 10:0, 11:96},
                 labels={1011:"Вручную", 1012:"+2 октавы", 1005:"Отмена"}),
    "preparation": dict(query="наДёЖНЫЙ темп", setting=1, identity="controls.open-preparation", title="Параметры подготовки",
                 window_class="Pianino.Neon.Preparation.Settings", caption="Pianino Studio · Параметры подготовки",
                 size=[680, 430], metric=0x8179, cancel=1005,
                 values={1:1, 2:1, 3:1, 4:0, 5:1, 6:0, 7:0, 8:0, 9:0, 10:0, 11:96},
                 labels={1011:"Надёжный ввод", 1012:"Только исходный темп", 1005:"Отмена"}),
    "timing": dict(query="ручные интервалы", setting=3, identity="controls.open-keyboard-timing", title="Тайминги клавиш",
                 window_class="Pianino.Neon.Keyboard.Timing.Settings", caption="Pianino Studio · Тайминги клавиш",
                 size=[760, 600], metric=0x817c, cancel=1012,
                 values={1:1, 2:1, 3:0, 4:35, 5:6, 6:4, 7:12, 8:0, 9:35, 10:6, 11:4, 12:12,
                         13:0, 14:0, 15:0, 16:0, 17:96, 18:1},
                 labels={1100:"Вручную", 1101:"35", 1102:"6", 1103:"4", 1104:"12", 1012:"Отмена"}),
    "data": dict(query="явный выбор кэша", setting=4, identity="controls.open-data", title="Открыть данные"),
}
FRAMES = {
    "midi-search.png": (880, 520, "midi_query"),
    "midi-panel.png": (680, 490, "midi_open"),
    "preparation-panel.png": (680, 430, "preparation_open"),
    "timing-panel.png": (760, 600, "timing_open"),
    "dirty-refusal.png": (880, 520, "dirty_refused"),
    "data-panel.png": (880, 520, "data_open"),
}
STEPS = (
    "ready_before", "controls_open", "empty_query",
    "midi_query", "midi_open", "midi_return",
    "preparation_query", "preparation_open", "preparation_return",
    "timing_query", "timing_open", "timing_return",
    "multi_query", "multi_previous", "multi_next", "no_results", "no_results_enter", "search_closed",
    "empty_confirmation", "dirty_draft", "dirty_query", "dirty_refused", "dirty_search_closed", "dirty_undone",
    "data_old_query", "data_old_selected", "data_old_open", "data_old_return",
    "data_query", "data_open", "data_return", "controls_closed", "ready_after",
)


def checked(root, row, maximum=4 * 1024 * 1024):
    require(isinstance(row, dict), "settings-search file descriptor missing")
    name = row.get("file")
    require(isinstance(name, str) and re.fullmatch(r"[a-zA-Z0-9_.-]+", name)
            and name not in (".", ".."), "unsafe settings-search path")
    path = root / name
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= maximum,
            "missing/oversized settings-search evidence: " + name)
    data = path.read_bytes()
    require(type(row.get("bytes")) is int and row["bytes"] == len(data)
            and row.get("sha256") == sha256(data).hexdigest(), "settings-search file identity: " + name)
    return data


def numbers(actual, expected, context):
    require(isinstance(actual, dict) and set(actual) == {str(k) for k in expected}
            and all(type(v) is int for v in actual.values()), "settings-search numeric shape: " + context)
    require(all(actual[str(k)] == value for k, value in expected.items()), "settings-search values: " + context)


def native_panel(row, spec, pid, hwnd):
    require(type(row.get("hwnd")) is int and row["hwnd"] > 0 and row["hwnd"] != hwnd
            and row.get("pid") == pid and type(row.get("pid")) is int
            and row.get("owner_hwnd") == hwnd, "native settings escaped owned process/window")
    require(row.get("class") == spec["window_class"] and row.get("caption") == spec["caption"]
            and row.get("client") == spec["size"] and row.get("dpi") == 96
            and row.get("visible") is True, "native settings class/caption/geometry")
    numbers(row.get("values"), spec["values"], spec["window_class"])
    require(row.get("labels") == {str(k):v for k,v in spec["labels"].items()}, "native settings visible values differ")
    require(row.get("cancel_enabled") is True and row.get("cancel_control_id") == spec["cancel"]
            and row.get("child_pids") == {str(k):pid for k in spec["labels"]}, "native settings controls are foreign/disabled")


def search_nodes(nodes, query, destination=None, no_results=False):
    find = nodes.get("controls.find", {})
    require(find.get("value") == query and 10002 in find.get("patterns", [])
            and find.get("enabled") is True, "UIA search ValuePattern/query differs")
    if destination is not None:
        item = nodes.get(destination["identity"], {})
        require(item.get("name") == destination["title"] and item.get("enabled") is True
                and not item.get("offscreen") and 10000 in item.get("patterns", []), "UIA setting result is not visible/invokable")
    if destination is not None or no_results:
        require(not any(key.startswith(("controls.bind.", "controls.clear.")) for key in nodes),
                "setting/empty search exposes hidden binding controls")
        require("controls.save" not in nodes and "controls.empty" not in nodes,
                "search exposes a hidden write control")


def retained_native_search(before, opened, returned, nodes, destination):
    keys = tuple(str(key) for key in range(132, 140))
    require(before.get("133") == 1 and before.get("139") == 0,
            "native settings did not start from a clean active search")
    for sample in (before, opened, returned):
        require(sample.get("120") == 1 and all(type(sample.get(key)) is int for key in keys)
                and all(sample[key] == before[key] for key in keys),
                "native settings lost query selection, cursor or shortcut draft")
    search_nodes(nodes, destination["query"], destination)


def data_command_search(nodes):
    """The selected K01 Data command retains a separate assignment button."""
    search_nodes(nodes, "данные")
    require(nodes["controls.find"].get("focused") is True,
            "Data command search lost Find focus")
    action = owned_action(nodes, "controls.search.open")
    require(action.get("name") == "Открыть: Данные и место",
            "Data command search selected a different destination")
    result = nodes.get("controls.search.result", {})
    require(isinstance(result.get("name"), str)
            and result["name"].startswith("Данные и место · Настройки → Библиотека и данные · "),
            "Data command search lost its visible destination path")
    require({key for key in nodes if key.startswith("controls.bind.")} == {"controls.bind.72"}
            and not any(key.startswith("controls.clear.") for key in nodes)
            and not any(key in nodes for key in ("controls.save", "controls.empty", "controls.open-data")),
            "Data command search exposed stale binding or write controls")
    binding = owned_action(nodes, "controls.bind.72")
    require(binding.get("focused") is False,
            "Data command navigation entered shortcut assignment")


def retained_data_command_search(before, selected, opened, returned, before_nodes, selected_nodes, returned_nodes):
    expected = {120:1, 132:1, 133:1, 134:13, 135:0, 136:2, 137:0, 138:0, 139:0}
    for sample in (before, selected, opened, returned):
        require(all(type(sample.get(str(key))) is int and sample[str(key)] == value
                    for key, value in expected.items()),
                "Data command lost exact result count, Find, selection or clean draft")
    for nodes in (before_nodes, selected_nodes, returned_nodes):
        data_command_search(nodes)


def transcript(root, report, pid, hwnd):
    raw = checked(root, report.get("transcript"), 8 * 1024 * 1024)
    lines = raw.splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    require(replies and replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation"),
            "real MTA UIA client missing")
    commands = report.get("commands")
    require(isinstance(commands, list) and 1 <= len(commands) <= 256 and len(replies) == len(commands) + 1,
            "UIA transcript count differs")
    actions = []
    for i, command in enumerate(commands, 1):
        require(command.get("ordinal") == i and type(command.get("ordinal")) is int
                and command.get("response_bytes") == len(lines[i])
                and command.get("response_sha256") == sha256(lines[i]).hexdigest()
                and replies[i].get("ok") is True, "UIA request/result identity differs")
        request = command.get("request", {})
        require(request.get("op") in ("bind", "snapshot", "invoke", "set-value", "quit"), "unexpected UIA operation")
        if request["op"] == "bind":
            require(command["label"] == "bind_main" and request == dict(op="bind", hwnd=hwnd, pid=pid),
                    "UIA client bound to another window")
        elif request["op"] in ("invoke", "set-value"):
            require(set(request) == {"op", "id", "text", "number"}
                    and isinstance(request["text"], str) and type(request["number"]) is int
                    and request["number"] == 0, "settings UIA action payload differs")
            if request["op"] == "invoke":
                require(request["text"] == "" and i > 1
                        and commands[i-2].get("label") == command["label"] + "_before"
                        and commands[i-2].get("request") == dict(op="snapshot"),
                        "settings action has no fresh owned snapshot")
                owned_action(tree(replies[i-1].get("result", {}), pid), request.get("id"))
            actions.append((command["label"], request["op"], request.get("id"), request.get("text")))
    require(commands[0]["request"]["op"] == "bind" and commands[-1]["request"] == dict(op="quit")
            and sum(c["request"]["op"] == "bind" for c in commands) == 1, "UIA bind/quit sequence")
    expected = [
                ("before_more", "invoke", "workspace.more", ""),
                ("before_prepare", "invoke", "studio.game", ""),
                ("before_export", "invoke", "game.save", ""),
                ("before_confirm", "invoke", "game.confirm", ""),
                ("activate_prepared", "invoke", "game.apply", ""),
                ("open_controls", "invoke", "workspace.controls", ""),
                ("find_empty_query", "invoke", "controls.find", "")]
    for destination in ("midi", "preparation", "timing"):
        spec = DESTINATIONS[destination]
        expected.append(("query_" + destination + "_query", "set-value", "controls.find", spec["query"]))
        if destination != "preparation":
            expected.append(("open_" + destination, "invoke", spec["identity"], ""))
    expected += [
        ("query_multi_query", "set-value", "controls.find", "прежние параметры"),
        ("query_no_results", "set-value", "controls.find", "неттакой настройки"),
        ("empty_draft", "invoke", "controls.empty", ""),
        ("confirm_empty_draft", "invoke", "controls.empty.confirm", ""),
        ("find_dirty_query", "invoke", "controls.find", ""),
        ("query_dirty_query", "set-value", "controls.find", "импорт октава"),
        ("open_dirty", "invoke", "controls.open-midi-import", ""),
        ("undo_dirty", "invoke", "controls.undo", ""),
        ("find_data_old_query", "invoke", "controls.find", ""),
        ("query_data_old_query", "set-value", "controls.find", "данные"),
        ("query_data_query", "set-value", "controls.find", DESTINATIONS["data"]["query"]),
        ("open_data", "invoke", "controls.open-data", ""),
        ("close_controls", "invoke", "controls.search.close", ""),
        ("after_more", "invoke", "workspace.more", ""),
        ("after_prepare", "invoke", "studio.game", ""),
        ("after_export", "invoke", "game.save", ""),
        ("after_confirm", "invoke", "game.confirm", ""),
    ]
    require(actions == expected, "UIA action coverage/order differs")
    require(report.get("client_exit") == 0 and type(report.get("client_exit")) is int,
            "UIA client did not exit cleanly")
    return commands, replies


def owned_action(nodes, identity):
    node = nodes.get(identity, {})
    require(node.get("control_type") == 50000 and node.get("enabled") is True
            and node.get("offscreen") is False and 10000 in node.get("patterns", []),
            "settings action is not a current visible enabled button: " + str(identity))
    return node


def receipt_mode(report, allow_diagnostic=False):
    require(type(allow_diagnostic) is bool and type(report.get("diagnostic_only")) is bool,
            "settings-search diagnostic mode must be explicit")
    diagnostic = report["diagnostic_only"]
    if diagnostic:
        require(allow_diagnostic, "diagnostic settings-search receipt cannot satisfy the native gate")
        require(report.get("schema") == DIAGNOSTIC_SCHEMA and report.get("main_window_bound") is False
                and report.get("native_acceptance") is False, "settings-search diagnostic claims differ")
    else:
        require(report.get("schema") == SCHEMA and report.get("main_window_bound") is True,
                "settings-search is not bound to the main proof")
    return diagnostic


def verify(path, exe, commit, *, allow_diagnostic=False):
    path = Path(path)
    root = path.parent if path.name == "check.json" else path if path.name == SUBDIR else path / SUBDIR
    receipt = root / "check.json"
    require(receipt.is_file() and not receipt.is_symlink() and receipt.stat().st_size <= 768 * 1024,
            "settings-search receipt missing/large")
    report = parse_json(receipt.read_bytes())
    diagnostic = receipt_mode(report, allow_diagnostic)
    require(report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit), "settings-search source identity")
    require(report.get("exe_sha256") == sha256(Path(exe).read_bytes()).hexdigest(), "settings-search EXE differs")
    if not diagnostic:
        main = parse_json((root.parent / "window-check.json").read_bytes())
        require(all(report.get(k) == main.get(k) for k in ("commit", "exe_sha256", "bank_sha256", "midi_sha256")),
                "settings-search is not bound to the main proof")
    require(report.get("passed") is True and type(report.get("clean_exits")) is int and report.get("clean_exits") == 1
            and report.get("process_exits") == [dict(pid=report.get("pid"), code=0)], "settings-search process incomplete")
    for key in ("physical_input", "physical_sound", "physical_game", "narrator_manual", "production_acceptance"):
        require(report.get(key) is False, "settings-search claim exceeds its scope")
    pid, hwnd = report.get("pid"), report.get("hwnd")
    require(type(pid) is int and pid > 0 and type(hwnd) is int and hwnd > 0, "settings-search process ownership missing")
    sources = report.get("source_files", [])
    require([r.get("file") for r in sources] == list(SOURCE_FILES), "settings-search source closure differs")
    for row in sources:
        require(row.get("sha256") == sha256((ROOT / row["file"]).read_bytes()).hexdigest(),
                "settings-search frozen source changed: " + row["file"])
    commands, replies = transcript(root, report, pid, hwnd)
    rows = report.get("observations", [])
    require([row.get("step") for row in rows] == list(STEPS), "settings-search observation coverage/order differs")
    observed = {}
    document = None
    for row in rows:
        step = row["step"]
        require(row.get("pid") == pid and row.get("hwnd") == hwnd, "settings-search observation owner differs")
        values, game, data = row.get("values", {}), row.get("game", {}), row.get("data", {})
        require(set(values) == {str(k) for k in METRICS} and all(type(v) is int for v in values.values()), "main metrics shape")
        require(set(game) == {str(k) for k in GAME_KEYS} and all(type(v) is int for v in game.values()), "game metrics shape")
        require(values["0"] == values["43"] == 0 and values["124"] == -1
                and values["121"] == 3 and values["127"] == 73 and values["129"] == 0,
                "search started playback/capture or changed live bindings")
        require(row.get("live_bindings") == BINDINGS and all(type(x) is int for x in row["live_bindings"]), "live shortcut values changed")
        current = {str(k):values[str(k)] for k in DOC_KEYS}
        if document is None:
            document = current
            require(current["47"] == 24 and current["70"] == 3 and current["71"] == 36
                    and current["74"] == 1 and current["38"] == current["39"] == current["42"] == 0,
                    "prepared fixture document was not loaded")
        require(current == document, "settings navigation changed the document")
        require(game["100"] == 0 and game["106"] == 1 and game["108"] == game["109"] == 0,
                "ready arrangement/session changed")
        data_open = step in ("data_old_open", "data_open")
        numbers(data, {k:(1 if k == 0 and data_open else 0 if data_open or k == 0 else -1) for k in DATA_KEYS}, step)
        dirty = step in ("dirty_draft", "dirty_query", "dirty_refused", "dirty_search_closed")
        require(values["139"] == int(dirty) and values["123"] == (0 if dirty else -1 if step in ("ready_before", "controls_closed", "ready_after") else 3),
                "shortcut draft state differs: " + step)
        draft = row.get("draft_bindings")
        expected_draft = [-1] * 73 if step in ("ready_before", "controls_closed", "ready_after") else [0] * 73 if dirty else BINDINGS
        require(draft == expected_draft and all(type(x) is int for x in draft), "shortcut draft contents differ")
        native_key = step.removesuffix("_open") if step in ("midi_open", "preparation_open", "timing_open") else None
        require(row.get("native_windows") == ({native_key:1} if native_key else {}), "unexpected owned settings dialog")
        if native_key:
            native_panel(row.get("panel", {}), DESTINATIONS[native_key], pid, hwnd)
            require(row.get("command") is None, "native dialog masquerades as custom UIA snapshot")
            nodes = None
        else:
            index = row.get("command")
            require(type(index) is int and 1 <= index <= len(commands)
                    and commands[index - 1]["label"] == step and commands[index - 1]["request"] == dict(op="snapshot"),
                    "observation is not bound to its UIA snapshot")
            nodes = tree(replies[index]["result"], pid)
        observed[step] = (values, nodes, row)
        if step == "empty_confirmation":
            clear_confirmation(nodes, sum(key != 0 for key in BINDINGS), len(BINDINGS))
    for key in ("midi", "preparation", "timing", "data"):
        values, nodes, _ = observed[key + "_query"]
        require(all(values[str(k)] == v for k,v in {132:0, 133:1, 134:13, 135:1, 136:1, 137:DESTINATIONS[key]["setting"], 138:0, 139:0}.items()), "destination search counts differ")
        search_nodes(nodes, DESTINATIONS[key]["query"], DESTINATIONS[key])
        if key != "data":
            retained_native_search(values, observed[key + "_open"][0], observed[key + "_return"][0],
                                   observed[key + "_return"][1], DESTINATIONS[key])
        else:
            returned = observed["data_return"]
            retained_native_search(values, observed["data_open"][0], returned[0],
                                   returned[1], DESTINATIONS[key])
    values, nodes, _ = observed["empty_query"]
    require(all(values[str(k)] == v for k,v in {132:73, 133:1, 135:0, 136:73, 137:0, 138:0}.items()), "empty query changed established catalog")
    search_nodes(nodes, "")
    for step, cursor, setting in (("multi_query",0,1), ("multi_previous",1,2), ("multi_next",0,1)):
        values, nodes, _ = observed[step]
        require(all(values[str(k)] == v for k,v in {132:0, 133:1, 135:2, 136:2, 137:setting, 138:cursor}.items()), "result cycling differs")
        search_nodes(nodes, "прежние параметры", DESTINATIONS["preparation" if setting == 1 else "midi"])
    for step in ("no_results", "no_results_enter"):
        values, nodes, _ = observed[step]
        require(all(values[str(k)] == v for k,v in {132:0, 133:1, 135:0, 136:0, 137:0, 138:0}.items()), "empty result selected an action")
        search_nodes(nodes, "неттакой настройки", no_results=True)
    require(observed["search_closed"][0]["120"] == 1 and observed["search_closed"][0]["133"] == 0, "Escape closed more than search")
    values, nodes, _ = observed["dirty_query"]
    require(values["125"] == 0 and values["133"] == 1 and values["137"] == 2, "dirty refusal lacks clear baseline")
    search_nodes(nodes, "импорт октава", DESTINATIONS["midi"])
    values, nodes, _ = observed["dirty_refused"]
    require(values["125"] == 1 and values["133"] == 1
            and nodes.get("screen.status", {}).get("name") == DIRTY_MESSAGE,
            "dirty navigation was not explicitly refused")
    search_nodes(nodes, "импорт октава", DESTINATIONS["midi"])
    require(observed["dirty_search_closed"][0]["120"] == 1
            and observed["dirty_search_closed"][0]["133"] == 0
            and observed["dirty_search_closed"][0]["125"] == 0
            and observed["dirty_search_closed"][0]["139"] == 1,
            "Escape did not retain the dirty shortcut draft")
    require(observed["dirty_undone"][0]["139"] == 0 and observed["dirty_undone"][0]["125"] == 0, "Undo did not restore clean draft")
    retained_data_command_search(
        *(observed[step][0] for step in ("data_old_query", "data_old_selected", "data_old_open", "data_old_return")),
        *(observed[step][1] for step in ("data_old_query", "data_old_selected", "data_old_return")))
    require(all(observed[s][0]["120"] == 0 for s in ("ready_before", "controls_closed", "ready_after")), "controls did not close")
    keyboard = report.get("keyboard", [])
    require([(r.get("label"), r.get("key")) for r in keyboard] == [
        ("preparation_enter",13), ("multi_previous",38), ("multi_next",40), ("no_results_enter",13),
        ("search_escape",27), ("dirty_search_escape",27), ("data_old_enter",13), ("data_old_back",27),
        ("data_back",27), ("final_game_back",27)],
        "native key coverage differs")
    require(all(r.get("pid") == pid and r.get("hwnd") == hwnd and r.get("physical") is False
                and r.get("message") == "WM_KEYDOWN/WM_KEYUP" for r in keyboard), "native keys escaped owned window")
    require(report.get("clicks") == [], "settings search used an unbound coordinate action")
    cancels = report.get("native_cancels", [])
    require([r.get("destination") for r in cancels] == ["midi", "preparation", "timing"], "native Cancel coverage")
    for row in cancels:
        original = observed[row["destination"] + "_open"][2]["panel"]
        require(row.get("hwnd") == original["hwnd"] and row.get("pid") == pid
                and row.get("control_id") == DESTINATIONS[row["destination"]]["cancel"]
                and row.get("message") == "BM_CLICK" and row.get("closed") is True, "native Cancel identity/state")
    files = report.get("files", [])
    require(isinstance(files,list) and len(files) == len(FIXTURES)*2+2, "protected/export file coverage")
    blobs = {row["file"]:checked(root,row) for row in files}
    require(len(blobs) == len(files) and set(blobs) == {phase + "-" + name for phase in ("before","after") for name in FIXTURES} | {"prepared-before.mid","prepared-after.mid"}, "protected file inventory differs")
    for name, data in FIXTURES.items():
        require(blobs["before-"+name] == blobs["after-"+name] == data, "protected file changed: " + name)
    prepared = blobs["prepared-before.mid"]
    require(prepared.startswith(b"MThd") and len(prepared) > 40 and blobs["prepared-after.mid"] == prepared,
            "actual prepared MIDI exports differ")
    require(report.get("absent_before") == report.get("absent_after") == list(ABSENT), "opening created settings/lock files")
    exports = report.get("exports", [])
    require([r.get("file") for r in exports] == ["prepared-before.mid", "prepared-after.mid"], "MIDI export order")
    for row in exports:
        require(row.get("pid") == pid and row.get("hwnd") == hwnd and row.get("confirm_before") == 0x53
                and type(row.get("saved_before")) is int and row.get("saved_after") == row["saved_before"]+1
                and row.get("sha256") == sha256(prepared).hexdigest(), "MIDI export is not an explicit observed GUI save")
    captures = report.get("captures", [])
    require([r.get("file") for r in captures] == list(FRAMES), "settings-search frame coverage/order")
    for row in captures:
        width,height,step = FRAMES[row["file"]]
        png=checked(root,row)
        w,h,rgb=png_pixels(png, (width,height)); colors=Counter(zip(rgb[0::3],rgb[1::3],rgb[2::3]))
        require((w,h)==(width,height)==(row.get("width"),row.get("height")) and row.get("dpi")==96
                and row.get("step")==step and row.get("pid")==pid and len(colors)>=16
                and sum(v for c,v in colors.items() if max(c)>150)>=100, "blank/wrong settings-search frame")
        if step.endswith("_open") and step not in ("data_open",):
            require(row.get("hwnd")==observed[step][2]["panel"]["hwnd"]
                    and row.get("capture")=="PrintWindow/owned native settings dialog", "native frame owner/provenance")
        else:
            require(row.get("hwnd")==hwnd and row.get("capture")=="WM_PRINTCLIENT/owned destination; exact submitted bytes", "canvas frame owner/provenance")
    return dict(passed=True, commit=commit, diagnostic_only=diagnostic,
                main_window_bound=not diagnostic, native_acceptance=not diagnostic,
                destinations=4, native_dialogs=3,
                data_routes=2, observations=len(rows), uia_commands=len(commands), native_keys=len(keyboard),
                native_pngs=len(captures), protected_files=len(FIXTURES), prepared_midi_equal=True,
                dirty_draft_refused=True, legacy_data_search_preserved=True, binding_commands=73,
                clean_exits=1, source_files=len(SOURCE_FILES), physical_input=False,
                physical_sound=False, physical_game=False, production_acceptance=False)
