"""Independent reader for actual fragment feedback, key edges and stored rows."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import FALSE_FLAGS, geometry, launch_contract, native_tree
from attempt_review_receipt import adaptive_binding, adaptive_plan, fixture_bytes, ranking_bytes, summary
from browser_receipt import png_pixels
from midi_output_receipt import snapshot_reply

SCHEMA = "pianino.fragment-feedback.native.v1"
EXTRA_SOURCES = (
    "rust/baseline/tools/fragment_feedback_window.py",
    "rust/baseline/tools/fragment_feedback_receipt.py",
    "rust/baseline/tools/test_fragment_feedback_receipt.py",
    ".github/workflows/pianino-learning-entry.yml",
)
GAIN = "На одну ноту больше. Уже 7 из 8"
FASTER = "Те же 8 из 8 уже на скорости 85%"
FRAMES = {"gain-6-finished.png", "gain-7-finished.png", "gain-returned.png",
          "ladder-finished.png", "ladder-returned.png", "whole-finished.png"}


def target_frame(index, speed):
    require(type(index) is int and 0 <= index < 8 and speed in (70, 85), "Invalid fixture attack")
    source = (500 + 600 * index) * 441 // 10
    return (source * 100 + speed // 2) // speed


def grades(strikes, speed, hits, run_id, owner):
    require(len(strikes) == hits and type(run_id) is int and run_id > 0, "Missing actual key edges")
    counts = [0, 0, 0]
    for index, row in enumerate(strikes):
        target = target_frame(index, speed)
        before, accepted, after = (row.get(key) for key in ("before_frame", "accepted_frame", "after_frame"))
        require(all(type(value) is int for value in (before, accepted, after))
                and target <= before <= accepted <= after
                and row.get("target_frame") == target and row.get("index") == index
                and row.get("run_id") == run_id and row.get("speed") == speed,
                "Accepted musical input is not bound to its actual take and clock")
        require((row.get("pid"), row.get("hwnd")) == owner
                and row.get("key") == 0x51 and row.get("scan") == 16
                and row.get("keydown_lparam") == 1 | (16 << 16)
                and row.get("keyup_lparam") == 1 | (16 << 16) | (1 << 30) | (1 << 31)
                and row.get("message") == "WM_KEYDOWN/WM_KEYUP" and row.get("physical") is False,
                "Key input escaped the ordinary owned-window route")
        # The scoring clock uses binary fractional milliseconds. Derive the
        # same explicit boundaries from accepted frames, not a supplied grade.
        scale = 1 << 20
        millis = lambda frame: round(frame * 1000 * scale / 44100) / scale
        delta = abs(millis(accepted) - millis(target))
        require(delta <= 130, "Supplied input was outside the actual hit window")
        counts[0 if delta <= 40 else 1 if delta <= 85 else 2] += 1
    return counts


def validate_rows(rows, attempts, *, stopped=False, hints=True):
    require(type(hints) is bool, "Unknown feedback visibility")
    require(len(rows) == len(attempts) and len({row.get("id") for row in rows}) == len(rows),
            "Summary count or identity differs")
    previous = -1
    for index, (row, attempt) in enumerate(zip(rows, attempts)):
        fields = row.get("fields", [])
        complete = not stopped or index + 1 != len(rows)
        speed, hits, counts, message = (attempt[key] for key in ("speed", "hits", "counts", "message"))
        identity = row.get("id")
        require(type(identity) is int and identity > previous and len(fields) == 23
                and fields[0].isdecimal() and int(fields[0]) == identity // 1_000_000,
                "Stored attempt identity/timestamp differs")
        previous = identity
        binding = adaptive_binding()
        binding.update(start=0, end=211680, speed=speed, ceiling=2, level=2, hints=hints,
                       assigned=[False] + [True] * 8)
        require(fields[1] and fields[2:7] == ["Отрезок", "Завершено" if complete else "Прервано",
                str(speed), "Средний", "Средний"] and fields[7] == sha256(adaptive_plan(binding)).hexdigest()
                and fields[8:13] == ["0", "211680", "0", str(int(hints)), "8"],
                "Saved feedback does not own the exact source, assignment, timing and range")
        require(len(counts) == 3 and sum(counts) == hits and all(type(n) is int and n >= 0 for n in counts),
                "Invalid independent hit totals")
        misses = 8 - hits if complete else 0
        points = sum(n * weight for n, weight in zip(counts, (100, 75, 50)))
        accuracy = points / (hits + misses)
        rank = next((name for limit, name in ((95, "S"), (90, "A"), (80, "B"), (65, "C"))
                     if accuracy >= limit), "D") if complete else ""
        require(fields[13:23] == [*(str(n) for n in counts), str(misses), "0", str(points),
                str(hits), f"{accuracy:.2f}", rank, message],
                "Summary grade/points or feedback differ from observed human edges")
    return rows


def transcript(root, report, *, extra_operations=(), panel_reader=native_tree):
    commands = report.get("commands", [])
    raw = checked(root, report.get("transcript", {})).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    require(1 <= len(commands) <= 512 and len(replies) == len(commands) + 1
            and replies[0] == report.get("client") == ready and report.get("client_exit") == 0,
            "Actual UIA client transcript is incomplete")
    processes = report.get("processes", [])
    pids = {row["pid"] for row in processes}
    snapshots, labels, bound = {}, set(), None
    for ordinal, (command, reply) in enumerate(zip(commands, replies[1:]), 1):
        require(command.get("ordinal") == ordinal and command.get("label") not in labels
                and command.get("response_bytes") == len(raw[ordinal])
                and command.get("response_sha256") == sha256(raw[ordinal]).hexdigest(),
                "UIA command/reply identity differs")
        labels.add(command["label"])
        request = command.get("request", {})
        op = request.get("op")
        require(op in ("bind", "bind-native-settings", "snapshot", "invoke", "range", "select-index", "quit",
                       *extra_operations),
                "Unexpected native proof command")
        if op == "snapshot":
            if snapshot_reply(reply):
                require(bound is not None, "Unbound UIA snapshot")
                snapshots[ordinal] = (bound, reply["result"])
        else:
            require(reply.get("ok") is True, "Native UIA action failed")
            if op in ("bind", "bind-native-settings"):
                require(request.get("pid") in pids and type(request.get("hwnd")) is int
                        and request["hwnd"] > 0, "UIA owner was not a launched native process")
                bound = (request["pid"], request["hwnd"])
    stages = {}
    for row in report.get("observations", []):
        step, command = row.get("step"), row.get("command")
        require(isinstance(step, str) and step not in stages and command in snapshots,
                "Observation lacks its original successful UIA snapshot")
        owner, response = snapshots[command]
        expected_hwnd = row.get("panel_hwnd") if row.get("kind") == "panel" else row.get("hwnd")
        require(owner == (row.get("pid"), expected_hwnd), "Observation and UIA owner differ")
        nodes = (panel_reader if row.get("kind") == "panel" else tree)(response, row["pid"])
        geometry(nodes, row.get("size") if row.get("kind") == "studio" else None)
        require(row.get("status") == nodes.get("screen.status", {}).get("name"),
                "Recorded result is not the actual visible UIA text")
        stages[step] = (row, nodes)
    return stages


def verify(root):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("passed") is True
            and report.get("execution_completed") is True and report.get("source_preserved") is True
            and not report.get("failure") and not report.get("cleanup_errors")
            and all(report.get(flag) is False for flag in FALSE_FLAGS), "Native fragment proof did not complete")
    commit = report.get("commit", "")
    require(re.fullmatch(r"[0-9a-f]{40}", commit), "Missing exact product revision")
    inputs = parse_json(checked(root, report.get("inputs", {})))
    require(inputs.get("commit") == commit and inputs.get("full_corpus") is False
            and inputs.get("user_playlist") is False
            and all(re.fullmatch(r"[0-9a-f]{64}", report.get(key, ""))
                    and inputs.get(key) == report[key] for key in ("exe_sha256", "bank_sha256")),
            "Executable/source-only asset identity differs")
    sources = report.get("source_files", [])
    names = [row.get("file") for row in sources]
    required = {*EXTRA_SOURCES, "rust/crates/preview/src/practice/session.rs",
        "rust/crates/preview/src/practice/session/exercise.rs", "rust/crates/neon/src/desk.rs",
        "rust/crates/neon/src/training.rs", "rust/crates/neon/src/win/accessibility/scene.rs"}
    require(required <= set(names) and len(names) == len(set(names))
            and all(type(row.get("bytes")) is int and row["bytes"] > 0
                    and re.fullmatch(r"[0-9a-f]{64}", row.get("sha256", "")) for row in sources),
            "Missing bound production or harness source")
    processes = report.get("processes", [])
    require([row.get("label") for row in processes] == ["gain", "ladder"]
            and len({row.get("pid") for row in processes}) == 2 and report.get("clean_exits") == 2
            and report.get("process_exits") == [dict(label=row["label"], pid=row["pid"], code=0) for row in processes],
            "Owned native processes did not exit cleanly")
    for process in processes:
        launch_contract(process, Path(process["args"][0]), Path(process["args"][-1]))
    owners = {row["label"]: (row["pid"], row["hwnd"]) for row in processes}
    stages = transcript(root, report)
    cases = report.get("cases", [])
    require([case.get("name") for case in cases] == ["gain", "ladder"], "Missing real fragment scenario")
    strikes = report.get("strikes", [])
    require(len(strikes) == 46, "Unexpected synthetic input count")
    grouped = {}
    for strike in strikes:
        grouped.setdefault(strike.get("step"), []).append(strike)
    require(set(grouped) == {"gain-6", "gain-7", "gain-stop", *(f"ladder-{i}" for i in range(1, 5))},
            "An input is not owned by an expected exercise attempt")
    gain = cases[0]
    require(len(gain.get("attempts", [])) == 2, "Missing comparable manual repeats")
    expected = []
    previous = 0
    for attempt, hits, message in zip(gain["attempts"], (6, 7), ("", GAIN)):
        require(attempt.get("speed") == 70 and attempt.get("hits") == hits
                and attempt.get("run_id", 0) > previous, "Manual repeat restarted incorrectly")
        previous = attempt["run_id"]
        counts = grades(grouped[f"gain-{hits}"], 70, hits, previous, owners["gain"])
        expected.append(dict(speed=70, hits=hits, counts=counts, message=message))
        saved = summary(checked(root, attempt.get("history", {})))
        validate_rows(saved, expected)
        row, nodes = stages[f"gain-{hits}-finished"]
        status = nodes.get("screen.status", {})
        require(row.get("phase") == "Finished" and not status.get("offscreen", True)
                and (message in status.get("name", "") if message else "6 из 8" in status.get("name", "")),
                "Real visible fragment result lost its measured fact")
        require(attempt.get("command") == row["command"] and attempt.get("values") == {
            "1": hits, "2": 0, "3": sum(n*w for n,w in zip(counts,(100,75,50))),
            "5": 70, "7": 8-hits, "8": 8, "20": 8}, "Live result and saved score differ")
    stop = grouped["gain-stop"]
    require(stop[0].get("run_id", 0) > previous, "Stop reused the completed take")
    expected.append(dict(speed=70, hits=1, counts=grades(stop, 70, 1, stop[0]["run_id"], owners["gain"]), message=""))
    validate_rows(summary(checked(root, gain.get("stopped_history", {}))), expected, stopped=True)
    require(stages["gain-stopped"][0]["phase"] == "Stopped" and GAIN not in stages["gain-stopped"][0]["status"],
            "Stop inherited a completed success")
    ladder, expected, previous = cases[1], [], 0
    require(len(ladder.get("attempts", [])) == 4, "Tempo ladder omitted a required repeat")
    for index, (attempt, speed) in enumerate(zip(ladder["attempts"], (70, 70, 85, 85)), 1):
        require(attempt.get("speed") == speed and attempt.get("hits") == 8
                and attempt.get("run_id", 0) > previous, "Tempo ladder changed its admitted sequence")
        previous = attempt["run_id"]
        counts = grades(grouped[f"ladder-{index}"], speed, 8, previous, owners["ladder"])
        require(sum(n*w for n,w in zip(counts,(100,75,50))) >= 720, "Ladder advanced after an unclean repeat")
        expected.append(dict(speed=speed, hits=8, counts=counts, message=FASTER if index == 3 else ""))
    validate_rows(summary(checked(root, ladder.get("history", {}))), expected)
    require("Цель достигнута" in stages["ladder-finished"][0]["status"]
            and stages["ladder-finished"][0]["exercise"]["16"] == 4, "Ladder end rule changed")
    for step in ("gain-6-playing", "gain-7-playing", "gain-stop-playing",
                 *(f"ladder-{i}-playing" for i in range(1,5)), "whole-playing"):
        require(stages[step][0]["phase"] == "Playing" and stages[step][0]["status"] == "Воспроизведение",
                "An unfinished attempt announced a completed fact")
    require(stages["whole-finished"][0]["status"] == "Завершено", "Ordinary Finished acquired fragment feedback")
    require(len(report.get("returns", [])) == 2, "Missing source return")
    for label, returned in zip(("gain", "ladder"), report["returns"]):
        before = returned.get("before", [])
        require(returned.get("step") == label and len(before) == 5 and 0 < before[0] < before[1]
                and before[2:] == [0,0,0] and returned.get("after") == before
                and returned.get("source_sha256") == sha256(fixture_bytes()).hexdigest()
                and returned.get("records_unchanged") is True, "Exercise replaced its original source/records")
        require(stages[label+"-source-restored"][0]["transport"] == before, "Return telemetry differs from original owner")
    for row in report.get("files", []):
        raw = checked(root, row)
        if row["file"].endswith("-original.mid"):
            require(raw == fixture_bytes(), "Synthetic source was edited")
        if "-record.json" in row["file"]:
            require(raw == ranking_bytes(), "Local exercise updated fixed records")
    captures = report.get("captures", [])
    require({row.get("file") for row in captures} == FRAMES and len(captures) == len(FRAMES),
            "Missing actual native result frames")
    for row in captures:
        raw = checked(root, row)
        stage, _ = stages.get(row.get("step"), ({}, {}))
        require(row.get("command") == stage.get("command") and row.get("pid") == stage.get("pid")
                and row.get("hwnd") == stage.get("hwnd") and row.get("kind") == "studio"
                and [row.get("width"), row.get("height")] == stage.get("size"),
                "Native frame and actual UIA owner differ")
        _, _, pixels = png_pixels(raw, (row["width"], row["height"]))
        require(len(set(zip(pixels[::3],pixels[1::3],pixels[2::3]))) >= 8, "Native frame is blank")
    return dict(schema="pianino.fragment-feedback.readback.v1", passed=True, commit=commit,
        actual_key_edges=46, native_processes=2, captures=len(captures),
        same_fragment_gain=True, faster_fragment_history=True, two_clean_repeats_preserved=True,
        stopped_success_absent=True, source_and_records_preserved=True,
        **dict.fromkeys(FALSE_FLAGS, False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    print(json.dumps(verify(args.output), ensure_ascii=False, indent=2))
