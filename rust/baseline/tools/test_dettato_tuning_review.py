import copy
import math
import struct
import unittest

from dettato_tuning_review import CASES, compare, checked, historical
from dettato_numeric_review import KEYS


def receipt():
    rows=[]
    for name,rate,frames,hz,active in CASES:
        cents=1200*math.log2(hz/440) if active else 0.
        strength=.99 if active else 0.
        shift=-cents if active else 0.
        ratio=2**(shift/1200)
        mono=round(frames*16000/rate)
        t=dict(tuning_bits=[struct.pack(">d",x).hex() for x in (cents,strength,shift,ratio)],
               retuned_frames=round(mono*(16000/ratio)/16000),
               retuned_pcm="b"*64 if active else "a"*64)
        rows.append(dict(id=name,rate=rate,frames=frames,frequency=hz,active=active,
            source_pcm="a"*64,mono_pcm="a"*64,mono_frames=mono,native=t,
            portable=copy.deepcopy(t),cents_delta=0.,strength_delta=0.,pcm_max_abs=0.))
    return dict(schema="pianino-dettato-tuning-study-v1",cases=rows,
                plan=dict(trials=7,build_median_ns=10,fresh_median_ns=100,cached_median_ns=90,exact=True),
                repeatable=True,native_resampler=True,inference=False,promoted=False,release_accepted=False)


class TuningReviewTests(unittest.TestCase):
    def test_exact_does_not_promote(self):
        a=receipt()
        r=compare(a,a)
        self.assertTrue(r["portable_all_exact"])
        self.assertFalse(r["historical_midi_verified"])
        self.assertFalse(r["release_accepted"])

    def test_source_identity_and_retune_divergence(self):
        a=receipt()
        b=copy.deepcopy(a)
        b["cases"][0]["portable"]["retuned_pcm"]="c"*64
        self.assertFalse(compare(a,b)["portable_all_exact"])
        b["cases"][0]["source_pcm"]=b["cases"][0]["mono_pcm"]="d"*64
        with self.assertRaises(ValueError):
            compare(a,b)

    def test_inactive_retune_invalid_clock_and_delta(self):
        for index,key,value in ((2,"retuned_pcm","c"*64),(0,"retuned_frames",1)):
            a=receipt()
            a["cases"][index]["portable"][key]=value
            with self.assertRaises(ValueError):
                checked(a)
        a=receipt()
        a["cases"][0]["cents_delta"]=.00001
        with self.assertRaises(ValueError):
            checked(a)

    def test_historical_numeric_gate_not_relaxed(self):
        a=dict(schema="pianino-dettato-numeric-components-v2",components={k:"a"*64 for k in KEYS},
            scope="generated-fixed-input-test-only",inference=False,promoted=False,release_accepted=False)
        b=copy.deepcopy(a)
        b["components"]["tuning_result"]="b"*64
        self.assertEqual(historical(a,b),["tuning_result"])


if __name__=="__main__":
    unittest.main()
