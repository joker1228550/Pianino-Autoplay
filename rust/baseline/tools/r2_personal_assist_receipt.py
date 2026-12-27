"""Independent retained-byte reader for the ordinary measured Assist workflow.

Synthetic refusal tests are separate from native Windows evidence. No music,
models, executable or external URL is acquired or run by this reader.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import re
import struct
import subprocess

from accessibility_receipt import node_bounds, parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import LEVELS, MODES, SPEEDS, geometry, choice_contract
from attempt_review_receipt import fixture_bytes, summary
from browser_receipt import png_pixels
from r2_personal_assist_inputs import (BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, FONTS, FONT_ROOT,
    SCHEMA as INPUT_SCHEMA, VARIANT_TITLE, variant_bytes)

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.r2-personal-assist.native.v1"
PANEL_CLASS = "Pianino.Neon.Assist.Settings"
METRIC = 0x81e4
FLAGS = ("physical_input", "physical_sound", "physical_game", "production_acceptance",
         "full_tz_accepted", "measured_user_skill", "native_file_dialog_verified",
         "network_inputs", "model_weights", "sampled_piano_quality")
CAPTURES = {
    "home-880x520.png": (880, 520),
    "assessment-ready-880x520.png": (880, 520),
    "studio-1366x768.png": (1366, 768),
    "studio-880x520.png": (880, 520),
    "learning-880x520.png": (880, 520),
    "manual-stopped-880x520.png": (880, 520),
    "fixed-stopped-880x520.png": (880, 520),
    "adaptive-stopped-1366x768.png": (1366, 768),
    "personal-fixed-panel.png": (680, 510),
    "personal-adaptive-panel.png": (680, 510),
    "restarted-choice-panel.png": (680, 510),
    "assist-library-switched-1366x768.png": (1366, 768),
    "assist-library-refused-1366x768.png": (1366, 768),
}
CAPTURE_STEPS = {
    "home-880x520.png": "initial-home",
    "assessment-ready-880x520.png": "empty-assessment-ready",
    "studio-1366x768.png": "studio-wide",
    "studio-880x520.png": "studio-compact",
    "learning-880x520.png": "learning-ready",
    "manual-stopped-880x520.png": "manual-ready",
    "fixed-stopped-880x520.png": "fixed-stopped",
    "adaptive-stopped-1366x768.png": "adaptive-stopped-wide",
    "personal-fixed-panel.png": "fixed-selected",
    "personal-adaptive-panel.png": "adaptive-selected",
    "restarted-choice-panel.png": "restart-saved",
    "assist-library-switched-1366x768.png": "assist-library-switched",
    "assist-library-refused-1366x768.png": "assist-library-refused",
}
FILES = ("original.mid", "source-after.mid", "skill-initial.json", "skill-changed.json",
         "skill-after.json", "preferences-fixed.bin", "preferences-adaptive.bin",
         "preferences-restarted.bin", "focused-inputs.json", "variant.mid", "variant-after.mid",
         "corrupt.mid", "corrupt-after.mid", "history-before-library-refusal.bin", "history-after-library-refusal.bin")
SOURCES = (".github/workflows/pianino-r2-personal-assist.yml", ".github/workflows/pianino-c9.yml", *("rust/baseline/tools/" + name
    for name in ("r2_personal_assist_window.py", "r2_personal_assist_receipt.py",
                 "r2_personal_assist_inputs.py", "fixtures/r2-c8-practice.pnh", "fixtures/r2-c8-practice.json",
                 "test_r2_personal_assist_receipt.py", "assist_owner_window.py",
                 "accessibility_client.cs", "accessibility_client.ps1", "accessibility_window.py",
                 "assist_owner_receipt.py", "attempt_review_receipt.py", "desktop_settings_window.py")),
    *("rust/crates/neon/src/" + name for name in ("win/assist_settings.rs", "win/document.rs", "assist_preferences.rs", "assist_preferences/tests.rs",
        "training.rs", "training/setup.rs", "training/game_setup.rs", "training/game_setup/tests.rs",
        "training/profile.rs", "training/preferences.rs", "keys.rs", "win/game.rs", "win/game/assist_setup.rs",
        "training/clip_tests.rs", "training/saved_clip.rs", "studio_navigation.rs", "canvas.rs", "desk.rs", "help.rs", "lib.rs", "bank_input.rs",
        "canvas/navigation.rs", "canvas/workspace.rs", "canvas/workspace/learning.rs", "canvas/home.rs", "canvas/manual.rs", "canvas/quick_music.rs", "canvas/source.rs",
        "canvas/game.rs", "canvas/hud_controls.rs", "canvas/text_layout.rs", "canvas/calibrate.rs",
        "canvas/calibrate/skills.rs", "skill_test.rs", "skill_test/surface.rs", "canvas/lesson.rs", "win.rs", "win/accessibility/actions.rs",
        "win/accessibility/scene.rs", "win/workspace.rs", "win/workspace/learning.rs", "win/navigation.rs", "win/manual.rs", "win/home.rs", "win/shortcuts.rs",
        "win/calibrate.rs", "win/calibrate/exercise.rs", "win/help.rs", "win/music.rs", "win/music/quick.rs",
        "win/document/loading.rs", "win/source.rs", "win/catalog.rs", "notes.rs", "notes/archive.rs")),
    *("rust/crates/midi/" + name for name in ("src/lib.rs", "src/archive.rs", "src/editor.rs", "src/song_identity.rs", "tests/identities.rs")),
    *("rust/crates/assist/src/" + name for name in ("lib.rs", "plan.rs", "plan/measured.rs", "plan/measured/tests.rs",
        "fixed/skill.rs", "game_plan.rs", "game_plan/tests.rs", "majestic.rs", "majestic/provenance.rs", "majestic/timing.rs")),
    "rust/crates/assist/tests/review_provenance.rs",
    *("rust/crates/preview/src/" + name for name in ("practice.rs", "practice/session.rs", "practice/session/archive.rs",
        "practice/session/exercise.rs", "practice/session/tests.rs", "practice/session/tests/measured.rs")),
    "rust/crates/preview/src/bank.rs", *(FONT_ROOT + "/" + name for name in FONTS),
    "rust/baseline/tools/webview2_loader.py", "rust/baseline/tools/draft_transfer_inputs.py",
    "rust/vendor/webview2-loader/x64/WebView2Loader.dll", "rust/vendor/webview2-loader/LICENSE.txt",
    "rust/vendor/webview2-loader/UPSTREAM.json")


def digest(raw):
    return sha256(raw).hexdigest()


def completed_library_history(raw):
    """Read the PNLEARN1 title and completion fields after its timestamp.

    The checked 23-field row layout is timestamp, title, kind, outcome, ... .
    C8 accidentally treated timestamp as title and kind as outcome, rejecting
    the real completed row even after the application had durably saved it.
    """
    return any(row["fields"][1] == VARIANT_TITLE
               and row["fields"][2] == "Пьеса"
               and row["fields"][3] == "Завершено" for row in summary(raw))


def checked_binary(root, name, inputs, prefix):
    """Read a whole executable pinned by the retained producer's input record.

    C7 inputs recorded SHA256 only. Their observed length is a bounded read,
    not an invented expected size. Later producers also record exact lengths.
    Ordinary retained files continue to require checked()'s size and digest.
    """
    require(name == {"exe": "pianino-neon.exe", "worker": "pianino-profile.exe"}.get(prefix),
            "R2 binary input identity")
    expected = inputs.get(prefix + "_sha256")
    require(isinstance(expected, str) and re.fullmatch(r"[0-9a-f]{64}", expected),
            "R2 binary input digest")
    path = root / name
    require(path.is_file() and not path.is_symlink(), "R2 retained binary must be a regular file: " + name)
    size = path.stat().st_size
    require(64 <= size <= 256*1024*1024, "R2 retained binary length bound: " + name)
    expected_size = inputs.get(prefix + "_bytes")
    if prefix + "_bytes" in inputs:
        require(type(expected_size) is int and expected_size == size,
                "R2 retained binary expected length differs: " + name)
    with path.open("rb") as stream:
        raw = stream.read(256*1024*1024 + 1)
    require(len(raw) == size and digest(raw) == expected, "R2 retained binary digest differs: " + name)
    pe = int.from_bytes(raw[60:64], "little")
    require(raw[:2] == b"MZ" and 64 <= pe <= len(raw)-26 and raw[pe:pe+4] == b"PE\0\0"
            and int.from_bytes(raw[pe+4:pe+6], "little") == 0x8664
            and int.from_bytes(raw[pe+24:pe+26], "little") == 0x20b,
            "R2 retained binary is not an AMD64 PE32+ executable: " + name)
    return raw


def active_section(nodes, section):
    """Require the selected rail destination, or the closed compact drawer."""
    destination = nodes.get("navigation." + section)
    if destination is not None:
        label = {"studio": "Студия", "learning": "Обучение"}[section]
        return (destination.get("selected") is True
                and destination.get("name") == label + " · выбран"
                and destination.get("offscreen") is False)
    menu = nodes.get("navigation.menu", {})
    return (menu.get("control_type") == 50000 and menu.get("name") == "Разделы"
            and menu.get("offscreen") is False and menu.get("enabled") is True
            and 10000 in menu.get("patterns", [])
            and not any(key.startswith("navigation.") and key != "navigation.menu" for key in nodes))


def explicit_invoke(request, identity):
    # Client.call writes these two defaults to the actual UIA wire. Retain
    # the historical compact shape while refusing payloads, unknown fields,
    # booleans and partial/default-looking requests from another operation.
    if not isinstance(request, dict) or request.get("op") != "invoke" or request.get("id") != identity:
        return False
    if set(request) == {"op", "id"}:
        return True
    return (set(request) == {"op", "id", "text", "number"}
            and request["text"] == "" and type(request["number"]) is int and request["number"] == 0)


def assist_entry(nodes):
    """An already selected mode is idempotent; its Profile action edits it."""
    mode = nodes.get("studio.mode.semi", {})
    require(type(mode.get("selected")) is bool, "Assist entry has no current mode selection")
    identity = "studio.skill.setup" if mode["selected"] else "studio.mode.semi"
    target = nodes.get(identity, {})
    require(target.get("control_type") == 50000 and target.get("enabled") is True
            and target.get("offscreen") is False and 10000 in target.get("patterns", []),
            "Assist entry action is not available: " + identity)
    return identity


def assist_entry_action(commands, observations, snapshots, prefix):
    row = observations[prefix + "-assist-entry"]
    require(row["kind"] == "studio" and row["phase"] in ("Ready", "Stopped")
            and row["game_open"] == row["values"]["43"] == 0,
            "Assist entry does not own an idle Studio")
    identity = assist_entry(snapshots[row["command"]][0])
    actions = [command for command in commands if command["label"] == prefix + "-open-assist"]
    require(len(actions) == 1 and actions[0]["ordinal"] == row["command"] + 1
            and explicit_invoke(actions[0]["request"], identity),
            "Assist entry did not invoke the action from its current selected mode")


def prepared_start(commands, observations, snapshots, prefix, *, prepared="assist-prepared", playing="assist-playing"):
    """Separate accepted setup from the later, explicit transport command."""
    row, started = observations[prepared], observations[playing]
    nodes = snapshots[row["command"]][0]
    expected = {prefix + "-prepare": "1006", prefix + "-start": "studio.play"}
    selected = [command for command in commands if command["label"] in expected]
    actions = {command["label"]: command for command in selected}

    require(len(selected) == len(expected) and set(actions) == set(expected)
            and all(explicit_invoke(actions[label]["request"], identity)
                    for label, identity in expected.items()), "Assist lacks explicit Prepare then Start")
    require(actions[prefix + "-prepare"]["ordinal"] < row["command"]
            < actions[prefix + "-start"]["ordinal"] < started["command"],
            "Assist started before the prepared state was observed")
    require(row["kind"] == "studio" and row["phase"] == "Ready"
            and row["values"]["0"] == row["values"]["43"] == row["game_open"] == 0
            and row["values"]["981"] == 1 and nodes.get("studio.play", {}).get("enabled") is True
            and nodes.get("studio.mode.semi", {}).get("selected") is True,
            "Assist preparation started output or failed to install the selected take")
    require(started["phase"] == "Playing" and started["values"]["981"] == 1
            and all(row[key] == started[key] for key in ("process", "pid", "hwnd", "project_sha256", "document_metrics")),
            "Assist Start changed its prepared owner or source")


def playing_studio(nodes):
    """Studio has three Learning shortcuts; the full Learning page does not have transport."""
    controls = (("studio.stop", True), ("studio.pause", True), ("studio.play", False),
                ("studio.skill.assess", False), ("studio.skill.review", False), ("studio.learn.fragment", False))
    return (all(nodes.get(name, {}).get("control_type") == 50000
                and nodes[name].get("enabled") is enabled and nodes[name].get("offscreen") is False
                and 10000 in nodes[name].get("patterns", []) for name, enabled in controls)
            and active_section(nodes, "studio")
            and nodes.get("studio.mode.semi", {}).get("enabled") is False
            and nodes.get("screen.status", {}).get("name") == "Воспроизведение"
            and not any(name in nodes for name in ("learning.assist", "learning.profile", "learning.calibration"))
            and not any(name.startswith("learning.assessment.") for name in nodes))


def measured_adaptive_constraint(before, after):
    require(before.get("phase") == after.get("phase") == "Ready"
            and before.get("kind") == after.get("kind") == "panel"
            and all(before.get(key) == after.get(key) for key in
                    ("process", "pid", "hwnd", "panel_hwnd", "panel_owner"))
            and before.get("parent_enabled") is False and after.get("parent_enabled") is False,
            "measured preview comparison changed its unstarted native owner")
    require(before.get("project_sha256") == after.get("project_sha256") == digest(fixture_bytes())
            and before.get("document_metrics") == after.get("document_metrics") == {"18": 0, "19": 0},
            "measured preview comparison changed its source or edits")
    left, right = before["panel_metrics"], after["panel_metrics"]
    require(tuple(left.get(key) for key in ("2", "3", "4"))
            == tuple(right.get(key) for key in ("2", "3", "4")) == (5, 2, 85),
            "measured preview comparison needs the same adaptive mode, ceiling and speed")
    require(left.get("1") == right.get("1") == 1
            and (left.get("9"), left.get("10")) == (0, 0)
            and (right.get("9"), right.get("10")) == (1, 1),
            "measured preview comparison lacks an explicit profile selection")
    require(left["5"] + left["6"] == right["5"] + right["6"] == 9
            and 0 < right["5"] < left["5"] < 9 and left["6"] < right["6"],
            "measured profile did not constrain the same adaptive choice")


def assessment_ready(nodes):
    expected = {"learning.assessment." + name for name in ("title", "ready", "status", "start", "cancel")}
    require({name for name in nodes if name.startswith("learning.assessment.")} == expected,
            "assessment Ready semantics are missing or belong to another stage")
    require(not any(name.startswith(("home.", "studio.", "piano.")) for name in nodes),
            "assessment Ready exposes an unrelated Home or Studio surface")
    require(active_section(nodes, "learning"), "assessment Ready lost its unified navigation")
    for name in ("title", "ready", "status"):
        row = nodes["learning.assessment." + name]
        require(row.get("control_type") == 50020 and row.get("name")
                and row.get("enabled") is True and row.get("offscreen") is False,
                "assessment Ready visible text is missing: " + name)
    require(nodes["learning.assessment.title"]["name"] == "Тест навыков"
            and "Играйте в момент подсветки" in nodes["learning.assessment.ready"]["name"]
            and "Shift" in nodes["learning.assessment.ready"]["name"],
            "assessment Ready instruction differs from the painted skills page")
    for name, caption in (("start", "Начать"), ("cancel", "Отмена")):
        row = nodes["learning.assessment." + name]
        require(row.get("control_type") == 50000 and row.get("name", "").startswith(caption)
                and row.get("enabled") is True and row.get("offscreen") is False
                and 10000 in row.get("patterns", []), "assessment Ready action unavailable: " + name)


def assessment_playing(nodes):
    expected = {"learning.assessment." + name for name in ("title", "playing", "status", "cancel")}
    require({name for name in nodes if name.startswith("learning.assessment.")} == expected
            and not any(name.startswith(("home.", "studio.", "piano.")) for name in nodes),
            "assessment Start did not expose the playing skills stage")
    require(active_section(nodes, "learning"), "assessment playing lost its unified navigation")
    for name in ("title", "playing", "status"):
        row = nodes["learning.assessment."+name]
        require(row.get("control_type") == 50020 and row.get("name")
                and row.get("enabled") is True and row.get("offscreen") is False,
                "assessment playing text is missing: " + name)
    require(nodes["learning.assessment.title"]["name"] == "Тест навыков", "assessment playing title differs")
    cancel = nodes["learning.assessment.cancel"]
    require(cancel.get("control_type") == 50000 and cancel.get("name", "").startswith("Отмена")
            and cancel.get("enabled") is True and cancel.get("offscreen") is False
            and 10000 in cancel.get("patterns", []), "assessment playing Cancel unavailable")


def learning_assist(nodes, *, enabled):
    row = nodes.get("learning.assist", {})
    require(row.get("control_type") == 50000 and row.get("enabled") is enabled
            and row.get("offscreen") is False and 10000 in row.get("patterns", [])
            and row.get("name") == "Настроить помощь"
            and active_section(nodes, "learning"),
            "Learning Assist entry is missing or unavailable")
    if not enabled:
        require(row.get("help"), "Learning Assist refusal has no explanation")
    require(not any(name.startswith(("studio.play", "studio.pause", "studio.stop", "piano.")) for name in nodes),
            "Learning Assist exposes hidden Studio playback")


def learning_prepared(nodes):
    """Preparation stays on Learning until its ordinary Back action is invoked."""
    learning_assist(nodes, enabled=True)
    for name, enabled in (("start", True), ("pause", False), ("stop", False)):
        row = nodes.get("learning.exercise." + name, {})
        require(row.get("control_type") == 50000 and row.get("enabled") is enabled
                and row.get("offscreen") is False and 10000 in row.get("patterns", []),
                "prepared Learning exercise is not idle: " + name)
    back = nodes.get("learning.back", {})
    require(back.get("control_type") == 50000 and back.get("name") == "Вернуться в студию"
            and back.get("enabled") is True and back.get("offscreen") is False
            and 10000 in back.get("patterns", []), "prepared Learning lacks its explicit Studio return")


def learning_prepared_start(commands, observations, snapshots, checks):
    """Keep Prepare, Ready Learning, Back, Ready Studio and Start distinct.

    Run 51985167116 completed Prepare #79 and rebound its owner #80. Its
    snapshots #81-100 correctly stayed on Learning; the old scenario waited
    for hidden Studio controls without invoking the visible Back action.
    """
    require({"fixed-selected", "fixed-prepared-learning", "fixed-prepared", "fixed-playing"}
            <= observations.keys(), "Learning preparation return observations missing")
    selected, before, after = (observations[name] for name in
                              ("fixed-selected", "fixed-prepared-learning", "fixed-prepared"))
    prepared_start(commands, observations, snapshots, "fixed", prepared="fixed-prepared", playing="fixed-playing")
    learning_prepared(snapshots[before["command"]][0])
    require(active_section(snapshots[after["command"]][0], "studio"),
            "Learning preparation did not return to the visible Studio")
    require(selected.get("kind") == "panel" and selected.get("phase") == "Ready"
            and selected.get("parent_enabled") is False and selected.get("panel_owner") == selected.get("hwnd"),
            "Learning preparation lost its selected modal owner")
    for row in (before, after):
        require(row.get("kind") == "studio" and row.get("phase") == "Ready" and row.get("game_open") == 0
                and all(row.get(key) == selected.get(key) for key in
                        ("process", "pid", "hwnd", "project_sha256", "document_metrics"))
                and row.get("project_sha256") == digest(fixture_bytes())
                and row.get("document_metrics") == {"18": 0, "19": 0},
                "Learning preparation return changed its idle owner or source")
    keys = ("0", "1", "2", "3", "5", "7", "8", "9", "11", "20", "29", "43", "70", "140", "141", "286", "404", "981")
    require(all(type(before["values"].get(key)) is int and type(after["values"].get(key)) is int
                and before["values"][key] == after["values"][key] for key in keys)
            and all(before["values"].get(str(key)) == value for key, value in
                    ((0, 0), (1, 0), (2, 0), (3, 0), (5, 85), (7, 0), (11, 4), (20, 0),
                     (29, 1), (43, 0), (70, 9), (140, -1), (141, -1), (286, 43), (404, 12250), (981, 1)))
            and before["values"].get("8") == selected.get("panel_metrics", {}).get("5"),
            "Learning preparation return changed the selected take, profile, position or score")
    route = [command for command in commands
             if selected["command"] < command["ordinal"] < observations["fixed-playing"]["command"]
             and command["request"].get("op") != "snapshot"]
    require([command["label"] for command in route]
            == ["fixed-prepare", "fixed-prepare-rebind", "fixed-return-studio", "fixed-start"],
            "Learning preparation bypassed the separate modal close, Back or Start")
    require(route[1]["request"] == dict(op="bind", pid=before["pid"], hwnd=before["hwnd"])
            and explicit_invoke(route[2]["request"], "learning.back")
            and route[0]["ordinal"] < route[1]["ordinal"] < before["command"]
            < route[2]["ordinal"] < after["command"] < route[3]["ordinal"],
            "Learning preparation return happened before the Ready observation")
    require({"fixed-prepared-learning", "fixed-prepared"} <= checks.keys(),
            "Learning preparation lacks saved preference observations")
    first, returned = (checks[name] for name in ("fixed-prepared-learning", "fixed-prepared"))
    require(first.get("command") == before["command"] and returned.get("command") == after["command"]
            and all(row.get("exists") is True and row.get("stage_exists") is False for row in (first, returned))
            and type(first.get("bytes")) is int and first["bytes"] >= 16
            and isinstance(first.get("sha256"), str) and re.fullmatch(r"[0-9a-f]{64}", first["sha256"])
            and all(first.get(key) == returned.get(key) for key in ("bytes", "sha256")),
            "Learning preparation return rewrote or lost the accepted preferences")


def learning_cancel_preserved(before, after):
    require(before.get("phase") == after.get("phase") == "Stopped"
            and all(before.get(key) == after.get(key) for key in ("process", "pid", "hwnd")),
            "Learning Assist Cancel changed its stopped owner")
    require(before.get("project_sha256") == after.get("project_sha256") == digest(fixture_bytes())
            and before.get("document_metrics") == after.get("document_metrics") == {"18": 0, "19": 0},
            "Learning Assist Cancel changed the source archive or edits")
    keys = ("0", "1", "2", "3", "5", "7", "8", "9", "11", "20", "29", "43", "70", "286", "404", "981")
    require(all(before["values"][key] == after["values"][key] for key in keys),
            "Learning Assist Cancel changed the take, profile, choice, position or score")
    require(all(before["values"][key] == value for key, value in
        (("5", 85), ("11", 4), ("29", 1), ("43", 0), ("70", 9), ("286", 43), ("404", 12250), ("981", 1))),
        "Learning Assist Cancel lacked the explicitly selected fixed take")


def capture_binding(name, row, observations):
    step = CAPTURE_STEPS.get(name)
    require(step is not None and row.get("file") == name and row.get("step") == step
            and step in observations, "R2 capture is bound to another visible state")
    observed = observations[step]
    require(all(row.get(key) == observed.get(key) for key in
                ("command", "process", "pid", "hwnd", "kind")),
            "R2 capture differs from its owned UIA observation")
    handle = observed.get("panel_hwnd") if observed["kind"] == "panel" else observed["hwnd"]
    require(type(handle) is int and handle > 0 and row.get("capture_hwnd") == handle,
            "R2 capture was not taken from the observed native window")
    if observed["kind"] == "panel":
        require(observed.get("panel_owner") == observed["hwnd"], "R2 capture modal owner differs")


def skill_bytes(offset=12.25):
    """A synthetic measurement record, never claimed to describe a real user."""
    return (json.dumps(dict(Schema=1,
        Layout="piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm",
        TestedUtc="2026-12-26T09:00:00.0000000Z", NotesPerSecond=1,
        RepeatGapMs=1000, MaxTravel=1, ChordKeys=1, TimingOffsetMs=offset,
        TimingSpreadMs=10, Correct=48, Total=72, Wrong=1, VerifiedChords=[]),
        separators=(",", ":")) + "\n").encode()


def preferences(raw):
    require((len(raw) == 11 or 16 <= len(raw) <= 128*1024+16)
            and raw[:8] == b"PNASST1\0" and raw[8] < 5
            and raw[9] in (0, 1) and raw[10] in (50, 70, 85, 100),
            "invalid strict Assist preference bytes")
    if len(raw) != 11:
        require(raw[11] in (0, 1) and struct.unpack_from("<I", raw, 12)[0] == len(raw)-16,
                "invalid canonical Assist preference length or hints")
        if raw[16:]:
            profile = parse_json(raw[16:])
            require(isinstance(profile, dict) and profile.get("Schema") == 1,
                    "invalid canonical Assist profile")
    return dict(level=raw[8], fixed=bool(raw[9]), speed=raw[10])


def canonical_preferences(raw, profile):
    choice = preferences(raw)
    require(len(raw) == 16 + len(profile) and raw[11] == 1 and raw[16:] == profile,
            "saved Assist preferences lost their exact selected profile or hints")
    return choice


def source_binding(commit):
    require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact R2 source commit required")
    stream = subprocess.check_output(["git", "cat-file", "--batch"],
        input="".join(commit + ":" + name + "\n" for name in SOURCES).encode(), cwd=ROOT)
    rows, cursor = [], 0
    for name in SOURCES:
        end = stream.index(b"\n", cursor)
        header = stream[cursor:end].split()
        require(len(header) == 3 and header[1] == b"blob", "missing R2 source: " + name)
        size = int(header[2]); cursor = end + 1
        pinned = stream[cursor:cursor + size]; cursor += size + 1
        raw = (ROOT / name).read_bytes()
        require(raw == pinned, "uncommitted R2 proof source: " + name)
        rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    require(cursor == len(stream), "R2 source stream bound")
    return rows


def source_tree(commit):
    require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact R2 source commit required")
    tree_id = subprocess.check_output(["git", "rev-parse", commit + "^{tree}"], cwd=ROOT).decode().strip()
    require(re.fullmatch(r"[0-9a-f]{40}", tree_id), "exact R2 source tree required")
    return tree_id


def native_tree(snapshot, pid):
    # This version explicitly inventories the three new profile controls.
    # The existing C4 oracle and its older native contract stay unchanged.
    require(isinstance(snapshot, dict) and snapshot.get("process_id") == pid
            and type(pid) is int and pid > 0, "personal Assist native owner")
    known = {str(i) for i in (*range(201, 206), *range(1001, 1011))}
    required = known - {"204", "1002"}
    rows = snapshot.get("nodes")
    require(isinstance(rows, list) and len(required) <= len(rows) <= len(known),
            "personal Assist native child bound")
    nodes, handles, runtimes = {}, set(), set()
    for row in rows:
        require(isinstance(row, dict), "malformed native control")
        ident, hwnd, runtime = row.get("automation_id"), row.get("native_window_handle"), row.get("runtime_id")
        require(ident in known and ident not in nodes and row.get("process_id") == pid
                and row.get("framework") == "Win32" and row.get("parent") == "",
                "personal Assist native identity")
        require(type(hwnd) is int and hwnd > 0 and hwnd not in handles
                and isinstance(runtime, list) and 2 <= len(runtime) <= 16
                and all(type(value) is int for value in runtime) and tuple(runtime) not in runtimes,
                "personal Assist native HWND/runtime")
        role, klass = ((50003, "combobox") if ident in ("1001", "1002", "1003") else
            (50000, "button") if ident in ("1006", "1007", "1009", "1010") else (50020, "static"))
        require(row.get("control_type") == role and str(row.get("class_name")).casefold() == klass
                and isinstance(row.get("name"), str) and 0 < len(row["name"]) <= 4096,
                "personal Assist native role/name")
        for key in ("enabled", "focusable", "focused", "offscreen", "control", "content"):
            require(type(row.get(key)) is bool, "personal Assist boolean: " + key)
        node_bounds(row)
        patterns = row.get("patterns")
        require(isinstance(patterns, list) and len(patterns) <= 32
                and len(patterns) == len(set(patterns))
                and all(type(value) is int and 10000 <= value <= 10100 for value in patterns),
                "personal Assist patterns")
        if role == 50003:
            require({10001, 10005} <= set(patterns) and len(row.get("selection_names", [])) == 1,
                    "personal Assist selection pattern")
        elif role == 50000:
            require(10000 in patterns, "personal Assist native Invoke missing")
        nodes[ident] = row; handles.add(hwnd); runtimes.add(tuple(runtime))
    require(required <= nodes.keys() and isinstance(snapshot.get("focused"), str),
            "personal Assist required controls")
    geometry(nodes)
    return nodes


def preview(nodes, mode, level, speed, measured, selected):
    require(nodes["1001"].get("selection_names") == [MODES[mode]]
            and nodes["1003"].get("selection_names") == [SPEEDS[speed]], "personal Assist choices")
    if mode == 5:
        require("1002" in nodes and nodes["1002"]["enabled"] and not nodes["1002"]["offscreen"]
                and nodes["1002"].get("selection_names") == [LEVELS[level]], "adaptive ceiling")
    elif "1002" in nodes:
        require(not nodes["1002"]["enabled"] and nodes["1002"]["offscreen"], "fixed editable ceiling")
    match = re.fullmatch(r"На старте: ваша партия (\d+) из (\d+) нот \((\d+\.\d)%\); сопровождение (\d+) \((\d+\.\d)%\)\.",
                         nodes["1004"]["name"])
    require(match is not None, "personal Assist preview text")
    human, total, backing = (int(match[i]) for i in (1, 2, 4))
    require(total == 9 and 0 < human <= total and backing == total-human
            and match[3] == f"{human*100/total:.1f}" and match[5] == f"{backing*100/total:.1f}",
            "personal Assist source counts/percentages")
    if measured:
        require(0 < backing < total and "Virtual Piano" in nodes["1008"]["name"]
                and "1.0 нот/с" in nodes["1008"]["name"] and "1000 мс" in nodes["1008"]["name"],
                "selected measured profile summary")
    else:
        require(nodes["1008"]["name"] == "Базовая помощь · измеренный профиль не выбран",
                "unexpected restored measured profile")
    require(nodes["1010"]["enabled"] == measured and nodes["1009"]["enabled"]
            and nodes["1009"]["name"].startswith("Профиль: " if selected else "Выбрать профиль навыка"),
            "profile controls differ")
    require(nodes["1006"]["enabled"] and nodes["1006"]["name"] == "Подготовить"
            and nodes["1007"]["enabled"] and nodes["1007"]["name"] == "Отмена", "ordinary Prepare/Cancel")
    return dict(human=human, total=total, backing=backing)


def invalid_selection(nodes, mode):
    require(nodes["1001"].get("selection_names") == [MODES[mode]]
            and nodes["1004"]["name"] == "На старте: партия пока недоступна."
            and nodes["1005"]["name"]
            and not nodes["1006"]["enabled"] and nodes["1007"]["enabled"]
            and nodes["1009"]["enabled"] and nodes["1010"]["enabled"]
            and nodes["1008"]["name"] == "Базовая помощь · измеренный профиль не выбран",
            "invalid profile was accepted or difficulty cleared its refusal")


def library_list(nodes):
    require(nodes.get("studio.compact", {}).get("control_type") == 50008,
            "ordinary compact library is not visible in Assist")
    for ident in (43, 44, 45):
        row = nodes.get(f"studio.compact.song.{ident}", {})
        require(row.get("parent") == "studio.compact" and row.get("control_type") == 50007
                and row.get("enabled") is True and row.get("offscreen") is False
                and 10000 in row.get("patterns", []), "ordinary Assist library entry unavailable")


def library_refusal(before, after):
    require(before["phase"] == after["phase"] == "Finished"
            and before["values"]["286"] == after["values"]["286"] == 44
            and before["values"]["981"] == after["values"]["981"] == 1
            and before["values"]["7"] > 0 and before["values"]["20"] > 0,
            "corrupt library request lost the completed prior take")
    for key in ("0", "1", "2", "3", "5", "7", "8", "9", "11", "20", "29", "43", "70", "286", "316", "404", "692"):
        require(before["values"][key] == after["values"][key], "corrupt library request changed take metric " + key)
    require(after["values"]["690"] == after["values"]["691"] == 0
            and after["values"]["694"] == before["values"]["694"]+1
            and after["values"]["695"] == 2 and after["values"]["697"] == 3,
            "corrupt library request did not finish as an unchanged-source refusal")


def transcript(root, report):
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    commands = report["commands"]
    require(1 <= len(commands) <= 8192 and len(replies) == len(commands)+1
            and replies[0] == report.get("client") == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and report.get("client_exit") == 0, "R2 native transcript")
    labels, invocations, bound, kind, hwnd = set(), [], None, None, None
    snapshots = {}
    for index, (command, response, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        label = command["label"]
        require(isinstance(label, str) and label not in labels and command["ordinal"] == index
                and command["response_bytes"] == len(line) and command["response_sha256"] == digest(line),
                "R2 transcript identity")
        labels.add(label)
        request, result = command["request"], response.get("result")
        op = request["op"]
        require(op in ("bind", "bind-native-settings", "snapshot", "invoke", "focus", "select-index", "quit"),
                "R2 unexpected UIA operation")
        if op != "snapshot":
            require(response.get("ok") is True, "R2 native action failed")
        if op == "bind":
            candidate = next((p for p in report["processes"] if label == p["label"] + "-bind"), bound)
            require(candidate is not None and request.get("pid") == candidate["pid"]
                    and request.get("hwnd") == candidate["hwnd"]
                    and result.get("process_id") == candidate["pid"]
                    and result.get("native_window_handle") == candidate["hwnd"]
                    and result.get("automation_id") == "pianino.studio", "R2 unowned main binding")
            bound, kind, hwnd = candidate, "studio", candidate["hwnd"]
        elif op == "bind-native-settings":
            require(bound is not None and request.get("pid") == bound["pid"]
                    and type(request.get("hwnd")) is int and request["hwnd"] > 0
                    and result.get("process_id") == bound["pid"]
                    and result.get("native_window_handle") == request["hwnd"]
                    and result.get("class_name") == PANEL_CLASS, "R2 unowned panel binding")
            kind, hwnd = "panel", request["hwnd"]
        elif op == "snapshot":
            require(bound is not None, "R2 snapshot before binding")
            if response.get("ok") is True:
                read = native_tree if kind == "panel" else tree
                snapshots[index] = (read(result, bound["pid"]), bound, kind, hwnd)
            else:
                require(response.get("ok") is False
                        and response.get("error") == "System.Windows.Automation.ElementNotAvailableException"
                        and response.get("hresult") == -2147220991 and "result" not in response,
                        "R2 unrelated snapshot failure")
        elif op == "select-index":
            require(kind == "panel" and result.get("process_id") == bound["pid"], "R2 unowned selection")
            choice_contract(result, request["id"], request["number"])
        elif op == "focus":
            require(bound is not None and kind == "studio" and result is True
                    and label == "empty-focus-assessment-cancel" and request.get("id") == "learning.assessment.cancel",
                    "R2 focus was not the owned assessment Cancel")
        elif op == "invoke":
            require(bound is not None and result is True, "R2 action without owned native target")
            ident = request["id"]
            require((kind == "panel" and ident in ("1006", "1007", "1009", "1010"))
                    or (kind == "studio" and ident.startswith(("home.", "library.", "studio.", "navigation.", "learning."))),
                    "R2 action outside bound surface")
            invocations.append((label, ident))
    require(commands[-1]["request"] == dict(op="quit"), "R2 client did not quit")
    return commands, replies, invocations, snapshots


def verify(root, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and report.get("execution_completed") is True and report.get("clean_exits") == 2
            and "failure" not in report
            and report.get("cleanup_errors") == [] and report.get("fixture_clocked_output") is True
            and report.get("picker_environment_fixture") is True
            and report.get("synthetic_bank") is True
            and all(report.get(key) is False for key in FLAGS), "R2 execution/scope")
    require(report.get("source_files") == source_binding(commit), "R2 source identity")
    require(report.get("tree") == source_tree(commit), "R2 product tree identity")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    require(set(files) == set(FILES) and len(files) == len(report["files"]), "R2 retained file set")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes(), "R2 original MIDI changed")
    require(files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI,
            "R2 local library source fixtures changed")
    require(files["history-before-library-refusal.bin"] == files["history-after-library-refusal.bin"]
            and completed_library_history(files["history-before-library-refusal.bin"]),
            "corrupt library request changed non-empty completed attempt history")
    require(files["skill-initial.json"] == skill_bytes()
            and files["skill-changed.json"] == files["skill-after.json"] == skill_bytes(13.25),
            "R2 measured fixture changed unexpectedly")
    require(canonical_preferences(files["preferences-fixed.bin"], skill_bytes()) == dict(level=4, fixed=True, speed=85)
            and canonical_preferences(files["preferences-adaptive.bin"], skill_bytes(13.25)) == dict(level=1, fixed=False, speed=70)
            and files["preferences-adaptive.bin"] == files["preferences-restarted.bin"], "R2 persisted choices")
    inputs = parse_json(files["focused-inputs.json"])
    require(inputs.get("schema") == INPUT_SCHEMA
            and all(inputs.get(key) == report.get(key) for key in ("commit", "tree", "exe_sha256", "bank_sha256"))
            and inputs.get("bank_sha256") == BANK_SHA256 and inputs.get("bank_bytes") == 3984
            and inputs.get("midi_sha256") == digest(fixture_bytes()) and inputs.get("fonts") == FONTS
            and inputs.get("variant_midi_sha256") == digest(variant_bytes())
            and inputs.get("corrupt_midi_sha256") == digest(CORRUPT_MIDI)
            and inputs.get("synthetic_bank") is True and inputs.get("ci_bank_fixture") == CI_BANK_FIXTURE
            and all(inputs.get(key) is False for key in ("network_inputs", "model_weights", "sampled_piano_quality",
                                                        "full_corpus", "user_playlist")),
            "R2 exact local-only executable/input binding")
    checked(root.parent / "bin", dict(file="piano.bin", sha256=BANK_SHA256, bytes=3984))
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    checked_binary(root.parent / "bin", "pianino-profile.exe", inputs, "worker")
    processes = report.get("processes", [])
    require(len(processes) == 2 and {p["label"] for p in processes} == {"first", "restart"}
            and len({p["pid"] for p in processes}) == 2, "R2 independent restart")
    for process in processes:
        args = process.get("args")
        require(isinstance(args, list) and len(args) == 6
                and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
                and PureWindowsPath(args[0]).name == "pianino-neon.exe"
                and type(process.get("pid")) is int and process["pid"] > 0
                and type(process.get("hwnd")) is int and process["hwnd"] > 0,
                "R2 ordinary Home launch contract")
    attempts = report.get("launch_attempts", [])
    require(len(attempts) == 2 and all(
        all(attempt.get(key) == process.get(key) for key in ("label", "pid", "args"))
        and attempt.get("ci_bank_fixture") == CI_BANK_FIXTURE
        and attempt.get("stdout") == process["label"] + "-stdout.log"
        and attempt.get("stderr") == process["label"] + "-stderr.log"
        for attempt, process in zip(attempts, processes)), "R2 exact named fixture launch binding")
    require(report.get("process_exits") == [dict(label=p["label"], pid=p["pid"], code=0) for p in processes],
            "R2 clean owned exits")
    commands, replies, invocations, snapshots = transcript(root, report)
    required_actions = {("cancel-choice", "1007"), ("fixed-prepare", "1006"), ("fixed-start", "studio.play"),
        ("fixed-stop", "studio.stop"), ("stale-start", "1006"),
        ("adaptive-prepare", "1006"), ("adaptive-start", "studio.play"), ("adaptive-stop", "studio.stop"),
        ("cancel-replacement", "1007"), ("restart-cancel", "1007"),
        ("select-invalid-profile", "1009"), ("clear-invalid-with-base", "1010"),
        ("open-learning", "navigation.learning"), ("return-to-studio", "navigation.studio"),
        ("open-local-manual", "studio.mode.manual"),
        ("empty-open-learning", "navigation.learning"), ("empty-open-assessment", "learning.assess"),
        ("empty-cancel-assessment", "learning.assessment.cancel"),
        ("empty-start-assessment", "learning.assessment.start"),
        ("empty-reopen-learning", "navigation.learning"), ("empty-reopen-assessment", "learning.assess"),
        ("empty-return-studio", "navigation.studio"),
        ("fixed-open-learning", "navigation.learning"), ("fixed-open-assist", "learning.assist"),
        ("fixed-return-studio", "learning.back"),
        ("learning-retained-open", "navigation.learning"), ("learning-retained-open-assist", "learning.assist"),
        ("learning-retained-cancel", "1007"), ("learning-retained-return-studio", "navigation.studio"),
        ("assist-library-open-variant", "studio.compact.song.44"),
        ("assist-library-history-play", "studio.play"),
        ("assist-library-open-corrupt", "studio.compact.song.45")}
    require(required_actions <= set(invocations), "R2 explicit actions missing")
    observations = {row["step"]: row for row in report["observations"]}
    require(len(observations) == len(report["observations"]), "R2 duplicate observation")
    checks = {row["step"]: row for row in report["preference_checks"]}
    require(len(checks) == len(report["preference_checks"]), "duplicate preference check")
    panel_steps = {
        "cancel-default": (2, 2, 3, False, False),
        "invalid-cleared": (4, 4, 3, False, False),
        "cancel-adaptive-base": (5, 2, 2, False, False),
        "cancel-selected": (5, 2, 2, True, True),
        "fixed-base": (4, 4, 2, False, False),
        "fixed-selected": (4, 4, 2, True, True),
        "learning-retained-preview": (4, 4, 2, True, False),
        "stale-selected": (5, 1, 1, True, True),
        "retained-fixed": (4, 4, 2, True, False),
        "adaptive-selected": (5, 1, 1, True, True),
        "restart-saved": (5, 1, 1, True, False),
    }
    counts = {}
    for step, row in observations.items():
        ordinal = row["command"]
        require(type(ordinal) is int and 0 < ordinal <= len(commands)
                and commands[ordinal-1]["request"]["op"] == "snapshot", "R2 observation command")
        require(ordinal in snapshots, "R2 observation reused a retired snapshot")
        _, bound, kind, hwnd = snapshots[ordinal]
        require(row["pid"] == bound["pid"] and row["process"] == bound["label"]
                and row["hwnd"] == bound["hwnd"] and row["kind"] == kind
                and (kind != "panel" or (row["panel_hwnd"] == hwnd and row["panel_owner"] == bound["hwnd"])),
                "R2 observation owner differs from actual UIA binding")
        response = replies[ordinal]
        require(response.get("ok") is True and response["result"]["process_id"] == row["pid"],
                "R2 observation source")
        if step in panel_steps:
            nodes = native_tree(response["result"], row["pid"])
            mode, level, speed, measured, selected = panel_steps[step]
            counts[step] = preview(nodes, *panel_steps[step])
            metrics = row["panel_metrics"]
            require(metrics["1"] == 1 and metrics["2"] == mode and metrics["3"] == level
                    and metrics["4"] == (50, 70, 85, 100)[speed]
                    and metrics["5"] == counts[step]["human"] and metrics["6"] == counts[step]["backing"]
                    and metrics["7"] == 0 and metrics["8"] == 96
                    and metrics["9"] == int(measured) and metrics["10"] == int(selected)
                    and row["parent_enabled"] is False, "R2 native preview/read-only metrics")
        elif step in ("invalid-selected", "invalid-after-difficulty"):
            nodes = native_tree(response["result"], row["pid"])
            invalid_selection(nodes, 2 if step == "invalid-selected" else 4)
            metrics = row["panel_metrics"]
            require(metrics["1"] == 0 and metrics["5"] == metrics["6"] == -1
                    and metrics["7"] == metrics["9"] == metrics["10"] == 0
                    and row["parent_enabled"] is False, "invalid selection silently activated")
        else:
            geometry(tree(response["result"], row["pid"]), row["size"])
        require(row["values"]["43"] == 0, "R2 started audition")
    require(panel_steps.keys() <= observations.keys(), "R2 panel observations missing")
    require({"invalid-selected", "invalid-after-difficulty"} <= observations.keys(), "R2 invalid profile proof missing")
    measured_adaptive_constraint(observations["cancel-adaptive-base"], observations["cancel-selected"])
    for step in ("cancelled", "restart-cancelled"):
        row = observations[step]
        require(row["phase"] == "Ready" and row["values"]["0"] == 0 and row["values"]["981"] == 0,
                "cancel or restart activated a take")
    learning_prepared_start(commands, observations, snapshots, checks)
    prepared_start(commands, observations, snapshots, "adaptive", prepared="adaptive-prepared", playing="adaptive-playing")
    for step in ("fixed-playing", "adaptive-playing"):
        row = observations[step]
        require(row["phase"] == "Playing" and row["values"]["981"] == 1, "explicit Start failed")
    for step in ("fixed-stopped", "stale-rejected", "adaptive-stopped", "replacement-cancelled"):
        row = observations[step]
        require(row["phase"] == "Stopped" and row["values"]["981"] == 1, "old take lost or restarted")
    require(observations["stale-rejected"]["values"]["719"] == 1, "changed profile did not report refusal")
    for step in ("assist-library-ready", "assist-library-switched", "assist-library-before-refusal", "assist-library-refused"):
        row = observations[step]
        library_list(tree(replies[row["command"]]["result"], row["pid"]))
        require(row["values"]["790"] == 1 and row["values"]["791"] == 3, "Assist library inventory differs")
    switched = observations["assist-library-switched"]
    require(switched["phase"] == "Ready" and switched["values"]["0"] == 0
            and switched["values"]["981"] == 1 and switched["values"]["286"] == 44
            and switched["values"]["70"] == 9 and switched["values"]["404"] == 13250
            and switched["values"]["5"] == 70 and switched["values"]["11"] == 1
            and switched["values"]["29"] == 0 and switched["values"]["697"] == 1
            and switched["values"]["692"] == observations["assist-library-ready"]["values"]["692"]+1,
            "library switch started playback or failed to retain selected Assist settings")
    require(observations["assist-library-playing"]["phase"] == "Playing"
            and observations["assist-library-finished"]["phase"] == "Finished",
            "completed history was not produced by explicit native Play")
    library_refusal(observations["assist-library-before-refusal"], observations["assist-library-refused"])
    learning = observations["learning-ready"]
    learning_nodes = tree(replies[learning["command"]]["result"], learning["pid"])
    learning_assist(learning_nodes, enabled=True)
    require(not learning_nodes["learning.review"]["enabled"]
            and all(learning_nodes[key]["enabled"] for key in ("learning.assess", "learning.song", "learning.keyboard", "learning.input")),
            "R2 learning entry or pre-attempt Review guard differs")
    for step in ("empty-learning", "empty-learning-again"):
        learning_assist(snapshots[observations[step]["command"]][0], enabled=False)
    for step in ("fixed-learning", "learning-retained-before", "learning-retained-after"):
        learning_assist(snapshots[observations[step]["command"]][0], enabled=True)
    fixed_entry = observations["fixed-learning"]
    require(fixed_entry["phase"] == "Ready" and fixed_entry["values"]["981"] == 0
            and fixed_entry["values"]["0"] == 0 and fixed_entry["values"]["70"] == 9
            and fixed_entry["project_sha256"] == digest(fixture_bytes())
            and fixed_entry["document_metrics"] == {"18": 0, "19": 0},
            "Learning Assist entry started or edited the source before accepted Start")
    fixed_playing = snapshots[observations["fixed-playing"]["command"]][0]
    require(playing_studio(fixed_playing),
            "Learning accepted Assist Start did not return Studio")
    retained_before = observations["learning-retained-before"]
    for step in ("learning-retained-preview", "learning-retained-after", "learning-retained-studio"):
        learning_cancel_preserved(retained_before, observations[step])
    learning_cancel_preserved(observations["fixed-stopped"], retained_before)
    require("studio.play" in snapshots[observations["learning-retained-studio"]["command"]][0],
            "Learning Assist Cancel could not return to the retained Studio take")
    for prefix in ("cancel", "stale", "retained", "replacement", "restart"):
        assist_entry_action(commands, observations, snapshots, prefix)
    for step in ("learning-ready", "navigation-returned", "manual-ready", "manual-returned"):
        row = observations[step]
        require(row["values"]["0"] == 0 and row["values"]["981"] == 0
                and row["values"]["70"] == 9 and row["values"]["286"] == 43
                and row["game_open"] == 0, "R2 navigation changed source or started output")
    require(observations["manual-ready"]["values"]["140"] == 0
            and observations["manual-ready"]["values"]["141"] == 9
            and observations["manual-returned"]["values"]["140"] == -1,
            "R2 local manual visit was not reversible and stopped")
    assessment_steps = ("empty-assessment-ready", "empty-assessment-cancel-focused",
                        "empty-assessment-playing", "empty-assessment-cancelled",
                        "empty-assessment-reopened", "empty-assessment-returned")
    require(all(observations[first]["command"] < observations[second]["command"]
                for first, second in zip(assessment_steps, assessment_steps[1:])),
            "assessment cancellation/reopen observation order differs")
    for step in assessment_steps:
        row = observations[step]
        require(row["values"]["0"] == 0 and row["values"]["981"] == 0
                and row["values"]["315"] == 1 and row["game_open"] == 0
                and row["phase"] not in ("Playing", "CountIn"), "assessment started transport or prepared a take")
        nodes = snapshots[row["command"]][0]
        if step in ("empty-assessment-ready", "empty-assessment-cancel-focused", "empty-assessment-reopened"):
            assessment_ready(nodes)
            require(row["values"]["400"] == 1, "assessment visible Ready state has no ready engine")
            if step == "empty-assessment-cancel-focused":
                require(nodes["learning.assessment.cancel"].get("focused") is True,
                        "assessment Start was not tested after Cancel focus")
        elif step == "empty-assessment-playing":
            assessment_playing(nodes)
            require(row["values"]["400"] == 2 and row["values"]["402"] == 0,
                    "assessment Start did not run without synthetic responses")
        else:
            require(row["values"]["400"] == 0
                    and not any(name.startswith("learning.assessment.") for name in nodes),
                    "assessment Cancel or Escape left the assessment active")
            learning_assist(nodes, enabled=False)
    assessment_commands = {command["label"]: command["ordinal"] for command in commands}
    require(observations["empty-assessment-ready"]["command"]
            < assessment_commands.get("empty-focus-assessment-cancel", 0)
            < observations["empty-assessment-cancel-focused"]["command"]
            < assessment_commands["empty-start-assessment"]
            < observations["empty-assessment-playing"]["command"]
            < assessment_commands["empty-cancel-assessment"]
            < observations["empty-assessment-cancelled"]["command"],
            "assessment explicit Start/focused Cancel sequence differs")
    require(report.get("owned_keys") == [dict(step="leave-empty-assessment", key=27, physical=False),
                                         dict(step="leave-local-manual", key=27, physical=False)],
            "unexpected non-UIA input in native proof")
    for step in ("loaded", "invalid-profile", "cancelled", "fixed-preview"):
        require(checks[step]["exists"] is False and checks[step]["stage_exists"] is False,
                "preference file written before successful Prepare")
    for step in ("fixed-prepared-learning", "fixed-prepared", "fixed-started", "learning-retained-cancelled", "stale-rejected"):
        require(checks[step]["sha256"] == digest(files["preferences-fixed.bin"])
                and checks[step]["bytes"] == len(files["preferences-fixed.bin"]) and not checks[step]["stage_exists"], "stale Start changed preferences")
    for step in ("adaptive-started", "replacement-cancelled", "library-switched", "library-refused", "restarted", "restart-cancelled"):
        require(checks[step]["sha256"] == digest(files["preferences-adaptive.bin"])
                and checks[step]["bytes"] == len(files["preferences-adaptive.bin"]) and not checks[step]["stage_exists"], "cancel/restart changed preferences")
    captures = {row["file"]: row for row in report["captures"]}
    require(set(captures) == set(CAPTURES) and len(captures) == len(report["captures"]), "R2 capture set")
    for name, size in CAPTURES.items():
        row = captures[name]
        capture_binding(name, row, observations)
        data = checked(root, row)
        width, height, pixels = png_pixels(data, size)
        require((width, height) == size and (row["width"], row["height"]) == size
                and len(set(zip(pixels[0::3], pixels[1::3], pixels[2::3]))) >= 8
                and row["step"] in observations and row["dpi"] == 96,
                "R2 actual window frame dimensions/content")
    return dict(schema="pianino.r2-personal-assist.readback.v1", commit=commit, tree=report["tree"], passed=True,
                native_choices=True, selected_profile_refusal=True, preference_restart=True,
                assist_library_switch=True, corrupt_library_refusal=True,
                visible_assessment_ready=True, assessment_start_after_cancel_focus=True, assessment_cancel_and_escape=True,
                learning_assist_start=True, learning_assist_cancel_preserved=True,
                captures=list(CAPTURES), full_tz_accepted=False, physical_input=False,
                physical_sound=False, physical_game=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    result = verify(args.root, args.commit)
    encoded = json.dumps(result, ensure_ascii=False, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded, encoding="utf-8", newline="\n")
    print(encoded)
