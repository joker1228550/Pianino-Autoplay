"""Artificial UIA/pixel controls and independently mutated SMF bytes, never native evidence."""
import ast
from copy import deepcopy
from contextlib import redirect_stdout
from hashlib import sha256
import io
import json
from pathlib import Path
import struct
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import document_game_export_receipt as reader
from document_export_receipt import FORMATS, VERSIONS, STAMP
from attempt_review_receipt import fixture_bytes
from browser_receipt import png_bytes
from r2_personal_assist_inputs import bank_bytes, variant_bytes
from test_document_replace_receipt import node

# Current Rust MIDI + Assist sources and the actual keys.rs generated this
# bounded fixture from fixture_bytes(), Virtual, measured/Keep/Preparation/
# Automatic. This is a reader-control input, not a claimed Windows export.
MIDI = bytes.fromhex(
    "4d546864000000060000000100644d54726b0000008800ff7f297d504e4d533031"
    "1e986dce31b703dcfd16f6274568f93594f6101c98d602526f79e7baeef9256d1000"
    "00ff510307a1200090243c64903c5514803c0064903c5514803c0064903c5514803c00"
    "288024000090243c3c903c5514803c0064903c5514803c0064903c5514803c00"
    "64903c5514803c0064903c551480240000803c0000ff2f00")


def reseal(raw):
    raw = bytearray(raw)
    start = raw.index(b"\x7dPNMS01") + 7
    raw[start:start+32] = bytes(32)
    raw[start:start+32] = sha256(raw).digest()
    return bytes(raw)


class MidiControls(unittest.TestCase):
    def test_exact_current_planner_result_is_read_independently(self):
        result = reader.midi(MIDI)
        self.assertEqual(result["notes"], 10)
        self.assertEqual(result["generated_index"], 4)
        self.assertEqual(result["sha256"], "f706bcb47073f06a2559d85aa403074caf9c9000c88fb8ebf395dce2ca3ffb5f")

    def test_plain_original_is_not_an_accepted_game_export(self):
        with self.assertRaises(ValueError): reader.midi(fixture_bytes())

    def test_valid_resealed_velocity_change_is_refused(self):
        raw = MIDI.replace(b"\x90\x24\x3c", b"\x90\x24\x3d", 1)
        with self.assertRaisesRegex(ValueError, "attacks/holds"): reader.midi(reseal(raw))

    def test_valid_resealed_tempo_change_is_refused(self):
        raw = MIDI.replace(b"\xff\x51\x03\x07\xa1\x20", b"\xff\x51\x03\x09\x27\xc0", 1)
        with self.assertRaisesRegex(ValueError, "tempo/duration"): reader.midi(reseal(raw))

    def test_valid_resealed_generated_bitmap_change_is_refused(self):
        raw = bytearray(MIDI)
        raw[raw.index(b"\x7dPNMS01") + 39] = 8
        with self.assertRaisesRegex(ValueError, "generated bitmap"): reader.midi(reseal(raw))

    def test_marker_seals_whole_file_and_declares_correct_clock(self):
        raw = bytearray(MIDI); raw[-5] ^= 1
        with self.assertRaisesRegex(ValueError, "generated-note digest"): reader.midi(raw)
        with self.assertRaisesRegex(ValueError, "generated-note receipt"): reader.midi(MIDI.replace(b"PNMS01", b"PNMS02"))

    def test_missing_marker_and_hidden_extra_track_are_refused(self):
        raw = bytearray(MIDI[:22] + MIDI[67:])
        raw[18:22] = struct.pack(">I", len(raw) - 22)
        with self.assertRaisesRegex(ValueError, "generated bitmap"): reader.midi(raw)
        with self.assertRaisesRegex(ValueError, "SMF0/PPQ bounds"): reader.midi(MIDI + b"MTrk\0\0\0\x04\0\xff\x2f\0")

    def test_changed_channel_and_truncated_note_are_refused(self):
        raw = MIDI.replace(b"\x90\x3c\x55", b"\x91\x3c\x55", 1)
        with self.assertRaisesRegex(ValueError, "channel/status"): reader.midi(reseal(raw))
        with self.assertRaises(ValueError): reader.midi(MIDI[:-2])


class Evidence:
    def __init__(self):
        self.report = dict(commands=[], observations=[], client=dict(ready=True, apartment="MTA", api="System.Windows.Automation"), client_exit=0)
        self.owner = dict(label=reader.PROCESS, pid=7, hwnd=17)
        self.files = {"library-before.pnlib": b"synthetic PNlib identity", reader.TARGET: MIDI}
        self.replies = [self.report["client"]]
        self.page, self.state, self.revision, self.path_chosen = "home", "initial", 1, False
        self.format, self.version, self.accepted, self.published = "project", "working", False, False
        for label, op, prefix in reader.ACTIONS:
            if op not in ("bind", "quit"): self.observe(label + "-before")
            request, reply = dict(op=op), dict(ok=True, result=True)
            if prefix is not None: request["id"] = self.identity(prefix) if prefix.startswith("export.") else prefix
            if op == "invoke": request.update(text="", number=0)
            if op == "bind":
                request.update(pid=7, hwnd=17)
                reply["result"] = dict(process_id=7, native_window_handle=17, automation_id="pianino.studio")
            elif label.endswith("disabled-save"):
                reply = dict(ok=False, error="System.Windows.Automation.ElementNotEnabledException", hresult=-2147220992)
            self.command(label, request, reply)
            self.advance(label, prefix)
            for step, boundary in reader.BOUNDARIES.items():
                if boundary == label: self.observe(step)

    def identity(self, prefix):
        return f"{prefix}:visit:1:revision:{self.revision}"

    def command(self, label, request, reply):
        self.report["commands"].append(dict(label=label, request=request))
        self.replies.append(reply)

    def advance(self, label, prefix):
        if prefix == "home.music": self.page = "library"
        elif prefix == "library.song.43": self.page = "studio"
        elif prefix == "workspace.more": self.page = "more"
        elif prefix == "studio.game": self.page = "review"
        elif prefix == "game.apply": self.page, self.accepted = "studio", True
        elif prefix == "studio.export": self.page = "export"
        elif prefix == "export.format.game-midi": self.format, self.version, self.revision = "game-midi", "adapted", self.revision + 1
        elif prefix == "export.destination": self.path_chosen, self.revision = True, self.revision + 1
        elif prefix == "export.preview": self.state, self.revision = "prepared", self.revision + 2
        elif prefix == "export.acknowledge": self.state, self.revision = "ack", self.revision + 1
        elif prefix == "export.save" and not label.endswith("disabled-save"):
            self.state, self.published, self.revision = "saved", True, self.revision + 2
        elif prefix == "export.cancel": self.page = "studio"

    def nodes(self):
        rows = {"pianino.studio": node("pianino.studio", role=50033, patterns=[])}
        if self.page == "review":
            for identity, label in (("game.apply", "Применить адаптацию"), ("game.save", "Сохранить отдельный MIDI"),
                    ("game.back", "Назад в Студию"), ("game.sustain", "Звучание 2 секунды · замер владельца"),
                    ("game.policy", "Обычный расчёт"), ("game.tempo", "Разрешить замедление")):
                rows[identity] = node(identity, name=label)
            rows["game.acoustic"] = node("game.acoustic", role=50020, patterns=[], name=reader.ACOUSTIC)
        elif self.page == "export":
            names = ["export.format." + name for name in FORMATS] + ["export.version." + name for name in VERSIONS]
            names += ["export." + name for name in ("destination", "replace.select", "acknowledge", "preview", "save", "cancel")]
            for prefix in names:
                enabled, label = True, prefix
                if prefix == "export.save": enabled = self.state == "ack"
                if prefix == "export.acknowledge": enabled = self.state in ("prepared", "ack")
                if prefix in ("export.preview", "export.replace.select"): enabled = self.path_chosen
                if prefix == "export.replace.select": label = "Замена существующего"
                if prefix == "export.format.game-midi" and self.format == "game-midi": label = "Игровой MIDI · выбран"
                if prefix == "export.version.adapted" and self.version == "adapted": label = "Адаптированная · выбран"
                if prefix == "export.acknowledge" and self.state == "ack": label = "✓ Подтверждаю перечисленные ограничения формата · выбран"
                identity = self.identity(prefix)
                rows[identity] = node(identity, enabled=enabled, name=label)
                if prefix == "export.acknowledge":
                    rows[identity]["help"] = ("Игровой MIDI · адаптированная версия Принятая игровая партия: 10 нот; проверенный темп и раскладка. "
                        "Исходные дорожки, текстовый черновик и история проекта не входят.")
            rows["export.composition.page"] = node("export.composition.page", role=50020, patterns=[], name="Состав и ограничения · страница 1 из 2")
            if self.state in ("prepared", "ack"):
                identity = f"export.composition.{self.revision}.0"
                rows[identity] = node(identity, role=50020, patterns=[], name="Игровой MIDI · адаптированная версия")
            else:
                rows["screen.status"] = node("screen.status", role=50020, patterns=[], name="Сохранено: accepted-game.mid" if self.published else "Выберите формат")
        elif self.page == "library":
            rows["library.list"] = node("library.list", role=50008, patterns=[])
            song = node("library.song.43", role=50007, patterns=[10000, 10010, 10017], name="Original nine-note exercise", parent="library.list")
            song.update(selected=False, selection_container="library.list")
            rows["library.song.43"] = song
        else:
            names = {"home": ["home.music"], "studio": ["workspace.more", "studio.mode.semi"], "more": ["studio.game", "studio.export"]}[self.page]
            for identity in names: rows[identity] = node(identity)
        for i, row in enumerate(rows.values(), 1):
            row["runtime_id"] = [42, i]
            if row["automation_id"] != "pianino.studio": row["bounds"] = [44 + (i % 4) * 190, 60 + (i // 4) * 50, 170, 30]
        return rows

    def observe(self, step):
        nodes = self.nodes()
        self.command(step + "-snapshot-0", dict(op="snapshot"), dict(ok=True, result=dict(process_id=7, focused="", nodes=list(nodes.values()))))
        metrics = dict.fromkeys(reader.GAME_METRICS, -1)
        metrics.update({100: 0, 101: 0, 105: 0, 106: int(self.accepted), 107: 0, 109: 0, 110: 0,
            111: 10 if self.accepted else 0 if self.page in ("home", "library") else 9, 114: 0, 115: 0, 127: 1, 350: 1})
        if self.page == "review": metrics = reader.REVIEW.copy()
        state = dict(target=reader.TARGET, exists=self.published, regular=self.published,
            source_sha256=reader.digest(fixture_bytes()), library_sha256=reader.digest(self.files["library-before.pnlib"]))
        if self.published: state.update(bytes=len(MIDI), sha256=reader.digest(MIDI))
        self.report["observations"].append(dict(step=step, command=len(self.report["commands"]), process=reader.PROCESS,
            pid=7, hwnd=17, kind="studio", size=[880, 520], phase="Ready", values={"0": 0, "43": 0, "981": 0, "70": 9, "286": 43},
            game_open=metrics[100], game_metrics={str(key): value for key, value in metrics.items()},
            project_sha256="b" * 64, document_metrics={"18": 0, "19": 0}, file_state=state))

    def retain(self, root):
        lines = [(json.dumps(reply, ensure_ascii=False, separators=(",", ":")) + "\n").encode() for reply in self.replies]
        for i, (row, line) in enumerate(zip(self.report["commands"], lines[1:]), 1):
            row.update(ordinal=i, response_bytes=len(line), response_sha256=reader.digest(line))
        raw = b"".join(lines)
        (root / "uia.jsonl").write_bytes(raw)
        self.report["transcript"] = dict(file="uia.jsonl", bytes=len(raw), sha256=reader.digest(raw))

    def observation(self, step):
        return next(row for row in self.report["observations"] if row["step"] == reader.PROCESS + "-" + step)

    def snapshot(self, step):
        return self.replies[self.observation(step)["command"]]["result"]["nodes"]


class ProtocolControls(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root, self.case = Path(self.temporary.name), Evidence()

    def check(self):
        self.case.retain(self.root)
        snapshots = reader.transcript(self.root, self.case.report, self.case.owner)
        return reader.observations(self.case.report, snapshots, self.case.owner, self.case.files)

    def test_synthetic_protocol_is_consistent_without_claiming_native_execution(self):
        self.assertIn(reader.PROCESS + "-saved", self.check())

    def test_back_cannot_substitute_for_explicit_apply(self):
        row = next(row for row in self.case.report["commands"] if row["label"] == reader.PROCESS + "-accept")
        row["request"]["id"] = "game.back"
        with self.assertRaisesRegex(ValueError, "action identity"): self.check()

    def test_unplayable_or_different_review_is_refused(self):
        metrics = self.case.observation("review-ready")["game_metrics"]
        for key, value in (("104", 0), ("102", 90), ("103", 2), ("363", 0)):
            old = metrics[key]; metrics[key] = value
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "current Review differs"): self.check()
            metrics[key] = old

    def test_closed_unaccepted_or_wrong_score_cannot_pass_as_apply(self):
        metrics = self.case.observation("accepted")["game_metrics"]
        metrics["106"] = 0
        with self.assertRaisesRegex(ValueError, "accepted state"): self.check()
        metrics["106"] = 1; metrics["111"] = 9
        with self.assertRaisesRegex(ValueError, "failed to apply"): self.check()

    def test_review_and_export_may_not_start_playback(self):
        row = self.case.observation("review-ready")
        row["values"]["43"] = 1
        with self.assertRaisesRegex(ValueError, "started output"): self.check()

    def test_preview_and_disabled_save_leave_destination_absent(self):
        for step in ("preview", "save-refused", "ready"):
            state = self.case.observation(step)["file_state"]
            state.update(exists=True, regular=True, bytes=len(MIDI), sha256=reader.digest(MIDI))
            with self.subTest(step=step), self.assertRaisesRegex(ValueError, "before explicit Save"): self.check()
            state.clear(); state.update(target=reader.TARGET, exists=False, regular=False,
                source_sha256=reader.digest(fixture_bytes()), library_sha256=reader.digest(self.case.files["library-before.pnlib"]))

    def test_disabled_save_must_return_actual_not_enabled(self):
        index = next(i for i, row in enumerate(self.case.report["commands"], 1) if row["label"] == reader.PROCESS + "-disabled-save")
        self.case.replies[index] = dict(ok=True, result=True)
        with self.assertRaises(ValueError): self.check()

    def test_preview_must_disclose_the_real_plan_and_losses(self):
        rows = self.case.snapshot("preview")
        ack = next(row for row in rows if row["automation_id"].startswith("export.acknowledge:"))
        ack["help"] = ack["help"].replace("10 нот", "9 нот")
        with self.assertRaisesRegex(ValueError, "actual plan or losses"): self.check()

    def test_book_identity_is_not_rebased_when_game_plan_is_accepted(self):
        for row in self.case.report["observations"]:
            if row["command"] >= self.case.observation("accepted")["command"]: row["project_sha256"] = "c" * 64
        with self.assertRaisesRegex(ValueError, "Book/source/savepoint"): self.check()

    def test_each_action_rereads_its_owned_tree(self):
        row = next(row for row in self.case.report["commands"] if row["label"] == reader.PROCESS + "-save-before-snapshot-0")
        row["label"] = reader.PROCESS + "-ack-before-snapshot-1"
        with self.assertRaisesRegex(ValueError, "reread the current"): self.check()


class CompleteControls(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        pixels = bytes((180, 20, 40, 181, 20, 40, 182, 20, 40, 183, 20, 40,
                        184, 20, 40, 185, 20, 40, 186, 20, 40, 187, 20, 40)) * (880 * 520 // 8)
        cls.png = png_bytes(880, 520, pixels)

    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name) / "game-export"
        self.root.mkdir()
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
        index = bytearray(b"PNMUSIC1" + struct.pack("<QII", 46, 3, 0))
        for ident, name, raw in ((43, "Original nine-note exercise", fixture_bytes()), (44, "Variant nine-note exercise", variant_bytes()), (45, "ZZ corrupt local fixture", reader.CORRUPT_MIDI)):
            index.extend(struct.pack("<QB", ident, 0) + sha256(raw).digest())
            for value in (name, "C:\\proof\\work\\profile\\Music\\" + name + ".mid"):
                encoded = value.encode(); index.extend(struct.pack("<I", len(encoded)) + encoded)
        index.extend(sha256(index).digest())
        case.files = {"focused-inputs.json": json.dumps(inputs).encode(), "original.mid": fixture_bytes(), "variant.mid": variant_bytes(),
            "corrupt.mid": reader.CORRUPT_MIDI, "skill-initial.json": b"{}", "library-before.pnlib": bytes(index), reader.TARGET: MIDI,
            "source-after.mid": fixture_bytes(), "variant-after.mid": variant_bytes(), "corrupt-after.mid": reader.CORRUPT_MIDI, "library-after.pnlib": bytes(index)}
        for name, raw in case.files.items(): (self.root / name).write_bytes(raw)
        for row in case.report["observations"]: row["file_state"]["library_sha256"] = reader.digest(index)
        args = ["C:\\bin\\pianino-neon.exe", "--ci", "--extended-keys", "--layout", "virtual", "C:\\bin\\piano.bin"]
        case.owner["args"] = args
        case.report.update(schema=reader.SCHEMA, commit="a" * 40, tree="b" * 40, source_files=[], execution_completed=True,
            clean_exits=1, cleanup_errors=[], elapsed_ms=10000, fixture_clocked_output=True, synthetic_bank=True,
            picker_environment_fixture=True, owned_keys=[], preference_checks=[], **dict.fromkeys(reader.FLAGS, False),
            exe_sha256=inputs["exe_sha256"], bank_sha256=inputs["bank_sha256"], captures=[],
            processes=[case.owner], process_exits=[dict(label=reader.PROCESS, pid=7, code=0)],
            launch_attempts=[dict(label=reader.PROCESS, pid=7, args=args, ci_bank_fixture=reader.CI_BANK_FIXTURE,
                export_target="C:\\proof\\" + reader.TARGET)])
        for name, step in reader.CAPTURES.items():
            (self.root / name).write_bytes(self.png)
            observed = next(row for row in case.report["observations"] if row["step"] == step)
            case.report["captures"].append(dict(file=name, width=880, height=520, dpi=96, bytes=len(self.png), sha256=reader.digest(self.png),
                colors=8, step=step, command=observed["command"], process=reader.PROCESS, pid=7,
                hwnd=17, capture_hwnd=17, kind="studio", capture="WM_PRINTCLIENT/owned destination; exact submitted bytes"))
        case.report["files"] = [dict(file=name, bytes=len(raw), sha256=reader.digest(raw)) for name, raw in case.files.items()]

    def verify(self):
        self.case.retain(self.root)
        (self.root / "check.json").write_text(json.dumps(self.case.report), encoding="utf-8")
        with patch.object(reader, "source_tree", return_value="b" * 40), patch.object(reader, "source_binding", return_value=[]):
            return reader.verify(self.root, "a" * 40)

    def test_complete_reader_accepts_exact_payload_and_limits_claims(self):
        result = self.verify()
        self.assertTrue(result["actual_review_accepted"])
        self.assertEqual(result["game_midi"]["generated_notes"], 1)
        for field in reader.FLAGS: self.assertFalse(result[field])

    def test_rehashed_wrong_export_is_rejected_independently_of_file_digest(self):
        raw = reseal(MIDI.replace(b"\x90\x24\x3c", b"\x90\x24\x3d", 1))
        (self.root / reader.TARGET).write_bytes(raw)
        next(row for row in self.case.report["files"] if row["file"] == reader.TARGET).update(bytes=len(raw), sha256=reader.digest(raw))
        with self.assertRaisesRegex(ValueError, "attacks/holds"): self.verify()

    def test_source_after_and_original_pnlib_must_match(self):
        (self.root / "source-after.mid").write_bytes(variant_bytes())
        next(row for row in self.case.report["files"] if row["file"] == "source-after.mid").update(bytes=len(variant_bytes()), sha256=reader.digest(variant_bytes()))
        with self.assertRaisesRegex(ValueError, "source/library changed"): self.verify()

    def test_capture_cannot_move_between_review_and_export(self):
        self.case.report["captures"][0]["step"] = reader.PROCESS + "-preview"
        with self.assertRaisesRegex(ValueError, "PNG ownership"): self.verify()

    def test_actual_export_is_not_a_claim_of_game_or_audio_execution(self):
        self.case.report["physical_game"] = True
        with self.assertRaisesRegex(ValueError, "scope/completion"): self.verify()

    def test_unexpected_replacement_stage_is_refused(self):
        (self.root / ".pianino-export-7-1-0").mkdir()
        with self.assertRaisesRegex(ValueError, "unexpected output"): self.verify()


class ProducerRouteControl(unittest.TestCase):
    def test_real_producer_route_matches_reader_without_running_windows(self):
        folder = Path(__file__).parent
        source = ast.parse((folder / "document_game_export_window.py").read_bytes())
        own = next(item for item in source.body if isinstance(item, ast.ClassDef) and item.name == "Proof")
        methods = [item for item in own.body if isinstance(item, ast.FunctionDef) and item.name in {"run", "invoke", "state", "prepared_review"}]
        personal = ast.parse((folder / "r2_personal_assist_window.py").read_bytes())
        base = next(item for item in personal.body if isinstance(item, ast.ClassDef) and item.name == "Proof")
        methods.append(next(item for item in base.body if isinstance(item, ast.FunctionDef) and item.name == "load_library"))
        namespace = vars(reader).copy()
        declaration = ast.ClassDef(name="Route", bases=[], keywords=[], body=methods, decorator_list=[])
        exec(compile(ast.fix_missing_locations(ast.Module(body=[declaration], type_ignores=[])), "actual Game MIDI producer route", "exec"), namespace)
        with tempfile.TemporaryDirectory() as temporary:
            root, case = Path(temporary), Evidence()
            observations = {row["step"]: row for row in case.report["observations"]}

            class Driver(namespace["Route"]):
                def __init__(self):
                    self.target, self.recorded, self.pictures = root / reader.TARGET, [], []
                    self.music, self.midi, self.variant, self.corrupt = (root / name for name in ("Music", "original.mid", "variant.mid", "corrupt.mid"))
                    self.evidence = dict(files=[], observations=[])
                    self.client = SimpleNamespace(finish=lambda: self.call("client_quit", "quit"))

                def launch(self, label):
                    self.label = label
                    self.call(label + "-bind", "bind", pid=7, hwnd=17)

                def observe(self, step, check=None, phase="Ready"):
                    self.latest = row = deepcopy(observations[step])
                    nodes = {item["automation_id"]: item for item in case.replies[row["command"]]["result"]["nodes"]}
                    if check is not None and not check(nodes): raise AssertionError("actual Game producer predicate refused synthetic state")
                    self.evidence["observations"].append(row)
                    return nodes

                def metric(self, key): return self.latest["values"][str(key)]
                def sound(self, key): return self.latest["game_metrics"][str(key)]

                def call(self, label, op, **args):
                    match = STAMP.fullmatch(args.get("id", ""))
                    self.recorded.append((label, op, match[1] if match else args.get("id")))
                    if label == reader.PROCESS + "-save": self.target.write_bytes(MIDI)
                    index = next(i for i, row in enumerate(case.report["commands"], 1) if row["label"] == label)
                    return case.replies[index]

                def shot(self, name): self.pictures.append(name)
                def close(self): pass
                def retain(self, path, name): pass

            proof = Driver()
            proof.run()
            self.assertEqual(tuple(proof.recorded), reader.ACTIONS)
            self.assertEqual(tuple(proof.pictures), tuple(reader.CAPTURES))
            self.assertTrue(proof.evidence["execution_completed"])


class CliControls(unittest.TestCase):
    def test_real_main_emits_identical_deterministic_json_to_stdout_and_output_file(self):
        result = dict(z="Игровой MIDI", a=dict(notes=10, passed=True))
        expected = (json.dumps(result, ensure_ascii=False, indent=2, sort_keys=True, allow_nan=False) + "\n").encode()
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for output in (None, root / "receipt.json"):
                argv = ["document_game_export_receipt.py", str(root), "a" * 40]
                if output is not None: argv.extend(["--output", str(output)])
                stdout = io.StringIO()
                with patch.object(sys, "argv", argv), patch.object(reader, "verify", return_value=result) as verify, redirect_stdout(stdout):
                    reader.main()
                verify.assert_called_once_with(root, "a" * 40)
                if output is None: self.assertEqual(stdout.getvalue().encode(), expected)
                else:
                    self.assertEqual(stdout.getvalue(), "")
                    self.assertEqual(output.read_bytes(), expected)

    def test_failed_verification_does_not_create_a_success_receipt(self):
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "receipt.json"
            argv = ["document_game_export_receipt.py", temporary, "a" * 40, "--output", str(output)]
            with patch.object(sys, "argv", argv), patch.object(reader, "verify", side_effect=ValueError("retained evidence failed")):
                with self.assertRaisesRegex(ValueError, "retained evidence failed"): reader.main()
            self.assertFalse(output.exists())


if __name__ == "__main__":
    unittest.main()
