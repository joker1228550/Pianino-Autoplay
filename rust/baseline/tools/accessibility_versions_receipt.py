"""Strict readback of the focused native Versions UIA route; never runs a PE."""
from collections import Counter
from hashlib import sha256
from pathlib import Path
import re

from accessibility_receipt import (ACTION_OPS, checked_file, kept_scroll_item, node_bounds,
                                   number, parse_json, require, tree)
from accessibility_versions_fixture import (CANCEL_NAME, COUNT, REFRESHED_NAME, SAVED_NAME,
    decode_version, filename, fixture_files, item_id, project_bytes, restored_bytes, title,
    version_bytes)
from browser_receipt import png_pixels

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.accessibility-versions.native.v1"
DIAGNOSTIC_SCHEMA = "pianino.accessibility-versions.diagnostic.v1"
SUBDIR = "accessibility-versions"
VERSION_ACTION_OPS = ACTION_OPS | {"com-add-selection"}
INVALID_OPERATION = -2146233079
CALLBACK_METRICS = tuple(range(730, 738))
CALLBACK_ACTIONS = ("selected_add_is_idempotent", "required_selection", "second_selection")
METRICS = (0, 31, 33, 34, 36, 37, 38, 39, 40, 41, 42, 43, 47, 70,
           180, 181, 182, 183, 184, 185, 186, 315)
PROJECT_METRICS = (0, 31, 33, 34, 36, 37, 38, 39, 40, 41, 42, 43, 47, 70, 315)
FRAMES = ("versions-list-top.png", "versions-list-bottom.png",
          "versions-focus-independent.png", "versions-name-draft.png", "versions-restored.png")
SOURCE_FILES = (
    *("rust/crates/neon/src/" + name for name in (
        "accessibility.rs", "recovery.rs", "recovery/view.rs", "main.rs", "win.rs",
        "canvas.rs", "canvas/versions.rs", "canvas/accessibility.rs", "layer.rs",
        "win/versions.rs", "win/accessibility.rs", "win/accessibility/ffi.rs",
        "win/accessibility/provider.rs", "win/accessibility/scene.rs", "win/accessibility/actions.rs",
        "win/document.rs", "win/source.rs", "win/document/loading.rs", "win/catalog.rs",
        "notes.rs", "notes/tracks.rs", "notes/writing.rs", "notes/writing/recovery.rs",
        "notes/writing/composition.rs", "session.rs")),
    "rust/crates/midi/src/project_file.rs", "rust/crates/midi/src/project_file/layers.rs",
    "rust/crates/midi/src/project_file/writing.rs",
    *("rust/baseline/tools/" + name for name in (
        "accessibility_versions_window.py", "accessibility_versions_receipt.py",
        "accessibility_versions_fixture.py", "accessibility_window.py", "accessibility_receipt.py",
        "accessibility_fixture.py", "accessibility_client.cs", "accessibility_client.ps1",
        "desktop_settings_window.py", "desktop_settings_receipt.py", "browser_window.py",
        "browser_receipt.py")),
    ".github/scripts/rust_candidate_receipt.py", "rust/fixtures/neon-etude.mid",
)
STEPS = (
    "studio_ready", "versions_open", "versions_bottom", "versions_tab_offscreen",
    "versions_revealed", "versions_end", "versions_home", "versions_focus_independent", "versions_tab_restore",
    "versions_refusals", "versions_refreshed", "versions_name_empty", "versions_name_draft",
    "versions_name_refusals", "versions_name_tab_save", "versions_cancelled", "studio_back",
    "versions_reopened", "versions_save_ready", "versions_saved", "versions_restore_selected",
    "studio_restored",
)
TOP, OTHER, LAST = item_id(COUNT), item_id(COUNT - 1), item_id(1)
ACTIONS = (
    ("open_versions", "invoke", "studio.versions"), ("focus_first", "focus", TOP),
    ("versions_to_bottom", "scroll-percent", "versions.list"),
    ("versions_reveal", "retained-scroll-item", "original-version"),
    ("focus_for_navigation", "focus", TOP),
    ("focus_unselected", "focus", OTHER),
    ("selected_add_is_idempotent", "com-add-selection", TOP),
    ("required_selection", "remove-selection", TOP),
    ("second_selection", "com-add-selection", OTHER),
    ("percent_out_of_range", "scroll-percent", "versions.list"),
    ("refresh_versions", "invoke", "versions.action.refresh"),
    ("stale_refreshed_pattern", "retained-scroll-item", "refresh-version"),
    ("begin_cancelled_name", "invoke", "versions.action.name"),
    ("disabled_empty_save", "invoke", "versions.action.save"),
    ("set_cancelled_name", "set-value", "versions.name"),
    ("oversized_name", "set-value", "versions.name"),
    ("control_in_name", "set-value", "versions.name"),
    ("back_to_studio", "invoke", "versions.action.back"),
    ("reopen_versions", "invoke", "studio.versions"),
    ("begin_saved_name", "invoke", "versions.action.name"),
    ("set_saved_name", "set-value", "versions.name"),
    ("save_named_copy", "invoke", "versions.action.save"),
    ("select_restore_version", "select", TOP),
    ("explicit_restore", "invoke", "versions.action.restore"),
    ("stale_closed_pattern", "retained-scroll-item", "restored-version"),
)
STALE = ("System.Windows.Automation.ElementNotAvailableException",)
ARGUMENT = ("System.ArgumentException", "System.ArgumentOutOfRangeException")
NEGATIVE = {
    "required_selection": ("System.InvalidOperationException",),
    "second_selection": ("System.InvalidOperationException",),
    "percent_out_of_range": ARGUMENT,
    "stale_refreshed_element": STALE, "stale_refreshed_pattern": STALE,
    "disabled_empty_save": ("System.Windows.Automation.ElementNotEnabledException",),
    "oversized_name": ARGUMENT, "control_in_name": ARGUMENT,
    "stale_closed_element": STALE, "stale_closed_pattern": STALE,
}
KEYS = (("tab_from_offscreen", 9, "versions_bottom"),
        ("end_of_versions", 0x23, "versions_revealed"),
        ("home_of_versions", 0x24, "versions_end"),
        ("tab_to_restore", 9, "versions_focus_independent"),
        ("tab_to_save", 9, "versions_name_refusals"),
        ("cancel_name", 27, "versions_name_tab_save"))


def transcript(root, report):
    commands = report.get("commands")
    require(isinstance(commands, list) and 40 <= len(commands) <= 256, "Versions command bound differs")
    row = report.get("transcript", {})
    require(row.get("file") == "accessibility-client-transcript.jsonl", "Versions transcript missing")
    lines = checked_file(root, row, 16 * 1024 * 1024).splitlines(keepends=True)
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    require(len(lines) == len(commands) + 1 and parse_json(lines[0]) == ready
            and report.get("client") == ready, "Versions real MTA client binding differs")
    replies, labels = [], {}
    for index, (command, raw) in enumerate(zip(commands, lines[1:])):
        require(command.get("ordinal") == index + 1 and command.get("response_bytes") == len(raw)
                and command.get("response_sha256") == sha256(raw).hexdigest(), "Versions raw response differs")
        response = parse_json(raw)
        require(type(response.get("ok")) is bool and number(response.get("elapsed_ms"))
                and 0 <= response["elapsed_ms"] < 12000, "Versions UIA response timed out or malformed")
        request, label = command.get("request", {}), command.get("label")
        require(request.get("op") in VERSION_ACTION_OPS | {"bind", "watch", "snapshot", "keep", "retained",
                "events", "quit"} and isinstance(label, str) and 0 < len(label) <= 80,
                "Versions unknown UIA command")
        if label in NEGATIVE:
            require(response["ok"] is False and response.get("error") in NEGATIVE[label]
                    and type(response.get("hresult")) is int and response["hresult"] < 0,
                    "Versions expected refusal missing: " + label)
        elif request["op"] != "snapshot":
            require(response["ok"] is True, "Versions UIA call failed: " + label)
        if response["ok"] and request["op"] in {"bind", "keep", "retained"}:
            node_bounds(response.get("result", {}))
            if request["op"] == "keep":
                kept_scroll_item(response["result"])
        labels.setdefault(label, []).append((command, response))
        replies.append(response)
    for label in NEGATIVE:
        require(len(labels.get(label, [])) == 1, "Versions missing negative control: " + label)
    actual = [command for command in commands if command["request"]["op"] in VERSION_ACTION_OPS]
    require(len(actual) == len(ACTIONS), "Versions action count differs")
    for command, (label, op, identity) in zip(actual, ACTIONS):
        request = command["request"]
        require(command["label"] == label and request["op"] == op
                and request.get("key" if op == "retained-scroll-item" else "id") == identity,
                "Versions action reordered or replaced: " + label)
    require(commands[-1]["request"] == {"op": "quit"}, "Versions client did not quit")
    return replies, labels


def one(labels, label):
    rows = labels.get(label, [])
    require(len(rows) == 1, "Versions command not unique: " + label)
    return rows[0]


def com_selection(response, hwnd, pid, identity, runtime, hresult):
    """Require the actual COM pattern result with automatic focus disabled."""
    row = response.get("native_selection") if hresult < 0 else response.get("result")
    require(isinstance(row, dict) and row.get("api") == "IUIAutomationSelectionItemPattern"
            and row.get("method") == "AddToSelection"
            and type(row.get("initialization_hresult")) is int and row["initialization_hresult"] in (0, 1)
            and row.get("automation_clsid") == "e22ad333-b25f-460c-83d0-0581107395c9"
            and row.get("automation_iid") == "34723aff-0c9d-49d0-9896-7ab52df8cd8a"
            and row.get("auto_set_focus") is False
            and row.get("owner_hwnd") == hwnd
            and row.get("owner_pid") == pid and row.get("target_pid") == pid
            and row.get("automation_id") == identity and row.get("runtime_id") == runtime
            and row.get("matched_elements") == 1 and row.get("pattern_id") == 10010
            and row.get("pattern_iid") == "a8efa66a-0fda-421a-9194-38021f3578ea"
            and row.get("selected_before") is (hresult == 0)
            and type(row.get("native_hresult")) is int and row["native_hresult"] == hresult,
            "Versions actual COM selection call or target differs")
    require(response.get("ok") is (hresult == 0) and (hresult == 0 or
            response.get("error") == "System.InvalidOperationException"
            and response.get("hresult") == hresult), "Versions COM refusal mapping differs")


def callback_trace(values):
    require(isinstance(values, dict) and set(values) == {str(key) for key in CALLBACK_METRICS}
            and all(type(value) is int for value in values.values()) and values["730"] == 1
            and all(0 <= values[str(key)] <= 1024 for key in range(731, 735))
            and sum(values[str(key)] for key in range(731, 735)) <= 1024
            and 0 <= values["735"] <= 4 and 0 <= values["736"] <= 0xffffffff
            and values["737"] == 0, "Versions provider callback trace missing or overflowed")


def list_state(nodes, selected, percent, total=COUNT):
    listing = nodes["versions.list"]
    require(listing["control_type"] == 50008 and listing["selection"] == [selected]
            and listing["multiple_selection"] is False and listing["selection_required"] is True
            and nodes[selected]["selected"] is True
            and nodes[selected]["selection_container"] == "versions.list",
            "Versions required single selection differs")
    require(listing["scroll"]["vertical_percent"] == percent
            and listing["scroll"]["vertical_scrollable"] is True
            and abs(listing["scroll"]["vertical_view_size"] - 700 / total) < 0.000001,
            "Versions viewport differs at 960x600")
    rows = [row for row in nodes.values() if row["parent"] == "versions.list"]
    require(7 <= len(rows) <= 9 and sum(not row["offscreen"] for row in rows) == 7
            and all(row["selected"] or row["focused"] for row in rows if row["offscreen"]),
            "Versions fragment must contain one page plus selected/focused offscreen rows")
    for row in rows:
        require(row["control_type"] == 50007 and {10000, 10010, 10017} <= set(row["patterns"]),
                "Versions row lacks native Invoke/SelectionItem/ScrollItem")
        if not row["offscreen"]:
            x, y, width, height = row["bounds"]
            left, top, span, extent = listing["bounds"]
            require(left <= x and top <= y and x + width <= left + span and y + height <= top + extent,
                    "Versions visible item escaped list geometry")


def validate_observations(report, replies, labels):
    stages = report.get("observations", [])
    require([row.get("step") for row in stages] == list(STEPS), "Versions observations incomplete or reordered")
    pids = report.get("processes")
    require(isinstance(pids, list) and len(pids) == 1 and type(pids[0]) is int and pids[0] > 0,
            "Versions process inventory differs")
    views, values, last = {}, {}, 0
    for row in stages:
        ordinal = row.get("command")
        require(type(ordinal) is int and last < ordinal <= len(report["commands"]), "Versions snapshot order differs")
        last = ordinal
        command, response = report["commands"][ordinal - 1], replies[ordinal - 1]
        require(command["label"] == row["step"] and command["request"] == {"op": "snapshot"}
                and response.get("ok") is True, "Versions observation is not a real UIA tree")
        nodes = tree(response["result"], pids[0])
        metric = row.get("values", {})
        require(set(metric) == {str(k) for k in METRICS} and all(type(v) is int for v in metric.values())
                and metric["0"] == metric["43"] == 0 and metric["184"] == metric["185"] == metric["186"] == 0,
                "Versions unexpected playback, error or idle writer")
        if row["step"] != "studio_restored":
            require(row.get("source_sha256") == report["midi_sha256"], "Versions changed current source before Restore")
            if values:
                require(all(metric[str(key)] == values["studio_ready"][str(key)] for key in PROJECT_METRICS),
                        "Versions browsing/naming changed the current Book")
        else:
            source = restored_bytes()
            name_len, midi_len = int.from_bytes(source[16:20], "little"), int.from_bytes(source[20:24], "little")
            require(row.get("source_sha256") == sha256(source[60 + name_len:60 + name_len + midi_len]).hexdigest(),
                    "Versions Restore did not install the selected source")
            require(all(metric[str(key)] == value for key, value in
                    {31: 0, 33: 90, 37: 1, 38: 0, 39: 0, 42: 0, 47: 60, 70: 2, 315: 0}.items()),
                    "Versions restored Book differs")
        views[row["step"]], values[row["step"]] = nodes, metric
    for step in ("studio_ready", "studio_back", "studio_restored"):
        require("studio.versions" in views[step] and "versions.list" not in views[step]
                and values[step]["180"] == 0, "Versions Back/Restore failed to leave the panel")
    for step in ("versions_open", "versions_revealed", "versions_home", "versions_focus_independent", "versions_tab_restore",
                 "versions_refusals", "versions_refreshed", "versions_cancelled", "versions_reopened"):
        list_state(views[step], TOP, 0)
        require(values[step]["181"] == COUNT and values[step]["182"] == 0
                and values[step]["180"] == 1 and values[step]["183"] == 0, "Versions list native state differs")
    for step in ("versions_bottom", "versions_tab_offscreen"):
        list_state(views[step], TOP, 100)
        require(views[step][TOP]["offscreen"] is True and values[step]["182"] == 0,
                "Versions scroll changed selection")
    list_state(views["versions_end"], LAST, 100)
    require(values["versions_end"]["182"] == COUNT - 1 and views["versions_end"][LAST]["focused"],
            "Versions End did not move actual keyboard focus/selection")
    require(views["versions_home"][TOP]["focused"], "Versions Home retained an old UIA focus ticket")
    independent = views["versions_focus_independent"]
    require(independent[OTHER]["focused"] is True and independent[OTHER]["selected"] is False
            and independent[TOP]["focused"] is False and independent[TOP]["selected"] is True,
            "Versions focusing an unselected row changed the selection")
    for step in ("versions_tab_offscreen", "versions_tab_restore"):
        require(views[step]["versions.action.restore"]["focused"], "Versions Tab did not use roving list focus")
    before, after = views["versions_open"][TOP], views["versions_refreshed"][TOP]
    require(before["name"] == title(COUNT) and views["versions_open"][OTHER]["name"] == title(COUNT - 1)
            and before["runtime_id"] != views["versions_open"][OTHER]["runtime_id"]
            and views["versions_refusals"][TOP]["runtime_id"] != after["runtime_id"] and after["name"] == REFRESHED_NAME,
            "Versions equal-digest identity or replaced-header retirement differs")
    for step, name, enabled in (("versions_name_empty", "", False),
            ("versions_name_draft", CANCEL_NAME, True), ("versions_name_refusals", CANCEL_NAME, True),
            ("versions_name_tab_save", CANCEL_NAME, True), ("versions_save_ready", SAVED_NAME, True)):
        nodes = views[step]
        require("versions.list" not in nodes and nodes["versions.name"]["value"] == name
                and nodes["versions.name"]["value_readonly"] is False
                and nodes["versions.name"]["control_type"] == 50004
                and 10002 in nodes["versions.name"]["patterns"]
                and nodes["versions.action.save"]["enabled"] is enabled and values[step]["183"] == 1,
                "Versions Unicode draft or disabled Save differs")
    require(views["versions_name_tab_save"]["versions.action.save"]["focused"], "Versions Tab skipped Save")
    saved = views["versions_saved"]["versions.list"]["selection"][0]
    require(saved not in (TOP, OTHER) and views["versions_saved"][saved]["name"] == SAVED_NAME,
            "Versions named copy was not selected as a distinct item")
    list_state(views["versions_saved"], saved, 0, COUNT + 1)
    list_state(views["versions_restore_selected"], TOP, 0, COUNT + 1)
    require(values["versions_saved"]["181"] == COUNT + 1 and values["versions_saved"]["182"] == 0
            and values["versions_restore_selected"]["182"] == 1, "Versions save/select native state differs")
    keys = report.get("keyboard", [])
    require(len(keys) == len(KEYS), "Versions owned keyboard route count differs")
    preceding = ("retained_offscreen", "focus_for_navigation", "versions_end", "versions_focus_independent",
                 "versions_name_refusals", "versions_name_tab_save")
    last_key = 0
    for record, (label, key, step), prior_label in zip(keys, KEYS, preceding):
        after = record.get("after_command")
        position = STEPS.index(step)
        before_snapshot, next_snapshot = stages[position]["command"], stages[position + 1]["command"]
        require(record.get("label") == label and record.get("key") == key
                and record.get("hwnd") == one(labels, "bind")[0]["request"]["hwnd"]
                and record.get("pid") == pids[0] and record.get("physical") is False
                and record.get("before_observation") == step and type(after) is int
                and last_key < after and before_snapshot <= after < next_snapshot
                and report["commands"][after - 1]["label"] == prior_label
                and report["commands"][after]["label"] == STEPS[position + 1]
                and report["commands"][after]["request"] == {"op": "snapshot"},
                "Versions ordinary owned-window keyboard route differs")
        last_key = after
    return views, values


def validate_files(root, report):
    fixture = fixture_files()
    protected = report.get("protected_files", [])
    require([r.get("file") for r in protected] == ["versions-input.mid"] +
            [filename(i) for i in range(1, COUNT)], "Versions protected inventory differs")
    retained = {}
    for row in protected:
        raw = checked_file(root, row, 2 * 1024 * 1024)
        require(row.get("before_sha256") == row["sha256"] == row.get("after_sha256"), "Versions changed a protected input")
        retained[row["file"]] = raw
    require(sha256(retained["versions-input.mid"]).hexdigest() == report["midi_sha256"], "Versions original MIDI differs")
    require(all(retained[name] == data for name, data in fixture.items() if name != filename(COUNT)),
            "Versions fixed history differs")
    replacement = report.get("fixture_replacement", {})
    require(replacement.get("file") == filename(COUNT) and replacement.get("owned_fixture_only") is True,
            "Versions Refresh replacement scope differs")
    before = checked_file(root, replacement.get("before", {}), 8192)
    after = checked_file(root, replacement.get("after", {}), 8192)
    require(before == fixture[filename(COUNT)] and after == version_bytes(COUNT, REFRESHED_NAME)
            and decode_version(before)["digest"] == decode_version(after)["digest"]
            == decode_version(fixture[filename(COUNT - 1)])["digest"], "Versions replacement changed payload or serial")
    expected = project_bytes(retained["versions-input.mid"])
    copies = report.get("copies", [])
    require([row.get("kind") for row in copies] == ["named", "before_restore", "close"], "Versions copy reasons missing")
    created = {}
    for row, reason, payload in zip(copies, (4, 5, 3), (expected, expected, restored_bytes())):
        raw = checked_file(root, row, 2 * 1024 * 1024)
        entry = decode_version(raw)
        require(row["file"] == filename(entry["serial"]) and entry["serial"] > COUNT
                and entry["reason"] == reason and entry["payload"] == payload,
                "Versions real saved/protected copy differs")
        if reason == 4:
            require(entry["title"] == SAVED_NAME, "Versions Unicode name did not persist")
        require(row["file"] not in created, "Versions new copies alias one another")
        created[row["file"]] = raw
    restored = checked_file(root, report.get("restored_file", {}), 8192)
    require(report["restored_file"].get("file") == "restored-copy.pianino" and restored == restored_bytes()
            and report.get("original_working_file_absent") is True,
            "Versions explicit Restore target or original work path differs")
    states = report.get("history", [])
    require([r.get("stage") for r in states] == ["before", "after_cancel", "after_back", "after_save",
            "after_restore", "after_close"], "Versions history checkpoints incomplete")
    inventory = dict(fixture)
    for index, state in enumerate(states):
        if index == 1:
            inventory[filename(COUNT)] = after
        elif index >= 3:
            row = copies[index - 3]
            inventory[row["file"]] = created[row["file"]]
        expected_inventory = [dict(file=name, bytes=len(data), sha256=sha256(data).hexdigest())
                              for name, data in sorted(inventory.items())]
        require(state.get("files") == expected_inventory, "Versions Cancel/Back/Save/Restore changed unexpected files")
    return copies, len(protected)


def verify(path, exe, commit):
    path = Path(path)
    receipt = path if path.name == "check.json" else path / SUBDIR / "check.json"
    root = receipt.parent
    require(receipt.is_file() and not receipt.is_symlink() and receipt.stat().st_size <= 1024 * 1024,
            "Versions receipt missing or too large")
    data = receipt.read_bytes()
    report = parse_json(data)
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit), "Versions source identity differs")
    require(report.get("main_window_bound") is True and report.get("diagnostic_only") is False,
            "Diagnostic Versions run cannot satisfy native acceptance")
    require(report.get("exe_sha256") == sha256(Path(exe).read_bytes()).hexdigest(), "Versions executable differs")
    main = parse_json((root.parent / "window-check.json").read_bytes())
    require(all(report.get(key) == main.get(key) for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256")),
            "Versions main proof identity differs")
    require(report.get("passed") is True and report.get("clean_exits") == 1 and report.get("client_exit") == 0,
            "Versions scenario did not finish cleanly")
    require(all(report.get(key) is False for key in ("physical_input", "physical_sound", "physical_game",
            "narrator_manual", "shipped_managed_client")), "Versions proof scope differs")
    sources = report.get("source_files", [])
    require([row.get("file") for row in sources] == list(SOURCE_FILES), "Versions source manifest differs")
    for row in sources:
        source = ROOT / row["file"]
        require(source.is_file() and not source.is_symlink()
                and sha256(source.read_bytes()).hexdigest() == row.get("sha256"), "Versions source hash differs: " + row["file"])
    replies, labels = transcript(root, report)
    views, _ = validate_observations(report, replies, labels)
    callbacks = report.get("provider_callbacks", [])
    require([row.get("label") for row in callbacks] == list(CALLBACK_ACTIONS),
            "Versions provider callback checkpoints incomplete")
    for row in callbacks:
        command, _ = one(labels, row["label"])
        require(row.get("command") == command["ordinal"], "Versions callback command binding differs")
        callback_trace(row.get("before"))
        callback_trace(row.get("after"))
        require(all(row["after"][str(key)] >= row["before"][str(key)] for key in range(731, 735)),
                "Versions callback counters moved backwards")
        counter, kind, identity = {
            "selected_add_is_idempotent": (733, 3, TOP),
            "required_selection": (734, 4, TOP),
            "second_selection": (733, 3, OTHER),
        }[row["label"]]
        require(all(row["after"][str(key)] - row["before"][str(key)] == int(key == counter)
                    for key in range(732, 735))
                and row["after"]["735"] == kind
                and row["after"]["736"] == (views["versions_tab_restore"][identity]["runtime_id"][-1] & 0xffffffff),
                "Versions client call did not reach the expected provider selection callback")
    require(report.get("fixture_replacement", {}).get("after_command") == one(labels, "retain_for_refresh")[0]["ordinal"]
            and one(labels, "refresh_versions")[0]["ordinal"] == one(labels, "retain_for_refresh")[0]["ordinal"] + 1,
            "Versions external replacement was not bracketed by a live retained pattern and Refresh")
    bound, answer = one(labels, "bind")
    request = bound["request"]
    require(set(request) == {"op", "pid", "hwnd"} and request["op"] == "bind"
            and request["pid"] == report["processes"][0] and type(request["hwnd"]) is int and request["hwnd"] > 0
            and answer["result"]["automation_id"] == "pianino.studio"
            and answer["result"]["process_id"] == request["pid"], "Versions root ownership differs")
    require(one(labels, "watch")[0]["request"] == {"op": "watch"}, "Versions event subscription missing")
    for label, identity, result in (("selected_add_is_idempotent", TOP, 0),
                                     ("second_selection", OTHER, INVALID_OPERATION)):
        com_selection(one(labels, label)[1], request["hwnd"], request["pid"], identity,
                      views["versions_tab_restore"][identity]["runtime_id"], result)
    for label, text in (("set_cancelled_name", CANCEL_NAME), ("set_saved_name", SAVED_NAME),
                        ("oversized_name", "я" * 65), ("control_in_name", "line\nbreak")):
        require(one(labels, label)[0]["request"]["text"] == text, "Versions Value arguments differ")
    for label, percent in (("versions_to_bottom", 100), ("percent_out_of_range", 101)):
        call = one(labels, label)[0]["request"]
        require(call.get("horizontal") == -1 and call.get("vertical") == percent, "Versions Scroll arguments differ")
    for keep, expired, pattern, key, step in (
        ("retain_for_refresh", "stale_refreshed_element", "stale_refreshed_pattern", "refresh-version", "versions_refusals"),
        ("retain_restored", "stale_closed_element", "stale_closed_pattern", "restored-version", "versions_restore_selected")):
        command, response = one(labels, keep)
        require(command["request"] == {"op": "keep", "id": TOP, "key": key}
                and response["result"]["runtime_id"] == views[step][TOP]["runtime_id"]
                and response["result"]["retained_scroll_item"] is True,
                "Versions did not retain the actual live ScrollItem pattern")
        for label, op in ((expired, "retained"), (pattern, "retained-scroll-item")):
            stale = one(labels, label)[0]
            require(stale["ordinal"] > command["ordinal"] and stale["request"] == {"op": op, "key": key},
                    "Versions stale callback substituted a fresh lookup")
    live_command, live = one(labels, "retained_offscreen")
    saved_command, saved_response = one(labels, "retain_original")
    require(saved_command["request"] == {"op": "keep", "id": TOP, "key": "original-version"}
            and saved_response["result"]["retained_scroll_item"] is True
            and saved_response["result"]["runtime_id"] == views["versions_open"][TOP]["runtime_id"],
            "Versions original live ScrollItem was not retained")
    require(live_command["request"] == {"op": "retained", "key": "original-version"}
            and live["result"]["runtime_id"] == views["versions_open"][TOP]["runtime_id"]
            and views["versions_revealed"][TOP]["runtime_id"] == views["versions_open"][TOP]["runtime_id"]
            and live["result"]["selected"] is True and live["result"]["offscreen"] is True,
            "Versions retained offscreen identity changed")
    events = labels.get("version_events", [])
    require(events and all(command["request"] == {"op": "events"} for command, _ in events), "Versions event readback missing")
    event = events[-1][1]["result"]
    records = event.get("records", [])
    require(event.get("overflow") is False and 3 <= len(records) <= 512
            and {row.get("kind") for row in records} >= {"focus", "structure", "property"},
            "Versions semantic events missing or flooded")
    for index, row in enumerate(records):
        require(row.get("ordinal") == index + 1 and isinstance(row.get("automation_id"), str)
                and type(row.get("event_id")) is int and 20000 <= row["event_id"] <= 20100
                and type(row.get("property_id")) is int, "Versions event identity malformed")
    copies, protected_count = validate_files(root, report)
    named_id = "versions.item." + copies[0]["file"]
    require(views["versions_saved"]["versions.list"]["selection"] == [named_id], "Versions saved selection and file serial differ")
    captures = report.get("captures", [])
    require([row.get("file") for row in captures] == list(FRAMES), "Versions capture inventory differs")
    for row in captures:
        png = checked_file(root, row, 4 * 1024 * 1024)
        width, height, rgb = png_pixels(png, frame_size=(960, 600))
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        direct = checked_file(root, row.get("direct", {}), 960 * 600 * 4)
        submitted = checked_file(root, row.get("submitted", {}), 960 * 600 * 4)
        actual = bytearray(width * height * 3)
        actual[0::3], actual[1::3], actual[2::3] = direct[2::4], direct[1::4], direct[0::4]
        require(len(direct) == width * height * 4 and direct == submitted and actual == rgb,
                "Versions PNG differs from the actual submitted/native destination")
        require(row.get("width") == width and row.get("height") == height and row.get("dpi") == 96
                and row.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes"
                and row.get("owner_pid") == report["processes"][0] and row.get("same_owner_capture") is True
                and row.get("foreground") is True and row.get("visible") is True
                and row.get("matched_pixels") == width * height and row.get("colors") == len(colors)
                and len(colors) >= 16 and colors[(8, 9, 20)] > 1000, "Versions capture origin or raster differs")
    return dict(schema=SCHEMA, commit=commit, exe_sha256=report["exe_sha256"], passed=True,
                commands=len(report["commands"]), observations=len(STEPS), negative_checks=len(NEGATIVE),
                captures=len(captures), semantic_events=len(records), clean_exits=1, fixture_versions=COUNT,
                protected_files=protected_count, named_copy=True, explicit_restore=True,
                equal_digest_distinct_versions=True, replaced_snapshot_retired=True,
                keyboard_routes=len(KEYS), narrator_manual=False, receipt_sha256=sha256(data).hexdigest())
