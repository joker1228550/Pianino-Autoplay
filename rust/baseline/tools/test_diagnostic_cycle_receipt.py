import copy
import unittest

from diagnostic_cycle_receipt import screen_summary, histogram_delta, diagnose_growth, flush_work_summary, wake_work_summary


def fixture():
    rows=[]
    for i in range(50):
        handles=200 if i<25 else 203
        rows.append(dict(private_bytes=1000000,working_set_bytes=2000000,
            handles=handles,gdi=47,user_objects=14,cpu_100ns=i*100,
            handle_types=dict(status="observed",count=handles,by_type={"18":handles}),
            providers=dict(created=i*3+5,dropped=i*3,registry=5,retired=0,disconnect_failed=0)))
    keys=("private_bytes","working_set_bytes","handles","gdi","user_objects")
    resources=dict(warmup_cycles=3,baseline={k:rows[3][k] for k in keys},
        final={k:rows[-1][k] for k in keys},private_growth=0.,
        private_growth_within_10_percent=True,handle_medians_not_increased=False,
        measured_process_cpu_seconds=4900/10000000)
    return rows,resources


class FailedReceiptTests(unittest.TestCase):
    def test_owned_wake_accounting_is_bounded_and_never_accepts_lost_work(self):
        evidence = dict(before=dict(posted=4, coalesced=2, consumed=3, failed=0, outstanding=1),
                        after=dict(posted=104, coalesced=500, consumed=104, failed=0, outstanding=0))
        row = wake_work_summary(evidence)
        self.assertEqual(row["delta"]["posted"], 100)
        self.assertEqual(row["delta"]["consumed"], 101)
        self.assertTrue(row["coalescing_observed"])
        for key, value in (("outstanding", 2), ("posted", 105), ("failed", 1),
                           ("coalesced", 1), ("consumed", True)):
            bad = copy.deepcopy(evidence)
            bad["after"][key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                wake_work_summary(bad)

    def test_native_idle_flush_counters_and_negative_controls(self):
        before=dict(idle=30, deferred=2, wake_only=1, batch=10, listener=8)
        after=dict(idle=330, deferred=4, wake_only=10, batch=80, listener=62)
        evidence=dict(before=before, after=after)
        result=flush_work_summary(evidence)
        self.assertEqual(result["delta"],dict(idle=300, deferred=2, wake_only=9,
                                             batch=70, listener=54))
        self.assertTrue(result["resource_gate_unchanged"])
        for key,value in (("idle",30),("batch",9),("listener",81),
                          ("listener",8),("deferred",-1),("wake_only",True)):
            bad=copy.deepcopy(evidence); bad["after"][key]=value
            with self.subTest(key=key,value=value),self.assertRaises(ValueError):
                flush_work_summary(bad)
        with self.assertRaises(ValueError):
            flush_work_summary({"before":before})

    def test_completed_failed_resource_screen_is_not_pass(self):
        rows,expected=fixture()
        got,passed=screen_summary(rows,expected)
        self.assertEqual(got,expected)
        self.assertFalse(passed)
        result=diagnose_growth(rows,dict(before_final_exit=rows[3],after_final_exit=rows[-1]))
        self.assertEqual(result["settled_handle_type_delta"],{"18":3})
        self.assertEqual(result["changed_cycle_pairs"],1)
        self.assertEqual(result["largest_handle_increase"],3)
        self.assertEqual(result["live_providers_at_last"],5)
        self.assertFalse(result["root_cause_proven"])

    def test_forged_counter_or_status_fails(self):
        rows,expected=fixture()
        for key,value in (("handle_medians_not_increased",True),("private_growth",.01),
                          ("measured_process_cpu_seconds",1),("warmup_cycles",4)):
            bad=copy.deepcopy(expected); bad[key]=value
            with self.subTest(key=key),self.assertRaises(ValueError):
                screen_summary(rows,bad)
        with self.assertRaises(ValueError):
            screen_summary(rows[:8],expected)

    def test_unavailable_histogram_does_not_fabricate_type(self):
        rows,_=fixture()
        other=copy.deepcopy(rows[-1])
        other["handle_types"]={"status":"bounded-refusal"}
        self.assertIsNone(histogram_delta(rows[0],other))


if __name__=="__main__":
    unittest.main()
