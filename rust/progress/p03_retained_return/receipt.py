"""Independent retained P02/P03 readback; never executes the retained PE.

The new proof changes no product or previous proof source. Calibration responses
are owned synthetic messages, not a hardware or audible latency measurement.
"""
import argparse
import copy
import csv
from hashlib import sha256
import io
import json
from pathlib import Path
import re
import stat
import struct
import sys

ROOT = Path(__file__).resolve().parents[3]
for folder in (".github/scripts", "rust/baseline/tools"):
    sys.path.insert(0, str(ROOT / folder))
import portable_lessons_retained as retained
import attempt_review_receipt as review
from accessibility_receipt import tree
from midi_output_receipt import snapshot_reply, snapshot_attempts

PRODUCT = retained.SOURCE
SCHEMA = "pianino.retained-return.native.v1"
METRICS = (*review.METRICS, 4, 13, 16, 19, 22, 23, 50, 51, 52, 53, 54, 55, 56, 57)
METRICS = tuple(dict.fromkeys(METRICS))
CHECKPOINTS = ("a_initial", "a_after_local_return", "b_initial", "b_after_saved_return")
FRAMES = ("a-review.png", "calibration-draft.png", "a-profile-mismatch.png",
          "a-local-return.png", "b-saved-setup.png", "b-saved-return.png")
STAGES = (
    "ready", "a_finished", "a_live", "a_saved", "a_exported", "closed_before_f6",
    "f6_screen", "calibration_review", "calibration_saved", "a_live_new_profile",
    "a_list", "a_mismatch", "a_repeat_refused", "a_current", "local_setup",
    "local_finished", "local_returned", "a_resaved", "a_after_local_exported",
    "closed_before_b", "b_finished", "b_live", "b_saved", "b_exported", "b_list",
    "b_detail", *(f"b_event_{n}" for n in range(1, 8)), "saved_setup",
    "saved_finished", "saved_returned", "b_current", "b_resaved", "b_after_saved_exported",
)
ACTIONS = (
    ("play_a", "studio.play"), ("a_lesson", "studio.lesson"), ("a_save", "review.save"),
    ("a_initial_csv", "lesson.command.1792"), ("a_close", "review.back"),
    ("a_lesson_new_profile", "studio.lesson"), ("a_saved_list", "review.saved"),
    ("a_open", "review.open"), ("a_repeat_denied", "review.repeat"),
    ("a_to_current", "review.current"), ("local_prepare", "lesson.command.13"),
    ("local_start", "lesson.command.13"), ("local_return", "lesson.command.66"),
    ("a_resave", "review.save"), ("a_after_local_return_csv", "lesson.command.1792"),
    ("a_close_after_return", "review.back"), ("play_b", "studio.play"),
    ("b_lesson", "studio.lesson"), ("b_save", "review.save"),
    ("b_initial_csv", "lesson.command.1792"), ("b_saved_list", "review.saved"),
    ("b_open", "review.open"),
    *((f"b_next_{n}", "review.event-next") for n in range(1, 8)),
    ("saved_prepare", "review.repeat"), ("saved_start", "lesson.command.13"),
    ("saved_return", "review.return"), ("b_to_current", "review.current"),
    ("b_resave_denied", "review.save"), ("b_after_saved_return_csv", "lesson.command.1792"),
)
STAGE_ACTIONS = (
    None, "play_a", "a_lesson", "a_save", "a_initial_csv", "a_close",
    "a_close", "a_close", "a_close", "a_lesson_new_profile", "a_saved_list", "a_open",
    "a_repeat_denied", "a_to_current", "local_prepare", "local_start", "local_return", "a_resave",
    "a_after_local_return_csv", "a_close_after_return", "play_b", "b_lesson", "b_save", "b_initial_csv",
    "b_saved_list", "b_open", *(f"b_next_{n}" for n in range(1, 8)), "saved_prepare", "saved_start",
    "saved_return", "b_to_current", "b_resave_denied", "b_after_saved_return_csv",
)
HEADER = ("ID;Время Unix мс;Композиция;Режим;Статус;Скорость %;Предел;Уровень;"
          "План SHA256;Начало кадр;Конец кадр;Поправка мкс;Подсказки;Назначено;Идеально;"
          "Отлично;Хорошо;Пропуски;Лишние;Очки;Лучшая серия;Точность %;Ранг;Итог").split(";")
need, digest, parse, write, record = (retained.need, retained.digest, retained.parse,
                                   retained.write, retained.record)


def same(a, b):
    if type(a) is not type(b):
        return False
    if isinstance(a, dict):
        return a.keys() == b.keys() and all(same(v, b[k]) for k, v in a.items())
    if isinstance(a, (list, tuple)):
        return len(a) == len(b) and all(same(x, y) for x, y in zip(a, b))
    return a == b


def uint(value, maximum=(1 << 64) - 1, minimum=0):
    return type(value) is int and minimum <= value <= maximum


def regular(root, relative):
    need(type(relative) is str and relative and "\\" not in relative, "Invalid evidence path")
    path = Path(relative)
    need(not path.is_absolute() and path.as_posix() == relative and
         all(part not in ("", ".", "..") for part in path.parts), "Unsafe evidence path")
    for part in (root, *(root / Path(*path.parts[:n]) for n in range(1, len(path.parts) + 1))):
        info = part.lstat()
        need(not part.is_symlink() and not getattr(info, "st_file_attributes", 0) & 0x400,
             "Redirected evidence path")
    result = root / path
    need(stat.S_ISREG(result.lstat().st_mode), "Evidence is not an ordinary file")
    return result


def evidence_file(root, row):
    need(type(row) is dict and set(row) == {"file", "bytes", "sha256"}, "Evidence descriptor fields")
    path = regular(root, row["file"])
    need(same(record(path), {k: row[k] for k in ("bytes", "sha256")}), "Evidence bytes drift")
    return path.read_bytes()


def inventory(root, *, exclude=()):
    result, total = [], 0
    for path in sorted(root.rglob("*")):
        relative = path.relative_to(root).as_posix()
        info = path.lstat()
        need(not path.is_symlink() and not getattr(info, "st_file_attributes", 0) & 0x400,
             "Redirected produced path")
        if path.is_dir():
            continue
        need(stat.S_ISREG(info.st_mode), "Nonregular produced path")
        if relative in exclude:
            continue
        row = record(path)
        total += row["bytes"]
        need(len(result) < 256 and row["bytes"] <= 16 << 20 and total <= 64 << 20,
             "Produced files exceed bounded proof inventory")
        result.append(dict(file=relative, **row))
    return result


def profile(raw, name):
    need(type(raw) is bytes and len(raw) == 121 and raw[:8] == b"PNCAL001"
         and sha256(raw[:-32]).digest() == raw[-32:], "Calibration bytes/checksum")
    key, timestamp, method = raw[8:40], int.from_bytes(raw[40:48], "little"), raw[48]
    trials = [struct.unpack_from("<qqI", raw, p) for p in (49, 69)]
    need(name == "p04-" + key.hex() + ".bin" and timestamp > 0 and method == 1,
         "Calibration filename/explicit selected method differs")
    need(all(abs(median) <= 250000 and 0 <= mad <= 100000 and count == 12
             for median, mad, count in trials), "Calibration trial bounds/count")
    need(0 <= trials[0][0] < trials[1][0] <= 250000, "Synthetic responses did not distinguish methods")
    return dict(offset_us=trials[1][0], identity=max(1, int.from_bytes(sha256(raw[:-32]).digest()[:8], "little")),
                screen_us=trials[0][0], sound_us=trials[1][0], config_sha256=key.hex(),
                screen_trials=12, sound_trials=12, physical_input=False, physical_sound=False)


def context(timing):
    result = review.expected_context(review.fixture_bytes())
    raw = bytearray(b"Pianino.AttemptInput.v1\0\0")
    for key in review.adaptive_binding()["keys"]:
        raw.append(int(key is not None))
        if key is not None:
            raw.extend(struct.pack("<iii", *key))
    raw.extend(struct.pack("<qQB", *timing, 0))
    result["input"] = sha256(raw).digest()
    return result


def detail_contract(raw, timing, strikes):
    detail = review.decode_detail(raw)
    plan = review.fixture_plan()
    plan.update(offset_ms=timing[0] / 1000.0, timing_identity=timing[1])
    need(same(detail["context"], context(timing)) and same(detail["snapshot"]["plan"], plan),
         "Saved detail has another scored context/plan")
    events = detail["snapshot"]["events"]
    need(detail["snapshot"]["outcome"] == 1 and len(events) == 8
         and [e["attack_id"] for e in events] == list(range(1, 9))
         and all(e["grade"] < 3 for e in events[:6])
         and all(e["grade"] == 3 for e in events[6:]) and len(strikes) == 6,
         "Saved take differs from six owned hits/two misses")
    for event, strike in zip(events[:6], strikes, strict=True):
        need(uint(strike["before_frame"]) and uint(strike["after_frame"])
             and strike["before_frame"] <= event["actual_frame"] <= strike["after_frame"],
             "Saved event outside actual owned strike clock")
    return detail


def csv_rows(raw, rows):
    need(raw.startswith(b"\xef\xbb\xbf"), "CSV UTF-8 BOM missing")
    reader = csv.reader(io.StringIO(raw.decode("utf-8-sig"), newline=""), delimiter=";")
    decoded = list(reader)
    need(decoded and decoded[0] == HEADER, "CSV exact source columns differ")
    wanted = [[f'id-{row["id"]:032x}', *row["fields"]] for row in reversed(rows)]
    need(same(decoded[1:], wanted), "CSV does not describe the exact retained PNLEARN1 rows")


def summary_contract(rows, timing):
    need(type(rows) is list and 1 <= len(rows) <= 4 and len({r["id"] for r in rows}) == len(rows),
         "Summary identity/count differs")
    for index, row in enumerate(rows):
        fragment = index in (1, 3)
        selected = None if index == 0 else timing
        binding = review.adaptive_binding(fragment=fragment)
        binding.update(calibration=selected, timing=((0.0, 0) if index == 0 else (timing[0] / 1000.0, timing[1])))
        fields = row["fields"]
        need(len(fields) == 23 and fields[2] == ("Отрезок" if fragment else "Пьеса")
             and fields[3] == "Завершено" and fields[4:7] == ["100", "Лёгкий", "Лёгкий"]
             and fields[7] == digest(review.adaptive_plan(binding))
             and fields[8:12] == [str(binding["start"]), str(binding["end"]),
                                  str(0 if index == 0 else timing[0]), "1"]
             and fields[12] == str(2 if fragment else 8)
             and fields[16:18] == ["2", "0"], "Summary frozen A/B/fragment plan or counts differ")
        need(fields[0].isdecimal() and fields[0] == str(row["id"] // 1_000_000)
             and fields[1].strip() and sum(map(int, fields[13:16])) == (0 if fragment else 6),
             "Summary timestamp/hit count differs")
        if fragment:
            need(fields[13:23] == ["0", "0", "0", "2", "0", "0", "0", "0.00", "D", ""],
                 "Unexpected fragment scoring or ranking")


def transcript(root, report):
    commands = report["commands"]
    replies_raw = evidence_file(root, report["transcript"]).splitlines(keepends=True)
    need(type(commands) is list and 1 <= len(commands) <= 256 and len(replies_raw) == len(commands) + 1,
         "UIA transcript bound/count")
    replies = [parse(raw) for raw in replies_raw]
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    need(same(replies[0], ready) and same(report["client"], ready)
         and type(report["client_exit"]) is int and report["client_exit"] == 0, "UIA client did not exit normally")
    startup = report["client_startup"]
    need(set(startup) == {"phase", "timeout_ms", "startup_ms", "pid", "exit_code", "ready"}
         and startup["phase"] == "client-bootstrap" and same(startup["timeout_ms"], 30000)
         and uint(startup["startup_ms"], 30000) and uint(startup["pid"], (1 << 32) - 1, 1)
         and startup["ready"] is True and startup["exit_code"] is None, "UIA bootstrap evidence differs")
    processes = report["processes"]
    need(type(processes) is list and len(processes) == 1, "Expected one retained native process")
    owner = processes[0]
    need(set(owner) == {"label", "pid", "hwnd", "ci"} and owner["label"] == "retained-return"
         and uint(owner["pid"], (1 << 32) - 1, 1) and uint(owner["hwnd"], minimum=1)
         and owner["ci"] is True, "Native owner fields")
    need(type(report["clean_exits"]) is int and report["clean_exits"] == 1
         and same(report["process_exits"], [dict(label=owner["label"], pid=owner["pid"], code=0)]),
         "Native exit differs")
    driver = report["driver_process"]
    need(type(driver) is dict and set(driver) == {"pid", "supervisor_pid", "bootstrap_sha256", "assigned_before_start"}
         and uint(driver["pid"], (1 << 32) - 1, 1) and uint(driver["supervisor_pid"], (1 << 32) - 1, 1)
         and len({driver["pid"], driver["supervisor_pid"], owner["pid"], startup["pid"]}) == 4
         and type(driver["bootstrap_sha256"]) is str and re.fullmatch("[0-9a-f]{64}", driver["bootstrap_sha256"])
         and driver["assigned_before_start"] is True, "Driver ownership/bootstrap binding differs")
    labels, snapshots, actions, bound = set(), {}, [], False
    for ordinal, row in enumerate(commands, 1):
        need(set(row) == {"ordinal", "label", "request", "response_bytes", "response_sha256"}
             and type(row["ordinal"]) is int and row["ordinal"] == ordinal and row["label"] not in labels
             and type(row["response_bytes"]) is int and row["response_bytes"] == len(replies_raw[ordinal])
             and row["response_sha256"] == digest(replies_raw[ordinal]), "UIA raw command binding")
        labels.add(row["label"])
        request, response = row["request"], replies[ordinal]
        op = request.get("op")
        need(op in ("bind", "invoke", "snapshot", "quit"), "Unexpected native UIA action")
        if op == "bind":
            need(not bound and ordinal == 1 and same(request, dict(op="bind", pid=owner["pid"], hwnd=owner["hwnd"])),
                 "UIA process rebind or owner substitution")
            bound = True
        else:
            need(bound, "Unbound UIA command")
        if op == "snapshot":
            need(same(request, {"op": "snapshot"}), "Unexpected snapshot parameters")
            if snapshot_reply(response):
                native_tree = response["result"]
                need(same(native_tree.get("process_id"), owner["pid"])
                     and all(same(node.get("process_id"), owner["pid"]) for node in native_tree.get("nodes", [])),
                     "Typed native UIA process differs")
                snapshots[ordinal] = tree(response["result"], owner["pid"])
        elif row["label"] in ("a_repeat_denied", "b_resave_denied"):
            target = "review.repeat" if row["label"] == "a_repeat_denied" else "review.save"
            need(op == "invoke" and request.get("id") == target and response.get("ok") is False
                 and response.get("error") == "System.Windows.Automation.ElementNotEnabledException",
                 "Expected actual UIA refusal differs")
        else:
            need(response.get("ok") is True, "Native UIA command failed")
        if op == "invoke":
            need(same(request, dict(op="invoke", id=request.get("id"), text="", number=0)), "Unexpected UIA parameters")
            actions.append((row["label"], request["id"]))
    need(tuple(actions) == ACTIONS and commands[-1]["request"] == {"op": "quit"}, "Incomplete actual UI route")
    snapshot_attempts(commands, replies[1:])
    return owner, snapshots


def observations(report, owner, snapshots):
    rows = report["observations"]
    need(type(rows) is list and tuple(row.get("step") for row in rows) == STAGES, "Native stage coverage/order")
    result, previous, clock = {}, 0, 0
    for row, predecessor in zip(rows, STAGE_ACTIONS, strict=True):
        need(set(row) == {"step", "pid", "hwnd", "command", "phase", "values", "review", "monotonic_ns"}
             and type(row["command"]) is int and previous < row["command"] in snapshots
             and uint(row["monotonic_ns"]) and row["monotonic_ns"] >= clock
             and same(row["pid"], owner["pid"]) and same(row["hwnd"], owner["hwnd"]), "Native observation ownership/order")
        need(set(row["values"]) == {str(n) for n in METRICS}
             and set(row["review"]) == {str(n) for n in review.REVIEW_KEYS}
             and all(type(n) is int for n in (*row["values"].values(), *row["review"].values()))
             and row["values"]["43"] == 0 and row["review"]["1"] == 0 and row["review"]["18"] == 0
             and row["review"]["19"] == rows[0]["review"]["19"], "Native read-only metric schema/idle writer/source revision")
        need(report["commands"][row["command"] - 1]["label"].startswith(row["step"] + "_snapshot_"),
             "Stage points to another UIA read")
        prior = [r["label"] for r in report["commands"][:row["command"]] if r["request"]["op"] == "invoke"]
        need((prior[-1] if prior else None) == predecessor, "Native read crossed its exact action boundary")
        review.geometry(snapshots[row["command"]])
        step = row["step"]
        page = (1 if step in ("a_list", "b_list") else 4 if step in ("saved_setup", "saved_finished")
                else 2 if step in ("a_mismatch", "a_repeat_refused", "b_detail", "saved_returned")
                or step.startswith("b_event_") else 0)
        need(row["phase"] == ("Ready" if step in ("ready", "saved_setup") else "Finished")
             and row["review"]["0"] == page
             and all(row["values"][str(k)] == value for k, value in
                     {70: 9, 29: 0, 315: 0, 690: 0, 695: 3, 697: 1, 5: 100, 22: 0}.items())
             and row["review"]["14"] == int(page == 4)
             and (row["review"]["15"] > 0 if page == 4 else row["review"]["15"] == 0)
             and row["review"]["17"] == 0,
             "Native visible phase/document/visit scope differs: " + step)
        previous, clock = row["command"], row["monotonic_ns"]
        result[row["step"]] = row
    def values(step, expected, phase=None, page=None):
        row = result[step]
        need(all(same(row["values"][str(k)], v) for k, v in expected.items())
             and (phase is None or row["phase"] == phase)
             and (page is None or row["review"]["0"] == page), "Native stage differs: " + step)
    values("ready", {70: 9, 8: 8, 54: 0, 55: 0}, "Ready", 0)
    for step in ("a_finished", "a_live", "a_saved", "a_exported", "a_live_new_profile", "a_current",
                 "b_finished", "b_live", "b_saved", "b_exported", "b_current", "b_resaved", "b_after_saved_exported"):
        values(step, {1: 6, 2: 0, 7: 2, 20: 8}, "Finished" if not step.startswith("a_after") else None)
    values("closed_before_f6", {12: 0, 50: 0, 54: 0}, "Finished", 0)
    values("f6_screen", {12: 0, 50: 1, 51: 0, 54: 0}, "Finished", 0)
    values("calibration_review", {50: 3, 54: 0}, "Finished", 0)
    values("calibration_saved", {50: 0, 54: 1}, "Finished", 0)
    for step in ("a_finished", "a_live", "a_saved", "a_exported", "closed_before_f6", "f6_screen",
                 "calibration_review", "calibration_saved", "a_live_new_profile", "a_current",
                 "local_returned", "a_resaved", "a_after_local_exported"):
        values(step, {57: 0})
    for step in ("a_mismatch", "a_repeat_refused"):
        values(step, {54: 1}, "Finished", 2)
        row = result[step]
        need(row["review"]["3"] == 0 and snapshots[row["command"]].get("review.repeat", {}).get("enabled") is False,
             "Saved A was not visibly refused for current B")
    values("local_setup", {12: 2, 14: 176400, 15: 211680, 18: 100, 19: 0}, "Finished", 0)
    values("local_finished", {12: 3, 1: 0, 7: 2, 20: 2}, "Finished", 0)
    for step in ("local_returned", "a_resaved", "a_after_local_exported"):
        values(step, {12: 1, 1: 6, 2: 0, 7: 2, 20: 8, 14: 176400, 15: 211680}, "Finished", 0)
    need(snapshots[result["local_returned"]["command"]].get("review.save", {}).get("enabled") is True,
         "Local Return did not restore the explicitly savable original candidate")
    for step in ("a_resaved", "b_current", "b_resaved"):
        need(snapshots[result[step]["command"]].get("review.save", {}).get("enabled") is False,
             "Return exposed another unsaved candidate")
    values("closed_before_b", {12: 0, 54: 1}, "Finished", 0)
    values("saved_setup", {0: 0, 1: 0, 2: 0, 7: 0, 20: 0, 14: 176400, 15: 211680, 18: 100}, "Ready", 4)
    values("saved_finished", {1: 0, 7: 2, 20: 2}, "Finished", 4)
    values("saved_returned", {1: 6, 2: 0, 7: 2, 20: 8}, "Finished", 2)
    for n in range(1, 8):
        row = result[f"b_event_{n}"]
        need(row["review"]["0"] == 2 and row["review"]["5"] == n, "Saved event navigation differs")
    need(result["saved_returned"]["review"]["5"] == 7, "Saved Return lost selected event")
    for step in ("b_detail", "b_event_7", "saved_returned"):
        row = result[step]
        need(row["review"]["3"] == 1 and snapshots[row["command"]].get("review.repeat", {}).get("enabled") is True,
             "Saved B lost matching-profile permission")
    labels = {row["label"]: row["ordinal"] for row in report["commands"]}
    for live, save, ready in (("a_live", "a_save", "a_saved"),
                             ("local_returned", "a_resave", "a_resaved"),
                             ("b_live", "b_save", "b_saved")):
        left, right = result[live]["command"], result[ready]["command"]
        need(left < labels[save] < right and review.saved_action_ready(snapshots[right], snapshots[left])
             and all(r["request"] == {"op": "snapshot"} for r in report["commands"][labels[save]:right]),
             "Save acknowledgement was substituted for completed visible save")
    return result


def loaded_detail(row, detail, raw, snapshots):
    signed = lambda n: n if n < 1 << 63 else n - (1 << 64)
    expected = {str(6 + n): signed(int.from_bytes(sha256(raw).digest()[n * 8:(n + 1) * 8], "little")) for n in range(4)}
    expected.update({"10": signed(detail["id"] & ((1 << 64) - 1)), "11": signed(detail["id"] >> 64)})
    expected["2"] = 8
    need(all(same(row["review"][key], value) for key, value in expected.items()), "Visible saved detail has another digest/ID")
    nodes = snapshots[row["command"]]
    cursor = row["review"]["5"]
    need(0 <= cursor < 8 and f"review.event.{cursor}" in nodes
         and nodes.get("review.current", {}).get("enabled") is True
         and nodes.get("review.summary", {}).get("name") ==
             "Завершено · 100% · попадания 6 из 8 · пропуски 2 · лишние 0 · событий 8"
         and nodes.get("review.context", {}).get("name") == (
             "Версия партии и профиль ввода совпадают · сохранённая попытка только для просмотра" if row["review"]["3"] == 1 else
             "Другая версия партии или профиль ввода · только просмотр, без применения к текущей партии"),
         "Saved detail selected event/context is not visible")
    for name, node in nodes.items():
        if name.startswith("review.event."):
            index = int(name.rsplit(".", 1)[1])
            need(0 <= index < 8 and node["control_type"] == 50020 and 10000 not in node["patterns"]
                 and node["name"] == review.event_name(detail["snapshot"]["events"][index])
                 and node.get("help") == review.event_help(detail["snapshot"]["events"][index]),
                 "Visible saved event differs from retained detail")


def verify_native(root, report):
    expected_fields = {"schema", "proof_commit", "product_commit", "exe_sha256", "bank_sha256",
        "physical_input", "physical_sound", "full_acceptance", "rebuilt", "passed", "failure",
        "clean_exits", "cleanup_errors", "processes", "process_exits", "commands", "observations",
        "captures", "strikes", "keys", "checkpoints", "calibration", "fixture", "driver_process",
        "client_startup", "client", "client_exit", "transcript", "duration_ms", "produced_files"}
    need(type(report) is dict and set(report) == expected_fields, "Native report schema differs")
    need(report.get("schema") == SCHEMA and report.get("passed") is True
         and report.get("product_commit") == PRODUCT and report.get("physical_input") is False
         and report.get("physical_sound") is False and report.get("full_acceptance") is False
         and report.get("rebuilt") is False and report.get("failure") is None, "Native proof did not complete in scope")
    need(type(report["proof_commit"]) is str and re.fullmatch("[0-9a-f]{40}", report["proof_commit"])
         and same(report["cleanup_errors"], []) and uint(report["duration_ms"], 250000, 1), "Native cleanup/duration/source malformed")
    need(same(report["produced_files"], inventory(root, exclude=("native.json",))), "Produced inventory drift/missing file")
    pin = retained.pins(parse((ROOT / retained.PIN_FILE).read_bytes()))
    need(report["exe_sha256"] == pin["portable"]["exe_sha256"]
         and report["bank_sha256"] == "32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6",
         "Retained EXE/bank differs")
    owner, snapshots = transcript(root, report)
    seen = observations(report, owner, snapshots)
    profile_raw = evidence_file(root, report["calibration"]["file"])
    need(set(report["calibration"]) == {"file", "decoded", "responses"}
         and report["calibration"]["file"]["file"] == "sandbox/Local/PianinoStudio/NeonPreview/" + Path(report["calibration"]["file"]["file"]).name,
         "Profile was not retained from the owned process profile directory")
    calibrated = profile(profile_raw, Path(report["calibration"]["file"]["file"]).name)
    need(same(report["calibration"]["decoded"], calibrated), "Calibration aggregate drift")
    timing = (calibrated["offset_us"], calibrated["identity"])
    for step in STAGES[STAGES.index("calibration_saved"):]:
        need(seen[step]["values"]["55"] == timing[0] and seen[step]["values"]["54"] == 1,
             "Confirmed current profile B was not retained")
    need(seen["calibration_review"]["values"]["56"] == calibrated["screen_us"], "Draft screen estimate differs")
    for step in ("local_finished", "b_finished", "b_live", "b_saved", "b_exported", "saved_finished",
                 "saved_returned", "b_current", "b_resaved", "b_after_saved_exported"):
        need(seen[step]["values"]["57"] == timing[0], "Applied B timing not bound to its actual session")
    # Both raw calibration inputs and the actual action sequence are retained.
    keys = report["keys"]
    expected_keys = [("open_f6", 0x75), *((f"calibration_{stage}_{n}", 32)
                     for stage in (1, 2) for n in range(1, 13)), ("select_sound", 0x27), ("confirm_calibration", 13)]
    need([(k.get("label"), k.get("key")) for k in keys] == expected_keys, "Calibration key route/count")
    clock = 0
    for key in keys:
        need(set(key) == {"label", "key", "pid", "hwnd", "physical", "message", "keydown_lparam", "keyup_lparam", "before_ns", "after_ns"}
             and uint(key["before_ns"]) and uint(key["after_ns"]) and clock <= key["before_ns"] <= key["after_ns"]
             and type(key["key"]) is int and same(key["pid"], owner["pid"]) and same(key["hwnd"], owner["hwnd"])
             and key["physical"] is False and key["message"] == "WM_KEYDOWN/WM_KEYUP"
             and type(key["keydown_lparam"]) is int and key["keydown_lparam"] == 1
             and type(key["keyup_lparam"]) is int and key["keyup_lparam"] == 1 | (1 << 30) | (1 << 31),
             "Calibration did not use owned ordinary key messages")
        clock = key["after_ns"]
    need(seen["closed_before_f6"]["monotonic_ns"] <= keys[0]["before_ns"] <= keys[0]["after_ns"] <= seen["f6_screen"]["monotonic_ns"],
         "F6 not observed between visits")
    need(seen["f6_screen"]["monotonic_ns"] <= keys[1]["before_ns"]
         and keys[24]["after_ns"] <= seen["calibration_review"]["monotonic_ns"] <= keys[25]["before_ns"]
         and keys[26]["after_ns"] <= seen["calibration_saved"]["monotonic_ns"], "Calibration actions crossed their native stage boundary")
    trials = report["calibration"]["responses"]
    need(type(trials) is list and len(trials) == 24, "Calibration response coverage")
    previous_trial = seen["f6_screen"]["monotonic_ns"]
    for index, trial in enumerate(trials):
        stage, count = index // 12 + 1, index % 12 + 1
        key = keys[index + 1]
        need(set(trial) == {"stage", "trial", "before", "after", "key_index", "before_ns", "after_ns"}
             and same(trial["stage"], stage) and same(trial["trial"], count)
             and same(trial["before"], {"50": stage, "51": count - 1, "52": 1})
             and same(trial["after"], {"50": stage + 1 if count == 12 else stage,
                                       "51": 0 if count == 12 and stage == 1 else count, "52": 0})
             and same(trial["key_index"], index + 1)
             and uint(trial["before_ns"]) and uint(trial["after_ns"])
             and previous_trial <= trial["before_ns"] <= key["before_ns"] <= key["after_ns"] <= trial["after_ns"] <= seen["calibration_review"]["monotonic_ns"],
             "Calibration response was not observed on a fresh cue")
        previous_trial = trial["after_ns"]
    checkpoints = report["checkpoints"]
    need([c.get("name") for c in checkpoints] == list(CHECKPOINTS), "Return checkpoint coverage")
    raw_details, decoded_details, previous = [], [], []
    for count, checkpoint in enumerate(checkpoints, 1):
        need(set(checkpoint) == {"name", "detail_name", "observation", "summary", "csv", "csv_origin", "detail"}
             and checkpoint["observation"] == ("a_exported", "a_after_local_exported", "b_exported", "b_after_saved_exported")[count - 1],
             "Checkpoint native stage differs")
        raw = evidence_file(root, checkpoint["summary"])
        rows = review.summary(raw)
        need(len(rows) == count and same(rows[:len(previous)], previous), "Return rewrote an existing summary")
        summary_contract(rows, timing)
        csv_rows(evidence_file(root, checkpoint["csv"]), rows)
        need(evidence_file(root, checkpoint["csv_origin"]) == evidence_file(root, checkpoint["csv"])
             and re.fullmatch(r"sandbox/Practice/practice-[0-9]+\.csv", checkpoint["csv_origin"]["file"]),
             "CSV copy is not the actual app-generated export")
        detail_raw = evidence_file(root, checkpoint["detail"])
        which = "a" if count <= 2 else "b"
        strikes = [s for s in report["strikes"] if s["take"] == which]
        selected = (0, 0) if which == "a" else timing
        detail = detail_contract(detail_raw, selected, strikes)
        need(checkpoint["detail_name"] == f'{detail["id"]:032x}.pnreview', "Saved detail filename identity")
        need(regular(root, "sandbox/Practice/AttemptReviews/" + checkpoint["detail_name"]).read_bytes() == detail_raw,
             "Saved detail no longer matches the actual app file")
        raw_details.append(detail_raw); decoded_details.append(detail); previous = rows
        full = rows[0 if which == "a" else 2]["fields"]
        score = detail["snapshot"]["score"]
        need(full[1] == detail["title"] and list(map(int, full[13:18])) == score["results"]
             and int(full[18]) == score["points"] and int(full[19]) == score["best_combo"], "Detail and durable summary describe different takes")
    need(raw_details[0] == raw_details[1] and raw_details[2] == raw_details[3]
         and decoded_details[0]["id"] != decoded_details[2]["id"], "Return substituted/recreated the original detail")
    final_files = list((root / "sandbox/Practice/AttemptReviews").glob("*.pnreview"))
    need({p.name for p in final_files} == {c["detail_name"] for c in checkpoints}
         and len(final_files) == 2 and (root / "sandbox/Practice/practice.pnh").read_bytes() == evidence_file(root, checkpoints[-1]["summary"]),
         "Unexpected final attempt/detail inventory")
    need({p.relative_to(root).as_posix() for p in (root / "sandbox/Practice").glob("practice-*.csv")} ==
         {c["csv_origin"]["file"] for c in checkpoints}, "Missing or additional CSV export")
    for name in ("neon-performance-results3187.json", "neon-performance-results3187.json.bak"):
        need(regular(root, "sandbox/Practice/Records/" + name).read_bytes() == review.ranking_bytes(),
             "Adaptive Return altered fixed ranking")
    need(len(report["strikes"]) == 12, "Unexpected owned musical strike count")
    strike_clock = 0
    command_ordinals = {row["label"]: row["ordinal"] for row in report["commands"]}
    for index, strike in enumerate(report["strikes"]):
        take = "a" if index < 6 else "b"
        planned = review.HIT_TIMES[index % 6] + (0 if take == "a" else (timing[0] + 500) // 1000)
        down, up = 1 | (16 << 16), 1 | (16 << 16) | (1 << 30) | (1 << 31)
        need(set(strike) == {"pid", "hwnd", "key", "planned_ms", "before_frame", "after_frame", "physical", "scan", "keydown_lparam", "keyup_lparam", "message", "take", "command", "before_ns", "after_ns"}
             and same(strike["pid"], owner["pid"]) and same(strike["hwnd"], owner["hwnd"])
             and same(strike["key"], 0x51) and same(strike["scan"], 16) and strike["physical"] is False
             and same(strike["keydown_lparam"], down) and same(strike["keyup_lparam"], up)
             and strike["message"] == "WM_KEYDOWN/WM_KEYUP" and strike["take"] == take
             and same(strike["planned_ms"], planned)
             and same(strike["command"], command_ordinals["play_" + take])
             and uint(strike["before_ns"]) and uint(strike["after_ns"])
             and max(strike_clock, seen["ready" if take == "a" else "closed_before_b"]["monotonic_ns"])
                 <= strike["before_ns"] <= strike["after_ns"] <= seen[take + "_finished"]["monotonic_ns"]
             and planned * 441 // 10 <= strike["before_frame"] <= strike["after_frame"] <= (planned + 100) * 441 // 10,
             "Musical strike ownership differs")
        strike_clock = strike["after_ns"]
    for step in ("a_mismatch", "a_repeat_refused"):
        loaded_detail(seen[step], decoded_details[0], raw_details[0], snapshots)
    for step in ("b_detail", *(f"b_event_{n}" for n in range(1, 8)), "saved_returned"):
        loaded_detail(seen[step], decoded_details[2], raw_details[2], snapshots)
    need(evidence_file(root, report["fixture"]) == review.fixture_bytes(), "Authorized synthetic fixture changed")
    capture_names = [c.get("file") for c in report["captures"]]
    need(tuple(capture_names) == FRAMES, "Actual retained frame coverage")
    capture_stages = ("a_saved", "calibration_review", "a_mismatch", "local_returned", "saved_setup", "saved_returned")
    for capture, step in zip(report["captures"], capture_stages, strict=True):
        raw = regular(root, capture["file"]).read_bytes()
        need(same(capture["pid"], owner["pid"]) and same(capture["hwnd"], owner["hwnd"])
             and same(capture["command"], seen[step]["command"]) and capture["step"] == step
             and same(capture["width"], 880) and same(capture["height"], 520) and same(capture["dpi"], 96)
             and capture["capture"] == "WM_PRINTCLIENT/owned destination; exact submitted bytes"
             and digest(raw) == capture["sha256"],
             "Actual PNG bytes/geometry differ")
        _, _, rgb = review.png_pixels(raw, review.SIZE)
        colors = len(set(zip(rgb[0::3], rgb[1::3], rgb[2::3])))
        need(type(capture["colors"]) is int and capture["colors"] == colors >= 8, "Blank or substituted native frame")
    return dict(schema="pianino.retained-return.readback.v1", passed=True,
                product_commit=PRODUCT, proof_commit=report["proof_commit"], processes=1, clean_exits=1,
                full_takes=2, local_clips=1, saved_clips=1, completed_summaries=4,
                preserved_detail_pairs=2, csv_exports=4, calibration_responses=24, owned_strikes=12,
                actual_profile_mismatch_refusals=1, saved_event_cursor=7,
                calibration=dict(offset_us=timing[0], identity=timing[1], synthetic=True),
                physical_input=False, physical_sound=False, full_acceptance=False, rebuilt=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    report = parse((args.output / "native.json").read_bytes())
    result = verify_native(args.output, report)
    print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__":
    main()
