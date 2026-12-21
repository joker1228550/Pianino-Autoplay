"""Generated transport fixtures; no inference, licensed recordings, or musical acceptance."""
import copy
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
import wave

import recognition_corpus_freeze as f


def note(on=.1, off=.2, pitch=60, program=0, drum=False):
    return dict(on=on, off=off, pitch=pitch, program=program, drum=drum, velocity=64)


class FreezeTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.manifest = self.root / "plan.json"
        self.receipt = self.root / "receipt.json"
        self.cases = []
        for i in range(30):
            split = f.SPLITS[i // 15]
            cls = f.CLASSES[i % 15 % len(f.CLASSES)]
            rate = 8000
            frames = 17 * rate if cls == "repeat-seam-16s" else rate + i
            name = f"case-{i:02d}"
            audio = self.root / (name + ".wav")
            with wave.open(str(audio), "wb") as w:
                w.setparams((1, 2, rate, 0, "NONE", "not compressed"))
                w.writeframes(struct.pack("<h", i + 1 if cls != "silence" else 0) * frames)
            notes = [] if cls == "silence" else [note(drum=cls == "drums")]
            if cls == "repeat-seam-16s":
                notes = [note(15.7, 15.9), note(16.1, 16.3)]
            self.cases.append(dict(id=name, file=audio.name, source_sha256=f.digest(audio.read_bytes()),
                source_group=f"recording-{i:02d}", kind="sampled-render", permission="generated test fixture",
                provenance="generated PCM fixture", annotation="generated label fixture", training_exposure="unverified",
                development_history="new-development" if split == "development" else "reserved-before-tuning",
                split=split, classes=[cls], velocity_truth="not-annotated", truth=notes))
        self.write()

    def write(self):
        self.manifest.write_text(json.dumps(dict(schema=f.SCHEMA, cases=self.cases)), encoding="utf-8")

    def fails(self, pattern):
        self.write()
        with self.assertRaisesRegex(ValueError, pattern):
            f.freeze(self.manifest)

    def cli(self, action):
        return subprocess.run([sys.executable, str(Path(f.__file__)), action, "--manifest", str(self.manifest),
                               "--receipt", str(self.receipt)], capture_output=True, text=True)

    def test_full_structure_and_cli_round_trip(self):
        r = f.freeze(self.manifest)
        self.assertEqual(r["case_count"], 30)
        self.assertEqual(r["split_counts"], {"development": 15, "final": 15})
        self.assertTrue(all(n > 0 for c in r["class_coverage"].values() for n in c.values()))
        self.assertFalse(r["accepted"])
        self.assertFalse(r["independent_holdout_verified"])
        self.assertFalse(r["recognition_measured"])
        self.assertEqual(self.cli("freeze").returncode, 0)
        original = self.receipt.read_bytes()
        self.assertEqual(self.cli("verify").returncode, 0)
        self.assertNotEqual(self.cli("freeze").returncode, 0)
        self.assertEqual(self.receipt.read_bytes(), original)

    def test_missing_fragment(self):
        self.cases.pop()
        self.fails("30–64")

    def test_missing_class_in_final(self):
        self.cases[19]["classes"] = ["fast-repeat"]
        self.fails("final:vocal-accompaniment")

    def test_group_split(self):
        self.cases[15]["source_group"] = self.cases[0]["source_group"]
        self.fails("crosses split")

    def test_known_training_overlap(self):
        self.cases[15]["training_exposure"] = "known-overlap"
        self.fails("known training")

    def test_previously_used_final(self):
        self.cases[15]["development_history"] = "previously-used"
        self.fails("known training")

    def test_same_wav_different_name(self):
        path = self.root / self.cases[15]["file"]
        path.write_bytes((self.root / self.cases[0]["file"]).read_bytes())
        self.cases[15]["source_sha256"] = f.digest(path.read_bytes())
        self.fails("Duplicate/invalid WAV SHA")

    def test_same_pcm_different_container(self):
        path = self.root / self.cases[15]["file"]
        # Trailing container bytes change whole-file hash, not decoded PCM.
        path.write_bytes((self.root / self.cases[0]["file"]).read_bytes() + b"extra")
        self.cases[15]["source_sha256"] = f.digest(path.read_bytes())
        self.fails("Duplicate decoded PCM")

    def test_wav_tamper(self):
        path = self.root / self.cases[0]["file"]
        path.write_bytes(path.read_bytes() + b"x")
        self.fails("SHA-256 mismatch")

    def test_invalid_velocity(self):
        self.cases[0]["truth"][0]["velocity"] = 65
        self.fails("Invented annotation velocity")

    def test_missing_seam_repeat(self):
        self.cases[10]["truth"].pop()
        self.fails("16-second seam")

    def test_silence_with_note(self):
        self.cases[9]["truth"] = [note()]
        self.fails("Silence must")

    def test_wrong_drum_label(self):
        self.cases[6]["truth"][0]["drum"] = False
        self.fails("drum label")

    def test_path_escape(self):
        self.cases[0]["file"] = "../else.wav"
        self.fails("WAV basename")

    def test_changed_annotation_rejects_verified_receipt(self):
        self.assertEqual(self.cli("freeze").returncode, 0)
        self.cases[0]["truth"][0]["pitch"] += 1
        self.write()
        self.assertNotEqual(self.cli("verify").returncode, 0)

    def test_receipt_cannot_promote(self):
        self.assertEqual(self.cli("freeze").returncode, 0)
        r = json.loads(self.receipt.read_text())
        r["accepted"] = True
        self.receipt.write_text(json.dumps(r))
        self.assertNotEqual(self.cli("verify").returncode, 0)

    def test_duplicate_keys(self):
        self.manifest.write_text('{"schema":"x","schema":"y","cases":[]}')
        with self.assertRaisesRegex(ValueError, "Duplicate JSON key"):
            f.freeze(self.manifest)


if __name__ == "__main__":
    unittest.main()
