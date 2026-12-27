"""Refusal controls over explicit fixtures, never evidence of Windows execution."""
from pathlib import Path
from hashlib import sha256
import struct
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import c15_catalog_inputs as inputs
from browser_receipt import png_bytes
from r2_personal_assist_inputs import bank_bytes


def history_fixture(entries):
    def query(row):
        source, sort, period, author, page, search = row
        encoded = search.encode("utf-8")
        return bytes((source, sort, period, author)) + struct.pack("<HH", page, len(encoded)) + encoded
    body = b"PNCAT001" + bytes((len(entries),)) + b"".join(map(query, entries))
    views = {}
    for row in entries:
        views.setdefault(row[0], row)
    body += bytes((len(views),)) + b"".join(query(views[source]) + b"\0\0" for source in sorted(views))
    return body + sha256(body).digest()


class CatalogInputBinding(unittest.TestCase):
    commit = "a" * 40
    tree = "b" * 40

    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        self.root = Path(self.folder.name)
        self.proof = self.root / "proof"
        (self.proof / "bin").mkdir(parents=True)
        self.exe = self.proof / "bin/pianino-neon.exe"
        self.exe.write_bytes(b"MZ" + b"bounded executable envelope fixture" * 3)
        self.bank = self.proof / "bin/piano.bin"
        self.bank.write_bytes(bank_bytes())
        self.midi = inputs.ROOT / inputs.MIDI_SOURCE
        common = dict(schema="pianino.r2-personal-assist.inputs.v1", commit=self.commit, tree=self.tree,
            exe_sha256=inputs.digest(self.exe.read_bytes()), exe_bytes=self.exe.stat().st_size,
            bank_sha256=inputs.digest(self.bank.read_bytes()), bank_bytes=self.bank.stat().st_size,
            midi_sha256=inputs.digest(b"distinct common exercise identity"),
            synthetic_bank=True, ci_bank_fixture=inputs.CI_BANK_FIXTURE)
        common.update(dict.fromkeys(("network_inputs", "model_weights", "full_corpus", "user_playlist",
            "physical_input", "physical_sound", "physical_game", "production_acceptance", "portable_built"), False))
        (self.proof / "inputs.json").write_bytes(inputs.json_bytes(common))
        self.source = patch.object(inputs, "source_binding", return_value=dict(
            tree=self.tree, source_files=[dict(file="explicit-source-envelope-fixture", bytes=7, sha256="c" * 64)]))
        self.source.start()
        self.addCleanup(self.source.stop)
        self.record = inputs.prepare(self.proof, self.commit, self.exe, self.bank, self.midi)
        for directory, schema in (("catalog-material", "pianino.catalog-material.window.v1"),
                                  ("catalog-download", "pianino.catalog-download.window.v1")):
            root = self.proof / directory
            root.mkdir()
            receipt = {key: self.record[key] for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256")}
            receipt.update(schema=schema, passed=True, closed_cleanly=True, physical_input=False, physical_sound=False)
            (root / "window-check.json").write_bytes(inputs.json_bytes(receipt))
        self.prefetch = self.proof / "prefetch"
        self.prefetch.mkdir()
        for name, body in inputs.prefetch_fixture_pages().items():
            (self.prefetch / name).write_bytes(body)
        receipt = {key: self.record[key] for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256", "ci_bank_fixture")}
        receipt.update(schema="pianino.catalog.prefetch.native.v2", captures=[], observations=[], clean_exits=1,
            physical_audio=False, live_network=False, passed=True, document_preserved=True,
            studio_sha256=self.record["midi_sha256"])
        for step, expected in inputs.PREFETCH_STAGES:
            values = {str(key): 0 for key in inputs.KEYS}
            values["1"] = 1
            values.update({str(key): value for key, value in expected.items()})
            receipt["observations"].append(dict(step=step, values=values))
        (self.prefetch / "virtual-piano.json").write_bytes(
            (inputs.ROOT / "rust/crates/neon/src/catalog_fetch/fixtures/virtual-piano.json").read_bytes())
        os_new, os_old = (0, 1, 4, 3, 1, "fixturex"), (0, 1, 4, 3, 2, "fixture")
        for source, entries in (("os", [os_new, os_old]), ("vp", [(6, 1, 1, 1, 1, "fixture"), os_old, os_new])):
            for phase in ("before", "after"):
                (self.prefetch / f"history-{source}-{phase}.bin").write_bytes(history_fixture(entries))
        # Decoder/refusal fixture only, deliberately unrelated to a real UI.
        colors = tuple((160 + n, 35 + n, 70 + n) for n in range(8))
        rgb = bytes(channel for pixel in range(880 * 520) for channel in colors[pixel % len(colors)])
        png = png_bytes(880, 520, rgb)
        for name in inputs.PREFETCH_FRAMES:
            (self.prefetch / name).write_bytes(png)
            receipt["captures"].append(dict(file=name, width=880, height=520, dpi=96,
                sha256=inputs.digest(png), colors=8,
                capture="WM_PRINTCLIENT/owned destination; exact submitted bytes"))
        (self.prefetch / "check.json").write_bytes(inputs.json_bytes(receipt))

    def reject_json(self, relative, alter, pattern=None):
        path = self.proof / relative
        raw = path.read_bytes()
        value = inputs.parse(raw)
        alter(value)
        path.write_bytes(inputs.json_bytes(value))
        try:
            with self.assertRaisesRegex(ValueError, pattern or "."):
                inputs.verify(self.proof, self.commit)
        finally:
            path.write_bytes(raw)

    def test_bound_scoped_headers_and_real_prefetch_decoder_do_not_claim_full_acceptance(self):
        result = inputs.verify(self.proof, self.commit)
        self.assertTrue(result["passed"])
        self.assertEqual(result["prefetch"]["observations"], 18)
        self.assertEqual(result["prefetch"]["client_rasters"], 4)
        self.assertTrue(result["prefetch"]["both_history_forms_restored_without_search"])
        self.assertFalse(result["material_protocol_verified_by_this_reader"])
        self.assertFalse(result["download_protocol_verified_by_this_reader"])
        self.assertFalse(result["full_T16_accepted"])
        self.assertFalse(result["production_acceptance"])
        self.assertNotEqual(self.record["common_exercise_sha256"], self.record["midi_sha256"])

    def test_every_actual_retained_exe_bank_and_midi_mutation_is_refused(self):
        for path in (self.exe, self.bank, self.proof / inputs.MIDI_FILE):
            raw = path.read_bytes()
            path.write_bytes(raw[:-1] + bytes([raw[-1] ^ 1]))
            try:
                with self.subTest(path=path.name), self.assertRaises(ValueError):
                    inputs.verify(self.proof, self.commit)
            finally:
                path.write_bytes(raw)

    def test_commit_tree_and_common_input_scope_cannot_be_rebound(self):
        for key, value in (("commit", "d" * 40), ("tree", "e" * 40), ("exe_bytes", True),
                           ("bank_sha256", "0" * 64), ("synthetic_bank", False),
                           ("ci_bank_fixture", "unknown"), ("production_acceptance", True)):
            with self.subTest(key=key):
                self.reject_json("inputs.json", lambda row, k=key, v=value: row.update({k: v}))
        for key, value in (("commit", "d" * 40), ("source_files", []), ("production_acceptance", True),
                           ("midi_source", "other.mid"), ("midi_bytes", True)):
            with self.subTest(binding=key):
                self.reject_json(inputs.BINDING_FILE, lambda row, k=key, v=value: row.update({k: v}))

    def test_each_material_and_download_header_requires_exact_current_run(self):
        for directory in ("catalog-material", "catalog-download"):
            for key, value in (("commit", "d" * 40), ("exe_sha256", "e" * 64), ("bank_sha256", "f" * 64),
                               ("midi_sha256", "0" * 64), ("passed", False), ("closed_cleanly", 1),
                               ("schema", "pianino.m1.window.v1"), ("production_acceptance", True)):
                with self.subTest(directory=directory, key=key):
                    self.reject_json(directory + "/window-check.json", lambda row, k=key, v=value: row.update({k: v}))

    def test_prefetch_identity_scope_and_missing_completion_are_refused(self):
        for key, value in (("commit", "d" * 40), ("exe_sha256", "e" * 64), ("bank_sha256", "f" * 64),
                           ("midi_sha256", "0" * 64), ("ci_bank_fixture", None), ("passed", False),
                           ("clean_exits", True), ("physical_audio", True), ("live_network", True),
                           ("studio_sha256", "0" * 64), ("document_preserved", False),
                           ("production_acceptance", True)):
            with self.subTest(key=key):
                self.reject_json("prefetch/check.json", lambda row, k=key, v=value: row.update({k: v}))

    def test_prefetch_requires_ordered_cancel_cache_and_no_chain_observations(self):
        for index in (0, 2, 3, 4, 6, 10, 11, 12, 13, 14, 15, 16, 17):
            def change(row, index=index):
                key = str(next(iter(inputs.PREFETCH_STAGES[index][1])))
                row["observations"][index]["values"][key] += 1
            with self.subTest(index=index):
                self.reject_json("prefetch/check.json", change)
        self.reject_json("prefetch/check.json", lambda row: row["observations"].pop())
        self.reject_json("prefetch/check.json", lambda row: row["observations"].reverse())
        self.reject_json("prefetch/check.json", lambda row: row["observations"][0]["values"].update({"3": False}))
        self.reject_json("prefetch/check.json", lambda row: row["observations"][0]["values"].update({"4": 1}))

    def test_restore_only_refuses_hidden_fetch_stale_results_or_cache_loss(self):
        for index, key in ((11, "93"), (12, "94"), (11, "16"), (12, "89"), (15, "2"), (16, "5")):
            with self.subTest(index=index, key=key):
                self.reject_json("prefetch/check.json", lambda row, index=index, key=key:
                    row["observations"][index]["values"].update({key: row["observations"][index]["values"][key] + 1}))

    def test_restored_history_is_retained_and_independently_decoded(self):
        target = self.prefetch / "history-os-after.bin"
        original = target.read_bytes()
        target.write_bytes(original[:-1] + bytes((original[-1] ^ 1,)))
        with self.assertRaisesRegex(ValueError, "changed the saved"):
            inputs.verify(self.proof, self.commit)
        target.write_bytes(original)
        altered = history_fixture([(0, 1, 4, 3, 1, "different"), (0, 1, 4, 3, 2, "fixture")])
        for phase in ("before", "after"):
            (self.prefetch / f"history-os-{phase}.bin").write_bytes(altered)
        with self.assertRaisesRegex(ValueError, "queries or independent"):
            inputs.verify(self.proof, self.commit)
        with self.assertRaisesRegex(ValueError, "envelope"):
            inputs.history_entries(original[:-1])
        trailing = original[:-32] + b"extra"
        with self.assertRaisesRegex(ValueError, "trailing"):
            inputs.history_entries(trailing + sha256(trailing).digest())

    def test_prefetch_pages_and_decoded_client_rasters_are_independent_bytes(self):
        path = self.prefetch / "online-sequencer-page-2.html"
        raw = path.read_bytes()
        path.write_bytes(raw.replace(b"318703", b"318704"))
        with self.assertRaisesRegex(ValueError, "fixture page"):
            inputs.verify(self.proof, self.commit)
        path.write_bytes(raw)
        frame = self.prefetch / inputs.PREFETCH_FRAMES[0]
        frame_raw = frame.read_bytes()
        frame.write_bytes(frame_raw[:-1] + bytes([frame_raw[-1] ^ 1]))
        with self.assertRaisesRegex(ValueError, "digest"):
            inputs.verify(self.proof, self.commit)
        frame.write_bytes(frame_raw)
        self.reject_json("prefetch/check.json", lambda row: row["captures"][0].update(colors=9), "colors")
        self.reject_json("prefetch/check.json", lambda row: row["captures"][0].update(file="../catalog-page1.png"), "identity")
        self.reject_json("prefetch/check.json", lambda row: row["captures"].pop(), "count")

    def test_blank_capture_still_fails_when_its_hash_is_updated(self):
        path = self.prefetch / inputs.PREFETCH_FRAMES[0]
        raw = path.read_bytes()
        blank = png_bytes(880, 520, b"\0" * (880 * 520 * 3))
        path.write_bytes(blank)
        try:
            self.reject_json("prefetch/check.json", lambda row: row["captures"][0].update(
                sha256=inputs.digest(blank), colors=1), "blank")
        finally:
            path.write_bytes(raw)

    def test_source_snapshot_change_or_missing_artifact_is_refused(self):
        with patch.object(inputs, "source_binding", return_value=dict(tree=self.tree, source_files=[])):
            with self.assertRaisesRegex(ValueError, "binding differs"):
                inputs.verify(self.proof, self.commit)
        path = self.proof / "catalog-download/window-check.json"
        path.unlink()
        with self.assertRaisesRegex(ValueError, "missing"):
            inputs.verify(self.proof, self.commit)

    def test_duplicate_keys_and_linked_evidence_are_refused(self):
        path = self.prefetch / "check.json"
        raw = path.read_bytes()
        path.write_bytes(b'{"passed":false,' + raw[1:])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            inputs.verify(self.proof, self.commit)
        path.write_bytes(raw)
        target = self.root / "foreign.json"
        target.write_bytes(raw)
        path.unlink()
        try:
            path.symlink_to(target)
        except OSError:
            path.write_bytes(raw)
            self.skipTest("symlink creation unavailable")
        with self.assertRaisesRegex(ValueError, "linked"):
            inputs.verify(self.proof, self.commit)

    def test_prepare_refuses_existing_evidence_or_different_actual_inputs_without_overwrite(self):
        before = (self.proof / inputs.BINDING_FILE).read_bytes()
        with self.assertRaisesRegex(ValueError, "preserve existing"):
            inputs.prepare(self.proof, self.commit, self.exe, self.bank, self.midi)
        self.assertEqual((self.proof / inputs.BINDING_FILE).read_bytes(), before)
        (self.proof / inputs.BINDING_FILE).unlink()
        (self.proof / inputs.MIDI_FILE).unlink()
        other = self.root / "other.exe"
        other.write_bytes(b"MZ" + b"different" * 16)
        with self.assertRaisesRegex(ValueError, "native catalog exe differs"):
            inputs.prepare(self.proof, self.commit, other, self.bank, self.midi)
        self.assertFalse((self.proof / inputs.BINDING_FILE).exists())
        self.assertFalse((self.proof / inputs.MIDI_FILE).exists())

    def test_synthetic_bank_opt_in_is_exact_narrow_and_explicit(self):
        self.assertEqual(inputs.fixture_environment(self.bank, None), {})
        self.assertEqual(inputs.fixture_environment(self.bank, inputs.CI_BANK_FIXTURE),
                         {"PIANINO_CI_BANK_FIXTURE": inputs.CI_BANK_FIXTURE})
        with self.assertRaisesRegex(ValueError, "unknown"):
            inputs.fixture_environment(self.bank, "accept-any-bank")
        raw = self.bank.read_bytes()
        self.bank.write_bytes(raw[:-1] + bytes([raw[-1] ^ 1]))
        with self.assertRaisesRegex(ValueError, "bytes differ"):
            inputs.fixture_environment(self.bank, inputs.CI_BANK_FIXTURE)


class CatalogSourceBinding(unittest.TestCase):
    def test_actual_git_source_binding_refuses_foreign_head_and_uncommitted_sources(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            names = ("producer.py", "reader.py")
            for name in names:
                (root / name).write_text("# Exact local test source\n", encoding="utf-8")
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            subprocess.run(["git", "add", "--", *names], cwd=root, check=True)
            subprocess.run(["git", "-c", "user.name=Source Fixture", "-c", "user.email=fixture@example.invalid",
                            "commit", "-qm", "Local binding fixture"], cwd=root, check=True)
            commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root).decode().strip()
            with patch.object(inputs, "ROOT", root), patch.object(inputs, "SOURCE_FILES", names):
                binding = inputs.source_binding(commit)
                self.assertEqual([row["file"] for row in binding["source_files"]], list(names))
                self.assertEqual(binding["source_files"][0]["sha256"], inputs.digest((root / names[0]).read_bytes()))
                with self.assertRaisesRegex(ValueError, "requested commit"):
                    inputs.source_binding("0" * 40)
                (root / names[0]).write_text("# Changed local producer\n", encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "source differs"):
                    inputs.source_binding(commit)


if __name__ == "__main__":
    unittest.main()
