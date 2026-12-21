import unittest
import p09_focused_readback as p


SUCCESS="test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 10 filtered out; finished in 0.10s"


def cpu_log():
    rows=[]
    for i in range(3):
        for legacy in ((True,False) if i%2==0 else (False,True)):
            rows.append(f"P09_CPU_TRIAL trial={i} legacy={str(legacy).lower()} wall_us=4010000 thread_cpu_ns=0 cycles={100+i if legacy else 4+i} polls={777 if legacy else 37}")
    rows[0]="test win::fixture::measured_paused_preview_polling ... "+rows[0]
    return "\n".join(rows+["P09_CPU_RESULT baseline_cpu_ns=0 optimized_cpu_ns=0 baseline_cycles=101 optimized_cycles=5 baseline_polls=777 optimized_polls=37 trials=3 scope=paused_control_only","ok",SUCCESS])


def codec_log(ogg):
    if ogg:
        prefix,field,count,opens,first,base,scope,name=("P09_OGG_PLAN","rebuild",5,4,True,"fresh_ns","reopen_first_block","measured_ogg_plan_reuse")
    else:
        prefix,field,count,opens,first,base,scope,name=("P09_PREVIEW_REUSE","reuse",3,2,False,"full_ns","verified_prepare_first_block","measured_verified_native_preview_reuse")
    rows=[]
    for i in range(count):
        for arm in ((first,not first) if i%2==0 else (not first,first)):
            rows.append(f"{prefix}_TRIAL trial={i} {field}={str(arm).lower()} elapsed_ns={100+i if arm==first else 10+i} opens={opens}")
    rows[0]=f"test audio::tests::{name} ... "+rows[0]
    rows.append(f"{prefix}_RESULT {base}={100+count//2} cached_ns={10+count//2} trials={count} opens={opens} pcm_exact=true scope={scope}")
    return "\n".join(rows+["ok",SUCCESS])


class P09ReadbackTests(unittest.TestCase):
    def test_cpu_medians_and_unresolved_cpu_time(self):
        result=p.cpu(cpu_log())
        self.assertEqual(result["cycle_reduction"]["before"],101)
        self.assertEqual(result["cycle_reduction"]["after"],5)
        self.assertEqual(result["poll_reduction"]["after"],37)
        self.assertTrue(result["every_pair_cycles_improved"])
        self.assertTrue(result["cpu_time_resolution_insufficient"])
        self.assertIsNone(result["cpu_time_reduction"])

    def test_cpu_refuses_changed_order_counts_and_summary(self):
        original=cpu_log()
        for bad in (original.replace("baseline_cycles=101","baseline_cycles=100"),
                    original.replace("trial=1 legacy=false","trial=0 legacy=false"),
                    original.replace("wall_us=4010000","wall_us=3999999"),
                    original.replace("scope=paused_control_only","scope=whole_application"),
                    original.replace(SUCCESS,"test result: FAILED.")):
            with self.assertRaises(ValueError):
                p.cpu(bad)

    def test_both_codec_populations(self):
        for ogg in (False,True):
            result=p.codec(codec_log(ogg),ogg)
            self.assertEqual(result["summary"]["trials"],5 if ogg else 3)
            self.assertTrue(result["pcm_equality_assertion_passed"])
            self.assertFalse(result["raw_pcm_retained"])
            self.assertTrue(result["every_pair_improved"])

    def test_codec_refuses_pcm_failure_and_changed_population(self):
        for ogg in (False,True):
            good=codec_log(ogg)
            for bad in (good.replace("pcm_exact=true","pcm_exact=false"),
                        good.replace("opens=4" if ogg else "opens=2","opens=1",1),
                        good.replace("cached_ns=12" if ogg else "cached_ns=11","cached_ns=100"),
                        good+"\n"+good):
                with self.assertRaises(ValueError):
                    p.codec(bad,ogg)


if __name__=="__main__":
    unittest.main()
