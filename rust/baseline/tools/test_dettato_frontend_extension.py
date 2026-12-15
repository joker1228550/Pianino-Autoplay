import copy
import unittest

from dettato_frontend_extension import (
    ADDITIONAL, FIXED, SCHEDULE, TRUTH, check_delta, compare_pair, hybrid_result, process_ok,
)
from dettato_frontend_inference_study import quality
from dettato_cross_platform import REAL_CASE, midi_fingerprints
from test_dettato_frontend_inference_study import clock, event


def row(notes, trace_tag="a"):
    q=quality(dict(truth=[event(.1,.4)],velocity_truth="not-annotated"),notes)
    f=midi_fingerprints(clock(notes))
    return dict(midi_sha256=f["all_events"],midi_fingerprints=f,quality=q,
        trace=[dict(segment=1,phase=phase,count=len(notes),lineage="a"*64,
                    onsets="b"*64,offsets=trace_tag*64,confidence="d"*64)
               for phase in ("transcriber","evidence","grouper_input")],
        stitched=dict(count=len(notes),lineage="a"*64,onsets="b"*64,offsets=trace_tag*64))


class ExtensionTests(unittest.TestCase):
    def test_control_schedule_reuses_previous_native_portable_only_for_hybrids(self):
        self.assertEqual(SCHEDULE[REAL_CASE],("lane-only","grouper-only"))
        self.assertEqual(len(ADDITIONAL),2)
        self.assertEqual(sum(len(v) for v in SCHEDULE.values()),6)
        self.assertEqual(sorted(TRUTH.values()),[295,408,455])
        self.assertEqual(len({v[0] for v in FIXED.values()}),3)

    def test_hybrid_upstream_reference_is_selected_lane(self):
        native=row([event(.1,.4)],"a")
        # The independent MIDI reader requires exact 9600 Hz tick geometry.
        portable=row([event(.1,3841/9600)],"c")
        lane=copy.deepcopy(portable)
        group=copy.deepcopy(native)
        self.assertTrue(hybrid_result(native,portable,lane,"lane-only")[
            "upstream_matches_selected_prior"])
        self.assertTrue(hybrid_result(native,portable,group,"grouper-only")[
            "upstream_matches_selected_prior"])
        self.assertFalse(hybrid_result(native,portable,group,"lane-only")[
            "upstream_matches_selected_prior"])

    def test_different_annotations_and_midi_claims_refused(self):
        a=row([event(.1,.4)])
        b=copy.deepcopy(a)
        b["quality"]["pitch"]["reference"]=2
        with self.assertRaises(ValueError):
            compare_pair(a,b)
        b=copy.deepcopy(a)
        b["midi_fingerprints"]["without"]["offset"]="c"*64
        with self.assertRaises(ValueError):
            compare_pair(a,b)

    def test_identical_midi_cannot_claim_one_tick_drift(self):
        a=row([event(.1,.4)])
        delta=dict(notes=1,changed_offsets=1,max_abs_ticks=1,sum_abs_ticks=1,
                   ambiguous_identity_groups=0)
        with self.assertRaises(ValueError):
            check_delta(delta,a,a)
        with self.assertRaises(ValueError):
            check_delta(None,a,a)
        delta.update(changed_offsets=0,max_abs_ticks=0,sum_abs_ticks=0)
        check_delta(delta,a,a)

    def test_memory_evidence_scope_and_measurement(self):
        p=dict(exit_code=0,timeout=False,wall_seconds=1.,peak_rss_kib=100,
               peak_memory_metric="windows-peak-working-set",peak_memory_final_read=False)
        self.assertFalse(process_ok(p,"windows"))
        with self.assertRaises(ValueError):
            process_ok(p,"linux")
        p["wall_seconds"]=float("nan")
        with self.assertRaises(ValueError):
            process_ok(p,"windows")


if __name__=="__main__":
    unittest.main()
