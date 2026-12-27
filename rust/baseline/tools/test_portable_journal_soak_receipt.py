"""Portable refusal controls. These constructed bytes are not native evidence."""
from copy import deepcopy
from hashlib import sha256
import ast
import base64
import itertools
import io
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch
import zipfile

import portable_journal_soak_receipt as p
from diagnostic_resource_receipt import HEADER, PAYLOAD, RECORD

PRODUCT, CONTROLLER, ARCHIVE = "a" * 40, "b" * 40, "c" * 64
PID = 123
NAME = "session-" + "1" * 32 + "-0000007b-00.pndiag"


def event(sequence, kind, elapsed, active, phase=0):
    body = bytearray(64)
    struct.pack_into("<QQ", body, 0, sequence, 1000000 + elapsed)
    body[16:19] = bytes((kind, phase, 0))
    struct.pack_into("<H", body, 19, 96)
    body[26], body[28], body[33] = 100, 255, 100
    struct.pack_into("<H", body, 29, 65535)
    struct.pack_into("<Q", body, 38, elapsed)
    body[46:62] = (p.ROUTES if active else 0).to_bytes(16, "little")
    return bytes(body) + sha256(body).digest()


def journal(seconds=60, *, split=False, middle=None):
    header = b"PNDIAG02" + bytes.fromhex(PRODUCT) + bytes((3, 18, 7, 1, 1)) + struct.pack("<Q", 1000000)
    header += sha256(header).digest()
    specs = [(1, 0, False, 0), (8, 100, True, 0), (2, 1000, True, 2), (2, 2000, True, 3)]
    specs += middle or []
    specs += [(2, 3000, True, 4), (9, seconds * 1000 + 100, True, 4), (3, seconds * 1000 + 110, False, 4)]
    records = [event(index, *spec) for index, spec in enumerate(specs, 1)]
    if not split: return {NAME: header + b"".join(records)}
    identity = sha256(header).digest(); chain = identity
    for record in records[:3]: chain = sha256(chain + record).digest()
    continuation = b"PNDIAGC2" + identity + chain + struct.pack("<IQ", 1, 3)
    continuation += sha256(continuation).digest()
    return {NAME: header + b"".join(records[:3]), NAME.replace(".pndiag", "-s01.pndiag"): continuation + b"".join(records[3:])}


def resource(flat, seconds=60, times=None):
    header = b"PNRSTAT1" + sha256(flat[:73]).digest() + struct.pack("<I", 5000)
    raw = header + sha256(header).digest()
    times = times or [100, *range(5100, seconds * 1000 + 100, 5000), seconds * 1000 + 101]
    stop = (len(flat) - 73) // 96 - 1
    for sequence, elapsed in enumerate(times, 1):
        final = sequence == len(times)
        data = PAYLOAD.pack(sequence, 2, elapsed, stop if final else 2 if sequence == 1 else 4,
            3 if final else 1 if sequence == 1 else 2, sequence * 100, 1000000, 1200000, 200, 60, 12)
        raw += data + sha256(data).digest()
    return raw


def metadata():
    return dict(schema="pianino.journal-soak.producer.v1", repository=p.REPO, controller_commit=CONTROLLER,
        inputs=dict(producer_run=123, producer_attempt=1, source_commit=PRODUCT, artifact_id=456, portable_sha256=ARCHIVE),
        run=dict(id=123, run_attempt=1, head_sha=PRODUCT, tree_id="d" * 40, path=".github/workflows/pianino-c9.yml",
                 status="completed", conclusion="success", repository=p.REPO, head_repository=p.REPO),
        jobs=[dict(id=index, name=name, status="completed", conclusion="success")
              for index, name in enumerate(("native-build", "native-portable", "portable-readback"), 1)],
        artifact=dict(id=456, name=f"pianino-c9-portable-{PRODUCT}-123-1", size_in_bytes=1234,
                      digest="sha256:" + "e" * 64, expired=False, workflow_run=dict(id=123, head_sha=PRODUCT)))


def execution():
    return dict(schema="pianino.portable.mixed-soak.v1", journal_schema=p.SCHEMA, passed=True, clean_exits=1,
        product_commit=PRODUCT, controller_commit=PRODUCT, requested_seconds=60, logger_enabled=True,
        limitations=deepcopy(p.LIMITATIONS), cleanup_errors=[], pid=PID, hwnd=42,
        physical_audio=False, physical_game=False, full_T24_accepted=False, clean_os_install_verified=False)


def transcript_fixture():
    report = execution()
    report.update(commands=[], journal_states=[], client_exit=0,
                  client=dict(ready=True, apartment="MTA", api="System.Windows.Automation"))
    replies = [report["client"]]

    def action(label, op, result=None, **args):
        request = dict(op=op, **args)
        if op in ("invoke", "set-value"): request.update(number=0); request.setdefault("text", "")
        reply = dict(ok=True, result={} if result is None else result)
        line = (json.dumps(reply) + "\n").encode()
        report["commands"].append(dict(label=label, request=request, ordinal=len(replies),
                                       response_bytes=len(line), response_sha256=p.digest(line)))
        replies.append(reply)

    def state(stage, active, hwnd):
        label = "Ручная запись идёт" if active else "Ручная запись не идёт"
        status = label + "\r\n0:01:00 · 700 Б"
        nodes = [dict(automation_id=ident, process_id=PID, enabled=enabled, offscreen=False,
                      patterns=[10002 if ident == "120" else 10000])
                 for ident, enabled in (("118", not active), ("119", active), ("120", not active), ("114", True))]
        nodes.append(dict(automation_id="203", process_id=PID, name=status))
        action(stage + "-snapshot-0", "snapshot", dict(process_id=PID, nodes=nodes))
        report["journal_states"].append(dict(stage=stage, pid=PID, owner=42, hwnd=hwnd,
                                            owner_enabled=False, command=len(report["commands"]), status=status))

    for phase, hwnd, before, after in (("begin", 91, "before", "active"), ("end", 92, "running", "stopped")):
        action(phase + "-main", "bind", dict(process_id=PID, automation_id="pianino.studio"), pid=PID, hwnd=42)
        action(phase + "-controls", "invoke", id="workspace.controls")
        action(phase + "-find", "invoke", id="controls.find")
        action(phase + "-query", "set-value", id="controls.find", text="диагностика отчёт")
        action(phase + "-open", "invoke", id="controls.open-diagnostics")
        action(phase + "-panel", "bind-native-settings", dict(process_id=PID,
            class_name="Pianino.Neon.Diagnostics", native_window_handle=hwnd), pid=PID, hwnd=hwnd)
        state(before, phase == "end", hwnd)
        if phase == "begin": action("routes", "set-value", id="120", text="T24")
        action("manual-start" if phase == "begin" else "manual-stop", "invoke", id="118" if phase == "begin" else "119")
        state(after, phase == "begin", hwnd)
        action(phase + "-close", "invoke", id="114")
        action(phase + "-return", "bind", dict(process_id=PID, automation_id="pianino.studio"), pid=PID, hwnd=42)
        action(phase + "-controls-returned-snapshot-0", "snapshot", dict(process_id=PID, nodes=[
            dict(automation_id="controls.find", process_id=PID, enabled=True, offscreen=False,
                 patterns=[10002], value="диагностика отчёт"),
            dict(automation_id="controls.search.close", process_id=PID, enabled=True, offscreen=False, patterns=[10000])]))
        action(phase + "-close-search", "invoke", id="controls.search.close")
        action(phase + "-studio-returned-snapshot-0", "snapshot", dict(process_id=PID, nodes=[
            dict(automation_id="workspace.controls", process_id=PID, enabled=True, offscreen=False, patterns=[10000])]))
    action("client_quit", "quit")
    return report, replies


def serialized_transcript(report, replies):
    raw = [(json.dumps(reply) + "\n").encode() for reply in replies]
    for index, (entry, line) in enumerate(zip(report["commands"], raw[1:]), 1):
        entry.update(ordinal=index, response_bytes=len(line), response_sha256=p.digest(line))
    return b"".join(raw)


def exported_fixture(flat, resource_lines):
    lines = ["PIANINO-RUNTIME-DIAGNOSTICS-1", "journal=1",
             f"origin=rust-session-journal-v2;version=3.18.7;build={PRODUCT};arch=x86_64;os=windows;started.utc-ms=1000000"]
    kinds = {1: "started", 2: "state-change", 3: "closed", 8: "manual-start", 9: "manual-stop"}
    records = [flat[at:at + 96] for at in range(73, len(flat), 96)]
    for index, record in enumerate(records, 1):
        if len(records) > 60000:
            lines.append("@" + base64.b64encode(record[8:64]).decode()); continue
        elapsed = struct.unpack_from("<Q", record, 38)[0]
        lines.append(f"event={index};utc-ms={1000000 + elapsed};kind={kinds[record[16]]};phase={record[17]};mode=0;"
                     "dpi=96;backend=0;buffer-frames=0;volume=100;midi=0;queue-phase=255;queue-items=65535;flags=0;speed=100;lost=0")
        lines.append(f"event-detail={index};elapsed-ms={elapsed};routes={'T24' if any(record[46:62]) else 'none'};result=none;comment=none")
    lines += ["manual.results=user-reported-not-independent-acceptance", f"records={len(records)};terminal=true;partial-tail=false", *resource_lines]
    lines += ["resource.unmatched=0", "journals=1", f"records={len(records)}", "duplicate=0", "incomplete=0", "unavailable=0", "unknown-excluded=0"]
    return {"runtime.txt": ("\n".join(lines) + "\n").encode()}


def cli_fixture(root, files):
    archive, marker = b"bounded isolated archive fixture", b"bounded isolated marker fixture"
    fingerprint = "f" * 64
    prefix = [r"D:\proof\journal-profile", "system,queue,runtime,p09,storage", "-", "-"]
    target = r"D:\proof\journal-export"
    plan = "PIANINO-DIAGNOSTIC-PLAN-1\n" + "".join(f"include={name};bytes={len(raw)}\n" for name, raw in sorted(files.items()))
    plan += ("exclude=raw-logs,cookies,tokens,keys,urls,user-text,recordings,songs,models\n"
             f"archive.bytes={len(archive)}\nplan.sha256={fingerprint}\nwrites=none\nnetwork=none\n")
    cases = (("plan", ["--plan-diagnostics", *prefix], plan),
             ("export", ["--export-diagnostics", *prefix, fingerprint, target],
              f"Отчёт SHA-256: {p.digest(marker)}\nОтчёт сохранён локально; отправки не было.\n"),
             ("check", ["--check-diagnostics", target, p.digest(marker)], "Диагностический архив проверен без записи.\n"))
    report = dict(journal_cli=[])
    for label, args, text in cases:
        entry = dict(label=label, args=args, exit_code=0)
        for key, raw in (("stdout", text.encode()), ("stderr", b"")):
            name = "journal-" + label + "." + key
            (root / name).write_bytes(raw); entry[key] = p.row(name, raw)
        report["journal_cli"].append(entry)
    return report, archive, marker


class JournalWireTests(unittest.TestCase):
    def test_complete_real_wire_formats_bind_one_product_process_and_manual_interval(self):
        flat, info = p.journal_bytes(journal(), PID, PRODUCT, 60)
        self.assertEqual(info["records"], 7)
        self.assertEqual(info["elapsed_ms"], 60000)
        self.assertEqual(p.resource_coverage(resource(flat), flat, 60)[1], 13)

    def test_chained_rotation_preserves_all_original_records(self):
        whole, _ = p.journal_bytes(journal(), PID, PRODUCT, 60)
        split, info = p.journal_bytes(journal(split=True), PID, PRODUCT, 60)
        self.assertEqual(split, whole)
        self.assertEqual(info["segments"], 2)

    def test_missing_logger_truncated_record_and_missing_continuation_refused(self):
        good = journal()
        broken = [{}, {NAME: good[NAME][:-1]}, {NAME: good[NAME][:-96]},
                  {name: raw for name, raw in journal(split=True).items() if "-s01" in name}]
        for files in broken:
            with self.subTest(files=list(files)), self.assertRaises(ValueError): p.journal_bytes(files, PID, PRODUCT, 60)

    def test_source_pid_and_elapsed_cannot_be_relabelled(self):
        for pid, source, seconds in ((124, PRODUCT, 60), (PID, CONTROLLER, 60), (PID, PRODUCT, 21000), (True, PRODUCT, 60)):
            with self.subTest(pid=pid, seconds=seconds), self.assertRaises(ValueError):
                p.journal_bytes(journal(), pid, source, seconds)

    def test_multiple_manual_sessions_cannot_cover_the_clock_by_addition(self):
        files = journal(middle=[(9, 2100, True, 3), (8, 2200, True, 3)])
        with self.assertRaises(ValueError): p.journal_bytes(files, PID, PRODUCT, 60)

    def test_lost_events_changed_routes_and_reported_acceptance_are_refused_with_valid_hashes(self):
        for offset, replacement in ((16, 6), (34, 1), (46, 1), (62, 2), (63, 1)):
            raw = bytearray(journal()[NAME]); at = 73 + 2 * 96
            raw[at + offset] = replacement
            raw[at + 64:at + 96] = sha256(raw[at:at + 64]).digest()
            with self.subTest(offset=offset), self.assertRaises(ValueError): p.journal_bytes({NAME: bytes(raw)}, PID, PRODUCT, 60)

    def test_missing_segment_wrong_chain_or_reordered_sequence_is_refused(self):
        files = journal(split=True)
        name = NAME.replace(".pndiag", "-s01.pndiag")
        for at in (8, 40, 72, 76, 116):
            changed = bytearray(files[name]); changed[at] ^= 1
            with self.subTest(at=at), self.assertRaises(ValueError):
                p.journal_bytes(dict(files, **{name: bytes(changed)}), PID, PRODUCT, 60)

    def test_resource_missing_truncated_wrong_source_or_unclosed_interval_refused(self):
        flat, _ = p.journal_bytes(journal(), PID, PRODUCT, 60)
        raw = resource(flat)
        for bad in (b"", raw[:-1], raw[:-RECORD], raw[:8] + bytes(32) + raw[40:]):
            with self.subTest(length=len(bad)), self.assertRaises(ValueError): p.resource_coverage(bad, flat, 60)

    def test_periodic_manual_resource_gap_is_not_hidden_by_complete_elapsed_clock(self):
        flat, _ = p.journal_bytes(journal(), PID, PRODUCT, 60)
        times = [100, 5100, 10100, 26100, 26101, 26102, 26103, 26104, 40100, 45100, 50100, 55100, 60101]
        with self.assertRaisesRegex(ValueError, "coverage"):
            p.resource_coverage(resource(flat, times=times), flat, 60)

    def test_long_manual_clock_requires_its_own_complete_periodic_coverage(self):
        flat, info = p.journal_bytes(journal(21000), PID, PRODUCT, 21000)
        self.assertEqual(info["elapsed_ms"], 21000000)
        self.assertEqual(p.resource_coverage(resource(flat, 21000), flat, 21000)[1], 4201)
        with self.assertRaises(ValueError): p.resource_coverage(resource(flat, 60), flat, 21000)

    def test_real_relative_sample_deadline_allows_accumulated_sync_delay(self):
        flat, _ = p.journal_bytes(journal(21000), PID, PRODUCT, 21000)
        times = [100, *range(5110, 21000100, 5010), 21000101]
        self.assertLess(len(times), 4200)
        self.assertEqual(p.resource_coverage(resource(flat, 21000, times), flat, 21000)[1], len(times))

    def test_export_retains_every_real_event_and_resource_without_extra_claims(self):
        flat, _ = p.journal_bytes(journal(), PID, PRODUCT, 60)
        lines, _ = p.resource_coverage(resource(flat), flat, 60)
        files = exported_fixture(flat, lines)
        p.exported_journal(files, flat, lines, PRODUCT)
        for old, new in ((b"build=" + PRODUCT.encode(), b"build=" + CONTROLLER.encode()),
                         (b"kind=manual-start", b"kind=manual-marker"), (b"routes=T24", b"routes=T25"),
                         (b"terminal=true", b"terminal=false"), (b"private-bytes=1000000", b"private-bytes=1")):
            with self.subTest(old=old), self.assertRaises(ValueError):
                p.exported_journal({"runtime.txt": files["runtime.txt"].replace(old, new, 1)}, flat, lines, PRODUCT)

    def test_compact_export_keeps_the_same_exact_record_payloads(self):
        flat = journal()[NAME][:73] + b"".join(event(n + 1, 2, n, True) for n in range(60001))
        files = exported_fixture(flat, [])
        p.exported_journal(files, flat, [], PRODUCT)
        files["runtime.txt"] = files["runtime.txt"].replace(b"@", b"!", 1)
        with self.assertRaises(ValueError): p.exported_journal(files, flat, [], PRODUCT)


class NativeBoundaryTests(unittest.TestCase):
    def test_native_crlf_status_and_two_owned_panel_visits_are_bound(self):
        report, replies = transcript_fixture()
        p.journal_transcript(report, serialized_transcript(report, replies))

    def test_legacy_cancel_is_only_allowed_when_the_actual_close_search_provider_is_absent(self):
        report, replies = transcript_fixture()
        report["controller_commit"] = CONTROLLER
        for phase in ("begin", "end"):
            for index, command in enumerate(report["commands"]):
                if command["label"] == phase + "-controls-returned-snapshot-0":
                    replies[index + 1]["result"]["nodes"][1]["automation_id"] = "controls.cancel"
                if command["label"] == phase + "-close-search":
                    command["request"]["id"] = "controls.cancel"
        p.journal_transcript(report, serialized_transcript(report, replies))
        current_report = deepcopy(report)
        current_report["controller_commit"] = PRODUCT
        with self.assertRaises(ValueError):
            p.journal_transcript(current_report, serialized_transcript(current_report, replies))
        index = next(i for i, command in enumerate(report["commands"])
                     if command["label"] == "begin-controls-returned-snapshot-0")
        current = deepcopy(replies[index + 1]["result"]["nodes"][1])
        current["automation_id"] = "controls.search.close"
        replies[index + 1]["result"]["nodes"].append(current)
        with self.assertRaises(ValueError):
            p.journal_transcript(report, serialized_transcript(report, replies))

    def test_returned_editor_and_final_studio_cannot_be_forged_by_rehashing(self):
        for mode in ("query", "disabled", "offscreen", "foreign", "duplicate", "still-open", "studio-disabled", "stale-label"):
            report, replies = transcript_fixture()
            before = next(i for i, command in enumerate(report["commands"])
                          if command["label"] == "begin-controls-returned-snapshot-0")
            after = next(i for i, command in enumerate(report["commands"])
                         if command["label"] == "begin-studio-returned-snapshot-0")
            editor = replies[before + 1]["result"]["nodes"]
            studio = replies[after + 1]["result"]["nodes"]
            if mode == "query": editor[0]["value"] = "другая команда"
            elif mode == "disabled": editor[1]["enabled"] = False
            elif mode == "offscreen": editor[1]["offscreen"] = True
            elif mode == "foreign": editor[1]["process_id"] += 1
            elif mode == "duplicate": editor.append(deepcopy(editor[1]))
            elif mode == "still-open": studio.append(deepcopy(editor[0]))
            elif mode == "studio-disabled": studio[0]["enabled"] = False
            else: report["commands"][before]["label"] = "unrelated-snapshot-0"
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                p.journal_transcript(report, serialized_transcript(report, replies))

    def test_actual_controller_uses_explicit_exit_for_current_and_retained_search(self):
        # Execute the actual platform-neutral method, without importing the
        # Windows controller. The old Cancel leaves current K01 assignments
        # open, exactly as the retained C16 UIA failure does.
        tree = ast.parse((p.ROOT / "rust/baseline/tools/portable_journal_soak.py").read_text())
        cls = next(node for node in tree.body if isinstance(node, ast.ClassDef) and node.name == "JournalSoak")
        method = next(node for node in cls.body if isinstance(node, ast.FunctionDef) and node.name == "close_panel")
        namespace = {}
        exec(compile(ast.fix_missing_locations(ast.Module(body=[method], type_ignores=[])), "actual-close-panel", "exec"), namespace)
        for current in (True, False):
            for phase in ("begin", "end"):
                state = dict(dialog=True, controls=True, calls=[])
                exit_id = "controls.search.close" if current else "controls.cancel"
                def call(label, operation, **args):
                    state["calls"].append((label, operation, args))
                    if operation == "invoke" and args["id"] == "114": state["dialog"] = False
                    if operation == "invoke" and args["id"] == exit_id: state["controls"] = False
                def snapshot(label, check):
                    nodes = ({"controls.find": {"value": "диагностика отчёт"}, exit_id: {"enabled": True}}
                             if state["controls"] else {"workspace.controls": {"enabled": True}})
                    self.assertTrue(check(nodes), label)
                    return dict(nodes=[dict(automation_id=key, **value) for key, value in nodes.items()])
                fake = SimpleNamespace(panel=SimpleNamespace(hwnd=91), hwnd=42, process=SimpleNamespace(pid=PID),
                    product=PRODUCT, controller=PRODUCT if current else CONTROLLER,
                    call=call, snapshot=snapshot, metric=lambda key: int(state["controls"]),
                    wait=lambda check, label: self.assertTrue(check(), label),
                    ui=SimpleNamespace(is_window=lambda hwnd: state["dialog"], enabled=lambda hwnd: not state["dialog"], foreground=lambda hwnd: None))
                namespace["close_panel"](fake, phase)
                self.assertFalse(state["controls"])
                self.assertIn((phase + "-close-search", "invoke", dict(id=exit_id)), state["calls"])

    def test_wrong_process_window_or_ui_state_cannot_relabel_a_manual_session(self):
        for mode in ("pid", "owner", "panel", "enabled", "logger", "snapshot-owner", "bind", "class", "handle"):
            report, replies = transcript_fixture()
            state = report["journal_states"][1]
            if mode in ("pid", "owner", "panel"): state[{"pid": "pid", "owner": "owner", "panel": "hwnd"}[mode]] += 1
            elif mode == "enabled": replies[state["command"]]["result"]["nodes"][0]["enabled"] = True
            elif mode == "logger": state["status"] = "Журнал выключен"
            elif mode == "snapshot-owner": replies[state["command"]]["result"]["process_id"] += 1
            elif mode == "bind": report["commands"][0]["request"]["hwnd"] += 1
            elif mode == "class": replies[6]["result"]["class_name"] = "Pianino.Neon.Help"
            else: replies[6]["result"]["native_window_handle"] += 1
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                p.journal_transcript(report, serialized_transcript(report, replies))

    def test_reordered_manual_action_or_stale_snapshot_is_refused_even_rehashed(self):
        for mode in ("action", "state-command", "snapshot-label", "truncated"):
            report, replies = transcript_fixture()
            if mode == "action": report["commands"][7]["request"]["id"] = "119"
            elif mode == "state-command": report["journal_states"][1]["command"] = report["journal_states"][0]["command"]
            elif mode == "snapshot-label": report["commands"][6]["label"] = "stopped-snapshot-9"
            raw = serialized_transcript(report, replies)
            if mode == "truncated": raw = raw[:-1]
            with self.subTest(mode=mode), self.assertRaises(ValueError): p.journal_transcript(report, raw)

    def test_actual_companion_scope_confirmed_plan_marker_and_outputs_match(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); files = {"runtime.txt": b"complete", "report.txt": b"manifest"}
            report, archive, marker = cli_fixture(root, files)
            p.companion_export(root, report, files, archive, marker)
            for index, argument, value in ((0, 2, "system,queue"), (1, 5, "0" * 64),
                                            (1, 6, r"D:\other\journal-export"), (2, 2, "e" * 64)):
                changed = deepcopy(report); changed["journal_cli"][index]["args"][argument] = value
                with self.subTest(index=index, argument=argument), self.assertRaises(ValueError):
                    p.companion_export(root, changed, files, archive, marker)
            with self.assertRaises(ValueError): p.companion_export(root, report, files, archive + b"changed", marker)
            with self.assertRaises(ValueError): p.companion_export(root, report, files, archive, marker + b"changed")

    def test_exception_retention_keeps_unfinished_original_bytes_and_never_accepts(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); source, out = root / "runtime", root / "out"
            source.mkdir(); out.mkdir()
            originals = {NAME: journal()[NAME][:-17], NAME.replace(".pndiag", ".pnresource"): b"PNRSTAT1\0partial"}
            for name, raw in originals.items(): (source / name).write_bytes(raw)
            (source / "unrelated.txt").write_bytes(b"not a journal")
            retained = p.retain_partial_journal(source, out)
            self.assertIs(retained["accepted"], False)
            self.assertEqual(len(retained["files"]), 2)
            for entry in retained["files"]:
                name = Path(entry["file"]).name
                self.assertEqual(p.checked(out, entry), originals[name])
                self.assertEqual((source / name).read_bytes(), originals[name])
            changed = dict(execution(), partial_journal=retained)
            with self.assertRaises(ValueError): p.execution_state(changed, PRODUCT, PRODUCT, 60)


class ReadbackWriterTests(unittest.TestCase):
    def test_actual_writer_emits_identical_lf_bytes_with_windows_text_translation(self):
        value = dict(schema=p.READBACK, passed=True, actual_seconds=60.015,
                     journal=dict(first_file=NAME, records=65), limitations=deepcopy(p.LIMITATIONS))
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            linux, windows = root / "linux.json", root / "windows.json"
            p.write_report(linux, value)
            real_open = Path.open

            def windows_open(path, *args, **kwargs):
                mode = args[0] if args else kwargs.get("mode", "r")
                if "b" not in mode and kwargs.get("newline") is None:
                    kwargs["newline"] = "\r\n"
                return real_open(path, *args, **kwargs)

            # Exercise actual text I/O with Windows' default newline behavior,
            # including on Linux; no reader or comparison normalizes its bytes.
            with patch.object(Path, "open", windows_open):
                p.write_report(windows, value)
            left, right = linux.read_bytes(), windows.read_bytes()
            self.assertEqual(left, right)
            self.assertNotIn(b"\r", right)
            self.assertTrue(right.endswith(b"\n"))
            self.assertEqual(json.loads(right), value)

    def test_report_writer_keeps_failed_observations_and_changed_outcomes_distinct(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            original = root / "original-failure.json"
            original_bytes = b'{"passed": false}\r\n'
            original.write_bytes(original_bytes)
            with self.assertRaises(FileExistsError):
                p.write_report(original, dict(passed=True))
            self.assertEqual(original.read_bytes(), original_bytes)
            passed, failed = root / "passed.json", root / "failed.json"
            p.write_report(passed, dict(passed=True))
            p.write_report(failed, dict(passed=False))
            self.assertNotEqual(passed.read_bytes(), failed.read_bytes())
            self.assertIs(json.loads(failed.read_bytes())["passed"], False)


class ProvenanceTests(unittest.TestCase):
    def test_product_controller_and_duration_are_separate_and_smoke_cannot_promote(self):
        self.assertEqual(p.profile(60, PRODUCT, PRODUCT), "native-smoke-60s")
        self.assertEqual(p.profile(21000, PRODUCT, CONTROLLER), "github-hosted-journal-5h50")
        for args in ((60, PRODUCT, CONTROLLER), (True, PRODUCT, PRODUCT), (20999, PRODUCT, CONTROLLER),
                     (28800, PRODUCT, CONTROLLER), (21000, "0" * 40, CONTROLLER)):
            with self.subTest(args=args), self.assertRaises(ValueError): p.profile(*args)

    def test_logger_off_failure_wrong_source_and_acceptance_flags_refused(self):
        p.execution_state(execution(), PRODUCT, PRODUCT, 60)
        for field, value in (("logger_enabled", False), ("clean_exits", 0), ("passed", False),
                             ("product_commit", CONTROLLER), ("controller_commit", CONTROLLER),
                             ("requested_seconds", 21000), ("full_T24_accepted", True), ("pid", 0),
                             ("cleanup_errors", ["lost logger"])):
            with self.subTest(field=field), self.assertRaises(ValueError):
                p.execution_state(dict(execution(), **{field: value}), PRODUCT, PRODUCT, 60)
        changed = execution(); changed["limitations"]["device_cycles"] = True
        with self.assertRaises(ValueError): p.execution_state(changed, PRODUCT, PRODUCT, 60)

    def test_verified_retained_producer_keeps_exact_product_and_controller(self):
        p.producer(metadata(), PRODUCT, CONTROLLER, ARCHIVE)
        for section, key, value in (("inputs", "producer_run", True), ("inputs", "producer_attempt", 0),
            ("inputs", "source_commit", CONTROLLER), ("run", "repository", "other/repo"),
            ("run", "head_repository", "other/repo"), ("run", "path", ".github/workflows/pianino-rust3187-reference.yml"),
            ("run", "status", "in_progress"), ("artifact", "expired", True), ("artifact", "id", 457),
            ("artifact", "digest", "https://arbitrary.invalid/file")):
            changed = metadata(); changed[section][key] = value
            with self.subTest(section=section, key=key), self.assertRaises(ValueError): p.producer(changed, PRODUCT, CONTROLLER, ARCHIVE)

    def test_missing_failed_or_ambiguous_portable_readback_never_admits(self):
        for mode in ("missing", "failed", "duplicate"):
            value = metadata()
            if mode == "missing": value["jobs"].pop()
            elif mode == "failed": value["jobs"][-1]["conclusion"] = "failure"
            else: value["jobs"].append(dict(value["jobs"][-1], id=4))
            with self.subTest(mode=mode), self.assertRaises(ValueError): p.producer(value, PRODUCT, CONTROLLER, ARCHIVE)

    def test_original_artifact_corruption_missing_member_and_wrong_native_source_refuse_before_extraction(self):
        for mode in ("digest", "missing", "duplicate", "native-source", "source-tree", "promoted"):
            meta = metadata(); inner = b"not a PE or native evidence; envelope refusal only"
            inner_sha = p.digest(inner); meta["inputs"]["portable_sha256"] = inner_sha
            files = {p.PACKAGE: inner,
                "package.json": dict(schema="pianino.unified-r2.package.v1", source_commit=PRODUCT,
                                      portable_sha256=inner_sha, full_m0_verified=False),
                "source-binding.json": dict(schema="pianino.unified-r2.source.v1", design_revision="unified-r2",
                                             commit=PRODUCT, tree=meta["run"]["tree_id"]),
                "result-native.json": dict(schema="pianino.unified-r2.readback.v1", passed=True,
                                            source_commit=PRODUCT, portable_sha256=inner_sha, full_m0_verified=False)}
            if mode == "missing": del files["result-native.json"]
            elif mode == "native-source": files["result-native.json"]["source_commit"] = CONTROLLER
            elif mode == "source-tree": files["source-binding.json"]["tree"] = "f" * 40
            elif mode == "promoted": files["result-native.json"]["full_m0_verified"] = True
            output = io.BytesIO()
            with zipfile.ZipFile(output, "w") as archive:
                for name, value in files.items(): archive.writestr(name, value if type(value) is bytes else json.dumps(value).encode())
                if mode == "duplicate":
                    import warnings
                    with warnings.catch_warnings():
                        warnings.simplefilter("ignore", UserWarning)
                        archive.writestr(p.PACKAGE, inner)
            outer = output.getvalue()
            meta["artifact"].update(size_in_bytes=len(outer), digest="sha256:" + p.digest(outer))
            if mode == "digest": outer = outer[:-1] + bytes((outer[-1] ^ 1,))
            with tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                (root / "producer-artifact.zip").write_bytes(outer)
                (root / "producer-api.json").write_text(json.dumps(meta))
                with self.subTest(mode=mode), self.assertRaises(ValueError):
                    p.admit(root, PRODUCT, CONTROLLER, inner_sha)
                self.assertFalse((root / "candidate.zip").exists())

    def test_dispatch_rejects_untrusted_input_before_any_rest_access(self):
        node = shutil.which("node")
        self.assertIsNotNone(node, "Node is needed to execute the actual dispatch guard")
        script = p.ROOT / ".github/scripts/portable_journal_retained.js"
        good = {key: str(value) for key, value in metadata()["inputs"].items()}
        bad = [dict(good, **{key: value}) for key, value in (
            ("producer_run", "0"), ("producer_run", "1; echo leaked"), ("producer_attempt", "-1"),
            ("producer_attempt", "1000"), ("artifact_id", "9007199254740992"),
            ("source_commit", PRODUCT.upper()), ("source_commit", "https://arbitrary.invalid"),
            ("portable_sha256", "0" * 64))]
        bad.append(dict(good, url="https://arbitrary.invalid"))
        for flags in itertools.product((False, True), repeat=5):
            if 0 < sum(flags) < 5: bad.append({key: value if flag else "" for (key, value), flag in zip(good.items(), flags)})
        source = """
const loader = require(process.argv[1]);
const values = JSON.parse(process.argv[2]);
(async () => {
  const results = [];
  for (const inputs of values) {
    let touched = false;
    const github = new Proxy({}, {get() {touched = true; throw Error('REST touched');}});
    try {await loader({github, context: {repo: {owner: 'joker1228550', repo: 'Pianino-Autoplay'},
      sha: 'b'.repeat(40), payload: {inputs}}, core: {}}); results.push({refused: false, touched});}
    catch (error) {results.push({refused: true, touched});}
  }
  process.stdout.write(JSON.stringify(results));
})();
"""
        result = subprocess.run([node, "-e", source, str(script), json.dumps(bad)], capture_output=True, check=True, timeout=10)
        self.assertEqual(json.loads(result.stdout), [dict(refused=True, touched=False)] * len(bad))

    def test_actual_node_loader_preserves_exact_original_artifact_and_api_pins(self):
        node = shutil.which("node"); self.assertIsNotNone(node)
        meta = metadata(); blob = b"retained artifact download boundary fixture; not native evidence"
        meta["artifact"].update(size_in_bytes=len(blob), digest="sha256:" + p.digest(blob))
        source = """
const loader = require(process.argv[1]), meta = JSON.parse(process.argv[2]);
const blob = Buffer.from(process.argv[3], 'base64'), inputs = {};
for (const [key,value] of Object.entries(meta.inputs)) inputs[key] = String(value);
const seen = [], outputs = {}, run = {...meta.run, repository: {full_name: meta.repository},
  head_repository: {full_name: meta.repository}, head_commit: {tree_id: meta.run.tree_id}};
const github = {
  request: async (route, args) => {seen.push({route,args}); return {data: run};},
  paginate: async (route,args) => {seen.push({route,args}); return [...meta.jobs].reverse();},
  rest: {actions: {
    listWorkflowRunArtifacts: async args => {seen.push({route:'artifacts',args}); return {data: {total_count:1,artifacts:[meta.artifact]}};},
    downloadArtifact: async args => {seen.push({route:'download',args}); return {data:blob};}
  }}
};
(async () => {
  await loader({github, inputs, context: {repo:{owner:'joker1228550',repo:'Pianino-Autoplay'},sha:meta.controller_commit},
    core:{setOutput:(key,value)=>{outputs[key]=value;}, info:()=>{}}});
  process.stdout.write(JSON.stringify({seen,outputs}));
})().catch(error => {process.stderr.write(String(error)); process.exitCode=1;});
"""
        with tempfile.TemporaryDirectory() as temp:
            result = subprocess.run([node, "-e", source, str(p.ROOT / ".github/scripts/portable_journal_retained.js"),
                json.dumps(meta), base64.b64encode(blob).decode()], env=dict(os.environ, RUNNER_TEMP=temp),
                capture_output=True, check=True, timeout=10)
            response = json.loads(result.stdout)
            self.assertEqual(response["outputs"], dict(product_commit=PRODUCT, portable_sha256=ARCHIVE))
            calls = response["seen"]
            self.assertEqual(len(calls), 4)
            self.assertEqual(calls[0]["args"], dict(owner="joker1228550", repo="Pianino-Autoplay", run_id=123, attempt_number=1))
            self.assertEqual(calls[-1]["args"], dict(owner="joker1228550", repo="Pianino-Autoplay", artifact_id=456, archive_format="zip"))
            retained = Path(temp) / "journal-retained-input"
            self.assertEqual((retained / "producer-artifact.zip").read_bytes(), blob)
            actual = json.loads((retained / "producer-api.json").read_bytes())
            self.assertEqual(p.producer(actual, PRODUCT, CONTROLLER, ARCHIVE), meta)

    def test_registered_gateway_preserves_historical_route_only_when_all_pins_absent(self):
        text = (p.ROOT / ".github/workflows/pianino-portable-soak.yml").read_text()
        expressions = {}
        for job in ("native", "journal"):
            block = re.search(r"^  " + job + r":\n(.*?)(?=^  [a-z]|\Z)", text, re.M | re.S)[1]
            expression = re.search(r"if: \$\{\{ (.*?) \}\}", block)[1]
            expression = expression.replace("inputs.", "").replace("||", " or ").replace("!", "not ")
            parsed = ast.parse(expression, mode="eval")
            self.assertTrue(all(isinstance(node, (ast.Expression, ast.BoolOp, ast.Or, ast.UnaryOp, ast.Not, ast.Name, ast.Load)) for node in ast.walk(parsed)))
            expressions[job] = compile(parsed, "gateway-condition", "eval")
        keys = tuple(metadata()["inputs"])
        for flags in itertools.product((False, True), repeat=5):
            context = dict(zip(keys, flags))
            with self.subTest(flags=flags):
                self.assertEqual(bool(eval(expressions["native"], {"__builtins__": {}}, context)), not any(flags))
                self.assertEqual(bool(eval(expressions["journal"], {"__builtins__": {}}, context)), any(flags))
        self.assertIn("uses: ./.github/workflows/pianino-portable-journal-soak.yml", text)
        self.assertIn("--seconds 600", text)


if __name__ == "__main__":
    unittest.main()
