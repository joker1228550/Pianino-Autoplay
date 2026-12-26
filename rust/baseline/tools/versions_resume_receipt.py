"""Read E06 Versions/Resume evidence without running the retained executable.

The session and recovery metadata are explicitly synthetic local fixtures over
the existing original nine-note exercise. This verifies ordinary navigation,
captured-choice ownership and silent Continue, not app-written session creation.
"""
import argparse
from collections import Counter
from hashlib import sha256
import json
import math
from pathlib import Path, PureWindowsPath
import re
import struct
import subprocess

from accessibility_receipt import parse_json, require, tree
from accessibility_versions_fixture import decode_version, filename, item_id, project_bytes, title, version_bytes
from appearance_receipt import checked
from assist_owner_receipt import geometry
from browser_receipt import png_pixels
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, fixture_bytes, variant_bytes
from r2_personal_assist_receipt import (FLAGS as PERSONAL_FLAGS, ROOT, checked_binary,
    source_binding as personal_sources, source_tree, skill_bytes)

SCHEMA = "pianino.versions-resume.native.v1"
PROCESS = "versions-resume"
COUNT, CUE, SELECTED, FOCUSED = 12, 55125, 3, 2
FLAGS = (*PERSONAL_FLAGS, "transport_started", "version_restored", "session_created_by_application",
         "native_manual_narrator", "user_profile_modified")
SOURCE_METRICS = (0, 1, 2, 3, 5, 7, 8, 9, 11, 20, 29, 43, 70, 140, 141, 286, 315, 316,
    400, 402, 404, 690, 691, 692, 693, 694, 695, 697, 719, 790, 791, 792, 793, 981)
METRICS = (*range(180, 187), *range(281, 286), 1190, 1191, 1192)
CAPTURES = {"versions-list-880x520.png": "versions-focused",
            "versions-resume-880x520.png": "stale-back-refused"}
FILES = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
    "source-after.mid", "variant-after.mid", "corrupt-after.mid", "skill-after.json",
    "library-before.pnlib", "library-after.pnlib", "session-before.pns", "session-after.pns",
    *(f"{stage}-{filename(serial)}" for stage in ("before", "after") for serial in range(1, COUNT + 1)))
EXTRA_SOURCES = tuple("rust/baseline/tools/" + name for name in (
    "versions_resume_window.py", "versions_resume_receipt.py", "test_versions_resume_receipt.py",
    "accessibility_versions_fixture.py", "accessibility_receipt.py", "appearance_receipt.py",
    "attempt_review_window.py", "browser_receipt.py", "browser_window.py", "midi_output_receipt.py")) + tuple(
    "rust/crates/neon/src/" + name for name in (
        "canvas.rs", "canvas/accessibility.rs", "canvas/music.rs", "canvas/resume.rs", "canvas/versions.rs",
        "recovery.rs", "recovery/view.rs", "recovery/preview.rs", "session.rs", "session/view.rs", "session/view_tests.rs",
        "win.rs", "win/accessibility/actions.rs", "win/accessibility/scene.rs", "win/accessibility.rs",
        "win/accessibility/provider.rs", "win/document.rs", "win/document/loading.rs", "win/music.rs",
        "win/music/resume.rs", "win/versions.rs", "win/versions/tests.rs", "notes/loading/selection.rs"))

STEPS = ("home", "versions-initial", "versions-bottom", "versions-selected", "versions-selected-bottom",
    "versions-focused", "versions-entry-focused", "resume-first", "resume-refreshed", "stale-continue-refused", "versions-returned",
    "resume-second", "versions-returned-second", "resume-third", "stale-back-refused", "resumed")
ACTIONS = (
    (PROCESS + "-bind", "bind", None), ("open-versions", "invoke", "home.versions"),
    ("scroll-bottom", "scroll-percent", "versions.list"), ("select-version", "select", item_id(SELECTED)),
    ("scroll-selected-bottom", "scroll-percent", "versions.list"), ("focus-version", "focus", item_id(FOCUSED)),
    ("focus-resume-entry", "focus", "versions.action.resume"),
    ("open-resume", "invoke", "versions.action.resume"), ("keep-continue", "keep", "session.continue"),
    ("refresh-resume", "invoke", "session.refresh"), ("stale-continue", "retained-invoke", None),
    ("back-after-refresh", "invoke", "session.back"), ("reopen-second", "invoke", "versions.action.resume"),
    ("keep-back", "keep", "session.back"), ("back-second", "invoke", "session.back"),
    ("reopen-third", "invoke", "versions.action.resume"), ("stale-back", "retained-invoke", None),
    ("continue-captured", "invoke", "session.continue"), ("client_quit", "quit", None),
)
BOUNDARIES = dict(zip(STEPS, (PROCESS + "-bind", "open-versions", "scroll-bottom", "select-version",
    "scroll-selected-bottom", "focus-version", "focus-resume-entry", "open-resume", "refresh-resume", "stale-continue",
    "back-after-refresh", "reopen-second", "back-second", "reopen-third", "stale-back", "continue-captured"), strict=True))
VERSION_STATES = {"versions-initial": (12, 12, 0), "versions-bottom": (12, 12, 7),
    "versions-selected": (3, 3, 5), "versions-selected-bottom": (3, 3, 7),
    "versions-focused": (3, 2, 7),
    **{step: (3, "resume", 7) for step in ("versions-entry-focused", "versions-returned", "versions-returned-second")}}
RESUME_STEPS = ("resume-first", "resume-refreshed", "stale-continue-refused", "resume-second",
                "resume-third", "stale-back-refused")


def digest(raw):
    return sha256(raw).hexdigest()


def source_binding(commit):
    rows = personal_sources(commit)
    known = {row["file"] for row in rows}
    for name in EXTRA_SOURCES:
        if name not in known:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT),
                    "uncommitted E06 source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
            known.add(name)
    return rows


def fixture_metadata():
    original = fixture_bytes()
    require(len(original) == 126, "E06 original exercise length")
    project = project_bytes(original)
    session = (b"PNSTUD01\x07" + struct.pack("<Q", 43) + sha256(original).digest() + struct.pack("<Q", CUE)
               + sha256(project).digest() + struct.pack("<Q", 43) + sha256(original).digest())
    return {"studio.pns": session + sha256(session).digest(),
            **{filename(serial): version_bytes(serial, payload=project, reason=4) for serial in range(1, COUNT + 1)}}


def session_choice(raw):
    require(len(raw) == 161 and raw[:9] == b"PNSTUD01\x07"
            and raw[-32:] == sha256(raw[:-32]).digest(), "E06 exact session envelope/checksum")
    value = dict(id=int.from_bytes(raw[9:17], "little"), digest=raw[17:49].hex(),
        frame=int.from_bytes(raw[49:57], "little"), pin=raw[57:89].hex(),
        link=int.from_bytes(raw[89:97], "little"), link_digest=raw[97:129].hex())
    require(value == dict(id=43, digest=digest(fixture_bytes()), frame=CUE,
            pin=digest(project_bytes(fixture_bytes())), link=43, link_digest=digest(fixture_bytes())),
            "E06 session does not describe the exact original source/cue/pin")
    return value


def metadata_preserved(files):
    expected = fixture_metadata()
    for stage in ("before", "after"):
        require(files[f"session-{stage}.pns"] == expected["studio.pns"], "E06 session was rewritten before Close")
        choice = session_choice(files[f"session-{stage}.pns"])
        for serial in range(1, COUNT + 1):
            raw = files[f"{stage}-{filename(serial)}"]
            value = decode_version(raw)
            require(raw == expected[filename(serial)] and value["serial"] == serial
                    and value["reason"] == 4 and value["digest"] == choice["pin"]
                    and value["payload"] == project_bytes(fixture_bytes()), "E06 changed recovery image/header")


def owned_surface(nodes, owner):
    root = nodes.get("pianino.studio", {})
    require(all(type(owner.get(key)) is int and owner[key] > 0 for key in ("pid", "hwnd"))
            and root.get("process_id") == owner["pid"] and root.get("native_window_handle") == owner["hwnd"]
            and root.get("parent") == "", "E06 snapshot is not the owned Studio HWND")


def button(nodes, identity, enabled=True):
    node = nodes.get(identity, {})
    require(node.get("control_type") == 50000 and 10000 in node.get("patterns", [])
            and node.get("enabled") is enabled and node.get("offscreen") is False,
            "E06 button unavailable: " + identity)
    return node


def version_surface(nodes, selected, focused, first):
    require(type(focused) is int and 1 <= focused <= COUNT or focused == "resume",
            "E06 unexpected Versions focus target")
    listing = nodes.get("versions.list", {})
    require(listing.get("control_type") == 50008 and {10001, 10004} <= set(listing.get("patterns", []))
            and listing.get("enabled") is True and listing.get("offscreen") is False
            and listing.get("selection") == [item_id(selected)] and listing.get("multiple_selection") is False
            and listing.get("selection_required") is True, "E06 actual Versions selection/list")
    scroll = listing.get("scroll", {})
    require(scroll.get("vertical_scrollable") is True and scroll.get("horizontal_scrollable") is False
            and type(scroll.get("vertical_percent")) in (int, float)
            and math.isclose(scroll["vertical_percent"], first * 100 / 7, abs_tol=1e-7)
            and type(scroll.get("vertical_view_size")) in (int, float)
            and math.isclose(scroll["vertical_view_size"], 5 * 100 / COUNT, abs_tol=1e-7),
            "E06 actual Versions viewport")
    visible = {item_id(serial) for serial in range(COUNT - first, COUNT - first - 5, -1)}
    actual = {key for key, value in nodes.items() if key.startswith("versions.item.") and not value.get("offscreen")}
    require(actual == visible, "E06 visible Versions page differs")
    for key, row in nodes.items():
        if not key.startswith("versions.item."):
            continue
        serial = next((serial for serial in range(1, COUNT + 1) if item_id(serial) == key), None)
        require(serial is not None and row.get("name") == title(serial) and row.get("control_type") == 50007
                and row.get("parent") == row.get("selection_container") == "versions.list"
                and {10000, 10010, 10017} <= set(row.get("patterns", [])) and row.get("enabled") is True
                and row.get("selected") is (serial == selected) and row.get("focused") is (serial == focused),
                "E06 actual version row/focus differs")
    require({key for key in nodes if key.startswith("versions.action.")} ==
            {"versions.action." + key for key in ("back", "name", "refresh", "restore", "resume")},
            "E06 ordinary Versions actions differ")
    for action in ("back", "name", "refresh", "restore", "resume"):
        node = button(nodes, "versions.action." + action, action != "name")
        require(node.get("focused") is (focused == action), "E06 actual Versions action focus differs")
    require(nodes["versions.action.resume"].get("name") == "Возврат к работе"
            and not any(key.startswith("session.") for key in nodes), "E06 Versions entry/context differs")


def version_state(nodes):
    fields = ("name", "enabled", "offscreen", "focused", "selected", "selection", "scroll", "bounds")
    return {identity: {key: node[key] for key in fields if key in node}
            for identity, node in nodes.items() if identity.startswith("versions.")}


def same_version_return(before, after):
    require(version_state(before) == version_state(after), "E06 Back changed rows, selection, focus or viewport")


def resume_surface(nodes):
    require({key for key in nodes if key.startswith("session.")} ==
            {"session." + key for key in ("continue", "draft", "refresh", "back")}, "E06 Resume controls differ")
    for key in ("continue", "draft", "refresh", "back"):
        button(nodes, "session." + key)
    require(nodes["session.back"].get("name") == "К версиям  Esc"
            and "тому же списку версий" in nodes["session.back"].get("help", "")
            and "1.250 с" in nodes["session.continue"].get("help", "")
            and "без воспроизведения" in nodes["session.continue"].get("help", "")
            and nodes["screen.status"].get("name") == "Original nine-note exercise",
            "E06 captured choice/return explanation differs")
    require(not any(key.startswith(("versions.", "studio.play", "studio.pause", "studio.stop")) for key in nodes),
            "E06 Resume exposes covered Versions or transport controls")


def stale_refusal(reply):
    require(reply.get("ok") is False and reply.get("error") == "System.Windows.Automation.ElementNotAvailableException"
            and reply.get("hresult") == -2147220991, "E06 retained prior-visit command was not refused")


def command_contract(commands):
    require([(row.get("label"), row.get("request", {}).get("op"), row.get("request", {}).get("id"))
             for row in commands if row.get("request", {}).get("op") != "snapshot"] == list(ACTIONS),
            "E06 exact action sequence differs")
    attempts, prior = {}, None
    for row in commands:
        request, label = row["request"], row["label"]
        op = request["op"]
        if op == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", label)
            require(request == dict(op="snapshot") and match is not None and match[1] in STEPS
                    and int(match[2]) == attempts.get(match[1], 0) < 20
                    and prior == BOUNDARIES[match[1]], "E06 snapshot bound/action boundary")
            attempts[match[1]] = int(match[2]) + 1
            continue
        prior = label
        if op in ("invoke", "select", "focus"):
            require(set(request) == {"op", "id", "text", "number"} and request["text"] == ""
                    and type(request["number"]) is int and request["number"] == 0, "E06 action payload differs")
        elif op == "scroll-percent":
            require(request == dict(op=op, id="versions.list", horizontal=-1, vertical=100), "E06 scroll payload differs")
        elif op == "bind":
            require(set(request) == {"op", "pid", "hwnd"} and all(type(request[key]) is int and request[key] > 0
                    for key in ("pid", "hwnd")), "E06 bind payload differs")
        elif op in ("keep", "retained-invoke"):
            key = "old-continue" if "continue" in label else "old-back"
            expected = dict(op=op, key=key)
            if op == "keep": expected["id"] = "session.continue" if key == "old-continue" else "session.back"
            require(request == expected, "E06 retained action was rebound")
        else:
            require(request == dict(op="quit"), "E06 unexpected operation")


def observation_order(rows, commands):
    require([row.get("step") for row in rows] == list(STEPS), "E06 observation sequence differs")
    previous = 0
    for row in rows:
        ordinal, step = row.get("command"), row["step"]
        require(type(ordinal) is int and previous < ordinal <= len(commands), "E06 reused/reordered observation")
        entry = commands[ordinal - 1]
        require(entry["request"] == dict(op="snapshot") and entry["label"].startswith(step + "-snapshot-")
                and not any(other["label"].startswith(step + "-snapshot-") for other in commands[ordinal:]),
                "E06 observation is not its final current snapshot")
        actions = [entry["label"] for entry in commands[:ordinal - 1] if entry["request"]["op"] != "snapshot"]
        require(actions and actions[-1] == BOUNDARIES[step], "E06 observation crossed its action boundary")
        previous = ordinal
    return {row["step"]: row for row in rows}


def captured_owner(rows):
    owners = [rows[step]["resume_metrics"]["1191"] for step in ("resume-first", "resume-refreshed", "resume-second", "resume-third")]
    require(all(type(owner) is int and owner > 0 for owner in owners) and len(set(owners)) == 4,
            "E06 Refresh/reopen reused a visit owner")
    require(rows["stale-continue-refused"]["resume_metrics"]["1191"] == owners[1]
            and rows["stale-back-refused"]["resume_metrics"]["1191"] == owners[3], "E06 stale command changed the current visit")


def source_state(before, row, resumed=False):
    values = row["values"]
    require(row.get("phase") == "Ready" and row.get("game_open") == 0 and values["43"] == values["981"] == 0,
            "E06 navigation started transport, audition or training")
    require(values["0"] == (CUE if resumed else 0) and values["315"] == (0 if resumed else 1)
            and values["70"] == (9 if resumed else 0) and values["286"] == (43 if resumed else 0)
            and values["690"] == values["691"] == 0, "E06 actual source/cue/loading state differs")
    if resumed:
        require(row["project_sha256"] == digest(fixture_bytes()) and values["316"] > CUE
                and values["692"] == 1 and values["693"] == values["694"] == 0
                and values["695"] == 5 and values["697"] == 1, "E06 did not install the captured source through the session loader")
    else:
        require(row["project_sha256"] == before["project_sha256"]
                and row["document_metrics"] == before["document_metrics"]
                and values["316"] == before["values"]["316"], "E06 browsing replaced or edited Home")


def resumed_surface(nodes):
    button(nodes, "studio.play")
    seek = nodes.get("studio.seek", {})
    value = seek.get("range", [])
    require(seek.get("control_type") == 50015 and 10003 in seek.get("patterns", []) and len(value) == 5
            and seek.get("enabled") is True and seek.get("range_readonly") is False
            and type(value[0]) in (int, float) and math.isclose(value[0], 1.25, abs_tol=1e-9)
            and nodes.get("studio.mode.automatic", {}).get("selected") is True
            and not any(key.startswith(("session.", "versions.")) for key in nodes), "E06 Continue did not return to silent Auto at the captured cursor")


def capture_pixels(raw, row):
    _, _, rgb = png_pixels(raw, (880, 520))
    colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
    require(row.get("colors") == len(colors) and len(colors) >= 24
            and sum(count for color, count in colors.items() if max(color) > 150) >= 100,
            "E06 actual capture pixels are blank or differ")


def verify(root, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("source_files") == source_binding(commit) and report.get("execution_completed") is True
            and report.get("synthetic_session_fixture") is True and report.get("synthetic_bank") is True
            and report.get("fixture_clocked_output") is True and report.get("clean_exits") == 1
            and report.get("cleanup_errors") == [] and report.get("owned_keys") == [] and "failure" not in report
            and all(report.get(key) is False for key in FLAGS) and type(report.get("elapsed_ms")) is int
            and 0 < report["elapsed_ms"] <= 180000, "E06 execution/source/scope/budget")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    require(set(files) == set(FILES) and len(files) == len(report["files"]), "E06 retained file inventory")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes()
            and files["library-before.pnlib"] == files["library-after.pnlib"], "E06 changed original input/library/profile")
    metadata_preserved(files)
    inputs = parse_json(files["focused-inputs.json"])
    require(all(inputs.get(key) == report.get(key) for key in ("commit", "tree", "exe_sha256", "bank_sha256"))
            and inputs.get("bank_sha256") == BANK_SHA256 and inputs.get("ci_bank_fixture") == CI_BANK_FIXTURE
            and inputs.get("midi_sha256") == digest(fixture_bytes()), "E06 common executable/input binding")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent / "bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners, attempts = report.get("processes", []), report.get("launch_attempts", [])
    require(len(owners) == len(attempts) == 1, "E06 isolated process count")
    owner, attempt = owners[0], attempts[0]
    args = owner.get("args")
    require(owner.get("label") == PROCESS and all(type(owner.get(key)) is int and owner[key] > 0 for key in ("pid", "hwnd"))
            and isinstance(args, list) and len(args) == 6 and PureWindowsPath(args[0]).name == "pianino-neon.exe"
            and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
            and all(attempt.get(key) == owner[key] for key in ("label", "pid", "args"))
            and attempt.get("ci_bank_fixture") == CI_BANK_FIXTURE
            and report.get("process_exits") == [dict(label=PROCESS, pid=owner["pid"], code=0)], "E06 ordinary owned launch/exit")
    for stream in ("stdout", "stderr"):
        name = PROCESS + "-" + stream + ".log"
        require(attempt.get(stream) == name and (root / name).is_file() and (root / name).stat().st_size <= 4*1024*1024,
                "E06 bounded startup log")
    commands = report["commands"]
    command_contract(commands)
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    require(len(replies) == len(commands) + 1 and report.get("client_exit") == 0
            and replies[0] == report.get("client") == dict(ready=True, apartment="MTA", api="System.Windows.Automation"),
            "E06 actual UIA transcript")
    snapshots, kept, labels, bound = {}, {}, set(), False
    for ordinal, (row, reply, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        label, request = row["label"], row["request"]
        require(row.get("ordinal") == ordinal and label not in labels and row.get("response_bytes") == len(line)
                and row.get("response_sha256") == digest(line), "E06 exact transcript ordinal/bytes")
        labels.add(label)
        op, result = request["op"], reply.get("result")
        if op == "snapshot" and reply.get("ok") is False:
            stale_refusal(reply)
            continue
        if op == "retained-invoke":
            require(bound and request["key"] in kept, "E06 stale command has no real captured pattern")
            stale_refusal(reply)
            continue
        require(reply.get("ok") is True, "E06 native action failed")
        if op == "bind":
            require(not bound and request["pid"] == result.get("process_id") == owner["pid"]
                    and request["hwnd"] == result.get("native_window_handle") == owner["hwnd"]
                    and result.get("automation_id") == "pianino.studio", "E06 root owner binding")
            bound = True
        elif op == "snapshot":
            require(bound, "E06 unbound snapshot")
            snapshots[ordinal] = tree(result, owner["pid"])
            owned_surface(snapshots[ordinal], owner)
        elif op == "keep":
            require(bound and result.get("automation_id") == request["id"] and result.get("process_id") == owner["pid"]
                    and result.get("retained_invoke") is True and result.get("enabled") is True
                    and result.get("offscreen") is False and 10000 in result.get("patterns", []), "E06 actual retained InvokePattern")
            previous = snapshots[max(snapshots)]
            require(result.get("runtime_id") == previous[request["id"]]["runtime_id"], "E06 retained provider replaced before capture")
            kept[request["key"]] = result
        else:
            require(bound and result is True, "E06 native action result")
    rows = report["observations"]
    by_step = observation_order(rows, commands)
    captured_owner(by_step)
    for row in rows:
        step, ordinal = row["step"], row["command"]
        require(ordinal in snapshots and row.get("process") == PROCESS and row.get("pid") == owner["pid"]
                and row.get("hwnd") == owner["hwnd"] and row.get("kind") == "studio" and row.get("size") == [880, 520],
                "E06 observation owner/size")
        require(set(row.get("values", {})) == {str(key) for key in SOURCE_METRICS}
                and all(type(value) is int for value in row["values"].values())
                and set(row.get("resume_metrics", {})) == {str(key) for key in METRICS}
                and all(type(value) is int for value in row["resume_metrics"].values())
                and set(row.get("document_metrics", {})) == {"18", "19"}
                and all(type(value) is int for value in row["document_metrics"].values())
                and re.fullmatch(r"[0-9a-f]{64}", row.get("project_sha256", "")), "E06 read-only metric/source inventory")
        nodes, state = snapshots[ordinal], row["resume_metrics"]
        geometry(nodes, row["size"])
        source_state(by_step["home"], row, step == "resumed")
        if step in VERSION_STATES:
            selected, focused, first = VERSION_STATES[step]
            version_surface(nodes, selected, focused, first)
            require(state["180"] == 1 and state["181"] == COUNT and state["182"] == COUNT - selected
                    and all(state[str(key)] == 0 for key in (183, 184, 185, 186, 281, 1190, 1191, 1192)),
                    "E06 Versions owner/selection metrics")
        elif step in RESUME_STEPS:
            resume_surface(nodes)
            require(state["180"] == 1 and state["181"] == COUNT and state["182"] == 9
                    and state["281"] == state["284"] == 1 and state["282"] == 43 and state["283"] == CUE
                    and state["1190"] == 2 and state["1191"] > 0 and state["1192"] == state["285"] == 0,
                    "E06 exact captured session/origin metrics")
        else:
            require(all(state[str(key)] == 0 for key in (180, 281, 1190, 1191, 1192)), "E06 pane remained open outside its visit")
            if step == "home": button(nodes, "home.versions")
            else: resumed_surface(nodes)
    baseline = snapshots[by_step["versions-entry-focused"]["command"]]
    for step in ("versions-returned", "versions-returned-second"):
        same_version_return(baseline, snapshots[by_step[step]["command"]])
    expected_names = sorted(fixture_metadata())
    require(report.get("metadata_inventory") == [dict(stage="before", command=0, files=expected_names),
            dict(stage="after", command=by_step["resumed"]["command"], files=expected_names)],
            "E06 recovery/session inventory or preservation boundary differs")
    captures = report.get("captures", [])
    require([row.get("file") for row in captures] == list(CAPTURES), "E06 actual capture inventory")
    for row in captures:
        step = CAPTURES[row["file"]]
        require(row.get("step") == step and row.get("command") == by_step[step]["command"]
                and row.get("process") == PROCESS and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"]
                and row.get("capture_hwnd") == owner["hwnd"] and row.get("kind") == "studio"
                and row.get("width") == 880 and row.get("height") == 520 and row.get("dpi") == 96,
                "E06 capture detached from actual owned pane")
        capture_pixels(checked(root, row), row)
    return dict(schema=SCHEMA, passed=True, commit=commit, tree=report["tree"], synthetic_session_fixture=True,
        application_session_creation_verified=False, versions_entry_and_exact_back=True,
        refreshed_and_reopened_stale_actions_refused=True, captured_source_cue=CUE, silent_continue=True,
        original_sources_and_metadata_preserved_before_close=True, captures=2, transport_started=False,
        physical_audio=False, native_manual_narrator=False, full_tz_accepted=False)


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
