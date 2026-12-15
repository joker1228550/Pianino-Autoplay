import copy
import struct
import unittest

from dettato_cross_platform import (compare_frontends, midi_fingerprints, validate_frontend,
    review_hosts, REAL_CASE, REAL_SOURCE, SMOKE_SOURCE, SMOKE_MIDI)
from dettato_eval import EXACT_SWITCHES
from dettato_policy_audit import KNOWN


def bits(x):
    return struct.pack(">d",x).hex()


def proof():
    row = dict(core=[0,16000],context=[0,16000],source_pcm="a"*64,
               mono_pcm="a"*64,mono_frames=16000,tuning_bits=[bits(2.),bits(.5),bits(0.),bits(1.)],
               retuned_pcm="a"*64,retuned_frames=16000,lane_shape=[9,100,400],
               lane_log="b"*64,lane_power="c"*64,grouper_shape=[9,100,400],
               grouper_log="d"*64,grouper_power="e"*64)
    return dict(source_sha256="1"*64,proof=dict(schema="pianino-dettato-frontend-proof-v1",
                source_rate=16000,source_frames=16000,config="default-context",
                contexts=[row],inference=False,writes=False))


def clock():
    return dict(ppq=4800,tempo_us=500000,end_tick=9600,tracks=[dict(program=0)],
                notes=[dict(on=0.,off=.5,pitch=60,program=0,drum=False,velocity=70),
                       dict(on=.5,off=.9,pitch=64,program=0,drum=False,velocity=80)])


def host_report(windows=False):
    rows = []
    for name,source,expected in (("pitched-smoke",SMOKE_SOURCE,SMOKE_MIDI),
                                 (REAL_CASE,REAL_SOURCE,KNOWN[REAL_SOURCE][0])):
        midi = "f"*64 if windows and name == REAL_CASE else expected
        diagnostic = {field:convert("1") for field,convert in EXACT_SWITCHES.values()}
        diagnostic.update(kernel_mode="forced",
            segment_receipts=[dict(core=[0,16000],context=[0,16000],
                                   tuning_cents=2.00001 if windows else 2.)],
            stitch_receipt=dict(notes=2))
        base = dict(status=dict(status="completed",engine="dettato-native",notes=2),
                    midi_sha256=midi,historical_midi_exact=midi==expected,
                    diagnostics=diagnostic,trace_sha256=None if name == REAL_CASE else
                        ("a"*64 if windows else "b"*64))
        checks = dict(exact_status=True,exact_midi=True,exact_config=True,
                      exact_segments=True,exact_stitch=True,exact_trace=True,
                      historical_midi_exact=midi==expected)
        rows.append(dict(case=name,source_sha256=source,
            builds={"generic":base,"avx2-no-fma":copy.deepcopy(base)},
            comparison=dict(checks=checks,exact=all(checks.values()))))
    return dict(schema="pianino-dettato-host-build-comparison-v1",complete=True,
                promoted=False,production_dispatch_changed=False,release_accepted=False,
                builds={"generic":"1"*64,"avx2-no-fma":"2"*64},results=rows)


def source_proof():
    return dict(schema="pianino-dettato-musicnet-mirror-v1",
                source_proof=dict(local_pairs_verified=True,corpus_json_sha256="3"*64,
                    recordings=[dict(track="2628",windows=[dict(id=REAL_CASE,
                        first_frame=10718,last_frame=1249246,excerpt_sha256=REAL_SOURCE)])]))


class CrossPlatformTests(unittest.TestCase):
    def test_historical_drift_is_not_avx2_failure_or_release_pass(self):
        r = review_hosts(host_report(),host_report(True),source_proof(),source_proof())
        real = next(x for x in r["results"] if x["case"] == REAL_CASE)
        self.assertFalse(r["cross_platform_midi_exact"])
        self.assertTrue(real["windows_same_machine_midi_exact"])
        self.assertFalse(real["windows_historical_exact"])
        self.assertTrue(real["stitch_exact"])
        self.assertFalse(r["root_cause_proven"])
        self.assertFalse(r["release_accepted"])

    def test_refuse_wrong_source_and_inconsistent_host_checks(self):
        a,b,p = host_report(),host_report(True),source_proof()
        broken = copy.deepcopy(p)
        broken["source_proof"]["recordings"][0]["windows"][0]["excerpt_sha256"]="0"*64
        with self.assertRaises(ValueError):
            review_hosts(a,b,broken,broken)
        b["results"][1]["source_sha256"]=SMOKE_SOURCE
        with self.assertRaises(ValueError):
            review_hosts(a,b,p,p)
        b=host_report(True)
        b["results"][1]["comparison"]["checks"]["exact_segments"]=False
        with self.assertRaises(ValueError):
            review_hosts(a,b,p,p)

    def test_first_different_stage(self):
        a=proof(); b=copy.deepcopy(a)
        self.assertTrue(compare_frontends(a,b)["exact"])
        b["proof"]["contexts"][0]["tuning_bits"][0]=bits(2.000001)
        b["proof"]["contexts"][0]["lane_log"]="f"*64
        r=compare_frontends(a,b)
        self.assertFalse(r["exact"])
        self.assertEqual(r["contexts"][0]["first_different_stage"],"tuning")

    def test_refuse_unmatched_sources_and_invalid_context(self):
        a=proof(); b=copy.deepcopy(a); b["source_sha256"]="2"*64
        with self.assertRaises(ValueError):
            compare_frontends(a,b)
        b=copy.deepcopy(a); b["proof"]["contexts"][0]["context"]=[1,16000]
        with self.assertRaises(ValueError):
            compare_frontends(a,b)
        b=copy.deepcopy(a); b["proof"]["contexts"][0]["retuned_pcm"]="f"*64
        with self.assertRaises(ValueError):
            compare_frontends(a,b)

    def test_exact_midi_event_projection(self):
        a=clock(); b=copy.deepcopy(a)
        b["notes"][0]["velocity"]=71
        x,y=midi_fingerprints(a),midi_fingerprints(b)
        self.assertNotEqual(x["all_events"],y["all_events"])
        self.assertEqual(x["without"]["velocity"],y["without"]["velocity"])
        self.assertNotEqual(x["without"]["offset"],y["without"]["offset"])
        self.assertEqual(x["routing"],y["routing"])

    def test_multiset_and_tick_exactness(self):
        a=clock(); b=copy.deepcopy(a); b["notes"].reverse()
        self.assertEqual(midi_fingerprints(a),midi_fingerprints(b))
        b["notes"].append(copy.deepcopy(b["notes"][0]))
        self.assertNotEqual(midi_fingerprints(a)["all_events"],midi_fingerprints(b)["all_events"])
        b=clock(); b["notes"][0]["off"]=.500001
        with self.assertRaises(ValueError):
            midi_fingerprints(b)

    def test_inactive_retuning_and_nonfinite_receipt(self):
        p=proof()["proof"]
        p["contexts"][0]["tuning_bits"][0]=bits(float("nan"))
        with self.assertRaises(ValueError):
            validate_frontend(p,16000,16000,False)


if __name__ == "__main__":
    unittest.main()
