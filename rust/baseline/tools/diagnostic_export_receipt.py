#!/usr/bin/env python3
"""Independent bounded ZIP, native-control and UIA readback; executes no PE.

Only synthetic recorded queue states are covered. No inference, music quality,
physical devices, user library, or complete production acceptance is claimed.
"""
import argparse
from collections import Counter
import io
import json
from pathlib import Path
import re
import struct
import zipfile

from accessibility_receipt import parse_json, require
from appearance_receipt import ROOT, digest, sources as shared_sources
from browser_receipt import png_pixels
from diagnostic_resource_receipt import verify_resources, self_test as resource_self_test

SCHEMA = "pianino.diagnostic-export.native.v1"
SUBDIR = "diagnostic-export"
CLASS, CI, SIZE = "Pianino.Neon.Diagnostics", 0x8185, (760, 560)
IDS = tuple(range(101, 125)) + (201, 202, 203, 204, 205)
UIA_REQUIRED = (111, 112, 113, 114, 115, 117, 118, 119, 120, 121, 122, 123, 124)
BASE = {"report.txt", "system.txt", "queue.txt", "runtime.txt", "p09.txt", "storage.txt"}
FLAGS = ("network", "inference", "physical_input", "physical_sound", "physical_game",
         "user_playlist", "production_acceptance", "profile_activated", "musical_acceptance")
STAGES = (("empty", 0), ("reviewed_plain", 2), ("selection_changed", 0),
          ("reviewed_recognition", 2), ("stale_refused", 6),
          ("reviewed_fresh", 2), ("exported", 5), ("corrupt_refused", 6))
PHASES = ("preparation-incomplete", "queued", "running-or-interrupted", "cancel-requested",
          "ready", "no-notes", "failed", "cancelled", "interrupted", "timed-out")
IDENTITY = "88" * 16


def sources():
    return tuple(dict.fromkeys((*shared_sources(),
        "rust/crates/neon/src/diagnostics.rs",
        "rust/crates/neon/src/diagnostics_resources.rs",
        "rust/baseline/tools/diagnostic_resource_receipt.py",
        "rust/crates/neon/src/win.rs",
        "rust/crates/neon/src/win/diagnostic_export.rs",
        "rust/baseline/tools/recognition_window.py",
        "rust/baseline/tools/diagnostic_search.py",
        "rust/baseline/tools/diagnostic_export_window.py",
        "rust/baseline/tools/diagnostic_export_receipt.py",
        ".github/workflows/pianino-diagnostic-export-focused.yml")))


def row(name, raw):
    return dict(file=name, bytes=len(raw), sha256=digest(raw))


def checked(root, value, limit=32 * 1024 * 1024 + 4096):
    name = value.get("file", "")
    require(isinstance(name, str) and name and len(name) <= 256 and "\\" not in name
            and ":" not in name and all(p not in ("", ".", "..") for p in name.split("/")),
            "diagnostics retained relative path")
    path = Path(root) / name
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= limit,
            "diagnostics retained file absent/large")
    for part in path.parents:
        require(not part.is_symlink(), "diagnostics linked parent")
        if part == Path(root): break
    raw = path.read_bytes()
    require(row(name, raw) == value, "diagnostics retained bytes differ")
    return raw


def inventory(folder):
    root = Path(folder)
    require(root.is_dir() and not root.is_symlink(), "diagnostics fixture root")
    result = {}
    for path in sorted(root.rglob("*")):
        require(len(result) < 2048 and not path.is_symlink(), "diagnostics fixture entry bound/link")
        if path.is_file():
            require(path.stat().st_size <= 1024 * 1024, "diagnostics synthetic fixture file bound")
            raw = path.read_bytes()
            result[path.relative_to(root).as_posix()] = dict(bytes=len(raw), sha256=digest(raw))
    return result


def queue_summary(raw, cancelled):
    require(isinstance(raw, bytes) and 0 < len(raw) <= 8192 and raw.endswith(b"\n"), "recognition report bound")
    lines = raw.decode("utf-8").splitlines()
    require(lines.pop(0) == "PIANINO-NATIVE-RECOGNITION-DIAGNOSTICS-1", "recognition report version")
    values = {}
    for line in lines:
        key, separator, value = line.partition("=")
        require(separator and key not in values, "recognition duplicate/invalid field")
        values[key] = value
    expected = dict(origin="native-recognition-queue", status="recorded-summary-only", engine="basic-pitch",
        startup="manual", **{"live-worker": "not-observed", "readiness": "not-authorized",
        "input-integrity": "not-inspected", "result-integrity": "not-inspected",
        "checkpoint-integrity": "not-inspected", "private-identifiers": "excluded", "payloads": "excluded",
        "jobs": "1", "jobs.preparation-incomplete": "0", "attempts": str(cancelled + 1), "current-attempts": "1",
        "pending-publications": "0", "unpublished-audio-stages": "0", "inputs.missing": "0",
        "inputs.size-mismatch": "0", "results.missing": "0", "results.size-mismatch": "0",
        "unknown-root-entries-excluded": "0", "writes": "none", "network": "none", "activation": "none"})
    for phase in PHASES:
        expected["recorded." + phase] = str(cancelled if phase == "cancelled" else int(phase == "queued"))
        expected["current." + phase] = str(int(phase == "queued"))
    require(values == expected, "recognition recorded transitions/readiness/privacy differ")


def archive_bytes(raw, marker, selected, cancelled=0):
    require(0 < len(raw) <= 32 * 1024 * 1024 + 4096 and len(marker) <= 4096,
            "diagnostics archive bound")
    exact_marker = f"PIANINO-DIAGNOSTIC-EXPORT-1\narchive.bytes={len(raw)}\narchive.sha256={digest(raw)}\nnetwork=none\n".encode()
    require(marker == exact_marker, "diagnostics publication marker/archive mismatch")
    expected = BASE | ({"recognition.txt"} if selected else set())
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        entries = archive.infolist()
        require(len(entries) == len(expected) and {i.filename for i in entries} == expected,
                "diagnostics exact ZIP inventory")
        require(all(i.file_size <= (8192 if i.filename in ("p09.txt", "recognition.txt") else 32 * 1024 * 1024)
                    and not i.flag_bits & 1 and not i.is_dir() for i in entries)
                and sum(i.file_size for i in entries) <= 32 * 1024 * 1024, "diagnostics ZIP expansion bound")
        files = {i.filename: archive.read(i) for i in entries}
    report = b"PIANINO-DIAGNOSTIC-REPORT-1\nscope=redacted-local-only\nprivate-attachments=excluded\nnetwork=none\n"
    report += b"".join(f"file={name};{len(data)};{digest(data)}\n".encode()
                       for name, data in sorted(files.items()) if name != "report.txt")
    require(files["report.txt"] == report, "diagnostics exact member checksums")
    for data in files.values():
        require(b"PN_PRIVATE" not in data and IDENTITY.encode() not in data and b"private.invalid" not in data,
                "diagnostics private fixture escaped")
    require(b"recognition-queue-state=not-inspected\n" in files["queue.txt"], "music queue improperly implies recognition inspection")
    if selected: queue_summary(files["recognition.txt"], cancelled)
    return files


def panel(value, stage, pid, owner):
    require(value.get("pid") == pid and value.get("owner_hwnd") == owner and value.get("owner_enabled") is False
            and value.get("class") == CLASS and value.get("client") == list(SIZE) and value.get("dpi") == 96
            and value.get("ids") == sorted(IDS) and value.get("stage") == stage
            and value.get("pending") == 0, "diagnostics observed owned native panel")
    controls = value.get("controls", {})
    require(set(controls) == set(map(str, IDS)), "diagnostics native control set")
    rectangles = []
    for key, control in controls.items():
        require(control.get("pid") == pid and type(control.get("hwnd")) is int and control["hwnd"] > 0
                and control.get("visible") is True and type(control.get("enabled")) is bool,
                "diagnostics native child ownership")
        x, y, r, b = control.get("rect", (0, 0, 0, 0))
        require(0 <= x < r <= SIZE[0] and 0 <= y < b <= SIZE[1], "diagnostics child outside client")
        for a, c, d, e in rectangles:
            require(max(x, a) >= min(r, d) or max(y, c) >= min(b, e), "diagnostics overlapping controls")
        rectangles.append((x, y, r, b))
        require(isinstance(control.get("text"), str) and len(control["text"]) <= 32768,
                "diagnostics control text bound")
    require(controls["112"]["enabled"] is (stage == 2) and controls["113"]["enabled"] is False
            and controls["111"]["enabled"] is True, "diagnostics review/export action authorization")
    require(controls["115"].get("read_only") is True and len(controls["115"]["text"]) <= 4096,
            "diagnostics bounded read-only report")


def accessible_panel(result, controls, pid):
    require(isinstance(result, dict) and result.get("process_id") == pid,
            "diagnostics real UIA snapshot process differs")
    nodes = result.get("nodes", [])
    require(isinstance(nodes, list) and 1 <= len(nodes) <= 512
            and all(isinstance(node, dict) for node in nodes), "diagnostics real UIA child inventory absent/large")
    for ident in UIA_REQUIRED:
        found = [n for n in nodes if n.get("automation_id") == str(ident)]
        require(len(found) == 1 and found[0].get("process_id") == pid
                and found[0].get("enabled") is controls[str(ident)]["enabled"], "diagnostics real UIA/native state differs")
        if ident == 115:
            node = found[0]
            normalize = lambda text: text.replace("\r\n", "\n").replace("\r", "\n")
            require(node.get("control_type") == 50030 and node.get("framework") == "Win32"
                    and isinstance(node.get("patterns"), list) and 10014 in node["patterns"]
                    and node.get("document_complete") is True
                    and node.get("document_readonly") is True and isinstance(node.get("document_text"), str)
                    and len(node["document_text"]) <= 4096
                    and normalize(node["document_text"]) == normalize(controls["115"]["text"]),
                    "diagnostics complete accessible report differs")


def verify_manual_status(raw, status, commit, *, typed=False):
    v2 = raw[:8] == b"PNDIAG02"
    size, payload = (96, 64) if v2 else (70, 38)
    require(len(raw) >= 73 + 5 * size and (len(raw)-73) % size == 0
            and raw[:8] in (b"PNDIAG01", b"PNDIAG02") and raw[8:28].hex() == commit
            and digest(raw[:41]) == raw[41:73].hex(), "diagnostics journal header/complete records")
    require(not typed or v2, "route-aware native journal missing")
    kinds, marks = [], []
    active, previous = False, 0
    expected_routes = (1 << 17) | (1 << 47)
    for seq, start in enumerate(range(73, len(raw), size), 1):
        entry = raw[start:start+size]
        require(struct.unpack_from("<Q", entry)[0] == seq
                and digest(entry[:payload]) == entry[payload:].hex(), "diagnostics journal sequence or hash")
        kind = entry[16]
        kinds.append(kind)
        if v2:
            elapsed = struct.unpack_from("<Q", entry, 38)[0]
            routes = int.from_bytes(entry[46:62], "little")
            result, comment = entry[62:64]
            require(elapsed >= previous and result <= 4 and comment <= 1, "typed journal clock/result")
            previous = elapsed
            if kind == 8:
                require(not active and routes == expected_routes and result == comment == 0, "manual route start")
                active = True
            else:
                require(routes == (expected_routes if active else 0), "manual route scope changed")
                if kind == 9:
                    require(active, "manual stop without start")
                    active = False
                if kind == 7:
                    require(active and result in (1, 2, 3, 4), "unscoped finding")
                    marks.append((seq, result, comment))
                else:
                    require(result == comment == 0, "unexpected result payload")
    require(kinds[0] == 1 and kinds[-1] == 3 and 6 not in kinds
            and not active, "diagnostics terminal/lost events")
    require([k for k in kinds if k in (7, 8, 9)] == ([8, 7, 7, 7, 7, 9] if typed else [8, 7, 9]),
            "diagnostics actual start/findings/stop order")
    if typed:
        require([(result, comment) for _, result, comment in marks] == [(1,1),(2,0),(3,0),(4,0)],
                "manual finding or private-comment identity")
        require(b"PN_PRIVATE_MANUAL_COMMENT" not in raw, "private note leaked into exportable journal")
    def elapsed(key, label):
        value = status.get(key, "")
        match = re.fullmatch(re.escape(label) + r"\r?\n(\d+):(\d{2}):(\d{2}) · (\d+) Б", value)
        require(match and 73 <= int(match[4]) <= len(raw), "diagnostics journal status label")
        return int(match[1])*3600 + int(match[2])*60 + int(match[3])
    require(elapsed("before", "Ручная запись не идёт") == 0
            and elapsed("active", "Ручная запись идёт") >= 1
            and elapsed("after", "Ручная запись не идёт") >= 1, "diagnostics monotonic duration")
    return marks


def verify(path, exe, worker, bank, commit):
    root = Path(path)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("passed") is True and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit) and report.get("cleanup_errors") == []
            and all(report.get(key) is False for key in FLAGS), "diagnostics proof scope/status")
    for key, file in (("exe", exe), ("worker", worker), ("bank", bank)):
        require(report.get(key + "_sha256") == digest(Path(file).read_bytes()), "diagnostics exact binary/bank: " + key)
    require(report.get("source_files") == [row(name, (ROOT / name).read_bytes()) for name in sources()],
            "diagnostics exact source closure")
    process = report.get("process", {})
    pid, owner = process.get("pid"), process.get("hwnd")
    require(type(pid) is int and pid > 0 and type(owner) is int and owner > 0
            and process.get("image_sha256") == report["exe_sha256"] and process.get("ci") is True
            and report.get("process_exit") == 0 and report.get("owner_reenabled") is True,
            "diagnostics owned process and clean lifetime")
    replies_raw = checked(root, report["transcript"], 4 * 1024 * 1024).splitlines(keepends=True)
    replies = [parse_json(raw) for raw in replies_raw]
    commands = report.get("commands", [])
    require(25 <= len(commands) <= 128 and len(replies) == len(commands) + 1
            and replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and report.get("client_exit") == 0, "diagnostics real UIA transcript")
    operations = []
    for index, command in enumerate(commands, 1):
        require(command.get("ordinal") == index and command.get("response_bytes") == len(replies_raw[index])
                and command.get("response_sha256") == digest(replies_raw[index])
                and replies[index].get("ok") is True, "diagnostics exact UIA responses")
        request = command.get("request", {})
        operations.append((command.get("label"), request.get("op"), request.get("id")))
        require(request.get("op") in ("bind", "bind-native-settings", "snapshot", "invoke", "set-value", "toggle", "quit"),
                "diagnostics unsupported UIA action")
    for action in (("home_controls", "invoke", "home.controls"), ("search", "invoke", "controls.find"),
                   ("query", "set-value", "controls.find"), ("open", "invoke", "controls.open-diagnostics"),
                   ("include_recognition", "toggle", "103"), ("export", "invoke", "112"),
                   ("manual_routes", "set-value", "120"), ("manual_note", "set-value", "121"),
                   ("manual_start", "invoke", "118"), ("manual_mark", "invoke", "117"),
                   ("manual_pass", "invoke", "122"), ("manual_blocked", "invoke", "123"),
                   ("manual_unverified", "invoke", "124"),
                   ("manual_stop", "invoke", "119"), ("close", "invoke", "114")):
        require(action in operations, "diagnostics ordinary user route missing: " + str(action))
    journal = checked(root, report.get("journal", {}))
    marks = verify_manual_status(journal, report.get("journal_status", {}), commit, typed=True)
    resource_lines, resource_count = verify_resources(checked(root, report.get("resource", {}), 1024 * 1024), journal)
    note = checked(root, report.get("local_comment", {}), 512 * 1024).decode("utf-8")
    require(note == f"event={marks[0][0]};routes=T18,T43.05;result=reported-failure\nPN_PRIVATE_MANUAL_COMMENT\n\n",
            "explicit private sidecar differs")
    query = next(command for command in commands if command["label"] == "query")
    require(query["request"].get("text") == "диагностика отчёт", "diagnostics search query")
    observed = report.get("observations", [])
    require([(v.get("step"), v.get("stage")) for v in observed] == list(STAGES), "diagnostics complete native sequence")
    previous = 0
    for value, (step, stage) in zip(observed, STAGES):
        panel(value, stage, pid, owner)
        command = value.get("command")
        require(type(command) is int and previous < command <= len(commands)
                and commands[command - 1]["request"] == dict(op="snapshot")
                and commands[command - 1]["label"] == step + "_snapshot", "diagnostics native UIA snapshot boundary")
        previous = command
        accessible_panel(replies[command]["result"], value["controls"], pid)
        require(value.get("frame") == value.get("audition") == 0, "diagnostics started playback")
        preview = value["controls"]["115"]["text"]
        require("PN_PRIVATE" not in preview and not re.search(r"[0-9a-f]{64}", preview), "diagnostics preview leaked private/raw identity")
    require(report.get("stale_created") is False and report.get("profile_before") == report.get("profile_after")
            == inventory(root / "source-profile") and report.get("queue_before_export") == report.get("queue_after_export")
            == inventory(root / "source-recognition"), "diagnostics read-only sources or stale authorization")
    for name, selected, cancelled in (("cli-plain", False, 0), ("cli-selected", True, 1), ("ui-export", True, 2), ("manual-export", False, 0)):
        saved = report.get("archives", {}).get(name, {})
        files = archive_bytes(checked(root, saved.get("archive", {})), checked(root, saved.get("marker", {})), selected, cancelled)
        if name == "manual-export":
            runtime = files["runtime.txt"].decode("utf-8")
            require([line for line in runtime.splitlines() if line.startswith("resource.") and not line.startswith("resource.unmatched=")] == resource_lines,
                    "exported resource counters differ from independent raw readback")
            for route in ("T18", "T43.05"):
                require(f"manual.route={route};reported-failure=1;reported-pass=1;reported-blocked=1;reported-unverified=1" in runtime,
                        "exported typed route summary differs")
            require("comment=local-only" in runtime and "manual.results=user-reported-not-independent-acceptance" in runtime,
                    "export confused user findings with independent acceptance")
        for raw in files.values():
            for path_value in report.get("private_paths", []):
                require(path_value.encode("utf-8") not in raw, "diagnostics private source path exported")
    cli = report.get("cli_runs", [])
    require([c.get("label") for c in cli] == ["init", "add", "cancel", "retry", "plain_plan", "plain_export", "plain_check",
        "selected_plan", "stale", "nested", "selected_export", "selected_check", "second_cancel", "second_retry",
        "manual_plan", "manual_export", "manual_check"], "diagnostics actual CLI case order")
    for command in cli:
        require(command.get("exit_code") == (3 if command["label"] in ("stale", "nested") else 0)
                and 0 <= command.get("duration_ms", -1) < 20000, "diagnostics CLI result/bound")
        checked(root, command["stdout"], 128 * 1024)
        checked(root, command["stderr"], 256 * 1024)
    captures = report.get("captures", [])
    require([c.get("step") for c in captures] == ["reviewed_recognition", "exported"], "diagnostics native captures")
    for capture in captures:
        width, height, rgb = png_pixels(checked(root, capture["image"], 4 * 1024 * 1024), SIZE)
        require((width, height) == SIZE and len(Counter(zip(rgb[::3], rgb[1::3], rgb[2::3]))) >= 8,
                "diagnostics blank/wrong-sized actual frame")
    return dict(schema=SCHEMA, passed=True, native_observations=len(observed), cli_cases=len(cli),
                independent_zip_readbacks=4, recognition_attempts=3, manual_status_verified=True, manual_route_findings=4, resource_samples=resource_count, production_acceptance=False)


def self_test():
    resource_controls = resource_self_test()
    commit = "ab" * 20
    h = b"PNDIAG01" + bytes.fromhex(commit) + bytes(13)
    test_raw = h + bytes.fromhex(digest(h))
    for seq, kind in enumerate((1, 8, 7, 9, 3), 1):
        rec = struct.pack("<QQB", seq, 0, kind) + bytes(21)
        test_raw += rec + bytes.fromhex(digest(rec))
    st = {"before": "Ручная запись не идёт\r\n00:00:00 · 73 Б",
          "active": "Ручная запись идёт\r\n00:00:01 · 213 Б",
          "after": "Ручная запись не идёт\r\n00:00:01 · 213 Б"}
    verify_manual_status(test_raw, st, commit)
    for wrong, state in ((test_raw[:-1], st), (test_raw, {**st, "active": st["before"]})):
        try:
            verify_manual_status(wrong, state, commit)
        except ValueError:
            pass
        else:
            raise AssertionError("diagnostics accepted incomplete journal or status")
    # Reader checks are independent of Rust encoding, not a synthetic native receipt.
    values = {name: b"status=missing\n" for name in BASE if name != "report.txt"}
    values["queue.txt"] += b"recognition-queue-state=not-inspected\n"
    def build(files):
        files = dict(files)
        files["report.txt"] = b"PIANINO-DIAGNOSTIC-REPORT-1\nscope=redacted-local-only\nprivate-attachments=excluded\nnetwork=none\n" + b"".join(
            f"file={n};{len(v)};{digest(v)}\n".encode() for n, v in sorted(files.items()) if n != "report.txt")
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as z:
            for n, v in sorted(files.items()): z.writestr(n, v)
        raw = buf.getvalue()
        marker = f"PIANINO-DIAGNOSTIC-EXPORT-1\narchive.bytes={len(raw)}\narchive.sha256={digest(raw)}\nnetwork=none\n".encode()
        return raw, marker
    raw, marker = build(values)
    archive_bytes(raw, marker, False)
    cases = [lambda: archive_bytes(raw, marker + b"extra", False),
             lambda: archive_bytes(raw[:-1], marker, False),
             lambda: archive_bytes(raw, marker, True),
             lambda: archive_bytes(*build({**values, "../escape": b"private"}), False),
             lambda: archive_bytes(*build({**values, "system.txt": b"PN_PRIVATE_TOKEN"}), False),
             lambda: queue_summary(b"PIANINO-NATIVE-RECOGNITION-DIAGNOSTICS-1\nreadiness=ready\n", 0)]
    for case in cases:
        try: case()
        except (ValueError, zipfile.BadZipFile): pass
        else: raise ValueError("diagnostics negative reader control accepted")
    # These are parser controls, not replacement evidence for native UIA.
    # Include every required PNDIAG02 control in the parser fixture. Keep
    # the document last for the existing exact document mutations below.
    fixture_ids = tuple(i for i in UIA_REQUIRED if i != 115) + (115,)
    controls = {str(i): dict(enabled=i != 113) for i in fixture_ids}
    controls["115"]["text"] = "Проверяемая сводка\r\n"
    snapshot = dict(process_id=7, nodes=[dict(automation_id=str(i), process_id=7, enabled=i != 113)
                                       for i in fixture_ids])
    snapshot["nodes"][-1].update(control_type=50030, framework="Win32", patterns=[10004, 10014],
        document_readonly=True, document_text="Проверяемая сводка\n", document_complete=True)
    accessible_panel(snapshot, controls, 7)
    altered = []
    for mutate in (
        lambda s: s.update(nodes=[]),
        lambda s: s.update(process_id=8),
        lambda s: s["nodes"].pop(),
        lambda s: s["nodes"].append(dict(s["nodes"][0])),
        lambda s: s.update(nodes=[n for n in s["nodes"] if n["automation_id"] != "117"]),
        lambda s: next(n for n in s["nodes"] if n["automation_id"] == "124").update(enabled=False),
        lambda s: s["nodes"][0].update(process_id=8),
        lambda s: s["nodes"][1].update(enabled=False),
        lambda s: s["nodes"][1].update(enabled=1),
        lambda s: s["nodes"][-1].update(document_readonly=False),
        lambda s: s["nodes"][-1].update(document_readonly=None),
        lambda s: s["nodes"][-1].update(document_readonly=1),
        lambda s: s["nodes"][-1].update(document_text="Несовпадающий отчёт\n"),
        lambda s: s["nodes"][-1].pop("document_text"),
        lambda s: s["nodes"][-1].update(document_text="Проверяемая"),
        lambda s: s["nodes"][-1].update(document_complete=False),
        lambda s: s["nodes"][-1].update(document_text="Проверяемая сводка\n\n"),
        lambda s: s["nodes"][-1].update(patterns=[10004, 10002]),
        lambda s: s["nodes"][-1].update(framework="Synthetic"),
        lambda s: s["nodes"][-1].update(document_text="x"*4097),
        lambda s: s.update(nodes=[None]),
        lambda s: s.update(nodes=s["nodes"] * 103),
    ):
        value = json.loads(json.dumps(snapshot))
        mutate(value)
        altered.append(value)
    for value in altered:
        try: accessible_panel(value, controls, 7)
        except ValueError: pass
        else: raise ValueError("diagnostics altered UIA child control accepted")
    return dict(reader_controls=len(cases) + len(altered), archive_controls=len(cases),
                uia_controls=len(altered), resource_controls=resource_controls, passed=True, native_execution=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    for name in ("path", "exe", "worker", "bank", "commit"): parser.add_argument(name, nargs="?")
    args = parser.parse_args()
    value = self_test() if args.self_test else verify(args.path, args.exe, args.worker, args.bank, args.commit)
    print(json.dumps(value, sort_keys=True))
