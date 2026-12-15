"""Source-free original-weight temporal propagation negative oracles."""
import copy
import unittest

from dettato_temporal_propagation import inspect_pair, PINNED_THRESHOLD
from dettato_threshold_original import compare
from test_dettato_threshold_original import inputs


def fixtures():
    l,w,p,q=inputs()
    l["commit"]=w["commit"]=PINNED_THRESHOLD
    prior=compare(l,w,p,q,PINNED_THRESHOLD)
    return l,w,p,q,prior


class TemporalPropagationOracles(unittest.TestCase):
    def test_unchanged_original_midi_stage_and_quality_not_accepted(self):
        a,b,c,d,prior=fixtures()
        report=inspect_pair(a,b,c,d,prior)
        self.assertEqual(report["stage_case_count"],2)
        self.assertFalse(report["numeric_root_cause_proven"])
        self.assertFalse(report["strict_gm_quality_accepted"])
        self.assertFalse(report["release_accepted"])
        self.assertTrue(all(x["stage_counts_equal"]
                            and x["stage_identity_projection_equal"]
                            for x in report["recordings"]))
        self.assertEqual([x["original_historical_candidate_cross_os_midi_exact"]
                          for x in report["recordings"]],[True,True])

    def test_cross_os_transcriber_timing_difference_does_not_imply_release_failure(self):
        l,w,p,q,_=fixtures()
        row=w["results"][0]["result"]["trace"][0]
        old=q["results"][0]["policies"]["historical-log"]["trace"][0]
        row["onsets"]=old["onsets"]="f"*64
        row["confidence"]=old["confidence"]="e"*64
        rev=compare(l,w,p,q,PINNED_THRESHOLD)
        result=inspect_pair(l,w,p,q,rev)
        first=result["recordings"][0]
        self.assertEqual(first["first_observed_hash_boundary"]["phase"],"transcriber")
        self.assertTrue(first["stage_counts_equal"])
        self.assertTrue(first["stage_identity_projection_equal"])
        self.assertTrue(first["original_historical_candidate_cross_os_midi_exact"])
        self.assertFalse(first["causal_model_arithmetic_root_proven"])

    def test_stitched_identity_and_quality_cannot_contradict_exact_midi(self):
        l,w,p,q,prior=fixtures()
        w["results"][0]["result"]["stitched"]["lineage"]="f"*64
        q["results"][0]["policies"]["historical-log"]["stitched"]["lineage"]="f"*64
        rev=compare(l,w,p,q,PINNED_THRESHOLD)
        with self.assertRaises(ValueError):
            inspect_pair(l,w,p,q,rev)

    def test_wrong_prior_original_weight_or_promotion_claim_refused(self):
        l,w,p,q,prior=fixtures()
        p["results"][0]["policies"]["historical-log"]["midi_sha256"]="0"*64
        with self.assertRaises(ValueError):
            inspect_pair(l,w,p,q,prior)
        l,w,p,q,prior=fixtures()
        prior["release_accepted"]=True
        with self.assertRaises(ValueError):
            inspect_pair(l,w,p,q,prior)
        l,w,p,q,prior=fixtures()
        w["commit"]="f"*40
        with self.assertRaises(ValueError):
            inspect_pair(l,w,p,q,prior)

    def test_source_trace_phases_cannot_be_misaligned(self):
        l,w,p,q,prior=fixtures()
        w["results"][0]["result"]["trace"][0]["phase"]="grouper_input"
        q["results"][0]["policies"]["historical-log"]["trace"][0]["phase"]="grouper_input"
        with self.assertRaises(ValueError):
            inspect_pair(l,w,p,q,prior)


if __name__=="__main__":
    unittest.main()
