import copy
import unittest

from dettato_specialized_queue import MIDI, SOURCE, compare_receipts


def row(worker, host, target):
    return dict(schema="pianino-dettato-original-queue-v2", passed=True,
                original_weights_verified=True, forced_process_exit=True,
                recovery_while_live_refused=True, first_attempt_immutable=True,
                source_clock_verified=True, previous_exact_midi_match=True,
                exported_exact=True, input_audio_excluded=True,
                real_recordings_accepted=False, release_accepted=False,
                restored_segments=1, computed_after_resume=1, notes=4, segments=2,
                source_sha256=SOURCE, exact_midi_sha256=MIDI,
                worker_sha256=worker, host_sha256=host,
                seam_quality=dict(passed=True, quality_scope="synthetic-two-segment"),
                checkpoint_hashes={"manifest": target, "segment-000000.pchk": "a"*64,
                                   "segment-000001.pchk": "b"*64})


class SpecializedQueueTests(unittest.TestCase):
    def setUp(self):
        self.ids = ("1"*64, "2"*64, "3"*64, "4"*64)
        self.a = row(*self.ids[:2], "c"*64)
        self.b = row(*self.ids[2:], "d"*64)

    def compare(self):
        return compare_receipts(self.a, self.b, *self.ids)

    def test_exact_midi_with_distinct_checkpoint_identity(self):
        result = self.compare()
        self.assertTrue(result["exact_historical_midi"])
        self.assertTrue(result["synthetic_seam_exact"])

    def test_wrong_midi_and_source(self):
        for key in ("exact_midi_sha256", "source_sha256"):
            original = copy.deepcopy(self.b)
            self.b[key] = "0"*64
            with self.assertRaises(ValueError):
                self.compare()
            self.b = original

    def test_refuse_recomputed_or_missing_segment(self):
        self.b["restored_segments"] = 0
        with self.assertRaises(ValueError):
            self.compare()
        self.b["restored_segments"] = 1
        del self.b["checkpoint_hashes"]["segment-000001.pchk"]
        with self.assertRaises(ValueError):
            self.compare()

    def test_refuse_shared_identity_or_unbound_executable(self):
        self.b["checkpoint_hashes"] = self.a["checkpoint_hashes"]
        with self.assertRaises(ValueError):
            self.compare()
        self.b["checkpoint_hashes"] = row(*self.ids[2:], "d"*64)["checkpoint_hashes"]
        self.b["worker_sha256"] = self.ids[0]
        with self.assertRaises(ValueError):
            self.compare()

    def test_refuse_unsupported_acceptance_or_seam_claim(self):
        self.b["release_accepted"] = True
        with self.assertRaises(ValueError):
            self.compare()
        self.b["release_accepted"] = False
        self.b["seam_quality"]["quality_scope"] = "real"
        with self.assertRaises(ValueError):
            self.compare()


if __name__ == "__main__":
    unittest.main()
