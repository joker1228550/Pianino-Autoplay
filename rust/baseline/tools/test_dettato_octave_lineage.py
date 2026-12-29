"""Independent synthetic ambiguity and exact lineage controls."""
from hashlib import sha256
from pathlib import Path
import struct
import tempfile
import unittest

import dettato_eval as ev
import dettato_octave_lineage as study


def stage(phase, rows):
    identity, on, off, confidence = bytearray(), bytearray(), bytearray(), bytearray()
    detail = []
    for i, (source, pitch, slot, velocity, start, end, score) in enumerate(rows):
        identity.extend(struct.pack("<QBBB", 2**64 - 1 if source is None else source,
                                    pitch, slot or 255, velocity or 255))
        on.extend(struct.pack("<d", start))
        off.extend(struct.pack("<d", end))
        confidence.extend(struct.pack("<f", score))
        detail.append(dict(index=i, source=source, pitch=pitch, slot=slot, velocity_proxy=velocity,
                           on_bits=struct.pack(">d", start).hex(), off_bits=struct.pack(">d", end).hex(),
                           confidence_bits=struct.pack(">f", score).hex()))
    return dict(segment=1, phase=phase, rows=detail), dict(
        segment=1, phase=phase, count=len(rows), lineage=sha256(identity).hexdigest(),
        onsets=sha256(on).hexdigest(), offsets=sha256(off).hexdigest(), confidence=sha256(confidence).hexdigest())


class OctaveLineageTests(unittest.TestCase):
    def test_distinct_original_controls_and_polyphony(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            a = study.fixture(root / "mono.wav", "rich-monophonic")
            b = study.fixture(root / "poly.wav", "genuine-octaves-polyphonic")
            self.assertNotEqual(a["source_pcm_sha256"], b["source_pcm_sha256"])
            self.assertEqual(a, study.fixture(root / "mono-again.wav", "rich-monophonic"))
            self.assertEqual(b, study.fixture(root / "poly-again.wav", "genuine-octaves-polyphonic"))
            self.assertTrue(any(x["pitch"] - y["pitch"] == 12 and x["on"] == y["on"]
                                for x in b["truth"] for y in b["truth"]))

    def test_identical_pcm_has_distinct_source_labels(self):
        p = study.ambiguity_control()
        self.assertEqual(p["one_voice_pcm16_sha256"], p["two_voice_pcm16_sha256"])
        self.assertNotEqual(p["one_voice_pitches"], p["two_voice_pitches"])
        self.assertFalse(p["filter_applied"])

    def test_exact_transcriber_origin_and_real_octave_are_distinguished(self):
        trace = [
            stage("transcriber", [(None, 55, 1, None, .5, 1.5, .8),
                                   (None, 67, 1, None, .5, 1.4, .7)]),
            stage("evidence", [(0, 55, None, None, .5, 1.5, .9),
                               (1, 67, None, None, .5, 1.4, .8)]),
            stage("grouper_input", [(0, 55, 1, 105, .5, 1.5, .8),
                                    (1, 67, 1, 95, .5, 1.4, .7)]),
        ]
        details, hashes = zip(*trace)
        lower, upper = ev.note(.5, 1.5, 55, velocity=105), ev.note(.5, 1.4, 67, velocity=95)
        mono = study.provenance(details, hashes, {"notes": [lower, upper]}, [lower])
        poly = study.provenance(details, hashes, {"notes": [lower, upper]}, [lower, upper])
        self.assertEqual(mono["final"][1]["unique_origin"]["kind"], "transcriber")
        self.assertTrue(mono["cooccurring_octaves"][0]["upper_extra"])
        self.assertTrue(poly["cooccurring_octaves"][0]["both_truth"])
        self.assertFalse(poly["filter_applied"])
        details[0]["rows"][1]["confidence_bits"] = "3f000000"
        with self.assertRaises(Exception):
            study.provenance(details, hashes, {"notes": [lower, upper]}, [lower, upper])

    def test_inserted_evidence_origin_not_misattributed(self):
        trace = [
            stage("transcriber", [(None, 55, 1, None, .5, 1.5, .8)]),
            stage("evidence", [(0, 55, None, None, .5, 1.5, .9),
                               (None, 67, None, None, .5, 1.4, .8)]),
            stage("grouper_input", [(0, 55, 1, 105, .5, 1.5, .8),
                                    (1, 67, 1, 95, .5, 1.4, .7)]),
        ]
        details, hashes = zip(*trace)
        lower, upper = ev.note(.5, 1.5, 55, velocity=105), ev.note(.5, 1.4, 67, velocity=95)
        result = study.provenance(details, hashes, {"notes": [lower, upper]}, [lower])
        self.assertEqual(result["final"][1]["unique_origin"]["kind"], "evidence_insertion")
        self.assertEqual(result["inserted_evidence_indices"], [1])


if __name__ == "__main__":
    unittest.main()
