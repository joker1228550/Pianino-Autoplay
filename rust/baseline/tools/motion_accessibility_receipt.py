"""Independent retained-byte checks for U03 decorative-motion preferences."""
import argparse
from collections import Counter
from hashlib import sha256
import json
import math
from pathlib import Path, PureWindowsPath
import re
import subprocess

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from browser_receipt import png_pixels
from r2_personal_assist_receipt import (FLAGS as PERSONAL_FLAGS, ROOT, checked_binary,
    source_tree, skill_bytes)
from r2_personal_assist_inputs import (BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI,
    fixture_bytes, variant_bytes)
from r2_settings_receipt import source_binding as settings_sources

SCHEMA = "pianino.motion-accessibility.native.v1"
FLAGS = (*PERSONAL_FLAGS, "changed_windows_animation", "native_hud_effect_video",
         "physical_monitor_dpi", "narrator_manual")
PROCESSES = ("motion", "motion-restart", "motion-canonical")
CURSOR_STEPS = ("cursor-first", "cursor-second", "cursor-third")
PROFILE = Path("work/profile/Local/PianinoStudio/NeonPreview/appearance-settings.v1")
SYSTEM_BYTES = b"PNAPPR1\0" + bytes((100,))
REDUCED_BYTES = b"PNAPPR3\0" + bytes((100, 0, 1))
METRICS = (31, 34, 35, 37, 38, 41, 42, 43, 44, 45)
SOURCE_METRICS = (0, 1, 2, 3, 5, 7, 8, 9, 11, 20, 29, 43, 70, 140, 141, 286,
    315, 316, 400, 402, 404, 690, 691, 692, 693, 694, 695, 697, 719, 790, 791, 792, 793, 981)
EXTRA_SOURCES = tuple("rust/crates/neon/src/" + name for name in (
    "appearance.rs", "appearance/system.rs", "canvas/overlay.rs", "accessibility.rs",
    "win/accessibility.rs", "win/accessibility/provider.rs", "win/playback.rs", "runtime.rs")) + tuple(
    "rust/baseline/tools/" + name for name in (
        "motion_accessibility_window.py", "motion_accessibility_receipt.py",
        "test_motion_accessibility_receipt.py")) + (".github/workflows/pianino-c9.yml",)
STEPS = (
    "motion-home", "motion-library", "motion-studio", "source-wide",
    "initial-settings", "initial-editor", "reduced-draft", "reduced-draft-small",
    "reduced-draft-wide", "reduced-cancelled-settings", "reduced-cancelled-studio",
    "save-settings", "save-original", "save-reduced-draft", "reduced-saved", "reduced-studio",
    "motion-restart-home", "motion-restart-library", "motion-restart-studio", "restart-wide",
    "cued", "system-settings", "system-original", "system-draft", "system-cancelled-settings",
    "system-cancelled-studio", "playing-first", "playing-second", "stopped",
    "canonical-settings", "canonical-original", "canonical-draft", "canonical-saved",
    "motion-canonical-home", "motion-canonical-library", "motion-canonical-studio", "canonical-wide",
)
ACTIONS = (
    ("motion-bind", "bind", None),
    ("motion-open-library", "invoke", "home.music"),
    ("motion-open-song", "invoke", "library.song.43"),
    ("open-initial-settings", "invoke", "navigation.settings"),
    ("open-initial-appearance", "invoke", "settings.appearance"),
    ("choose-reduced", "invoke", "appearance.motion.reduced"),
    ("cancel-reduced", "invoke", "appearance.cancel"),
    ("return-after-cancel", "invoke", "navigation.studio"),
    ("open-save-settings", "invoke", "navigation.settings"),
    ("open-save-appearance", "invoke", "settings.appearance"),
    ("save-reduced-choice", "invoke", "appearance.motion.reduced"),
    ("save-reduced", "invoke", "appearance.save"),
    ("return-reduced", "invoke", "navigation.studio"),
    ("motion-restart-bind", "bind", None),
    ("motion-restart-open-library", "invoke", "home.music"),
    ("motion-restart-open-song", "invoke", "library.song.43"),
    ("cue-reduced", "range", "studio.seek"),
    ("open-system-settings", "invoke", "navigation.settings"),
    ("open-system-appearance", "invoke", "settings.appearance"),
    ("choose-system", "invoke", "appearance.motion.system"),
    ("cancel-system", "invoke", "appearance.cancel"),
    ("return-after-system-cancel", "invoke", "navigation.studio"),
    ("play-reduced", "invoke", "studio.play"),
    ("stop-reduced", "invoke", "studio.stop"),
    ("open-canonical-settings", "invoke", "navigation.settings"),
    ("open-canonical-appearance", "invoke", "settings.appearance"),
    ("canonical-system-choice", "invoke", "appearance.motion.system"),
    ("canonical-save", "invoke", "appearance.save"),
    ("motion-canonical-bind", "bind", None),
    ("motion-canonical-open-library", "invoke", "home.music"),
    ("motion-canonical-open-song", "invoke", "library.song.43"),
    ("client_quit", "quit", None),
)
BOUNDARIES = dict(zip(STEPS, (
    "motion-bind", "motion-open-library", "motion-open-song", "motion-open-song",
    "open-initial-settings", "open-initial-appearance", "choose-reduced", "choose-reduced",
    "choose-reduced", "cancel-reduced", "return-after-cancel", "open-save-settings",
    "open-save-appearance", "save-reduced-choice", "save-reduced", "return-reduced",
    "motion-restart-bind", "motion-restart-open-library", "motion-restart-open-song",
    "motion-restart-open-song", "cue-reduced", "open-system-settings", "open-system-appearance",
    "choose-system", "cancel-system", "return-after-system-cancel", "play-reduced", "play-reduced",
    "stop-reduced", "open-canonical-settings", "open-canonical-appearance",
    "canonical-system-choice", "canonical-save", "motion-canonical-bind",
    "motion-canonical-open-library", "motion-canonical-open-song", "motion-canonical-open-song",
), strict=True))
EDITORS = {"initial-editor": 0, "reduced-draft": 1, "reduced-draft-small": 1,
    "reduced-draft-wide": 1, "save-original": 0, "save-reduced-draft": 1,
    "system-original": 1, "system-draft": 0, "canonical-original": 1, "canonical-draft": 0}
PROFILE_CHECKS = (
    ("motion-studio", None), ("reduced-draft-small", None), ("reduced-cancelled-studio", None),
    ("reduced-saved", REDUCED_BYTES), ("restart-wide", REDUCED_BYTES),
    ("system-draft", REDUCED_BYTES), ("system-cancelled-studio", REDUCED_BYTES),
    ("stopped", REDUCED_BYTES), ("canonical-saved", SYSTEM_BYTES), ("canonical-wide", SYSTEM_BYTES),
)
PROFILE_FILES = {"reduced-saved.bin": REDUCED_BYTES, "reduced-restarted.bin": REDUCED_BYTES,
    "reduced-after-playback.bin": REDUCED_BYTES, "system-saved.bin": SYSTEM_BYTES,
    "system-restarted.bin": SYSTEM_BYTES}
FILES = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
         "source-after.mid", "variant-after.mid", "skill-after.json", *PROFILE_FILES)
CAPTURES = {
    "motion-draft-880x520.png": ("reduced-draft-small", (880, 520)),
    "motion-playing-first-1366x768.png": ("playing-first", (1366, 768)),
    "motion-playing-second-1366x768.png": ("playing-second", (1366, 768)),
}


def digest(raw):
    return sha256(raw).hexdigest()


def source_binding(commit):
    rows = settings_sources(commit)
    known = {row["file"] for row in rows}
    for name in EXTRA_SOURCES:
        if name not in known:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT),
                    "uncommitted motion proof source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    return rows


def command_contract(commands):
    actual = [(r.get("label"), r.get("request", {}).get("op"), r.get("request", {}).get("id"))
              for r in commands if r.get("request", {}).get("op") != "snapshot"]
    require(actual == list(ACTIONS), "motion exact ordinary action sequence")
    for row in commands:
        request, label = row["request"], row["label"]
        op = request["op"]
        if op in ("invoke", "range"):
            require(set(request) == {"op", "id", "text", "number"} and request["text"] == ""
                    and type(request["number"]) in (int, float)
                    and request["number"] == (1.25 if op == "range" else 0), "motion action payload")
        elif op == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", label)
            require(request == dict(op="snapshot") and match is not None and match[1] in (*STEPS, *CURSOR_STEPS)
                    and int(match[2]) < 20, "motion snapshot bound")
        elif op == "bind":
            require(set(request) == {"op", "pid", "hwnd"} and all(type(request[k]) is int
                    and request[k] > 0 for k in ("pid", "hwnd")), "motion bind payload")
        else:
            require(op == "quit" and request == dict(op="quit"), "motion unexpected operation")


def observation_order(rows, commands):
    require([r.get("step") for r in rows] == list(STEPS), "motion exact observation sequence")
    previous = 0
    for row in rows:
        ordinal, step = row.get("command"), row["step"]
        require(type(ordinal) is int and previous < ordinal <= len(commands), "motion reused observation")
        command = commands[ordinal - 1]
        require(command["request"]["op"] == "snapshot" and command["label"].startswith(step + "-snapshot-"),
                "motion observation rebound to another snapshot")
        actions = [r["label"] for r in commands[:ordinal - 1] if r["request"]["op"] != "snapshot"]
        require(actions and actions[-1] == BOUNDARIES[step], "motion observation crossed action boundary")
        previous = ordinal
    return {r["step"]: r for r in rows}


def motion_editor(nodes, selected):
    require(type(selected) is int and selected in (0, 1), "motion draft value")
    group = nodes.get("appearance.motion", {})
    identity = "appearance.motion." + ("reduced" if selected else "system")
    require(group.get("control_type") == 50008 and 10001 in group.get("patterns", [])
            and group.get("multiple_selection") is False and group.get("selection_required") is True
            and group.get("selection") == [identity], "motion required single selection group")
    for value, name, title in ((0, "system", "Учитывать Windows"), (1, "reduced", "Меньше движения")):
        row = nodes.get("appearance.motion." + name, {})
        require(row.get("name") == title and row.get("control_type") == 50007
                and {10000, 10010} <= set(row.get("patterns", []))
                and row.get("parent") == row.get("selection_container") == "appearance.motion"
                and row.get("selected") is (selected == value)
                and row.get("enabled") is True and row.get("offscreen") is False,
                "motion choice missing, stale, or inaccessible")
    for name in ("save", "cancel", "reset"):
        row = nodes.get("appearance." + name, {})
        require(row.get("control_type") == 50000 and 10000 in row.get("patterns", [])
                and row.get("enabled") is True and row.get("offscreen") is False,
                "motion explicit Save/Cancel/Reset missing")


def observation_policy(row, applied, draft):
    values, system = row.get("motion_metrics", {}), row.get("system_animation", {})
    require(set(values) == {str(k) for k in METRICS} and all(type(v) is int for v in values.values()),
            "motion metric inventory/types")
    require(values["31"] == 100 and values["37"] == 0 and values["41"] == applied
            and values["42"] == draft and values["35"] == int(draft != -1)
            and values["34"] == (100 if draft != -1 else 0)
            and values["38"] == (0 if draft != -1 else -1), "motion draft/applied isolation")
    require(type(row.get("hud_still")) is int and row["hud_still"] in (0, 1)
            and values["43"] in (-1, 0, 1) and values["45"] in (-1, 0, 1)
            and values["44"] == int(applied == 0 and values["43"] == 1 and row["hud_still"] == 0),
            "motion actual renderer policy")
    require(set(system) == {"before", "after", "before_ns", "after_ns"}
            and all(type(system[k]) is int for k in ("before_ns", "after_ns"))
            and 0 < system["before_ns"] <= system["after_ns"], "motion independent getter interval")
    for key in ("before", "after"):
        result = system[key]
        require(set(result) == {"succeeded", "value"} and type(result["succeeded"]) is bool
                and type(result["value"]) is int
                and result["value"] in ((0, 1) if result["succeeded"] else (-1,)),
                "motion independent GET result")
    stable = system["before"] == system["after"]
    if stable:
        require(values["43"] == values["45"] == system["before"]["value"],
                "motion cached/fresh state differs from stable independent observation")
    return stable


def slider(nodes, *, exact=None):
    row = nodes.get("studio.seek", {})
    values = row.get("range", [])
    require(row.get("control_type") == 50015 and 10003 in row.get("patterns", [])
            and row.get("enabled") is True and row.get("offscreen") is False
            and row.get("range_readonly") is False and len(values) == 5
            and all(type(v) in (int, float) and math.isfinite(v) for v in values)
            and values[1] == 0 <= values[0] <= values[2] and values[3] > 0 and values[4] > 0,
            "motion functional seek control")
    require(exact is None or values[0] == exact, "motion changed retained source cue")
    return values[0]


def cursor_progress(before, samples, nodes, policies):
    require(len(samples) == 3 and type(before["values"]["0"]) is int
            and all(type(row["frame"]) is int for row in samples),
            "motion integer source frames")
    require(before["phase"] == "Ready" and before["values"]["0"] == 55125,
            "motion explicit ready cue missing")
    require(all(row["phase"] == "Playing" for row in samples)
            and 55125 < samples[0]["frame"] < samples[1]["frame"] < samples[2]["frame"],
            "motion player cursor did not advance twice")
    require(1.25 < slider(nodes[samples[0]["command"]]) < slider(nodes[samples[1]["command"]])
            < slider(nodes[samples[2]["command"]]),
            "motion displayed cursor did not advance")
    require(len(policies) == 2 and all(row["motion_metrics"]["41"] == 1
            and row["motion_metrics"]["44"] == 0 for row in policies),
            "motion cursor measured without Reduced applied")


def cursor_boundaries(samples, by_step, commands):
    require([row.get("step") for row in samples] == list(CURSOR_STEPS), "motion three bare cursor samples missing")
    before, after = by_step["playing-first"], by_step["playing-second"]
    first, second, third = samples
    require(all(type(row.get("command")) is int for row in samples)
            and before["command"] < first["command"] < second["command"] < third["command"] < after["command"],
            "motion cursor samples are not between their policy observations")
    for row in samples:
        require(row.get("process") == "motion-restart" and row.get("pid") == before["pid"] == after["pid"]
                and row.get("hwnd") == before["hwnd"] == after["hwnd"]
                and row.get("size") == [1366, 768] and type(row.get("frame")) is int
                and row.get("phase") == "Playing", "motion bare cursor owner/phase")
        command = commands[row["command"] - 1]
        require(command["request"] == dict(op="snapshot")
                and command["label"].startswith(row["step"] + "-snapshot-"), "motion bare cursor response rebound")
    # Three increasing values need two updates after the first sample. This
    # cannot be satisfied by the one deferred full timer capture allowed after
    # the preceding ordinary diagnostics. No full observation or action may
    # refresh the tree between these raw UIA samples.
    for begin, end in ((first, second), (second, third)):
        require(all(row["request"] == dict(op="snapshot")
                    and row["label"].startswith(end["step"] + "-snapshot-")
                    for row in commands[begin["command"]:end["command"]]),
                "motion intervening action/read refreshed the cursor sequence")


def profile_checks(checks, by_step):
    require([r.get("step") for r in checks] == [name for name, _ in PROFILE_CHECKS], "motion profile boundaries")
    for row, (step, expected) in zip(checks, PROFILE_CHECKS, strict=True):
        observed = by_step[step]
        require(row.get("command") == observed["command"] and row.get("pid") == observed["pid"]
                and row.get("process") == observed["process"] and row.get("stage_exists") is False
                and row.get("exists") is (expected is not None), "motion profile publication timing")
        if expected is None:
            require("bytes" not in row and "sha256" not in row, "motion absent profile fabricated bytes")
        else:
            require(row.get("bytes") == len(expected) and row.get("sha256") == digest(expected),
                    "motion persisted profile differs")


def verify(root, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and report.get("tree") == source_tree(commit) and report.get("execution_completed") is True
            and report.get("clean_exits") == 3 and report.get("cleanup_errors") == []
            and "failure" not in report and all(report.get(k) is False for k in FLAGS)
            and report.get("fixture_clocked_output") is True and report.get("synthetic_bank") is True
            and report.get("read_only_system_getter") is True
            and type(report.get("elapsed_ms")) is int and 0 < report["elapsed_ms"] <= 180000,
            "motion execution/scope/budget")
    require(report.get("source_files") == source_binding(commit), "motion exact source binding")
    files = {r["file"]: checked(root, r) for r in report["files"]}
    require(set(files) == set(FILES) and len(files) == len(report["files"]), "motion retained file inventory")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes(), "motion changed source/skill")
    require(all(files[name] == value for name, value in PROFILE_FILES.items())
            and (root / PROFILE).read_bytes() == SYSTEM_BYTES
            and not (root / PROFILE).with_name(PROFILE.name + ".writing").exists()
            and not (root / PROFILE).with_name("assist-settings.v1").exists(), "motion saved/restarted/canonical bytes")
    inputs = parse_json(files["focused-inputs.json"])
    require(all(inputs.get(k) == report.get(k) for k in ("commit", "tree", "exe_sha256", "bank_sha256"))
            and inputs.get("bank_sha256") == BANK_SHA256 and inputs.get("ci_bank_fixture") == CI_BANK_FIXTURE,
            "motion exact executable/input binding")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent / "bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners = report.get("processes", [])
    attempts = report.get("launch_attempts", [])
    require([r.get("label") for r in owners] == list(PROCESSES) and len(attempts) == 3
            and len({r.get("pid") for r in owners}) == 3, "motion separate processes")
    for owner, attempt in zip(owners, attempts, strict=True):
        args = owner.get("args")
        require(all(type(owner.get(k)) is int and owner[k] > 0 for k in ("pid", "hwnd"))
                and isinstance(args, list) and len(args) == 6
                and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
                and PureWindowsPath(args[0]).name == "pianino-neon.exe"
                and all(attempt.get(k) == owner[k] for k in ("label", "pid", "args"))
                and attempt.get("ci_bank_fixture") == CI_BANK_FIXTURE, "motion ordinary owned launch")
        for stream in ("stdout", "stderr"):
            name = owner["label"] + "-" + stream + ".log"
            require(attempt.get(stream) == name and (root / name).is_file()
                    and (root / name).stat().st_size <= 4*1024*1024, "motion startup log")
    require(report.get("process_exits") == [dict(label=r["label"], pid=r["pid"], code=0) for r in owners],
            "motion clean process exits")
    owners = {r["label"]: r for r in owners}
    commands = report["commands"]
    command_contract(commands)
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    require(len(replies) == len(commands) + 1 and report.get("client_exit") == 0
            and replies[0] == report.get("client") == dict(ready=True, apartment="MTA", api="System.Windows.Automation"),
            "motion real UIA transcript")
    bound, snapshots, labels = None, {}, set()
    for ordinal, (row, reply, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        require(row.get("ordinal") == ordinal and row["label"] not in labels
                and row.get("response_bytes") == len(line) and row.get("response_sha256") == digest(line),
                "motion exact command/response bytes")
        labels.add(row["label"])
        request, result = row["request"], reply.get("result")
        if request["op"] == "snapshot" and reply.get("ok") is False:
            require(reply.get("error") == "System.Windows.Automation.ElementNotAvailableException"
                    and reply.get("hresult") == -2147220991, "motion unrelated snapshot error")
            continue
        require(reply.get("ok") is True, "motion native action failed")
        if request["op"] == "bind":
            name = row["label"].removesuffix("-bind")
            bound = owners[name]
            require(request["pid"] == result.get("process_id") == bound["pid"]
                    and request["hwnd"] == result.get("native_window_handle") == bound["hwnd"]
                    and result.get("automation_id") == "pianino.studio", "motion UIA owner binding")
        elif request["op"] == "snapshot":
            require(bound is not None, "motion unbound snapshot")
            snapshots[ordinal] = (bound["label"], tree(result, bound["pid"]))
        else:
            require(bound is not None and result is True, "motion action response")
    rows = report["observations"]
    by_step = observation_order(rows, commands)
    nodes = {ordinal: entry[1] for ordinal, entry in snapshots.items()}
    stable_samples = 0
    for index, row in enumerate(rows):
        step, ordinal = row["step"], row["command"]
        owner = owners[row["process"]]
        require(ordinal in snapshots and snapshots[ordinal][0] == row["process"]
                and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"]
                and row.get("kind") == "studio", "motion observation owner")
        geometry(nodes[ordinal], row["size"])
        require(set(row.get("values", {})) == {str(k) for k in SOURCE_METRICS}
                and all(type(v) is int for v in row["values"].values())
                and set(row.get("document_metrics", {})) == {"18", "19"}
                and all(type(v) is int for v in row["document_metrics"].values()), "motion source metric inventory/types")
        applied = int(STEPS.index("reduced-saved") <= index < STEPS.index("canonical-saved"))
        stable_samples += int(observation_policy(row, applied, EDITORS.get(step, -1)))
        require(row.get("game_open") == 0 and row["values"]["43"] == row["values"]["981"] == 0,
                "motion opened audition/practice/game")
        expected_phase = "Playing" if step in ("playing-first", "playing-second") else (
            "Stopped" if STEPS.index("stopped") <= index <= STEPS.index("canonical-saved") else "Ready")
        require(row["phase"] == expected_phase, "motion unexpected transport phase")
        if step in EDITORS:
            motion_editor(nodes[ordinal], EDITORS[step])
        elif "studio.play" in nodes[ordinal]:
            require(nodes[ordinal].get("studio.mode.automatic", {}).get("selected") is True,
                    "motion did not use ordinary Automatic source")
        initial = by_step[row["process"] + "-studio"]
        if ordinal >= initial["command"]:
            require(initial["values"]["286"] == 43 and initial["values"]["70"] == 9
                    and initial["values"]["0"] == 0 and initial["values"]["316"] > 0
                    and re.fullmatch(r"[0-9a-f]{64}", initial.get("project_sha256", ""))
                    and row["project_sha256"] == initial["project_sha256"]
                    and row["document_metrics"] == initial["document_metrics"]
                    and all(row["values"][k] == initial["values"][k] for k in ("70", "286", "316")),
                    "motion replaced or edited original source")
            if row["process"] != "motion-restart":
                require(row["values"]["0"] == 0, "motion choice started or sought source")
            elif index < STEPS.index("cued"):
                require(row["values"]["0"] == 0, "motion restart auto-started")
            elif index < STEPS.index("playing-first"):
                require(row["values"]["0"] == 55125, "motion settings changed retained cue")
            elif index > STEPS.index("stopped"):
                require(row["values"]["0"] == by_step["stopped"]["values"]["0"], "motion canonical save moved stopped source")
    require(stable_samples > 0, "motion has no stable independent OS observation")
    slider(nodes[by_step["cued"]["command"]], exact=1.25)
    slider(nodes[by_step["system-cancelled-studio"]["command"]], exact=1.25)
    samples = report.get("cursor_samples", [])
    cursor_boundaries(samples, by_step, commands)
    for row in samples:
        require(row["command"] in snapshots and snapshots[row["command"]][0] == "motion-restart",
                "motion bare cursor snapshot owner")
        geometry(nodes[row["command"]], row["size"])
    cursor_progress(by_step["system-cancelled-studio"], samples, nodes,
                    (by_step["playing-first"], by_step["playing-second"]))
    profile_checks(report.get("profile_checks", []), by_step)
    refreshes = report.get("system_refresh_requests", [])
    require(len(refreshes) == 3, "motion refresh-probe inventory")
    for row, name in zip(refreshes, PROCESSES, strict=True):
        owner = owners[name]
        require(row == dict(process=name, pid=owner["pid"], hwnd=owner["hwnd"], message=26,
                    wparam=0, lparam=0, command=next(r["ordinal"] for r in commands if r["label"] == name + "-bind"),
                    kind="owned read-only refresh probe; not an OS broadcast"), "motion refresh probe differs")
    captures = report.get("captures", [])
    require({r.get("file") for r in captures} == set(CAPTURES) and len(captures) == len(CAPTURES), "motion capture inventory")
    for capture in captures:
        step, size = CAPTURES[capture["file"]]
        row = by_step[step]
        require(capture.get("step") == step and capture.get("command") == row["command"]
                and capture.get("pid") == row["pid"] and capture.get("hwnd") == row["hwnd"]
                and capture.get("dpi") == 96 and tuple(row["size"]) == size
                and (capture.get("width"), capture.get("height")) == size
                and capture.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes", "motion capture binding")
        _, _, pixels = png_pixels(checked(root, capture), size)
        colors = Counter(zip(pixels[0::3], pixels[1::3], pixels[2::3]))
        require(capture.get("colors") == len(colors) and len(colors) >= 8
                and sum(count for color, count in colors.items() if max(color) > 150) >= 100, "motion blank capture")
    return dict(schema=SCHEMA, passed=True, commit=commit, tree=report["tree"],
        reduced_cancel_save_restart=True, system_cancel_and_canonical_restart=True,
        source_and_ready_cue_preserved=True, reduced_functional_cursor_advanced=True,
        stable_read_only_os_observations=stable_samples, captures=len(captures),
        bare_uia_cursor_samples=3,
        changed_windows_animation=False, native_hud_effect_video=False, physical_audio=False, full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    encoded = json.dumps(verify(args.folder, args.commit), ensure_ascii=False, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded, encoding="utf-8", newline="\n")
    print(encoded, end="")


if __name__ == "__main__":
    main()
