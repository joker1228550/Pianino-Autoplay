"""Synthetic source and strict independent combined inference receipt controls."""
from pathlib import Path
import tempfile
import unittest
import wave

import dettato_combined_original_weight as study


class CombinedStudyTests(unittest.TestCase):
    def test_exact_integer_fixture_independently_repeated(self):
        with tempfile.TemporaryDirectory() as directory:
            a, b = (Path(directory) / n for n in ("a.wav", "b.wav"))
            self.assertEqual(study.fixture(a), study.fixture(b))
            self.assertEqual(a.read_bytes(), b.read_bytes())
            with wave.open(str(a), "rb") as source:
                self.assertEqual((source.getnchannels(), source.getsampwidth(), source.getframerate(),
                                  source.getnframes()), (1, 2, 16000, 128000))
            self.assertEqual(len(study.NOTES), 6)
            self.assertTrue(all(x[0] < x[1] for x in study.NOTES))

    def test_inactive_tuning_refused(self):
        import struct
        bits = [struct.pack(">d", x).hex() for x in (0., .99, 0., 1.)]
        with self.assertRaises(Exception):
            study.tuning(bits)

    def test_exact_active_clock_bits(self):
        import struct
        bits = [struct.pack(">d", x).hex() for x in (30., .9, -30., .98)]
        self.assertEqual(study.tuning(bits)["shift"], -30.)


if __name__ == "__main__":
    unittest.main()
