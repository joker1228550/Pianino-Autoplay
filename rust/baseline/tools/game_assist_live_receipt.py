"""Independent normal-mode Game Assist launch/output/stop/exact-review reader.

The receiver is a window owned by the proof, not a game or physical keyboard.
No diagnostic clocks, internal action messages or helper fixture entry points
are accepted by this route. Refusal tests never stand in for a Windows run.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import subprocess

from accessibility_receipt import node_bounds, parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import LEVELS, PANEL_CLASS, feedback_toggle
from attempt_review_receipt import decode_detail, expected_context, fixture_bytes, ranking_bytes
from game_assist_receipt import SOURCES as PREPARATION_SOURCES, choice_contract
from midi_output_receipt import snapshot_reply

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.game-assist-live.native.v1"
HISTORY_CLASS = "Pianino.Neon.Practice.History"
STRIP_CLASS = "Pianino.Neon.P09.Controls"
TITLE = "Original nine-note exercise"
CASES = ("fixed-completed", "adaptive-completed", "adaptive-stopped")
FLAGS = ("diagnostic_mode", "fixture_clocked_output", "physical_input", "physical_sound",
         "physical_game", "production_acceptance", "helper_fixture_launched")
SOURCES = tuple(dict.fromkeys((*PREPARATION_SOURCES,
    "rust/baseline/tools/game_assist_live_window.py",
    "rust/baseline/tools/game_assist_live_receipt.py",
    "rust/baseline/tools/test_game_assist_live_receipt.py",
    "rust/baseline/tools/accessibility_window.py",
    "rust/baseline/tools/accessibility_client.ps1",
    "rust/baseline/tools/attempt_review_receipt.py",
    "rust/baseline/tools/browser_window.py",
    "rust/baseline/tools/draft_transfer_inputs.py",
    "rust/crates/neon/src/keys.rs",
    "rust/crates/neon/src/win/music.rs",
    "rust/crates/preview/src/practice/session.rs",
    "rust/crates/neon/src/acapella/game_clock.rs",
    "rust/crates/neon/src/acapella/game_session.rs",
    "rust/crates/neon/src/acapella/game_performance_live/archive.rs",
    "rust/crates/neon/src/acapella/input/game_supervisor/performance/runtime.rs",
    "rust/crates/neon/src/canvas/p09_controls.rs",
)))


def digest(raw):
    return sha256(raw).hexdigest()


def clock_contract(row):
    require(isinstance(row, dict) and row.get("api") == "time.perf_counter_ns"
            and row.get("implementation") == "QueryPerformanceCounter()"
            and row.get("monotonic") is True and row.get("adjustable") is False
            and type(row.get("resolution_seconds")) in (int, float)
            and 0 < row["resolution_seconds"] <= 0.000001,
            "live timestamps require the observed high-resolution Windows performance counter")


def source_binding(commit):
    require(isinstance(commit, str) and re.fullmatch(r"[0-9a-f]{40}", commit), "exact live source commit")
    rows = []
    for name in SOURCES:
        raw = (ROOT / name).read_bytes()
        require(raw == subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT),
                "live proof source differs from candidate: " + name)
        rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    return rows


def native_tree(snapshot, pid, kind):
    """Validate the actual system providers, including the visible saved link."""
    require(kind in ("assist", "history") and type(pid) is int and pid > 0
            and isinstance(snapshot, dict) and snapshot.get("process_id") == pid,
            "live native snapshot owner")
    if kind == "assist":
        known = {str(i) for i in (*range(201, 206), *range(1001, 1013))}
        required = known - {"204", "1002", "1003", "1008", "1011", "1012"}
        buttons = {"1006", "1007", "1008", "1010", "1011"}
    else:
        known = {str(i) for i in (*range(1001, 1015), 201, 202, 203, 205)}
        required = known
        buttons = {str(i) for i in (1001, 1002, 1003, 1008, 1009, 1010, 1011, 1012, 1013, 1014)}
    children = snapshot.get("nodes")
    require(isinstance(children, list) and len(required) <= len(children) <= len(known),
            "live native child bound")
    nodes, handles, runtimes = {}, set(), set()
    for row in children:
        require(isinstance(row, dict), "live native child")
        ident, hwnd, runtime = (row.get(key) for key in
                                ("automation_id", "native_window_handle", "runtime_id"))
        require(ident in known and ident not in nodes and row.get("process_id") == pid
                and row.get("framework") == "Win32" and row.get("parent") == ""
                and type(hwnd) is int and hwnd > 0 and hwnd not in handles
                and isinstance(runtime, list) and 2 <= len(runtime) <= 16
                and all(type(n) is int for n in runtime) and tuple(runtime) not in runtimes,
                "live native child identity")
        checkbox = kind == "assist" and ident == "1012"
        klass = ("button" if ident in buttons or checkbox else
                 "combobox" if kind == "assist" and ident in ("1001", "1002", "1003", "1009") else
                 "listbox" if kind == "history" and ident in ("1004", "1007") else
                 "edit" if kind == "history" and ident in ("1005", "1006") else "static")
        roles = {"button": (50000,), "combobox": (50003,), "listbox": (50008,),
                 "edit": (50004, 50030), "static": (50020,)}
        require(isinstance(row.get("class_name"), str) and row["class_name"].casefold() == klass
                and row.get("control_type") in ((50002,) if checkbox else roles[klass])
                and isinstance(row.get("name"), str),
                "live native system class/role")
        for key in ("enabled", "focusable", "focused", "offscreen", "control", "content"):
            require(type(row.get(key)) is bool, "live native boolean: " + key)
        node_bounds(row)
        patterns = row.get("patterns")
        require(isinstance(patterns, list) and len(patterns) <= 32 and len(set(patterns)) == len(patterns)
                and all(type(n) is int and 10000 <= n <= 10100 for n in patterns), "live native patterns")
        if checkbox: feedback_toggle(row)
        elif klass == "button": require(10000 in patterns, "live native Invoke")
        if klass in ("combobox", "listbox"):
            require(10001 in patterns and row.get("multiple_selection") is not True,
                    "live native single selection")
        if klass == "combobox":
            require(10005 in patterns and isinstance(row.get("selection_names"), list)
                    and len(row["selection_names"]) == 1, "live native ComboBox value")
        if klass == "edit":
            require(row.get("document_complete") is True and row.get("document_readonly") is True
                    and isinstance(row.get("document_text"), str), "live native readonly document")
        nodes[ident] = row; handles.add(hwnd); runtimes.add(tuple(runtime))
    require(required <= set(nodes), "live native missing controls")
    if kind == "assist":
        require(nodes["201"]["name"] == "Assist · В игре" and nodes["205"]["name"] == "Игровое окно",
                "live native Game Assist context")
    return nodes


def ordinary_launch(process):
    # Exactly one positional resource: the supplied bank. No --ci, --part,
    # automatic helper entry point, inherited PIANINO_* fixture or source.
    args = process.get("args")
    require(type(process.get("pid")) is int and process["pid"] > 0
            and type(process.get("hwnd")) is int and process["hwnd"] > 0
            and isinstance(args, list) and len(args) == 4
            and Path(args[0].replace("\\", "/")).name == "pianino-neon.exe"
            and args[1:3] == ["--layout", "studio"] and args[3] == process.get("bank")
            and process.get("pianino_environment") == [] and process.get("exit_code") == 0,
            "ordinary launch requires default commands and no diagnostic bypass")


def input_context():
    symbols = "1!2@34$5%6^78*9(0qQwWeErtTyYuiIoOpPasSdDfgGhHjJklLzZxcCvVbBnm"
    positions = dict(zip("1234567890qwertyuiopasdfghjklzxcvbnm",
                         [*range(2, 12), *range(16, 26), *range(30, 39), *range(44, 51)]))
    shifted = dict(zip("!@#$%^&*()", "1234567890"))
    mapping = bytearray(256)
    for pitch, symbol in enumerate(symbols, 36):
        key = shifted.get(symbol, symbol.lower())
        mapping[pitch * 2: pitch * 2 + 2] = bytes((positions[key], int(symbol != key)))
    return sha256(b"Pianino.GameAttemptInput.v1\0" + mapping + struct.pack("<dQHHI", 0., 0, 1000, 20, 0)).digest()


def review_contract(raw, label):
    require(label in CASES, "live review case")
    detail = decode_detail(raw)
    snapshot, plan = detail["snapshot"], detail["snapshot"]["plan"]
    context = expected_context(fixture_bytes())
    require(detail["title"] == TITLE and detail["context"] == dict(context, input=input_context()),
            "live review original source/project/default input binding")
    expected = [dict(id=0, pitch=36, start=0, end=211680, human=True)]
    expected += [dict(id=i + 1, pitch=60, start=22050 + i * 26460,
                      end=26460 + i * 26460, human=False) for i in range(8)]
    require(plan["mode"] == (4 if label == CASES[0] else 5) and plan["virtual_keys"] is True
            and plan["speed"] == 100 and plan["ceiling"] == 4 and plan["level"] == 4
            and plan["source_duration"] == plan["end"] == 211680 and plan["start"] == 0
            and plan["offset_ms"] == 0 and plan["timing_identity"] == 0
            and plan["targets"] == expected and plan["mapping"] == list(range(9))
            and plan["phrases"] == [dict(start=0, end=9, level=4)],
            "live review exact prepared owners/mode/timing/phrase")
    require(snapshot["outcome"] == (2 if label == CASES[2] else 1)
            and snapshot["score"] == dict(points=0, combo=0, best_combo=0, results=[0, 0, 0, 1, 0])
            and len(snapshot["events"]) == 1 and snapshot["events"][0]["attack_id"] == 0
            and snapshot["events"][0]["grade"] == 3,
            "live review must retain the unplayed Human miss without invented input")
    require((0 < snapshot["reached_frame"] < 211680) if label == CASES[2]
            else snapshot["reached_frame"] >= 211680, "live review actual terminal clock")
    return detail


def receiver_contract(rows, target, label):
    require(label in CASES and isinstance(rows, list) and 0 < len(rows) <= 16 and len(rows) % 2 == 0,
            "live receiver bounded balanced output")
    require(len(rows) == 16 if label != CASES[2] else 4 <= len(rows) < 16,
            "live receiver complete output or explicit early stop")
    previous = -1
    for ordinal, row in enumerate(rows, 1):
        require(row.get("ordinal") == ordinal and row.get("hwnd") == target["hwnd"]
                and row.get("foreground") == target["hwnd"] and row.get("scan") == 20
                and type(row.get("down")) is bool and row["down"] == bool(ordinal % 2)
                and row.get("extended") is False and row.get("repeat") is False
                and type(row.get("at_ns")) is int and row["at_ns"] > previous,
                "live receiver output escaped target, repeated or left a key held")
        previous = row["at_ns"]


def child_contract(child, label, parent, target, executable, previous=()):
    require(label in CASES and type(child.get("pid")) is int and child["pid"] > 0
            and child["pid"] not in set(previous) | {target["pid"], parent["pid"]}
            and child.get("parent_pid") == parent["pid"]
            and child.get("image_sha256") == executable and child.get("ready_wait") == 258
            and child.get("final_wait") == 0 and child.get("exit_code") == (72 if label == CASES[2] else 0)
            and type(child.get("created_filetime")) is int and child["created_filetime"] > 0,
            "live actual independently retained child identity/exit")


def activation_contract(row, target, before_foreground, before_at_ns, start_at_ns=None):
    require(isinstance(row, dict) and row.get("api") == "SendInput mouse down/up"
            and type(row.get("hwnd")) is int and row["hwnd"] == target["hwnd"]
            and type(row.get("pid")) is int and row["pid"] == target["pid"]
            and row.get("class") == f"Pianino.Proof.GameReceiver.{target['pid']}"
            and row.get("cursor_api") == "SetCursorPos/ClientToScreen/WindowFromPoint"
            and row.get("cursor_hwnd") == target["hwnd"] and row.get("cursor_pid") == target["pid"]
            and row.get("placement_api") == "SetWindowPos" and row.get("placement_flags") == 0x53
            and row.get("raise_succeeded") is True and row.get("normal_z_order_restored") is True,
            "live activation must use the real cursor inside the explicitly owned receiver")
    rect, point, screen = (row.get(key) for key in ("client_rect", "point", "screen_point"))
    require(isinstance(rect, list) and len(rect) == 4 and all(type(value) is int for value in rect)
            and rect[:2] == [0, 0] and rect[2] >= 400 and rect[3] >= 300
            and point == [rect[2] // 2, rect[3] // 2]
            and isinstance(screen, list) and len(screen) == 2 and all(type(value) is int for value in screen),
            "live activation left the owned receiver client point")
    require(row.get("input_size") == 40 and row.get("input_types") == [0, 0]
            and row.get("mouse_flags") == [2, 4] and row.get("inserted") == 2
            and row.get("left_button_down_before") is False and "partial_release" not in row,
            "live activation requires one complete mouse pair and no keyboard input")
    require(type(before_foreground) is int and before_foreground > 0 and before_foreground != target["hwnd"]
            and row.get("foreground_before") == row.get("foreground_after_raise")
            == row.get("foreground_before_input") == before_foreground
            and row.get("foreground_after") == target["hwnd"]
            and type(before_at_ns) is int and before_at_ns > 0
            and type(row.get("at_ns")) is int and row["at_ns"] > before_at_ns
            and type(row.get("observed_at_ns")) is int and row["observed_at_ns"] > row["at_ns"]
            and row.get("program_edges") == 0 and row.get("other_edges") == 0 and row.get("lease_clean") is True,
            "live receiver activation changed the no-output-before-Start boundary")
    received = row.get("received")
    require(isinstance(received, list) and len(received) == 2,
            "live receiver did not observe the actual activation mouse pair")
    previous = row["at_ns"]
    for event, message in zip(received, (0x201, 0x202)):
        require(event.get("hwnd") == target["hwnd"] and event.get("foreground") == target["hwnd"]
                and event.get("message") == message and event.get("point") == point
                and type(event.get("at_ns")) is int and previous < event["at_ns"] <= row["observed_at_ns"],
                "live activation mouse delivery escaped the owned receiver or changed order")
        previous = event["at_ns"]
    if start_at_ns is not None:
        require(type(start_at_ns) is int and start_at_ns > row["observed_at_ns"],
                "live Start preceded the actual owned receiver activation")


def transport_contract(clicks, label, parent, target):
    require(isinstance(clicks, list) and [c.get("command") for c in clicks] ==
            (["start", "stop"] if label == CASES[2] else ["start"]), "live explicit ordinary transport")
    previous = -1
    for click in clicks:
        require(click.get("api") == "PostMessageW mouse down/up" and click.get("class") == STRIP_CLASS
                and click.get("pid") == parent["pid"] and click.get("foreground") == target["hwnd"]
                and click.get("messages") == [0x201, 0x202] and click.get("dpi") == 96
                and type(click.get("hwnd")) is int and click["hwnd"] > 0
                and type(click.get("at_ns")) is int and click["at_ns"] > previous
                and click.get("cursor_api") == "SetCursorPos/ClientToScreen/WindowFromPoint"
                and click.get("cursor_hwnd") == click["hwnd"]
                and isinstance(click.get("screen_point"), list) and len(click["screen_point"]) == 2
                and all(type(value) is int for value in click["screen_point"])
                and click.get("point") == ([135, 42] if click["command"] == "start" else [317, 42]),
                "live transport used diagnostic action or foreign window")
        previous = click["at_ns"]


def history_contract(nodes, detail):
    text = nodes["1005"]["document_text"]
    mode = ("Игровой Assist · отдельно от локальных рекордов" if detail["snapshot"]["plan"]["mode"] == 4 else
            "Адаптивный игровой Assist · фактическая помощь по фразам")
    require(f"Разбор {detail['id']:032x}" in text and mode in text and TITLE in text
            and "темп 100%" in text and "Раскладка Virtual Piano" in text
            and "атаки игрока 1 · атаки сопровождения 8 · сохранённых событий 1" in text,
            "saved link opened a different archive/plan")
    if detail["snapshot"]["plan"]["mode"] == 5:
        require("Помощь по фразам (1):" in text and "1 · 0:00.000 · Эксперт" in text,
                "saved adaptive review omitted actual phrase level")
    if detail["snapshot"]["outcome"] == 2:
        require("Прервано" in text and "ранг не присвоен" in text, "stopped review claimed completion/rank")
    require(nodes["1013"]["enabled"] is False and nodes["1014"]["enabled"] is True
            and nodes["1014"]["offscreen"] is False, "game review exposed local learning or lost Close")


def transcript(root, report):
    lines = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    commands = report.get("commands")
    require(isinstance(commands, list) and 1 <= len(commands) <= 8192 and len(lines) == len(commands) + 1
            and replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and report.get("client") == replies[0] and report.get("client_exit") == 0,
            "live native transcript/clean client")
    pid, kind, nodes = report["process"]["pid"], None, None
    labels, snapshots, actions = set(), {}, {}
    bindings = report.get("bindings", [])
    require(isinstance(bindings, list) and len(bindings) == 2 * len(CASES)
            and len({row.get("command") for row in bindings}) == len(bindings), "live modal binding inventory")
    bindings = {row["command"]: row for row in bindings}
    for ordinal, (command, response, raw) in enumerate(zip(commands, replies[1:], lines[1:]), 1):
        label, request = command.get("label"), command.get("request", {})
        require(isinstance(label, str) and label not in labels and command.get("ordinal") == ordinal
                and command.get("response_bytes") == len(raw) and command.get("response_sha256") == digest(raw),
                "live native command/reply binding")
        labels.add(label)
        op, result = request.get("op"), response.get("result")
        if response.get("ok") is False:
            require(op == "snapshot" and snapshot_reply(response) is False, "live action was refused or replayed")
            continue
        require(response.get("ok") is True, "live native call failure")
        if op in ("bind", "bind-native-settings"):
            require(request.get("pid") == result.get("process_id") == pid
                    and result.get("native_window_handle") == request.get("hwnd"), "live bound foreign process")
            if op == "bind":
                require(result.get("automation_id") == "pianino.studio", "live ordinary Studio provider")
                kind = "studio"
            else:
                require(result.get("class_name") in (PANEL_CLASS, HISTORY_CLASS), "live unexpected native panel")
                kind = "assist" if result["class_name"] == PANEL_CLASS else "history"
                binding = bindings.get(ordinal, {})
                require(binding.get("kind") == kind and binding.get("pid") == pid
                        and binding.get("hwnd") == request.get("hwnd") and binding.get("dpi") == 96
                        and binding.get("owner") == report["process"]["hwnd"]
                        and binding.get("parent_enabled") is False, "live native modal owner changed")
            nodes = None
        elif op == "snapshot":
            require(kind is not None, "live snapshot before binding")
            nodes = tree(result, pid) if kind == "studio" else native_tree(result, pid, kind)
            snapshots[ordinal] = (kind, nodes)
        elif op == "select-index":
            require(kind == "assist", "live selection outside Game Assist")
            choice_contract(result, request.get("id"), request.get("number"), pid)
            actions[label] = (ordinal, request)
        elif op == "invoke":
            require(result is True and nodes is not None and nodes.get(request.get("id"), {}).get("enabled") is True,
                    "live Invoke lacks visible enabled control")
            actions[label] = (ordinal, request)
        else:
            require(op == "quit" and result is True, "live unapproved transport operation")
    return snapshots, actions


def verify(root):
    root = Path(root).resolve(strict=True)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("passed") is True
            and report.get("execution_completed") is True and report.get("cleanup_errors") == []
            and "failure" not in report and all(report.get(key) is False for key in FLAGS), "live proof incomplete or overstated")
    require(report.get("source_files") == source_binding(report.get("commit")), "live exact candidate source")
    clock_contract(report.get("timestamp_clock"))
    ordinary_launch(report["process"])
    require(type(report["process"].get("exit_at_ns")) is int and report["process"]["exit_at_ns"] > 0
            and type(report.get("protected_after_exit_at_ns")) is int
            and report["protected_after_exit_at_ns"] >= report["process"]["exit_at_ns"],
            "protected files were not retained after actual application exit")
    require(re.fullmatch(r"[0-9a-f]{64}", report.get("exe_sha256", ""))
            and re.fullmatch(r"[0-9a-f]{64}", report.get("bank_sha256", "")), "live candidate identities")
    inputs = parse_json(checked(root, report["inputs"]))
    require(inputs.get("schema") == "pianino.draft-transfer.focused-inputs.v1"
            and all(inputs.get(key) == report.get(key) for key in ("commit", "exe_sha256", "bank_sha256"))
            and all(inputs.get(key) is False for key in ("full_corpus", "user_playlist", "production_acceptance")),
            "live ordinary executable/bank differ from exact prepared inputs")
    target = report.get("target", {})
    require(type(target.get("pid")) is int and target["pid"] > 0 and target["pid"] != report["process"]["pid"]
            and type(target.get("hwnd")) is int and target["hwnd"] > 0
            and target.get("label") == f"alt:V Pianino owned live proof · PID {target['pid']}"
            and target.get("class") == f"Pianino.Proof.GameReceiver.{target['pid']}"
            and target.get("physical_game") is False, "live receiver is not an explicitly owned target")
    snapshots, actions = transcript(root, report)
    for label, ident in (("open-library", "home.music"), ("open-source", "library.song.43"),
                         ("select-virtual", "studio.mapping"), ("select-game", "studio.place.game")):
        require(actions.get(label, (None, {}))[1].get("id") == ident, "live ordinary user route missing")
    cases = report.get("cases")
    require(isinstance(cases, list) and [c.get("label") for c in cases] == list(CASES), "live fixed/adaptive/Stop coverage")
    ids, helpers = set(), set()
    for case in cases:
        label = case["label"]
        stage_nodes = {}
        last = 0
        for stage in ("ready", "awaiting-start", "saved", "history"):
            ordinal = case.get("observations", {}).get(stage)
            require(type(ordinal) is int and last < ordinal and ordinal in snapshots, "live user lifecycle order")
            kind, nodes = snapshots[ordinal]
            require(kind == ("history" if stage == "history" else "assist"), "live lifecycle provider")
            stage_nodes[stage] = nodes; last = ordinal
        ready, waiting, saved = (stage_nodes[stage] for stage in ("ready", "awaiting-start", "saved"))
        require(ready["1001"]["selection_names"] == [LEVELS[4] if label == CASES[0] else "Адаптивный"]
                and ready["1009"]["selection_names"] == [target["label"]]
                and ready["1006"]["enabled"] and ready["1006"]["name"] == "Подготовить",
                "live explicit difficulty/target before preparation")
        if label != CASES[0]: require(ready["1002"]["selection_names"] == [LEVELS[4]], "live adaptive ceiling")
        require("Перейдите в выбранное окно" in waiting["1005"]["name"]
                and waiting["1007"]["name"] == "Стоп" and not waiting["1001"]["enabled"]
                and case.get("before_start_edges") == 0 and case.get("before_start_clean") is True
                and type(case.get("before_start_foreground")) is int and case["before_start_foreground"] > 0
                and case["before_start_foreground"] != target["hwnd"],
                "live output started before explicit Start or edit remained enabled")
        require("Завершение владельца подтверждено." in saved["1005"]["name"]
                and "Игровой разбор сохранён." in saved["1005"]["name"]
                and saved["1011"]["enabled"] and not saved["1011"]["offscreen"], "live joined result lacks exact saved action")
        for action, ident in (("prepare", "1006"), ("open-review", "1011"), ("close-history", "1014")):
            require(actions.get(label + "-" + action, (None, {}))[1].get("id") == ident, "live user action missing")
        child = case.get("child", {})
        child_contract(child, label, report["process"], target, report["exe_sha256"], helpers)
        helpers.add(child["pid"])
        clicks = case.get("clicks", [])
        transport_contract(clicks, label, report["process"], target)
        activation_contract(case.get("activation"), target, case["before_start_foreground"],
                            case.get("before_start_at_ns"), clicks[0]["at_ns"])
        receiver_contract(parse_json(checked(root, case["received"])), target, label)
        require(parse_json(checked(root, case["other_received"])) == []
                and checked(root, case["lease"]) == b"PNP09S01C", "live cleanup or unrelated receiver output")
        detail = review_contract(checked(root, case["review"]), label)
        require(detail["id"] not in ids and case.get("review_id") == f"{detail['id']:032x}"
                and case.get("plan_sha256") == detail["plan_sha256"], "live exact unique saved receipt")
        ids.add(detail["id"])
        history_contract(stage_nodes["history"], detail)
        require(checked(root, case["review_after"]) == checked(root, case["review"]), "opening saved review changed archive")
    files = {row["file"]: checked(root, row) for row in report.get("files", [])}
    require(files.get("source-before.mid") == files.get("source-after.mid") == fixture_bytes()
            and files.get("ranking-before.bin") == files.get("ranking-after.bin") == ranking_bytes()
            and files.get("ranking-backup-after.bin") == ranking_bytes(), "live route modified original source/local ranks")
    return dict(schema=SCHEMA, commit=report["commit"], passed=True, ordinary_launch=True,
                actual_helpers=len(helpers), completed_attempts=2, stopped_attempts=1,
                exact_saved_reviews=len(ids), diagnostic_mode=False, physical_game=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    print(json.dumps(verify(parser.parse_args().root), ensure_ascii=False, indent=2))
