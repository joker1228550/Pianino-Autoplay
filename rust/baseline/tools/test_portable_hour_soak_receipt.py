import unittest
import portable_soak_receipt as p


def samples():
    return [dict(private_bytes=1_000_000,working_set_bytes=1_200_000,handles=200,gdi=60,user_objects=12,
                 cpu_100ns=i*100,cycle=i+1,elapsed_ms=i*5000+900,action_ms=900,run_id=i+1,
                 stopped=True,hud_cancelled=True,pid=123) for i in range(720)]


class HourSoakReceiptTests(unittest.TestCase):
    def test_one_hour_same_state_and_diagnostics(self):
        rows=samples()
        stats=p.inspect_samples(rows,123,p.HOUR_SECONDS)
        self.assertTrue(stats["private_growth_within_10_percent"])
        self.assertTrue(stats["handle_medians_not_increased"])
        diag=p.hour_diagnostics(rows)
        self.assertEqual(diag["action_ms"],{str(k):900 for k in (50,95,99,100)})
        self.assertEqual(diag["cycle_start_gap_ms"]["100"],5000)
        self.assertEqual(len(diag["per_minute"]),60)
        self.assertFalse(diag["physical_latency_measured"])

    def test_gap_inside_hour_is_rejected_even_when_last_sample_matches(self):
        rows=samples()
        for r in rows[200:220]:
            r["elapsed_ms"]+=20000
        with self.assertRaises((ValueError,AssertionError)):
            p.inspect_samples(rows,123,p.HOUR_SECONDS)

    def test_monotonic_but_incomplete_coverage_is_rejected(self):
        rows=samples()
        # Monotonic start and elapsed values, but two distinct cycles span
        # a 20s interruption and the later gaps recover the clock.
        for i in range(200,210):
            rows[i]["elapsed_ms"]+=20000-(i-200)*2000
        with self.assertRaises((ValueError,AssertionError)):
            p.inspect_samples(rows,123,p.HOUR_SECONDS)

    def test_nonsequential_cycles_are_rejected(self):
        rows=samples()
        rows[200]["action_ms"]=6000
        with self.assertRaises((ValueError,AssertionError)):
            p.inspect_samples(rows,123,p.HOUR_SECONDS)

    def test_missing_duration_wrong_count_and_owner(self):
        for change in (lambda r:r.__delitem__(slice(0,5)),
                       lambda r:r[-1].update(pid=321),
                       lambda r:r[-1].update(elapsed_ms=3500000),
                       lambda r:r[-1].update(cpu_100ns=0)):
            rows=samples()
            change(rows)
            with self.assertRaises((ValueError,AssertionError)):
                p.inspect_samples(rows,123,p.HOUR_SECONDS)
        with self.assertRaises((ValueError,AssertionError)):
            p.inspect_samples(samples(),123,28800)

    def test_growth_is_not_accepted(self):
        rows=samples()
        for row in rows[-3:]:
            row["private_bytes"]=1_110_000
            row["handles"]=201
        stats=p.inspect_samples(rows,123,p.HOUR_SECONDS)
        self.assertFalse(stats["private_growth_within_10_percent"])
        self.assertFalse(stats["handle_medians_not_increased"])


if __name__=="__main__":
    unittest.main()
