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

    def test_pinned_identity_and_mutually_exclusive_profiles_required(self):
        for args in ((True,False,"a"*40,"b"*64,True),(False,True,"a"*40,"b"*64,True),
                     (False,False,None,"b"*64,True),(False,False,"a"*40,"b"*63,True)):
            with self.subTest(args=args),self.assertRaises((ValueError,AssertionError)):
                p.binding(*args)


if __name__=="__main__":
    unittest.main()
