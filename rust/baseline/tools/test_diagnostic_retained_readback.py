import json
import tempfile
import unittest
from pathlib import Path

from diagnostic_cycle_receipt import digest
from diagnostic_retained_readback import locate

COMMIT = "a" * 40


def fixture(root, prefix):
    proof = root / prefix
    folder = proof / "window/diagnostic-export"
    folder.mkdir(parents=True)
    for name in ("cycles.json", "cycle-progress.jsonl", "accessibility-client-transcript.jsonl"):
        (folder / name).write_bytes(b"{}\n")
    binary = proof / "bin/pianino-neon.exe"
    binary.parent.mkdir()
    binary.write_bytes(b"test fixture only")
    (proof / "inputs.json").write_text(json.dumps(dict(
        schema="pianino.draft-transfer.focused-inputs.v1", commit=COMMIT,
        exe_sha256=digest(binary.read_bytes()))), encoding="utf-8")
    return folder, binary


class RetainedArtifactControls(unittest.TestCase):
    def test_flat_and_nested_root_bind_actual_paths(self):
        for prefix in ("", "a/_temp/diag3187/proof"):
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                folder, binary = fixture(root, prefix)
                self.assertEqual(locate(root, COMMIT), (folder, binary))

    def test_wrong_executable_commit_or_ambiguous_receipt_refused(self):
        for mutation in ("exe", "commit", "duplicate", "missing-progress"):
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                folder, binary = fixture(root, "proof")
                commit = COMMIT
                if mutation == "exe":
                    binary.write_bytes(b"changed")
                elif mutation == "commit":
                    commit = "b" * 40
                elif mutation == "duplicate":
                    fixture(root, "other/proof")
                else:
                    (folder / "cycle-progress.jsonl").unlink()
                with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                    locate(root, commit)

    def test_linked_report_or_binary_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            folder, binary = fixture(root, "proof")
            binary.rename(root / "other")
            binary.symlink_to(root / "other")
            with self.assertRaises(ValueError):
                locate(root, COMMIT)


if __name__ == "__main__":
    unittest.main()
