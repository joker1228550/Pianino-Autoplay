"""Retained-byte checks for ordinary I01 Import entry, cancellation and source retention."""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import subprocess

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from browser_receipt import png_pixels
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, fixture_bytes, variant_bytes
from r2_personal_assist_receipt import (FLAGS, PANEL_CLASS, ROOT, canonical_preferences, checked_binary, native_tree, preferences, prepared_start,
    preview, skill_bytes, source_binding as assist_sources, source_tree)
from r2_settings_receipt import editor_ready, native_panel

SCHEMA = "pianino.r2-import.native.v1"
GENERAL = ("open-file", "new", "add-files", "add-folder", "midi-settings", "archive",
           "catalog", "recognition", "legacy", "save-current", "back")
REPLACES = ("open-file", "new", "add-files", "add-folder", "archive", "catalog")
CAPTURES = {
    "import-home-880x520.png": ("home-import", (880, 520)),
    "import-loaded-1366x768.png": ("loaded-import", (1366, 768)),
    "import-assist-880x520.png": ("assist-import", (880, 520)),
    "import-legacy-assist-880x520.png": ("assist-legacy", (880, 520)),
}
DIALOGS = {
    "home-open-cancel": ("home-open-file", "import.open-file", "Открыть партию", None),
    "home-files-cancel": ("home-add-files", "import.add-files", "Моя музыка · добавить файлы", None),
    "home-folder-cancel": ("home-add-folder", "import.add-folder", "Моя музыка · добавить папку", None),
    "open-original": ("home-open-original", "import.open-file", "Открыть партию", "original.mid"),
    "loaded-open-cancel": ("loaded-open-file", "import.open-file", "Открыть партию", None),
    "loaded-corrupt": ("loaded-open-corrupt", "import.open-file", "Открыть партию", "corrupt.mid"),
    "scan-add-files": ("scan-add-files", "import.add-files", "Моя музыка · добавить файлы", "scan.mid"),
}
NATIVE_NAMES = {"original.mid": "Original nine-note exercise.mid", "corrupt.mid": "ZZ corrupt local fixture.mid",
                "scan.mid": "Uncommitted nine-note exercise.mid"}
LIBRARY_METRICS = (190, 191, 197, 198, 288, 289)
PROFILE_DIRECTORY = Path("work/profile/Local/PianinoStudio/NeonPreview")
PROFILE_NAME = "midi-import-settings.v1"
FILES = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
         "library-before.bin", "library-after.bin", "assist-before.bin", "assist-after.bin",
         "source-after.mid", "variant-after.mid", "corrupt-after.mid", "skill-after.json",
         "scan.mid", "scan-after.mid", "library-scanning.bin", "library-scan-closed.bin", "library-scan-reopened.bin")
EXTRA_SOURCES = tuple("rust/baseline/tools/" + name for name in (
    "r2_import_window.py", "r2_import_receipt.py", "test_r2_import_receipt.py",
    "r2_settings_receipt.py", "browser_window.py", "accessibility_receipt.py",
    "appearance_receipt.py", "browser_receipt.py", "midi_output_receipt.py", "attempt_review_window.py",
)) + tuple("rust/crates/neon/src/" + name for name in (
    "canvas/import.rs", "canvas/accessibility.rs", "win/accessibility.rs", "win/accessibility/import.rs",
    "win/import.rs", "win/import/drafts.rs", "win/document/folder.rs", "win/catalog.rs",
    "win/music/transfer.rs", "win/midi_import_settings.rs", "win/playback.rs", "notes.rs",
    "library_import.rs", "library_import/tests.rs", "collection.rs", "quick_library.rs",
))


def digest(raw):
    return sha256(raw).hexdigest()


def source_binding(commit):
    rows = assist_sources(commit)
    known = {row["file"] for row in rows}
    for name in EXTRA_SOURCES:
        if name in known:
            continue
        raw = (ROOT / name).read_bytes()
        pinned = subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT)
        require(raw == pinned, "uncommitted Import proof source: " + name)
        rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    return rows


def hub(nodes, *, assist=False):
    buttons = {name for name, row in nodes.items() if name.startswith("import.") and row["control_type"] == 50000}
    require(buttons == {"import." + name for name in GENERAL}, "Import action inventory")
    for name in GENERAL:
        row = nodes["import." + name]
        enabled = name != "save-current" and not (assist and name in REPLACES)
        require(10000 in row.get("patterns", []) and row.get("offscreen") is False
                and row.get("enabled") is enabled, "Import action availability: " + name)
        if not enabled:
            require(row.get("help"), "Import refusal explanation missing: " + name)
    require(nodes.get("screen.status", {}).get("name"), "Import status missing")
    require(not any(name.startswith(("studio.play", "studio.pause", "studio.stop", "studio.seek", "studio.mode.", "piano."))
                    for name in nodes), "hidden Studio transport remains exposed in Import")


def preserved(before, after, *, assist=False):
    require(before["phase"] == after["phase"] and before["phase"] in ("Ready", "Stopped"),
            "Import changed the stopped execution state")
    require(before["project_sha256"] == after["project_sha256"] == digest(fixture_bytes()),
            "Import changed the current source archive")
    require(before.get("document_metrics") == after.get("document_metrics") == {"18": 0, "19": 0},
            "Import changed document dirty state or edit revision")
    keys = ("0", "1", "2", "3", "5", "7", "8", "9", "11", "20", "29", "43", "70", "286", "404", "981")
    require(all(before["values"][key] == after["values"][key] for key in keys),
            "Import changed source, profile, preference or score")
    require(before["values"]["70"] == 9 and before["values"]["981"] == int(assist), "Import source/take identity")
    if assist:
        require(before["values"]["404"] == 12250 and before["values"]["5"] == 100
                and before["values"]["11"] == 2 and before["values"]["29"] == 1,
                "Import did not retain the explicitly selected measured Assist")


def chooser(row, owner, title, selected, files):
    require(row.get("class") == "#32770" and row.get("title") == title
            and row.get("pid") == owner["pid"] and row.get("owner") == owner["hwnd"]
            and type(row.get("hwnd")) is int and row["hwnd"] > 0 and row["hwnd"] != owner["hwnd"]
            and row.get("parent_enabled") is False and row.get("visible") is True
            and row.get("enabled") is True and row.get("closed") is True
            and row.get("parent_enabled_after") is True and row.get("physical") is False,
            "Import chooser is not the actual owned native dialog")
    require(row.get("message") == 0x111 and row.get("choice") == (1 if selected else 2)
            and type(row.get("button")) is int and row["button"] > 0
            and row["button"] not in (row["hwnd"], owner["hwnd"])
            and row.get("button_pid") == owner["pid"] and row.get("button_class") == "Button"
            and all(row.get("button_"+field) is True for field in ("descendant", "visible", "enabled")),
            "Import chooser command ownership")
    ancestry(row.get("button_ancestors"), row["button"], row["hwnd"], owner["hwnd"])
    if selected is None:
        require(row.get("selection") is None and row.get("filename") is None, "Import Cancel carried a selection")
    else:
        selection, filename = row.get("selection", {}), row.get("filename", {})
        path = PureWindowsPath(selection.get("path", ""))
        require(selection.get("file") == selected and path.is_absolute()
                and path.name == NATIVE_NAMES[selected] and path.parts[-4:-1] == ("work", "profile", "Music")
                and selection.get("sha256") == digest(files[selected]),
                "Import native chooser selected an unbound input")
        require(filename.get("pid") == owner["pid"] and filename.get("dialog") == row["hwnd"]
                and type(filename.get("hwnd")) is int and filename["hwnd"] > 0
                and filename["hwnd"] not in (row["hwnd"], owner["hwnd"], row["button"])
                and filename.get("class") == "Edit" and filename.get("readback") == str(path)
                and all(filename.get(field) is True for field in ("descendant", "visible", "enabled")),
                "Import native filename field/readback differs")
        ancestry(filename.get("ancestors"), filename["hwnd"], row["hwnd"], owner["hwnd"])
        require(filename.get("parent") == filename["ancestors"][0], "Import filename parent differs from ancestry")


def ancestry(chain, child, dialog, owner):
    require(isinstance(chain, list) and 1 <= len(chain) <= 16
            and all(type(handle) is int and handle > 0 for handle in chain)
            and len(set(chain)) == len(chain) and chain[-1] == dialog
            and child not in chain and owner not in chain,
            "Import native control escaped its dialog ancestry")


def scan_close(row, owner, restarted, observations, snapshots, files, actions):
    reading, reopened = [observations[step] for step in ("scan-reading", "scan-reopened")]
    for observed, process, expected in ((reading, owner, (1, 3, 0, 1, 1, 1)),
                                       (reopened, restarted, (1, 3, 0, 0, 0, 0))):
        require(observed.get("process") == process["label"] and observed.get("pid") == process["pid"]
                and observed.get("hwnd") == process["hwnd"] and observed.get("phase") == "Ready"
                and observed.get("library_metrics") == dict(zip(map(str, LIBRARY_METRICS), expected)),
                "Import scan did not observe the actual reader boundary/idle restart")
        nodes = snapshots[observed["command"]][0]
        require(nodes.get("library.action.back", {}).get("enabled") is True
                and "import.add-files" not in nodes and "home.music" not in nodes,
                "Import scan is not owned by the visible library")
    require(row.get("process") == owner["label"] and row.get("pid") == owner["pid"]
            and row.get("hwnd") == owner["hwnd"] and row.get("command") == reading["command"]
            and row.get("message") == 0x10 and row.get("wparam") == row.get("lparam") == 0
            and row.get("physical") is False and row.get("code") == 0
            and type(row.get("elapsed_ms")) is int and 0 <= row["elapsed_ms"] < 10_000,
            "Import scan did not finish through ordinary owned WM_CLOSE")
    add, again = actions.get("scan-add-files"), actions.get("scan-reopen-library")
    require(add is not None and again is not None
            and add[0] == "import.add-files" and add[2] == owner["label"]
            and again[0] == "home.music" and again[2] == restarted["label"]
            and add[1] < reading["command"] < again[1] < reopened["command"],
            "Import scan close/restart skipped its ordinary UI entries")
    before = files["library-before.bin"]
    require(all(files[name] == before for name in ("library-after.bin", "library-scanning.bin",
            "library-scan-closed.bin", "library-scan-reopened.bin")),
            "Import cancelled scan published an index before close or after restart")
    require(files["scan.mid"] == files["scan-after.mid"] == fixture_bytes(changed=True)
            and sha256(files["scan.mid"]).digest() not in before,
            "Import scan source is changed or was already indexed")
    require(type(row.get("before_mtime_ns")) is int and row["before_mtime_ns"] > 0
            and row["before_mtime_ns"] == row.get("closed_mtime_ns") == row.get("reopened_mtime_ns"),
            "Import cancelled scan rewrote the unchanged index")


def interrupted_scrub(row, observations, snapshots):
    source, previewed, entered, released = [observations[step] for step in
        ("original-opened", "loaded-scrub-preview", "loaded-import-before-release", "loaded-import-scrub-blocked")]
    require(row.get("step") == released["step"] and row.get("physical") is False
            and all(all(item.get(key) == row.get(key) for key in ("process", "pid", "hwnd"))
                    for item in (source, previewed, entered, released)), "Import interrupted scrub owner differs")
    require([row.get(key) for key in ("source_command", "preview_command", "entered_command", "released_command")]
            == [item["command"] for item in (source, previewed, entered, released)]
            and source["command"] < previewed["command"] < row.get("navigation_command", 0)
            < entered["command"] < released["command"], "Import interrupted scrub event order differs")
    before = snapshots[source["command"]][0]
    after_down = snapshots[previewed["command"]][0]
    seek, root = before["studio.seek"], before["pianino.studio"]
    bounds = seek["bounds"]
    point = [int(bounds[0] - root["bounds"][0] + bounds[2]/2),
             int(bounds[1] - root["bounds"][1] + bounds[3]/2)]
    require(seek.get("enabled") is True and seek.get("control_type") == 50015
            and seek.get("range_readonly") is False and 10003 in seek.get("patterns", [])
            and seek["range"][0] == 0 < after_down["studio.seek"]["range"][0] < seek["range"][2],
            "Import interrupted scrub never acquired a real slider preview")
    packed = point[0] | (point[1] << 16)
    require(row.get("point") == point and all(0 <= value < size for value, size in zip(point, source["size"]))
            and row.get("down") == [0x201, 1, packed] and row.get("up") == [0x202, 0, packed],
            "Import interrupted scrub used another point or input message")
    for item in (previewed, entered, released):
        preserved(source, item)
        require(item["values"]["0"] == 0, "Import interrupted scrub sought the hidden timeline")
    for item in (entered, released):
        hub(snapshots[item["command"]][0])


def import_prepared_start(commands, observations, snapshots):
    """Bind the selected modal preview, its closed owner and explicit Play.

    The actual C9 trace has Prepare #63, owner bind #64, Ready #65 and
    Play #66. Invoke's empty wire defaults do not combine those actions.
    """
    prepared_start(commands, observations, snapshots, "assist")
    selected = observations["assist-preview"]
    prepared = observations["assist-prepared"]
    require(selected.get("kind") == "panel" and selected.get("phase") == "Ready"
            and selected.get("parent_enabled") is False
            and selected.get("panel_owner") == selected.get("hwnd")
            and type(selected.get("panel_hwnd")) is int and selected["panel_hwnd"] > 0
            and selected["panel_hwnd"] != selected["hwnd"]
            and selected.get("panel_size") == [680, 510]
            and all(selected.get(key) == prepared.get(key) for key in
                    ("process", "pid", "hwnd", "project_sha256", "document_metrics"))
            and selected["values"]["0"] == selected["values"]["43"] == selected["game_open"] == 0
            and selected["values"]["981"] == 0,
            "Import Assist preparation lost its unstarted modal owner or source")
    chosen = selected.get("panel_metrics", {})
    require(all(chosen.get(str(key)) == value for key, value in
                ((1, 1), (2, 2), (3, 2), (4, 100), (7, 0), (8, 96), (9, 1), (10, 1)))
            and chosen.get("5", 0) > 0 and chosen.get("6", 0) > 0
            and chosen["5"] + chosen["6"] == 9,
            "Import Assist preparation lacks its explicitly selected measured profile")
    before = selected["command"]
    after = prepared["command"]
    route = [command for command in commands if before < command["ordinal"] < after
             and command["request"].get("op") != "snapshot"]
    require(len(route) == 2 and route[0]["label"] == "assist-prepare"
            and route[1]["label"] == "assist-prepare-rebind"
            and route[1]["request"] == dict(op="bind", pid=prepared["pid"], hwnd=prepared["hwnd"])
            and route[0]["ordinal"] < route[1]["ordinal"],
            "Import Assist skipped the modal close and original owner rebind before Ready")


def verify(root, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and report.get("tree") == source_tree(commit) and report.get("execution_completed") is True
            and report.get("clean_exits") == 4 and report.get("cleanup_errors") == []
            and "failure" not in report and report.get("native_file_dialog_verified") is True
            and all(report.get(key) is False for key in FLAGS if key != "native_file_dialog_verified"),
            "Import execution/scope")
    require(report.get("source_files") == source_binding(commit), "Import exact source binding")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    require(set(files) == set(FILES) and len(files) == len(report["files"]), "Import retained input inventory")
    require(files["source-after.mid"] == files["original.mid"] == fixture_bytes()
            and files["variant-after.mid"] == files["variant.mid"] == variant_bytes()
            and files["corrupt-after.mid"] == files["corrupt.mid"] == CORRUPT_MIDI
            and files["skill-after.json"] == files["skill-initial.json"] == skill_bytes()
            and files["library-before.bin"] == files["library-after.bin"],
            "Import cancellation changed a bound source/profile/library")
    require(files["assist-before.bin"] == files["assist-after.bin"]
            and canonical_preferences(files["assist-before.bin"], skill_bytes()) == dict(level=2, fixed=True, speed=100),
            "Import changed durable Assist choice")
    inputs = parse_json(files["focused-inputs.json"])
    require(all(inputs.get(key) == report.get(key) for key in ("commit", "tree", "exe_sha256", "bank_sha256"))
            and report["bank_sha256"] == BANK_SHA256 and inputs.get("ci_bank_fixture") == CI_BANK_FIXTURE,
            "Import binary/input binding")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent / "bin", dict(file="piano.bin", sha256=BANK_SHA256, bytes=3984))
    profile = root / PROFILE_DIRECTORY
    require(profile.is_dir() and not list(profile.glob(PROFILE_NAME + "*")), "Import cancellation published MIDI settings")
    processes = report.get("processes", [])
    require(len(processes) == 4 and [row["label"] for row in processes] ==
            ["import", "close-import", "close-library-scan", "reopen-library-scan"]
            and len({row["pid"] for row in processes}) == 4
            and report.get("process_exits") == [dict(label=row["label"], pid=row["pid"], code=0) for row in processes],
            "Import clean owner exits")
    attempts = report.get("launch_attempts", [])
    require(len(attempts) == 4, "Import startup attempt inventory")
    for attempt, owner in zip(attempts, processes):
        args = owner.get("args")
        require(isinstance(args, list) and len(args) == 6
                and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
                and PureWindowsPath(args[0]).name == "pianino-neon.exe"
                and all(attempt.get(key) == owner.get(key) for key in ("label", "pid", "args"))
                and attempt.get("ci_bank_fixture") == CI_BANK_FIXTURE, "Import exact CI launch")
        env = attempt.get("import_environment", {})
        require(set(env) == {"PIANINO_LIBRARY_NATIVE_PICKER", "PIANINO_MIDI_IMPORT_PROFILE", "PIANINO_PAUSE_SCAN"}
                and PureWindowsPath(env["PIANINO_LIBRARY_NATIVE_PICKER"]).parts[-3:] == ("work", "profile", "Music")
                and PureWindowsPath(env["PIANINO_MIDI_IMPORT_PROFILE"]).parts[-6:] == (*PROFILE_DIRECTORY.parts, PROFILE_NAME)
                and all(PureWindowsPath(env[key]).is_absolute() for key in
                    ("PIANINO_LIBRARY_NATIVE_PICKER", "PIANINO_MIDI_IMPORT_PROFILE"))
                and env["PIANINO_PAUSE_SCAN"] == NATIVE_NAMES["scan.mid"]
                and env == attempts[0].get("import_environment"), "Import fixture picker/profile environment")
        for stream in ("stdout", "stderr"):
            name = owner["label"] + "-" + stream + ".log"
            require(attempt.get(stream) == name and (root/name).is_file()
                    and (root/name).stat().st_size <= 4*1024*1024, "Import startup log missing")
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    commands = report["commands"]
    require(len(replies) == len(commands)+1 and replies[0] == report.get("client") ==
            dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and report.get("client_exit") == 0, "Import actual UIA transcript")
    snapshots, actions, labels = {}, {}, set()
    context, hwnd, owner = None, None, None
    for ordinal, (command, response, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        label, request = command["label"], command["request"]
        require(label not in labels and command["ordinal"] == ordinal
                and command["response_bytes"] == len(line) and command["response_sha256"] == digest(line),
                "Import command identity")
        labels.add(label)
        op, result = request["op"], response.get("result")
        require(op in ("bind", "bind-native-settings", "snapshot", "invoke", "keep", "retained-invoke", "quit"),
                "Import unexpected UIA operation")
        if op == "snapshot" and response.get("ok") is False:
            require(response.get("error") == "System.Windows.Automation.ElementNotAvailableException"
                    and response.get("hresult") == -2147220991, "Import unrelated snapshot failure")
            continue
        if op == "retained-invoke":
            require(label == "hidden-play-refused" and request.get("key") == "hidden-play"
                    and response.get("ok") is False and response.get("error") in (
                        "System.Windows.Automation.ElementNotAvailableException",
                        "System.Windows.Automation.ElementNotEnabledException"), "Import accepted hidden Play")
            continue
        require(response.get("ok") is True, "Import UIA operation failed")
        if op in ("bind", "bind-native-settings"):
            owner = next((row for row in processes if row["pid"] == request.get("pid")), None)
            require(owner is not None and request.get("pid") == result.get("process_id")
                    and request.get("hwnd") == result.get("native_window_handle"), "Import UIA owner binding")
            context, hwnd = ("studio" if op == "bind" else "panel"), request["hwnd"]
            require((context == "studio" and hwnd == owner["hwnd"] and result.get("automation_id") == "pianino.studio")
                    or (context == "panel" and result.get("class_name") == PANEL_CLASS), "Import UIA root class")
        elif op == "snapshot":
            require(context is not None, "Import snapshot before binding")
            snapshots[ordinal] = ((tree if context == "studio" else native_tree)(result, owner["pid"]), context, hwnd, owner)
        elif op == "invoke":
            require(context is not None and result is True, "Import action before binding")
            actions[label] = (request["id"], ordinal, owner["label"])
        elif op == "keep":
            require(label == "keep-assist-play" and request.get("id") == "studio.play"
                    and request.get("key") == "hidden-play" and result.get("automation_id") == "studio.play"
                    and result.get("process_id") == processes[0]["pid"], "Import retained wrong Play provider")
    require(commands[-1]["request"] == dict(op="quit") and "hidden-play-refused" in labels, "Import proof incomplete")
    observations = {row["step"]: row for row in report["observations"]}
    require(len(observations) == len(report["observations"]), "Import duplicate observation")
    for row in observations.values():
        nodes, kind, handle, process = snapshots[row["command"]]
        require(row["process"] == process["label"] and row["pid"] == process["pid"] and row["hwnd"] == process["hwnd"]
                and row["kind"] == kind and (kind != "panel" or row.get("panel_hwnd") == handle),
                "Import observation owner mismatch")
        geometry(nodes, row["size"] if kind == "studio" else None)
        require(row["values"]["43"] == row["game_open"] == 0, "Import started audition/game output")
        if row["step"] != "assist-playing":
            require(row["phase"] not in ("Playing", "CountIn"), "Import unexpectedly started playback")
    for step in ("home-import", "home-open-cancelled", "home-midi-returned", "home-files-returned",
                 "home-folder-returned", "home-archive-returned", "home-legacy-returned", "home-import-again",
                 "loaded-import-before-release", "loaded-import-scrub-blocked", "loaded-import",
                 "loaded-open-cancelled", "loaded-corrupt-refused", "loaded-new-returned",
                 "loaded-legacy-returned", "close-import-page", "scan-import"):
        hub(snapshots[observations[step]["command"]][0])
    for step in ("assist-import", "hidden-play-unchanged", "hidden-keys-unchanged", "assist-midi-returned", "assist-legacy-returned"):
        hub(snapshots[observations[step]["command"]][0], assist=True)
    for step in ("home-import", "home-legacy-returned", "home-import-again", "close-import-page"):
        require(observations[step]["values"]["315"] == 1 and observations[step]["values"]["981"] == 0,
                "Import Home entry created a composition/take")
    original = observations["original-opened"]
    require(original["project_sha256"] == digest(fixture_bytes()) and original["values"]["70"] == 9
            and original.get("document_metrics") == {"18": 0, "19": 0}
            and original["values"]["692"] == 1 and original["values"]["690"] == original["values"]["691"] == 0,
            "Import did not install the chosen original exercise")
    scrubs = report.get("interrupted_scrubs", [])
    require(len(scrubs) == 1 and actions.get("loaded-open-import") ==
            ("navigation.import", scrubs[0].get("navigation_command"), "import"),
            "Import interrupted scrub lacks its ordinary navigation entry")
    interrupted_scrub(scrubs[0], observations, snapshots)
    for step in ("loaded-import", "loaded-open-cancelled", "loaded-corrupt-refused", "loaded-new-returned",
                 "loaded-legacy", "loaded-legacy-returned", "loaded-studio-returned"):
        preserved(original, observations[step])
    refused = observations["loaded-corrupt-refused"]
    require(refused["values"]["694"] == original["values"]["694"]+1 and refused["values"]["697"] == 3
            and refused["values"]["692"] == original["values"]["692"], "Import invalid file was not refused")
    for step in ("home-legacy", "loaded-legacy", "assist-legacy"):
        nodes = snapshots[observations[step]["command"]][0]
        require("import.profile" in nodes and "import.back" in nodes and "import.open-file" not in nodes,
                "Import did not enter the actual legacy page")
    require("source.text.back" in snapshots[observations["loaded-new"]["command"]][0], "Import New did not enter text draft")
    require(observations["home-archive"]["transfer_metrics"] == [1, 0, 0, 0, 0],
            "Import archive entry started work or bypassed the existing panel")
    measured = observations["assist-preview"]
    preview(snapshots[measured["command"]][0], 2, 2, 3, True, True)
    require(measured["panel_metrics"]["9"] == measured["panel_metrics"]["10"] == 1, "Import Assist profile was not explicitly selected")
    before = observations["assist-before-import"]
    for step in ("assist-import", "hidden-play-unchanged", "hidden-keys-unchanged", "assist-midi-returned",
                 "assist-legacy", "assist-legacy-returned", "assist-after-import"):
        preserved(before, observations[step], assist=True)
    dialogs = {row["step"]: row for row in report.get("native_dialogs", [])}
    require(set(dialogs) == set(DIALOGS) and len(dialogs) == len(report["native_dialogs"]), "Import native chooser inventory")
    for step, (label, ident, title, selected) in DIALOGS.items():
        row = dialogs[step]
        owner = processes[2] if step == "scan-add-files" else processes[0]
        chooser(row, owner, title, selected, files)
        require(actions.get(label) == (ident, row["command"], owner["label"]), "Import chooser lacks its exact UIA entry")
    panels = report.get("native_panels", [])
    require([row["step"] for row in panels] == ["home-midi", "assist-midi"], "Import MIDI editor inventory")
    for row in panels:
        native_panel(row, processes[0], "Pianino.Neon.Midi.Import.Settings", False)
        editor_ready(row, "midi-import")
        require(actions.get(row["step"]+"-open") == ("import.midi-settings", row["command"], "import"),
                "Import MIDI editor lacks its explicit entry")
    import_prepared_start(commands, observations, snapshots)
    required = {"home-open-import": "navigation.import", "home-import-reopen": "navigation.import",
        "home-open-archive": "import.archive", "home-archive-back": "library.action.back",
        "home-open-legacy": "import.legacy", "home-legacy-back": "import.back",
        "home-files-back": "library.action.back", "home-folder-back": "library.action.back",
        "loaded-open-import": "navigation.import", "loaded-new": "import.new", "loaded-new-cancel": "source.text.back",
        "loaded-open-legacy": "import.legacy", "loaded-legacy-back": "import.back", "loaded-return-studio": "import.back",
        "assist-open-import": "navigation.import", "assist-open-legacy": "import.legacy", "assist-legacy-back": "import.back",
        "assist-return-studio": "import.back", "assist-select-profile": "1009", "assist-prepare": "1006", "assist-start": "studio.play",
        "assist-stop": "studio.stop", "close-import-open": "navigation.import",
        "scan-open-import": "navigation.import", "scan-reopen-library": "home.music"}
    require(all(actions.get(label, (None,))[0] == ident for label, ident in required.items()), "Import required action missing")
    require(report.get("owned_keys") == [dict(step=step, key=key, physical=False) for step, key in
        (("archive-escape", 27), ("home-escape", 27), ("hidden-start", 0x71), ("hidden-note", 0x41))],
        "Import owned keyboard sequence")
    close = processes[1]
    require(report.get("system_closes") == [dict(step="close-import-page", process=close["label"], pid=close["pid"],
        hwnd=close["hwnd"], message=0x104, key=0x73, lparam=1 | (1 << 29), code=0, physical=False)],
        "Import Alt+F4 did not close its owned idle process")
    scan_closes = report.get("scan_closes", [])
    require(len(scan_closes) == 1, "Import active scan close inventory")
    scan_close(scan_closes[0], processes[2], processes[3], observations, snapshots, files, actions)
    captures = {row["file"]: row for row in report.get("captures", [])}
    require(set(captures) == set(CAPTURES) and len(captures) == len(report["captures"]), "Import actual capture inventory")
    for name, (step, size) in CAPTURES.items():
        row, observed = captures[name], observations[step]
        require(row.get("step") == step and all(row.get(key) == observed.get(key) for key in
            ("command", "process", "pid", "hwnd", "kind")) and row.get("capture_hwnd") == processes[0]["hwnd"]
            and row.get("dpi") == 96 and (row["width"], row["height"]) == size, "Import capture owner/state mismatch")
        width, height, pixels = png_pixels(checked(root, row), size)
        require((width, height) == size and len(set(zip(pixels[0::3], pixels[1::3], pixels[2::3]))) >= 8,
                "Import capture is empty or resized")
    return dict(schema="pianino.r2-import.readback.v1", commit=commit, tree=report["tree"], passed=True,
        native_file_dialog_verified=True, original_opened=True, failed_import_retained_source=True,
        category_cancel_return=True, measured_assist_preserved=True, interrupted_scrub_blocked=True, captures=list(CAPTURES),
        actual_reader_close=True, cancelled_index_retained_after_restart=True,
        physical_input=False, physical_sound=False, network_inputs=False, full_tz_accepted=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    encoded = json.dumps(verify(args.root, args.commit), ensure_ascii=False, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded, encoding="utf-8", newline="\n")
    print(encoded)
