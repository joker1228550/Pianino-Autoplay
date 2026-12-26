"""Independent L07 reader: real UIA commands and exact migrated fixture bytes.

This reader never runs Studio or the profile companion. Synthetic negative
controls are separate from the retained native Windows execution.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import re
import subprocess

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
import legacy_recovery_fixture as fixture
import legacy_recovery_receipt as recovery
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, fixture_bytes, variant_bytes
from r2_personal_assist_receipt import (FLAGS as PERSONAL_FLAGS, ROOT, checked_binary,
    source_binding as personal_sources, source_tree, skill_bytes)
from versions_resume_receipt import SOURCE_METRICS, button, capture_pixels, owned_surface, stale_refusal

SCHEMA = "pianino.legacy-accessibility.native.v1"
PROCESS = "legacy-accessibility"
PREFIX = "library.preserved."
FLAGS = (*PERSONAL_FLAGS, "transport_started", "native_manual_narrator", "user_profile_modified", "profile_activated")
METRICS = tuple(range(600, 623))
CAPTURES = {"legacy-marked-880x520.png": "marked-b",
            "legacy-restore-confirm-880x520.png": "stale-confirm-refused",
            "legacy-queue-confirm-880x520.png": "queue-confirm-second"}
STAGES = ("initial", "opened", "restore-cancelled", "restored-b", "queue-all-refused",
          "queue-cancelled", "queue-applied", "finished")
FILES = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
         "source-after.mid", "variant-after.mid", "corrupt-after.mid", "skill-after.json",
         fixture.FIXTURE_NAME, "legacy-accessibility-files.zip")
EXTRA_SOURCES = tuple("rust/baseline/tools/" + name for name in (
    "legacy_accessibility_window.py", "legacy_accessibility_receipt.py", "test_legacy_accessibility_receipt.py",
    "legacy_recovery_fixture.py", "legacy_recovery_receipt.py", "versions_resume_receipt.py",
    "notifications_receipt.py", "accessibility_receipt.py", "appearance_receipt.py",
    "attempt_review_window.py", "browser_receipt.py", "browser_window.py", "midi_output_receipt.py")) + tuple(
    "rust/crates/neon/src/" + name for name in (
        "main.rs", "canvas/legacy.rs", "legacy_access.rs", "win/music/legacy.rs", "win/accessibility/legacy.rs",
        "win/accessibility.rs", "win/accessibility/provider.rs", "library.rs", "queue.rs", "legacy_restore.rs",
        "legacy_restore/archive.rs", "legacy_restore/receipt.rs", "legacy_restore/owner.rs", "legacy_restore/tests.rs",
        "bin/pianino-profile.rs", "bin/profile/native.rs", "bin/profile/first_start.rs", "bin/profile/legacy_preservation.rs",
        "bin/profile/legacy_library.rs", "bin/profile/metadata.rs", "bin/profile/songs.rs")) + tuple(
    "rust/fixtures/" + row[0] for row in fixture.SOURCE_NAMES.values())


def digest(raw):
    return sha256(raw).hexdigest()


def source_binding(commit):
    rows = personal_sources(commit)
    known = {row["file"] for row in rows}
    for name in EXTRA_SOURCES:
        if name not in known:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT),
                    "uncommitted L07 source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
            known.add(name)
    return rows


def row_id(index, guid):
    return f"{PREFIX}row.{index}.{guid}"


def mark_id(index, guid):
    return f"{PREFIX}mark.{index}.{guid}"


def state(**changes):
    return dict(dict(tab=0, phase=2, current=0, marked=0, apply=0, available=0, error=0,
                     result=0, restored=0, queued=0, plan=0, items=0), **changes)


MARKED = dict(marked=1, apply=1)
RESTORED = dict(result=1, restored=1)
QUEUE = dict(tab=1, apply=1, **RESTORED)
AVAILABLE = dict(QUEUE, available=1)
STATES = {
    "trash-initial": state(), "selected-c": state(current=1), "marked-b": state(**MARKED),
    "restore-confirm-first": state(**MARKED, phase=4, plan=1),
    "stale-prepare-refused": state(**MARKED, phase=4, plan=1), "restore-cancelled": state(**MARKED),
    "restore-confirm-second": state(**MARKED, phase=4, plan=1),
    "stale-confirm-refused": state(**MARKED, phase=4, plan=1), "restored-b": state(**RESTORED),
    "queue-initial": state(**QUEUE), "queue-all-refused": state(**QUEUE, error=1),
    "queue-available": state(**AVAILABLE), "queue-confirm-first": state(**AVAILABLE, phase=4, plan=3),
    "queue-cancelled": state(**AVAILABLE), "stale-queue-refused": state(**AVAILABLE),
    "queue-confirm-second": state(**AVAILABLE, phase=4, plan=3),
    "queue-applied": state(**dict(AVAILABLE, result=2, queued=1, items=2)),
}
STEPS = ("home", "library", "actions", *STATES, "library-returned")
ACTIONS = (
    (PROCESS + "-bind", "bind", None), ("open-library", "invoke", "home.music"),
    ("open-actions", "invoke", "library.action.arrange"), ("open-preserved", "invoke", "library.action.preserved"),
    ("select-c", "select", row_id(1, fixture.C)), ("mark-b", "toggle", mark_id(0, fixture.B)),
    ("keep-prepare", "keep", PREFIX + "prepare-restore"),
    ("prepare-restore-first", "invoke", PREFIX + "prepare-restore"), ("stale-prepare", "retained-invoke", None),
    ("keep-confirm", "keep", PREFIX + "confirm-restore"), ("cancel-restore", "invoke", PREFIX + "back"),
    ("prepare-restore-second", "invoke", PREFIX + "prepare-restore"), ("stale-confirm", "retained-invoke", None),
    ("confirm-restore", "invoke", PREFIX + "confirm-restore"), ("select-queue", "select", PREFIX + "queue"),
    ("prepare-queue-all", "invoke", PREFIX + "prepare-queue"), ("available-only", "toggle", PREFIX + "available-only"),
    ("prepare-queue-first", "invoke", PREFIX + "prepare-queue"), ("keep-queue-confirm", "keep", PREFIX + "confirm-queue"),
    ("cancel-queue", "invoke", PREFIX + "back"), ("stale-queue-confirm", "retained-invoke", None),
    ("prepare-queue-second", "invoke", PREFIX + "prepare-queue"), ("confirm-queue", "invoke", PREFIX + "confirm-queue"),
    ("back-to-library", "invoke", PREFIX + "back"), ("client_quit", "quit", None),
)
BOUNDARIES = dict(zip(STEPS, (
    PROCESS + "-bind", "open-library", "open-actions", "open-preserved", "select-c", "mark-b",
    "prepare-restore-first", "stale-prepare", "cancel-restore", "prepare-restore-second", "stale-confirm",
    "confirm-restore", "select-queue", "prepare-queue-all", "available-only", "prepare-queue-first",
    "cancel-queue", "stale-queue-confirm", "prepare-queue-second", "confirm-queue", "back-to-library"), strict=True))
STAGE_STEPS = dict(zip(STAGES[1:], ("trash-initial", "restore-cancelled", "restored-b", "queue-all-refused",
    "queue-cancelled", "queue-applied", "library-returned"), strict=True))
RETAINED = {"old-prepare": PREFIX + "prepare-restore", "old-confirm": PREFIX + "confirm-restore",
            "old-queue-confirm": PREFIX + "confirm-queue"}
RETAINED_LABELS = {"keep-prepare": "old-prepare", "stale-prepare": "old-prepare",
    "keep-confirm": "old-confirm", "stale-confirm": "old-confirm",
    "keep-queue-confirm": "old-queue-confirm", "stale-queue-confirm": "old-queue-confirm"}


def state_metrics(step):
    if step not in STATES:
        require(step in STEPS, "unknown L07 observation")
        return {key: 0 if key == 600 else -1 for key in METRICS}
    s = STATES[step]
    guid = fixture.B if s["current"] == 0 else fixture.C
    native = 2 if s["restored"] and s["current"] == 0 else 0
    return {600: 1, 601: s["tab"], 602: s["phase"], 603: s["error"], 604: 3 if s["tab"] else 2,
        605: s["current"], 606: s["marked"], 607: s["apply"], 608: s["available"], 609: s["result"],
        **{610+i: int(guid[i*8:(i+1)*8], 16) for i in range(4)},
        614: 2 if native else 1, 615: native, 616: 1 if s["tab"] else 0, 617: s["items"],
        618: 1, 619: s["plan"], 620: 0, 621: s["restored"], 622: s["queued"]}


def selectable(node, *, selected, enabled, parent, label):
    require(node.get("control_type") == 50007 and 10010 in node.get("patterns", [])
            and node.get("selected") is selected and node.get("enabled") is enabled
            and node.get("offscreen") is False and node.get("parent") == parent,
            "L07 selection role/state differs: " + label)


def list_selection(node, selected, enabled, label):
    require(node.get("control_type") == 50008 and 10001 in node.get("patterns", [])
            and node.get("multiple_selection") is False and node.get("selection_required") is True
            and node.get("selection") == [selected] and node.get("enabled") is enabled
            and node.get("offscreen") is False, "L07 required single selection differs: " + label)


def checkbox(node, *, value, enabled, label):
    require(node.get("control_type") == 50002 and 10015 in node.get("patterns", [])
            and type(node.get("toggle")) is int and node["toggle"] == value
            and node.get("enabled") is enabled and node.get("offscreen") is False,
            "L07 explicit mark/mode state differs: " + label)


def legacy_surface(nodes, step):
    s = STATES[step]
    ready, is_queue = s["phase"] == 2, bool(s["tab"])
    tab = "queue" if is_queue else "trash"
    list_selection(nodes.get(PREFIX + "tabs", {}), PREFIX + tab, True, "tabs")
    for name in ("trash", "queue"):
        selectable(nodes.get(PREFIX + name, {}), selected=name == tab, enabled=ready,
                   parent=PREFIX + "tabs", label=name)
    guids = (fixture.B, fixture.D, fixture.A) if is_queue else (fixture.B, fixture.C)
    list_selection(nodes.get(PREFIX + "list", {}), row_id(s["current"], guids[s["current"]]), True, "rows")
    actual_rows = {name for name in nodes if name.startswith(PREFIX + "row.")}
    require(actual_rows == {row_id(i, guid) for i, guid in enumerate(guids)}, "L07 row identity/order inventory")
    for i, guid in enumerate(guids):
        key = row_id(i, guid)
        row = nodes[key]
        selectable(row, selected=i == s["current"], enabled=ready, parent=PREFIX + "list", label=key)
        require(guid in row.get("help", "") and (guid not in fixture.TITLES or row.get("name") == fixture.TITLES[guid]),
                "L07 row lost its exact title/GUID")
    expected_marks = set() if is_queue else {mark_id(i, guid) for i, guid in enumerate(guids)}
    require({name for name in nodes if name.startswith(PREFIX + "mark.")} == expected_marks,
            "L07 restoration marks leaked into queue or disappeared")
    for i, guid in enumerate(guids if not is_queue else ()):
        checkbox(nodes[mark_id(i, guid)], value=1 if i == 0 and s["marked"] else 0, enabled=ready,
                 label=mark_id(i, guid))
    if is_queue:
        checkbox(nodes.get(PREFIX + "available-only", {}), value=s["available"], enabled=ready, label="available-only")
        require(PREFIX + "select-all" not in nodes, "L07 queue exposes a trash mark command")
    else:
        button(nodes, PREFIX + "select-all", ready)
        require(PREFIX + "available-only" not in nodes, "L07 trash exposes queue mode")
    button(nodes, PREFIX + "refresh", ready)
    button(nodes, PREFIX + "previous", False)
    button(nodes, PREFIX + "next", False)
    back = button(nodes, PREFIX + "back")
    require(back.get("name") == ("К музыке" if ready else "Отмена"), "L07 Back/Cancel phase label")
    target = ("prepare-" if ready else "confirm-") + ("queue" if is_queue else "restore")
    button(nodes, PREFIX + target, bool(s["apply"]))
    require({name for name in nodes if name.startswith((PREFIX + "prepare-", PREFIX + "confirm-"))}
            == {PREFIX + target}, "L07 prepare and explicit confirmation identities overlap")
    for name in ("summary", "page", "notice"):
        require(bool(nodes.get(PREFIX + name, {}).get("name")), "L07 visible explanation missing: " + name)
    if not ready:
        require("?" in nodes[PREFIX + "notice"]["name"], "L07 confirmation plan not explained")
    require(not any(name.startswith(("studio.play", "studio.pause", "studio.stop", "playlist.")) for name in nodes),
            "L07 exposes covered transport commands")


def source_state(before, row):
    values = row["values"]
    require(row.get("phase") == "Ready" and row.get("game_open") == 0
            and values["0"] == values["43"] == values["70"] == values["286"] == values["981"] == 0
            and values["315"] == 1 and values["690"] == values["691"] == 0,
            "L07 started transport, loaded a source, or changed the empty Home")
    require(values == before["values"] and row.get("project_sha256") == before.get("project_sha256")
            and row.get("document_metrics") == before.get("document_metrics"),
            "L07 changed the open document/cue rather than only the preserved library")


def command_contract(commands):
    require([(row.get("label"), row.get("request", {}).get("op"), row.get("request", {}).get("id"))
             for row in commands if row.get("request", {}).get("op") != "snapshot"] == list(ACTIONS),
            "L07 exact ordinary action sequence differs")
    attempts, prior = {}, None
    for row in commands:
        request, label = row["request"], row["label"]
        op = request["op"]
        if op == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", label)
            require(request == dict(op="snapshot") and match is not None and match[1] in STEPS
                    and int(match[2]) == attempts.get(match[1], 0) < 20
                    and prior == BOUNDARIES[match[1]], "L07 snapshot bound/action boundary")
            attempts[match[1]] = int(match[2]) + 1
            continue
        prior = label
        if op in ("invoke", "select", "toggle"):
            require(set(request) == {"op", "id", "text", "number"} and request["text"] == ""
                    and type(request["number"]) is int and request["number"] == 0, "L07 action payload differs")
        elif op == "bind":
            require(set(request) == {"op", "pid", "hwnd"} and all(type(request[key]) is int and request[key] > 0
                    for key in ("pid", "hwnd")), "L07 bind payload differs")
        elif op in ("keep", "retained-invoke"):
            key = RETAINED_LABELS[label]
            expected = dict(op=op, key=key)
            if op == "keep":
                expected["id"] = RETAINED[key]
            require(request == expected, "L07 retained action was rebound")
        else:
            require(request == dict(op="quit"), "L07 unexpected operation")


def observation_order(rows, commands):
    require([row.get("step") for row in rows] == list(STEPS), "L07 observation sequence differs")
    previous = 0
    for row in rows:
        ordinal, step = row.get("command"), row["step"]
        require(type(ordinal) is int and previous < ordinal <= len(commands), "L07 reused/reordered observation")
        entry = commands[ordinal - 1]
        require(entry["request"] == dict(op="snapshot") and entry["label"].startswith(step + "-snapshot-")
                and not any(other["label"].startswith(step + "-snapshot-") for other in commands[ordinal:]),
                "L07 observation is not its final current snapshot")
        actions = [entry["label"] for entry in commands[:ordinal - 1] if entry["request"]["op"] != "snapshot"]
        require(actions and actions[-1] == BOUNDARIES[step], "L07 observation crossed its action boundary")
        previous = ordinal
    return {row["step"]: row for row in rows}


def retained_states(raw, receipt):
    files = fixture.safe_zip(raw)
    protected = {name: recovery.subtree(files, f"protected/{name}/") for name in ("App", "Candidate", "Native")}
    used = {"protected/" + name + "/" + path for name, rows in protected.items() for path in rows}
    states, inventories, baseline = {}, {}, None
    for stage in STAGES:
        prefix = "states/" + stage + "/"
        name = prefix + "inventory.json"
        data = recovery.subtree(files, prefix + "working/")
        require(name in files, "L07 missing retained migration stage")
        row = parse_json(files[name])
        require(set(row) == {"schema", "stage", "protected", "working"}
                and row["schema"] == "pianino.legacy-recovery.inventory.v1" and row["stage"] == stage
                and set(row["protected"]) == set(protected), "L07 stage inventory identity")
        for key, entries in protected.items():
            recovery.inventory(row["protected"][key], entries, "L07 protected " + key)
        if baseline is None:
            baseline = row["protected"]
        recovery.exact(row["protected"], baseline, "L07 preserved source timestamps")
        recovery.inventory(row["working"], data, stage)
        states[stage], inventories[stage] = data, {entry["path"]: entry for entry in row["working"]}
        used.add(name)
        used.update(prefix + "working/" + path for path in data)
    require(set(files) == used, "L07 unclaimed/missing retained archive members")
    recovery.verify_migration(protected, states["initial"], receipt)
    verify_states(states, inventories, receipt)
    return len(files)


def verify_states(states, inventories, receipt):
    def same(before, after):
        recovery.exact(states[after], states[before], "L07 " + after + " bytes")
        recovery.exact(inventories[after], inventories[before], "L07 " + after + " timestamps")
    def changed(before, after, changes, added):
        old, new = states[before], states[after]
        require(set(new) == set(old) | added and not set(old) & added, "L07 unexpected mutation membership")
        for name, raw in old.items():
            if name in changes:
                require(raw != new[name], "L07 missing explicit committed mutation")
            else:
                recovery.exact(new[name], raw, "L07 protected bytes " + name)
                recovery.exact(inventories[after][name], inventories[before][name], "L07 protected timestamp " + name)
    same("initial", "opened")
    same("opened", "restore-cancelled")
    old = fixture.library(states["initial"][recovery.INDEX])
    rows = fixture.library(states["restored-b"][recovery.INDEX])
    clean = lambda row: {key: value for key, value in row.items() if key != "favorite_offset"}
    require(len(old) == 1 and len(rows) == 2, "L07 restored the wrong number of rows")
    recovery.exact(clean(rows[0]), clean(old[0]), "L07 active entry preservation")
    restored = rows[1]
    require(re.fullmatch(r"pn-song-2-[0-9a-f]+-[0-9]+\.pianino", restored["path"]), "L07 restored managed path")
    recovery.exact(clean(restored), dict(id=2, favorite=True, sha256=digest(fixture.wrapper(fixture.B)),
        title=fixture.TITLES[fixture.B], path=restored["path"], checked=True, tags=["архив"]), "L07 exact restored B metadata")
    path = recovery.MUSIC + restored["path"]
    require(states["restored-b"][path] == fixture.wrapper(fixture.B)
            and states["restored-b"][recovery.LEDGER] == recovery.ledger(receipt["preservation_sha256"], [(fixture.B, 2)])
            and states["restored-b"][recovery.LOCK] == b"", "L07 exact wrapper/ledger/lease")
    changed("restore-cancelled", "restored-b", {recovery.INDEX}, {path, recovery.LEDGER, recovery.LOCK})
    same("restored-b", "queue-all-refused")
    same("restored-b", "queue-cancelled")
    lease = recovery.MUSIC + "queue.pnq.lease"
    added = {lease} if lease in states["queue-applied"] else set()
    changed("queue-cancelled", "queue-applied", {recovery.QUEUE}, added)
    if added:
        require(states["queue-applied"][lease] == b"", "L07 queue lease is not inert")
    expected = fixture.queue_bytes([(2, digest(fixture.wrapper(fixture.B)), 100), (1, fixture.SOURCE_NAMES["active"][1], 100)])
    require(states["queue-applied"][recovery.QUEUE] == expected, "L07 explicit queue replacement/order/cursor differs")
    fixture.queue(states["queue-applied"][recovery.QUEUE])
    same("queue-applied", "finished")


def verify(root, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("source_files") == source_binding(commit) and report.get("execution_completed") is True
            and report.get("synthetic_legacy_fixture") is True and report.get("synthetic_bank") is True
            and report.get("fixture_clocked_output") is True and report.get("clean_exits") == 1
            and report.get("cleanup_errors") == [] and report.get("owned_keys") == [] and "failure" not in report
            and all(report.get(key) is False for key in FLAGS) and type(report.get("elapsed_ms")) is int
            and 0 < report["elapsed_ms"] <= 180000, "L07 execution/source/scope/budget")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    require(set(files) == set(FILES) and len(files) == len(report["files"]), "L07 retained file inventory")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes(), "L07 changed original unused inputs")
    inputs, migration = parse_json(files["focused-inputs.json"]), parse_json(files[fixture.FIXTURE_NAME])
    require(all(inputs.get(key) == report.get(key) for key in ("commit", "tree", "exe_sha256", "bank_sha256"))
            and inputs.get("bank_sha256") == BANK_SHA256 and inputs.get("ci_bank_fixture") == CI_BANK_FIXTURE
            and inputs.get("midi_sha256") == digest(fixture_bytes()), "L07 common executable/input binding")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    checked_binary(root.parent / "bin", "pianino-profile.exe", inputs, "worker")
    checked(root.parent / "bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    require(migration.get("schema") == "pianino.legacy-recovery.fixture.v1" and migration.get("commit") == commit
            and migration.get("companion_sha256") == inputs.get("worker_sha256")
            and migration.get("real_migration_commands") == 6 and migration.get("synthetic_files") is True
            and migration.get("passed") is True and migration.get("real_user_profile") is False
            and migration.get("profile_activated") is False, "L07 actual companion/migration lineage")
    retained_count = retained_states(files["legacy-accessibility-files.zip"], migration)
    owners, attempts = report.get("processes", []), report.get("launch_attempts", [])
    require(len(owners) == len(attempts) == 1, "L07 isolated process count")
    owner, attempt = owners[0], attempts[0]
    args = owner.get("args")
    require(owner.get("label") == PROCESS and all(type(owner.get(key)) is int and owner[key] > 0 for key in ("pid", "hwnd"))
            and isinstance(args, list) and len(args) == 6 and PureWindowsPath(args[0]).name == "pianino-neon.exe"
            and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
            and all(attempt.get(key) == owner[key] for key in ("label", "pid", "args"))
            and attempt.get("ci_bank_fixture") == CI_BANK_FIXTURE
            and report.get("process_exits") == [dict(label=PROCESS, pid=owner["pid"], code=0)], "L07 ordinary owned launch/exit")
    for stream in ("stdout", "stderr"):
        name = PROCESS + "-" + stream + ".log"
        require(attempt.get(stream) == name and (root / name).is_file() and (root / name).stat().st_size <= 4*1024*1024,
                "L07 bounded startup log")
    commands = report["commands"]
    command_contract(commands)
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    require(len(replies) == len(commands) + 1 and report.get("client_exit") == 0
            and replies[0] == report.get("client") == dict(ready=True, apartment="MTA", api="System.Windows.Automation"),
            "L07 actual UIA transcript")
    snapshots, kept, labels, bound = {}, {}, set(), False
    for ordinal, (row, reply, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        label, request = row["label"], row["request"]
        require(row.get("ordinal") == ordinal and label not in labels and row.get("response_bytes") == len(line)
                and row.get("response_sha256") == digest(line), "L07 exact transcript ordinal/bytes")
        labels.add(label)
        op, result = request["op"], reply.get("result")
        if op == "snapshot" and reply.get("ok") is False:
            stale_refusal(reply)
            continue
        if op == "retained-invoke":
            require(bound and request["key"] in kept, "L07 stale command has no real captured pattern")
            stale_refusal(reply)
            continue
        require(reply.get("ok") is True, "L07 native action failed")
        if op == "bind":
            require(not bound and request["pid"] == result.get("process_id") == owner["pid"]
                    and request["hwnd"] == result.get("native_window_handle") == owner["hwnd"]
                    and result.get("automation_id") == "pianino.studio", "L07 root owner binding")
            bound = True
        elif op == "snapshot":
            require(bound, "L07 unbound snapshot")
            snapshots[ordinal] = tree(result, owner["pid"])
            owned_surface(snapshots[ordinal], owner)
        elif op == "keep":
            require(bound and result.get("automation_id") == request["id"] and result.get("process_id") == owner["pid"]
                    and result.get("retained_invoke") is True and result.get("enabled") is True
                    and result.get("offscreen") is False and 10000 in result.get("patterns", []), "L07 actual retained InvokePattern")
            require(result.get("runtime_id") == snapshots[max(snapshots)][request["id"]]["runtime_id"],
                    "L07 retained provider replaced before capture")
            kept[request["key"]] = result
        else:
            require(bound and result is True, "L07 native action result")
    by_step = observation_order(report["observations"], commands)
    for step, row in by_step.items():
        ordinal = row["command"]
        require(ordinal in snapshots and row.get("process") == PROCESS and row.get("pid") == owner["pid"]
                and row.get("hwnd") == owner["hwnd"] and row.get("kind") == "studio" and row.get("size") == [880, 520],
                "L07 observation owner/size")
        require(set(row.get("values", {})) == {str(key) for key in SOURCE_METRICS}
                and all(type(value) is int for value in row["values"].values())
                and set(row.get("legacy_metrics", {})) == {str(key) for key in METRICS}
                and all(type(value) is int for value in row["legacy_metrics"].values())
                and set(row.get("document_metrics", {})) == {"18", "19"}
                and all(type(value) is int for value in row["document_metrics"].values())
                and re.fullmatch(r"[0-9a-f]{64}", row.get("project_sha256", "")), "L07 exact metric/source inventory")
        require(row["legacy_metrics"] == {str(key): value for key, value in state_metrics(step).items()},
                "L07 actual pane/plan/result/queue metrics: " + step)
        nodes = snapshots[ordinal]
        geometry(nodes, row["size"])
        source_state(by_step["home"], row)
        if step in STATES:
            legacy_surface(nodes, step)
        else:
            require(not any(name.startswith(PREFIX) for name in nodes), "L07 pane remained after Back")
            button(nodes, {"home": "home.music", "library": "library.action.arrange",
                           "actions": "library.action.preserved", "library-returned": "library.action.preserved"}[step])
    require(report.get("stage_boundaries") == [dict(stage="initial", command=0)]
            + [dict(stage=stage, command=by_step[STAGE_STEPS[stage]]["command"]) for stage in STAGES[1:]],
            "L07 retained state is detached from its actual command boundary")
    captures = report.get("captures", [])
    require([row.get("file") for row in captures] == list(CAPTURES), "L07 actual capture inventory")
    for row in captures:
        step = CAPTURES[row["file"]]
        require(row.get("step") == step and row.get("command") == by_step[step]["command"]
                and row.get("process") == PROCESS and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"]
                and row.get("capture_hwnd") == owner["hwnd"] and row.get("kind") == "studio"
                and row.get("width") == 880 and row.get("height") == 520 and row.get("dpi") == 96,
                "L07 capture detached from actual owned pane")
        capture_pixels(checked(root, row), row)
    return dict(schema=SCHEMA, passed=True, commit=commit, tree=report["tree"], synthetic_legacy_fixture=True,
        real_migration_commands=6, retained_stage_files=retained_count, tabs_rows_marks_and_plan_accessible=True,
        cancelled_plans_preserve_bytes_and_timestamps=True, stale_prepare_and_confirm_refused=True,
        restored_native_ids=[2], explicit_inactive_queue=[2, 1], preserved_archive_unchanged=True,
        captures=3, clean_exits=1, transport_started=False, user_profile_modified=False,
        native_manual_narrator=False, full_tz_accepted=False)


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
