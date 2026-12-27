"""Independent bounded readback of the ordinary, unconfigured update page.

This reader executes neither the Windows application nor its settings model.
The four-process route proves local choices, cancellation and refused writes;
it does not claim a configured update source, a download or an installation.
"""
import argparse
import copy
from collections import Counter
import json
from pathlib import Path, PureWindowsPath
import re

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import ROOT, checked, digest, origin, sources as appearance_sources
from browser_receipt import png_pixels
from midi_output_receipt import snapshot_attempts

SCHEMA = "pianino.update-settings.native.v1"
SUBDIR = "update-settings"
CLASS = "Pianino.Neon.Updates"
CAPTION = "Pianino Studio · Обновления"
CI = 0x8181
SIZE = (720, 568)
MODE, CHECK, APPLY, CANCEL, MANAGER, INSTALL, RESTART = range(1001, 1008)
CURRENT, HELP, CHANNEL, OWNER, STATUS = range(1011, 1016)
CONTROL_IDS = (*range(201, 205), *range(1001, 1008), *range(1011, 1016))


def startup_contract(startup):
    require(isinstance(startup, dict)
            and set(startup) == {"phase", "timeout_ms", "startup_ms", "pid", "exit_code", "ready"}
            and startup["phase"] == "client-bootstrap"
            and startup["timeout_ms"] == 45000
            and type(startup["startup_ms"]) is int and 0 <= startup["startup_ms"] <= 45000
            and type(startup["pid"]) is int and startup["pid"] > 0
            and startup["exit_code"] is None and startup["ready"] is True,
            "update actual bounded UIA bootstrap")


def logfont_face(raw):
    """Read only LOGFONTW's bounded, NUL-terminated WCHAR face name.

    GetObjectW copies the complete structure, including unused array suffix
    bytes. They are not part of the string and need not be valid UTF-16.
    The actual name remains strictly decoded; no replacement or ignored error
    can turn an invalid visible font name into accepted evidence.
    """
    require(isinstance(raw, bytes) and len(raw) == 92, "exact LOGFONTW bytes required")
    face = raw[28:92]
    end = next((i for i in range(0, 64, 2) if face[i:i + 2] == b"\0\0"), None)
    require(end is not None, "LOGFONTW face lacks its bounded terminator")
    return face[:end].decode("utf-16le")


def native_update_png(raw):
    """The Updates dialog has native controls, not the Setup wizard layout.

    Selection highlights replace part of a combo's surface. Require the actual
    four dialog palette roles and a nonblank raster; wizard area ratios do not
    describe this different window. Ownership/text/geometry are checked apart.
    """
    require(len(raw) <= 4 << 20, "update captured PNG exceeds its bound")
    width, height, rgb = png_pixels(raw, SIZE)
    colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
    require(colors[(8, 9, 20)] > 1000 and colors[(20, 22, 43)] > 1000
            and colors[(43, 48, 75)] > 30 and colors[(68, 255, 223)] > 20
            and len(colors) >= 16 and colors.most_common(1)[0][1] < width * height * .97,
            "update native palette absent from pixels")
    return dict(width=width, height=height, colors=len(colors),
                background_pixels=colors[(8, 9, 20)], surface_pixels=colors[(20, 22, 43)],
                border_pixels=colors[(43, 48, 75)], accent_pixels=colors[(68, 255, 223)])


MODES = ("Загружать автоматически", "Только уведомлять", "Не проверять")
DESCRIPTIONS = (
    "При настроенном канале загружать обновления в фоне и устанавливать проверенный пакет при следующем запуске.",
    "При настроенном канале сообщать о новой версии. Загрузку и установку запускать вручную.",
    "Не проверять в фоне. Ручная проверка остаётся доступна.",
)
UNCONFIGURED = "Канал обновлений не настроен. Проверка и получение обновлений недоступны."
CHANNEL_TEXT = "Канал обновлений не настроен.\nПроверка, загрузка и установка сейчас недоступны."
OWNER_TEXT = "Мастер установки для этого запуска Studio не определён."
INVALID = "Файл update-settings.v1 повреждён или неизвестной версии. Исходный файл сохранён; выбор режима не перезаписан."
CHANGED = "Режим обновлений изменён в другом окне. Откройте настройки снова; ваш выбор не записан."
INITIAL_NOTICE = "Выберите режим и нажмите «Применить». «Отмена» закрывает окно без записи."
SAVED_NOTICE = "Режим обновлений сохранён."
UNKNOWN = b"PNUPREF2\x02future-mode"
FLAGS = ("physical_input", "physical_sound", "physical_game", "narrator_manual",
         "os_settings_changed", "physical_monitor_dpi", "network_check_exercised",
         "download_exercised", "installation_exercised", "manager_launch_exercised",
         "update_restart_exercised", "forced_update_success", "full_corpus", "user_playlist",
         "production_acceptance")
PROCESSES = ("first", "auto_restart", "notify_restart", "off_restart")
OPENINGS = (("initial", "first"), ("auto_restart", "auto_restart"),
            ("notify_restart", "notify_restart"), ("off_restart", "off_restart"),
            ("unknown", "off_restart"))
MAIN_KEYS = (0, 43, 120, 133, 139, 315)
# step, opening, draft, opened/saved mode, editable, dirty, saves, manual checks,
# storage error, actual disk (mode, revision), legacy mode, absent or unknown.
STAGES = (
    ("initial_open", "initial", 1, 1, 1, 0, 0, 0, 0, None),
    ("auto_draft", "initial", 0, 1, 1, 1, 0, 0, 0, None),
    ("auto_saved", "initial", 0, 0, 1, 0, 1, 0, 0, (0, 1)),
    ("cancel_draft", "initial", 1, 0, 1, 1, 1, 0, 0, (0, 1)),
    ("auto_restart", "auto_restart", 0, 0, 1, 0, 0, 0, 0, (0, 1)),
    ("notify_draft", "auto_restart", 1, 0, 1, 1, 0, 0, 0, (0, 1)),
    ("notify_saved", "auto_restart", 1, 1, 1, 0, 1, 0, 0, (1, 2)),
    ("notify_restart", "notify_restart", 1, 1, 1, 0, 0, 0, 0, (1, 2)),
    ("off_draft", "notify_restart", 2, 1, 1, 1, 0, 0, 0, (1, 2)),
    ("off_saved", "notify_restart", 2, 2, 1, 0, 1, 0, 0, (2, 3)),
    ("off_manual", "notify_restart", 2, 2, 1, 0, 1, 1, 0, (2, 3)),
    ("off_restart", "off_restart", 2, 2, 1, 0, 0, 0, 0, (2, 3)),
    ("conflict_draft", "off_restart", 1, 2, 1, 1, 0, 0, 0, 0),
    ("conflict_refused", "off_restart", 1, 2, 0, 1, 0, 0, 1, 0),
    ("unknown_open", "unknown", -1, -1, 0, 0, 0, 0, 1, "unknown"),
    ("unknown_apply_refused", "unknown", -1, -1, 0, 0, 0, 0, 1, "unknown"),
)
STAGE_MAP = {row[0]: row for row in STAGES}
FRAMES = {
    "updates-initial.png": "initial_open",
    "updates-notify-saved.png": "notify_saved",
    "updates-off-manual.png": "off_manual",
    "updates-source-conflict.png": "conflict_refused",
    "updates-unknown.png": "unknown_open",
}
STATIC_LABELS = {
    201: "Обновления", 202: "Pianino Studio 3.18.7 Rust", 203: "Режим обновлений",
    204: "Ручная проверка доступна во всех режимах.", CHECK: "Проверить сейчас",
    APPLY: "Применить", CANCEL: "Отмена", MANAGER: "Открыть мастер…",
    INSTALL: "Установить ZIP…", RESTART: "Перезапустить и обновить",
    CHANNEL: CHANNEL_TEXT, OWNER: OWNER_TEXT,
}
NATIVE_ACTIONS = (
    ("select_auto", "initial", MODE, 0), ("apply_auto", "initial", APPLY, None),
    ("select_cancelled_notify", "initial", MODE, 1), ("cancel_auto_draft", "initial", CANCEL, None),
    ("select_notify", "auto_restart", MODE, 1), ("apply_notify", "auto_restart", APPLY, None),
    ("close_notify", "auto_restart", CANCEL, None),
    ("select_off", "notify_restart", MODE, 2), ("apply_off", "notify_restart", APPLY, None),
    ("manual_off", "notify_restart", CHECK, None), ("close_off", "notify_restart", CANCEL, None),
    ("select_stale_notify", "off_restart", MODE, 1), ("apply_stale", "off_restart", APPLY, None),
    ("close_conflict", "off_restart", CANCEL, None),
    ("disabled_unknown_apply", "unknown", APPLY, None), ("close_unknown", "unknown", CANCEL, None),
)
ACTION_COUNTS = (0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15)


def settings(mode, revision=0):
    """Exact fixture bytes; revision zero is the retained legacy writer only."""
    require(type(mode) is int and mode in range(3), "invalid update mode")
    require(type(revision) is int and 0 <= revision < (1 << 64) - 1, "invalid update revision")
    return (b"PNUPREF1" + bytes((mode,)) if revision == 0 else
            b"PNUPREF2" + bytes((mode,)) + revision.to_bytes(8, "little"))


FILES = {
    "auto-saved.v1": settings(0, 1), "auto-cancelled.v1": settings(0, 1),
    "auto-restarted.v1": settings(0, 1), "notify-saved.v1": settings(1, 2),
    "notify-restarted.v1": settings(1, 2), "off-saved.v1": settings(2, 3),
    "off-checked.v1": settings(2, 3), "off-restarted.v1": settings(2, 3),
    "competing-before.v1": settings(0), "competing-after.v1": settings(0),
    "unknown-before.v1": UNKNOWN, "unknown-after.v1": UNKNOWN,
}


def sources():
    return tuple(dict.fromkeys((*appearance_sources(),
        "rust/baseline/tools/update_settings_window.py",
        "rust/baseline/tools/update_settings_receipt.py",
        "rust/baseline/tools/recognition_window.py",
        "rust/baseline/tools/midi_output_receipt.py",
        ".github/workflows/pianino-update-settings-focused.yml")))


def disk(value):
    raw = (None if value is None else UNKNOWN if value == "unknown" else
           settings(*value) if isinstance(value, tuple) else settings(value))
    return dict(exists=raw is not None, bytes=0 if raw is None else len(raw),
                sha256=None if raw is None else digest(raw), hex=None if raw is None else raw.hex())


def metrics(stage):
    _, _, draft, saved, editable, dirty, saves, checks, error, _ = stage
    return {str(k): v for k, v in enumerate(
        (1, editable, draft, saved, dirty, saves, checks, error, 96, 100, 3, int(saved != 2)), 1)}


def stage_labels(stage):
    step, _, draft, saved, editable, _, _, _, _, _ = stage
    current = ("Сохранённый режим: недоступен" if saved < 0 else
               ("Сохранённый режим: " if editable else "При открытии: ") + MODES[saved])
    help_text = INVALID if saved < 0 else CHANGED if not editable else DESCRIPTIONS[draft]
    if step == "off_manual":
        status = UNCONFIGURED
    elif step in ("auto_saved", "notify_saved", "off_saved"):
        status = SAVED_NOTICE
    elif step == "conflict_refused":
        status = CHANGED
    elif saved < 0:
        status = INVALID
    elif step.endswith("draft"):
        status = ""
    else:
        status = INITIAL_NOTICE
    return {**STATIC_LABELS, MODE: "" if draft < 0 else MODES[draft],
            CURRENT: current, HELP: help_text, STATUS: status}


def panel_contract(panel, stage, opening, process):
    require(isinstance(panel, dict) and panel.get("class") == CLASS
            and panel.get("caption") == CAPTION and panel.get("pid") == process["pid"]
            and panel.get("hwnd") == opening["panel_hwnd"]
            and panel.get("hwnd") != process["hwnd"]
            and panel.get("owner_hwnd") == process["hwnd"]
            and panel.get("visible") is True and panel.get("client") == list(SIZE)
            and panel.get("dpi") == 96, "update native panel ownership/geometry")
    values = panel.get("values")
    require(isinstance(values, dict) and set(values) == {str(k) for k in range(1, 13)}
            and all(type(v) is int for v in values.values()) and values == metrics(stage),
            "update observed metrics: " + stage[0])
    require(panel.get("combo_items") == list(MODES)
            and type(panel.get("combo_selection")) is int
            and panel["combo_selection"] == stage[2], "update actual combo readback")
    controls = panel.get("controls")
    require(isinstance(controls, dict) and set(controls) == {str(k) for k in CONTROL_IDS},
            "update native child inventory")
    require(panel.get("child_inventory") == sorted(CONTROL_IDS), "update actual immediate-child inventory")
    labels, rectangles, handles = stage_labels(stage), [], set()
    for ident in CONTROL_IDS:
        control = controls[str(ident)]
        expected_class = "combobox" if ident == MODE else "button" if 1002 <= ident <= 1007 else "static"
        require(isinstance(control, dict) and type(control.get("hwnd")) is int
                and control["hwnd"] > 0 and control["hwnd"] not in handles
                and control.get("pid") == process["pid"]
                and control.get("class", "").lower() == expected_class
                and control.get("visible") is True and type(control.get("enabled")) is bool
                and control.get("text") == labels[ident], "update child identity/text: " + str(ident))
        handles.add(control["hwnd"])
        enabled = (bool(stage[4]) if ident == MODE else
                   bool(stage[4] and (stage[5] or stage[9] is None)) if ident == APPLY else
                   False if ident in (MANAGER, INSTALL, RESTART) else True)
        require(control["enabled"] == enabled, "update child availability: " + str(ident))
        bounds = control.get("rect")
        require(isinstance(bounds, list) and len(bounds) == 4
                and all(type(v) is int for v in bounds), "update child rectangle type")
        x, y, right, bottom = bounds
        require(0 <= x < right <= SIZE[0] and 0 <= y < bottom <= SIZE[1], "update child outside client")
        require(all(max(x, a) >= min(right, c) or max(y, b) >= min(bottom, d)
                    for a, b, c, d in rectangles), "update native children overlap")
        rectangles.append(bounds)
        measured = control.get("measured")
        require(isinstance(measured, list) and len(measured) == 2
                and all(type(v) is int and v >= 0 for v in measured)
                and measured[0] <= right - x - (24 if ident == MODE else 8 if expected_class == "button" else 0)
                and measured[1] <= bottom - y, "update native text exceeds control")
        font = control.get("font", {})
        require(type(font.get("height")) is int and -96 <= font["height"] < 0
                and isinstance(font.get("face"), str) and 0 < len(font["face"]) <= 32,
                "update native font readback")


def search_edit_ready(nodes):
    field = nodes.get("controls.find", {})
    return (field.get("control_type") == 50004 and field.get("enabled") is True
            and field.get("offscreen") is False and field.get("value_readonly") is False
            and isinstance(field.get("value"), str) and 10002 in field.get("patterns", []))


def transcript(root, report, processes):
    raw = checked(root, report.get("transcript", {}), 8 << 20)
    lines = raw.splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    commands = report.get("commands")
    startup_contract(report.get("client_startup"))
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    require(isinstance(commands, list) and 1 <= len(commands) <= 256
            and len(replies) == len(commands) + 1 and replies[0] == ready
            and report.get("client") == ready and report.get("client_exit") == 0,
            "update real UIA client transcript")
    names, actions, bound, command_owner = set(), [], None, {}
    for index, (command, reply) in enumerate(zip(commands, replies[1:]), 1):
        label, request = command.get("label"), command.get("request", {})
        require(command.get("ordinal") == index and isinstance(label, str) and label not in names
                and command.get("response_bytes") == len(lines[index])
                and command.get("response_sha256") == digest(lines[index]), "update UIA reply binding")
        names.add(label)
        operation = request.get("op")
        require(operation in ("bind", "snapshot", "invoke", "set-value", "quit"), "update unexpected UIA operation")
        if operation != "snapshot":
            require(reply.get("ok") is True, "update UIA action failed; actions cannot be retried")
        if operation == "bind":
            bound = next((p for p in processes.values() if p["pid"] == request.get("pid")), None)
            require(bound is not None and request == dict(op="bind", pid=bound["pid"], hwnd=bound["hwnd"]),
                    "update UIA bind escaped owned process")
            require(reply.get("result", {}).get("process_id") == bound["pid"]
                    and reply["result"].get("automation_id") == "pianino.studio",
                    "update bind did not return the actual Studio provider")
        elif operation in ("invoke", "set-value"):
            require(set(request) == {"op", "id", "text", "number"} and request.get("number") == 0,
                    "update UIA action carried unrelated parameters")
        elif operation == "quit":
            require(request == dict(op="quit"), "update UIA quit parameters")
        require(bound is not None, "update UIA operation before binding")
        command_owner[index] = bound["label"]
        if operation != "snapshot":
            actions.append((label, operation, request.get("id"), request.get("text")))
    expected = []
    for label, process_label in OPENINGS:
        if label != "unknown":
            expected.extend(((process_label + "_bind", "bind", None, None),
                             (process_label + "_controls", "invoke", "home.controls", "")))
        expected.extend(((label + "_find", "invoke", "controls.find", ""),
                         (label + "_query", "set-value", "controls.find", "обновления"),
                         (label + "_open", "invoke", "controls.open-updates", "")))
    expected.append(("client_quit", "quit", None, None))
    require(actions == expected and commands[-1]["request"] == dict(op="quit"), "update settings-search action coverage")
    transient = snapshot_attempts(commands, replies[1:])
    return commands, replies, command_owner, transient


def verify_report(root, report, exe, bank, commit, require_main_window=False):
    require(re.fullmatch(r"[0-9a-f]{40}", commit) and report.get("schema") == SCHEMA
            and report.get("commit") == commit and report.get("passed") is True
            and report.get("cleanup_errors") == []
            and type(report.get("duration_ms")) is int and 0 < report["duration_ms"] <= 190000
            and all(report.get(flag) is False for flag in FLAGS), "update receipt scope/schema")
    bound = origin(root, report, exe, bank, commit)
    require(not require_main_window or bound, "update focused route cannot impersonate full main proof")
    source_rows = report.get("source_files", [])
    require([r.get("file") for r in source_rows] == list(sources()), "update source closure")
    for row in source_rows:
        path = ROOT / row["file"]
        require(path.is_file() and not path.is_symlink(), "update source file missing")
        raw = path.read_bytes()
        require(row.get("bytes") == len(raw) and row.get("sha256") == digest(raw), "update source differs: " + row["file"])
    owners = report.get("processes", [])
    require([p.get("label") for p in owners] == list(PROCESSES)
            and len({p.get("pid") for p in owners}) == 4, "update process restart coverage")
    processes = {p["label"]: p for p in owners}
    profile = None
    for process in owners:
        require(all(type(process.get(key)) is int and process[key] > 0 for key in ("pid", "hwnd"))
                and process.get("ci") is True and process.get("window_pid") == process["pid"]
                and process.get("process_handle_pid") == process["pid"]
                and process.get("window_class") == "Pianino.Neon.Preview.M1"
                and process.get("image_sha256") == report["exe_sha256"], "update retained process owner")
        image, launch = PureWindowsPath(process["image_path"]), PureWindowsPath(process["argv"][0])
        require(image.is_absolute() and image == launch and image.parent == PureWindowsPath(process["cwd"])
                and process["argv"][1:] == ["--ci", "--extended-keys", process["bank_path"]]
                and PureWindowsPath(process["bank_path"]).is_absolute(), "update ordinary process invocation")
        selected = PureWindowsPath(process["profile_path"])
        local = PureWindowsPath(process["local_app_data"])
        require(selected.is_absolute() and selected.name == "update-settings.v1" and local.is_absolute()
                and local in selected.parents and image.parent not in selected.parents,
                "update profile is not isolated from executable")
        profile = selected if profile is None else profile
        require(selected == profile, "update restart silently switched profiles")
    require(report.get("clean_exits") == 4 and report.get("process_exits") == [
        dict(label=p["label"], pid=p["pid"], hwnd=p["hwnd"], code=0) for p in owners], "update clean process exits")
    commands, replies, command_owner, transient = transcript(root, report, processes)
    openings = report.get("openings", [])
    require([(r.get("label"), r.get("process")) for r in openings] == list(OPENINGS), "update page opening coverage")
    opening_map = {r["label"]: r for r in openings}
    for opening in openings:
        process = processes[opening["process"]]
        editable, set_value = opening.get("editable_command"), opening.get("set_value_command")
        query, invoked = opening.get("query_command"), opening.get("invoke_command")
        require(all(type(value) is int for value in (editable, set_value, query, invoked))
                and 1 <= editable < set_value < query < invoked <= len(commands)
                and command_owner[query] == command_owner[invoked] == process["label"]
                and commands[query - 1]["label"].startswith(opening["label"] + "_search_snapshot_")
                and commands[invoked - 1]["label"] == opening["label"] + "_open"
                and commands[invoked - 1]["request"]["id"] == "controls.open-updates"
                and type(opening.get("panel_hwnd")) is int and opening["panel_hwnd"] > 0,
                "update page is not bound to actual settings-search invocation")
        require(command_owner[editable] == command_owner[set_value] == process["label"]
                and commands[editable - 1]["label"].startswith(opening["label"] + "_find_snapshot_")
                and commands[set_value - 1]["label"] == opening["label"] + "_query"
                and search_edit_ready(tree(replies[editable]["result"], process["pid"])),
                "update SetValue did not wait for the current editable search provider")
        nodes = tree(replies[query]["result"], process["pid"])
        result = nodes.get("controls.open-updates", {})
        require(nodes.get("controls.find", {}).get("value") == "обновления"
                and nodes["controls.find"].get("enabled") is True
                and 10002 in nodes["controls.find"].get("patterns", [])
                and result.get("enabled") is True and result.get("offscreen") is False
                and 10000 in result.get("patterns", [])
                and result.get("name") == "Обновления"
                and opening.get("search_values") == {"132": 0, "133": 1, "135": 1, "136": 1, "137": 7, "139": 0},
                "update search did not expose exactly the real update destination")
    observations = report.get("observations", [])
    require([r.get("step") for r in observations] == [s[0] for s in STAGES], "update observation coverage")
    observed = {}
    for row, stage, action_count in zip(observations, STAGES, ACTION_COUNTS):
        opening = opening_map[stage[1]]
        process = processes[opening["process"]]
        require(row.get("opening") == stage[1] and row.get("process") == process["label"]
                and row.get("native_actions") == action_count
                and row.get("disk") == disk(stage[9]) and row.get("writing_exists") is False
                and row.get("main_values") == {"0": 0, "43": 0, "120": 1, "133": 0, "139": 0, "315": 1},
                "update local file/transport observation: " + stage[0])
        panel_contract(row.get("panel"), stage, opening, process)
        observed[stage[0]] = row
    actions = report.get("native_actions", [])
    require(len(actions) == len(NATIVE_ACTIONS), "update native action count")
    selections = {"initial": 1, "auto_restart": 0, "notify_restart": 1, "off_restart": 2, "unknown": -1}
    for index, (action, expected) in enumerate(zip(actions, NATIVE_ACTIONS), 1):
        label, opened, control, target = expected
        opening, process = opening_map[opened], processes[opening_map[opened]["process"]]
        require(action.get("ordinal") == index and action.get("label") == label
                and action.get("opening") == opened and action.get("pid") == process["pid"]
                and action.get("panel_hwnd") == opening["panel_hwnd"] and action.get("control_id") == control
                and type(action.get("control_hwnd")) is int and action["control_hwnd"] > 0
                and action.get("physical") is False, "update native action ownership/order")
        original = next(r["panel"]["controls"][str(control)]["hwnd"] for r in observations if r["opening"] == opened)
        require(action["control_hwnd"] == original, "update action changed native child")
        if target is not None:
            before = selections[opened]
            require(abs(before - target) == 1 and action.get("message") == "WM_KEYDOWN/WM_KEYUP"
                    and action.get("key") == (0x28 if target > before else 0x26)
                    and action.get("before") == before and action.get("after") == target
                    and action.get("draft_after") == target and action.get("enabled") is True,
                    "update choice did not use the real combo keyboard path")
            selections[opened] = target
        else:
            require(action.get("message") == "BM_CLICK"
                    and action.get("enabled") is (label != "disabled_unknown_apply"),
                    "update button path/disabled refusal")
    closing = report.get("closings", [])
    require([r.get("opening") for r in closing] == [r[0] for r in OPENINGS], "update Cancel coverage")
    for row, (opened, _), mode in zip(closing, OPENINGS, ((0, 1), (1, 2), (2, 3), 0, "unknown")):
        require(row.get("closed") is True and row.get("panel_hwnd") == opening_map[opened]["panel_hwnd"]
                and row.get("disk") == disk(mode) and row.get("writing_exists") is False,
                "update Cancel changed persisted choice or kept window open")
    require(report.get("external_writes") == [
        dict(label="competing_writer", after_step="off_restart", before=disk((2, 3)), after=disk(0)),
        dict(label="unknown_writer", after_step="conflict_refused", before=disk(0), after=disk("unknown"))],
        "update competing/unknown fixture writer sequence")
    rows = report.get("files", [])
    require([r.get("file") for r in rows] == list(FILES), "update retained preference inventory")
    for row in rows:
        require(checked(root, row, 64) == FILES[row["file"]], "update retained preference bytes")
    captures = report.get("captures", [])
    require([r.get("file") for r in captures] == list(FRAMES), "update capture inventory")
    for capture in captures:
        stage = FRAMES[capture["file"]]
        row = observed[stage]
        raw = checked(root, capture, 4 << 20)
        width, height, rgb = png_pixels(raw, SIZE)
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        require(capture.get("step") == stage and capture.get("pid") == row["panel"]["pid"]
                and capture.get("hwnd") == row["panel"]["hwnd"]
                and capture.get("width") == width and capture.get("height") == height
                and capture.get("colors") == len(colors) and len(colors) >= 8
                and capture.get("capture_flags") in (1, 3)
                and capture.get("capture") == "PrintWindow/owned native update settings dialog"
                and capture.get("foreground") is True and capture.get("same_owner_capture") is True,
                "update capture is not bound to the observed native page")
        require(capture.get("theme") in ("neon", "system-high-contrast"), "update unknown captured theme")
        if capture["theme"] == "neon":
            native_update_png(raw)
    return dict(schema=SCHEMA, commit=commit, exe_sha256=report["exe_sha256"],
                bank_sha256=report["bank_sha256"],
                observations=len(STAGES), native_actions=len(NATIVE_ACTIONS), mode_restarts=3,
                captures=len(FRAMES), retained_preferences=len(FILES), clean_exits=4,
                transient_snapshot_reads=transient, main_window_bound=bound, passed=True)


def report_path(path):
    path = Path(path)
    return path if path.name == "check.json" else path / "check.json"


def verify(path, exe, bank, commit, *, require_main_window=False):
    path = report_path(path)
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 4 << 20,
            "update receipt missing/oversized")
    raw = path.read_bytes()
    result = verify_report(path.parent, parse_json(raw), exe, bank, commit, require_main_window)
    return dict(result, receipt_sha256=digest(raw))


def rejected(call, case):
    try:
        call()
    except (ValueError, AssertionError, KeyError, TypeError):
        return dict(case=case, rejected=True)
    raise AssertionError("update reader accepted negative control: " + case)


def negative_controls(path, exe, bank, commit):
    path = report_path(path)
    original = parse_json(path.read_bytes())
    verify_report(path.parent, original, exe, bank, commit)
    cases = []
    mutations = {
        "wrong_destination": lambda r: r["openings"][0]["search_values"].update({"137": 6}),
        "wrong_child_owner": lambda r: r["observations"][0]["panel"]["controls"]["1001"].update(pid=1),
        "wrong_panel_owner": lambda r: r["observations"][0]["panel"].update(owner_hwnd=1),
        "automatic_not_restarted": lambda r: r["observations"][4]["panel"]["values"].update({"4": 1}),
        "save_retained_legacy_revision": lambda r: r["observations"][2].update(disk=disk(0)),
        "save_reused_old_revision": lambda r: r["observations"][6].update(disk=disk((1, 1))),
        "off_draft_scheduled_too_early": lambda r: r["observations"][8]["panel"]["values"].update({"12": 0}),
        "manual_off_skipped": lambda r: r["observations"][10]["panel"]["values"].update({"7": 0}),
        "manual_false_success": lambda r: r["observations"][10]["panel"]["controls"]["1015"].update(text="Обновлений нет"),
        "cancel_overwrote_auto": lambda r: r["closings"][0].update(disk=disk(1)),
        "stale_apply_overwrote_foreign": lambda r: r["observations"][13].update(disk=disk(1)),
        "unknown_became_editable": lambda r: r["observations"][14]["panel"]["values"].update({"2": 1}),
        "unknown_replaced": lambda r: r["observations"][15].update(disk=disk(1)),
        "manager_enabled": lambda r: r["observations"][0]["panel"]["controls"]["1005"].update(enabled=True),
        "synthetic_selection": lambda r: r["native_actions"][0].update(message="CB_SETCURSEL/WM_COMMAND"),
        "wrong_source": lambda r: r["source_files"][0].update(sha256="0" * 64),
        "capture_wrong_window": lambda r: r["captures"][0].update(hwnd=1),
        "missing_restart": lambda r: r["processes"].pop(),
        "network_claim": lambda r: r.update(network_check_exercised=True),
        "missing_bootstrap": lambda r: r.pop("client_startup"),
        "overdue_bootstrap": lambda r: r["client_startup"].update(startup_ms=45001),
        "unready_bootstrap": lambda r: r["client_startup"].update(ready=False),
    }
    for name, mutate in mutations.items():
        value = copy.deepcopy(original)
        mutate(value)
        cases.append(rejected(lambda: verify_report(path.parent, value, exe, bank, commit), name))
    return cases


def self_test():
    """Parser contracts only; synthetic records never count as native evidence."""
    tests = []
    editable = dict(control_type=50004, enabled=True, offscreen=False, value_readonly=False,
                    value="", patterns=[10002])
    require(search_edit_ready({"controls.find": editable}), "editable search readiness")
    tests.append("current_edit_provider_ready")
    for label, update in (("old_button", {"control_type": 50000, "patterns": [10000]}),
                          ("read_only", {"value_readonly": True}), ("disabled", {"enabled": False}),
                          ("hidden", {"offscreen": True}), ("missing_value", {"value": None}),
                          ("missing_pattern", {"patterns": []})):
        require(not search_edit_ready({"controls.find": {**editable, **update}}),
                "search readiness accepted " + label)
        tests.append("search_readiness_reject_" + label)
    bootstrap = dict(phase="client-bootstrap", timeout_ms=45000, startup_ms=1234,
                     pid=123, exit_code=None, ready=True)
    startup_contract(bootstrap)
    tests.append("bootstrap_positive")
    for label, update in (("deadline", {"startup_ms": 45001}),
                          ("ready", {"ready": False}), ("pid", {"pid": 0}),
                          ("exit", {"exit_code": 1}), ("timeout", {"timeout_ms": 12000})):
        rejected(lambda: startup_contract({**bootstrap, **update}), "bootstrap_" + label)
        tests.append("reject_bootstrap_" + label)
    for name in ("Manrope", "Шрифт", "Face \U0001d11e", "A" * 31, ""):
        field = name.encode("utf-16le") + b"\0\0"
        # An unpaired surrogate deliberately follows the string terminator.
        suffix = (b"\x00\xd8" * 32)[:64 - len(field)]
        require(logfont_face(bytes(28) + field + suffix) == name,
                "LOGFONTW terminated name or unused suffix differs")
        tests.append("logfont_terminated_" + repr(name))
    for label, raw in (
        ("short_structure", bytes(91)),
        ("long_structure", bytes(93)),
        ("wrong_type", "0" * 92),
        ("missing_terminator", bytes(28) + b"A\0" * 32),
        ("invalid_prefix", bytes(28) + b"\x00\xd8\0\0" + bytes(60)),
    ):
        rejected(lambda: logfont_face(raw), "logfont_" + label)
        tests.append("reject_logfont_" + label)
    for mode in range(3):
        require(settings(mode) == b"PNUPREF1" + bytes((mode,)), "update codec fixture")
        revision = mode + 1
        require(settings(mode, revision) == b"PNUPREF2" + bytes((mode,))
                + revision.to_bytes(8, "little"), "update explicit Save revision")
        tests.extend(("legacy_mode_bytes_" + str(mode), "saved_revision_" + str(revision)))
    for bad in (-1, 3, True, "1"):
        rejected(lambda: settings(bad), "mode_type")
        tests.append("invalid_mode_" + repr(bad))
    for bad in (-1, True, "1", (1 << 64) - 1, 1 << 64):
        rejected(lambda: settings(0, bad), "revision_type")
        tests.append("invalid_revision_" + repr(bad))
    require(disk((0, 1)) != disk(0) and disk((1, 2)) != disk((1, 1))
            and disk((2, 3))["bytes"] == 17 and len(UNKNOWN) != 17,
            "Save revision or unknown-length discriminator lost")
    tests.append("exact_save_revision_discriminators")
    require(metrics(STAGE_MAP["off_draft"])["12"] == 1
            and metrics(STAGE_MAP["off_saved"])["12"] == 0
            and stage_labels(STAGE_MAP["off_manual"])[STATUS] == UNCONFIGURED,
            "update draft versus manual policy contract")
    require(stage_labels(STAGE_MAP["conflict_refused"])[HELP] == CHANGED
            and stage_labels(STAGE_MAP["unknown_open"])[HELP] == INVALID
            and FILES["competing-before.v1"] == FILES["competing-after.v1"]
            and FILES["unknown-before.v1"] == FILES["unknown-after.v1"],
            "update refusal byte contracts")
    tests.extend(("draft_policy_is_not_saved", "manual_off_is_unconfigured", "refusal_bytes"))
    # Parser-only records check the independent geometry/ownership and refusal
    # predicates. They contain no PNG, process or UIA transcript and cannot be
    # submitted to verify_report as evidence of a Windows execution.
    process = dict(pid=731, hwnd=100)
    opening = dict(panel_hwnd=101)
    boxes = {
        201: [20, 12, 700, 38], 202: [20, 44, 700, 66], 203: [20, 130, 700, 152],
        204: [250, 304, 700, 340], CHANNEL: [20, 74, 700, 118], MODE: [20, 158, 700, 180],
        HELP: [20, 200, 700, 258], CURRENT: [20, 266, 700, 288], CHECK: [20, 304, 240, 340],
        OWNER: [20, 352, 700, 396], MANAGER: [20, 406, 210, 442], INSTALL: [222, 406, 412, 442],
        RESTART: [424, 406, 700, 442], STATUS: [20, 452, 700, 502],
        CANCEL: [402, 516, 538, 552], APPLY: [550, 516, 700, 552],
    }

    def specimen(stage):
        controls = {}
        for ident, label in stage_labels(stage).items():
            enabled = (bool(stage[4]) if ident == MODE else
                       bool(stage[4] and (stage[5] or stage[9] is None)) if ident == APPLY else
                       ident not in (MANAGER, INSTALL, RESTART))
            controls[str(ident)] = dict(hwnd=200 + ident, pid=process["pid"],
                **{"class": "ComboBox" if ident == MODE else "Button" if 1002 <= ident <= 1007 else "Static"},
                visible=True, enabled=enabled, text=label, rect=boxes[ident],
                measured=[1, 1] if label else [0, 0], font=dict(height=-14, face="Segoe UI"))
        return dict(**{"class": CLASS}, caption=CAPTION, pid=process["pid"], hwnd=opening["panel_hwnd"],
            owner_hwnd=process["hwnd"], visible=True, client=list(SIZE), dpi=96,
            values=metrics(stage), combo_items=list(MODES), combo_selection=stage[2],
            child_inventory=sorted(CONTROL_IDS), controls=controls)

    for stage in STAGES:
        panel_contract(specimen(stage), stage, opening, process)
        tests.append("parser_panel_" + stage[0])
    mutations = (
        ("foreign_owner", "initial_open", lambda p: p.update(owner_hwnd=999)),
        ("foreign_child", "initial_open", lambda p: p["controls"]["1001"].update(pid=999)),
        ("hidden_child", "initial_open", lambda p: p["controls"]["1002"].update(visible=False)),
        ("extra_child", "initial_open", lambda p: p["child_inventory"].append(1008)),
        ("duplicate_hwnd", "initial_open", lambda p: p["controls"]["1002"].update(hwnd=p["controls"]["1001"]["hwnd"])),
        ("clipped_notice", "initial_open", lambda p: p["controls"]["1015"].update(measured=[680, 51])),
        ("outside_client", "initial_open", lambda p: p["controls"]["1003"].update(rect=[550, 516, 721, 552])),
        ("overlapping_controls", "initial_open", lambda p: p["controls"]["1003"].update(rect=[400, 516, 700, 552])),
        ("missing_font", "initial_open", lambda p: p["controls"]["1002"]["font"].update(height=0)),
        ("manager_available", "initial_open", lambda p: p["controls"]["1005"].update(enabled=True)),
        ("missing_first_apply", "initial_open", lambda p: p["controls"]["1003"].update(enabled=False)),
        ("clean_apply_enabled", "auto_restart", lambda p: p["controls"]["1003"].update(enabled=True)),
        ("wrong_combo_order", "initial_open", lambda p: p.update(combo_items=list(reversed(MODES)))),
        ("off_draft_applied_policy", "off_draft", lambda p: p["values"].update({"12": 0})),
        ("manual_skipped", "off_manual", lambda p: p["values"].update({"7": 0})),
        ("manual_reports_update_success", "off_manual", lambda p: p["controls"]["1015"].update(text="Обновлений нет")),
        ("conflict_overwrites_current", "conflict_refused", lambda p: p["values"].update({"4": 1})),
        ("conflict_hides_explanation", "conflict_refused", lambda p: p["controls"]["1012"].update(text=DESCRIPTIONS[1])),
        ("unknown_becomes_selected", "unknown_open", lambda p: p.update(combo_selection=1)),
        ("unknown_can_apply", "unknown_apply_refused", lambda p: p["controls"]["1003"].update(enabled=True)),
        ("bool_metric", "initial_open", lambda p: p["values"].update({"1": True})),
    )
    for name, step, mutate in mutations:
        stage = STAGE_MAP[step]
        value = specimen(stage)
        mutate(value)
        rejected(lambda: panel_contract(value, stage, opening, process), name)
        tests.append("reject_" + name)
    return dict(schema="pianino.update-settings.reader-self-test.v1", self_tests=len(tests),
                cases=tests, passed=True, native_executed=False, production_acceptance=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("output", "exe", "bank", "commit"):
        parser.add_argument(name, nargs="?")
    parser.add_argument("--require-main-window", action="store_true")
    parser.add_argument("--negative-controls", action="store_true")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        require(not any((args.output, args.exe, args.bank, args.commit,
                         args.require_main_window, args.negative_controls)), "self-test takes no native inputs")
        result = self_test()
    else:
        require(all((args.output, args.exe, args.bank, args.commit)), "reader requires OUTPUT EXE BANK COMMIT")
        result = verify(args.output, args.exe, args.bank, args.commit, require_main_window=args.require_main_window)
        if args.negative_controls:
            result["negative_controls"] = negative_controls(args.output, args.exe, args.bank, args.commit)
    print(json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
