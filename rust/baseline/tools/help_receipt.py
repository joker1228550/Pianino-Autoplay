#!/usr/bin/env python3
"""Independent bounded readback of real Help windows and saved preferences."""
import argparse
import ast
from hashlib import sha256
import json
from pathlib import Path
import re
import struct

from accessibility_receipt import parse_json, require, tree
from shortcut_confirmation_receipt import clear_confirmation
from browser_receipt import png_pixels

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.help.native.v1"
SUBDIR = "help"
CLASS = "Pianino.Neon.Help"
CI = 0x8186
IDS = (101, 102, 103, 104, 110, 111, 112, 113, 114, 115, 105, 106, 107)
BUTTONS = (101, 102, 103, 104, 111, 112, 113, 114, 105, 106, 107)
FIRST_ROUTES = {105: "Первое прослушивание", 106: "Первое выступление", 107: "Начать обучение"}
FIRST_SCORE = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x64\x60\x80\x3c\0\0\xff\x2f\0"
SEARCH_READY_LIMIT = 16
STALE_READ = "System.Windows.Automation.ElementNotAvailableException"
HOME = ("home.open", "home.new", "home.music", "home.versions", "home.controls", "home.recognition", "home.import")
FLAGS = ("physical_input", "physical_sound", "physical_game", "narrator_manual", "physical_monitor_dpi", "production_acceptance")
STEPS = (
    ("default_steps", 0, 0, 1, 0), ("keys", 0, 1, 1, 0),
    ("limits", 0, 2, 1, 0), ("documents", 0, 3, 1, 0),
    ("manual", 0, 3, 1, 0), ("hidden", 0, 0, 0, 0),
    ("dirty_draft", 0, 1, 0, 0), ("hidden_restart", 1, 0, 0, 0),
    ("busy_refused", 1, 0, 0, 1), ("restored", 1, 0, 1, 0),
    ("restored_restart", 2, 0, 1, 0), ("manual_missing", 2, 0, 1, 1),
    ("custom_steps", 3, 0, 1, 0), ("custom_keys", 3, 1, 1, 0),
    ("corrupt_refused", 4, 0, -1, 1),
)
PROTECTED = {
    "Music/source.mid": b"Pianino synthetic music: preserve exactly.\n",
    "Projects/ready.pianino": b"Pianino synthetic project: preserve exactly.\n",
    "Profiles/other/help-settings.v1": b"PNHELP1\0\x01",
    "PianinoStudio/NeonPreview/assist-hints.marker": b"Existing Assist feedback choice.\n",
    "PianinoStudio/NeonPreview/notifications.marker": b"Existing notification preference.\n",
}


def digest(raw):
    return sha256(raw).hexdigest()


def row(name, raw):
    return dict(file=name, bytes=len(raw), sha256=digest(raw))


def delivered_readme():
    syntax = ast.parse((ROOT / "rust/baseline/tools/package_portable.py").read_text(encoding="utf-8"))
    found = [ast.literal_eval(n.value) for n in syntax.body if isinstance(n, ast.Assign)
             and any(isinstance(t, ast.Name) and t.id == "README" for t in n.targets)]
    require(len(found) == 1 and isinstance(found[0], str), "packaged README source")
    return found[0].encode("utf-8")


def custom_bindings():
    keys = [0] * 71
    keys[0], keys[2], keys[69] = 0x77, 0x78, 0x100 | 0x4b
    head = b"PNSHORT6" + struct.pack("<71H", *keys)
    return head + sha256(head).digest()


def sources():
    names = ("main.rs", "lib.rs", "win.rs", "help.rs", "help/tests.rs", "shortcuts.rs", "shortcuts/confirmation.rs", "shortcut_bindings.rs", "shortcut_key.rs",
             "desktop_settings/disk.rs", "canvas/shortcuts.rs", "win/help.rs", "win/help/navigation.rs", "win/help/navigation_tests.rs", "win/shortcuts.rs",
             "win/workspace.rs", "win/workspace/learning.rs", "win/navigation.rs", "win/shortcuts/navigation.rs", "win/document.rs", "win/game.rs",
             "win/home.rs", "canvas/accessibility.rs", "accessibility.rs", "win/accessibility.rs",
             "win/accessibility/scene.rs", "win/accessibility/actions.rs", "win/accessibility/provider.rs", "win/accessibility/ffi.rs",
             "win/playback_settings/theme.rs", "win/diagnostic_export.rs")
    tools = ("help_window.py", "help_receipt.py", "help_tests.py", "accessibility_client.cs", "accessibility_client.ps1",
             "shortcut_confirmation_receipt.py", "test_shortcut_confirmation_receipt.py",
             "accessibility_window.py", "accessibility_receipt.py", "recognition_window.py", "browser_window.py",
             "browser_receipt.py", "package_portable.py", "draft_transfer_inputs.py")
    return tuple("rust/crates/neon/src/" + n for n in names) + tuple("rust/baseline/tools/" + n for n in tools) + (
        ".github/workflows/pianino-help-focused.yml", "rust/Cargo.lock", "rust/rust-toolchain.toml")


def checked(root, item, limit=4 * 1024 * 1024):
    require(isinstance(item, dict) and set(item) == {"file", "bytes", "sha256"}, "help retained row")
    name = item["file"]
    require(isinstance(name, str) and Path(name).name == name and name not in (".", "..")
            and ":" not in name and "\\" not in name, "help retained path")
    path = root / name
    require(path.is_file() and not path.is_symlink() and 0 <= path.stat().st_size <= limit, "help retained file bound")
    raw = path.read_bytes()
    require(type(item["bytes"]) is int and item["bytes"] == len(raw) and item["sha256"] == digest(raw), "help retained bytes differ")
    return raw


def panel(item, expected, pids):
    step, process, topic, hints, error = expected
    require(item.get("step") == step and item.get("class") == CLASS and item.get("pid") == pids[process]
            and type(item.get("hwnd")) is int and item["hwnd"] > 0 and type(item.get("owner")) is int
            and item["owner"] > 0 and item.get("owner_enabled") is False, "Help panel identity/owner")
    values = item.get("metrics")
    require(isinstance(values, list) and len(values) == 12 and all(type(n) is int for n in values), "Help native metrics")
    require(values[0] == 1 and values[1] == topic and values[2] == int(hints >= 0) and values[3] == hints
            and values[5] == 0 and values[6] == error and values[8] == (125 if process == 3 else 100)
            and values[9] == 96 and values[10] == 0 and values[11] == int(step != "dirty_draft"),
            "Help topic/applied hint/error/font state")
    require(values[7] == int(step == "manual"), "Help instruction state")
    width, height = item.get("client", (0, 0))
    require(type(width) is int and type(height) is int and 500 <= width <= 1280 and 400 <= height <= 1000, "Help client bound")
    controls = item.get("controls", {})
    require(set(controls) == {str(i) for i in IDS}, "Help native control set")
    boxes = []
    for ident in IDS:
        control = controls[str(ident)]
        require(control.get("pid") == pids[process] and control.get("visible") is True
                and isinstance(control.get("text"), str) and len(control["text"]) <= 32768,
                "Help native child identity/text")
        x, y, r, b = control.get("rect", (0, 0, 0, 0))
        require(0 <= x < r <= width and 0 <= y < b <= height, "Help child outside client")
        require(all(max(x, a) >= min(r, c) or max(y, d) >= min(b, e) for a, d, c, e in boxes), "Help overlapping controls")
        boxes.append((x, y, r, b))
        require(control.get("font_height") == -(14 * values[8] // 100), "Help font shrank or ignored text scale")
        if ident in BUTTONS:
            require(control.get("label_fits") is True, "Help button label clipping")
    require(controls["110"].get("read_only") is True, "Help body must remain read only")
    require(controls["110"]["rect"][3] - controls["110"]["rect"][1] >= 96,
            "Help readable document collapsed below the measured minimum")
    require(controls["111"]["enabled"] is (hints >= 0) and controls["113"]["enabled"] is (step != "dirty_draft"), "Help action guards")
    for ident, label in FIRST_ROUTES.items():
        require(controls[str(ident)]["text"] == label
                and controls[str(ident)]["enabled"] is (step != "dirty_draft" and ident != 106),
                "Help first-step label or current-source guard differs")
    text = controls["110"]["text"]
    if step in ("default_steps", "restored", "restored_restart", "manual_missing", "corrupt_refused"):
        require(all(s in text for s in ("1. Выберите музыку", "2. Выберите режим исполнения", "3. Управляйте исполнением", "Начать» — F2", "продолжение» — F3", "Стоп» — F4")), "Help real default keys/three steps")
    if step in ("hidden", "hidden_restart", "busy_refused"):
        require("Подсказки первых шагов скрыты" in text and "1. Выберите" not in text, "Help hidden choice not honored")
    if step == "dirty_draft":
        require("Начать — F2" in text and item.get("dirty") is True, "Help used unsaved draft or discarded it")
    if step == "custom_steps":
        require(all(s in text for s in ("Начать» — F8", "продолжение» — не назначено", "Стоп» — F9"))
                and not any(s in text for s in ("F2", "F3", "F4")), "Help claims removed or stale bindings")
    if step == "custom_keys":
        require("Ctrl+K назначено команде «Центр уведомлений»" in text, "Help Ctrl+K conflict description")
    if step in ("busy_refused", "manual_missing", "corrupt_refused"):
        require(len(controls["115"]["text"]) > 25, "Help failed operation has no visible explanation")
    return controls


def first_step_screen(nodes, route):
    require(route in ("listening", "learning", "performance"), "Unknown Help first-step route")
    expected = {
        "listening": {"home.open": "Открыть композицию", "home.new": "Новая партия"},
        "learning": {"learning.tab.profile": "Мой профиль · выбран", "learning.assess": "Оценить уровень"},
        "performance": {"p09.calibration": "Калибровка", "p09.live": "Запуск в игре", "p09.back": "Назад или отмена"},
    }[route]
    for identity, label in expected.items():
        node = nodes.get(identity, {})
        require(node.get("name") == label and node.get("enabled") is True
                and node.get("offscreen") is False and node.get("control_type") == 50000
                and 10000 in node.get("patterns", []), "Help destination control unavailable: " + identity)
    if route == "learning":
        require(nodes["learning.tab.profile"].get("selected") is True
                and nodes["learning.assess"].get("focused") is True, "Help did not focus the explicit skill assessment")
    if route == "listening":
        require(nodes["home.open"].get("focused") is True, "Help did not return focus to Home/Open")
    forbidden = ("controls.", "game.", "calibration.", "skill.")
    require(not any(identity.startswith(forbidden) for identity in nodes), "Help retained a covering panel or auto-started assessment")
    if route != "performance":
        require(not any(identity.startswith("p09.") for identity in nodes), "Help opened the wrong performance owner")


def verify_first_steps(data, commands, responses, pids):
    routes = data.get("first_steps", [])
    require([route.get("route") for route in routes] == ["listening", "learning", "performance"],
            "Help first-step routes missing or reordered")
    previous = 0
    for item, ident in zip(routes, (105, 107, 106)):
        before, invoke, after = (item.get(key) for key in ("before", "invoke", "after"))
        require(all(type(n) is int for n in (before, invoke, after))
                and previous < before < invoke < after <= len(commands), "Help first-step action ordering")
        require(commands[before-1].get("request") == {"op": "snapshot"}
                and commands[invoke-1].get("request") == {"op": "invoke", "id": str(ident), "text": "", "number": 0}
                and commands[after-1].get("request") == {"op": "snapshot"}, "Help first-step ordinary UIA actions")
        before_result = responses[before-1].get("result", {})
        require(before_result.get("process_id") == pids[0] and isinstance(before_result.get("nodes"), list),
                "Help first-step native UIA owner differs")
        for button, label in FIRST_ROUTES.items():
            found = [node for node in before_result["nodes"] if node.get("automation_id") == str(button)]
            require(len(found) == 1, "Help first-step native button missing or duplicated")
            node = found[0]
            require(node.get("name") == label and node.get("control_type") == 50000
                    and node.get("process_id") == pids[0] and node.get("framework") == "Win32"
                    and node.get("enabled") is (button != 106 or ident == 106)
                    and node.get("offscreen") is False and 10000 in node.get("patterns", []),
                    "Help first-step button was not available in its exact source context")
        mutations = [command.get("request") for command in commands[before:after]
                     if command.get("request", {}).get("op") not in ("snapshot", "bind", "bind-native-settings")]
        require(mutations == [{"op": "invoke", "id": str(ident), "text": "", "number": 0}], "Help route invoked an extra action or started execution")
        first_step_screen(tree(responses[after-1].get("result"), pids[0]), item["route"])
        require(item.get("owner_restored") is True and item.get("help_closed") is True
                and item.get("caption") == "Pianino Studio | M1 | Ready"
                and item.get("position") == 0 and type(item.get("position")) is int
                and item.get("audition") == 0 and type(item.get("audition")) is int,
                "Help first-step owner or idle transport was not preserved")
        require(type(item.get("home")) is int and item.get("home") == int(ident != 106), "Help first-step source changed")
        require(type(item.get("notes")) is int and item.get("notes") == int(ident == 106), "Help first-step original note count differs")
        if ident == 106:
            require(item.get("game") == {"100": 1, "101": 1, "106": 0, "129": 0, "140": 0, "141": 0},
                    "Help first performance did not remain in unarmed settings")
        previous = after
    returned = data.get("first_step_home_return")
    require(type(returned) is int and routes[1]["after"] < returned < routes[2]["before"]
            and commands[returned-1].get("request") == {"op": "snapshot"}, "Help return-before-open observation missing")
    returned_nodes = tree(responses[returned-1].get("result"), pids[0])
    require(returned_nodes.get("home.open", {}).get("enabled") is True and "learning.assess" not in returned_nodes,
            "Help new source was requested before returning from Learning")
    require(data.get("first_step_source") == dict(before=digest(FIRST_SCORE), after=digest(FIRST_SCORE),
            message=0x8157, fixture=1, result=1, ordinary_dropfiles=True), "Help first-step exact original fixture differs")


def accessible(result, controls, pid):
    require(isinstance(result, dict) and result.get("process_id") == pid, "Help UIA process")
    nodes = result.get("nodes")
    require(isinstance(nodes, list) and 10 <= len(nodes) <= 128 and all(isinstance(n, dict) for n in nodes), "Help UIA inventory")
    for ident in BUTTONS + (110,):
        found = [n for n in nodes if n.get("automation_id") == str(ident)]
        require(len(found) == 1 and found[0].get("process_id") == pid
                and found[0].get("enabled") is controls[str(ident)]["enabled"], "Help UIA/native state mismatch")
        if ident == 110:
            node = found[0]
            normalize = lambda value: value.replace("\r\n", "\n").replace("\r", "\n")
            require(node.get("control_type") == 50030 and node.get("framework") == "Win32"
                    and 10014 in node.get("patterns", []) and node.get("document_readonly") is True
                    and node.get("document_complete") is True and isinstance(node.get("document_text"), str)
                    and len(node["document_text"]) <= 32768
                    and normalize(node["document_text"]) == normalize(controls["110"]["text"]), "Help accessible document mismatch")
        else:
            require(10000 in found[0].get("patterns", []) and found[0].get("name") == controls[str(ident)]["text"], "Help native button accessibility")


def search_edit_ready(node, pid):
    return (isinstance(node, dict) and node.get("automation_id") == "controls.find"
            and node.get("process_id") == pid and node.get("control_type") == 50004
            and node.get("enabled") is True and node.get("focused") is True
            and node.get("offscreen") is False and node.get("value_readonly") is False
            and isinstance(node.get("value"), str) and isinstance(node.get("patterns"), list)
            and 10002 in node["patterns"] and 10000 not in node["patterns"])


def verify_clear_commands(commands, responses, pid):
    require(len(commands) == len(responses), "Help confirmation command/response mismatch")
    starts = [i for i, command in enumerate(commands) if command.get("label") == "make_dirty"]
    ends = [i for i, command in enumerate(commands) if command.get("label") == "confirm_make_dirty"]
    require(len(starts) == len(ends) == 1, "Help clear request and confirmation must occur once")
    start, end = starts[0], ends[0]
    for index, ident in ((start, "controls.empty"), (end, "controls.empty.confirm")):
        request = commands[index].get("request", {})
        require(request.get("op") == "invoke" and request.get("id") == ident
                and responses[index].get("ok") is True, "Help explicit clear action missing")
    require(1 <= end - start - 1 <= SEARCH_READY_LIMIT, "Help confirmation readiness bound")
    require([i for i, command in enumerate(commands) if str(command.get("label", "")).startswith("clear_ready_")]
            == list(range(start + 1, end)), "Help confirmation reads crossed another operation")
    permitted = set()
    for attempt, index in enumerate(range(start + 1, end), 1):
        command, response = commands[index], responses[index]
        require(command.get("label") == f"clear_ready_{attempt}"
                and command.get("request") == {"op": "snapshot"}, "Help confirmation readiness must be read-only")
        if response.get("ok") is not True:
            require(index != end - 1 and response.get("ok") is False
                    and response.get("error") == STALE_READ, "Help unrelated confirmation read failure")
            permitted.add(index)
            continue
        nodes = tree(response.get("result"), pid)
        try:
            ready = clear_confirmation(nodes, 3, 73)
        except ValueError:
            ready = False
        require(ready is (index == end - 1), "Help confirmation is absent or readiness continued after success")
    return permitted


def verify_search_commands(commands, responses, pids, clear_read_failures=()):
    # Only these bounded read-only readiness observations may be stale.
    # Every mutation must succeed once; never permit retry of Invoke/SetValue.
    require(len(commands) == len(responses), "Help command/response mismatch")
    permitted = set(clear_read_failures)
    for prefix, query, pid in (("home_search", "help_query", pids[0]),
                               ("hidden_search", "hidden_search_query", pids[1])):
        indices = [i for i, command in enumerate(commands) if command.get("label") == query]
        require(len(indices) == 1, "Help search must mutate exactly once: " + query)
        at = indices[0]
        request = commands[at].get("request", {})
        require(request.get("op") == "set-value" and request.get("id") == "controls.find"
                and request.get("text") == "первые шаги"
                and responses[at].get("ok") is True, "Help actual search mutation")
        reads = [i for i, command in enumerate(commands)
                 if str(command.get("label", "")).startswith(prefix + "_ready_")]
        require(1 <= len(reads) <= SEARCH_READY_LIMIT
                and reads == list(range(at - len(reads), at)), "Help readiness sequence")
        for number, i in enumerate(reads, 1):
            command, response = commands[i], responses[i]
            require(command["label"] == f"{prefix}_ready_{number}"
                    and command.get("request") == {"op": "node", "id": "controls.find"},
                    "Help readiness must be read-only")
            if response.get("ok") is not True:
                require(i != reads[-1] and response.get("ok") is False
                        and response.get("error") == STALE_READ, "Help unexpected readiness failure")
                permitted.add(i)
            elif i == reads[-1]:
                require(search_edit_ready(response.get("result"), pid), "Help final editable provider not ready")
            else:
                require(not search_edit_ready(response.get("result"), pid),
                        "Help readiness continued after a valid provider")
    for i, (command, response) in enumerate(zip(commands, responses)):
        require(response.get("ok") is True or i in permitted, "Help real UIA command failed")
    mutations = [c for c in commands if c.get("request", {}).get("op") == "set-value"
                 and c["request"].get("id") == "controls.find"]
    require([c.get("label") for c in mutations] == ["help_query", "hidden_search_query"],
            "Help extra search mutation or retry")


def verify(root, exe, bank, commit):
    root = Path(root)
    data = parse_json((root / "check.json").read_bytes())
    require(data.get("schema") == SCHEMA and data.get("passed") is True and data.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit) and all(data.get(k) is False for k in FLAGS)
            and data.get("cleanup_errors") == [], "Help proof identity/scope/failure")
    require(data.get("exe_sha256") == digest(Path(exe).read_bytes()) and data.get("bank_sha256") == digest(Path(bank).read_bytes()), "Help native binary/input identity")
    pids = data.get("pids", [])
    require(len(pids) == 5 and len(set(pids)) == 5 and all(type(p) is int and p > 0 for p in pids)
            and data.get("clean_exits") == pids and data.get("client_exit") == 0, "Help actual fresh processes/clean exits")
    require(data.get("source_files") == [row(n, (ROOT / n).read_bytes()) for n in sources()], "Help exact source binding")
    protected = {name: digest(raw) for name, raw in PROTECTED.items()}
    require(data.get("protected_before") == protected == data.get("protected_after"), "Help changed source/Assist/notifications/other profile")
    expected_files = {"hidden": b"PNHELP1\0\0", "restored": b"PNHELP1\0\x01", "corrupt": b"PNHELP9\0\x01", "custom_keys": custom_bindings(), "manual": delivered_readme()}
    require(set(data.get("files", {})) == set(expected_files), "Help retained preference set")
    for key, raw in expected_files.items():
        require(checked(root, data["files"][key]) == raw, "Help durable bytes differ: " + key)
    require(data.get("opening_wrote_file") is False and data.get("busy_retained") is True and data.get("corrupt_retained") is True
            and data.get("draft_retained") is True and data.get("shortcut_file_created") is False
            and data.get("custom_keys_retained") is True and data.get("manual_restored") is True, "Help read/write isolation")
    require(data.get("home_actions") == list(HOME) and data.get("owner_restored") and all(v is True for v in data["owner_restored"]), "Help Home density/focus return")
    commands = data.get("commands", [])
    raw = checked(root, data["transcript"], 16 * 1024 * 1024)
    lines = raw.splitlines(keepends=True)
    require(10 <= len(commands) <= 256 and len(lines) == len(commands) + 1, "Help real UIA transcript bound")
    require(parse_json(lines[0]) == dict(ready=True, apartment="MTA", api="System.Windows.Automation"), "Help UIA bootstrap")
    responses = []
    for ordinal, (command, line) in enumerate(zip(commands, lines[1:]), 1):
        require(command.get("ordinal") == ordinal and command.get("response_bytes") == len(line)
                and command.get("response_sha256") == digest(line), "Help UIA response binding")
        response = parse_json(line)
        responses.append(response)
    clear_reads = verify_clear_commands(commands, responses, pids[0])
    verify_search_commands(commands, responses, pids, clear_reads)
    verify_first_steps(data, commands, responses, pids)
    observations = data.get("observations", [])
    require(len(observations) == len(STEPS), "Help native scenarios missing")
    for item, expected in zip(observations, STEPS):
        controls = panel(item, expected, pids)
        ordinal = item.get("command")
        require(type(ordinal) is int and 1 <= ordinal <= len(commands)
                and commands[ordinal - 1]["request"] == {"op": "snapshot"}, "Help observation UIA binding")
        accessible(responses[ordinal - 1].get("result"), controls, item["pid"])
    manual = next(v for v in observations if v["step"] == "manual")["controls"]["110"]["text"]
    require(delivered_readme().decode().replace("\r\n", "\n") in manual.replace("\r\n", "\n"), "Help opened different/truncated instruction")
    keyboard = data.get("keyboard", [])
    require([k.get("step") for k in keyboard] == ["home_search", "conflict_kept", "help_tab", "help_shift_tab", "help_enter", "help_space", "help_escape"], "Help actual keyboard routes missing")
    expected_keys = [(0x4b, True, False), (0x4b, True, False), (9, False, False), (9, False, True), (13, False, False), (32, False, False), (27, False, False)]
    for event, (key, ctrl, shift) in zip(keyboard, expected_keys):
        require(event.get("key") == key and event.get("ctrl") is ctrl and event.get("shift") is shift and event.get("pid") in pids
                and event.get("api") == "AttachThreadInput/SetKeyboardState/WM_KEYDOWN/WM_KEYUP" and event.get("restored") is True
                and event.get("detached") is True and event.get("confirmed") is True, "Help keyboard ownership/restoration")
    require(data.get("diagnostics_route") == dict(opened=True, same_process=True, owner_restored=True, file_created=False), "Help diagnostics route not exercised")
    mouse = data.get("mouse", [])
    require(mouse and all(m.get("id") == "controls.open-help" and m.get("pid") in pids and m.get("inside") is True
                         and m.get("api") == "WM_LBUTTONDOWN/WM_LBUTTONUP" for m in mouse), "Help mouse hit route")
    require({c.get("step") for c in data.get("captures", [])} == {"default_steps", "manual", "restored_restart", "custom_steps", "corrupt_refused"}, "Help real frames missing")
    for capture in data["captures"]:
        raw = checked(root, capture["image"])
        width, height, pixels = png_pixels(raw, tuple(capture["client"]))
        require([width, height] == capture["client"] and len(set(pixels[::17])) > 8, "Help retained frame differs or is blank")
    return dict(schema="pianino.help.readback.v1", commit=commit, passed=True, real_processes=5,
                native_observations=len(observations), bounded_help_storage=True, physical_monitor_dpi=False, production_acceptance=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("exe", type=Path)
    parser.add_argument("bank", type=Path)
    parser.add_argument("commit")
    args = parser.parse_args()
    print(json.dumps(verify(args.root, args.exe, args.bank, args.commit), ensure_ascii=False, indent=2))
