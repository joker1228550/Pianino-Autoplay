"""Original-weight first-stage attribution negatives with synthetic receipts only."""
import copy
import unittest

from dettato_frontend_inference_study import HISTORICAL_POLICY
from dettato_historical_expanded import review as expanded_review, NEW
from dettato_historical_localization import analyze, stage_boundary
from dettato_t18_research_ledger import EXPANDED_COMMIT
from test_dettato_historical_expanded import fake_platform, prior


def receipts():
    linux,windows=fake_platform("linux"),fake_platform("windows")
    for report in (linux,windows):
        report["commit"]=EXPANDED_COMMIT
    old=expanded_review(linux,windows,prior())
    old.update(cross_os_original_source_proof_exact=True,
               generated_proof_bytes_identical=True,
               original_source_proof_sha256_by_os=dict(linux="b"*64,windows="b"*64))
    source=dict(cross_os_original_source_proof_exact=True,
                generated_proof_bytes_identical=True,
                original_source_proof_sha256_by_os=dict(linux="b"*64,windows="b"*64))
    return linux,windows,old,source


class HistoricalStageLocalizationTests(unittest.TestCase):
    def test_no_divergence_is_not_new_acceptance(self):
        evidence=analyze(*receipts())
        self.assertEqual(len(evidence["cases"]),2)
        self.assertTrue(evidence["historical_midi_uniformly_reproduced"])
        self.assertFalse(evidence["strict_music_quality_accepted"])
        self.assertFalse(evidence["numeric_root_cause_proven"])
        self.assertFalse(evidence["production_arithmetic_changed"])
        self.assertFalse(evidence["release_accepted"])
        self.assertFalse(evidence["full_T18_accepted"])

    def test_earliest_stage_hash_is_not_root_cause_proof(self):
        left,right,_,source=receipts()
        row=right["results"][0]
        row["policies"][HISTORICAL_POLICY]["trace"][0]["confidence"]="f"*64
        old=expanded_review(left,right,prior())
        old.update(cross_os_original_source_proof_exact=True,
                   generated_proof_bytes_identical=True,
                   original_source_proof_sha256_by_os=dict(linux="b"*64,windows="b"*64))
        got=analyze(left,right,old,source)
        first=got["cases"][0]["first_observed_cross_os_candidate_boundary"]
        self.assertEqual((first["kind"],first["segment"],first["phase"]),
                         ("hashed-neural-stage",1,"transcriber"))
        self.assertIn("confidence",first["differing_fields"])
        self.assertFalse(got["cases"][0]["numerically_causal_explanation_proven"])
        self.assertEqual(got["cases"][1]["first_observed_cross_os_candidate_boundary"]["kind"],"none")

    def test_stitched_and_midi_boundaries_are_separate(self):
        l,w,_,_=receipts()
        first=l["results"][0]["policies"][HISTORICAL_POLICY]
        second=copy.deepcopy(first)
        second["stitched"]["offsets"]="f"*64
        self.assertEqual(stage_boundary(first,second)["kind"],"unrounded-stitched-events")
        second=copy.deepcopy(first)
        second["midi_sha256"]="f"*64
        self.assertEqual(stage_boundary(first,second)["kind"],"midi-output-serialization")

    def test_original_review_and_provenance_tampering_fail(self):
        for fault in ("wrong_source","wrong_commit","wrong_review","wrong_trace"):
            l,w,old,source=receipts()
            if fault=="wrong_source":
                w["source_proof_sha256"]="0"*64
            elif fault=="wrong_commit":
                w["commit"]="a"*40
            elif fault=="wrong_review":
                old["additional_recordings"][0]["historical_both"]=False
            else:
                old["additional_recordings"][0]["windows_candidate_trace_differences"]=[]
                w["results"][0]["policies"][HISTORICAL_POLICY]["trace"][0]["onsets"]="f"*64
            with self.subTest(fault=fault),self.assertRaises(ValueError):
                analyze(l,w,old,source)


if __name__=="__main__":
    unittest.main()
