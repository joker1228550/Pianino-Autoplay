"""Independent ordinary feedback opt-out reader; baseline requires the exact missing control."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re

from accessibility_receipt import parse_json, require
from appearance_receipt import checked
from assist_owner_receipt import FALSE_FLAGS, feedback_toggle, launch_contract
from attempt_review_receipt import fixture_bytes, ranking_bytes, summary
from browser_receipt import png_pixels
from fragment_feedback_receipt import GAIN, grades, transcript, validate_rows, verify as fragment_verify
from learning_choice_receipt import native_choice, stored_selection

SCHEMA = "pianino.assist-feedback.native.v1"
BASELINE = "2418367700ed22968d69e9ec4a64263dabc49195"
LEGACY = b"PNASST1\0" + bytes((1, 0, 2, 70, 1, 1, 1, 85))
GAME = b"PNASST2\0" + bytes(5) + bytes((1, 1, 4, 100, 0))
EXTRA_SOURCES = (
    "rust/baseline/tools/assist_hints_window.py",
    "rust/baseline/tools/assist_hints_receipt.py",
    "rust/baseline/tools/test_assist_hints_receipt.py",
    "rust/baseline/tools/learning_choice_receipt.py",
    "rust/baseline/tools/learning_choice_window.py",
    "rust/baseline/tools/game_assist_receipt.py",
    "rust/baseline/tools/game_assist_live_receipt.py",
    ".github/workflows/pianino-assist-preferences.yml",
)
FRAMES = {"cancel-off.png", "off-choice-restored.png", "on-choice-restored.png",
          "off-7-finished.png", "on-7-finished.png", "off-returned.png", "on-returned.png",
          "surface-local-choice.png"}


def profile(hints):
    require(type(hints) is bool, "Feedback preference must be Boolean")
    return b"PNASST2\0" + bytes((1, 0, 2, 70, int(hints), 1, 1, 1, 85, 1))


def toggle_contract(node, wanted):
    require(type(wanted) is bool and feedback_toggle(node) == wanted
            and node.get("enabled") is True and node.get("offscreen") is False,
            "The ordinary feedback choice is not visible, usable and in the expected state")


def feedback_action(request, operation):
    require(operation in ("toggle", "focus") and isinstance(request, dict)
            and type(request.get("number")) is int
            and request == dict(op=operation, id="1012", text="", number=0),
            "Missing actual UIA feedback action or unexpected transport arguments")


def keyboard_contract(row, before, after):
    prior, nodes = before
    next_row, next_nodes = after
    first, last = nodes.get("1012", {}), next_nodes.get("1012", {})
    toggle_contract(first, False)
    toggle_contract(last, True)
    require(first.get("focused") is True and prior.get("pid") == next_row.get("pid") == row.get("pid")
            and prior.get("panel_hwnd") == next_row.get("panel_hwnd") == row.get("panel_hwnd")
            and first.get("native_window_handle") == last.get("native_window_handle") == row.get("child_hwnd")
            and row.get("key") == 0x20 and row.get("scan") == 57
            and row.get("keydown_lparam") == 1 | (57 << 16)
            and row.get("keyup_lparam") == 1 | (57 << 16) | (1 << 30) | (1 << 31)
            and row.get("message") == "WM_KEYDOWN/WM_KEYUP" and row.get("physical") is False,
            "Space did not toggle the same focused native checkbox")


def verify_before(root):
    root = Path(root)
    result = fragment_verify(root)
    require(result.get("commit") == BASELINE, "Missing-control baseline is not the exact C32 executable")
    report = parse_json((root / "check.json").read_bytes())
    stages = transcript(root, report)
    owner, nodes = stages["whole-options"]
    require(owner.get("phase") == "Ready" and native_choice(nodes) == (False, 2, 100)
            and owner.get("parent_enabled") is False and owner.get("panel_owner") == owner.get("hwnd")
            and "1012" not in nodes and not any(10015 in node["patterns"] for node in nodes.values()),
            "Baseline must reproduce one live ordinary Assist panel with no feedback opt-out")
    return dict(schema="pianino.assist-feedback.before.v1", commit=BASELINE, passed=True,
        exact_ordinary_panel=True, checkbox_absent=True, actual_feedback_enabled=True,
        tested_exe_sha256=report["exe_sha256"], owner_pid=owner["pid"],
        owner_hwnd=owner["hwnd"], panel_hwnd=owner["panel_hwnd"], snapshot_command=owner["command"],
        physical_input=False, full_tz_accepted=False, production_acceptance=False)


def verify(root):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("passed") is True
            and report.get("execution_completed") is True and report.get("source_preserved") is True
            and not report.get("failure") and not report.get("cleanup_errors")
            and all(report.get(flag) is False for flag in FALSE_FLAGS), "Feedback native proof did not complete")
    commit = report.get("commit", "")
    require(re.fullmatch(r"[0-9a-f]{40}", commit), "Missing exact feedback revision")
    inputs = parse_json(checked(root, report.get("inputs", {})))
    require(inputs.get("commit") == commit and inputs.get("full_corpus") is False
            and inputs.get("user_playlist") is False
            and all(re.fullmatch(r"[0-9a-f]{64}", report.get(key, ""))
                    and report[key] == inputs.get(key) for key in ("exe_sha256", "bank_sha256")),
            "Exact source-only feedback executable/assets identity differs")
    sources = report.get("source_files", [])
    names = [row.get("file") for row in sources]
    require({*EXTRA_SOURCES, "rust/crates/neon/src/training/setup/preferences.rs",
             "rust/crates/neon/src/win/assist_settings.rs", "rust/crates/neon/src/win/lesson.rs"} <= set(names)
            and len(names) == len(set(names)) and all(type(row.get("bytes")) is int and row["bytes"] > 0
                and re.fullmatch(r"[0-9a-f]{64}", row.get("sha256", "")) for row in sources),
            "Feedback production/harness source binding is incomplete")
    processes = report.get("processes", [])
    labels = ["configure-off", "off", "configure-on", "on", "surface"]
    require([row.get("label") for row in processes] == labels and report.get("clean_exits") == 5
            and len({row.get("pid") for row in processes}) == 5
            and report.get("process_exits") == [dict(label=row["label"], pid=row["pid"], code=0) for row in processes],
            "Ordinary feedback owners did not exit cleanly")
    for process in processes:
        launch_contract(process, Path(process["args"][0]), Path(process["args"][-1]))
        source = root / "work" / process["label"] / "Music/Original nine-note exercise.mid"
        require(source.read_bytes() == fixture_bytes(), "Feedback settings changed the original exercise")
    owners = {row["label"]: (row["pid"], row["hwnd"]) for row in processes}
    stages = transcript(root, report, extra_operations=("toggle", "focus"))
    cancelled = report.get("cancelled", [])
    require(len(cancelled) == 1 and checked(root, cancelled[0].get("before", {}))
            == checked(root, cancelled[0].get("after", {})) == LEGACY,
            "Open, Toggle, Space or Cancel migrated the old preference")
    state = stages["cancel-source"][0]
    require(state.get("transport") == [0, 238140, 0, 0, 0] and state["values"]["43"] == 0,
            "Unaccepted feedback choice started transport")
    for stage, wanted in (("configure-off-initial", True), ("cancel-off", False),
                          ("cancel-focused", False), ("cancel-space-on", True),
                          ("cancel-again-off-ready", False), ("cancel-restored", True)):
        toggle_contract(stages[stage][1].get("1012", {}), wanted)
    keyboards = report.get("keyboard_toggles", [])
    require(len(keyboards) == 1, "Missing actual keyboard checkbox transition")
    keyboard_contract(keyboards[0], stages["cancel-focused"], stages["cancel-space-on"])
    actions = {row["label"]: row["request"] for row in report["commands"]}
    for name in ("cancel-toggle-off", "cancel-again-off", "configure-off-choose-feedback", "configure-on-choose-feedback"):
        feedback_action(actions.get(name), "toggle")
    feedback_action(actions.get("cancel-focus-hints"), "focus")
    configured = report.get("configurations", [])
    require([row.get("hints") for row in configured] == [False, True], "Feedback accepted sequence differs")
    for row, label, hints, before in zip(configured, labels[::2][:2], (False, True), (LEGACY, profile(False))):
        require(row.get("label") == label and checked(root, row.get("before", {})) == before
                and checked(root, row.get("after", {})) == profile(hints)
                and type(row.get("run_id")) is int and row["run_id"] > 0
                and row.get("source_sha256") == sha256(fixture_bytes()).hexdigest(),
                "An accepted feedback preference lost its choice, layout or original source")
        toggle_contract(stages[label + "-accepted-preview"][1].get("1012", {}), hints)
        require(stages[label + "-playing"][0]["phase"] == "Playing"
                and stages[label + "-stopped"][0]["phase"] == "Stopped", "Accepted Start/Stop did not run normally")
    authority = report.get("authority", [])
    require(len(authority) == 1 and authority[0].get("step") == "off-choice-restored"
            and checked(root, authority[0].get("changed", {})) == profile(True),
            "Current Training authority was not checked against a different accepted file")
    cases = report.get("cases", [])
    require([(row.get("name"), row.get("hints")) for row in cases] == [("off", False), ("on", True)],
            "Missing comparable feedback-on/off exercises")
    strikes = report.get("strikes", [])
    require(len(strikes) == 26, "Actual feedback comparison omitted or added attacks")
    grouped = {}
    for strike in strikes: grouped.setdefault(strike.get("step"), []).append(strike)
    require(set(grouped) == {"off-6", "off-7", "on-6", "on-7"}, "Feedback input escaped its expected attempt")
    compared = []
    for case in cases:
        label, hints = case["name"], case["hints"]
        require(checked(root, case.get("preference_before", {}))
                == checked(root, case.get("preference_after", {})) == profile(hints),
                "Learning entry, setting inspection or Return rewrote accepted preferences")
        toggle_contract(stages[label + "-choice-restored"][1].get("1012", {}), hints)
        require(stages[label + "-setup-retained"][0]["transport"][::2] == [0, 0, 1],
                "Inspecting the Learning choice started its take")
        attempts = case.get("attempts", [])
        require(len(attempts) == 2, "Feedback comparison needs both completed repetitions")
        expected, scores, previous = [], [], 0
        for attempt, hits in zip(attempts, (6, 7)):
            run_id = attempt.get("run_id")
            require(type(run_id) is int and run_id > previous and attempt.get("hits") == hits
                    and attempt.get("speed") == 70, "Feedback repeat changed its speed or take")
            previous = run_id
            counts = grades(grouped[f"{label}-{hits}"], 70, hits, run_id, owners[label])
            require(counts == [hits, 0, 0], "The actual comparison did not receive the same perfect inputs")
            message = GAIN if hints and hits == 7 else ""
            expected.append(dict(speed=70, hits=hits, counts=counts, message=message))
            rows = validate_rows(summary(checked(root, attempt.get("history", {}))), expected, hints=hints)
            observed, nodes = stages[f"{label}-{hits}-finished"]
            status = nodes.get("screen.status", {})
            require(observed["phase"] == "Finished" and status.get("offscreen") is False
                    and f"{hits} из 8" in status.get("name", "")
                    and (GAIN in status["name"]) == (hints and hits == 7),
                    "Visible success feedback or real counts differ from the accepted choice")
            require(attempt.get("command") == observed["command"] and attempt.get("values") == {
                "1": hits, "2": 0, "3": hits * 100, "5": 70, "7": 8-hits, "8": 8, "20": 8},
                "Actual score was changed while hiding success feedback")
            scores.append(rows[-1]["fields"][12:22])
        compared.append(scores)
    require(compared[0] == compared[1], "Feedback opt-out changed note counts, points, accuracy or rank")
    require(len(report.get("returns", [])) == 2, "Missing feedback source return")
    for label, returned in zip(("off", "on"), report["returns"]):
        before = returned.get("before", [])
        require(returned.get("step") == label and len(before) == 5 and 0 < before[0] < before[1]
                and before[2:] == [0, 0, 0] and returned.get("after") == before
                and returned.get("source_sha256") == sha256(fixture_bytes()).hexdigest()
                and returned.get("records_unchanged") is True
                and stages[label + "-source-restored"][0]["transport"] == before,
                "Feedback opt-out changed the source, cue or fixed records")
    surface = report.get("surface", [])
    require(len(surface) == 1 and surface[0].get("before") == surface[0].get("after")
            == stages["surface-returned"][0]["transport"]
            and checked(root, surface[0].get("local", {})) == profile(True)
            and checked(root, surface[0].get("game", {})) == GAME,
            "Learning crossed Computer/Game preferences or changed the original Game source")
    toggle_contract(stages["surface-local-choice"][1].get("1012", {}), True)
    require(native_choice(stages["surface-local-choice"][1]) == (True, 1, 85)
            and stored_selection(GAME, "virtual") == (True, 4, 100, False),
            "Virtual Learning did not retain its exact local choice and feedback setting")
    for row in report.get("files", []):
        raw = checked(root, row)
        if row["file"].endswith("-original.mid"): require(raw == fixture_bytes(), "Original source changed")
        if "-record.json" in row["file"]: require(raw == ranking_bytes(), "Feedback updated fixed records")
    captures = report.get("captures", [])
    require(len(captures) == len(FRAMES) and {row.get("file") for row in captures} == FRAMES,
            "Missing feedback control/result native frame")
    for row in captures:
        stage, _ = stages.get(row.get("step"), ({}, {}))
        require(row.get("pid") == stage.get("pid") and row.get("hwnd") == stage.get("hwnd")
                and row.get("command") == stage.get("command") and row.get("kind") == stage.get("kind"),
                "Feedback screenshot lost its actual UIA owner")
        size = stage.get("panel_size") if row["kind"] == "panel" else stage.get("size")
        require([row.get("width"), row.get("height")] == size, "Feedback frame dimensions differ")
        if row["kind"] == "panel": require(row.get("panel_hwnd") == stage.get("panel_hwnd"), "Checkbox frame owner differs")
        _, _, pixels = png_pixels(checked(root, row), tuple(size))
        require(len(set(zip(pixels[::3], pixels[1::3], pixels[2::3]))) >= 8, "Feedback capture is blank")
    return dict(schema="pianino.assist-feedback.readback.v1", passed=True, commit=commit,
        native_processes=5, captures=8, paired_input_attacks=26, native_input_messages=52,
        checkbox_toggle_and_space=True, v1_cancel_unchanged=True, accepted_v2_restart=True,
        exact_layout_and_computer_scope=True, current_training_authority=True,
        real_counts_score_and_history_equal=True, success_feedback_respects_choice=True,
        source_and_records_preserved=True, **dict.fromkeys(FALSE_FLAGS, False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--baseline", action="store_true")
    args = parser.parse_args()
    print(json.dumps((verify_before if args.baseline else verify)(args.output), ensure_ascii=False, indent=2))
