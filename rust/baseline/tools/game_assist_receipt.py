"""Read ordinary fixed and adaptive Game Assist preparation without a PE.

This is a separate native control contract. The local Assist reader retains
its original control inventory, choices and acceptance requirements.
"""
import argparse
from hashlib import sha256
from pathlib import Path
import re
import subprocess

from accessibility_receipt import node_bounds, parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import (FALSE_FLAGS, LEVELS, PANEL_CLASS, feedback_toggle, geometry,
    choice_contract as local_choice_contract, launch_contract, mode_switch_contract,
    native_tree as local_tree, preview_contract as local_preview_contract)
from attempt_review_receipt import fixture_bytes
from browser_receipt import png_pixels
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.game-assist-preparation.native.v2"
PLACEHOLDER = "Выберите игровое окно"
LOCAL_PROFILE = b"PNASST1\0" + bytes(4) + bytes((1, 0, 3, 70))
DAMAGED = b"PNASST9\0original damaged game choice retained until an actual Start"
SOURCES = (
    "rust/baseline/tools/game_assist_window.py",
    "rust/baseline/tools/game_assist_receipt.py",
    "rust/baseline/tools/test_game_assist_receipt.py",
    "rust/baseline/tools/accessibility_client.cs",
    "rust/baseline/tools/assist_owner_window.py",
    "rust/baseline/tools/assist_owner_receipt.py",
    "rust/crates/neon/src/acapella.rs",
    "rust/crates/neon/src/acapella/chord_hint.rs",
    "rust/crates/neon/src/acapella/game_performance/payload.rs",
    "rust/crates/neon/src/acapella/game_performance.rs",
    "rust/crates/neon/src/acapella/scheduler/game_assist/adaptive.rs",
    "rust/crates/assist/src/game_plan.rs",
    "rust/crates/preview/src/practice/session/game.rs",
    "rust/crates/neon/src/acapella/game_performance_live.rs",
    "rust/crates/neon/src/acapella/game_performance_live/runtime.rs",
    "rust/crates/neon/src/acapella/game_performance_live/guide.rs",
    "rust/crates/neon/src/acapella/game_performance_live/tests.rs",
    "rust/crates/neon/src/training.rs",
    "rust/crates/neon/src/training/setup.rs",
    "rust/crates/neon/src/training/setup/game.rs",
    "rust/crates/neon/src/training/setup/preferences.rs",
    "rust/crates/neon/src/win/assist_settings.rs",
    "rust/crates/neon/src/win/assist_settings/game.rs",
    "rust/crates/neon/src/win/practice_history.rs",
    "rust/crates/neon/src/session/attempts/catalog/link.rs",
    "rust/crates/neon/src/session/attempts/catalog/detail.rs",
    "rust/crates/neon/src/win/game/acapella.rs",
    "rust/crates/neon/src/win/game/acapella/controls.rs",
    "rust/crates/neon/src/win/studio_mode.rs",
    ".github/workflows/pianino-game-assist-ui.yml",
)


def digest(raw):
    return sha256(raw).hexdigest()


def source_binding(commit):
    require(isinstance(commit, str) and re.fullmatch(r"[0-9a-f]{40}", commit),
            "exact Game Assist source commit required")
    rows = []
    for name in SOURCES:
        raw = (ROOT / name).read_bytes()
        pinned = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT)
        require(raw == pinned, "Game Assist proof differs from product source: " + name)
        rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    return rows


def native_tree(snapshot, pid):
    require(isinstance(snapshot, dict) and type(pid) is int and pid > 0
            and snapshot.get("process_id") == pid, "Game Assist native owner")
    known = {str(i) for i in (*range(201, 206), *range(1001, 1013))}
    required = known - {"204", "1002", "1003", "1008", "1011", "1012"}
    rows = snapshot.get("nodes")
    require(isinstance(rows, list) and len(required) <= len(rows) <= len(known),
            "Game Assist native child bound")
    nodes, handles, runtimes = {}, set(), set()
    for row in rows:
        require(isinstance(row, dict), "Game Assist native child")
        ident, hwnd, runtime = (row.get(key) for key in
                                ("automation_id", "native_window_handle", "runtime_id"))
        require(ident in known and ident not in nodes and row.get("process_id") == pid
                and row.get("framework") == "Win32" and row.get("parent") == "",
                "Game Assist child identity")
        require(type(hwnd) is int and hwnd > 0 and hwnd not in handles
                and isinstance(runtime, list) and 2 <= len(runtime) <= 16
                and all(type(n) is int for n in runtime) and tuple(runtime) not in runtimes,
                "Game Assist child HWND/runtime")
        role, klass = ((50003, "combobox") if ident in ("1001", "1002", "1003", "1009") else
                       (50000, "button") if ident in ("1006", "1007", "1008", "1010", "1011") else
                       (50002, "button") if ident == "1012" else
                       (50020, "static"))
        require(row.get("control_type") == role and isinstance(row.get("class_name"), str)
                and row["class_name"].casefold() == klass
                and isinstance(row.get("name"), str) and 0 < len(row["name"]) <= 4096,
                "Game Assist native role/class/name")
        for key in ("enabled", "focusable", "focused", "offscreen", "control", "content"):
            require(type(row.get(key)) is bool, "Game Assist native boolean: " + key)
        node_bounds(row)
        patterns = row.get("patterns")
        require(isinstance(patterns, list) and len(patterns) <= 32
                and all(type(n) is int and 10000 <= n <= 10100 for n in patterns)
                and len(set(patterns)) == len(patterns), "Game Assist native patterns")
        if role == 50003:
            names = row.get("selection_names")
            require({10001, 10005} <= set(patterns) and isinstance(names, list)
                    and len(names) == 1 and isinstance(names[0], str) and names[0],
                    "Game Assist real ComboBox selection")
        elif role == 50000:
            require(10000 in patterns, "Game Assist real button Invoke")
        elif role == 50002:
            feedback_toggle(row)
        nodes[ident] = row
        handles.add(hwnd)
        runtimes.add(tuple(runtime))
    require(required <= set(nodes) and isinstance(snapshot.get("focused"), str),
            "Game Assist required native controls")
    require(nodes["201"]["name"] == "Assist · В игре" and nodes["205"]["name"] == "Игровое окно"
            and nodes["1010"]["name"] == "Обновить", "Game Assist ordinary context labels")
    if "1008" in nodes:
        recovery = nodes["1008"]
        require(recovery["name"] == "Восстановить выбор" and
                ((recovery["offscreen"] and not recovery["enabled"]) or
                 (not recovery["offscreen"] and recovery["enabled"]
                  and "повреждён" in nodes["1005"]["name"])), "Game Assist explicit recovery")
    if "1011" in nodes:
        review = nodes["1011"]
        require(review["name"] == "Открыть разбор" and review["offscreen"] and not review["enabled"],
                "Game Assist preparation cannot navigate to an unsaved result")
    geometry(nodes)
    return nodes


def preview_contract(nodes, level, target, *, adaptive=False):
    require(type(level) is int and 0 <= level < len(LEVELS)
            and isinstance(target, str) and target and type(adaptive) is bool,
            "Game Assist expected preview")
    require(nodes["1001"]["selection_names"] == ["Адаптивный" if adaptive else LEVELS[level]]
            and nodes["1001"]["enabled"] and not nodes["1001"]["offscreen"],
            "Game Assist explicit difficulty mode")
    if adaptive:
        require("1002" in nodes and "204" in nodes
                and nodes["1002"]["selection_names"] == [LEVELS[level]]
                and nodes["1002"]["enabled"] and not nodes["1002"]["offscreen"]
                and not nodes["204"]["offscreen"], "Adaptive Game Assist visible ceiling")
    elif "1002" in nodes:
        require(nodes["1002"]["offscreen"] and not nodes["1002"]["enabled"],
                "Fixed Game Assist cannot expose an adaptive ceiling")
    if "1003" in nodes:
        require(nodes["1003"]["offscreen"] and nodes["1003"]["selection_names"] == ["100%"],
                "Game Assist cannot expose or change tempo")
    require(nodes["1009"]["selection_names"] == [target] and nodes["1009"]["enabled"]
            and not nodes["1009"]["offscreen"] and nodes["1010"]["enabled"],
            "Game Assist explicit target selection")
    # The default one-key profile starts this fixture's long bass. It stays
    # held through all eight upper attacks at every fixed difficulty.
    require(nodes["1004"]["name"] ==
            "На старте: ваша партия 1 из 9 нот (11.1%); сопровождение 8 (88.9%).",
            "Game Assist initial source ownership preview")
    if adaptive:
        require("Адаптивная помощь · темп 100%" in nodes["1005"]["name"]
                and "Меняются только будущие фразы" in nodes["1005"]["name"]
                and "выше выбранного потолка" in nodes["1005"]["name"],
                "Adaptive Game Assist scope and ceiling")
    else:
        require("Фиксированная партия · темп 100%" in nodes["1005"]["name"]
                and "Pianino — сопровождение" in nodes["1005"]["name"],
                "Fixed Game Assist scope must identify the actual accompaniment")
    require(nodes["1006"]["name"] == "Подготовить"
            and nodes["1006"]["enabled"] is (target != PLACEHOLDER)
            and nodes["1007"]["name"] == "Отмена" and nodes["1007"]["enabled"],
            "Game Assist preparation/cancel availability")


def choice_contract(result, ident, index, pid):
    require(isinstance(result, dict) and ident in ("1001", "1002", "1009")
            and type(index) is int and result.get("process_id") == pid
            and result.get("api") == "ExpandCollapsePattern/SelectionItemPattern"
            and result.get("automation_id") == ident and result.get("index") == index,
            "Game Assist owned selection action")
    items = result.get("items")
    require(isinstance(items, list) and 1 <= len(items) <= (65 if ident == "1009" else 5 if ident == "1002" else 6)
            and all(isinstance(name, str) and 0 < len(name) <= 1024 for name in items)
            and 0 <= index < len(items) and result.get("after") == [items[index]],
            "Game Assist bounded selected items")
    require((ident == "1001" and items == [*LEVELS, "Адаптивный"])
            or (ident == "1002" and items == list(LEVELS))
            or (ident == "1009" and items[0] == PLACEHOLDER),
            "Game Assist complete modes, ceilings or explicit target placeholder")
    return items


def snapshot_attempts(commands, replies):
    previous, groups = None, set()
    require(len(commands) == len(replies), "Game Assist snapshot reply count")
    for command, response in zip(commands, replies):
        request = command.get("request", {})
        if request.get("op") != "snapshot":
            require(previous is None or previous[2], "Game Assist stale read crossed an action")
            previous = None
            continue
        match = re.fullmatch(r"(.+)-snapshot-(0|[1-9][0-9]*)", command.get("label", ""))
        require(request == dict(op="snapshot") and match is not None, "Game Assist snapshot request")
        group, attempt = match[1], int(match[2])
        require(attempt < SNAPSHOT_ATTEMPTS, "Game Assist bounded snapshot retry")
        if previous is not None and previous[0] == group:
            require(attempt == previous[1] + 1, "Game Assist snapshot retry sequence")
        else:
            require((previous is None or previous[2]) and attempt == 0 and group not in groups,
                    "Game Assist fresh read group")
            groups.add(group)
        previous = (group, attempt, snapshot_reply(response))
    require(previous is None or previous[2], "Game Assist stale read never completed")


def verify(root):
    root = Path(root).resolve(strict=True)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("execution_completed") is True
            and report.get("passed") is True and "failure" not in report
            and report.get("cleanup_errors") == [], "Game Assist proof did not complete")
    require(all(report.get(name) is False for name in FALSE_FLAGS)
            and report.get("game_output_started") is False and report.get("adaptive_game_accepted") is False,
            "Game Assist preparation cannot claim performance or acceptance")
    expected = {row["file"]: row for row in source_binding(report.get("commit"))}
    sources = report.get("source_files", [])
    actual = {row["file"]: row for row in sources}
    require(len(actual) == len(sources) and all(actual.get(name) == row for name, row in expected.items()),
            "Game Assist exact source binding")
    processes = report.get("processes")
    require(isinstance(processes, list) and len(processes) == 2
            and [p.get("label") for p in processes] == ["fresh", "damaged"],
            "Game Assist ordinary process inventory")
    for process in processes:
        launch_contract(process, "pianino-neon.exe", "piano.bin")
    require(len({p["pid"] for p in processes}) == 2 and report.get("clean_exits") == 2
            and report.get("process_exits") == [dict(label=p["label"], pid=p["pid"], code=0) for p in processes],
            "Game Assist clean process exits")
    lines = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    commands = report.get("commands")
    require(isinstance(commands, list) and 1 <= len(commands) <= 8192 and len(lines) == len(commands) + 1
            and replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and report.get("client") == replies[0] and report.get("client_exit") == 0,
            "Game Assist actual native transcript")
    snapshot_attempts(commands, replies[1:])
    snapshots, pid, kind, labels, current_nodes = {}, None, None, set(), None
    for ordinal, (command, response, raw) in enumerate(zip(commands, replies[1:], lines[1:]), 1):
        label, request = command.get("label"), command.get("request", {})
        require(isinstance(label, str) and label not in labels and command.get("ordinal") == ordinal
                and command.get("response_bytes") == len(raw) and command.get("response_sha256") == digest(raw),
                "Game Assist command/reply bytes")
        labels.add(label)
        op, result = request.get("op"), response.get("result")
        if response.get("ok") is False:
            if op == "snapshot":
                require(snapshot_reply(response) is False, "Game Assist stale snapshot refusal")
                continue
            require(label.endswith("-no-target-denied") and op == "invoke" and request.get("id") == "1006"
                    and response.get("error") == "System.Windows.Automation.ElementNotEnabledException",
                    "Unexpected Game Assist native action refusal")
            continue
        require(response.get("ok") is True, "Game Assist native action failed")
        if op in ("bind", "bind-native-settings"):
            current_nodes = None
            pid = request.get("pid")
            require(pid in {p["pid"] for p in processes} and result.get("process_id") == pid
                    and result.get("native_window_handle") == request.get("hwnd"), "Game Assist native binding")
            if op == "bind-native-settings":
                require(result.get("class_name") == PANEL_CLASS, "Game Assist native dialog class")
                kind = "native"
            else:
                require(result.get("automation_id") == "pianino.studio", "Game Assist ordinary Studio binding")
                kind = "studio"
        elif op == "snapshot":
            if kind == "native":
                game = any(row.get("automation_id") == "1009" for row in result.get("nodes", []))
                nodes = (native_tree if game else local_tree)(result, pid)
                snapshots[ordinal] = ("game" if game else "local", nodes)
            else:
                snapshots[ordinal] = ("studio", tree(result, pid))
            current_nodes = snapshots[ordinal][1]
        elif op == "select-index":
            if request.get("id") in ("1001", "1002", "1009") and "-game-" in label:
                choice_contract(result, request["id"], request.get("number"), pid)
            else:
                local_choice_contract(result, request.get("id"), request.get("number"))
                require(result.get("process_id") == pid, "Local Assist selection owner")
        elif op == "invoke":
            require(result is True and current_nodes is not None
                    and current_nodes.get(request.get("id"), {}).get("enabled") is True,
                    "Game Assist visible enabled Invoke")
        else:
            require(op == "quit" and result is True, "Unexpected Game Assist transcript operation")
    local_stages = {row.get("step"): row for row in report.get("observations", [])}
    for level in range(5):
        for step, mode in (("fixed", level), ("fixed-to-adaptive", 5), ("adaptive-to-fixed", level)):
            row = local_stages.get(f"fresh-local-{step}-{level}", {})
            observed = snapshots.get(row.get("command"))
            require(observed is not None and observed[0] == "local" and row.get("phase") == "Ready"
                    and row.get("values", {}).get("981") == 0,
                    "Local Assist mode transition did not remain an unstarted native draft")
            local_preview_contract(observed[1], mode, level, 3)
    mode_switch_contract(commands, local_stages, "fresh-local")
    observed_levels, adaptive_levels, observed_targets, observed_steps = set(), set(), set(), {}
    stages = {}
    for row in report.get("game_observations", []):
        ordinal = row.get("command")
        require(ordinal in snapshots and snapshots[ordinal][0] == "game", "Game Assist observation snapshot")
        nodes = snapshots[ordinal][1]
        adaptive = row.get("adaptive")
        require(type(adaptive) is bool, "Game Assist observation must state its actual mode")
        preview_contract(nodes, row.get("level"), row.get("target"), adaptive=adaptive)
        quiet = row.get("quiet", {})
        require(set(quiet) == {"frame", "phase", "run_id", "training", "audition"}
                and all(type(n) is int and n == 0 for n in quiet.values()),
                "Game Assist preparation started or replaced source")
        metric = row.get("panel", {})
        require(metric.get("1") == 1 and metric.get("2") == (5 if adaptive else row["level"])
                and metric.get("3") == row["level"] and metric.get("5") == 1 and metric.get("6") == 8
                and metric.get("10") == 1 and metric.get("4") == 100 and metric.get("13") == 0
                and metric.get("14") == metric.get("15") == -1
                and metric.get("12") == int(row["target"] != PLACEHOLDER), "Game Assist panel ownership")
        (adaptive_levels if adaptive else observed_levels).add(row["level"])
        observed_targets.add(row["target"])
        require(row.get("step") not in observed_steps, "Duplicate Game Assist observation")
        observed_steps[row["step"]] = nodes
        stages[row["step"]] = row
    require(observed_levels == adaptive_levels == set(range(5)) and PLACEHOLDER in observed_targets
            and any(name.startswith("alt:V Pianino owned UI proof · PID ") for name in observed_targets),
            "Game Assist complete fixed choices, adaptive ceilings and explicit owned target")
    for level in range(5):
        for step, adaptive in (("level", False), ("fixed-to-adaptive", True), ("adaptive-to-fixed", False)):
            nodes = observed_steps.get(f"fresh-game-{step}-{level}")
            require(nodes is not None, "Game Assist mode transition observation missing")
            preview_contract(nodes, level, PLACEHOLDER, adaptive=adaptive)
    mode_switch_contract(commands, stages, "fresh-game", fixed_step="level", fixed_action="select-level")
    require("В диагностическом режиме доступен расчёт партии; игровой ввод не запускается."
            in observed_steps.get("fresh-game-diagnostic-refusal", {}).get("1005", {}).get("name", "")
            and "В диагностическом режиме доступен расчёт партии; игровой ввод не запускается."
            in observed_steps.get("fresh-adaptive-game-diagnostic-refusal", {}).get("1005", {}).get("name", "")
            and observed_steps.get("fresh-game-vanished-target-cleared", {}).get("1009", {}).get("selection_names") == [PLACEHOLDER]
            and "повреждён" in observed_steps.get("damaged-game-recovery-offered", {}).get("1005", {}).get("name", "")
            and "Первый подтверждённый «Старт»" in observed_steps.get("damaged-game-recovery-is-draft", {}).get("1005", {}).get("name", ""),
            "Game Assist exact diagnostic refusal, vanished target and draft recovery observations")
    require(report.get("guards") == dict(no_target_refused=True, diagnostic_start_refused=True,
            adaptive_diagnostic_start_refused=True, adaptive_draft_no_write=True,
            vanished_target_cleared=True, cancellation_no_write=True, recovery_no_write=True,
            local_choice_preserved=True, original_source_preserved=True, no_output_lease_created=True),
            "Game Assist no-write and target guards")
    files = {row["file"]: checked(root, row) for row in report.get("files", [])}
    require(files.get("local-before.bin") == files.get("local-after.bin") == LOCAL_PROFILE
            and files.get("game-damaged-before.bin") == files.get("game-damaged-after.bin") == DAMAGED
            and files.get("fresh-source.mid") == files.get("damaged-source.mid") == fixture_bytes(),
            "Game Assist retained profile or source changed")
    for process in processes:
        work = root / "work" / process["label"]
        require(not (work / "Music" / "P09").exists()
                and (work / "Music" / "Original nine-note exercise.mid").read_bytes() == fixture_bytes(),
                "Game Assist created an output lease or changed the indexed source")
    profile = root / "shared-profile"
    require((profile / "assist-settings.v1").read_bytes() == LOCAL_PROFILE
            and (profile / "game-assist-settings.v1").read_bytes() == DAMAGED
            and list(profile.glob("*.recovery*")) == [], "Game Assist draft profile write or recovery backup")
    captures = report.get("captures", [])
    require({row.get("file") for row in captures} == {"game-fixed.png", "game-adaptive.png", "game-explicit-target.png", "game-recovery.png"},
            "Game Assist actual dialog captures")
    for row in captures:
        raw = checked(root, row)
        width, height = row.get("width"), row.get("height")
        require(type(width) is int and type(height) is int and 600 <= width <= 800
                and 452 <= height <= 650, "Game Assist native raster geometry")
        png_pixels(raw, (width, height))
    return dict(schema=SCHEMA, commit=report["commit"], passed=True, processes=2,
                snapshots=len(snapshots), game_observations=len(report["game_observations"]),
                fixed_levels=5, adaptive_ceilings=5, local_mode_round_trips=5,
                game_mode_round_trips=5, game_output_started=False, physical_game=False)


def main():
    import json
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    args = parser.parse_args()
    print(json.dumps(verify(args.root), ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
