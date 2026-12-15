"""No-media threshold sensitivity tests; synthetic original MIDI receipts."""
import copy
import unittest

from dettato_threshold_original import compare
from dettato_threshold_sensitivity import diagnose, l1, counts
from test_dettato_threshold_original import inputs


class ThresholdSensitivityOracles(unittest.TestCase):
    def test_baseline_readonly_histograms_and_release_refusal(self):
        l,w,old_l,old_w=inputs()
        exact=compare(l,w,old_l,old_w,l["commit"])
        report=diagnose(l,w,old_l,old_w,exact)
        self.assertEqual(len(report["recordings"]),2)
        self.assertTrue(report["original_sources_and_weights_locked"])
        self.assertTrue(report["original_midi_and_quality_unmodified"])
        self.assertFalse(report["causal_arithmetic_root_proven"])
        self.assertFalse(report["release_accepted"])
        self.assertFalse(report["thresholds_modified"])
        self.assertFalse(report["full_T18_accepted"])
        for row in report["recordings"]:
            self.assertTrue(all(
                h["near_cutoff_counter_exact"]
                for seg in row["segments"] for h in seg["heads"]))

    def test_near_cutoff_difference_does_not_require_different_midi(self):
        l,w,old_l,old_w=inputs()
        head=w["results"][0]["threshold_study"]["segments"][0]["survey"]["heads"][0]
        head["onset_above"][-1]-=1
        head["onset_above"][3]+=1
        rev=compare(l,w,old_l,old_w,l["commit"])
        diagnostic=diagnose(l,w,old_l,old_w,rev)
        a=diagnostic["recordings"][0]
        self.assertTrue(a["candidate_cross_os_midi_exact"])
        self.assertFalse(a["segments"][0]["heads"][0]["near_cutoff_counter_exact"])
        self.assertTrue(a["near_cutoff_peak_counts_cannot_prove_causes"])
        self.assertFalse(diagnostic["actual_music_accuracy_accepted"])

    def test_modified_histogram_receipt_must_recompute_previous_review(self):
        l,w,old_l,old_w=inputs()
        rev=compare(l,w,old_l,old_w,l["commit"])
        w["results"][0]["threshold_study"]["segments"][0]["survey"]["heads"][0]["frame_above"][6]-=1
        w["results"][0]["threshold_study"]["segments"][0]["survey"]["heads"][0]["frame_below"][6]+=1
        with self.assertRaises(ValueError):
            diagnose(l,w,old_l,old_w,rev)

    def test_invalid_bucket_and_wrong_original_midi_refused(self):
        with self.assertRaises(ValueError):
            l1([1,2,3], [1,2,3])
        with self.assertRaises(ValueError):
            l1([0]*6+[-1], [0]*7)
        l,w,old_l,old_w=inputs()
        rev=compare(l,w,old_l,old_w,l["commit"])
        old_w["results"][0]["policies"]["historical-log"]["midi_sha256"]="0"*64
        with self.assertRaises(ValueError):
            diagnose(l,w,old_l,old_w,rev)


if __name__=="__main__":
    unittest.main()
