"""Hostile E07 reader controls. Generated cases are never native evidence."""
import ast
import base64
from copy import deepcopy
import gzip
from hashlib import sha256
import json
from pathlib import Path
import struct
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import source_material_receipt as reader
from attempt_review_receipt import fixture_bytes
from browser_receipt import png_bytes
from r2_personal_assist_inputs import bank_bytes, variant_bytes


def node(identity, *, pid, hwnd, role=50000, enabled=True, name=None, patterns=None, parent="pianino.studio"):
    return dict(automation_id=identity, process_id=pid, native_window_handle=hwnd if identity == "pianino.studio" else 0,
        name=identity if name is None else name, control_type=role, patterns=[10000] if patterns is None else patterns,
        enabled=enabled, focusable=True, focused=False, offscreen=False, control=True, content=True, bounds_empty=False,
        bounds=[20, 20, 880, 520] if identity == "pianino.studio" else [44, 70, 100, 25],
        parent="" if identity == "pianino.studio" else parent)


def index_bytes(name):
    index = bytearray(b"PNMUSIC1" + struct.pack("<QII", 46, 3, 0))
    for ident, title, filename, raw in ((43, reader.TITLES[name], reader.SOURCE_NAMES[name], reader.fixtures()[name]),
            (44, "Variant nine-note exercise", "variant.mid", variant_bytes()),
            (45, "ZZ corrupt local fixture", "corrupt.mid", reader.CORRUPT_MIDI)):
        index += struct.pack("<QB", ident, 0) + sha256(raw).digest()
        for value in (title, "C:\\isolated\\Music\\" + filename):
            encoded = value.encode("utf-8")
            index += struct.pack("<I", len(encoded)) + encoded
    return bytes(index + sha256(index).digest())


def material_files():
    source = reader.fixtures()
    files = {"focused-inputs.json": b"{}", "original.mid": fixture_bytes(), "source-after.mid": fixture_bytes(),
        "variant.mid": variant_bytes(), "variant-after.mid": variant_bytes(), "corrupt.mid": reader.CORRUPT_MIDI,
        "corrupt-after.mid": reader.CORRUPT_MIDI, "skill-initial.json": b"{}", "skill-after.json": b"{}"}
    for name in reader.PROCESSES:
        files[reader.SOURCE_NAMES[name]] = files["after-" + reader.SOURCE_NAMES[name]] = source[name]
        files[name + "-library-before.pnlib"] = files[name + "-library-after.pnlib"] = index_bytes(name)
        if name in reader.COPIES: files[reader.OUTPUTS[name]] = reader.HTML if name == "html" else source[name]
    return files


class Evidence:
    """Independent synthetic state machine with exact reply bytes on disk."""
    def __init__(self):
        self.report = dict(commands=[], observations=[], client=dict(ready=True, apartment="MTA", api="System.Windows.Automation"), client_exit=0)
        self.owners = {name: dict(label=name, pid=7+i, hwnd=17+i) for i, name in enumerate(reader.PROCESSES)}
        self.files, self.replies = material_files(), [self.report["client"]]
        self.process, self.page, self.state = None, "home", "initial"
        self.visit, self.revision, self.published, self.selected, self.cursor, self.focus = 1, 1, False, 0, 0, "document"
        for label, op, prefix in reader.ACTIONS:
            if op == "bind":
                self.process = label.removesuffix("-bind")
                self.page, self.state, self.visit, self.revision, self.published = "home", "initial", 1, 1, False
                self.selected, self.cursor, self.focus = 0, 0, "document"
            if op not in ("bind", "quit"): self.observe(label + "-before")
            request, reply = dict(op=op), dict(ok=True, result=True)
            if prefix is not None: request["id"] = self.identity(prefix) if prefix.startswith("export.") else prefix
            if op in ("invoke", "focus"): request.update(text="", number=0)
            if op in ("keep", "retained-invoke"):
                request["key"] = "sound-old-next" if self.process == "sound" else self.process + "-old-save"
            if op == "bind":
                owner = self.owners[self.process]
                request.update(pid=owner["pid"], hwnd=owner["hwnd"])
                reply["result"] = dict(process_id=owner["pid"], native_window_handle=owner["hwnd"], automation_id="pianino.studio")
            elif op == "keep":
                reply["result"] = dict(process_id=self.owners[self.process]["pid"], automation_id=request["id"], retained_invoke=True, patterns=[10000])
            elif op == "retained-invoke":
                reply = dict(ok=False, error="System.Windows.Automation.ElementNotAvailableException", hresult=-2147220991)
            elif "-disabled-" in label:
                reply = dict(ok=False, error="System.Windows.Automation.ElementNotEnabledException", hresult=-2147220992)
            self.command(label, request, reply)
            self.advance(label, op, prefix)
            for step, boundary in reader.BOUNDARIES.items():
                if boundary == label: self.observe(step)

    def identity(self, prefix): return f"{prefix}:visit:{self.visit}:revision:{self.revision}"

    def command(self, label, request, reply):
        self.report["commands"].append(dict(label=label, request=request))
        self.replies.append(reply)

    def advance(self, label, op, prefix):
        if op in ("keep", "retained-invoke", "bind", "quit") or "-disabled-" in label: return
        if op == "focus":
            self.focus = "next"
        elif prefix == "home.music": self.page = "library"
        elif prefix == "library.song.43": self.page = "studio"
        elif prefix == "workspace.more": self.page = "more"
        elif prefix == "studio.source": self.page = "source"
        elif prefix == "source.action.midi-events": self.page = "archive"
        elif prefix == "source.archive.workspace": self.selected = 1
        elif prefix == "source.archive.next": self.cursor += 1
        elif prefix == "source.archive.material":
            self.page, self.focus = ("archive", "material") if self.page == "menu" else ("menu", "project")
        elif prefix == "source.archive.exact-source":
            self.page, self.state, self.revision = "export", "initial", 1
            self.visit = 2 if self.published else 1
        elif prefix == "export.destination": self.revision += 1
        elif prefix == "export.preview":
            self.state, self.revision = "exists" if self.published else "prepared", self.revision+1
        elif prefix == "export.acknowledge": self.state, self.revision = "ack", self.revision+1
        elif prefix == "export.save": self.state, self.revision, self.published = "saved", self.revision+1, True
        elif prefix == "export.cancel": self.page = "menu"
        elif prefix == "source.archive.sound": self.page = "sound"
        elif prefix == "sound.cancel": self.page = "archive"

    def nodes(self):
        owner = self.owners[self.process]
        def make(identity, **kwargs): return node(identity, pid=owner["pid"], hwnd=owner["hwnd"], **kwargs)
        rows = {"pianino.studio": make("pianino.studio", role=50033, patterns=[])}
        def add(identity, **kwargs): rows[identity] = make(identity, **kwargs)
        if self.page == "export":
            names = ["export.format." + reader.FORMAT_IDS[self.process]] + ["export.version." + name for name in ("original", "working", "adapted")]
            names += ["export." + name for name in ("destination", "preview", "acknowledge", "save", "cancel")]
            for prefix in names:
                enabled = prefix not in ("export.version.working", "export.version.adapted")
                if prefix == "export.save": enabled = self.state == "ack"
                if prefix == "export.acknowledge": enabled = self.state in ("prepared", "ack")
                label = prefix
                if prefix == "export.version.original": label = "Исходная версия · выбран"
                if prefix == "export.acknowledge" and self.state == "ack": label = "✓ Подтверждаю ограничения · выбран"
                add(self.identity(prefix), enabled=enabled, name=label)
            add("export.composition.page", role=50020, patterns=[], name="Состав и ограничения · страница 1 из 2")
            if self.state in ("prepared", "ack"):
                add(f"export.composition.{self.revision}.0", role=50020, patterns=[], name=reader.LABELS[self.process] + " · исходная версия")
            else:
                add("screen.status", role=50020, patterns=[], name={"initial": "Выберите имя файла", "saved": "Сохранено: local path",
                    "exists": reader.EXISTS_REFUSAL}[self.state])
        elif self.page == "archive":
            count = (4 if self.selected else 2) if self.process == "sound" else 0
            for key in ("document", "workspace", "material", "sound", "back", "previous", "next", "listen"):
                enabled = bool(count) if key == "listen" else self.cursor > 0 if key == "previous" else self.cursor+1 < count if key == "next" else True
                identity = "source.archive." + key
                add(identity, enabled=enabled)
                rows[identity]["focused"] = key == self.focus
                if key in ("document", "workspace"): rows[identity]["selected"] = (key == "workspace") == bool(self.selected)
            if count:
                details = [f"Событие {self.cursor+1} / {count}   ·   {'Отпускание ноты' if self.cursor % 2 else 'Нажатие ноты'}",
                    f"Позиция: {self.cursor*(125 if self.selected else 100):.3f} мс   ·   Дорожка {3 if self.selected else 1}",
                    f"Порт: не сохранён в документе   ·   Канал: {3 if self.selected else 1}"]
            else:
                details = ["В документе нет выбранного потока", "Выберите другой источник событий.", "Порт: —   ·   Канал: —"]
            add("source.archive.summary", role=50020, patterns=[],
                name=f"Сообщений: {count}   ·   Нажатий: {count//2}   ·   Дорожек: {int(count>0)}   ·   Каналов: {int(count>0)}")
            add("source.archive.material-kind", role=50020, patterns=[], name=f"Исходный материал: {reader.KINDS[self.process]}. Правки клавишной партии не меняют эти события.")
            for i, line in enumerate(details): add(f"source.archive.event.{i}", role=50020, patterns=[], name=line)
        elif self.page == "menu":
            for key in ("exact-source", "project", "save-stream", "material", "back"):
                identity = "source.archive." + key
                add(identity, enabled=key != "save-stream", name=reader.LABELS[self.process] if key == "exact-source" else key)
                rows[identity]["focused"] = key == self.focus
        elif self.page == "sound":
            for key in ("cancel", "output", "apply", "source", "export"): add("sound." + key)
        elif self.page == "library":
            add("library.list", role=50008, patterns=[])
            add("library.song.43", role=50007, patterns=[10000, 10010, 10017], name=reader.TITLES[self.process], parent="library.list")
            rows["library.song.43"].update(selected=False, selection_container="library.list")
        else:
            add({"home": "home.music", "studio": "workspace.more", "more": "studio.source", "source": "source.action.midi-events"}[self.page])
        for i, row in enumerate(rows.values(), 1):
            row["runtime_id"] = [42, i]
            if row["automation_id"] != "pianino.studio": row["bounds"] = [44 + (i % 4)*190, 60 + (i // 4)*50, 170, 30]
        return rows

    def observe(self, step):
        owner, nodes = self.owners[self.process], self.nodes()
        self.command(step + "-snapshot-0", dict(op="snapshot"), dict(ok=True, result=dict(process_id=owner["pid"], focused="", nodes=list(nodes.values()))))
        state = dict(target=reader.OUTPUTS[self.process], exists=self.published, regular=self.published,
            source_sha256=reader.digest(reader.fixtures()[self.process]), library_sha256=reader.digest(self.files[self.process + "-library-before.pnlib"]))
        if self.published:
            raw = self.files[state["target"]]
            state.update(bytes=len(raw), sha256=reader.digest(raw))
        self.report["observations"].append(dict(step=step, command=len(self.report["commands"]), process=self.process, pid=owner["pid"], hwnd=owner["hwnd"],
            kind="studio", size=[880, 520], phase="Ready", values={"0": 0, "43": 0, "981": 0, "70": 2 if self.process == "sound" else 1, "286": 43},
            game_open=0, project_sha256="b"*64, document_metrics={"18": 0, "19": 0}, file_state=state,
            sound_metrics={"80": int(self.page == "sound"), "85": 0, "87": 0, "88": 0, "90": 0}))

    def retain(self, root):
        lines = [(json.dumps(reply, ensure_ascii=False, separators=(",", ":")) + "\n").encode() for reply in self.replies]
        for i, (row, line) in enumerate(zip(self.report["commands"], lines[1:]), 1):
            row.update(ordinal=i, response_bytes=len(line), response_sha256=reader.digest(line))
        raw = b"".join(lines)
        (root / "uia.jsonl").write_bytes(raw)
        self.report["transcript"] = dict(file="uia.jsonl", bytes=len(raw), sha256=reader.digest(raw))


class E07EvidenceControls(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root, self.case = Path(self.temp.name), Evidence()

    def row(self, step, case=None): return next(row for row in (case or self.case).report["observations"] if row["step"] == step)

    def snapshot(self, step, case=None):
        case = case or self.case
        return case.replies[self.row(step, case)["command"]]["result"]["nodes"]

    def action(self, label, case=None):
        case = case or self.case
        i = next(i for i, row in enumerate(case.report["commands"]) if row["label"] == label)
        return case.report["commands"][i], case.replies[i+1]

    def check(self, case=None):
        case = case or self.case
        case.retain(self.root)
        snapshots = reader.transcript(self.root, case.report, case.owners)
        return reader.observations(case.report, snapshots, case.owners, case.files)

    def test_complete_synthetic_contract_is_accepted(self):
        self.assertEqual(len(self.check()), len(reader.BOUNDARIES) + sum(op not in ("bind", "quit") for _, op, _ in reader.ACTIONS))

    def test_no_write_before_save_even_with_a_matching_valid_target(self):
        for step in (name + "-" + stage for name in reader.COPIES for stage in ("preview", "unack-refused", "ready")):
            case = deepcopy(self.case)
            state = self.row(step, case)["file_state"]
            raw = case.files[state["target"]]
            state.update(exists=True, regular=True, bytes=len(raw), sha256=reader.digest(raw))
            with self.subTest(step=step), self.assertRaisesRegex(ValueError, "before Save"): self.check(case)

    def test_existing_file_cannot_change_or_disappear_after_refused_save(self):
        for field, value in (("sha256", "a"*64), ("bytes", 1), ("exists", False), ("regular", False)):
            case = deepcopy(self.case)
            self.row("html-old-save-refused", case)["file_state"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): self.check(case)

    def test_source_and_library_stay_unchanged_at_each_boundary(self):
        for field in ("source_sha256", "library_sha256"):
            case = deepcopy(self.case)
            self.row("autoplay-saved", case)["file_state"][field] = "a"*64
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "source/PNlib"): self.check(case)

    def test_book_identity_and_savepoint_are_preserved(self):
        for field, value in (("project_sha256", "c"*64), ("document_metrics", {"18": 1, "19": 1}), ("values", {"0": 0, "43": 0, "981": 0, "70": 1, "286": 99})):
            case = deepcopy(self.case)
            self.row("txt-returned", case)[field] = value
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "Book/source"): self.check(case)

    def test_original_copy_cannot_silently_offer_replacement_or_other_formats(self):
        for prefix in ("export.format.project", "export.replace.select", "export.replace.confirm"):
            case = deepcopy(self.case)
            nodes = self.snapshot("txt-preview", case)
            extra = deepcopy(next(row for row in nodes if row["automation_id"].startswith("export.save:")))
            extra.update(automation_id=prefix + ":visit:1:revision:3", runtime_id=[42, 99], bounds=[44, 480, 170, 30])
            nodes.append(extra)
            with self.subTest(prefix=prefix), self.assertRaisesRegex(ValueError, "another format or replacement"): self.check(case)

    def test_original_context_cannot_enable_working_or_adapted_versions(self):
        for version in ("working", "adapted"):
            case = deepcopy(self.case)
            next(row for row in self.snapshot("html-context", case) if row["automation_id"].startswith("export.version." + version))["enabled"] = True
            with self.subTest(version=version), self.assertRaises(ValueError): self.check(case)

    def test_acknowledgement_and_original_composition_are_required(self):
        for step, prefix, field, value in (("txt-preview", "export.save:", "enabled", True),
                ("html-ready", "export.acknowledge:", "name", "Подтвердить ограничения"),
                ("autoplay-preview", "export.composition.3.0", "name", "Текст нот · рабочая версия")):
            case = deepcopy(self.case)
            next(row for row in self.snapshot(step, case) if row["automation_id"].startswith(prefix))[field] = value
            with self.subTest(step=step), self.assertRaises(ValueError): self.check(case)

    def test_disabled_and_stale_controls_need_their_actual_native_refusal(self):
        for label, replacement in (("txt-disabled-unack", dict(ok=True, result=True)),
                ("html-disabled-existing", dict(ok=False, error="System.NullReferenceException", hresult=-2147220992)),
                ("autoplay-stale-save", dict(ok=False, error="System.Windows.Automation.ElementNotEnabledException", hresult=-2147220992)),
                ("sound-stale-next", dict(ok=True, result=True))):
            case = deepcopy(self.case)
            _, reply = self.action(label, case)
            reply.clear(); reply.update(replacement)
            with self.subTest(label=label), self.assertRaises(ValueError): self.check(case)

    def test_old_save_must_cross_a_closed_visit_not_merely_another_revision(self):
        case = deepcopy(self.case)
        for row in self.snapshot("txt-stale-save-before", case):
            match = reader.STAMP.fullmatch(row["automation_id"])
            if match: row["automation_id"] = f"{match[1]}:visit:1:revision:99"
        with self.assertRaisesRegex(ValueError, "closed visit"): self.check(case)

    def test_sound_restore_cannot_reset_stream_event_channel_or_focus(self):
        for identity, field, value in (("source.archive.workspace", "selected", False),
                ("source.archive.event.0", "name", "Событие 1 / 4   ·   Нажатие ноты"),
                ("source.archive.event.2", "name", "Порт: не сохранён в документе   ·   Канал: 1"),
                ("source.archive.next", "focused", False)):
            case = deepcopy(self.case)
            next(row for row in self.snapshot("sound-returned", case) if row["automation_id"] == identity)[field] = value
            with self.subTest(identity=identity), self.assertRaises(ValueError): self.check(case)

    def test_no_automatic_audio_or_game_take(self):
        for field, key, value in (("sound_metrics", "85", 2), ("sound_metrics", "90", 1),
                ("values", "0", 1), ("values", "43", 1), ("values", "981", 1)):
            case = deepcopy(self.case)
            self.row("sound-opened", case)[field][key] = value
            with self.subTest(field=field, key=key), self.assertRaisesRegex(ValueError, "started output"): self.check(case)

    def test_absent_stream_still_needs_a_complete_accessible_view(self):
        case = deepcopy(self.case)
        next(row for row in self.snapshot("txt-selected", case) if row["automation_id"] == "source.archive.event.2")["name"] = ""
        with self.assertRaisesRegex(ValueError, "name is missing"): self.check(case)

    def test_snapshot_cannot_escape_process_or_window_after_rehash(self):
        for field, value in (("process_id", 99), ("native_window_handle", 99)):
            case = deepcopy(self.case)
            self.snapshot("html-preview", case)[0][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): self.check(case)

    def test_fresh_action_and_observation_order_cannot_be_rewritten(self):
        case = deepcopy(self.case)
        row, _ = self.action("html-save", case)
        row["request"]["id"] = "export.save:visit:1:revision:1"
        with self.assertRaisesRegex(ValueError, "stale current"): self.check(case)
        case = deepcopy(self.case)
        case.report["observations"].remove(self.row("sound-returned", case))
        with self.assertRaisesRegex(ValueError, "missing actual observations"): self.check(case)

    def test_normalized_focus_payload_cannot_be_forged(self):
        for payload in (dict(op="focus", id="source.archive.next"), dict(op="focus", id="source.archive.next", text="", number=True)):
            case = deepcopy(self.case)
            row, _ = self.action("sound-focus", case)
            row["request"] = payload
            with self.subTest(payload=payload), self.assertRaisesRegex(ValueError, "normalized UIA"): self.check(case)

    def test_exact_byte_readback_rejects_reencoding_projection_and_different_attachment(self):
        for name, raw in (("txt", reader.LEGACY.encode()), ("autoplay", reader.LEGACY.replace("\r\n", "\n").encode()),
                ("html", b"t"), ("html", reader.HTML.replace(b"one-note", b"two-note"))):
            files = deepcopy(self.case.files)
            files[reader.OUTPUTS[name]] = raw
            with self.subTest(name=name, raw=raw[:20]), self.assertRaisesRegex(ValueError, "exact original bytes"): reader.retained_files(files)

    def test_fixture_envelope_and_second_stream_are_independently_decodable(self):
        source = reader.fixtures()
        self.assertEqual(source["txt"][:2], b"\xff\xfe")
        self.assertEqual(source["txt"][2:].decode("utf-16-le"), reader.LEGACY)
        embedded = source["html"]
        self.assertEqual(embedded[:12], b"PNPROJ01NOTE")
        self.assertEqual(embedded[-32:], sha256(embedded[:-32]).digest())
        plan, name, length, edits = struct.unpack_from("<4I", embedded, 12)
        self.assertEqual((plan, edits, len(embedded)), (1, 0, 92+name+length))
        raw = embedded[60+name:-32]
        self.assertEqual(sha256(raw).digest(), embedded[28:60])
        attachment = json.loads(raw.split(b"\r\n", 1)[1])["PianinoCatalogSource"]
        self.assertEqual(base64.b64decode(attachment["Data"]), reader.HTML)
        sound = json.loads(source["sound"].split(b"\r\n", 1)[1])
        raw = gzip.decompress(base64.b64decode(sound["MusicWorkspace"]["SourceData"]))
        self.assertEqual(raw[:8], b"MSW1\x04\0\0\0")
        self.assertEqual(list(struct.iter_unpack("<dBBBi", raw[8:])),
            [(0., 146, 62, 68, 2), (125., 130, 62, 0, 2), (250., 146, 64, 72, 2), (375., 130, 64, 0, 2)])
        self.assertEqual([row["TimeMs"] for row in sound["MidiEvents"]], [0, 100])


class CompleteRetainedControls(unittest.TestCase):
    """Only git provenance is mocked; real PE/PNG/UIA/file readers execute."""
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name) / "proof/source-material"
        self.root.mkdir(parents=True)
        self.binary = self.root.parent / "bin"
        self.binary.mkdir()
        self.case = Evidence()
        pe = bytearray(128)
        pe[:2] = b"MZ"; struct.pack_into("<I", pe, 60, 64)
        pe[64:68] = b"PE\0\0"; struct.pack_into("<H", pe, 68, 0x8664); struct.pack_into("<H", pe, 88, 0x20b)
        (self.binary / "pianino-neon.exe").write_bytes(pe)
        (self.binary / "piano.bin").write_bytes(bank_bytes())
        inputs = dict(schema=reader.INPUT_SCHEMA, commit="a"*40, tree="b"*40, midi_sha256=reader.digest(fixture_bytes()),
            bank_sha256=reader.BANK_SHA256, exe_sha256=reader.digest(pe), exe_bytes=len(pe))
        self.case.files["focused-inputs.json"] = json.dumps(inputs).encode()
        for name, raw in self.case.files.items(): (self.root / name).write_bytes(raw)
        report = self.case.report
        report.update(schema=reader.SCHEMA, commit="a"*40, tree="b"*40, source_files=[], execution_completed=True,
            clean_exits=len(reader.PROCESSES), cleanup_errors=[], elapsed_ms=10000, fixture_clocked_output=True,
            synthetic_bank=True, picker_environment_fixture=True, owned_keys=[], preference_checks=[],
            **dict.fromkeys(reader.FLAGS, False), exe_sha256=inputs["exe_sha256"], bank_sha256=inputs["bank_sha256"], captures=[], launch_attempts=[])
        args = ["C:\\bin\\pianino-neon.exe", "--ci", "--extended-keys", "--layout", "virtual", "C:\\bin\\piano.bin"]
        for name, owner in self.case.owners.items():
            owner["args"] = args
            report["launch_attempts"].append(dict(label=name, pid=owner["pid"], args=args, ci_bank_fixture=reader.CI_BANK_FIXTURE,
                export_target="C:\\proof\\" + reader.OUTPUTS[name], source_sha256=reader.digest(reader.fixtures()[name])))
        report["processes"] = list(self.case.owners.values())
        report["process_exits"] = [dict(label=name, pid=owner["pid"], code=0) for name, owner in self.case.owners.items()]
        # Generated test pixels exercise PNG validation, never a UI screenshot.
        png = png_bytes(880, 520, b"".join(bytes((170+i%9, 20, 40)) for i in range(880*520)))
        for name, step in reader.CAPTURES.items():
            (self.root / name).write_bytes(png)
            row = next(row for row in report["observations"] if row["step"] == step)
            report["captures"].append(dict(file=name, width=880, height=520, dpi=96, bytes=len(png), sha256=reader.digest(png), colors=9,
                step=step, command=row["command"], process=row["process"], pid=row["pid"], hwnd=row["hwnd"], capture_hwnd=row["hwnd"],
                kind="studio", capture="WM_PRINTCLIENT/owned destination; exact submitted bytes"))
        report["files"] = [dict(file=name, bytes=len(raw), sha256=reader.digest(raw)) for name, raw in self.case.files.items()]

    def verify(self):
        self.case.retain(self.root)
        (self.root / "check.json").write_text(json.dumps(self.case.report), encoding="utf-8")
        with patch.object(reader, "source_tree", return_value="b"*40), patch.object(reader, "source_binding", return_value=[]):
            return reader.verify(self.root, "a"*40)

    def test_complete_reader_limits_claims_to_retained_source_workflow(self):
        result = self.verify()
        self.assertEqual(set(result["exact_copies"]), set(reader.COPIES))
        self.assertEqual(result["sound_return"], dict(stream="workspace", event=2, focus="source.archive.next", automatically_played=False))
        self.assertFalse(result["native_file_dialog_verified"])
        self.assertFalse(result["physical_sound"])
        self.assertFalse(result["full_tz_accepted"])

    def test_screenshot_cannot_cross_process_window_or_observation(self):
        original = deepcopy(self.case.report["captures"])
        for field, value in (("capture_hwnd", 99), ("command", 1), ("width", 881), ("process", "sound"), ("dpi", 120)):
            self.case.report["captures"] = deepcopy(original)
            self.case.report["captures"][0][field] = value
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "PNG owner"): self.verify()

    def test_rehashed_blank_screenshot_is_refused(self):
        capture = self.case.report["captures"][0]
        raw = png_bytes(880, 520, b"\xff\xff\xff"*880*520)
        (self.root / capture["file"]).write_bytes(raw)
        capture.update(bytes=len(raw), sha256=reader.digest(raw), colors=1)
        with self.assertRaisesRegex(ValueError, "blank PNG"): self.verify()

    def test_rehashed_export_projection_is_still_refused(self):
        raw, name = b"t", reader.OUTPUTS["html"]
        (self.root / name).write_bytes(raw)
        next(row for row in self.case.report["files"] if row["file"] == name).update(bytes=len(raw), sha256=reader.digest(raw))
        with self.assertRaisesRegex(ValueError, "exact original bytes"): self.verify()

    def test_unexpected_stage_and_sound_export_are_refused(self):
        for name in ("export-source.txt.writing", reader.OUTPUTS["sound"]):
            path = self.root / name
            path.write_bytes(b"unexpected")
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "unexpected output"): self.verify()
            path.unlink()

    @staticmethod
    def client_prefixes():
        source = Path(__file__).with_name("accessibility_client.cs").read_text()
        method = reader.re.search(r"static bool Ours\(string id\)\s*\{(.*?)\n    \}", source, reader.re.S).group(1)
        declaration = reader.re.search(r"string\[\] prefixes = \{(.*?)\};", method).group(1)
        prefixes = tuple(reader.re.findall(r'"([^"\\]+)"', declaration))
        if not prefixes or "id.StartsWith(prefix, StringComparison.Ordinal)" not in method:
            raise AssertionError("actual C# client namespace policy changed")
        return prefixes

    def test_actual_client_policy_retains_source_material_and_sound_nodes(self):
        prefixes = self.client_prefixes()
        for identity in ("source.archive.workspace", "source.archive.event.2", "source.archive.exact-source", "source.archive.sound",
                "sound.cancel", "sound.source", "export.format.source-html:visit:1:revision:3", "export.composition.3.0"):
            self.assertTrue(identity.startswith(prefixes), identity)
        for identity in ("source-material.open", "external.sound.cancel", "Export.save", "soundscape.play"):
            self.assertFalse(identity.startswith(prefixes), identity)

    def test_cli_producer_methods_follow_the_reader_action_contract(self):
        # Execute actual route methods using explicit synthetic platform I/O.
        # This is a portable route control, never a Windows provider result.
        source = ast.parse(Path(__file__).with_name("source_material_window.py").read_bytes())
        own = next(item for item in source.body if isinstance(item, ast.ClassDef) and item.name == "Proof")
        wanted = {"state", "action", "keep", "stale", "load_source", "exact_copy", "sound_return", "run"}
        methods = [item for item in own.body if isinstance(item, ast.FunctionDef) and item.name in wanted]
        namespace = vars(reader).copy()
        declaration = ast.ClassDef(name="Route", bases=[], keywords=[], body=methods, decorator_list=[])
        exec(compile(ast.fix_missing_locations(ast.Module(body=[declaration], type_ignores=[])), "actual E07 producer route", "exec"), namespace)
        case = self.case
        observed = {row["step"]: row for row in case.report["observations"]}
        prefixes = self.client_prefixes()

        class Driver(namespace["Route"]):
            def __init__(self, root):
                self.root, self.recorded, self.pictures = root, [], []
                self.music, self.midi, self.variant, self.corrupt, self.profile = (root / name for name in ("Music", "original.mid", "variant.mid", "corrupt.mid", "skill.json"))
                self.sources = {name: root / reader.SOURCE_NAMES[name] for name in reader.PROCESSES}
                self.evidence = dict(files=[])
                self.client = SimpleNamespace(finish=lambda: self.call("client_quit", "quit"))

            def launch(self, label):
                self.label, self.target = label, self.root / reader.OUTPUTS[label]
                self.call(label + "-bind", "bind", pid=case.owners[label]["pid"], hwnd=case.owners[label]["hwnd"])

            def observe(self, step, check=None, phase="Ready"):
                row = observed[step]
                nodes = {item["automation_id"]: item for item in case.replies[row["command"]]["result"]["nodes"]
                         if item["automation_id"] == "pianino.studio" or item["automation_id"].startswith(prefixes)}
                if check is not None and not check(nodes): raise AssertionError("actual producer refused synthetic route: " + step)
                return nodes

            def metric(self, key): return {286: 43, 70: 2 if self.label == "sound" else 1, 981: 0}[key]

            def call(self, label, op, **args):
                match = reader.STAMP.fullmatch(args.get("id", ""))
                self.recorded.append((label, op, match[1] if match else args.get("id")))
                index = next(i for i, row in enumerate(case.report["commands"]) if row["label"] == label)
                if label in {name + "-save" for name in reader.COPIES}: self.target.write_bytes(case.files[self.target.name])
                return case.replies[index+1]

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
