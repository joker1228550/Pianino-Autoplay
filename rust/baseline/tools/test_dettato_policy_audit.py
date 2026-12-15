"""Policy audits use generated receipts; the real runs remain separate."""
import copy
import unittest

from dettato_eval import (LOCK,SOURCE,REPLAY_MIN_NOTES,note,compare,
    annotation_comparison,source_instrument_quality,partition_probe_quality)
from dettato_policy_audit import review


def fixture():
    truth=[note(.1,.3,60,40),note(.6,.9,62,40),note(1.2,1.4,64,40),
           note(1.8,2.,48,42),note(2.4,2.6,50,42),note(3.,3.2,52,42)]
    case=dict(id="fixture",dataset="musicnet",truth=truth,velocity_truth="not-annotated")
    baseline=[dict(n,program=40) for n in truth]
    # Correct three cello notes but make two violin notes wrong.
    candidate=[dict(n,program=42) if i<2 else n for i,n in enumerate(truth)]
    def quality(rows):
        return source_instrument_quality(case,rows,truth)
    row=dict(case="fixture",kind="recorded",source_sha256="1"*64,
             source_seconds=28,measured=True,midi_sha256="2"*64,
             native_truth=annotation_comparison(case,baseline),reference_truth=annotation_comparison(case,truth),
             parity_program=compare(truth,baseline,True),source_instrument_quality=quality(baseline),
             partition_replay=dict(schema="pianino-dettato-partition-replay-v2",complete=True,
                variants=[dict(min_notes=m,policy="distinct-evidence-v1" if m==30 else "fixed-minimum",
                  notes=len(candidate),midi_sha256="3"*64,source_pitch=annotation_comparison(case,candidate),
                  source_program=annotation_comparison(case,candidate,True),upstream_program=compare(truth,candidate,True),
                  source_instrument_quality=quality(candidate),
                  quality=partition_probe_quality(baseline,candidate,truth,truth,False),
                  shared_neural_predictions=True,production_default_changed=False) for m in REPLAY_MIN_NOTES]))
    return dict(schema="pianino-dettato-long-evaluation-v1",model_lock_sha256=LOCK,original_source_commit=SOURCE,
                native_sha256="4"*64,partition_replay_requested=True,partition_replay_complete=True,results=[row])


class PolicyAuditTests(unittest.TestCase):
    def test_aggregate_gain_does_not_hide_instrument_regression(self):
        e=fixture()
        r=review([e])
        self.assertTrue(r["complete"])
        p=r["policies"][0]
        self.assertAlmostEqual(p["per_recording"][0]["after"]["onset_f1"],2/3)
        self.assertEqual(p["per_recording"][0]["before"]["onset_f1"],.5)
        self.assertEqual(p["per_recording"][0]["changes"]["annotation"]["worsened"],2)
        self.assertEqual(p["per_recording"][0]["changes"]["annotation"]["improved"],3)
        self.assertEqual(p["changed_instrument_regressions"][0]["program"],40)
        self.assertFalse(p["candidate_gate_all"])
        self.assertFalse(r["promoted"])

    def test_incomplete_is_not_aggregated(self):
        e=fixture(); e["results"][0]["measured"]=False
        self.assertEqual(review([e])["policies"],[])

    def test_duplicate_source_and_policy_missing(self):
        e=fixture()
        with self.assertRaisesRegex(ValueError,"duplicate"):
            review([e,e])
        bad=copy.deepcopy(e); bad["results"][0]["partition_replay"]["variants"].pop()
        with self.assertRaisesRegex(ValueError,"fixed replay"):
            review([bad])

    def test_inconsistent_program_and_transition_counts(self):
        e=fixture()
        bad=copy.deepcopy(e)
        bad["results"][0]["partition_replay"]["variants"][0]["source_instrument_quality"]["native"]["pitched_by_program"][0]["matched"]=99
        with self.assertRaises(ValueError):
            review([bad])
        bad=copy.deepcopy(e)
        bad["results"][0]["partition_replay"]["variants"][0]["quality"]["annotation"]["changed_notes"]=999
        with self.assertRaisesRegex(ValueError,"transition"):
            review([bad])

    def test_identity_failure_reported(self):
        e=fixture()
        e["results"][0]["partition_replay"]["variants"][0]["quality"]={"identity_exact":False,"accepted":False}
        self.assertEqual(review([e])["policies"][0]["per_recording"][0]["gate_reasons"],["musical_identity_changed"])


if __name__=="__main__":
    unittest.main()
