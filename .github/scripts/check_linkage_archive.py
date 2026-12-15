"""Negative end-to-end checks on the frozen 2382 replay. No audio or model."""
import copy
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2] / "rust"
SCRIPT = ROOT / "baseline/tools/dettato_linkage_replay.py"
PROGRESS = ROOT / "progress"
ARCHIVE = PROGRESS / "Studio-3187-linkage"
INPUTS = [PROGRESS / "M1-13-Dettato-2382-linkage.json",
          ARCHIVE / "linux.json", ARCHIVE / "windows.json"]


def invoke(inputs):
    return subprocess.run([sys.executable, "-B", SCRIPT, *inputs], timeout=20,
                          capture_output=True, encoding="utf-8")


class Archive(unittest.TestCase):
    def test_refusals_have_specific_causes(self):
        docs = [json.loads(path.read_bytes()) for path in INPUTS]
        original = invoke(INPUTS)
        self.assertEqual(original.returncode, 0, original.stderr)
        self.assertEqual(json.loads(original.stdout.split(" ", 1)[1]), docs[0]["partition"])
        tests = [
            (0, lambda o: o["receipt"].update(release_accepted=True), "First divergence changed"),
            (0, lambda o: o["receipt"].update(full_T18_accepted=True), "First divergence changed"),
            (0, lambda o: o["partition"]["boundary"].update(transferred_rows=15), "Partition replay changed"),
            (0, lambda o: o["midi_sha256"].update(windows="0" * 64), "Wrong MIDI fingerprint"),
            (1, lambda o: o["trace"][453].update(distance=0.1), "Changed frozen trace"),
            (2, lambda o: o["trace"].pop(), "Changed frozen trace"),
        ]
        with tempfile.TemporaryDirectory() as tmp:
            for index, (file_index, mutate, reason) in enumerate(tests):
                with self.subTest(case=index):
                    value = copy.deepcopy(docs[file_index])
                    mutate(value)
                    paths = INPUTS.copy()
                    paths[file_index] = Path(tmp) / f"changed-{index}.json"
                    paths[file_index].write_text(json.dumps(value), encoding="utf-8")
                    proc = invoke(paths)
                    self.assertNotEqual(proc.returncode, 0)
                    self.assertFalse(proc.stdout)
                    self.assertIn("ValueError: " + reason, proc.stderr)


if __name__ == "__main__":
    unittest.main()
