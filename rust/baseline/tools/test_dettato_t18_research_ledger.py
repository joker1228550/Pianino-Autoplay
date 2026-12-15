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
        items[0]["additional_strict_gate"]=False
        x=validate(*items)
        self.assertFalse(x["additional_quality_nonregression"])
        self.assertFalse(x["additional_strict_gate"])
        items[0]["additional_strict_gate"]=True
        with self.assertRaises(ValueError):
            validate(*items)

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
