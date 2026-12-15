import copy
import struct
import unittest

from dettato_cross_platform import compare_frontends, midi_fingerprints, validate_frontend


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


class CrossPlatformTests(unittest.TestCase):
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
