"""Read ordinary Assist observations from retained bytes; never execute a PE.

This supplements the existing short review proof with the normal Home/Library
entry and the user's native difficulty choices. Clocked CI audio and owned
keyboard messages are explicitly software observations, not physical input.
"""
import argparse
from datetime import datetime
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import re
import subprocess

from accessibility_receipt import node_bounds, parse_json, require, tree
from appearance_receipt import checked
from attempt_review_receipt import (decode_detail, exercise_history, fixture_bytes,
    fixture_contract, ranking_bytes, summary, sources as review_sources)
from browser_receipt import png_pixels

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.assist-owner.native.v1"
PANEL_CLASS = "Pianino.Neon.Assist.Settings"
LEVELS = ("Новичок", "Лёгкий", "Средний", "Сложный", "Эксперт")
MODES = (*LEVELS, "Адаптивный")
SPEEDS = ("50%", "70%", "85%", "100%")
HINTS_LABEL = "Показывать подсказки об успехах"
METRICS = (0, 1, 2, 3, 5, 7, 8, 9, 11, 12, 14, 15, 20, 29, 43, 70, 286, 981)
FALSE_FLAGS = ("physical_input", "physical_sound", "physical_game", "full_tz_accepted",
               "production_acceptance", "forced_completion")
FILES = ("original.mid", "guard-source-after.mid", "review-source-after.mid",
         "ranking-before.bin", "ranking-after.bin", "ranking-backup-after.bin",
         "saved-detail.pnreview", "returned-detail.pnreview", "summary-before.bin",
         "summary-after-preparation.bin", "summary-after-exercise.bin", "summary-after-return.bin")
CAPTURES = ("choices-default.png", "choices-adaptive.png", "guard-playing-880.png",
            "review-finished-880.png", "review-finished-1280.png", "review-saved-880.png",
            "exercise-ready-880.png", "exercise-finished-880.png", "returned-880.png")


def digest(raw):
    return sha256(raw).hexdigest()


def review_idle(training, view, busy, expected_page=None):
    """The absent Training owner exposes -1, never an idle review worker."""
    if any(type(value) is not int for value in (training, view, busy)):
        return False
    if expected_page is not None and (type(expected_page) is not int or not 0 <= expected_page <= 4):
        return False
    if training == 0:
        return expected_page is None and view == busy == -1
    return (training == 1 and 0 <= view <= 4 and busy == 0
            and (expected_page is None or view == expected_page))


def fixed_manual_record(source, ranking, backup, *, summary_absent):
    """Read the one fixed Easy result beside its unchanged seeded record.

    Fixed performances use Records. The adaptive practice.pnh journal and
    its backup must remain absent throughout this Manual transition proof.
    """
    seed_bytes = ranking_bytes()
    require(source == fixture_bytes(), "Manual transition source fixture changed")
    require(summary_absent is True, "Fixed Manual transition created adaptive history")
    require(backup == seed_bytes, "Fixed Manual transition changed the ranking backup")

    def snapshot(raw):
        require(type(raw) is bytes and 0 < len(raw) <= 65536, "Fixed ranking byte bound")
        envelope = parse_json(raw)
        require(isinstance(envelope, dict) and set(envelope) == {"Version", "Snapshot", "Sha256"}
                and type(envelope["Version"]) is int and envelope["Version"] == 1
                and isinstance(envelope["Snapshot"], str)
                and envelope["Sha256"] == digest(envelope["Snapshot"].encode("utf-8")),
                "Fixed ranking envelope or digest differs")
        result = parse_json(envelope["Snapshot"])
        require(isinstance(result, dict) and set(result) == {"Recent", "Records"}
                and all(isinstance(result[key], list) for key in ("Recent", "Records")),
                "Fixed ranking collections differ")
        return result

    seed = snapshot(seed_bytes)["Recent"][0]
    current = snapshot(ranking)
    require(len(current["Recent"]) == len(current["Records"]) == 2,
            "Fixed Manual transition must add exactly one completed result")
    actual = current["Recent"][0]
    require(isinstance(actual, dict) and set(actual) == set(seed)
            and current["Recent"][1] == seed and current["Records"] == [seed, actual],
            "Fixed Manual transition changed the seed or completed result")
    for key, value in dict(Level=1, Score=0, BestCombo=0, Perfect=0, Great=0, Good=0,
                           Miss=8, Wrong=0, UserNotes=8, ProgramNotes=1, ExpectedAttacks=8).items():
        require(type(actual[key]) is int and actual[key] == value,
                "Fixed Manual completed result differs: " + key)
    require(actual["Song"] == "Original nine-note exercise"
            and isinstance(actual["Id"], str) and re.fullmatch(r"[0-9a-f]{32}", actual["Id"])
            and actual["Id"] != seed["Id"] and isinstance(actual["Chart"], str)
            and re.fullmatch(r"[0-9a-f]{64}", actual["Chart"]) and actual["Chart"] != seed["Chart"],
            "Fixed Manual result identity differs")
    require(isinstance(actual["CompletedUtc"], str)
            and re.fullmatch(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{7}Z", actual["CompletedUtc"]),
            "Fixed Manual completion clock differs")
    datetime.fromisoformat(actual["CompletedUtc"].replace("Z", "+00:00"))
    return actual


def sources():
    return tuple(dict.fromkeys((*review_sources(), *("rust/baseline/tools/" + name for name in (
        "assist_owner_window.py", "assist_owner_receipt.py", "test_assist_owner_receipt.py",
        "recognition_window.py")), ".github/scripts/assist_owner_retained.py",
        ".github/workflows/pianino-assist-owner-retained.yml")))


def source_binding(commit):
    require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact Assist source commit required")
    names = sources()
    stream = subprocess.check_output(["git", "cat-file", "--batch"],
        input="".join(commit + ":" + name + "\n" for name in names).encode(), cwd=ROOT)
    rows, cursor = [], 0
    for name in names:
        end = stream.index(b"\n", cursor)
        header = stream[cursor:end].split()
        require(len(header) == 3 and header[1] == b"blob", "Missing Assist source: " + name)
        size = int(header[2])
        cursor = end + 1
        pinned = stream[cursor:cursor+size]
        cursor += size + 1
        raw = (ROOT / name).read_bytes()
        require(raw == pinned, "Assist proof differs from product source: " + name)
        rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    require(cursor == len(stream), "Assist source stream bound")
    return rows


def launch_contract(process, exe, bank):
    args = process.get("args")
    require(isinstance(args, list) and len(args) == 6, "Assist ordinary startup argument count")
    require(PureWindowsPath(args[0]).name == PureWindowsPath(str(exe)).name
            and args[1:5] == ["--ci", "--extended-keys", "--layout", "studio"]
            and PureWindowsPath(args[5]).name == PureWindowsPath(str(bank)).name,
            "Assist route must start Home without --part, MIDI, or injected practice")
    require(type(process.get("pid")) is int and process["pid"] > 0
            and type(process.get("hwnd")) is int and process["hwnd"] > 0,
            "Assist owned process identity")


def geometry(nodes, size=None):
    if size is not None:
        require("pianino.studio" in nodes and tuple(nodes["pianino.studio"]["bounds"][2:]) == tuple(size),
                "Assist actual Studio dimensions")
        rx, ry, width, height = nodes["pianino.studio"]["bounds"]
        for key, node in nodes.items():
            if node["offscreen"] or key == "pianino.studio":
                continue
            x, y, w, h = node["bounds"]
            require(rx <= x and ry <= y and x+w <= rx+width+1 and y+h <= ry+height+1,
                    "Assist control outside actual Studio: " + key)
    controls = [(key, n["bounds"]) for key, n in nodes.items()
                if not n["offscreen"] and n["control_type"] in (50000, 50002, 50003)]
    for at, (key, (x, y, w, h)) in enumerate(controls):
        for other, (a, b, c, d) in controls[at+1:]:
            require(x+w <= a or a+c <= x or y+h <= b or b+d <= y,
                    "Assist pointer targets overlap: " + key + "/" + other)


def native_tree(snapshot, pid):
    """Read native decimal child IDs without inventing a canvas provider root.

    The standard Win32 provider reports no Pianino parent IDs; its ComboBox
    selection items also have native (often empty) AutomationIds. Actual HWNDs,
    runtime IDs, roles and selected names bind these controls instead.
    """
    require(isinstance(snapshot, dict) and snapshot.get("process_id") == pid
            and type(pid) is int and pid > 0, "Assist native snapshot owner")
    rows = snapshot.get("nodes")
    known = {str(i) for i in (*range(201, 206), *range(1001, 1009), 1012)}
    # Older exact-source artifacts predate the checkbox. The new opt-out
    # proof requires it explicitly; a present control is always checked.
    required = known - {"204", "1002", "1008", "1012"}
    require(isinstance(rows, list) and len(required) <= len(rows) <= len(known), "Assist native child bound")
    nodes, runtimes, handles = {}, set(), set()
    for row in rows:
        require(isinstance(row, dict), "Assist native node malformed")
        ident, runtime, hwnd = row.get("automation_id"), row.get("runtime_id"), row.get("native_window_handle")
        require(ident in known and ident not in nodes and row.get("process_id") == pid
                and row.get("framework") == "Win32" and row.get("parent") == "", "Assist native child identity")
        require(isinstance(runtime, list) and 2 <= len(runtime) <= 16
                and all(type(value) is int for value in runtime) and tuple(runtime) not in runtimes
                and type(hwnd) is int and hwnd > 0 and hwnd not in handles, "Assist native child HWND/runtime identity")
        role, klass = ((50003, "combobox") if ident in ("1001", "1002", "1003") else
                       (50000, "button") if ident in ("1006", "1007", "1008") else
                       (50002, "button") if ident == "1012" else (50020, "static"))
        require(row.get("control_type") == role and isinstance(row.get("class_name"), str)
                and row["class_name"].casefold() == klass
                and isinstance(row.get("name"), str) and 0 < len(row["name"]) <= 4096,
                "Assist native role/class/name")
        for key in ("enabled", "focusable", "focused", "offscreen", "control", "content"):
            require(type(row.get(key)) is bool, "Assist native boolean state: " + key)
        node_bounds(row)
        patterns = row.get("patterns")
        require(isinstance(patterns, list) and len(patterns) <= 32 and len(patterns) == len(set(patterns))
                and all(type(value) is int and 10000 <= value <= 10100 for value in patterns),
                "Assist native pattern inventory")
        if role == 50003:
            require({10001, 10005} <= set(patterns) and isinstance(row.get("selection_names"), list)
                    and len(row["selection_names"]) == 1 and type(row["selection_names"][0]) is str,
                    "Assist native ComboBox patterns/selection")
        elif role == 50000:
            require(10000 in patterns, "Assist native button has no Invoke pattern")
        elif role == 50002:
            feedback_toggle(row)
        runtimes.add(tuple(runtime)); handles.add(hwnd); nodes[ident] = row
    require(required <= set(nodes) and isinstance(snapshot.get("focused"), str), "Assist native controls missing")
    if "1008" in nodes:
        recover = nodes["1008"]
        require(recover["name"] == "Восстановить выбор", "Unknown Assist recovery action")
        require((recover["offscreen"] and not recover["enabled"])
                or (not recover["offscreen"] and recover["enabled"]
                    and "повреждён" in nodes["1005"]["name"]),
                "Assist recovery visibility lacks a damaged preference")
    return nodes


def feedback_toggle(row):
    require(row.get("automation_id") == "1012" and row.get("control_type") == 50002
            and row.get("name") == HINTS_LABEL and row.get("class_name", "").casefold() == "button"
            and 10015 in row.get("patterns", []) and type(row.get("toggle")) is int
            and row["toggle"] in (0, 1) and type(row.get("enabled")) is bool
            and type(row.get("focusable")) is bool
            and (not row["enabled"] or row["focusable"]),
            "Assist feedback checkbox must expose its real two-state Toggle")
    return bool(row["toggle"])


def preview_contract(nodes, mode, ceiling, speed):
    require(all(str(i) in nodes for i in (1001, 1003, 1004, 1005, 1006, 1007)), "Assist native controls missing")
    require(nodes["1001"].get("selection_names") == [MODES[mode]]
            and nodes["1003"].get("selection_names") == [SPEEDS[speed]],
            "Assist native difficulty/speed selection differs")
    adaptive = mode == 5
    if adaptive:
        require("1002" in nodes and nodes["1002"]["enabled"] and not nodes["1002"]["offscreen"]
                and nodes["1002"].get("selection_names") == [LEVELS[ceiling]],
                "Assist native ceiling selection differs")
    elif "1002" in nodes:
        require(not nodes["1002"]["enabled"] and nodes["1002"]["offscreen"],
                "Assist fixed mode exposed an editable ceiling")
    text = nodes["1004"]["name"]
    match = re.fullmatch(r"На старте: ваша партия (\d+) из (\d+) нот \((\d+\.\d)%\); сопровождение (\d+) \((\d+\.\d)%\)\.", text)
    require(match is not None, "Assist initial ownership preview missing")
    human, total, automatic = (int(match[index]) for index in (1, 2, 4))
    # Independent oracle for the original nine-note fixture: its long bass
    # remains backing; Beginner assigns every second upper attack, the other
    # Studio levels assign all eight. Tempo does not change note ownership.
    expected_human = 4 if (ceiling if adaptive else mode) == 0 else 8
    require(total == 9 and 0 < human < total and automatic == total-human
            and human == expected_human
            and match[3] == f"{human*100/total:.1f}" and match[5] == f"{automatic*100/total:.1f}",
            "Assist preview counts or source-note percentages differ")
    require(nodes["1006"]["enabled"] and nodes["1006"]["name"] == "Начать"
            and nodes["1007"]["enabled"] and nodes["1007"]["name"] == "Отмена",
            "Assist prepared choices lack ordinary Start/Cancel")
    geometry(nodes)
    return dict(human=human, total=total, accompaniment=automatic)


def mode_switch_contract(commands, stages, prefix, *, fixed_step="fixed", fixed_action="select-fixed"):
    """Bind each observed fixed/adaptive round trip to its actual UIA choices."""
    selected = {row["label"]: row for row in commands}
    previous = 0
    for level in range(len(LEVELS)):
        for action, step, index in (
            (fixed_action, fixed_step, level),
            ("select-fixed-to-adaptive", "fixed-to-adaptive", 5),
            ("select-adaptive-to-fixed", "adaptive-to-fixed", level),
        ):
            choice = selected.get(f"{prefix}-{action}-{level}", {})
            observed = stages.get(f"{prefix}-{step}-{level}", {})
            ordinal, sampled = choice.get("ordinal"), observed.get("command")
            require(choice.get("request") == dict(op="select-index", id="1001", text="", number=index)
                    and type(ordinal) is int and type(sampled) is int
                    and previous < ordinal < sampled,
                    "Assist mode transition lacks its ordered native choice and observation")
            previous = sampled


def choice_contract(result, control, index):
    require(control in ("1001", "1002", "1003") and type(index) is int, "Unknown Assist choice")
    expected = MODES if control == "1001" else LEVELS if control == "1002" else SPEEDS
    require(0 <= index < len(expected) and result.get("api") == "ExpandCollapsePattern/SelectionItemPattern"
            and result.get("automation_id") == control and result.get("index") == index
            and result.get("items") == list(expected) and result.get("after") == [expected[index]],
            "Assist selection is not a recorded native UIA item action")


def transcript(root, report):
    commands = report.get("commands", [])
    raw = checked(root, report.get("transcript", {})).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    require(1 <= len(commands) <= 8192 and len(replies) == len(commands)+1
            and replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and report.get("client") == replies[0] and report.get("client_exit") == 0,
            "Assist actual UIA transcript/clean client exit")
    identities = {p["label"]: p for p in report["processes"]}
    labels, bound, bound_before, kind, binding_hwnd, snapshots, actions = set(), None, None, None, None, {}, []
    kept_assist = False
    for ordinal, (command, response, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        label = command.get("label")
        require(isinstance(label, str) and label not in labels and command.get("ordinal") == ordinal
                and command.get("response_bytes") == len(line) and command.get("response_sha256") == digest(line),
                "Assist command/reply identity")
        labels.add(label)
        request = command.get("request", {})
        op = request.get("op")
        require(op in ("bind", "bind-native-settings", "snapshot", "invoke", "select-index", "keep", "retained-invoke", "quit"),
                "Unexpected Assist UIA operation")
        if op == "bind":
            bound = next((p for p in identities.values() if p["label"] + "-bind" == label), None)
            if bound is None:
                require(bound_before is not None, "Assist unowned rebind")
                bound = bound_before
            require(response.get("ok") is True and request.get("pid") == bound["pid"]
                    and request.get("hwnd") == bound["hwnd"]
                    and response["result"].get("process_id") == bound["pid"]
                    and response["result"].get("native_window_handle") == bound["hwnd"]
                    and response["result"].get("automation_id") == "pianino.studio", "Assist Studio binding")
            kind = "studio"
            binding_hwnd = bound["hwnd"]
        elif op == "bind-native-settings":
            require(bound is not None and request.get("pid") == bound["pid"]
                    and response.get("ok") is True
                    and response["result"].get("class_name") == PANEL_CLASS
                    and response["result"].get("process_id") == bound["pid"]
                    and response["result"].get("native_window_handle") == request.get("hwnd")
                    and type(request.get("hwnd")) is int and request["hwnd"] > 0,
                    "Assist owned native panel binding")
            kind = "panel"
            binding_hwnd = request["hwnd"]
        elif op == "snapshot":
            require(bound is not None, "Assist snapshot before bind")
            if response.get("ok") is True:
                read = native_tree if kind == "panel" else tree
                snapshots[ordinal] = (read(response["result"], bound["pid"]), bound, kind, binding_hwnd)
            else:
                require(response.get("error") == "System.Windows.Automation.ElementNotAvailableException"
                        and response.get("hresult") == -2147220991,
                        "Assist unrelated UIA snapshot error")
        elif label == "guard-active-change-denied":
            require(kind == "studio" and kept_assist and op == "retained-invoke" and request.get("key") == "guard-assist"
                    and response.get("ok") is False
                    and (response.get("error"), response.get("hresult")) in (
                        ("System.Windows.Automation.ElementNotEnabledException", -2147220992),
                        ("System.Windows.Automation.ElementNotAvailableException", -2147220991)),
                    "Assist active setup change was not refused")
            actions.append((label, op, request.get("key")))
        elif op == "keep":
            require(not kept_assist and label == "guard-keep-assist" and kind == "studio"
                    and bound["label"] == "guard" and request.get("id") == "studio.assist"
                    and request.get("key") == "guard-assist" and response.get("ok") is True
                    and response["result"].get("process_id") == bound["pid"]
                    and response["result"].get("automation_id") == "studio.assist"
                    and response["result"].get("retained_invoke") is True,
                    "Assist active refusal did not retain a live ordinary action")
            kept_assist = True
            actions.append((label, op, request.get("id")))
        elif op == "select-index":
            require(kind == "panel" and response.get("ok") is True, "Assist native selection failed")
            choice_contract(response["result"], request.get("id"), request.get("number"))
            require(response["result"].get("process_id") == bound["pid"], "Assist selection PID")
            actions.append((label, op, request.get("id")))
        else:
            require(response.get("ok") is True, "Assist UIA action failed: " + label)
            if op != "quit":
                actions.append((label, op, request.get("id")))
        bound_before = bound
    require(commands[-1]["request"]["op"] == "quit", "Assist client was not completed")
    return snapshots, actions


def verify(root, exe, bank, commit):
    root, exe, bank = Path(root), Path(exe), Path(bank)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and report.get("execution_completed") is True and "failure" not in report
            and report.get("cleanup_errors") == [],
            "Assist native route incomplete")
    require(all(report.get(key) is False for key in FALSE_FLAGS)
            and report.get("fixture_clocked_output") is True, "Assist scope incorrectly promoted")
    require(report.get("exe_sha256") == digest(exe.read_bytes())
            and report.get("bank_sha256") == digest(bank.read_bytes())
            and report.get("source_files") == source_binding(commit), "Assist exact binary/source binding")
    processes = report.get("processes", [])
    require([p.get("label") for p in processes] == ["guard", "review"], "Assist process route")
    for process in processes:
        launch_contract(process, exe, bank)
    require(report.get("clean_exits") == 2 and report.get("process_exits") == [
        dict(label=p["label"], pid=p["pid"], code=0) for p in processes], "Assist actual clean exits")
    snapshots, actions = transcript(root, report)
    observed = report.get("observations", [])
    stages = {item.get("step"): item for item in observed}
    require(len(stages) == len(observed), "Assist observation stage repeated")
    review_pages = {"review-live": 0, "review-save-settled": 0, "review-list": 1,
        "review-detail": 2, "saved-detail": 2, "returned-without-start": 2, "returned": 2,
        "exercise-ready": 4, "exercise-ready-again": 4, "exercise-finished": 4,
        **{f"review-event-{index}": 2 for index in range(1, 8)}}
    trees = {}
    for step, item in stages.items():
        require(item.get("command") in snapshots, "Assist observation lacks actual UIA snapshot")
        nodes, owner, kind, binding_hwnd = snapshots[item["command"]]
        require(item.get("process") == owner["label"] and item.get("pid") == owner["pid"]
                and item.get("hwnd") == owner["hwnd"] and item.get("kind") == kind,
                "Assist observation owner differs")
        values = item.get("values", {})
        require(set(values) == {str(n) for n in METRICS} and values["43"] == 0,
                "Assist observation metric scope/audition")
        require(set(item.get("review", {})) == {str(n) for n in range(20)}, "Assist review metric scope")
        require(review_idle(values.get("981"), item["review"].get("0"), item["review"].get("1"),
                            review_pages.get(step)),
                "Assist review readiness contradicts its training owner or required page")
        if kind == "studio":
            geometry(nodes, item.get("size"))
        else:
            require(item.get("panel_owner") == owner["hwnd"] and item.get("parent_enabled") is False
                    and item.get("panel_hwnd") == binding_hwnd,
                    "Assist dialog does not own/disable its original Studio")
        trees[step] = nodes
    for label in ("guard", "review"):
        require(stages[label+"-home"]["values"]["981"] == 0
                and "home.music" in trees[label+"-home"]
                and "library.song.43" in trees[label+"-library"]
                and stages[label+"-studio"]["values"]["286"] == 43
                and stages[label+"-studio"]["values"]["981"] == 0,
                "Assist ordinary Home/Library/Studio entry missing")
        for suffix, identity in (("open-library", "home.music"), ("open-song", "library.song.43"),
                                 ("open-assist", "studio.assist")):
            require((label+"-"+suffix, "invoke", identity) in actions, "Assist normal entry action missing")
    for mode in range(5):
        item = stages[f"guard-fixed-{mode}"]
        preview_contract(trees[item["step"]], mode, 2, 3)
        require(item["values"]["981"] == 0 and item["phase"] == "Ready", "Assist preview started a take")
        require((f"guard-select-fixed-{mode}", "select-index", "1001") in actions,
                "Assist fixed choice lacked actual UIA selection")
    for ceiling in range(5):
        preview_contract(trees[f"guard-adaptive-{ceiling}"], 5, ceiling, 3)
        require((f"guard-select-ceiling-{ceiling}", "select-index", "1002") in actions,
                "Assist ceiling lacked actual UIA selection")
    for speed in range(4):
        preview_contract(trees[f"guard-speed-{speed}"], 5, 1, speed)
        require((f"guard-select-speed-{speed}", "select-index", "1003") in actions,
                "Assist speed lacked actual UIA selection")
    preview_contract(trees["guard-selected"], 5, 1, 0)
    preview_contract(trees["review-selected"], 5, 1, 3)
    require(("guard-active-change-denied", "retained-invoke", "guard-assist") in actions,
            "Assist active change refusal missing")
    for step in ("guard-playing", "guard-after-refusal"):
        item = stages[step]
        require(item["phase"] == "Playing" and item["values"]["11"] == 1
                and item["values"]["5"] == 50 and item["values"]["29"] == 0
                and "studio.assist" not in trees[step], "Assist active choice changed or settings remained reachable")
    require(stages["guard-after-refusal"]["values"]["0"] >= stages["guard-playing"]["values"]["0"]
            and stages["guard-stopped"]["phase"] == "Stopped", "Assist guard transport/Stop differs")
    cancelled = stages["guard-settings-cancelled"]
    require(cancelled["phase"] == "Stopped"
            and all(cancelled["values"][key] == stages["guard-stopped"]["values"][key]
                    for key in ("0", "1", "2", "3", "5", "7", "8", "9", "11", "20", "29"))
            and trees["guard-settings-unaccepted"]["1001"].get("selection_names") == ["Эксперт"]
            and trees["guard-analysis"]["lesson.command.1795"]["name"] == "Сложность…"
            and ("guard-open-settings", "invoke", "lesson.command.1795") in actions
            and ("guard-cancel-settings", "invoke", "1007") in actions,
            "Assist changed or lost the original take after Cancel")
    files = {row["file"]: checked(root, row) for row in report.get("files", [])}
    require(len(files) == len(report.get("files", [])) and set(files) == set(FILES), "Assist retained source/data inventory")
    require(files["original.mid"] == files["guard-source-after.mid"] == files["review-source-after.mid"] == fixture_bytes(),
            "Assist source MIDI changed")
    require(files["ranking-before.bin"] == files["ranking-after.bin"] == files["ranking-backup-after.bin"] == ranking_bytes(),
            "Assist adaptive practice rewrote fixed ranking")
    require(files["saved-detail.pnreview"] == files["returned-detail.pnreview"], "Assist repeat rewrote saved detail")
    detail = decode_detail(files["saved-detail.pnreview"])
    strikes = report.get("strikes", [])
    fixture_contract(detail, strikes)
    require(len(strikes) == 6 and all(s.get("physical") is False and s.get("pid") == processes[1]["pid"]
                and s.get("hwnd") == processes[1]["hwnd"] for s in strikes), "Assist owned keyboard scope")
    first = stages["review-finished"]
    require(first["phase"] == "Finished" and first["values"]["1"] == 6 and first["values"]["2"] == 0
            and first["values"]["7"] == 2 and first["values"]["20"] == 8 and first["values"]["29"] == 0,
            "Assist normal performance did not produce six hits and two misses")
    require(len(summary(files["summary-before.bin"])) == 1
            and files["summary-before.bin"] == files["summary-after-preparation.bin"],
            "Assist preparation rewrote original attempt summary")
    require(stages["saved-detail"]["review"]["5"] == 7
            and all((f"review-next-{index}", "invoke", "review.event-next") in actions for index in range(1, 8)),
            "Assist selected historical problem event missing")
    exercise_history(files["summary-before.bin"], files["summary-after-exercise.bin"])
    require(files["summary-after-exercise.bin"] == files["summary-after-return.bin"], "Assist Return wrote a new attempt")
    for name in ("exercise-ready", "exercise-ready-again"):
        item = stages[name]
        require(item["phase"] == "Ready" and item["values"]["0"] == 0
                and item["review"]["0"] == 4 and item["review"]["15"] > 0
                and trees[name]["review.return"]["enabled"], "Assist exercise preparation autoplay/return")
    require(stages["exercise-finished"]["phase"] == "Finished"
            and stages["exercise-finished"]["values"]["1"] == 0
            and stages["exercise-finished"]["values"]["7"] == 2,
            "Assist local exercise did not finish its two expected attacks")
    for name in ("returned-without-start", "returned"):
        item = stages[name]
        require(item["phase"] == "Finished" and item["review"]["0"] == 2 and item["review"]["15"] == 0
                and item["review"]["5"] == stages["saved-detail"]["review"]["5"]
                and all(item["values"][key] == first["values"][key] for key in ("0", "1", "2", "3", "7", "8", "20")),
                "Assist Return failed to preserve original take/selection")
    needed_actions = (("save-review", "review.save"), ("open-saved", "review.saved"),
        ("open-detail", "review.open"), ("prepare-exercise", "review.repeat"),
        ("return-without-start", "review.return"), ("prepare-exercise-again", "review.repeat"),
        ("start-exercise", "lesson.command.13"), ("return-after-exercise", "review.return"))
    require(all((label, "invoke", ident) in actions for label, ident in needed_actions),
            "Assist save/exercise/Return UIA route incomplete")
    captures = report.get("captures", [])
    require([row.get("file") for row in captures] == list(CAPTURES), "Assist exact native capture inventory")
    for row in captures:
        raw = checked(root, row)
        require(type(row.get("width")) is int and type(row.get("height")) is int
                and 0 < row["width"] <= 1280 and 0 < row["height"] <= 720, "Assist bounded image dimensions")
        width, height, pixels = png_pixels(raw, (row["width"], row["height"]))
        require((width, height) == (row.get("width"), row.get("height")) and len(set(zip(pixels[0::3],pixels[1::3],pixels[2::3]))) >= 8,
                "Assist native image is empty or dimensions differ")
        require(row.get("step") in stages and row.get("command") == stages[row["step"]]["command"],
                "Assist capture not bound to observed UI state")
        stage = stages[row["step"]]
        expected_size = stage.get("panel_size") if stage["kind"] == "panel" else stage["size"]
        require([width, height] == expected_size and row.get("pid") == stage["pid"]
                and row.get("hwnd") == stage["hwnd"] and row.get("kind") == stage["kind"],
                "Assist capture owner or observed size differs")
    return dict(schema="pianino.assist-owner.readback.v1", passed=True, commit=commit,
        normal_studio_entry=True, active_change_refused=True, cancelled_choice_preserved_take=True,
        actual_processes=2, native_fixed_choices=5, native_adaptive_ceilings=5, local_speed_choices=4,
        saved_review_return_exercised=True, preserved_source=True, preserved_ranking=True,
        native_captures=len(captures), **dict.fromkeys(FALSE_FLAGS, False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("exe", type=Path)
    parser.add_argument("bank", type=Path)
    parser.add_argument("commit")
    args = parser.parse_args()
    print(json.dumps(verify(args.output, args.exe, args.bank, args.commit), ensure_ascii=False, indent=2))
