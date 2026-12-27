"""Hostile retained-byte mutations. Synthetic cases are never native evidence."""
from copy import deepcopy
import ast
from hashlib import sha256
import io
import json
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch
from types import SimpleNamespace

import document_export_receipt as reader
from accessibility_versions_fixture import project_bytes
from attempt_review_receipt import fixture_bytes
from browser_receipt import png_bytes
from r2_personal_assist_inputs import bank_bytes, variant_bytes


def node(identity, *, pid=7, hwnd=17, role=50000, enabled=True, name=None, patterns=None, parent="pianino.studio"):
    return dict(automation_id=identity, process_id=pid, native_window_handle=hwnd if identity == "pianino.studio" else 0,
        name=name or identity, control_type=role, patterns=[10000] if patterns is None else patterns,
        enabled=enabled, focusable=True, focused=False, offscreen=False, control=True, content=True,
        bounds_empty=False, bounds=[20, 20, 880, 520] if identity == "pianino.studio" else [44, 70, 100, 25],
        parent="" if identity == "pianino.studio" else parent)


class Evidence:
    """Small synthetic state machine, with real transcript bytes and hashes."""
    def __init__(self):
        self.report = dict(commands=[], observations=[], client=dict(ready=True, apartment="MTA", api="System.Windows.Automation"), client_exit=0)
        self.owners = {name: dict(label=name, pid=7+i, hwnd=17+i) for i, name in enumerate(reader.PROCESSES)}
        self.files = {"library-before.pnlib": b"synthetic-library-byte-identity", **{name: b"published-" + name.encode()
            for name in (reader.OUTPUTS[label] for label in reader.SUCCESS_FORMATS)}}
        self.replies = [self.report["client"]]
        self.process, self.page, self.state, self.version = None, "home", "initial", "working"
        self.visit, self.revision, self.published = 1, 1, False
        self.velocity, self.applied = 60, False
        for label, op, prefix in reader.ACTIONS:
            if op == "bind":
                self.process = label.removesuffix("-bind")
                self.page, self.state, self.version = "home", "initial", "working"
                self.visit, self.revision, self.published = 1, 1, False
                self.velocity, self.applied = 60, False
            if op not in ("bind", "quit"): self.observe(label + "-before")
            request = dict(op=op)
            if prefix is not None:
                request["id"] = self.identity(prefix) if prefix.startswith("export.") else prefix
            if op in ("invoke", "select", "range"): request.update(text="", number=0)
            if op == "range": request["number"] = 91
            if op in ("keep", "retained-invoke"): request["key"] = "wav-old-save"
            reply = dict(ok=True, result=True)
            if op == "bind":
                owner = self.owners[self.process]
                request.update(pid=owner["pid"], hwnd=owner["hwnd"])
                reply["result"] = dict(process_id=owner["pid"], native_window_handle=owner["hwnd"], automation_id="pianino.studio")
            elif op == "keep":
                reply["result"] = dict(process_id=self.owners[self.process]["pid"], automation_id=request["id"], retained_invoke=True, patterns=[10000])
            elif op == "retained-invoke":
                reply = dict(ok=False, error="System.Windows.Automation.ElementNotAvailableException", hresult=-2147220991)
            elif label.endswith("disabled-save"):
                reply = dict(ok=False, error="System.Windows.Automation.ElementNotEnabledException", hresult=-2147220992)
            self.command(label, request, reply)
            self.advance(label, prefix)
            for step, boundary in reader.BOUNDARIES.items():
                if boundary == label: self.observe(step)

    def identity(self, prefix):
        return f"{prefix}:visit:{self.visit}:revision:{self.revision}"

    def command(self, label, request, reply):
        self.report["commands"].append(dict(label=label, request=request))
        self.replies.append(reply)

    def advance(self, label, prefix):
        if label.endswith("open-library"): self.page = "library"
        elif label.endswith("open-song"): self.page = "studio"
        elif prefix == "studio.source": self.page = "source"
        elif prefix == "source.action.edit": self.page = "draft"
        elif prefix == "source.field.velocity": self.velocity = 91
        elif prefix == "source.action.apply": self.page, self.applied = "source", True
        elif prefix == "source.action.back": self.page = "studio"
        elif prefix == "workspace.more": self.page = "more"
        elif prefix == "studio.export":
            self.page, self.state, self.revision = "export", "initial", 1
            self.visit = 2 if label == "project-open-existing" else 1
        elif prefix and prefix.startswith("export.format."):
            self.version = "original" if self.process == "original-midi" else "adapted" if self.process == "game-refusal" else "working"
            self.revision += 1
        elif prefix == "export.destination": self.revision += 1
        elif prefix == "export.preview":
            self.state = "game" if self.process == "game-refusal" else "exists" if self.published else "prepared"
            self.revision += 1
        elif prefix == "export.acknowledge": self.state, self.revision = "ack", self.revision + 1
        elif prefix == "export.version.original": self.state, self.version, self.revision = "invalid", "original", self.revision + 1
        elif prefix == "export.save" and label.endswith("-save") and not label.endswith(("keep-save", "disabled-save")):
            self.state, self.revision, self.published = "saved", self.revision + 1, True
        elif prefix == "export.cancel": self.page = "studio"

    def nodes(self):
        owner = self.owners[self.process]
        def make(identity, **kwargs): return node(identity, pid=owner["pid"], hwnd=owner["hwnd"], **kwargs)
        rows = {"pianino.studio": make("pianino.studio", role=50033, patterns=[])}
        if self.page == "export":
            names = ["export.format." + name for name in reader.FORMATS] + ["export.version." + name for name in reader.VERSIONS]
            names += ["export." + name for name in ("destination", "replace.select", "preview", "acknowledge", "save", "cancel")]
            for prefix in names:
                enabled = True
                if prefix == "export.save": enabled = self.state == "ack" or (self.state == "prepared" and self.process == "project")
                if prefix == "export.acknowledge": enabled = self.state in ("prepared", "ack") and self.process != "project"
                label = "✓ Подтверждаю ограничения" if prefix == "export.acknowledge" and self.state == "ack" else prefix
                if prefix == "export.replace.select": label = "Замена существующего"
                identity = self.identity(prefix)
                rows[identity] = make(identity, enabled=enabled, name=label)
            rows["export.composition.page"] = make("export.composition.page", role=50020, patterns=[], name="Состав и ограничения · страница 1 из 2")
            if self.state in ("prepared", "ack"):
                label = {"project": "Проект .pianino", "original-midi": "Копия исходного MIDI",
                         "edited-midi": "MIDI с правками", "text": "Текст нот", "wav": "WAV"}[self.process]
                version = "исходная" if self.version == "original" else "рабочая"
                identity = f"export.composition.{self.revision}.0"
                rows[identity] = make(identity, role=50020, patterns=[], name=f"{label} · {version} версия")
            else:
                status = {"initial": "Выберите формат", "saved": "Сохранено: local path", "invalid": "Параметры изменены. Просмотрите состав перед сохранением.",
                    "exists": reader.EXISTS_REFUSAL, "game": reader.GAME_REFUSAL}[self.state]
                rows["screen.status"] = make("screen.status", role=50020, patterns=[], name=status)
        elif self.page == "source":
            rows["source.notes"] = make("source.notes", role=50008, patterns=[])
            rows["source.notes"]["selection"] = ["source.note.0.3"]
            note = make("source.note.0.3", role=50007, patterns=[10010], parent="source.notes")
            note.update(selected=True, selection_container="source.notes")
            rows["source.note.0.3"] = note
            rows["source.action.edit"] = make("source.action.edit")
            rows["source.action.back"] = make("source.action.back")
        elif self.page == "draft":
            rows["source.field.velocity"] = make("source.field.velocity", role=50015, patterns=[10003])
            rows["source.field.velocity"].update(range=[self.velocity, 1, 127, 1, 10], range_readonly=False)
            rows["source.action.apply"] = make("source.action.apply")
        elif self.page == "library":
            rows["library.list"] = make("library.list", role=50008, patterns=[])
            song = make("library.song.43", role=50007, patterns=[10000, 10010, 10017], name="Original nine-note exercise", parent="library.list")
            song.update(selected=False, selection_container="library.list")
            rows["library.song.43"] = song
        else:
            identity = {"home": "home.music", "studio": "workspace.more", "more": "studio.export"}[self.page]
            rows[identity] = make(identity)
            if self.page == "more":
                rows["studio.source"] = make("studio.source")
            if self.page == "studio":
                rows["studio.mode.semi"] = make("studio.mode.semi")
                rows["studio.mode.semi"]["selected"] = True
        for i, row in enumerate(rows.values(), 1):
            row["runtime_id"] = [42, i]
            if row["automation_id"] != "pianino.studio":
                row["bounds"] = [44 + (i % 4) * 190, 60 + (i // 4) * 50, 170, 30]
        return rows

    def observe(self, step):
        owner, nodes = self.owners[self.process], self.nodes()
        self.command(step + "-snapshot-0", dict(op="snapshot"), dict(ok=True, result=dict(process_id=owner["pid"], focused="", nodes=list(nodes.values()))))
        state = dict(target=reader.OUTPUTS[self.process], exists=self.published, regular=self.published,
            source_sha256=reader.digest(fixture_bytes()), library_sha256=reader.digest(self.files["library-before.pnlib"]))
        if self.published:
            raw = self.files[reader.OUTPUTS[self.process]]
            state.update(bytes=len(raw), sha256=reader.digest(raw))
        self.report["observations"].append(dict(step=step, command=len(self.report["commands"]), process=self.process,
            pid=owner["pid"], hwnd=owner["hwnd"], kind="studio", size=[880, 520], phase="Ready",
            values={"0": 0, "43": 0, "981": 0, "70": 9, "286": 43}, game_open=0,
            project_sha256="b" * 64, document_metrics={"18": int(self.velocity != 60), "19": int(self.applied)}, file_state=state))

    def retain(self, root):
        lines = [(json.dumps(reply, ensure_ascii=False, separators=(",", ":")) + "\n").encode() for reply in self.replies]
        for i, (row, line) in enumerate(zip(self.report["commands"], lines[1:]), 1):
            row.update(ordinal=i, response_bytes=len(line), response_sha256=reader.digest(line))
        raw = b"".join(lines)
        (root / "uia.jsonl").write_bytes(raw)
        self.report["transcript"] = dict(file="uia.jsonl", bytes=len(raw), sha256=reader.digest(raw))


class ExportEvidenceControls(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.case = Evidence()

    def check(self, case=None):
        case = case or self.case
        case.retain(self.root)
        snapshots = reader.transcript(self.root, case.report, case.owners)
        return reader.observations(case.report, snapshots, case.owners, case.files)

    def row(self, step, case=None):
        return next(row for row in (case or self.case).report["observations"] if row["step"] == step)

    def snapshot(self, step, case=None):
        case = case or self.case
        return case.replies[self.row(step, case)["command"]]["result"]["nodes"]

    def action(self, label, case=None):
        case = case or self.case
        index = next(i for i, row in enumerate(case.report["commands"]) if row["label"] == label)
        return case.report["commands"][index], case.replies[index+1]

    def test_complete_synthetic_reader_control_is_accepted(self):
        self.assertEqual(len(self.check()), len(reader.BOUNDARIES) + sum(op not in ("bind", "quit") for _, op, _ in reader.ACTIONS))

    def test_preview_write_is_refused_even_with_matching_published_hash(self):
        for step in ("project-preview", "original-midi-preview", "edited-midi-preview", "text-preview", "wav-preview", "wav-stale-refused", "game-refusal-preview"):
            case = deepcopy(self.case)
            state = self.row(step, case)["file_state"]
            state.update(exists=True, regular=True, bytes=7, sha256=reader.digest(b"written"))
            with self.subTest(step=step), self.assertRaisesRegex(ValueError, "before Save"): self.check(case)

    def test_existing_target_mutation_is_refused(self):
        for field, value in (("sha256", "a" * 64), ("bytes", 17), ("exists", False), ("regular", False)):
            case = deepcopy(self.case)
            self.row("project-existing-refused", case)["file_state"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): self.check(case)

    def test_source_and_pnlib_mutations_are_refused_at_each_live_boundary(self):
        for step, field in (("wav-preview", "source_sha256"), ("project-existing-save-refused", "library_sha256")):
            case = deepcopy(self.case)
            self.row(step, case)["file_state"][field] = "a" * 64
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "source/PNlib"): self.check(case)

    def test_live_book_savepoint_and_document_identity_must_not_change(self):
        for field, value in (("project_sha256", "c" * 64), ("document_metrics", {"18": 1, "19": 0})):
            case = deepcopy(self.case)
            self.row("project-saved", case)[field] = value
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "active Book"): self.check(case)

    def test_retained_save_cannot_succeed_or_fail_for_an_unrelated_reason(self):
        for replacement in (dict(ok=True, result=True), dict(ok=False, hresult=-2147220992, error="System.Windows.Automation.ElementNotEnabledException"),
                dict(ok=False, hresult=-2147220991, error="System.NullReferenceException")):
            case = deepcopy(self.case)
            _, reply = self.action("wav-stale-save", case)
            reply.clear(); reply.update(replacement)
            with self.subTest(replacement=replacement), self.assertRaises(ValueError): self.check(case)

    def test_stale_save_must_cross_revision_in_the_same_visit(self):
        for visit, revision in ((2, 6), (1, 1)):
            case = deepcopy(self.case)
            nodes = self.snapshot("wav-stale-save-before", case)
            for row in nodes:
                match = reader.STAMP.fullmatch(row["automation_id"])
                if match: row["automation_id"] = f"{match[1]}:visit:{visit}:revision:{revision}"
            with self.subTest(visit=visit, revision=revision), self.assertRaises(ValueError): self.check(case)

    def test_lossy_ack_cannot_be_skipped_or_reported_as_enabled_save_before_ack(self):
        case = deepcopy(self.case)
        command, _ = self.action("original-midi-ack", case)
        command["request"]["id"] = command["request"]["id"].replace("acknowledge", "save")
        with self.assertRaisesRegex(ValueError, "identity differs"): self.check(case)
        for step in ("original-midi-preview", "wav-preview", "wav-original-preview"):
            case = deepcopy(self.case)
            next(row for row in self.snapshot(step, case) if row["automation_id"].startswith("export.save:"))["enabled"] = True
            with self.subTest(step=step), self.assertRaises(ValueError): self.check(case)

    def test_export_format_and_version_are_read_from_drawn_composition(self):
        for step in ("original-midi-preview", "wav-original-ready"):
            case = deepcopy(self.case)
            next(row for row in self.snapshot(step, case) if row["automation_id"].startswith("export.composition.")
                and row["automation_id"] != "export.composition.page")["name"] = "WAV · рабочая версия"
            with self.subTest(step=step), self.assertRaises(ValueError): self.check(case)

    def test_existing_target_refusal_must_remain_in_default_new_copy_mode(self):
        for value in ("✓ Замена существующего · выбран", "Замена разрешена"):
            case = deepcopy(self.case)
            next(row for row in self.snapshot("project-existing-refused", case)
                 if row["automation_id"].startswith("export.replace.select:"))["name"] = value
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, "unexpectedly selected replacement"):
                self.check(case)
        case = deepcopy(self.case)
        row = next(row for row in self.snapshot("project-existing-refused", case)
                   if row["automation_id"].startswith("export.replace.select:"))
        row["automation_id"] = row["automation_id"].replace("export.replace.select:", "export.replace.confirm:")
        with self.assertRaisesRegex(ValueError, "action inventory differs"): self.check(case)

    def test_game_without_review_is_an_actual_refusal_never_a_format_success(self):
        for value in ("Сохранено: export-game.mid", "Unexpected failure", "Нет устройства"):
            case = deepcopy(self.case)
            next(row for row in self.snapshot("game-refusal-preview", case) if row["automation_id"] == "screen.status")["name"] = value
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, "wrong visible refusal"): self.check(case)

    def test_disabled_save_cannot_report_success(self):
        for label in ("project-disabled-save", "game-refusal-disabled-save"):
            case = deepcopy(self.case)
            _, reply = self.action(label, case)
            reply.clear(); reply.update(ok=True, result=True)
            with self.subTest(label=label), self.assertRaises(ValueError): self.check(case)

    def test_rehashed_transcript_cannot_rebind_snapshot_to_other_owner(self):
        for field, value in (("process_id", 99), ("native_window_handle", 99)):
            case = deepcopy(self.case)
            self.snapshot("project-preview", case)[0][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): self.check(case)

    def test_fresh_action_cannot_use_old_revision_even_after_rehash(self):
        case = deepcopy(self.case)
        command, _ = self.action("wav-preview-original", case)
        command["request"]["id"] = "export.preview:visit:1:revision:1"
        with self.assertRaisesRegex(ValueError, "stale current ID"): self.check(case)

    def test_invented_current_tree_or_missing_fresh_snapshot_is_refused(self):
        case = deepcopy(self.case)
        command, _ = self.action("wav-preview-original", case)
        index = case.report["commands"].index(command)
        case.report["commands"][index-1]["label"] = "wav-preview-snapshot-0"
        with self.assertRaises(ValueError): self.check(case)
        case = deepcopy(self.case)
        nodes = self.snapshot("wav-preview", case)
        extra = deepcopy(next(row for row in nodes if row["automation_id"].startswith("export.save:")))
        extra["automation_id"] = "export.save:visit:1:revision:99"; extra["runtime_id"] = [42, 99]
        extra["bounds"] = [44, 480, 170, 30]
        nodes.append(extra)
        with self.assertRaisesRegex(ValueError, "mixed visit"): self.check(case)

    def test_snapshot_actions_and_observations_cannot_be_reordered_or_omitted(self):
        case = deepcopy(self.case)
        case.report["observations"][4], case.report["observations"][5] = case.report["observations"][5], case.report["observations"][4]
        with self.assertRaises(ValueError): self.check(case)
        case = deepcopy(self.case)
        case.report["observations"].remove(self.row("wav-stale-refused", case))
        with self.assertRaisesRegex(ValueError, "missing actual observations"): self.check(case)

    def test_project_reader_checks_payload_not_only_outer_hash(self):
        raw = project_bytes(fixture_bytes(), "Original nine-note exercise.mid")
        self.assertEqual(reader.project(raw)["notes"], 9)
        for position in (12, 24, 28, len(raw)-37):
            bad = bytearray(raw); bad[position] ^= 1; bad[-32:] = sha256(bad[:-32]).digest()
            with self.subTest(position=position), self.assertRaises(ValueError): reader.project(bytes(bad))
        with self.assertRaises(ValueError): reader.project(project_bytes(fixture_bytes(True), "Original nine-note exercise.mid"))

    def test_edit_requires_exact_note_velocity_and_applied_revision(self):
        for step, field, value in (("edited-midi-velocity-changed", "range", [60, 1, 127, 1, 10]),
                                   ("edited-midi-edit-open", "range_readonly", True)):
            case = deepcopy(self.case)
            next(row for row in self.snapshot(step, case) if row["automation_id"] == "source.field.velocity")[field] = value
            with self.subTest(step=step), self.assertRaisesRegex(ValueError, "velocity"): self.check(case)
        case = deepcopy(self.case)
        self.row("edited-midi-applied", case)["document_metrics"]["19"] = 0
        with self.assertRaisesRegex(ValueError, "advance"): self.check(case)

    def test_edit_transport_rejects_omitted_extra_and_changed_fields(self):
        for label, expected in (
            ("edited-midi-select-first", dict(op="select", id="source.note.0.3", text="", number=0)),
            ("edited-midi-velocity", dict(op="range", id="source.field.velocity", text="", number=91)),
        ):
            self.assertEqual(self.action(label)[0]["request"], expected)
            for field, value in (("text", "other"), ("number", True), ("number", 92),
                                 ("id", "source.note.0.4"), ("extra", 1)):
                case = deepcopy(self.case)
                self.action(label, case)[0]["request"][field] = value
                with self.subTest(label=label, field=field, value=value), self.assertRaises(ValueError):
                    self.check(case)
            for field in ("text", "number"):
                case = deepcopy(self.case)
                del self.action(label, case)[0]["request"][field]
                with self.subTest(label=label, omitted=field), self.assertRaises(ValueError):
                    self.check(case)

    def test_edit_cannot_rebind_the_source_when_dirty_or_applied_revision_changes(self):
        for boundary in ("edited-midi-velocity-changed", "edited-midi-applied"):
            case = deepcopy(self.case)
            start = self.row(boundary, case)["command"]
            for row in case.report["observations"]:
                if row["process"] == "edited-midi" and row["command"] >= start:
                    row["project_sha256"] = "c" * 64
            with self.subTest(boundary=boundary), self.assertRaisesRegex(ValueError, "Book/source"): self.check(case)

    def test_edited_midi_rejects_unchanged_and_changed_non_note_events(self):
        original = fixture_bytes()
        edited = original.replace(b"\x90\x24\x3c", b"\x90\x24\x5b", 1)
        self.assertEqual(reader.edited_midi(edited)["changed_note"], "0.3")
        cases = (original, edited[:-1], edited.replace(b"\xc0\0", b"\xc0\x01", 1),
                 edited.replace(b"\x07\xa1\x20", b"\x07\xa1\x21", 1),
                 edited.replace(b"\x80\x24\0", b"\x80\x24\x01", 1))
        for raw in cases:
            with self.subTest(raw=raw.hex()), self.assertRaisesRegex(ValueError, "edited MIDI"): reader.edited_midi(raw)

    def test_text_projection_checks_all_onsets_holds_and_velocities(self):
        expected = " ".join(["1<500,4800,60>", *(["t<600,100,85>"] * 7), "t<100,100,85>"]).encode()
        self.assertEqual(reader.notation_text(expected)["notes"], 9)
        for raw in (expected.replace(b"4800", b"4000"), expected.replace(b"600", b"601", 1),
                    expected.replace(b",85>", b",84>", 1), expected.replace(b"t<", b"r<", 1),
                    expected + b" t<100,100,85>", b"\xff" + expected):
            with self.subTest(raw=raw), self.assertRaises(ValueError): reader.notation_text(raw)

    def test_wav_reader_rejects_silence_partial_stream_wrong_channels_and_header_only(self):
        frames = 211680
        pcm = struct.pack("<hh", 100, -100) * frames
        raw = b"RIFF" + struct.pack("<I", 36 + len(pcm)) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 2, 44100, 176400, 4, 16) + b"data" + struct.pack("<I", len(pcm)) + pcm
        self.assertEqual(reader.wav(raw)["frames"], frames)
        cases = [raw[:44], raw[:-4], raw[:44] + bytes(len(pcm)), raw[:44] + struct.pack("<hh", 100, 0) * frames]
        bad = bytearray(raw); struct.pack_into("<H", bad, 22, 1); cases.append(bytes(bad))
        bad = bytearray(raw); struct.pack_into("<I", bad, 24, 48000); cases.append(bytes(bad))
        for bad in cases:
            with self.subTest(length=len(bad)), self.assertRaises(ValueError): reader.wav(bad)


class CompleteRetainedByteControls(unittest.TestCase):
    """Only git provenance is patched; filesystem/PE/PNG/UIA readers are real."""
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name) / "proof/document-export"
        self.root.mkdir(parents=True)
        self.binary = self.root.parent / "bin"
        self.binary.mkdir()
        self.case = Evidence()
        case = self.case
        pe = bytearray(128)
        pe[:2] = b"MZ"; struct.pack_into("<I", pe, 60, 64)
        pe[64:68] = b"PE\0\0"; struct.pack_into("<H", pe, 68, 0x8664); struct.pack_into("<H", pe, 88, 0x20b)
        (self.binary / "pianino-neon.exe").write_bytes(pe)
        (self.binary / "piano.bin").write_bytes(bank_bytes())
        inputs = dict(schema=reader.INPUT_SCHEMA, commit="a" * 40, tree="b" * 40, midi_sha256=reader.digest(fixture_bytes()),
            bank_sha256=reader.BANK_SHA256, exe_sha256=reader.digest(pe), exe_bytes=len(pe))
        midi, variant, corrupt = fixture_bytes(), variant_bytes(), reader.CORRUPT_MIDI
        index = bytearray(b"PNMUSIC1" + struct.pack("<QII", 46, 3, 0))
        for ident, name, raw in ((43, "Original nine-note exercise", midi), (44, "Variant nine-note exercise", variant), (45, "ZZ corrupt local fixture", corrupt)):
            index.extend(struct.pack("<QB", ident, 0) + sha256(raw).digest())
            for value in (name, "C:\\isolated\\Music\\" + name + ".mid"):
                encoded = value.encode(); index.extend(struct.pack("<I", len(encoded)) + encoded)
        index.extend(sha256(index).digest())
        pcm = struct.pack("<hh", 100, -100) * 211680
        wav = b"RIFF" + struct.pack("<I", 36 + len(pcm)) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 2, 44100, 176400, 4, 16) + b"data" + struct.pack("<I", len(pcm)) + pcm
        edited = midi.replace(b"\x90\x24\x3c", b"\x90\x24\x5b", 1)
        text = " ".join(["1<500,4800,60>", *(["t<600,100,85>"] * 7), "t<100,100,85>"]).encode()
        files = dict(zip(reader.FILES, (json.dumps(inputs).encode(), midi, variant, corrupt, b"{}", midi, variant, corrupt,
            bytes(index), bytes(index), project_bytes(midi, "Original nine-note exercise.mid"), midi, edited, text, wav)))
        case.files = files
        for name, raw in files.items(): (self.root / name).write_bytes(raw)
        for row in case.report["observations"]:
            state = row["file_state"]
            state["library_sha256"] = reader.digest(index)
            if state["exists"]:
                raw = files[state["target"]]
                state.update(bytes=len(raw), sha256=reader.digest(raw))
        case.report.update(schema=reader.SCHEMA, commit="a" * 40, tree="b" * 40, source_files=[], execution_completed=True,
            clean_exits=len(reader.PROCESSES), cleanup_errors=[], elapsed_ms=10000, fixture_clocked_output=True, synthetic_bank=True,
            picker_environment_fixture=True, owned_keys=[], preference_checks=[], **dict.fromkeys(reader.FLAGS, False),
            exe_sha256=inputs["exe_sha256"], bank_sha256=inputs["bank_sha256"], captures=[], launch_attempts=[])
        args = ["C:\\bin\\pianino-neon.exe", "--ci", "--extended-keys", "--layout", "virtual", "C:\\bin\\piano.bin"]
        for name, owner in case.owners.items():
            owner["args"] = args
            case.report["launch_attempts"].append(dict(label=name, pid=owner["pid"], args=args,
                ci_bank_fixture=reader.CI_BANK_FIXTURE, export_target="C:\\proof\\" + reader.OUTPUTS[name]))
        case.report["processes"] = list(case.owners.values())
        case.report["process_exits"] = [dict(label=name, pid=owner["pid"], code=0) for name, owner in case.owners.items()]
        # Deliberately generated test pixels, never presented as a Windows PNG.
        pixels = b"".join(bytes((170 + (i % 9), 20, 40)) for i in range(880 * 520))
        png = png_bytes(880, 520, pixels)
        for name, step in reader.CAPTURES.items():
            (self.root / name).write_bytes(png)
            observed = next(row for row in case.report["observations"] if row["step"] == step)
            case.report["captures"].append(dict(file=name, width=880, height=520, dpi=96, bytes=len(png), sha256=reader.digest(png),
                colors=9, step=step, command=observed["command"], process=observed["process"], pid=observed["pid"],
                hwnd=observed["hwnd"], capture_hwnd=observed["hwnd"], kind="studio", capture="WM_PRINTCLIENT/owned destination; exact submitted bytes"))
        case.report["files"] = [dict(file=name, bytes=len(raw), sha256=reader.digest(raw)) for name, raw in files.items()]

    def verify(self):
        self.case.retain(self.root)
        (self.root / "check.json").write_text(json.dumps(self.case.report), encoding="utf-8")
        with patch.object(reader, "source_tree", return_value="b" * 40), patch.object(reader, "source_binding", return_value=[]):
            return reader.verify(self.root, "a" * 40)

    def test_complete_reader_limits_success_claims_to_five_actual_formats(self):
        result = self.verify()
        self.assertEqual(result["actual_success_formats"], ["project", "original-midi", "edited-midi", "text", "wav"])
        self.assertEqual(result["edited_midi"]["exported_velocity"], 91)
        self.assertEqual(result["text"]["duration_ms"], 4800)
        self.assertEqual(result["actual_game_midi"], "refused-without-accepted-plan")
        self.assertFalse(result["native_file_dialog_verified"])
        self.assertFalse(result["full_tz_accepted"])

    def test_png_cannot_cross_owner_or_preview_boundary(self):
        original = deepcopy(self.case.report["captures"])
        for field, value in (("capture_hwnd", 99), ("command", 1), ("width", 881), ("process", "game-refusal"), ("dpi", 120)):
            self.case.report["captures"] = deepcopy(original)
            self.case.report["captures"][0][field] = value
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "PNG ownership"): self.verify()

    def test_rehashed_flat_png_is_refused(self):
        capture = self.case.report["captures"][0]
        raw = png_bytes(880, 520, b"\xff\xff\xff" * 880 * 520)
        (self.root / capture["file"]).write_bytes(raw)
        capture.update(bytes=len(raw), sha256=reader.digest(raw), colors=1)
        with self.assertRaisesRegex(ValueError, "blank preview PNG"): self.verify()

    def test_real_retained_binary_must_match_exact_input_digest(self):
        path = self.binary / "pianino-neon.exe"
        raw = bytearray(path.read_bytes()); raw[-1] = 1; path.write_bytes(raw)
        with self.assertRaisesRegex(ValueError, "binary digest differs"): self.verify()

    def test_unexpected_game_output_and_publication_stage_are_refused(self):
        for name in ("export-game.mid", "export-audio.wav.writing"):
            path = self.root / name; path.write_bytes(b"unexpected")
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "unexpected output"): self.verify()
            path.unlink()


class ProducerRouteControl(unittest.TestCase):
    def test_current_client_transport_matches_exact_edit_requests(self):
        # Exercise the real request serializer without starting PowerShell.
        # The previous fake route compared only (op, id), hiding this mismatch.
        source = ast.parse(Path(__file__).with_name("accessibility_window.py").read_bytes())
        client = next(item for item in source.body if isinstance(item, ast.ClassDef) and item.name == "Client")
        call = next(item for item in client.body if isinstance(item, ast.FunctionDef) and item.name == "call")
        declaration = ast.ClassDef(name="Transport", bases=[], keywords=[], body=[call], decorator_list=[])
        namespace = dict(json=json, sha256=sha256, require=reader.require)
        exec(compile(ast.fix_missing_locations(ast.Module(body=[declaration], type_ignores=[])),
                     "actual UIA request transport", "exec"), namespace)
        transport = namespace["Transport"]()
        transport.evidence, transport.command_limit = dict(commands=[]), 256
        transport.process = SimpleNamespace(stdin=io.BytesIO())
        transport.raw = b'{"ok":true}\n'
        transport.receive = lambda: dict(ok=True)
        transport.call("select-first", "select", id="source.note.0.3")
        transport.call("edit-velocity", "range", id="source.field.velocity", number=91)
        expected = [dict(op="select", id="source.note.0.3", text="", number=0),
                    dict(op="range", id="source.field.velocity", text="", number=91)]
        self.assertEqual([json.loads(line) for line in transport.process.stdin.getvalue().splitlines()], expected)
        self.assertEqual([row["request"] for row in transport.evidence["commands"]], expected)

    def test_compact_source_is_only_available_after_opening_more(self):
        evidence = Evidence()
        evidence.process, evidence.page = "edited-midi", "studio"
        nodes = evidence.nodes()
        self.assertIn("workspace.more", nodes)
        self.assertNotIn("studio.source", nodes)
        evidence.advance("edited-midi-more-source", "workspace.more")
        reader.button(evidence.nodes(), "studio.source")

    @staticmethod
    def client_prefixes():
        source = (Path(__file__).parent / "accessibility_client.cs").read_text()
        method = reader.re.search(r"static bool Ours\(string id\)\s*\{(.*?)\n    \}", source, reader.re.S).group(1)
        declaration = reader.re.search(r"string\[\] prefixes = \{(.*?)\};", method).group(1)
        prefixes = tuple(reader.re.findall(r'"([^"\\]+)"', declaration))
        if not prefixes or "id.StartsWith(prefix, StringComparison.Ordinal)" not in method:
            raise AssertionError("real C# client namespace policy changed")
        return prefixes

    def test_actual_client_policy_retains_export_nodes_without_accepting_other_namespaces(self):
        prefixes = self.client_prefixes()
        for prefix in (*("export.format." + name for name in reader.FORMATS), "export.composition.1.0", "export.composition.page",
                       "export.destination:visit:1:revision:1", "export.replace.confirm:visit:2:revision:3"):
            self.assertTrue(prefix.startswith(prefixes), prefix)
        for identity in ("exportation.save", "other.export.save", "Export.save", "xexport.save"):
            self.assertFalse(identity.startswith(prefixes), identity)

    def test_actual_producer_methods_execute_the_bounded_reader_contract(self):
        # Importing a Windows module on Linux is not a native test. Execute the
        # actual route methods against explicit synthetic UIA replies instead;
        # only platform I/O is replaced, so route drift cannot silently pass.
        folder = Path(__file__).parent
        route = ast.parse((folder / "document_export_window.py").read_bytes())
        own = next(item for item in route.body if isinstance(item, ast.ClassDef) and item.name == "Proof")
        wanted = {"run", "open_export", "stale_version", "edit_first_note", "invoke", "state"}
        methods = [item for item in own.body if isinstance(item, ast.FunctionDef) and item.name in wanted]
        personal = ast.parse((folder / "r2_personal_assist_window.py").read_bytes())
        base = next(item for item in personal.body if isinstance(item, ast.ClassDef) and item.name == "Proof")
        methods.append(next(item for item in base.body if isinstance(item, ast.FunctionDef) and item.name == "load_library"))
        namespace = vars(reader).copy()
        # The actual C18 client dropped the new export namespace before the
        # producer saw any buttons. Include its real policy in this control;
        # a synthetic tree with all IDs bypasses that integration boundary.
        prefixes = self.client_prefixes()
        declaration = ast.ClassDef(name="Route", bases=[], keywords=[], body=methods, decorator_list=[])
        exec(compile(ast.fix_missing_locations(ast.Module(body=[declaration], type_ignores=[])), "actual D02 producer route", "exec"), namespace)
        case = Evidence()
        observations = {row["step"]: row for row in case.report["observations"]}

        class Driver(namespace["Route"]):
            def __init__(self, root):
                self.root, self.recorded, self.pictures = root, [], []
                self.music, self.midi, self.variant, self.corrupt = (root / name for name in ("Music", "original.mid", "variant.mid", "corrupt.mid"))
                self.evidence = dict(files=[])
                self.client = SimpleNamespace(finish=lambda: self.call("client_quit", "quit"))

            def launch(self, label):
                self.label, self.target = label, self.root / reader.OUTPUTS[label]
                self.call(label + "-bind", "bind", pid=case.owners[label]["pid"], hwnd=case.owners[label]["hwnd"])

            def observe(self, step, check=None, phase="Ready"):
                row = observations[step]
                nodes = {item["automation_id"]: item for item in case.replies[row["command"]]["result"]["nodes"]
                         if item["automation_id"] == "pianino.studio" or item["automation_id"].startswith(prefixes)}
                if check is not None: self.assertion(check(nodes))
                return nodes

            @staticmethod
            def assertion(value):
                if not value: raise AssertionError("actual producer state predicate refused synthetic contract")

            @staticmethod
            def metric(key): return {286: 43, 70: 9, 981: 0, 42: 1}[key]

            def call(self, label, op, **args):
                match = reader.STAMP.fullmatch(args.get("id", ""))
                prefix = match[1] if match else args.get("id")
                self.recorded.append((label, op, prefix))
                index = next(i for i, row in enumerate(case.report["commands"]) if row["label"] == label)
                if label in {name + "-save" for name in reader.SUCCESS_FORMATS}:
                    self.target.write_bytes(case.files[self.target.name])
                return case.replies[index + 1]

            def shot(self, name): self.pictures.append(name)
            def close(self): pass
            def retain(self, path, name): pass

        with tempfile.TemporaryDirectory() as temporary:
            proof = Driver(Path(temporary))
            proof.run()
            self.assertEqual(tuple(proof.recorded), reader.ACTIONS)
            self.assertEqual(tuple(proof.pictures), tuple(reader.CAPTURES))
            self.assertTrue(proof.evidence["execution_completed"])


if __name__ == "__main__":
    unittest.main()
