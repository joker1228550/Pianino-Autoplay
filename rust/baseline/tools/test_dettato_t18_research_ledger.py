"""T18 evidence ledger tests. All inputs are generated, no audio or model."""
import copy
import unittest

from dettato_t18_research_ledger import validate, EXPANDED_COMMIT
from dettato_historical_expanded import review as expanded_review
from dettato_tuning_calibration import analysis as calibration_analysis
from dettato_historical_conflict import strict_conflict
from test_dettato_historical_expanded import fake_platform, prior
from test_dettato_tuning_calibration import fixtures
from test_dettato_historical_conflict import record_for_host


def receipts():
    expanded=expanded_review(fake_platform("linux"),fake_platform("windows"),prior())
    expanded["commit"]=EXPANDED_COMMIT
    expanded["cross_os_original_source_proof_exact"]=True
    expanded["generated_proof_bytes_identical"]=False
    expanded["original_source_proof_sha256_by_os"]=dict(linux="a"*64,windows="b"*64)
    linux,windows,tuning=fixtures()
    calibration=calibration_analysis(linux,windows,tuning)
    old_linux,old_windows=record_for_host()
    conflict=strict_conflict(old_linux,old_windows)
    return expanded,tuning,calibration,conflict


class T18ResearchLedgerTests(unittest.TestCase):
    def test_complete_research_is_still_not_release(self):
        x=validate(*receipts())
        self.assertEqual(x["fixed_musicnet_recordings"],3)
        self.assertTrue(x["additional_historical_midi_exact"])
        self.assertTrue(x["portable_tuning_27_cross_os_exact"])
        self.assertFalse(x["historical_three_recording_quality_gate"])
        self.assertFalse(x["full_T18_accepted"])
        self.assertFalse(x["promoted"])
        self.assertFalse(x["release_accepted"])
        self.assertFalse(x["experimental_tuning_activated"])
        self.assertIn("fixed-2628-strict-windows-offset-mae",x["failures"])

    def test_additional_recording_regression_cannot_be_hidden(self):
        items=list(receipts())
        items[0]["additional_recordings"][0]["quality_nonregression_both"]=False
        items[0]["additional_recordings"][0]["windows_quality_failures"]=[
            dict(scope="pitch",metric="offset_mae_ms",native=10.,candidate=10.001)]
        items[0]["additional_strict_gate"]=False
        x=validate(*items)
        self.assertFalse(x["additional_quality_nonregression"])
        self.assertFalse(x["additional_strict_gate"])
        items[0]["additional_strict_gate"]=True
        with self.assertRaises(ValueError):
            validate(*items)

    def test_measured_2382_cross_os_failure_is_recorded_without_waiver(self):
        rows=list(receipts())
        first=rows[0]["additional_recordings"][0]
        first.update(historical_both=False,candidate_cross_os_exact=False,
                     identity_except_offset_both=False,quality_nonregression_both=False,
                     windows_quality_failures=[
                         dict(scope="program",metric="onset_f1",native=.3,candidate=.2)])
        rows[0]["additional_strict_gate"]=False
        result=validate(*rows)
        self.assertFalse(result["additional_historical_midi_exact"])
        self.assertFalse(result["additional_strict_gate"])
        self.assertIn("musicnet-2382-historical-midi-mismatch",result["failures"])
        self.assertIn("musicnet-2382-candidate-cross-os-midi-mismatch",result["failures"])
        self.assertIn("musicnet-2382-candidate-quality-regression",result["failures"])
        self.assertFalse(result["full_T18_accepted"])
        self.assertEqual(result["additional_recordings"][0]["windows_quality_failure_count"],1)

    def test_metric_witness_cannot_claim_improvement_is_regression(self):
        items=list(receipts())
        row=items[0]["additional_recordings"][0]
        row["quality_nonregression_both"]=False
        row["windows_quality_failures"]=[dict(
            scope="pitch",metric="offset_mae_ms",native=15.,candidate=14.)]
        items[0]["additional_strict_gate"]=False
        with self.assertRaises(ValueError):
            validate(*items)
        row["windows_quality_failures"]=[dict(
            scope="pitch",metric="offset_mae_ms",native=15.,candidate=15.1)]
        result=validate(*items)
        self.assertFalse(result["additional_quality_nonregression"])
        self.assertEqual(len(result["additional_recordings"][0]["quality_failure_witnesses"]["windows"]),1)

    def test_source_proof_semantic_gate_cannot_be_replaced_by_bytes(self):
        rows=list(receipts())
        rows[0]["cross_os_original_source_proof_exact"]=False
        with self.assertRaises(ValueError):
            validate(*rows)
        rows=list(receipts())
        rows[0]["generated_proof_bytes_identical"]=True
        with self.assertRaises(ValueError):
            validate(*rows)
        rows=list(receipts())
        rows[0]["original_source_proof_sha256_by_os"]["windows"]="bad"
        with self.assertRaises(ValueError):
            validate(*rows)

    def test_history_conflict_no_waiver_by_accuracy_candidate(self):
        for key,value in (
            ("strict_windows_candidate_regression",False),
            ("threshold_relaxed",True),
            ("matching_historical_midi_and_strict_same_host_nonregression_simultaneously_satisfied",True),
        ):
            items=list(receipts())
            items[3][key]=value
            with self.subTest(key=key), self.assertRaises(ValueError):
                validate(*items)

    def test_required_original_recording_fingerprints(self):
        for source,key,value in (
            (0,"original_weight_quality_nonregression_both",True),
            (1,"portable_all_exact",False),
            (2,"experimental_tuning_activated",True),
        ):
            items=list(receipts())
            row=items[source]["prior"] if source==0 else items[source]
            row[key]=value
            with self.subTest(source=source,key=key), self.assertRaises(ValueError):
                validate(*items)
        items=list(receipts())
        items[1]["cases"].pop()
        with self.assertRaises(ValueError):
            validate(*items)

    def test_incomplete_evidence_rejected_and_no_fake_holdout(self):
        items=list(receipts())
        items[0]["additional_recordings"].pop()
        with self.assertRaises(ValueError):
            validate(*items)
        items=list(receipts())
        items[2]["independent_holdout"]=True
        with self.assertRaises(ValueError):
            validate(*items)


if __name__=="__main__":
    unittest.main()
