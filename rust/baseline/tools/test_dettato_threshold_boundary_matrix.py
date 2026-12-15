"""Fail-closed original MusicNet 2382/2416 margin-contrast oracles.

Use measured, durable *aggregate* receipts already checked by earlier
Windows/Linux original-weight workflows. No media, graph, MIDI or downloads.
"""
import copy
from pathlib import Path
import unittest

from dettato_recording_summary import read
from dettato_threshold_boundary_matrix import validate

ROOT=Path(__file__).resolve().parents[2]/"progress"
FILES=(
    "M1-13-Dettato-threshold-margins-compact.json",
    "M1-13-Dettato-historical-stage-journal.json",
    "M1-13-Dettato-original-threshold-measured.json",
    "M1-13-Dettato-T18-research-ledger.json",
)

def fixtures():
    return [read(ROOT/name) for name in FILES]


class ThresholdBoundaryMatrixOracles(unittest.TestCase):
    def test_actual_first_stage_windows_linux_note_retention_and_refusal(self):
        report=validate(*fixtures())
        self.assertTrue(report["shared_aggregate_difference_with_opposite_final_midi_outcomes"])
        self.assertTrue(report["model_and_source_proof_pinned"])
        self.assertFalse(report["root_cause_proven"])
        self.assertFalse(report["full_T18_accepted"])
        self.assertFalse(report["thresholds_modified"])
        self.assertFalse(report["release_accepted"])
        self.assertEqual([r["original_candidate_counts"] for r in report["cases"]],
                         [[279,260],[216,181]])
        self.assertEqual([r["historical_midi_cross_os_exact"] for r in report["cases"]],
                         [False,True])
        self.assertEqual([len(r["windows_gm_failure_witnesses"]) for r in report["cases"]],
                         [3,0])

    def test_protected_original_thresholds_and_immutable_source_ids(self):
        for key,value in (
            ("original_source_commit","0"*40),
            ("generated_original_model_threshold_values_unchanged",False),
            ("root_cause_proven",True),
            ("release_accepted",True),
        ):
            rows=fixtures()
            rows[0][key]=value
            with self.subTest(key=key), self.assertRaises(ValueError):
                validate(*rows)
        rows=fixtures()
        rows[0]["recordings"][0]["case"]="musicnet-unknown"
        with self.assertRaises(ValueError):
            validate(*rows)

    def test_2382_midi_regression_cannot_be_hidden_by_equal_peak_counts(self):
        for dataset, field in ((0,"candidate_cross_os_midi_exact"),
                               (1,"cross_os_midi_exact"),
                               (2,"midi_exact"),
                               (3,"cross_os_midi_exact")):
            rows=fixtures()
            index="recordings" if dataset in (0,2) else (
                "cases" if dataset==1 else "additional_recordings")
            rows[dataset][index][0][field]=True
            with self.subTest(dataset=dataset),self.assertRaises(ValueError):
                validate(*rows)

    def test_changed_single_histogram_does_not_prove_origin(self):
        rows=fixtures()
        observed=rows[0]["recordings"][0]["contexts"][0]["heads"][1]
        observed["history_six_histogram_l1"]["offset_peak_below"]=0
        with self.assertRaises(ValueError):
            validate(*rows)
        rows=fixtures()
        observed=rows[0]["recordings"][0]["contexts"][0]["heads"][0]
        observed["history_six_histogram_l1"]["onset_above"]=1
        with self.assertRaises(ValueError):
            validate(*rows)
        rows=fixtures()
        rows[0]["recordings"][1]["contexts"][0]["heads"][1][
            "near_onset_above_below_five_bins_exact"]=False
        with self.assertRaises(ValueError):
            validate(*rows)

    def test_exact_truth_and_windows_gm_quality_require_no_regression(self):
        rows=fixtures()
        rows[3]["additional_recordings"][0]["quality_failure_witnesses"]["windows"][0][
            "candidate"]=0.3  # higher onset F1 is not a strict failure
        with self.assertRaises(ValueError):
            validate(*rows)
        rows=fixtures()
        rows[1]["cases"][0]["windows_quality_failures"]=[]
        with self.assertRaises(ValueError):
            validate(*rows)

    def test_incomplete_reused_receipt_cannot_admit_the_stage(self):
        rows=fixtures()
        rows[0]["recordings"][0]["contexts"].pop()
        with self.assertRaises(ValueError):
            validate(*rows)
        rows=fixtures()
        rows[3]["additional_recordings"].pop()
        with self.assertRaises(ValueError):
            validate(*rows)
        rows=fixtures()
        rows[2]["original_midi_and_quality_reproduced"]=False
        with self.assertRaises(ValueError):
            validate(*rows)


if __name__=="__main__":
    unittest.main()
