import unittest
import portable_soak_receipt as p


def samples():
    return [dict(private_bytes=1000000,working_set_bytes=1200000,handles=200,gdi=60,user_objects=12,
                 cpu_100ns=i*100,cycle=i+1,elapsed_ms=i*5000+900,action_ms=900,run_id=i+1,
                 stopped=True,hud_cancelled=True,pid=123) for i in range(120)]


class SoakReceiptTests(unittest.TestCase):
    def test_settled_comparison(self):
        r=p.inspect_samples(samples(),123,600)
        self.assertTrue(r["private_growth_within_10_percent"])
        self.assertTrue(r["handle_medians_not_increased"])

    def test_resource_growth_is_not_pass(self):
        rows=samples()
        for r in rows[-3:]:
            r["private_bytes"]=1200000
            r["handles"]=201
        result=p.inspect_samples(rows,123,600)
        self.assertFalse(result["private_growth_within_10_percent"])
        self.assertFalse(result["handle_medians_not_increased"])

    def test_missing_owner_generation_and_duration(self):
        for mutation in (lambda r:r.__delitem__(slice(-3,None)),lambda r:r[-1].update(pid=4),
                         lambda r:r[-1].update(run_id=r[-2]["run_id"]),
                         lambda r:r[-1].update(elapsed_ms=100)):
            rows=samples()
            mutation(rows)
            with self.assertRaises((ValueError,AssertionError)):
                p.inspect_samples(rows,123,600)


if __name__=="__main__":
    unittest.main()
