import copy
import unittest
from dettato_frontend_inference_study import (FIXED, identity_except_offset, offset_delta,
    quality, quality_nonregression, validate_quality, validate_trace)
from dettato_cross_platform import midi_fingerprints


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

    def test_exact_historical_control_clock(self):
        self.assertEqual(len(FIXED),2)
        self.assertEqual(FIXED["pitched-smoke"][2],24000)


if __name__=="__main__":
    unittest.main()
