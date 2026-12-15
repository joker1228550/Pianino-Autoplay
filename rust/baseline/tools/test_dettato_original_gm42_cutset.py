"""Source-locked original GM42 pre-writer numerical exclusion and refusal oracles."""
from pathlib import Path
import unittest

from dettato_original_gm42_cutset import cutset
from dettato_recording_summary import read

ROOT=Path(__file__).resolve().parents[2]/"progress"
FILES=(
    "M1-13-Dettato-original-GM42-cutset-measured.json",
    "M1-13-Dettato-tick-risk-T18-convergence-measured.json",
    "M1-13-Dettato-temporal-propagation-measured.json",
    "M1-13-Dettato-T18-research-ledger.json",
)


def measured():
    return [read(ROOT/name) for name in FILES]


class OriginalGM42CutsetTests(unittest.TestCase):
    def test_actual_15_note_gm42_count_difference_before_writer(self):
        x=cutset(*measured())
        self.assertEqual([r["gm42_linux"] for r in x["recordings"]],[0,114,0])
        self.assertEqual([r["gm42_windows"] for r in x["recordings"]],[0,99,0])
        self.assertEqual(x["musicnet_2382_gm42_count_difference_before_SMF_writer"],15)
        self.assertFalse(x["musicnet_2382_gm42_cross_os_count_equal"])
        self.assertTrue(x["musicnet_2628_original_windows_offset_quality_conflict_preserved"])
        self.assertTrue(x["musicnet_2416_historical_midi_and_instrument_parity_preserved"])
        self.assertTrue(x["writer_only_one_ulp_cannot_explain_2382_program_reallocation"])
        self.assertFalse(x["actual_neural_numerical_root_proven"])
        self.assertFalse(x["original_GM_quality_accepted"])
        self.assertFalse(x["release_accepted"])
        self.assertFalse(x["full_T18_accepted"])

    def test_forged_gm42_group_or_other_program_partition_refused(self):
        x=measured()
        x[0]["recordings"][1]["gm42_count_linux"]=113
        with self.assertRaises(ValueError):
            cutset(*x)
        x=measured()
        x[0]["recordings"][1]["other_melodic_windows"]=300
        with self.assertRaises(ValueError):
            cutset(*x)

    def test_forged_source_or_cross_platform_midi_refused(self):
        x=measured()
        x[0]["original_review_json_sha256"]="0"*64
        with self.assertRaises(ValueError):
            cutset(*x)
        x=measured()
        x[1]["recordings"][1]["historical_midi_exact_cross_os"]=True
        with self.assertRaises(ValueError):
            cutset(*x)
        x=measured()
        x[0]["recordings"][0]["reference_commit"]="f"*40
        with self.assertRaises(ValueError):
            cutset(*x)

    def test_same_pre_midi_identity_cannot_be_claimed_as_same_programs(self):
        x=measured()
        self.assertFalse(x[2]["cases"][0]["midi_projection"]["program_multiset"])
        x[2]["cases"][0]["midi_projection"]["program_multiset"]=True
        with self.assertRaises(ValueError):
            cutset(*x)
        x=measured()
        x[2]["cases"][0]["shared_identity_projection"]=False
        with self.assertRaises(ValueError):
            cutset(*x)

    def test_changed_2382_windows_gm_score_or_2628_strict_offset_refused(self):
        x=measured()
        x[3]["additional_recordings"][0]["quality_failure_witnesses"]["windows"]=[]
        with self.assertRaises(ValueError):
            cutset(*x)
        x=measured()
        x[3]["original_2628_strict_windows_nonregression"]=True
        with self.assertRaises(ValueError):
            cutset(*x)

    def test_one_ulp_exclusion_only_when_original_measured_risk_is_zero(self):
        x=measured()
        x[1]["recordings"][1]["one_ulp_onset_risk_windows"]=1
        with self.assertRaises(ValueError):
            cutset(*x)
        x=measured()
        x[0]["recordings"][1]["all_ulp_onset_and_offset_flips_zero_both"]=False
        with self.assertRaises(ValueError):
            cutset(*x)

    def test_false_numerical_root_release_or_missing_original_corpus_refused(self):
        x=measured()
        x[0]["numerical_root_cause_proven"]=True
        with self.assertRaises(ValueError):
            cutset(*x)
        x=measured()
        x[1]["release_accepted"]=True
        with self.assertRaises(ValueError):
            cutset(*x)
        x=measured()
        x[0]["recordings"].pop()
        with self.assertRaises(ValueError):
            cutset(*x)


if __name__=="__main__":
    unittest.main()
