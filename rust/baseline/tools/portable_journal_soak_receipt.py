"""Read actual journal-on Portable soak bytes without executing Windows code.

The 60-second route is a smoke check. Only the separate 21000-second profile
proves the continuous hosted software interval; neither accepts all of T24.
"""
import argparse
import base64
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import subprocess
import zipfile

from accessibility_receipt import parse_json, require
from browser_receipt import png_pixels
from diagnostic_export_receipt import archive_bytes, checked, row
from diagnostic_resource_receipt import (HEADER as RESOURCE_HEADER, PAYLOAD as RESOURCE_PAYLOAD,
    RECORD as RESOURCE_RECORD, verify_resources)
from portable_soak_receipt import (GITHUB_LONG_SECONDS, inspect_samples,
    inventory, zip_binding)
from portable_zip_receipt import fixture_bytes, portable_input, win_path

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.portable.journal-soak.native.v1"
READBACK = "pianino.portable.journal-soak.readback.v1"
PACKAGE = "Pianino_Studio_3.18.7_R2_Portable.zip"
REPO = "joker1228550/Pianino-Autoplay"
ROUTES = 1 << 23  # T24; no user-reported Pass is manufactured.
MODES = (60, GITHUB_LONG_SECONDS)
LIMITATIONS = dict(import_cancellations_100=False, device_cycles=False,
    physical_audio=False, physical_game=False, clean_windows_install=False,
    narrator_manual=False, full_T24_accepted=False, production_acceptance=False)
SOURCE_FILES = tuple("rust/baseline/tools/" + name for name in (
    "portable_journal_soak.py", "portable_journal_soak_receipt.py",
    "test_portable_journal_soak_receipt.py", "portable_mixed_soak.py", "portable_soak_receipt.py",
    "portable_zip_receipt.py", "text_scale_receipt.py", "desktop_settings_window.py",
    "browser_window.py", "browser_receipt.py", "accessibility_window.py", "accessibility_receipt.py",
    "accessibility_client.ps1", "accessibility_client.cs", "recognition_window.py",
    "diagnostic_export_window.py", "diagnostic_export_receipt.py", "diagnostic_resource_receipt.py")) + (
    ".github/scripts/portable_journal_retained.js", ".github/scripts/rust_candidate_receipt.py",
    ".github/workflows/pianino-portable-journal-soak.yml", ".github/workflows/pianino-portable-soak.yml",
    ".github/workflows/pianino-c9.yml",
    "Release3187Package/rust_contract.py", "rust/crates/neon/src/diagnostics.rs",
    "rust/crates/neon/src/diagnostics_resources.rs", "rust/crates/neon/src/win/diagnostic_export.rs",
    "rust/crates/neon/src/shortcuts.rs", "rust/crates/neon/src/canvas/shortcuts.rs",
    "rust/crates/neon/src/win/shortcuts.rs", "rust/crates/neon/src/win/shortcuts/navigation.rs",
    "rust/crates/neon/src/win/accessibility/scene.rs")


def digest(raw):
    return sha256(raw).hexdigest()


def write_report(path, value):
    """Create a readback without replacing an earlier observation."""
    # Native Windows and detached Linux reports are compared byte for byte.
    with Path(path).open("x", encoding="utf-8", newline="\n") as out:
        json.dump(value, out, indent=2, allow_nan=False); out.write("\n")


def identity(value, size):
    require(type(value) is str and re.fullmatch("[0-9a-f]{%d}" % size, value)
            and value != "0" * size, "missing exact source/archive identity")


def profile(seconds, product, controller):
    require(type(seconds) is int and seconds in MODES, "journal soak profile must be 60 or 21000 seconds")
    identity(product, 40); identity(controller, 40)
    require(seconds != 60 or product == controller, "same-run smoke needs the actual current product")
    return "native-smoke-60s" if seconds == 60 else "github-hosted-journal-5h50"


def source_binding(commit):
    identity(commit, 40)
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT).decode().strip() == commit,
            "journal controller checkout differs")
    stream = subprocess.check_output(["git", "cat-file", "--batch"], cwd=ROOT, timeout=30,
        input="".join(commit + ":" + name + "\n" for name in SOURCE_FILES).encode())
    at, records = 0, []
    for name in SOURCE_FILES:
        end = stream.index(b"\n", at)
        fields = stream[at:end].split()
        require(len(fields) == 3 and fields[1] == b"blob", "missing committed controller source: " + name)
        size, at = int(fields[2]), end + 1
        raw = stream[at:at + size]; at += size + 1
        require(raw == (ROOT / name).read_bytes(), "uncommitted journal controller source: " + name)
        records.append(row(name, raw))
    require(at == len(stream), "controller source framing")
    tree = subprocess.check_output(["git", "rev-parse", commit + "^{tree}"], cwd=ROOT).decode().strip()
    return dict(commit=commit, tree=tree, files=records)


def producer(value, product, controller, expected_sha):
    """Validate the bounded API record created by the retained-only downloader."""
    identity(product, 40); identity(controller, 40); identity(expected_sha, 64)
    require(type(value) is dict and set(value) == {"schema", "repository", "controller_commit", "inputs", "run", "jobs", "artifact"}
            and value["schema"] == "pianino.journal-soak.producer.v1" and value["repository"] == REPO
            and value["controller_commit"] == controller, "retained producer/controller identity")
    pin = value["inputs"]
    require(type(pin) is dict and set(pin) == {"producer_run", "producer_attempt", "artifact_id", "source_commit", "portable_sha256"}
            and pin["source_commit"] == product and pin["portable_sha256"] == expected_sha,
            "retained input pins differ")
    for name, limit in (("producer_run", 1 << 53), ("artifact_id", 1 << 53), ("producer_attempt", 1000)):
        require(type(pin[name]) is int and 0 < pin[name] < limit, "retained positive numeric pin")
    run = value["run"]
    require(type(run) is dict and type(run.get("id")) is int and type(run.get("run_attempt")) is int
            and run.get("id") == pin["producer_run"] and run.get("run_attempt") == pin["producer_attempt"]
            and run.get("head_sha") == product and run.get("path") == ".github/workflows/pianino-c9.yml"
            and run.get("repository") == run.get("head_repository") == REPO
            and run.get("status") == "completed", "wrong retained C12 producer run")
    identity(run.get("tree_id"), 40)
    jobs = value["jobs"]
    require(type(jobs) is list and 3 <= len(jobs) <= 100
            and all(type(j) is dict and type(j.get("id")) is int and 0 < j["id"] < 1 << 53
                    and type(j.get("name")) is str and j.get("status") == "completed" for j in jobs)
            and len({j.get("id") for j in jobs}) == len(jobs), "retained producer job inventory")
    for name in ("native-build", "native-portable", "portable-readback"):
        matches = [j for j in jobs if j.get("name") == name]
        require(len(matches) == 1 and matches[0].get("status") == "completed"
                and matches[0].get("conclusion") == "success", "published candidate gate is not successful: " + name)
    artifact = value["artifact"]
    require(type(artifact) is dict and type(artifact.get("id")) is int
            and artifact.get("id") == pin["artifact_id"] and artifact.get("name") ==
            f"pianino-c9-portable-{product}-{pin['producer_run']}-{pin['producer_attempt']}"
            and artifact.get("expired") is False and artifact.get("workflow_run") == dict(id=pin["producer_run"], head_sha=product)
            and type(artifact.get("size_in_bytes")) is int and 0 < artifact["size_in_bytes"] <= 1 << 30
            and re.fullmatch("sha256:[0-9a-f]{64}", artifact.get("digest", "")), "retained artifact identity")
    return value


def admit(folder, product, controller, expected_sha):
    """Extract only the exact already-checked Portable from its retained artifact."""
    folder = Path(folder)
    metadata = producer(parse_json((folder / "producer-api.json").read_bytes()), product, controller, expected_sha)
    outer = folder / "producer-artifact.zip"
    require(outer.is_file() and not outer.is_symlink() and outer.stat().st_size == metadata["artifact"]["size_in_bytes"],
            "retained producer artifact byte count")
    hasher = sha256()
    with outer.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""): hasher.update(block)
    require("sha256:" + hasher.hexdigest() == metadata["artifact"]["digest"], "retained producer artifact digest")
    wanted = {PACKAGE: 256 << 20, "package.json": 128 << 10,
              "source-binding.json": 1 << 20, "result-native.json": 1 << 20}
    with zipfile.ZipFile(outer) as archive:
        entries = archive.infolist()
        require(len(entries) <= 8192 and len({entry.filename for entry in entries}) == len(entries), "artifact duplicate/entry bound")
        files = {}
        for name, bound in wanted.items():
            found = [entry for entry in entries if entry.filename == name]
            require(len(found) == 1 and not found[0].is_dir() and not found[0].flag_bits & 1
                    and 0 < found[0].file_size <= bound, "retained artifact member absent/large: " + name)
            files[name] = archive.read(found[0])
    require(digest(files[PACKAGE]) == expected_sha, "retained inner Portable changed")
    package, source, native = (parse_json(files[name]) for name in ("package.json", "source-binding.json", "result-native.json"))
    require(package.get("schema") == "pianino.unified-r2.package.v1" and package.get("source_commit") == product
            and package.get("portable_sha256") == expected_sha and package.get("full_m0_verified") is False
            and source.get("schema") == "pianino.unified-r2.source.v1" and source.get("design_revision") == "unified-r2"
            and source.get("commit") == product and source.get("tree") == metadata["run"]["tree_id"]
            and native.get("schema") == "pianino.unified-r2.readback.v1" and native.get("passed") is True
            and native.get("source_commit") == product and native.get("portable_sha256") == expected_sha
            and native.get("full_m0_verified") is False,
            "published R2 package/source/native receipt mismatch")
    target = folder / "candidate.zip"
    with target.open("xb") as out: out.write(files[PACKAGE])
    portable = portable_input(target, product)
    require(portable.sha256 == expected_sha, "retained Portable contract")
    build = parse_json(portable.files["build.json"])
    require(build.get("source_tree") == source["tree"] and build.get("design_revision") == "unified-r2"
            and all(build.get(key) is False for key in ("full_m0_verified", "full_tz_accepted", "production_acceptance",
                "physical_input", "physical_sound", "physical_game")), "retained Portable source tree/scope differs")
    admission = dict(schema="pianino.journal-soak.admission.v1", producer=metadata,
        portable=zip_binding(portable), retained_members=[row(name, files[name]) for name in wanted], rebuilt=False)
    with (folder / "admission.json").open("x", encoding="utf-8") as out:
        json.dump(admission, out, indent=2, allow_nan=False); out.write("\n")
    return admission


def retain_partial_journal(source, output):
    """Keep unchanged failed-run bytes; never complete or repair a journal."""
    source, output = Path(source), Path(output)
    result = dict(accepted=False, files=[])
    if not source.exists(): return result
    require(source.is_dir() and not source.is_symlink(), "partial journal directory is linked")
    paths = sorted(path for path in source.iterdir() if path.suffix in (".pndiag", ".pnresource"))
    require(len(paths) <= 9, "partial journal inventory bound")
    retained = output / "failed-journal"
    retained.mkdir()
    for path in paths:
        limit = (4 if path.suffix == ".pndiag" else 2) << 20
        require(path.is_file() and not path.is_symlink() and path.stat().st_size <= limit,
                "partial journal source type/size")
        raw = path.read_bytes()
        require(len(raw) <= limit, "partial journal grew beyond its bound")
        name = "failed-journal/" + path.name
        with (output / name).open("xb") as target: target.write(raw)
        result["files"].append(row(name, raw))
    return result


def journal_bytes(files, pid, product, seconds):
    """Validate complete original/rotated PNDIAG02 bytes, one real T24 session."""
    require(type(pid) is int and pid > 0 and 1 <= len(files) <= 8, "journal owner/segment inventory")
    identity(product, 40)
    rows = sorted(files.items())
    expression = r"session-([0-9a-f]{32})-([0-9a-f]{8})-([0-9a-f]{2})(?:-s([0-9a-f]{2}))?\.pndiag"
    parsed = []
    for name, raw in rows:
        match = re.fullmatch(expression, name)
        require(match and int(match[2], 16) == pid and 73 < len(raw) <= 4 * 1024 * 1024, "journal original PID/name/size")
        parsed.append((int(match[4], 16) if match[4] else 0, match.group(1, 2, 3), name, raw))
    parsed.sort(key=lambda value: value[0])
    require([value[0] for value in parsed] == list(range(len(parsed)))
            and all(value[1] == parsed[0][1] for value in parsed), "journal missing/mixed continuation")
    first = parsed[0][3][:73]
    require(first[:8] == b"PNDIAG02" and first[8:28].hex() == product and first[28:33] == bytes((3, 18, 7, 1, 1))
            and sha256(first[:41]).digest() == first[41:73], "journal source/version/header")
    journal_id = sha256(first).digest()
    chain, records = journal_id, []
    for index, _, _, raw in parsed:
        if index == 0:
            body = raw[73:]
        else:
            header = b"PNDIAGC2" + journal_id + chain + struct.pack("<IQ", index, len(records))
            header += sha256(header).digest()
            require(raw.startswith(header), "journal continuation chain/source/order")
            chain, body = sha256(header).digest(), raw[len(header):]
        require(body and len(body) % 96 == 0, "truncated journal record")
        for at in range(0, len(body), 96):
            record = body[at:at + 96]
            require(struct.unpack_from("<Q", record)[0] == len(records) + 1
                    and sha256(record[:64]).digest() == record[64:], "journal record sequence/digest")
            chain = sha256(chain + record).digest(); records.append(record)
    require(len(records) >= 5 and records[0][16] == 1 and records[-1][16] == 3, "journal initial/clean terminal event")
    active, previous, starts, stops = False, 0, [], []
    for sequence, record in enumerate(records, 1):
        kind, elapsed = record[16], struct.unpack_from("<Q", record, 38)[0]
        routes = int.from_bytes(record[46:62], "little")
        require(kind in (1, 2, 3, 8, 9) and elapsed >= previous and record[34:38] == bytes(4)
                and record[62:64] == bytes(2), "journal failure/lost event/fabricated finding/clock")
        require(kind != 1 or sequence == 1, "journal restarted")
        require(kind != 3 or sequence == len(records), "journal continued after exit")
        if kind == 8:
            require(not active and not starts, "multiple manual sessions cannot replace continuous coverage")
            active = True; starts.append((sequence, elapsed))
        require(routes == (ROUTES if active else 0), "journal manual route absent or changed")
        if kind == 9:
            require(active, "manual stop without start")
            active = False; stops.append((sequence, elapsed))
        previous = elapsed
    require(len(starts) == len(stops) == 1 and not active
            and stops[0][1] - starts[0][1] >= seconds * 1000 - 1,
            "manual journal does not cover the full requested interval")
    return first + b"".join(records), dict(records=len(records), segments=len(parsed),
        start_sequence=starts[0][0], stop_sequence=stops[0][0],
        elapsed_ms=stops[0][1] - starts[0][1], first_file=parsed[0][2])


def resource_coverage(raw, journal, seconds):
    lines, count = verify_resources(raw, journal)
    samples = [RESOURCE_PAYLOAD.unpack(raw[at:at + RESOURCE_PAYLOAD.size])
               for at in range(RESOURCE_HEADER, len(raw), RESOURCE_RECORD)]
    times = [sample[2] for sample in samples]
    # The writer schedules the next sample after counters + sync_data + 5000ms,
    # so ordinary I/O delay accumulates. Coverage is the real full interval and
    # every bounded gap, not a fabricated exactly-4200-samples deadline.
    require(times[-1] - times[0] >= seconds * 1000 - 1
            and all(0 < right - left <= 15000 for left, right in zip(times[:-2], times[1:-1]))
            and 0 <= times[-1] - times[-2] <= 15000,
            "manual resource coverage has a gap or ends early")
    return lines, count


def exported_journal(files, journal, resource_lines, product):
    text = files["runtime.txt"].decode("utf-8")
    lines = text.splitlines()
    records = [journal[at:at + 96] for at in range(73, len(journal), 96)]
    require(lines and lines[0] == "PIANINO-RUNTIME-DIAGNOSTICS-1"
            and sum(line.startswith("origin=rust-session-journal-v2;") for line in lines) == 1
            and f"build={product};arch=x86_64;os=windows;" in text
            and f"records={len(records)};terminal=true;partial-tail=false" in lines
            and "manual-verification=interrupted" not in lines, "export omitted or truncated actual journal")
    for line in ("journal=1", "journals=1", f"records={len(records)}", "duplicate=0", "incomplete=0",
                 "unavailable=0", "unknown-excluded=0", "resource.unmatched=0",
                 "manual.results=user-reported-not-independent-acceptance"):
        require(lines.count(line) == 1, "export journal inventory/acceptance scope differs")
    require(not any(line.startswith("manual.route=") for line in lines), "export invented user-reported acceptance")
    actual = [line for line in lines if line.startswith(("event=", "event-detail=", "@"))]
    expected = []
    names = {1: "started", 2: "state-change", 3: "closed", 8: "manual-start", 9: "manual-stop"}
    for index, record in enumerate(records, 1):
        if len(records) > 60000:
            expected.append("@" + base64.b64encode(record[8:64]).decode("ascii")); continue
        expected.append(("event={};utc-ms={};kind={};phase={};mode={};dpi={};backend={};buffer-frames={};"
            "volume={};midi={};queue-phase={};queue-items={};flags={};speed={};lost={}").format(
            index, struct.unpack_from("<Q", record, 8)[0], names[record[16]], record[17], record[18],
            struct.unpack_from("<H", record, 19)[0], record[21], struct.unpack_from("<I", record, 22)[0],
            record[26], record[27], record[28], struct.unpack_from("<H", record, 29)[0],
            struct.unpack_from("<H", record, 31)[0], record[33], struct.unpack_from("<I", record, 34)[0]))
        routes = "T24" if int.from_bytes(record[46:62], "little") else "none"
        expected.append(f"event-detail={index};elapsed-ms={struct.unpack_from('<Q', record, 38)[0]};routes={routes};result=none;comment=none")
    require(actual == expected, "exported journal events differ from exact retained records")
    require([line for line in lines if line.startswith("resource.") and not line.startswith("resource.unmatched=")] == resource_lines,
            "exported process counters differ from exact sidecar")


def observed_session(report, replies):
    states = report.get("journal_states", [])
    require([state.get("stage") for state in states] == ["before", "active", "running", "stopped"], "actual manual session state inventory")
    previous = 0
    for state in states:
        command = state.get("command")
        require(type(command) is int and previous < command < len(replies)
                and state.get("pid") == report["pid"] and state.get("owner") == report["hwnd"]
                and type(state.get("hwnd")) is int and state["hwnd"] > 0
                and state["hwnd"] != report["hwnd"] and state.get("owner_enabled") is False,
                "manual panel owner/observation order")
        commands = report.get("commands", [])
        require(command <= len(commands) and commands[command - 1]["request"] == dict(op="snapshot")
                and commands[command - 1]["label"].startswith(state["stage"] + "-snapshot-"), "manual state is not its actual UIA read")
        prior_actions = [entry["label"] for entry in commands[:command - 1] if entry["request"]["op"] != "snapshot"]
        boundary = {"before": "begin-panel", "active": "manual-start", "running": "end-panel", "stopped": "manual-stop"}
        require(prior_actions and prior_actions[-1] == boundary[state["stage"]], "manual state crossed its user-action boundary")
        result = replies[command].get("result", {})
        require(result.get("process_id") == report["pid"], "manual UIA process identity")
        raw_nodes = result.get("nodes", [])
        require(type(raw_nodes) is list and 1 <= len(raw_nodes) <= 512
                and all(type(node) is dict for node in raw_nodes), "manual UIA bounded node inventory")
        nodes = {node.get("automation_id"): node for node in raw_nodes}
        active = state["stage"] in ("active", "running")
        for ident, enabled in (("118", not active), ("119", active), ("120", not active), ("114", True)):
            node = nodes.get(ident, {})
            require(sum(row.get("automation_id") == ident for row in raw_nodes) == 1
                    and node.get("process_id") == report["pid"] and node.get("enabled") is enabled
                    and node.get("offscreen") is False and (10002 if ident == "120" else 10000) in node.get("patterns", []),
                    "manual journal control/logger unavailable")
        status = state.get("status", "")
        label = "Ручная запись идёт" if active else "Ручная запись не идёт"
        require(status.startswith(label + "\r\n") or status.startswith(label + "\n"), "manual logger did not acknowledge actual state")
        require(sum(node.get("automation_id") == "203" for node in raw_nodes) == 1
                and nodes.get("203", {}).get("process_id") == report["pid"]
                and nodes["203"].get("name") == status, "manual status differs from native UIA text")
        previous = command


def observed_search_return(report, replies):
    """Require the actual returned editor and actual exit to the same Studio."""
    commands, exits = report["commands"], {}

    def nodes(index):
        result = replies[index + 1].get("result", {})
        raw = result.get("nodes", [])
        require(result.get("process_id") == report["pid"] and type(raw) is list
                and 1 <= len(raw) <= 512 and all(type(node) is dict for node in raw),
                "search return snapshot owner/inventory")
        return raw

    def control(raw, ident, pattern):
        selected = [node for node in raw if node.get("automation_id") == ident]
        require(len(selected) == 1 and selected[0].get("process_id") == report["pid"]
                and selected[0].get("enabled") is True and selected[0].get("offscreen") is False
                and pattern in selected[0].get("patterns", []), "search return control unavailable: " + ident)
        return selected[0]

    for phase in ("begin", "end"):
        closing = next((index for index, entry in enumerate(commands)
                        if entry["label"] == phase + "-close-search"), None)
        require(type(closing) is int and closing > 0, "missing explicit search close")
        before = commands[closing - 1]
        require(before["request"] == dict(op="snapshot")
                and before["label"].startswith(phase + "-controls-returned-snapshot-"),
                "search close has no immediately preceding returned-editor snapshot")
        raw = nodes(closing - 1)
        query = control(raw, "controls.find", 10002)
        require(query.get("value") == "диагностика отчёт", "returned diagnostics search changed")
        # An older retained Portable may lack this provider. If it exists,
        # neither disabled state nor a failed Invoke authorizes Cancel.
        ident = ("controls.search.close" if any(node.get("automation_id") == "controls.search.close" for node in raw)
                 else "controls.cancel")
        require(ident == "controls.search.close" or report["product_commit"] != report["controller_commit"],
                "current product must expose the explicit CloseSearch operation")
        control(raw, ident, 10000)
        require(commands[closing]["request"].get("id") == ident, "wrong close operation for actual returned search")
        exits[phase] = ident
        returned = [index for index, entry in enumerate(commands) if index > closing
                    and entry["label"].startswith(phase + "-studio-returned-snapshot-")]
        require(returned and all(commands[index]["request"] == dict(op="snapshot")
                and commands[index]["label"].startswith(phase + "-studio-returned-snapshot-")
                for index in range(closing + 1, returned[-1] + 1)), "search exit did not directly observe returned Studio")
        studio = nodes(returned[-1])
        control(studio, "workspace.controls", 10000)
        require(not any(str(node.get("automation_id", "")).startswith("controls.") for node in studio),
                "search or assignments remain open after explicit close")
    return exits


def journal_transcript(report, transcript):
    lines = transcript.splitlines(keepends=True)
    require(all(line.endswith(b"\n") and 0 < len(line) <= 1 << 20 for line in lines), "journal UIA line bound")
    replies, commands = [parse_json(line) for line in lines], report.get("commands", [])
    require(type(commands) is list and len(replies) == len(commands) + 1 and 1 <= len(commands) <= 256
            and report.get("client_exit") == 0 and replies[0] == report.get("client")
            == dict(ready=True, apartment="MTA", api="System.Windows.Automation"), "actual journal UIA transcript absent")
    require(len({entry.get("label") for entry in commands}) == len(commands), "journal action label duplicated")
    for ordinal, (command, reply, line) in enumerate(zip(commands, replies[1:], lines[1:]), 1):
        require(command.get("ordinal") == ordinal and command.get("response_bytes") == len(line)
                and command.get("response_sha256") == digest(line) and reply.get("ok") is True,
                "journal native UIA command failed/rebound")
        if command["request"]["op"] == "snapshot":
            require(command["request"] == dict(op="snapshot") and reply.get("result", {}).get("process_id") == report["pid"],
                    "journal snapshot changed owner or payload")
    exits = observed_search_return(report, replies)
    actions = [(entry["label"], entry["request"]) for entry in commands if entry["request"]["op"] != "snapshot"]
    expected = []
    for phase in ("begin", "end"):
        expected.extend((phase + "-" + label, op, ident, value) for label, op, ident, value in (
            ("main", "bind", None, None), ("controls", "invoke", "workspace.controls", ""),
            ("find", "invoke", "controls.find", ""), ("query", "set-value", "controls.find", "диагностика отчёт"),
            ("open", "invoke", "controls.open-diagnostics", ""), ("panel", "bind-native-settings", None, None)))
        if phase == "begin": expected.append(("routes", "set-value", "120", "T24"))
        expected.append(("manual-start" if phase == "begin" else "manual-stop", "invoke", "118" if phase == "begin" else "119", ""))
        expected.extend((phase + "-" + label, op, ident, value) for label, op, ident, value in (
            ("close", "invoke", "114", ""), ("return", "bind", None, None), ("close-search", "invoke", exits[phase], "")))
    expected.append(("client_quit", "quit", None, None))
    require([(label, request["op"], request.get("id"), request.get("text")) for label, request in actions] == expected,
            "ordinary journal start/stop/navigation sequence changed")
    observed_session(report, replies)
    states = {state["stage"]: state for state in report["journal_states"]}
    require(states["before"]["hwnd"] == states["active"]["hwnd"]
            and states["running"]["hwnd"] == states["stopped"]["hwnd"], "manual state changed its owned panel")
    for command, reply in zip(commands, replies[1:]):
        label, request = command["label"], command["request"]
        if request["op"].startswith("bind"):
            hwnd = report["hwnd"] if request["op"] == "bind" else states["before" if label == "begin-panel" else "running"]["hwnd"]
            require(request == dict(op=request["op"], pid=report["pid"], hwnd=hwnd)
                    and reply.get("result", {}).get("process_id") == report["pid"], "journal bound a different process/window")
            if request["op"] == "bind":
                require(reply["result"].get("automation_id") == "pianino.studio", "journal main provider changed")
            else:
                require(reply["result"].get("class_name") == "Pianino.Neon.Diagnostics"
                        and reply["result"].get("native_window_handle") == hwnd & 0xffffffff,
                        "journal native diagnostics HWND/class differs")
        elif request["op"] == "quit":
            require(request == dict(op="quit"), "journal quit extra payload")
        elif request["op"] != "snapshot":
            require(set(request) == {"op", "id", "text", "number"} and type(request["number"]) is int and request["number"] == 0,
                    "journal action extra payload")


def companion_export(root, report, files, archive, marker):
    """Bind the real plan/export/check commands and outputs to the retained ZIP."""
    cli = report.get("journal_cli", [])
    require(type(cli) is list and [entry.get("label") for entry in cli] == ["plan", "export", "check"]
            and all(type(entry.get("exit_code")) is int and entry["exit_code"] == 0 for entry in cli),
            "actual companion export/check incomplete")
    texts = []
    for entry in cli:
        require(type(entry.get("args")) is list and all(type(arg) is str for arg in entry["args"]), "companion argument inventory")
        require(entry.get("stdout", {}).get("file") == "journal-" + entry["label"] + ".stdout"
                and entry.get("stderr", {}).get("file") == "journal-" + entry["label"] + ".stderr",
                "companion output identity")
        require(len(checked(root, entry["stderr"], 256 << 10)) == 0, "companion export/check error output")
        texts.append(checked(root, entry["stdout"], 256 << 10).decode("utf-8").replace("\r\n", "\n"))
    planned, exported, checked_text = texts
    confirmation = re.findall(r"^plan.sha256=([0-9a-f]{64})$", planned, re.M)
    require(len(confirmation) == 1, "companion plan fingerprint missing or ambiguous")
    identity(confirmation[0], 64)
    expected_plan = "PIANINO-DIAGNOSTIC-PLAN-1\n"
    expected_plan += "".join(f"include={name};bytes={len(raw)}\n" for name, raw in sorted(files.items()))
    expected_plan += ("exclude=raw-logs,cookies,tokens,keys,urls,user-text,recordings,songs,models\n"
                      f"archive.bytes={len(archive)}\nplan.sha256={confirmation[0]}\nwrites=none\nnetwork=none\n")
    require(planned == expected_plan and exported == f"Отчёт SHA-256: {digest(marker)}\nОтчёт сохранён локально; отправки не было.\n"
            and checked_text == "Диагностический архив проверен без записи.\n", "companion output differs from exact exported bytes")
    plan, export, check = (entry["args"] for entry in cli)
    require(len(plan) == 5 and len(export) == 7 and len(check) == 3, "companion argument count")
    source, target = win_path(plan[1]), win_path(export[-1])
    require(source.name == "journal-profile" and target == source.parent / "journal-export"
            and plan == ["--plan-diagnostics", str(source), "system,queue,runtime,p09,storage", "-", "-"]
            and export == ["--export-diagnostics", *plan[1:], confirmation[0], str(target)]
            and check == ["--check-diagnostics", str(target), digest(marker)], "companion command source/confirmation changed")


def execution_state(report, product, controller, seconds):
    profile(seconds, product, controller)
    require(report.get("schema") == "pianino.portable.mixed-soak.v1" and report.get("journal_schema") == SCHEMA
            and report.get("passed") is True and type(report.get("clean_exits")) is int
            and report["clean_exits"] == 1 and "failure" not in report
            and report.get("product_commit") == product and report.get("controller_commit") == controller
            and report.get("limitations") == LIMITATIONS and report.get("cleanup_errors") == []
            and report.get("logger_enabled") is True and report.get("requested_seconds") == seconds
            and "partial_journal" not in report,
            "journal execution/identity/scope incomplete")
    require(all(report.get(key) is False for key in ("physical_audio", "physical_game", "full_T24_accepted", "clean_os_install_verified")),
            "journal smoke/hosted run claimed physical acceptance")
    require(type(report.get("pid")) is int and report["pid"] > 0 and type(report.get("hwnd")) is int and report["hwnd"] > 0,
            "journal actual process/window absent")


def verify(archive, root, product, controller, seconds, expected_sha, admission=None):
    mode = profile(seconds, product, controller); identity(expected_sha, 64)
    root = Path(root)
    portable = portable_input(Path(archive), product)
    require(portable.sha256 == expected_sha, "journal exact Portable SHA differs")
    report_raw = (root / "result.json").read_bytes()
    require(0 < len(report_raw) <= 16 << 20, "journal soak report bound")
    report = parse_json(report_raw)
    execution_state(report, product, controller, seconds)
    require(report.get("controller") == source_binding(controller)
            and report.get("portable") == zip_binding(portable), "journal controller/package identity")
    if seconds == GITHUB_LONG_SECONDS:
        require(admission is not None, "long proof needs exact independently verified retained artifact admission")
        value = parse_json(Path(admission).read_bytes())
        producer(value.get("producer"), product, controller, expected_sha)
        require(value.get("schema") == "pianino.journal-soak.admission.v1" and value.get("rebuilt") is False
                and value.get("portable") == zip_binding(portable) and report.get("admission") == value,
                "long proof changed its retained candidate")
    else:
        require(admission is None and report.get("admission") is None, "smoke cannot stand in for retained long mode")
    require(report.get("inventory_before") == report.get("inventory_after") == inventory(portable.files)
            and report.get("exe_sha256") == digest(portable.files["Pianino_Studio.exe"])
            and report.get("worker_sha256") == digest(portable.files["pianino-profile.exe"]), "journal package/worker changed")
    require(type(report.get("pid")) is int and report["pid"] > 0 and type(report.get("hwnd")) is int and report["hwnd"] > 0,
            "journal actual process/window absent")
    log = (root / "samples.jsonl").read_bytes()
    require(0 < len(log) <= 8 << 20, "soak sample bound")
    samples = [parse_json(line) for line in log.splitlines()]
    require(samples == report.get("samples"), "journal sample log differs from native report")
    stats = inspect_samples(samples, report["pid"], seconds, development_smoke=seconds == 60)
    require(type(report.get("elapsed_ms")) is int and seconds * 1000 - 1 <= report["elapsed_ms"] <= seconds * 1000 + 15000
            and samples[-1]["elapsed_ms"] <= report["elapsed_ms"]
            and stats == report.get("resources") and stats["private_growth_within_10_percent"]
            and stats["handle_medians_not_increased"], "unchanged duration/resource gate failed")
    fixture = checked(root, report.get("fixture", {}), 4096)
    require(fixture == fixture_bytes() and report.get("fixture_after_sha256") == digest(fixture), "local synthetic exercise changed")
    journals = report.get("journal_files", [])
    require(type(journals) is list and len({Path(entry.get("file", "")).name for entry in journals}) == len(journals), "journal file inventory duplicated")
    raw, manual = journal_bytes({Path(entry["file"]).name: checked(root, entry, 4 << 20) for entry in journals},
                               report["pid"], product, seconds)
    resource = report.get("journal_resource", {})
    require(Path(resource.get("file", "")).name == manual["first_file"].replace(".pndiag", ".pnresource"), "wrong session resource sidecar")
    resource_lines, resource_count = resource_coverage(checked(root, resource, 2 << 20), raw, seconds)
    archive_raw = checked(root, report.get("journal_export", {}))
    marker_raw = checked(root, report.get("journal_manifest", {}))
    require(report["journal_export"]["file"] == "journal-export/diagnostics.zip"
            and report["journal_manifest"]["file"] == "journal-export/diagnostics.manifest", "journal export inventory")
    files = archive_bytes(archive_raw, marker_raw, False)
    exported_journal(files, raw, resource_lines, product)
    journal_transcript(report, checked(root, report.get("transcript", {}), 8 << 20))
    companion_export(root, report, files, archive_raw, marker_raw)
    captures = report.get("captures", [])
    require(len(captures) == 1 and captures[0].get("file") == "soak-final.png", "journal final capture inventory")
    png = (root / "soak-final.png").read_bytes()
    require(digest(png) == captures[0].get("sha256"), "journal native capture changed")
    png_pixels(png, (880, 520))
    return dict(schema=READBACK, passed=True, profile=mode, product_commit=product, controller_commit=controller,
        portable_sha256=expected_sha, actual_seconds=report["elapsed_ms"] / 1000, cycles=len(samples),
        continuous_21000_seconds=seconds == GITHUB_LONG_SECONDS, journal=manual,
        resource_samples=resource_count, resources=stats, limitations=LIMITATIONS,
        report_sha256=digest(report_raw), samples_sha256=digest(log), fixture_sha256=digest(fixture),
        real_journal_and_export=True, full_T24_accepted=False, rebuilt=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("admit", "verify"))
    parser.add_argument("--product-commit", required=True)
    parser.add_argument("--controller-commit", required=True)
    parser.add_argument("--portable-sha256", required=True)
    parser.add_argument("--input", type=Path)
    parser.add_argument("--archive", type=Path)
    parser.add_argument("--evidence", type=Path)
    parser.add_argument("--seconds", type=int, choices=MODES)
    parser.add_argument("--admission", type=Path)
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    if args.action == "admit":
        require(args.input is not None, "retained input directory required")
        value = admit(args.input, args.product_commit, args.controller_commit, args.portable_sha256)
    else:
        require(args.archive is not None and args.evidence is not None and args.seconds in MODES, "exact native evidence required")
        value = verify(args.archive, args.evidence, args.product_commit, args.controller_commit,
                       args.seconds, args.portable_sha256, args.admission)
    if args.report:
        write_report(args.report, value)
    print(json.dumps(value, allow_nan=False))


if __name__ == "__main__":
    main()
