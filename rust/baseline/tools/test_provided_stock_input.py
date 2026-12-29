"""Generated ZIP controls; the real library archive is never fetched by tests."""
import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import provided_stock_input as subject


class ProvidedStockTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.manifest = self.root / "manifest.json"
        self.provenance = self.root / "provenance.json"
        self.output = self.root / "prepared/playlist.zip"
        self.receipt = self.root / "prepared/receipt.json"
        stream = io.BytesIO()
        with zipfile.ZipFile(stream, "w") as archive:
            archive.writestr("generated.txt", "transport fixture, no musical material")
        self.payload = stream.getvalue()
        self.identity = dict(subject.IDENTITY, size_bytes=len(self.payload), zip_entries=1,
                             sha256=hashlib.sha256(self.payload).hexdigest())
        self.proof = dict(schema="pianino.provided-stock-library.v1", **self.identity,
                          archive_crc_passed=True,
                          downloaded_via_authenticated_connector_file_reference=True,
                          provided_stock_identity_matches_original_gate=True,
                          corpus_acceptance=False, music_not_committed=True)
        self.provenance.write_text(json.dumps(self.proof), encoding="utf-8")
        self.proof_sha = subject.digest(self.provenance)
        self.policy = dict(schema="pianino.provided-stock-input.v1", **self.identity,
                           provenance_sha256=self.proof_sha, corpus_acceptance=False,
                           music_not_committed=True)
        self.manifest.write_text(json.dumps(self.policy), encoding="utf-8")
        for guard in (patch.object(subject, "IDENTITY", self.identity),
                      patch.object(subject, "PROVENANCE_SHA", self.proof_sha),
                      patch("urllib.request.build_opener", side_effect=AssertionError("unexpected network"))):
            guard.start()
            self.addCleanup(guard.stop)

    def run_prepare(self, **kwargs):
        return subject.prepare(self.manifest, self.provenance, self.output, self.receipt, **kwargs)

    def test_local_provided_copy_requires_exact_bytes_and_retains_source(self):
        source = self.root / "provided.zip"
        source.write_bytes(self.payload)
        with patch.object(subject, "receive_provided", side_effect=AssertionError("unexpected transport")):
            result = self.run_prepare(local_source=source)
        self.assertEqual(source.read_bytes(), self.payload)
        self.assertEqual(self.output.read_bytes(), self.payload)
        self.assertEqual(result["transport"], "provided_local_copy")
        self.assertTrue(result["input_ready"])
        self.assertFalse(result["corpus_acceptance"])

    def test_exact_explicit_input_uses_only_the_bound_transport(self):
        with patch.object(subject, "receive_provided", side_effect=lambda p: p.write_bytes(self.payload)) as transport:
            self.run_prepare()
        self.assertEqual(transport.call_count, 1)
        self.assertEqual(self.output.read_bytes(), self.payload)

    def test_other_file_or_provenance_is_refused_before_transport(self):
        for key, value in (("drive_id", "unrelated-file"), ("sha256", "0" * 64),
                           ("access", "external_corpus"), ("provenance_sha256", "0" * 64),
                           ("corpus_acceptance", True)):
            policy = dict(self.policy, **{key: value})
            self.manifest.write_text(json.dumps(policy), encoding="utf-8")
            with self.subTest(key=key), patch.object(subject, "receive_provided") as transport:
                with self.assertRaises(ValueError):
                    self.run_prepare()
                transport.assert_not_called()
            self.assertFalse(self.output.parent.exists())

    def test_changed_authorization_receipt_is_refused_before_transport(self):
        self.provenance.write_text(json.dumps(dict(self.proof, archive_crc_passed=False)))
        with patch.object(subject, "receive_provided") as transport:
            with self.assertRaisesRegex(ValueError, "authorization receipt differs"):
                self.run_prepare()
            transport.assert_not_called()

    def test_corrupt_received_bytes_never_publish_an_input_or_success_receipt(self):
        data = self.payload[:-1] + bytes([self.payload[-1] ^ 1])
        with patch.object(subject, "receive_provided", side_effect=lambda p: p.write_bytes(data)):
            with self.assertRaisesRegex(ValueError, "length or SHA-256 differs"):
                self.run_prepare()
        self.assertFalse(self.output.exists())
        self.assertFalse(self.receipt.exists())
        self.assertEqual(list(self.output.parent.iterdir()), [])

    def test_existing_input_and_receipt_are_preserved_without_transport(self):
        self.output.parent.mkdir()
        for target in (self.output, self.receipt):
            target.write_bytes(b"preserve")
            with patch.object(subject, "receive_provided") as transport:
                with self.assertRaisesRegex(ValueError, "Preserve existing"):
                    self.run_prepare()
                transport.assert_not_called()
            self.assertEqual(target.read_bytes(), b"preserve")
            target.unlink()

    def test_publication_race_keeps_the_other_input_and_refuses_success(self):
        def receive(path):
            path.write_bytes(self.payload)
            self.output.write_bytes(b"concurrent existing input")
        with patch.object(subject, "receive_provided", side_effect=receive):
            with self.assertRaises(FileExistsError):
                self.run_prepare()
        self.assertEqual(self.output.read_bytes(), b"concurrent existing input")
        self.assertFalse(self.receipt.exists())


if __name__ == "__main__":
    unittest.main()
