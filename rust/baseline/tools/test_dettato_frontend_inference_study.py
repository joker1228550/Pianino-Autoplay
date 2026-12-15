import copy
import unittest
import json
from pathlib import Path
import tempfile
from dettato_frontend_inference_study import (FIXED, identity_except_offset, offset_delta,
    quality, quality_nonregression, validate_quality, validate_trace, study_policy,
    log_preflight, HISTORICAL_POLICY, LOG_REFERENCE_COMMIT, checked)
from dettato_cross_platform import midi_fingerprints
from test_dettato_arithmetic_review import log_receipt


def event(on,off,pitch=60):
    return dict(on=on,off=off,pitch=pitch,program=0,drum=False,velocity=80)


def clock(notes):
    return dict(notes=notes,end_tick=9600,ppq=4800,tempo_us=500000,tracks=[dict(program=0)])


class FrontendInferenceTests(unittest.TestCase):
    def test_release_changes_do_not_change_other_identity(self):
        a=clock([event(0.,.5),event(0.,.6),event(.7,.9,64)])
        b=clock([event(0.,.5),event(0.,.61),event(.7,.9,64)])
        self.assertTrue(identity_except_offset(midi_fingerprints(a),midi_fingerprints(b)))
        r=offset_delta(a,b)
        self.assertEqual(r["changed_offsets"],1)
        self.assertEqual(r["max_abs_ticks"],96)
        self.assertEqual(r["ambiguous_identity_groups"],1)
        b["notes"][0]["pitch"]=61
        self.assertFalse(identity_except_offset(midi_fingerprints(a),midi_fingerprints(b)))
        self.assertIsNone(offset_delta(a,b))

    def test_duration_quality_and_unknown_velocity(self):
        truth=[event(.1,.4)]
        case=dict(truth=truth,velocity_truth="not-annotated")
        a=quality(case,truth)
        b=quality(case,[event(.1,.9)])
        self.assertTrue(quality_nonregression(a,a))
        self.assertFalse(quality_nonregression(a,b))
        self.assertIsNone(a["program"]["velocity_mae"])
        validate_quality(a,1,True)
        bad=copy.deepcopy(a)
        bad["per_program"][0]["metrics"]["matched"]=0
        with self.assertRaises(ValueError):
            validate_quality(bad,1,True)

    def test_trace_requires_complete_ordered_contexts(self):
        row=dict(segments=2,notes=3,
            trace=[dict(segment=s,phase=p,count=2,lineage="a"*64,onsets="b"*64,
                       offsets="c"*64,confidence="d"*64)
                   for s in (1,2) for p in ("transcriber","evidence","grouper_input")],
            stitched=dict(count=3,lineage="a"*64,onsets="b"*64,offsets="c"*64))
        validate_trace(row,1238528,44100)
        for key,value in (("phase","other"),("segment",1),("offsets","bad")):
            bad=copy.deepcopy(row)
            bad["trace"][-1][key]=value
            with self.assertRaises(ValueError):
                validate_trace(bad,1238528,44100)

    def test_historical_study_scope_is_separate(self):
        policies,schema,key=study_policy(HISTORICAL_POLICY)
        self.assertEqual(policies,("native","historical-log"))
        self.assertTrue(schema.endswith("-v2"))
        self.assertEqual(key,"candidate_historical_exact")
        with self.assertRaises(ValueError):
            study_policy("automatic")
        with self.assertRaises(ValueError):
            checked(dict(schema="pianino-dettato-frontend-inference-study-v1"),
                    "linux",HISTORICAL_POLICY)

    def test_log_preflight_binds_measured_linux_and_split_candidate(self):
        with tempfile.TemporaryDirectory() as name:
            prior=Path(name)
            (prior/"commit.txt").write_text(LOG_REFERENCE_COMMIT,encoding="utf-8")
            data=log_receipt()
            (prior/"dettato-arithmetic-boundaries.json").write_text(json.dumps(dict(
                schema="pianino-dettato-arithmetic-boundaries-v1",log=data)),encoding="utf-8")
            good=copy.deepcopy(data)
            self.assertTrue(log_preflight(prior,good)["log_reference_exact"])
            good["primitive"]["split"].update(sha256="0"*64,changed=1,max_ulp=1)
            with self.assertRaises(ValueError):
                log_preflight(prior,good)
            (prior/"commit.txt").write_text("0"*40,encoding="utf-8")
            with self.assertRaises(ValueError):
                log_preflight(prior,data)

    def test_exact_historical_control_clock(self):
        self.assertEqual(len(FIXED),2)
        self.assertEqual(FIXED["pitched-smoke"][2],24000)


if __name__=="__main__":
    unittest.main()
