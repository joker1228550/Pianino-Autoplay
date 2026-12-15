"""Generated local archives exercise staging; no network or real-data claim."""
import io
import tempfile
import unittest
import wave
import zipfile
from pathlib import Path

from dettato_eval import digest, read_json
from dettato_urmp_sample import extract_sample, official_url, stage, MIX_MAX


PIECE = "01_Jupiter_vn_vc"
MIX = f"root/{PIECE}/AuMix_{PIECE}.wav"
N1 = f"root/{PIECE}/Notes_1_vn_01_Jupiter.txt"
N2 = f"root/{PIECE}/Notes_2_vc_01_Jupiter.txt"


def source_bytes():
    b = io.BytesIO()
    with wave.open(b, "wb") as w:
        w.setparams((1, 3, 48000, 0, "NONE", "not compressed"))
        w.writeframes(b"\x01\x02\x03"*(17*48000))
    return b.getvalue()


class UrmpSampleTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.zip = self.root/"source.zip"
        self.data = [(MIX, source_bytes()), (N1, b"0.5 440 1.0\n"), (N2, b"2 220 0.5\n"),
                     (f"root/{PIECE}/Vid_{PIECE}.mp4", b"not needed")]

    def build(self, rows=None):
        with zipfile.ZipFile(self.zip, "w", compression=zipfile.ZIP_DEFLATED) as z:
            for name, data in self.data if rows is None else rows:
                z.writestr(name, data)

    def test_stage(self):
        self.build()
        work = self.root/"work"
        stage(work, self.zip)
        evidence = work/"evidence"
        proof = read_json(evidence/"urmp-sample-proof.json")
        corpus = read_json(evidence/"corpus.json")
        self.assertEqual(proof["archive_sha256"], digest(self.zip))
        self.assertEqual(proof["corpus_sha256"], digest(evidence/"corpus.json"))
        self.assertEqual(len(proof["members"]), 3)
        self.assertEqual(proof["training_exposure"], "known-dataset-overlap")
        self.assertFalse(proof["heldout_confirmed"])
        self.assertEqual(len(corpus), 1)
        self.assertEqual([n["program"] for n in corpus[0]["truth"]], [40, 42])
        self.assertEqual(corpus[0]["seconds"], 17)
        with wave.open(str(work/"corpus"/corpus[0]["file"]), "rb") as w:
            self.assertEqual(w.readframes(1), b"\x02\x03")
        with self.assertRaises(ValueError):
            stage(work, self.zip)

    def test_missing_annotation(self):
        self.build([r for r in self.data if r[0] != N2])
        with self.assertRaisesRegex(ValueError, "one complete"):
            extract_sample(self.zip, self.root)

    def test_unsafe_path(self):
        self.build(self.data+[("../escape", b"x")])
        with self.assertRaisesRegex(ValueError, "Unsafe"):
            extract_sample(self.zip, self.root)
        self.assertFalse((self.root.parent/"escape").exists())

    def test_duplicate(self):
        import warnings
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            self.build(self.data+[self.data[1]])
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            extract_sample(self.zip, self.root)

    def test_multiple_samples(self):
        self.build(self.data+[(name.replace("root/", "other/", 1), value) for name,value in self.data])
        with self.assertRaisesRegex(ValueError, "one complete"):
            extract_sample(self.zip, self.root)

    def test_oversized_annotation(self):
        self.build([(name, b"x"*(2*1024**2+1) if name==N1 else value) for name,value in self.data])
        with self.assertRaisesRegex(ValueError, "oversized"):
            extract_sample(self.zip, self.root)

    def test_bad_clock(self):
        self.build([(name, b"18 440 1\n" if name==N1 else value) for name,value in self.data])
        work = self.root/"work"
        with self.assertRaisesRegex(ValueError, "source clock"):
            stage(work, self.zip)
        self.assertFalse(work.exists())

    def test_official_url(self):
        self.assertTrue(official_url("https://labsites.rochester.edu/air/datasets/URMP_sample.zip"))
        for url in ("http://labsites.rochester.edu/a", "https://labsites.rochester.edu.example/a",
                    "https://labsites.rochester.edu@other.example/a", "https://example.com/a"):
            self.assertFalse(official_url(url))


if __name__ == "__main__":
    unittest.main()
