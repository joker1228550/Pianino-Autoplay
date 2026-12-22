import hashlib
import unittest

import portable_soak_receipt as p
from test_portable_eight_hour_soak_receipt import rows


class HostedLongSoakTests(unittest.TestCase):
    def test_hosted_profile_is_5h50_not_rounded_to_six_hours(self):
        self.assertEqual(p.GITHUB_LONG_SECONDS,21000)
        self.assertEqual(p.binding(False,False,"a"*40,"b"*64,True),("a"*40,"b"*64,21000))
        stats=p.inspect_samples(rows(4200),123,p.GITHUB_LONG_SECONDS)
        self.assertTrue(stats["private_growth_within_10_percent"])

    def test_cutoff_and_discontinuous_runs_cannot_substitute(self):
        for mutation in (lambda s:s.__delitem__(slice(4197,None)),
                         lambda s:s[2600].update(pid=321),
                         lambda s:s[1650].update(elapsed_ms=s[1650]["elapsed_ms"]+17_000)):
            samples=rows(4200)
            mutation(samples)
            with self.subTest(mutation=mutation),self.assertRaises((ValueError,AssertionError)):
                p.inspect_samples(samples,123,p.GITHUB_LONG_SECONDS)

    def test_runtime_log_is_bound_and_complete(self):
        source="a"*40
        raw=b"PNDIAG01"+bytes.fromhex(source)+bytes((3,18,7,1,1))+bytes(8)
        raw+=hashlib.sha256(raw).digest()

        def event(index,kind,phase,lost=0):
            payload=index.to_bytes(8,"little")+bytes(8)+bytes((kind,phase))+bytes(16)+lost.to_bytes(4,"little")
            return payload+hashlib.sha256(payload).digest()

        start=event(1,1,0)
        middle=event(2,2,2)+event(3,2,3)+event(4,2,2)+event(5,2,4)
        finish=event(6,3,4)
        actual=raw+start+middle+finish
        self.assertEqual(p.inspect_runtime_journal(actual,source,1)["records"],6)
        for bad in (actual[:-1],raw+start+middle+event(6,6,4,1),
                    raw+start+event(2,2,2)+event(3,3,4),actual[:85]+b"X"+actual[86:]):
            with self.assertRaises((ValueError,AssertionError)):
                p.inspect_runtime_journal(bad,source,1)
        with self.assertRaises((ValueError,AssertionError)):
            p.inspect_runtime_journal(actual,"b"*40,1)

    def test_pinned_identity_and_mutually_exclusive_profiles_required(self):
        for args in ((True,False,"a"*40,"b"*64,True),(False,True,"a"*40,"b"*64,True),
                     (False,False,None,"b"*64,True),(False,False,"a"*40,"b"*63,True)):
            with self.subTest(args=args),self.assertRaises((ValueError,AssertionError)):
                p.binding(*args)


if __name__=="__main__":
    unittest.main()
