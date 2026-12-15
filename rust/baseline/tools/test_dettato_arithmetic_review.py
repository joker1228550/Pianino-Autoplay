import copy
import hashlib
import unittest

from dettato_arithmetic_review import (LOG_CASES, LOG_POLICIES, PLAN_KEYS, STAGES,
    checked_log, compare_logs, checked_boundaries, compare_boundaries)
from test_dettato_tuning_review import receipt as tuning_receipt


def log_receipt():
    def row(n):
        r=dict(values=n,native="a"*64)
        r.update({k:dict(sha256="a"*64,changed=0,max_ulp=0) for k in LOG_POLICIES})
        return r
    cases=[]
    for rate,frames,mono in LOG_CASES:
        windows=[dict(row(9*800*288),start=start,padded_pcm="b"*64,power="c"*64)
                 for start in range(0,mono+64000,32000)]
        cases.append(dict(rate=rate,frames=frames,mono_frames=mono,source="d"*64,
                          mono="d"*64,windows=windows))
    return dict(schema="pianino-dettato-log-compat-v1",primitive=dict(row(131072),input="e"*64),
                cases=cases,inference=False,promoted=False,release_accepted=False)


def tuning_boundaries():
    study=tuning_receipt()
    cases=[]
    for s in study["cases"][:2]:
        row=dict(rate=s["rate"],frames=s["frames"],frequency=s["frequency"],
                 source=s["source_pcm"],mono=s["mono_pcm"],fixed_ratio_pcm="a"*64)
        for p in ("native","portable"):
            stages={k:"b"*64 for k in STAGES}
            stages["result"]=hashlib.sha256(b"".join(
                bytes.fromhex(v)[::-1] for v in s[p]["tuning_bits"])).hexdigest()
            row[p]=stages
        cases.append(row)
    return dict(schema="pianino-dettato-tuning-boundaries-v1",
        plans={p:{k:"a"*64 for k in PLAN_KEYS} for p in ("native","portable")},
        cases=cases,replay_exact=True,repeatable=True,inference=False,promoted=False,
        release_accepted=False),study


class ArithmeticReviewTests(unittest.TestCase):
    def test_linux_compatible_candidates_distinct_from_accuracy(self):
        a=log_receipt()
        b=copy.deepcopy(a)
        for r in [b["primitive"]]+[w for c in b["cases"] for w in c["windows"]]:
            r["native"]="f"*64
            for p in LOG_POLICIES:
                r[p].update(changed=1,max_ulp=1)
        r=compare_logs(a,b)
        self.assertEqual(r["candidates_matching_linux_native_and_cross_os"],["split","fused"])
        self.assertFalse(r["historical_midi_verified"])
        b["cases"][0]["windows"][0]["power"]="0"*64
        self.assertEqual(compare_logs(a,b)["candidates_matching_linux_native_and_cross_os"],[])

    def test_wrong_log_geometry_or_claim_refused(self):
        a=log_receipt()
        for field,value in (("changed",1),("max_ulp",1),("sha256","b"*64)):
            b=copy.deepcopy(a)
            b["primitive"]["split"][field]=value
            with self.assertRaises(ValueError):
                checked_log(b)
        b=copy.deepcopy(a)
        b["cases"][0]["windows"][0]["start"]=1
        with self.assertRaises(ValueError):
            checked_log(b)

    def test_tuning_first_boundaries_separate_from_fixed_ratio(self):
        a,s=tuning_boundaries()
        b=copy.deepcopy(a)
        b["plans"]["portable"]["tap_fractions"]="f"*64
        b["cases"][0]["portable"]["salience"]="e"*64
        r=compare_boundaries(a,b,s,s)
        self.assertEqual(r["plans"]["portable"]["interpolation"]["first_different"],"tap_fractions")
        self.assertEqual(r["cases"][0]["policies"]["portable"]["first_different"],"salience")
        self.assertTrue(r["cases"][0]["fixed_ratio_pcm_exact"])
        self.assertFalse(r["root_cause_proven"])

    def test_replay_must_bind_actual_estimate(self):
        a,s=tuning_boundaries()
        a["cases"][0]["portable"]["result"]="f"*64
        with self.assertRaises(ValueError):
            checked_boundaries(a,s)


if __name__=="__main__":
    unittest.main()
