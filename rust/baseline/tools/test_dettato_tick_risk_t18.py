"""Synthetic anti-promotion oracles for measured three-recording half-tick risk."""
import copy
from pathlib import Path
import unittest

from dettato_tick_risk_t18 import (integrate,CASES,NOTES,GROUPS,REVIEW_SCHEMA)
from dettato_frontend_extension import FIXED
from dettato_historical_expanded import PREVIOUS
from dettato_t18_research_ledger import EXPANDED_COMMIT
from dettato_recording_summary import read

ROOT=Path(__file__).resolve().parents[2]/"progress"


def fixture():
    ledger=read(ROOT/"M1-13-Dettato-T18-research-ledger.json")
    temporal=read(ROOT/"M1-13-Dettato-temporal-propagation-measured.json")
    groups=[]
    for index,name in enumerate(CASES):
        count=NOTES[name]
        gm=99 if index==1 else 0
        partitions=[count,gm,count-gm,0]
        entries=[]
        for scope,n in zip(GROUPS,partitions):
            entries.append(dict(scope=scope,notes_equal=True,
                linux_note_count=n,windows_note_count=n,
                onset_bins_equal=True,offset_bins_equal=True,
                onset_one_ulp_flip_linux=0,onset_one_ulp_flip_windows=0,
                offset_one_ulp_flip_linux=0,offset_one_ulp_flip_windows=0))
        flags=([True,False,True],[False,False,True],[True,True,True])[index]
        groups.append(dict(case=name,
            original_source_sha256=FIXED[name][0],
            source_reference_commit=PREVIOUS if index==0 else EXPANDED_COMMIT,
            historical_midi_pinned_linux=True,
            historical_midi_pinned_windows=index!=1,
            historical_candidate_cross_os_midi_exact=flags[0],
            original_windows_strict_quality_nonregression=flags[1],
            original_linux_strict_quality_nonregression=flags[2],
            original_same_host_midi_and_gm_reproduced=True,
            root_cause_proven=False,note_groups=entries))
    data=dict(schema=REVIEW_SCHEMA,commit="f"*40,cases=groups,
        complete_same_commit_candidate_risk_observation=True,
        historical_midi_exact_all_three=False,
        strict_original_quality_accepted=False,
        all_original_musicnet_same_commit_strict_gate=False,
        original_model_and_source_checksums_pinned=True,
        original_stitched_time_one_ulp_risk_diagnostic_only=True,
        original_weight_inference_performed=True,
        raw_notes_or_midi_retained=False,thresholds_modified=False,
        model_math_changed=False,experimental_tuning_activated=False,
        production_dispatch_changed=False,root_cause_proven=False,
        heldout_confirmed=False,full_T18_accepted=False,
        promoted=False,release_accepted=False)
    return data,ledger,temporal


class TickRiskT18RefusalTests(unittest.TestCase):
    def test_complete_sources_kept_strict_even_with_zero_hypothetical_risk(self):
        v=integrate(*fixture())
        self.assertEqual(len(v["recordings"]),3)
        self.assertEqual([r["total_original_notes"] for r in v["recordings"]],
                         [407,414,284])
        self.assertEqual([r["strict_windows_gm_quality_pass"]
                          for r in v["recordings"]],[False,False,True])
        self.assertTrue(v["one_ulp_risk_is_only_hypothetical"])
        self.assertFalse(v["historical_all_midi_exact"])
        self.assertFalse(v["full_T18_accepted"])
        self.assertFalse(v["release_accepted"])

    def test_nonzero_bounded_one_ulp_counters_never_imply_causes(self):
        a,b,c=fixture()
        for g in (a["cases"][1]["note_groups"][0],
                  a["cases"][1]["note_groups"][1]):
            g["offset_one_ulp_flip_windows"]=1
        v=integrate(a,b,c)
        self.assertEqual(v["recordings"][1]["gm42_offset_risk_windows"],1)
        self.assertFalse(v["recordings"][1]["original_one_ulp_change_observed"])
        self.assertFalse(v["strict_original_gm_accepted"])

    def test_missing_original_wav_or_wrong_historical_midi_is_refused(self):
        for field,value in (("original_source_sha256","0"*64),
                            ("source_reference_commit","0"*40),
                            ("historical_midi_pinned_windows",True),
                            ("historical_candidate_cross_os_midi_exact",True),
                            ("original_same_host_midi_and_gm_reproduced",False)):
            data,ledger,temporal=fixture()
            data["cases"][1][field]=value
            with self.subTest(field=field),self.assertRaises(ValueError):
                integrate(data,ledger,temporal)

    def test_false_quality_pass_and_hidden_2628_refusal_rejected(self):
        a,b,c=fixture()
        a["cases"][0]["original_windows_strict_quality_nonregression"]=True
        with self.assertRaises(ValueError):
            integrate(a,b,c)
        a,b,c=fixture()
        b["original_2628_strict_windows_nonregression"]=True
        with self.assertRaises(ValueError):
            integrate(a,b,c)
        a,b,c=fixture()
        b["additional_recordings"][0]["nonregression"]=True
        with self.assertRaises(ValueError):
            integrate(a,b,c)

    def test_program_partition_and_cross_platform_counts_never_inferred(self):
        a,b,c=fixture()
        a["cases"][1]["note_groups"][1]["windows_note_count"]=100
        a["cases"][1]["note_groups"][1]["notes_equal"]=False
        with self.assertRaises(ValueError):
            integrate(a,b,c)
        a,b,c=fixture()
        a["cases"][1]["note_groups"][1]["offset_one_ulp_flip_windows"]=1000
        with self.assertRaises(ValueError):
            integrate(a,b,c)

    def test_exact_2416_stitched_timing_forbids_hypothetical_platform_difference(self):
        a,b,c=fixture()
        a["cases"][2]["note_groups"][2]["offset_bins_equal"]=False
        with self.assertRaises(ValueError):
            integrate(a,b,c)
        a,b,c=fixture()
        a["cases"][2]["note_groups"][2]["onset_one_ulp_flip_windows"]=1
        with self.assertRaises(ValueError):
            integrate(a,b,c)

    def test_source_proof_wrong_temporal_or_false_release_flag_rejected(self):
        a,b,c=fixture()
        a["promoted"]=True
        with self.assertRaises(ValueError):
            integrate(a,b,c)
        a,b,c=fixture()
        c["stage_case_count"]=1
        with self.assertRaises(ValueError):
            integrate(a,b,c)
        a,b,c=fixture()
        a["commit"]="z"*40
        with self.assertRaises(ValueError):
            integrate(a,b,c)


if __name__=="__main__":
    unittest.main()
