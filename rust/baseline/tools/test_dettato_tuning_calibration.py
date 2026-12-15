"""Original tuning relative-calibration negatives, without recordings or CI downloads."""
import copy
import math
import struct
import unittest

from dettato_tuning_calibration import analysis, wrap, ORIGINAL
from dettato_tuning_recordings import review, KINDS
from test_dettato_tuning_recordings import make_platform


def bits(values):
    return [struct.pack(">d", x).hex() for x in values]


def fixtures():
    linux, windows = make_platform("linux"), make_platform("windows")
    for platform in (linux, windows):
        platform["commit"] = ORIGINAL
        count = 0
        for source in platform["recordings"]:
            for window in source["receipt"]["windows"]:
                for idx, (_, target, _) in enumerate(KINDS[1:], 1):
                    case = window["cases"][idx]
                    active = count < 15
                    cents = 1200. * math.log2(16000./target) if active else 0.
                    strength = .99 if active else 0.
                    shift = -cents if active else 0.
                    ratio = 2**(shift/1200)
                    for policy in ("native","portable"):
                        case[policy]["tuning_bits"] = bits((cents, strength, shift, ratio))
                        case[policy]["retuned_frames"] = round(case["frames"]/ratio)
                        case[policy]["retuned_pcm"] = "c"*64 if active else case["pcm"]
                    count += 1
    frozen = review(linux, windows)
    assert frozen["portable_all_exact"] and frozen["active_derived_controls"] == 15
    return linux, windows, frozen


class RelativeCalibrationTests(unittest.TestCase):
    def test_recording_relative_shift_is_not_musical_ground_truth(self):
        a, b, c = fixtures()
        d = analysis(a, b, c)
        self.assertEqual(d["derived_windows"], 18)
        self.assertEqual(d["policy_comparisons"], 36)
        self.assertEqual(d["portable_derived_inactive"], 3)
        self.assertTrue(d["portable_all_exact"])
        self.assertFalse(d["quality_verified"])
        self.assertFalse(d["experimental_tuning_activated"])
        self.assertFalse(d["policy_promoted"])
        self.assertFalse(d["release_accepted"])
        self.assertFalse(d["independent_holdout"])

    def test_cross_os_changed_decision_and_frozen_summary_refused(self):
        a, b, c = fixtures()
        altered = copy.deepcopy(b)
        altered["recordings"][0]["receipt"]["windows"][0]["cases"][1]["portable"]["retuned_pcm"] = "d"*64
        with self.assertRaises(ValueError):
            analysis(a, altered, c)
        altered = copy.deepcopy(c)
        altered["active_derived_controls"] = 18
        with self.assertRaises(ValueError):
            analysis(a, b, altered)

    def test_cannot_mix_commit_or_candidate_source(self):
        a, b, c = fixtures()
        b["commit"] = "f"*40
        with self.assertRaises(ValueError):
            analysis(a, b, c)
        a,b,c = fixtures()
        b["recordings"][0]["receipt"]["windows"][0]["source_pcm"]="d"*64
        with self.assertRaises(ValueError):
            analysis(a, b, c)

    def test_modulo_semitone_clock_and_float_bounds(self):
        self.assertAlmostEqual(wrap(72), -28)
        self.assertAlmostEqual(wrap(-72), 28)
        self.assertAlmostEqual(wrap(0.), 0.)
        with self.assertRaises(ValueError):
            wrap(float("nan"))


if __name__ == "__main__":
    unittest.main()
