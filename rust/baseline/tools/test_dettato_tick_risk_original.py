"""Original-weight half-tick risk validation: model-free failures and pins."""
import copy
import json
import unittest

from dettato_frontend_inference_study import HISTORICAL_POLICY
from dettato_tick_risk_original import (
    study_checked, validate_same_host, decode_tick,
    GROUPS, EDGES, BINS, FLIPS,
)
from test_dettato_historical_expanded import fake_platform
from dettato_historical_expanded import NEW


def study(notes=1):
    rows=[]
    for i,name in enumerate(GROUPS):
        n=notes if i in (0,1) else 0
        row=dict(scope=name,notes=n,
                 onset_half_tick_bins=[0,0,0,0,0,0,n],
                 offset_half_tick_bins=[0,0,0,0,0,0,n],
                 onset_one_ulp_tick_flip=0,
                 offset_one_ulp_tick_flip=0)
        rows.append(row)
    return dict(schema="pianino-dettato-original-tick-risk-v1",
                tick_rate=9600,diagnostic_edges_ticks=list(EDGES),
                groups=rows,original_notes_unchanged=True,
                raw_note_times_retained=False,midi_rewritten=False,
                thresholds_modified=False,production_activation=False,
                promotion_allowed=False)


class OriginalTickRiskTests(unittest.TestCase):
    def test_exact_bounded_program_partition_and_no_release(self):
        row=study(407)
        counts=study_checked(row,407)
        self.assertEqual(counts["all"]["notes"],407)
        self.assertEqual(counts["gm42"]["notes"],407)
        self.assertEqual(counts["drums"]["notes"],0)
        self.assertFalse(row["midi_rewritten"])
        self.assertFalse(row["production_activation"])

    def test_one_ulp_flip_must_be_bounded_by_real_near_half_tick(self):
        row=study()
        for group in row["groups"][:2]:
            group["onset_half_tick_bins"][6]=0
            group["onset_half_tick_bins"][2]=1
            group["onset_one_ulp_tick_flip"]=1
        self.assertEqual(study_checked(row,1)["all"]["onset_one_ulp_tick_flip"],1)
        row["groups"][1]["onset_one_ulp_tick_flip"]=2
        with self.assertRaises(ValueError):
            study_checked(row,1)
        row=study()
        for group in row["groups"][:2]:
            group["onset_one_ulp_tick_flip"]=1
        with self.assertRaises(ValueError):
            study_checked(row,1)

    def test_no_raw_timing_or_renamed_program_can_pass(self):
        for field,value in (
            ("midi_rewritten",True),
            ("production_activation",True),
            ("promotion_allowed",True),
            ("raw_note_times_retained",True),
            ("diagnostic_edges_ticks",[0.,1e-7]),
        ):
            data=study()
            data[field]=value
            with self.subTest(field=field),self.assertRaises(ValueError):
                study_checked(data,1)
        data=study()
        data["groups"][1]["scope"]="piano"
        with self.assertRaises(ValueError):
            study_checked(data,1)

    def test_program_scope_and_histogram_conservation_refuse_forgery(self):
        for key in (*BINS,*FLIPS):
            data=study()
            data["groups"][0][key]=(
                [0]*7 if key in BINS else 1)
            with self.subTest(field=key),self.assertRaises(ValueError):
                study_checked(data,1)
        data=study()
        data["groups"][0]["onset_half_tick_bins"]=[0]*6+[-1]
        with self.assertRaises(ValueError):
            study_checked(data,1)

    def test_same_host_original_canonical_midi_and_gm_never_rescored(self):
        original=fake_platform("linux")["results"][0]["policies"][HISTORICAL_POLICY]
        note=copy.deepcopy(original)
        case=NEW[0]
        self.assertEqual(validate_same_host(note,
            dict(policies={HISTORICAL_POLICY:original}),case,"linux"),note)
        for key,value in (
            ("midi_sha256","0"*64),
            ("trace",[]),
            ("stitched",dict(original["stitched"],count=22)),
        ):
            wrong=copy.deepcopy(note)
            wrong[key]=value
            with self.subTest(key=key),self.assertRaises(ValueError):
                validate_same_host(wrong,dict(
                    policies={HISTORICAL_POLICY:original}),case,"linux")

    def test_host_transport_requires_real_midi_and_explicit_mode(self):
        x=fake_platform("linux")["results"][0]["policies"][HISTORICAL_POLICY]
        row=copy.deepcopy(x)
        row["schema"]="pianino-dettato-frontend-inference-tick-v2"
        row["tick_risk"]=study()
        with self.assertRaises((ValueError,KeyError)):
            decode_tick(json.dumps(row),dict(id=NEW[0]))
        row["schema"]="pianino-dettato-frontend-inference-v1"
        with self.assertRaises((ValueError,KeyError)):
            decode_tick(json.dumps(row),dict(id=NEW[0]))


if __name__=="__main__":
    unittest.main()
