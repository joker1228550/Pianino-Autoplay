"""Read back actual cross-process UIA observations; never run the tested PE."""
from collections import Counter
from hashlib import sha256
import json
import math
from pathlib import Path
import re
import sys

from browser_receipt import png_pixels
from accessibility_fixture import COUNT, FILTER_QUERY, evidence_files

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.accessibility.native.v2"
METRICS = (0, 31, 33, 37, 38, 39, 42, 43, 70, 190, 192, 710, 712, 716, 717)
frames = ("accessibility-home.png", "accessibility-library.png",
          "accessibility-source-scroll-bottom.png", "accessibility-source-scroll-restored.png",
          "accessibility-source-draft.png", "accessibility-hud-draft.png",
          "accessibility-scroll-library-top.png", "accessibility-scroll-library-bottom.png")
SOURCE_FILES = (
    *("rust/crates/neon/src/" + name for name in (
        "accessibility.rs", "main.rs", "win.rs", "canvas.rs", "notes.rs", "collection.rs",
        "canvas/accessibility.rs", "canvas/home.rs", "canvas/music.rs",
        "canvas/resume.rs", "canvas/source.rs", "canvas/hud_controls.rs",
        "canvas/shortcuts.rs", "canvas/game.rs", "canvas/versions.rs",
        "win/accessibility.rs", "win/accessibility/ffi.rs", "win/accessibility/provider.rs",
        "win/accessibility/scene.rs", "win/accessibility/actions.rs",
        "win/home.rs", "win/music.rs", "win/music/resume.rs", "win/shortcuts.rs",
        "win/source.rs", "shortcuts.rs", "hud.rs")),
    *("rust/baseline/tools/" + name for name in (
        "accessibility_window.py", "accessibility_receipt.py", "accessibility_fixture.py",
        "accessibility_client.cs", "accessibility_client.ps1",
        "desktop_settings_window.py", "browser_window.py", "browser_receipt.py")),
    ".github/scripts/rust_candidate_receipt.py", "rust/fixtures/t08-tail.autoplay",
)
STEPS = (
    "home_focus", "library_open", "library_empty_search", "library_search_restored",
    "library_selection", "library_document_loaded", "studio_ready", "volume_changed",
    "invalid_actions_unchanged", "source_open", "source_selected", "source_scroll_bottom",
    "source_scroll_restored", "source_scroll_small", "source_scroll_top", "source_draft", "source_velocity_changed",
    "source_cancelled", "source_original_restored", "source_second_cancel",
    "studio_after_source", "controls_open", "hud_open", "hud_draft", "hud_cancelled",
    "transport_playing", "transport_finished",
    "scroll_library_open", "scroll_library_selected", "scroll_library_page", "scroll_library_bottom",
    "scroll_library_refusals_unchanged", "scroll_library_restored", "scroll_library_filtered", "scroll_library_clear",
)
ACTIONS = (
    ("focus_home", "focus", "home.music"), ("open_library", "invoke", "home.music"),
    ("search_empty", "set-value", "library.search"), ("search_clear", "set-value", "library.search"),
    ("select_song", "select", "library.song.1"), ("open_song", "invoke", "library.song.1"),
    ("focus_volume", "focus", "studio.volume"), ("set_volume", "range", "studio.volume"),
    ("volume_out_of_range", "range", "studio.volume"), ("disabled_pause", "invoke", "studio.pause"),
    ("open_source", "invoke", "studio.source"), ("select_note", "select", None),
    ("source_to_bottom", "scroll-percent", "source.notes"),
    ("source_reveal", "retained-scroll-item", "source-note"),
    ("source_one_row", "scroll", "source.notes"),
    ("source_to_top", "scroll-percent", "source.notes"),
    ("edit_note", "invoke", "source.action.edit"), ("set_velocity", "range", "source.field.velocity"),
    ("cancel_note", "invoke", "source.action.back"), ("reopen_note", "invoke", "source.action.edit"),
    ("cancel_reopened_note", "invoke", "source.action.back"), ("close_source", "invoke", "source.action.back"),
    ("stale_source_scroll_item", "retained-scroll-item", "source-note"),
    ("open_controls", "invoke", "studio.controls"), ("open_hud", "invoke", "studio.hud-settings"),
    ("move_hud", "invoke", "hud.right"), ("toggle_motion", "toggle", "hud.motion"),
    ("cancel_hud", "invoke", "hud.cancel"),
    ("play_clocked_transport", "invoke", "studio.play"),
    ("focus_scroll_home", "focus", "home.music"), ("open_scroll_library", "invoke", "home.music"),
    ("select_scroll_song", "select", "library.song.1"),
    ("library_one_page", "scroll", "library.list"),
    ("library_to_bottom", "scroll-percent", "library.list"),
    ("scroll_percent_out_of_range", "scroll-percent", "library.list"),
    ("scroll_horizontal_unsupported", "scroll-percent", "library.list"),
    ("library_reveal", "scroll-item", "library.song.1"),
    ("scroll_library_filter", "set-value", "library.search"),
    ("scroll_library_clear", "set-value", "library.search"),
    ("closed_library_scroll_item", "retained-scroll-item", "scroll-song"),
)
ACTION_OPS = {"focus", "invoke", "toggle", "select", "add-selection",
              "remove-selection", "set-value", "range", "scroll", "scroll-percent",
              "scroll-item", "retained-scroll-item"}
NEGATIVE = {
    **{key: ("System.Windows.Automation.ElementNotAvailableException",) for key in
       ("stale_home", "stale_song", "closed_first_root", "stale_hud", "closed_second_root",
        "stale_source_scroll_item", "closed_third_root", "closed_library_scroll_item")},
    "volume_out_of_range": ("System.ArgumentException", "System.ArgumentOutOfRangeException"),
    "disabled_pause": ("System.Windows.Automation.ElementNotEnabledException",),
    "scroll_percent_out_of_range": ("System.ArgumentException", "System.ArgumentOutOfRangeException"),
    "scroll_horizontal_unsupported": ("System.InvalidOperationException",),
}


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def parse_json(raw):
    def pairs(items):
        value = {}
        for key, item in items:
            require(key not in value, "duplicate JSON key")
            value[key] = item
        return value
    def nonfinite(value):
        raise ValueError("non-finite JSON number: " + value)
    return json.loads(raw, object_pairs_hook=pairs, parse_constant=nonfinite)


def number(value):
    return type(value) in (int, float) and math.isfinite(value)


def node_bounds(row):
    bounds = row.get("bounds")
    require(type(row.get("bounds_empty")) is bool and type(row.get("offscreen")) is bool,
            "UIA empty bounds state malformed")
    require(isinstance(bounds, list) and len(bounds) == 4 and all(number(v) for v in bounds)
            and bounds[2] >= 0 and bounds[3] >= 0, "UIA bounds malformed")
    if row["bounds_empty"]:
        require(row["offscreen"] and bounds == [0, 0, 0, 0],
                "UIA empty bounds are not canonical or are visible")
    if not row["offscreen"]:
        require(not row["bounds_empty"] and bounds[2] > 0 and bounds[3] > 0,
                "visible UIA node has no area")
    return bounds


def kept_scroll_item(row):
    captured = row.get("retained_scroll_item")
    patterns = row.get("patterns")
    require(type(captured) is bool and isinstance(patterns, list)
            and captured == (10017 in patterns), "UIA retained pattern acquisition differs")
    return captured


def tree(snapshot, pid):
    require(isinstance(snapshot, dict) and snapshot.get("process_id") == pid,
            "UIA tree process differs")
    rows = snapshot.get("nodes")
    require(isinstance(rows, list) and 2 <= len(rows) <= 512, "UIA tree bound differs")
    result, identities = {}, set()
    for row in rows:
        require(isinstance(row, dict), "UIA node is not an object")
        name, identity = row.get("automation_id"), row.get("runtime_id")
        require(isinstance(name, str) and 0 < len(name) <= 256 and name not in result,
                "UIA AutomationId is empty, large or duplicated")
        require(row.get("process_id") == pid and type(pid) is int and pid > 0,
                "UIA child escaped the owned process")
        require(isinstance(identity, list) and 2 <= len(identity) <= 16
                and all(type(v) is int for v in identity) and tuple(identity) not in identities,
                "UIA runtime identity duplicated or malformed")
        identities.add(tuple(identity))
        require(isinstance(row.get("name"), str) and 0 < len(row["name"]) <= 4096,
                "UIA accessible name is missing")
        require(type(row.get("control_type")) is int and 50000 <= row["control_type"] <= 50040,
                "UIA control role differs")
        for key in ("enabled", "focusable", "focused", "offscreen", "control", "content"):
            require(type(row.get(key)) is bool, "UIA state is not boolean: " + key)
        node_bounds(row)
        patterns = row.get("patterns")
        require(isinstance(patterns, list) and len(patterns) <= 32
                and len(patterns) == len(set(patterns))
                and all(type(v) is int and 10000 <= v <= 10100 for v in patterns),
                "UIA pattern inventory differs")
        if 10003 in patterns:
            value = row.get("range")
            require(isinstance(value, list) and len(value) == 5 and all(number(v) for v in value)
                    and value[1] <= value[0] <= value[2] and value[3] > 0 and value[4] > 0
                    and type(row.get("range_readonly")) is bool, "UIA range contract differs")
        if 10004 in patterns:
            value = row.get("scroll", {})
            require(set(value) == {axis + "_" + field for axis in ("horizontal", "vertical")
                                  for field in ("percent", "view_size", "scrollable")},
                    "UIA Scroll properties missing")
            for axis in ("horizontal", "vertical"):
                percent, size, available = (value[axis + "_" + field]
                                            for field in ("percent", "view_size", "scrollable"))
                require(number(percent) and number(size) and 0 <= size <= 100
                        and type(available) is bool
                        and (0 <= percent <= 100 and size < 100 if available
                             else percent == -1 and size == 100), "UIA Scroll axis contract differs")
            require(value["horizontal_scrollable"] is False, "unexpected horizontal scrolling")
        if 10015 in patterns:
            require(type(row.get("toggle")) is int and row["toggle"] in (0, 1, 2), "UIA toggle state differs")
        if 10002 in patterns:
            require(isinstance(row.get("value"), str) and type(row.get("value_readonly")) is bool,
                    "UIA Value contract differs")
        if 10010 in patterns:
            require(type(row.get("selected")) is bool and isinstance(row.get("selection_container"), str),
                    "UIA SelectionItem contract differs")
        if 10001 in patterns:
            require(isinstance(row.get("selection"), list) and len(row["selection"]) <= 256
                    and len(row["selection"]) == len(set(row["selection"]))
                    and type(row.get("multiple_selection")) is bool
                    and type(row.get("selection_required")) is bool, "UIA Selection contract differs")
        result[name] = row
    require("pianino.studio" in result and result["pianino.studio"]["control_type"] == 50033,
            "native provider root missing")
    for name, row in result.items():
        parent = row.get("parent")
        require(isinstance(parent, str) and parent != name, "UIA self parent")
        if name != "pianino.studio":
            require(parent in result, "UIA orphan node")
            chain = {name}
            while parent != "pianino.studio":
                require(parent not in chain and parent in result, "UIA parent cycle")
                chain.add(parent)
                parent = result[parent]["parent"]
        if "selection" in row:
            require(all(key in result and result[key].get("selected") is True
                        and result[key].get("selection_container") == name for key in row["selection"]),
                    "UIA selection escaped its container")
    require(isinstance(snapshot.get("focused"), str), "UIA focused element missing")
    return result


def checked_file(root, row, maximum):
    name = row.get("file")
    require(isinstance(name, str) and Path(name).name == name and name not in (".", ".."),
            "invalid UIA file path")
    path = root / name
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= maximum,
            "missing or large UIA evidence: " + name)
    data = path.read_bytes()
    require(sha256(data).hexdigest() == row.get("sha256"), "UIA evidence hash differs: " + name)
    if "bytes" in row:
        require(row["bytes"] == len(data), "UIA evidence length differs: " + name)
    return data


def observations(report, responses):
    commands = report["commands"]
    stages = report.get("observations")
    require(isinstance(stages, list) and [r.get("step") for r in stages] == list(STEPS),
            "UIA observations incomplete or reordered")
    pids = report.get("processes")
    require(isinstance(pids, list) and len(pids) == 3 and len(set(pids)) == 3
            and all(type(v) is int and v > 0 for v in pids), "UIA owned process inventory differs")
    views, last = {}, 0
    for i, row in enumerate(stages):
        ordinal = row.get("command")
        require(type(ordinal) is int and last < ordinal <= len(commands), "UIA snapshot order differs")
        last = ordinal
        command, reply = commands[ordinal - 1], responses[ordinal - 1]
        require(command["label"] == row["step"] and command["request"] == {"op":"snapshot"}
                and reply.get("ok") is True, "UIA observation is not an actual snapshot")
        process = 2 if row["step"].startswith("scroll_library_") else (0 if i < 6 else 1)
        views[row["step"]] = tree(reply["result"], pids[process])
        values = row.get("values", {})
        require(set(values) == {str(k) for k in METRICS}
                and all(type(v) is int for v in values.values())
                and values["0"] >= 0 and values["43"] == 0
                and (row["step"] in ("transport_playing", "transport_finished") or values["0"] == 0),
                "UIA unexpectedly played or changed metrics")
    def node(step, name, role, pattern):
        row = views[step].get(name, {})
        require(row.get("control_type") == role and pattern in row.get("patterns", []),
                "UIA required role/pattern missing: " + step + "/" + name)
        return row
    home = views["home_focus"]
    for tail in ("open", "new", "music", "versions", "controls", "recognition", "import"):
        button = node("home_focus", "home." + tail, 50000, 10000)
        require(button["enabled"] and button["focusable"] and not button["offscreen"], "home UIA unavailable")
    require(home["home.music"]["focused"], "actual UIA focus missing")
    node("library_open", "library.list", 50008, 10001)
    search = node("library_empty_search", "library.search", 50004, 10002)
    require(search["value"] == "неттакойкомпозиции" and not search["value_readonly"]
            and not any(k.startswith("library.song.") for k in views["library_empty_search"]),
            "UIA search did not filter")
    require(views["library_search_restored"]["library.search"]["value"] == "", "UIA clear did not restore search")
    song = node("library_selection", "library.song.1", 50007, 10010)
    require(song["selected"] and 10000 in song["patterns"]
            and views["library_selection"]["library.list"]["selection"] == ["library.song.1"],
            "UIA selection was not reflected by the real list")
    require("library.list" not in views["library_document_loaded"]
            and "studio.play" in views["library_document_loaded"]
            and stages[5]["values"]["70"] > 0, "UIA Invoke did not load the synthetic song")
    for step in ("studio_ready", "volume_changed", "invalid_actions_unchanged"):
        volume = node(step, "studio.volume", 50015, 10003)
        require(volume["range"][1:3] == [0,100] and not volume["range_readonly"], "volume range differs")
    require(views["studio_ready"]["studio.volume"]["focused"], "volume focus missing")
    require(views["volume_changed"]["studio.volume"]["range"][0] == 55
            and views["invalid_actions_unchanged"]["studio.volume"]["range"][0] == 55
            and views["invalid_actions_unchanged"]["studio.pause"]["enabled"] is False,
            "disabled/range refusal changed Studio state")
    node("source_open", "source.notes", 50008, 10001)
    original = node("source_draft", "source.field.velocity", 50015, 10003)["range"]
    edited = node("source_velocity_changed", "source.field.velocity", 50015, 10003)["range"]
    restored = node("source_original_restored", "source.field.velocity", 50015, 10003)["range"]
    require(original[1:3] == [1,127] and edited[0] == (64 if original[0] != 64 else 65)
            and restored == original, "UIA draft edit or Cancel did not restore velocity")
    for step in ("source_cancelled", "source_second_cancel"):
        require("source.notes" in views[step] and "source.field.velocity" not in views[step], "source draft remained open")
    require("source.notes" not in views["studio_after_source"], "source Back did not close")
    node("controls_open", "studio.hud-settings", 50000, 10000)
    node("hud_open", "hud.right", 50000, 10000)
    require(node("hud_draft", "hud.motion", 50002, 10015)["toggle"] == 0,
            "HUD motion toggle differs")
    for step, expected in (
        ("library_open", {190:1,192:1}), ("library_empty_search", {192:0}),
        ("library_search_restored", {192:1}), ("library_document_loaded", {190:0}),
        ("volume_changed", {717:55}), ("invalid_actions_unchanged", {717:55}),
        ("hud_open", {710:1,712:50,716:0}), ("hud_draft", {710:1,712:55,716:1}),
        ("hud_cancelled", {710:0,712:50,716:0,717:55})):
        actual = next(r["values"] for r in stages if r["step"] == step)
        require(all(actual[str(k)] == v for k,v in expected.items()), "native state differs: " + step)
    require("hud.right" not in views["hud_cancelled"], "HUD Cancel remained active")
    require(views["transport_playing"]["studio.pause"]["enabled"] is True
            and views["transport_playing"]["screen.status"]["name"] == "Воспроизведение"
            and views["transport_finished"]["studio.play"]["name"] == "Повторить"
            and views["transport_finished"]["studio.pause"]["enabled"] is False
            and views["transport_finished"]["screen.status"]["name"] == "Завершено",
            "last timer did not publish real UIA transport completion")
    transport = report.get("clocked_transport", {})
    require(set(transport) == {"duration_frames", "completed_frames"}
            and type(transport["duration_frames"]) is int
            and 0 < transport["duration_frames"] <= 4_800_000
            and type(transport["completed_frames"]) is int
            and transport["completed_frames"] == transport["duration_frames"]
                == next(r["values"]["0"] for r in stages if r["step"] == "transport_finished"),
            "clocked transport did not reach the native duration")
    scroll_observations(views)
    stage_values = {row["step"]: row["values"] for row in stages}
    before = stage_values["source_selected"]
    for step in ("source_scroll_bottom", "source_scroll_restored", "source_scroll_small", "source_scroll_top"):
        require(all(stage_values[step][str(k)] == before[str(k)] for k in (0,31,33,37,38,39,42,43,70)),
                "source scrolling changed cursor, velocity, history or edits: " + step)
    for step, total in (("scroll_library_open", COUNT), ("scroll_library_filtered", 1), ("scroll_library_clear", COUNT)):
        require(stage_values[step]["190"] == 1 and stage_values[step]["192"] == total,
                "scroll library native count differs: " + step)
    return views


def scroll_observations(views):
    short = views["library_selection"]["library.list"]
    require(10004 in short["patterns"] and short["scroll"]["vertical_percent"] == -1
            and not short["scroll"]["vertical_scrollable"], "single row unexpectedly scrollable")
    for prefix, container, first, top, bottom, restored, small in (
        ("source.", "source.notes", None, "source_selected", "source_scroll_bottom",
         "source_scroll_restored", "source_scroll_small"),
        ("library.", "library.list", "library.song.1", "scroll_library_selected", "scroll_library_bottom",
         "scroll_library_restored", "scroll_library_page")):
        initial = views[top][container]
        selection = initial["selection"]
        require(len(selection) == 1, "scroll fixture must start with one selection")
        first = first or selection[0]
        require(selection == [first] and 10004 in initial["patterns"]
                and initial["scroll"]["vertical_scrollable"] is True
                and initial["scroll"]["vertical_percent"] == 0, "scroll fixture is not at the top")
        original = views[top][first]
        require(10017 in original["patterns"] and not original["offscreen"], "ScrollItem unavailable")
        for step in (bottom, restored, small):
            listing, item = views[step][container], views[step][first]
            require(listing["selection"] == selection and item["selected"]
                    and item["runtime_id"] == original["runtime_id"]
                    and item["name"] == original["name"] and item["focused"] == original["focused"]
                    and 10017 in item["patterns"], "scroll changed selection, focus or item identity")
        require(views[bottom][container]["scroll"]["vertical_percent"] == 100
                and views[bottom][first]["offscreen"]
                and views[restored][container]["scroll"]["vertical_percent"] == 0
                and not views[restored][first]["offscreen"]
                and 0 < views[small][container]["scroll"]["vertical_percent"] < 100,
                "Scroll/SetScrollPercent/ScrollIntoView did not move the viewport")
    require(views["source_scroll_top"]["source.notes"]["selection"]
                == views["source_selected"]["source.notes"]["selection"]
            and views["source_scroll_top"]["source.notes"]["scroll"]["vertical_percent"] == 0,
            "source scroll did not return to its original selection")
    refused = views["scroll_library_refusals_unchanged"]
    bottom = views["scroll_library_bottom"]
    require(refused["library.list"]["scroll"] == bottom["library.list"]["scroll"]
            and refused["library.list"]["selection"] == ["library.song.1"]
            and f"library.song.{COUNT}" in bottom and not bottom[f"library.song.{COUNT}"]["offscreen"],
            "scroll refusals changed state or last row is missing")
    filtered = views["scroll_library_filtered"]["library.list"]
    require(filtered["scroll"]["vertical_percent"] == -1
            and not filtered["scroll"]["vertical_scrollable"]
            and filtered["selection"] == ["library.song.48"], "search did not reset the viewport")
    require(views["scroll_library_clear"]["library.list"]["scroll"]["vertical_scrollable"]
            and views["scroll_library_clear"]["library.search"]["value"] == "", "clear did not restore list")


def verify(path, exe, commit):
    path = Path(path)
    receipt = path if path.name == "accessibility-check.json" else path / "accessibility-check.json"
    root = receipt.parent
    require(receipt.is_file() and not receipt.is_symlink() and receipt.stat().st_size <= 1024*1024,
            "UIA receipt missing or too large")
    data = receipt.read_bytes()
    report = parse_json(data)
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit), "UIA source identity differs")
    require(report.get("exe_sha256") == sha256(Path(exe).read_bytes()).hexdigest(), "UIA executable differs")
    main = parse_json((root / "window-check.json").read_bytes())
    require(all(report.get(key) == main.get(key) for key in
                ("commit", "exe_sha256", "bank_sha256", "midi_sha256")), "UIA main proof identity differs")
    require(report.get("passed") is True and report.get("clean_exits") == 3
            and report.get("client_exit") == 0, "UIA scenario did not finish cleanly")
    require(all(report.get(key) is False for key in ("physical_input", "physical_sound", "physical_game",
            "narrator_manual", "shipped_managed_client")), "UIA proof scope differs")
    sources = report.get("source_files", [])
    require([r.get("file") for r in sources] == list(SOURCE_FILES), "UIA source manifest differs")
    for row in sources:
        source = ROOT / row["file"]
        require(source.is_file() and not source.is_symlink()
                and sha256(source.read_bytes()).hexdigest() == row.get("sha256"),
                "UIA source hash differs: " + row["file"])
    commands = report.get("commands")
    require(isinstance(commands, list) and 50 <= len(commands) <= 256, "UIA command bound differs")
    transcript = report.get("transcript", {})
    require(transcript.get("file") == "accessibility-client-transcript.jsonl", "UIA transcript missing")
    raw_lines = checked_file(root, transcript, 16*1024*1024).splitlines(keepends=True)
    require(len(raw_lines) == len(commands) + 1, "UIA transcript command count differs")
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    require(parse_json(raw_lines[0]) == ready and report.get("client") == ready, "UIA client is not MTA")
    responses, by_label = [], {}
    for i, (command, raw) in enumerate(zip(commands, raw_lines[1:])):
        require(command.get("ordinal") == i+1 and command.get("response_bytes") == len(raw)
                and command.get("response_sha256") == sha256(raw).hexdigest(), "UIA response binding differs")
        response = parse_json(raw)
        require(type(response.get("ok")) is bool and number(response.get("elapsed_ms"))
                and 0 <= response["elapsed_ms"] < 12000, "UIA call response malformed or timed out")
        request = command.get("request", {})
        require(request.get("op") in ACTION_OPS | {"bind","watch","snapshot","node","keep",
                "retained","point","events","unwatch","quit"}, "unknown UIA action")
        label = command.get("label")
        require(isinstance(label, str) and 0 < len(label) <= 80, "UIA command label malformed")
        if label in NEGATIVE:
            require(response["ok"] is False and response.get("error") in NEGATIVE[label]
                    and type(response.get("hresult")) is int and response["hresult"] < 0,
                    "UIA expected refusal missing: " + label)
        elif request["op"] != "snapshot":
            require(response["ok"] is True, "UIA command failed: " + label)
        if response["ok"] and request["op"] in {"bind", "node", "keep", "retained", "point"}:
            node_bounds(response.get("result", {}))
            if request["op"] == "keep":
                kept_scroll_item(response["result"])
        by_label.setdefault(label, []).append((command, response))
        responses.append(response)
    for label in NEGATIVE:
        require(len(by_label.get(label, [])) == 1, "UIA refusal not observed: " + label)
    retained_pairs = (
        ("retain_first_root", "closed_first_root", "pianino.studio", "first-root"),
        ("retain_home", "stale_home", "home.music", "home-control"),
        ("retain_song", "stale_song", "library.song.1", "library-song"),
        ("retain_second_root", "closed_second_root", "pianino.studio", "second-root"),
        ("retain_hud", "stale_hud", "hud.right", "hud-control"),
        ("retain_third_root", "closed_third_root", "pianino.studio", "third-root"),
    )
    for keep, expired, identity, key in retained_pairs:
        saved = by_label.get(keep, [])
        require(len(saved) == 1 and saved[0][0]["request"] == {"op":"keep", "id":identity, "key":key}
                and saved[0][1].get("ok") is True
                and saved[0][1]["result"].get("automation_id") == identity,
                "UIA retained identity not captured: " + keep)
        query = by_label[expired][0][0]
        require(query["request"] == {"op":"retained", "key":key}
                and query["ordinal"] > saved[0][0]["ordinal"],
                "UIA stale query substituted another retained element: " + expired)
    for keep, live, expired, key, pattern in (
        ("retain_source_note", "source_retained_offscreen", "stale_source_scroll_item", "source-note", r"source\.note\.\d+\.\d+"),
        ("retain_scroll_song", "library_retained_offscreen", "closed_library_scroll_item", "scroll-song", r"library\.song\.1")):
        saved, offscreen, stale = (by_label.get(label, []) for label in (keep, live, expired))
        require(len(saved) == len(offscreen) == len(stale) == 1, "retained ScrollItem proof missing")
        request, original = saved[0][0]["request"], saved[0][1]["result"]
        held = offscreen[0][1]["result"]
        require(set(request) == {"op", "id", "key"} and request["op"] == "keep" and request["key"] == key
                and re.fullmatch(pattern, request["id"]) and request["id"] == original["automation_id"]
                and original["retained_scroll_item"] is True
                and offscreen[0][0]["request"] == {"op":"retained", "key":key}
                and held["automation_id"] == original["automation_id"]
                and held["runtime_id"] == original["runtime_id"] and held["offscreen"] is True
                and held["selected"] is True and 10017 in held["patterns"]
                and stale[0][0]["request"] == {"op":"retained-scroll-item", "key":key}
                and saved[0][0]["ordinal"] < offscreen[0][0]["ordinal"] < stale[0][0]["ordinal"],
                "retained ScrollItem identity, live query or stale action differs")
    binds, subscriptions = by_label.get("bind", []), by_label.get("watch", [])
    require(len(binds) == len(subscriptions) == 3, "UIA root/subscription count differs")
    for (bound, reply), (watch, watched), pid in zip(binds, subscriptions, report.get("processes", [])):
        require(set(bound["request"]) == {"op","hwnd","pid"} and bound["request"]["op"] == "bind"
                and type(bound["request"]["hwnd"]) is int and bound["request"]["hwnd"] > 0
                and bound["request"]["pid"] == pid
                and reply["result"].get("process_id") == pid
                and reply["result"].get("automation_id") == "pianino.studio"
                and watch["request"] == {"op":"watch"} and watched["result"] is True
                and bound["ordinal"] < watch["ordinal"], "UIA root/subscription identity differs")
    actual = [c for c in commands if c["request"]["op"] in ACTION_OPS]
    require(len(actual) == len(ACTIONS), "UIA action count differs")
    for command, (label, op, identity) in zip(actual, ACTIONS):
        request = command["request"]
        require(command["label"] == label and request["op"] == op
                and (request.get("key" if op == "retained-scroll-item" else "id") == identity if identity else
                     re.fullmatch(r"source\.note\.\d+\.\d+", request.get("id", ""))),
                "UIA pattern action was replaced or reordered: " + label)
    require(by_label["set_volume"][0][0]["request"]["number"] == 55
            and by_label["volume_out_of_range"][0][0]["request"]["number"] == 101,
            "UIA requested volume values differ")
    require(by_label["search_empty"][0][0]["request"]["text"] == "неттакойкомпозиции"
            and by_label["search_clear"][0][0]["request"]["text"] == "", "UIA search text differs")
    for label, horizontal, vertical in (
        ("source_to_bottom", -1, 100), ("source_one_row", 2, 4), ("source_to_top", -1, 0),
        ("library_one_page", 2, 3), ("library_to_bottom", -1, 100),
        ("scroll_percent_out_of_range", -1, 101), ("scroll_horizontal_unsupported", 0, 0)):
        calls = by_label.get(label, [])
        require(len(calls) == 1 and calls[0][0]["request"].get("horizontal") == horizontal
                and calls[0][0]["request"].get("vertical") == vertical, "UIA scroll arguments differ: " + label)
    require(by_label["scroll_library_filter"][0][0]["request"]["text"] == FILTER_QUERY
            and by_label["scroll_library_clear"][0][0]["request"]["text"] == "", "UIA bounded list filter differs")
    require(commands[-1]["request"] == {"op":"quit"}, "UIA client did not quit")
    views = observations(report, responses)
    point = by_label.get("home_hit_test", [])
    require(len(point) == 1 and point[0][1]["result"]["automation_id"] == "home.music",
            "real UIA element-from-point differs")
    original = views["source_draft"]["source.field.velocity"]["range"][0]
    require(by_label["set_velocity"][0][0]["request"]["number"] == (64 if original != 64 else 65),
            "UIA requested velocity differs")
    events_count = 0
    for label in ("first_events", "second_events", "third_events"):
        calls = by_label.get(label, [])
        require(calls and all(c["request"] == {"op":"events"} for c,_ in calls), "UIA event calls missing")
        value = calls[-1][1]["result"]
        records = value.get("records", [])
        require(value.get("overflow") is False and 3 <= len(records) <= 512
                and {r.get("kind") for r in records} >= {"focus","structure","property"},
                "real UIA semantic events missing or flooded")
        for i, row in enumerate(records):
            require(row.get("ordinal") == i+1 and isinstance(row.get("automation_id"), str)
                    and type(row.get("event_id")) is int and 20000 <= row["event_id"] <= 20100
                    and type(row.get("property_id")) is int, "UIA event identity malformed")
        events_count += len(records)
    captures = report.get("captures", [])
    require([r.get("file") for r in captures] == list(frames), "UIA frame inventory differs")
    for row in captures:
        png = checked_file(root, row, 4*1024*1024)
        width, height, rgb = png_pixels(png, frame_size=(960,600))
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        require(row.get("width") == width and row.get("height") == height and row.get("dpi") == 96
                and row.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes"
                and row.get("colors") == len(colors) and len(colors) >= 8,
                "UIA native capture origin, geometry or pixels differ")
    protected = report.get("protected_files", [])
    require([r.get("file") for r in protected] == ["accessibility-library-index.pnlib",
            "accessibility-score.autoplay", "accessibility-input.mid"]
            + [name for name, _, _ in evidence_files()], "UIA protected file inventory differs")
    retained = []
    for row in protected:
        value = checked_file(root, row, 2*1024*1024)
        require(row.get("before_sha256") == row["sha256"] == row.get("after_sha256"),
                "UIA changed a protected input")
        retained.append(value)
    sys.path.insert(0, str(ROOT / ".github/scripts"))
    from rust_candidate_receipt import PROFILE, fixture_files
    fixture = {name:data for name,data in fixture_files().items() if name.startswith(PROFILE + "/Music/")}
    require(retained[0] == fixture[PROFILE + "/Music/music.pnlib"]
            and retained[1] == next(data for name,data in fixture.items() if name.endswith(".autoplay"))
            and sha256(retained[2]).hexdigest() == report["midi_sha256"], "UIA fixture bytes differ")
    require(retained[3:] == [data for _, _, data in evidence_files()], "UIA scroll fixture bytes differ")
    return dict(schema=SCHEMA, commit=commit, exe_sha256=report["exe_sha256"],
                commands=len(commands), observations=len(STEPS), semantic_events=events_count,
                patterns=["Invoke","Toggle","Value","RangeValue","Selection","SelectionItem","Scroll","ScrollItem"],
                negative_checks=len(NEGATIVE), captures=len(captures), clean_exits=3,
                scroll_fixture_songs=COUNT, protected_files=len(protected),
                clocked_transport=True, narrator_manual=False, passed=True,
                receipt_sha256=sha256(data).hexdigest())
