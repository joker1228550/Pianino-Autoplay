import unittest
from unittest.mock import patch

import portable_soak_receipt as p


def rows(count=5760):
    return [dict(private_bytes=1_000_000,working_set_bytes=1_200_000,handles=200,gdi=60,user_objects=12,
                 cpu_100ns=i*100,cycle=i+1,elapsed_ms=i*5000+900,action_ms=900,run_id=i+1,
                 stopped=True,hud_cancelled=True,pid=123) for i in range(count)]


class EightHourSoakReceiptTests(unittest.TestCase):
    def test_nominal_software_cycle_coverage_and_observations(self):
        samples=rows()
        self.assertTrue(p.inspect_samples(samples,123,p.EIGHT_HOUR_SECONDS)["private_growth_within_10_percent"])
        report=p.hour_diagnostics(samples)
        self.assertEqual(480,len(report["per_minute"]))
        self.assertFalse(report["physical_latency_measured"])

    def test_refuses_short_broken_or_replaced_run_even_with_final_timestamp(self):
        def huge_gap(samples):
            for i in range(1234,1244):
                samples[i]["elapsed_ms"]+=20000-(i-1234)*2000
        for change in (lambda s:s.__delitem__(slice(720,-1)),
                       lambda s:s[4000].update(pid=321),huge_gap,
                       lambda s:s[4000].update(action_ms=7000),
                       lambda s:s[4000].update(run_id=s[3999]["run_id"])):
            with self.subTest(change=change):
                samples=rows()
                change(samples)
                with self.assertRaises((ValueError,AssertionError)):
                    p.inspect_samples(samples,123,p.EIGHT_HOUR_SECONDS)

    def test_candidate_identity_is_explicit_and_exact(self):
        self.assertEqual(p.binding(False,True,"a"*40,"b"*64),("a"*40,"b"*64,28800))
        self.assertEqual(p.binding(True,False,None,None),(p.HOUR_SOURCE,p.HOUR_SHA,p.HOUR_SECONDS))
        for args in ((True,True,"a"*40,"b"*64),(False,True,None,"b"*64),
                     (False,True,"a"*39,"b"*64),(False,True,"a"*40,"x"*64),
                     (False,False,"a"*40,"b"*64)):
            with self.subTest(args=args),self.assertRaises((ValueError,AssertionError)):
                p.binding(*args)
        # Wrong archive identity stops before any report content is used.
        with patch.object(p,"portable_input") as load,patch.object(p,"read_file") as read:
            load.return_value.sha256="c"*64
            with self.assertRaises((ValueError,AssertionError)):
                p.verify("archive","evidence",eight_hours=True,source_commit="a"*40,portable_sha256="b"*64)
            read.assert_not_called()


if __name__=="__main__":
    unittest.main()
