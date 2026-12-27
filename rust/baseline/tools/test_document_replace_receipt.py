"""Synthetic hostile evidence controls; these are never Windows acceptance."""
import ast
from copy import deepcopy
from hashlib import sha256
import io
import json
from pathlib import Path
import struct
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import document_replace_receipt as reader
from accessibility_versions_fixture import project_bytes
from attempt_review_receipt import fixture_bytes
from browser_receipt import png_bytes
from r2_personal_assist_inputs import bank_bytes, variant_bytes


def node(identity, *, role=50000, enabled=True, name=None, patterns=None, parent="pianino.studio"):
    return dict(automation_id=identity, process_id=7, native_window_handle=17 if identity == "pianino.studio" else 0,
        name=name or identity, control_type=role, patterns=[10000] if patterns is None else patterns,
        enabled=enabled, focusable=True, focused=False, offscreen=False, control=True, content=True,
        bounds_empty=False, bounds=[20, 20, 880, 520] if identity == "pianino.studio" else [44, 70, 100, 25],
        parent="" if identity == "pianino.studio" else parent)


class Evidence:
    """Explicit artificial UIA machine, retaining real JSONL bytes and hashes."""
    def __init__(self, target=r"C:\proof\document-replace\replace-target.pianino"):
        self.report = dict(commands=[], observations=[], client=dict(ready=True, apartment="MTA", api="System.Windows.Automation"), client_exit=0)
        self.owner = dict(label=reader.PROCESS, pid=7, hwnd=17)
        self.files = {"library-before.pnlib": b"synthetic PNlib identity",
            reader.TARGET: project_bytes(fixture_bytes(), "Original nine-note exercise.mid")}
        self.backup = dict(file=".pianino-export-7-123456-0/previous.pianino", bytes=len(reader.INITIAL), sha256=reader.digest(reader.INITIAL))
        self.target, self.replies = target, [self.report["client"]]
        self.page, self.state, self.revision, self.path_chosen, self.mode, self.published = "home", "initial", 1, False, False, False
        self.report["launch_attempts"] = [dict(export_target=self.target)]
        for label, op, prefix in reader.ACTIONS:
            if op not in ("bind", "quit"): self.observe(label + "-before")
            request = dict(op=op)
            if prefix is not None:
                request["id"] = self.identity(prefix) if prefix.startswith("export.") else prefix
            if op == "invoke": request.update(text="", number=0)
            if op in ("keep", "retained-invoke"): request["key"] = reader.RETAINED_KEY
            reply = dict(ok=True, result=True)
            if op == "bind":
                request.update(pid=7, hwnd=17)
                reply["result"] = dict(process_id=7, native_window_handle=17, automation_id="pianino.studio")
            elif op == "keep":
                reply["result"] = dict(process_id=7, automation_id=request["id"], retained_invoke=True, patterns=[10000])
            elif op == "retained-invoke":
                reply = dict(ok=False, error="System.Windows.Automation.ElementNotAvailableException", hresult=-2147220991)
            self.command(label, request, reply)
            self.advance(prefix)
            for step, boundary in reader.BOUNDARIES.items():
                if boundary == label: self.observe(step)

    def identity(self, prefix):
        return f"{prefix}:visit:1:revision:{self.revision}"

    def command(self, label, request, reply):
        self.report["commands"].append(dict(label=label, request=request))
        self.replies.append(reply)

    def advance(self, prefix):
        if prefix == "home.music": self.page = "library"
        elif prefix == "library.song.43": self.page = "studio"
        elif prefix == "workspace.more": self.page = "more"
        elif prefix == "studio.export": self.page = "export"
        elif prefix in ("export.format.project", "export.version.working"): pass  # current defaults
        elif prefix == "export.destination": self.path_chosen, self.revision = True, self.revision + 1
        elif prefix == "export.replace.select": self.mode, self.revision = True, self.revision + 1
        elif prefix == "export.preview": self.state, self.revision = "prepared", self.revision + 2
        elif prefix == "export.replace": self.state, self.revision = "confirming", self.revision + 1
        elif prefix == "export.replace.confirm":
            # Keeping a provider does not invoke it.
            if self.report["commands"][-1]["request"]["op"] == "invoke":
                self.state, self.published, self.revision = "published", True, self.revision + 2
        elif prefix == "export.cancel":
            if self.state == "confirming": self.state, self.revision = "cancelled", self.revision + 1
            else: self.page = "studio"

    def nodes(self):
        rows = {"pianino.studio": node("pianino.studio", role=50033, patterns=[])}
        if self.page == "export":
            names = ["export.format." + name for name in reader.FORMATS] + ["export.version." + name for name in reader.VERSIONS]
            names += ["export." + name for name in ("destination", "replace.select", "acknowledge", "cancel")]
            names += (["export.replace.confirm"] if self.state == "confirming" else
                ["export.preview", "export.replace" if self.state == "prepared" else "export.save"])
            summary = ("Существующий файл для замены: " + self.target
                + f" Сейчас в нём {len(reader.INITIAL)} байт. Его содержимое и идентичность проверены."
                + " Проект .pianino · рабочая версия")
            for prefix in names:
                enabled = (False if prefix in ("export.save", "export.acknowledge", "export.version.original", "export.version.adapted")
                    else self.path_chosen if prefix in ("export.preview", "export.replace.select") else True)
                label = reader.SELECTED_MODE if prefix == "export.replace.select" and self.mode else prefix
                if prefix == "export.cancel" and self.state == "confirming": label = "Не заменять"
                if prefix == "export.replace.confirm": label = "Да, заменить этот файл"
                identity = self.identity(prefix)
                rows[identity] = node(identity, enabled=enabled, name=label)
                if prefix == "export.acknowledge": rows[identity]["help"] = summary
                if prefix == "export.replace.confirm":
                    rows[identity]["help"] = "Подтвердите замену именно этого просмотренного файла. " + summary
                if prefix == "export.cancel" and self.state == "confirming": rows[identity]["focused"] = True
            rows["export.composition.page"] = node("export.composition.page", role=50020, patterns=[], name="Состав и ограничения · страница 1 из 3")
            if self.state in ("prepared", "confirming"):
                identity = f"export.composition.{self.revision}.0"
                text = ("Существующий файл для замены: " + self.target if self.state == "prepared" else
                    "Подтвердите замену именно этого просмотренного файла.")
                rows[identity] = node(identity, role=50020, patterns=[], name=text)
            else:
                status = {"initial": "Выберите формат", "cancelled": "Замена отменена. Просмотрите файл заново.",
                    "published": "Заменено: " + self.target}[self.state]
                rows["screen.status"] = node("screen.status", role=50020, patterns=[], name=status)
        elif self.page == "library":
            rows["library.list"] = node("library.list", role=50008, patterns=[])
            song = node("library.song.43", role=50007, patterns=[10000, 10010, 10017], name="Original nine-note exercise", parent="library.list")
            song.update(selected=False, selection_container="library.list")
            rows["library.song.43"] = song
        else:
            identity = {"home": "home.music", "studio": "workspace.more", "more": "studio.export"}[self.page]
            rows[identity] = node(identity)
            if self.page == "studio":
                rows["studio.mode.semi"] = node("studio.mode.semi")
                rows["studio.mode.semi"]["selected"] = True
        for i, row in enumerate(rows.values(), 1):
            row["runtime_id"] = [42, i]
            if row["automation_id"] != "pianino.studio":
                row["bounds"] = [44 + (i % 4) * 190, 60 + (i // 4) * 50, 170, 30]
            if row["automation_id"].startswith("export.replace:visit:"): row["bounds"] = [324, 476, 269, 40]
            if row["automation_id"].startswith("export.replace.confirm:visit:"): row["bounds"] = [44, 476, 269, 40]
        return rows

    def observe(self, step):
        nodes = self.nodes()
        self.command(step + "-snapshot-0", dict(op="snapshot"), dict(ok=True, result=dict(process_id=7, focused="", nodes=list(nodes.values()))))
        raw = self.files[reader.TARGET] if self.published else reader.INITIAL
        state = dict(target=reader.TARGET, exists=True, regular=True, bytes=len(raw), sha256=reader.digest(raw),
            source_sha256=reader.digest(fixture_bytes()), library_sha256=reader.digest(self.files["library-before.pnlib"]),
            stages=[dict(directory=self.backup["file"].split("/")[0], regular=True, files=["previous.pianino"])] if self.published else [],
            backups=[deepcopy(self.backup)] if self.published else [])
        self.report["observations"].append(dict(step=step, command=len(self.report["commands"]), process=reader.PROCESS,
            pid=7, hwnd=17, kind="studio", size=[880, 520], phase="Ready", values={"0": 0, "43": 0, "981": 0, "70": 9, "286": 43},
            game_open=0, project_sha256="b" * 64, document_metrics={"18": 0, "19": 0}, file_state=state))

    def retain(self, root):
        lines = [(json.dumps(reply, ensure_ascii=False, separators=(",", ":")) + "\n").encode() for reply in self.replies]
        for i, (row, line) in enumerate(zip(self.report["commands"], lines[1:]), 1):
            row.update(ordinal=i, response_bytes=len(line), response_sha256=reader.digest(line))
        raw = b"".join(lines)
        (root / "uia.jsonl").write_bytes(raw)
        self.report["transcript"] = dict(file="uia.jsonl", bytes=len(raw), sha256=reader.digest(raw))

    def observation(self, step):
        return next(row for row in self.report["observations"] if row["step"] == "replacement-" + step)

    def snapshot(self, step):
        return self.replies[self.observation(step)["command"]]["result"]["nodes"]


class RetainedEvidenceControls(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root, self.case = Path(self.temporary.name), Evidence()

    def check(self):
        case = self.case
        case.retain(self.root)
        snapshots = reader.transcript(self.root, case.report, case.owner)
        return reader.observations(case.report, snapshots, case.owner, case.files, case.backup)

    def test_bounded_synthetic_protocol_is_accepted_without_native_claim(self):
        self.assertEqual(set(self.check()), set(reader.BOUNDARIES) | {
            label + "-before" for label, op, _ in reader.ACTIONS if op not in ("bind", "quit")})

    def test_replace_mode_cannot_be_replaced_with_ordinary_save(self):
        row = next(row for row in self.case.report["commands"] if row["label"] == "replacement-mode")
        row["request"]["id"] = row["request"]["id"].replace("export.replace.select", "export.save")
        with self.assertRaisesRegex(ValueError, "action identity"): self.check()

    def test_selected_mode_requires_actual_shared_scene_suffix(self):
        rows = self.case.snapshot("mode-selected")
        mode = next(row for row in rows if row["automation_id"].startswith("export.replace.select:"))
        self.assertEqual(mode["name"], "✓ Замена существующего · выбран")
        mode["name"] = "✓ Замена существующего"
        with self.assertRaisesRegex(ValueError, "mode was not explicitly selected"): self.check()

    def test_preview_and_cancel_must_leave_old_bytes_and_no_stage(self):
        for step in ("preview-ready", "confirmation", "confirmation-cancelled", "stale-refused"):
            original = deepcopy(self.case.observation(step)["file_state"])
            self.case.observation(step)["file_state"].update(bytes=len(self.case.files[reader.TARGET]), sha256=reader.digest(self.case.files[reader.TARGET]))
            with self.subTest(step=step), self.assertRaisesRegex(ValueError, "before consent"): self.check()
            self.case.observation(step)["file_state"] = original
        self.case.observation("preview-ready")["file_state"]["stages"] = [{"directory": "premature"}]
        with self.assertRaisesRegex(ValueError, "staging timing"): self.check()

    def test_stale_confirm_requires_exact_unavailable_hresult(self):
        index = next(i for i, row in enumerate(self.case.report["commands"], 1) if row["label"] == "replacement-stale-confirm")
        for reply in (dict(ok=True, result=True), dict(ok=False, error="ElementNotEnabledException", hresult=-2147220992)):
            self.case.replies[index] = reply
            with self.subTest(reply=reply), self.assertRaises(ValueError): self.check()

    def test_retained_provider_must_have_been_real_enabled_consent(self):
        index = next(i for i, row in enumerate(self.case.report["commands"], 1) if row["label"] == "replacement-keep-confirm")
        self.case.replies[index]["result"]["retained_invoke"] = False
        with self.assertRaisesRegex(ValueError, "actual consent provider"): self.check()

    def test_cancel_must_advance_revision_within_same_visit(self):
        old = next(row["request"]["id"] for row in self.case.report["commands"] if row["label"] == "replacement-keep-confirm")
        generation = reader.STAMP.fullmatch(old)[3]
        for node_row in self.case.snapshot("stale-confirm-before"):
            if ":visit:" in node_row["automation_id"]:
                node_row["automation_id"] = node_row["automation_id"].rsplit(":", 1)[0] + ":" + generation
        with self.assertRaisesRegex(ValueError, "cancellation revision"): self.check()

    def test_confirmation_must_identify_exact_destination_size_and_version(self):
        rows = self.case.snapshot("confirmation")
        consent = next(row for row in rows if row["automation_id"].startswith("export.replace.confirm:"))
        original = consent["help"]
        for old, new in ((self.case.target, r"C:\another.pianino"), (str(len(reader.INITIAL)), "999"), ("рабочая", "исходная")):
            consent["help"] = original.replace(old, new)
            with self.subTest(old=old), self.assertRaisesRegex(ValueError, "concrete target"): self.check()

    def test_confirmation_starts_on_cancel_and_in_a_different_activation_slot(self):
        rows = self.case.snapshot("confirmation")
        cancel = next(row for row in rows if row["automation_id"].startswith("export.cancel:"))
        cancel["focused"] = False
        with self.assertRaisesRegex(ValueError, "focus Cancel"): self.check()
        cancel["focused"] = True
        consent = next(row for row in rows if row["automation_id"].startswith("export.replace.confirm:"))
        consent["bounds"][0] = 324
        with self.assertRaisesRegex(ValueError, "activation slot"): self.check()

    def test_missing_or_wrong_backup_after_consent_is_refused(self):
        state = self.case.observation("published")["file_state"]
        state["backups"] = []
        with self.assertRaisesRegex(ValueError, "backup/staging"): self.check()
        state["backups"] = [dict(self.case.backup, sha256="0" * 64)]
        with self.assertRaisesRegex(ValueError, "backup/staging"): self.check()

    def test_postpublication_close_cannot_claim_rollback(self):
        state = self.case.observation("returned")["file_state"]
        state.update(bytes=len(reader.INITIAL), sha256=reader.digest(reader.INITIAL))
        with self.assertRaisesRegex(ValueError, "lost the published result"): self.check()

    def test_source_and_book_identity_remain_immutable_across_cancel(self):
        row = self.case.observation("confirmation-cancelled")
        for field, value in (("project_sha256", "c" * 64), ("document_metrics", {"18": 1, "19": 1})):
            original = deepcopy(row[field]); row[field] = value
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "Book/source/savepoint"): self.check()
            row[field] = original

    def test_source_file_and_pnlib_are_checked_at_every_boundary(self):
        state = self.case.observation("stale-refused")["file_state"]
        for field in ("source_sha256", "library_sha256"):
            original = state[field]; state[field] = "0" * 64
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "source/PNlib"): self.check()
            state[field] = original

    def test_snapshot_and_observation_cannot_switch_window_owner(self):
        self.case.snapshot("confirmation")[0]["native_window_handle"] = 99
        with self.assertRaises(ValueError): self.check()

    def test_each_action_requires_its_immediate_fresh_tree(self):
        row = next(row for row in self.case.report["commands"] if row["label"] == "replacement-confirm-before-snapshot-0")
        row["label"] = "replacement-review-again-before-snapshot-1"
        with self.assertRaisesRegex(ValueError, "reread the current"): self.check()


class CompleteByteControls(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        pixels = bytes((180, 20, 40, 181, 20, 40, 182, 20, 40, 183, 20, 40,
                        184, 20, 40, 185, 20, 40, 186, 20, 40, 187, 20, 40)) * (880 * 520 // 8)
        cls.png = png_bytes(880, 520, pixels)

    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name) / "document-replace"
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
        midi, variant, corrupt = fixture_bytes(), variant_bytes(), reader.CORRUPT_MIDI
        index = bytearray(b"PNMUSIC1" + struct.pack("<QII", 46, 3, 0))
        for ident, name, raw in ((43, "Original nine-note exercise", midi), (44, "Variant nine-note exercise", variant), (45, "ZZ corrupt local fixture", corrupt)):
            index.extend(struct.pack("<QB", ident, 0) + sha256(raw).digest())
            for value in (name, "C:\\proof\\document-replace\\work\\profile\\Music\\" + name + ".mid"):
                encoded = value.encode(); index.extend(struct.pack("<I", len(encoded)) + encoded)
        index.extend(sha256(index).digest())
        case.files = {"focused-inputs.json": json.dumps(inputs).encode(), "original.mid": midi, "variant.mid": variant,
            "corrupt.mid": corrupt, "skill-initial.json": b"{}", "library-before.pnlib": bytes(index),
            "initial-target.fixture": reader.INITIAL, reader.TARGET: project_bytes(midi, "Original nine-note exercise.mid"),
            "source-after.mid": midi, "variant-after.mid": variant, "corrupt-after.mid": corrupt, "library-after.pnlib": bytes(index)}
        for name, raw in case.files.items(): (self.root / name).write_bytes(raw)
        backup_path = self.root / case.backup["file"]
        backup_path.parent.mkdir()
        backup_path.write_bytes(reader.INITIAL)
        for row in case.report["observations"]: row["file_state"]["library_sha256"] = reader.digest(index)
        args = ["C:\\bin\\pianino-neon.exe", "--ci", "--extended-keys", "--layout", "virtual", "C:\\bin\\piano.bin"]
        case.owner["args"] = args
        case.report.update(schema=reader.SCHEMA, commit="a" * 40, tree="b" * 40, source_files=[], execution_completed=True,
            clean_exits=1, cleanup_errors=[], elapsed_ms=10000, fixture_clocked_output=True, synthetic_bank=True,
            picker_environment_fixture=True, late_cancel_race_verified=False, concurrent_writer_verified=False,
            owned_keys=[], preference_checks=[], **dict.fromkeys(reader.FLAGS, False),
            exe_sha256=inputs["exe_sha256"], bank_sha256=inputs["bank_sha256"], captures=[], backup=deepcopy(case.backup),
            processes=[case.owner], process_exits=[dict(label=reader.PROCESS, pid=7, code=0)],
            launch_attempts=[dict(label=reader.PROCESS, pid=7, args=args, ci_bank_fixture=reader.CI_BANK_FIXTURE,
                export_target=case.target, proof_directory=r"C:\proof\document-replace")],
            existing_target_fixture=dict(file=reader.TARGET, bytes=len(reader.INITIAL), sha256=reader.digest(reader.INITIAL),
                origin="producer-local-fixture-before-launch", command=0, processes=0))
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

    def test_complete_reader_checks_exact_project_and_distinct_old_backup(self):
        result = self.verify()
        self.assertTrue(result["explicit_confirmation_published"])
        self.assertEqual(result["project"]["notes"], 9)
        self.assertEqual(result["existing_target_origin"], "declared-local-fixture")
        for field in ("late_cancel_race_verified", "concurrent_writer_verified", "native_file_dialog_verified", "full_tz_accepted"):
            self.assertFalse(result[field])

    def test_fixture_cannot_be_misrepresented_as_application_output(self):
        self.case.report["existing_target_fixture"]["origin"] = "application-export"
        with self.assertRaisesRegex(ValueError, "declared input fixture"): self.verify()

    def test_rehashed_new_target_must_still_be_exact_project_archive(self):
        raw = project_bytes(variant_bytes(), "Original nine-note exercise.mid")
        (self.root / reader.TARGET).write_bytes(raw)
        row = next(row for row in self.case.report["files"] if row["file"] == reader.TARGET)
        row.update(bytes=len(raw), sha256=reader.digest(raw))
        with self.assertRaisesRegex(ValueError, "exact original archive"): self.verify()

    def test_rehashed_backup_must_still_contain_old_fixture(self):
        raw = b"wrong old bytes"
        (self.root / self.case.backup["file"]).write_bytes(raw)
        self.case.report["backup"].update(bytes=len(raw), sha256=reader.digest(raw))
        with self.assertRaisesRegex(ValueError, "exact old fixture"): self.verify()

    def test_backup_cannot_escape_or_cross_process_owner(self):
        for path in ("../previous.pianino", ".pianino-export-8-123456-0/previous.pianino", ".pianino-export-7-123456-0/../replace-target.pianino"):
            self.case.report["backup"]["file"] = path
            with self.subTest(path=path), self.assertRaisesRegex(ValueError, "backup path/owner"): self.verify()

    def test_backup_symlink_and_unexpected_stage_are_refused(self):
        path = self.root / self.case.backup["file"]
        path.unlink(); path.symlink_to(self.root / "initial-target.fixture")
        with self.assertRaisesRegex(ValueError, "ordinary unlinked object"): self.verify()
        path.unlink(); path.write_bytes(reader.INITIAL)
        extra = path.parent / "prepared.pianino"
        extra.write_bytes(b"uncommitted")
        with self.assertRaisesRegex(ValueError, "unexpected recovery files"): self.verify()

    def test_windows_reparse_directory_and_file_attributes_are_refused(self):
        backup = self.root / self.case.backup["file"]
        original = Path.lstat
        for candidate in (backup.parent, backup, self.root / reader.TARGET):
            # A junction is not necessarily Path.is_symlink(). Model its real
            # Win32 attribute independently while retaining ordinary mode bits.
            def reparse(path, *args, **kwargs):
                info = original(path, *args, **kwargs)
                if path == candidate:
                    return SimpleNamespace(st_mode=info.st_mode, st_nlink=info.st_nlink, st_file_attributes=0x400)
                return info
            with self.subTest(path=candidate), patch.object(Path, "lstat", reparse):
                with self.assertRaisesRegex(ValueError, "ordinary unlinked object"): self.verify()

    def test_retained_destination_cannot_be_a_hardlink_alias(self):
        import os
        os.link(self.root / reader.TARGET, self.root / "unexpected-target-alias")
        with self.assertRaisesRegex(ValueError, "ordinary unlinked object"): self.verify()

    def test_native_claim_cannot_promote_postpublication_close_to_racing_cancel(self):
        self.case.report["late_cancel_race_verified"] = True
        with self.assertRaisesRegex(ValueError, "scope/completion"): self.verify()

    def test_capture_is_bound_to_owned_confirmation_and_not_blank(self):
        row = self.case.report["captures"][1]
        row["capture_hwnd"] = 99
        with self.assertRaisesRegex(ValueError, "PNG ownership"): self.verify()
        row["capture_hwnd"] = 17
        raw = png_bytes(880, 520, b"\xff\xff\xff" * 880 * 520)
        (self.root / row["file"]).write_bytes(raw)
        row.update(bytes=len(raw), sha256=reader.digest(raw), colors=1)
        with self.assertRaisesRegex(ValueError, "blank PNG"): self.verify()

    def test_binary_bytes_remain_bound_to_exact_native_inputs(self):
        path = self.binary / "pianino-neon.exe"
        raw = bytearray(path.read_bytes()); raw[-1] = 1; path.write_bytes(raw)
        with self.assertRaisesRegex(ValueError, "binary digest differs"): self.verify()


class ProducerRouteControl(unittest.TestCase):
    def test_real_producer_route_matches_bounded_reader_actions(self):
        # Only platform I/O is replaced. This executes the actual route methods
        # on artificial UIA replies and never calls the Windows binary.
        folder = Path(__file__).parent
        source = ast.parse((folder / "document_replace_window.py").read_bytes())
        own = next(item for item in source.body if isinstance(item, ast.ClassDef) and item.name == "Proof")
        methods = [item for item in own.body if isinstance(item, ast.FunctionDef) and item.name in {"run", "invoke", "state"}]
        personal = ast.parse((folder / "r2_personal_assist_window.py").read_bytes())
        base = next(item for item in personal.body if isinstance(item, ast.ClassDef) and item.name == "Proof")
        methods.append(next(item for item in base.body if isinstance(item, ast.FunctionDef) and item.name == "load_library"))
        namespace = vars(reader).copy()
        declaration = ast.ClassDef(name="Route", bases=[], keywords=[], body=methods, decorator_list=[])
        exec(compile(ast.fix_missing_locations(ast.Module(body=[declaration], type_ignores=[])), "actual replacement producer route", "exec"), namespace)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            case = Evidence(str(root / reader.TARGET))
            observations = {row["step"]: row for row in case.report["observations"]}

            class Driver(namespace["Route"]):
                def __init__(self):
                    self.target, self.recorded, self.pictures = root / reader.TARGET, [], []
                    self.target.write_bytes(reader.INITIAL)
                    self.music, self.midi, self.variant, self.corrupt = (root / name for name in ("Music", "original.mid", "variant.mid", "corrupt.mid"))
                    self.evidence = dict(files=[], observations=[])
                    self.client = SimpleNamespace(finish=lambda: self.call("client_quit", "quit"))

                def launch(self, label):
                    self.label = label
                    self.call(label + "-bind", "bind", pid=7, hwnd=17)

                def observe(self, step, check=None, phase="Ready"):
                    row = deepcopy(observations[step])
                    nodes = {item["automation_id"]: item for item in case.replies[row["command"]]["result"]["nodes"]}
                    if check is not None and not check(nodes): raise AssertionError("actual producer predicate refused synthetic state")
                    self.evidence["observations"].append(row)
                    return nodes

                @staticmethod
                def metric(key): return {286: 43, 70: 9, 981: 0}[key]

                def call(self, label, op, **args):
                    match = reader.STAMP.fullmatch(args.get("id", ""))
                    self.recorded.append((label, op, match[1] if match else args.get("id")))
                    if label == "replacement-confirm": self.target.write_bytes(case.files[reader.TARGET])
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


class CommandLineContract(unittest.TestCase):
    def test_workflow_output_argument_and_stdout_retain_the_same_json_bytes(self):
        with tempfile.TemporaryDirectory() as directory:
            root, commit = Path(directory), "a" * 40
            destination = root / "independent-readback.json"
            result = {"z": [1, 2], "passed": True, "source": "Проверенные байты"}
            expected = (json.dumps(result, ensure_ascii=False, indent=2, sort_keys=True,
                                   allow_nan=False) + "\n").encode("utf-8")
            for args in (["--output", str(destination)], []):
                with patch("sys.argv", ["document_replace_receipt.py", str(root), commit, *args]), \
                     patch.object(reader, "verify", return_value=result) as verify, \
                     patch("sys.stdout", new_callable=io.StringIO) as stdout:
                    reader.main()
                verify.assert_called_once_with(root, commit)
                self.assertEqual(stdout.getvalue().encode("utf-8"), b"" if args else expected)
                self.assertEqual(destination.read_bytes(), expected)

    def test_failed_independent_read_does_not_publish_a_success_report(self):
        with tempfile.TemporaryDirectory() as directory:
            target = Path(directory) / "independent-readback.json"
            with patch("sys.argv", ["document_replace_receipt.py", directory, "a" * 40, "--output", str(target)]), \
                 patch.object(reader, "verify", side_effect=ValueError("retained backup changed")), \
                 self.assertRaisesRegex(ValueError, "retained backup changed"):
                reader.main()
            self.assertFalse(target.exists())


if __name__ == "__main__":
    unittest.main()
