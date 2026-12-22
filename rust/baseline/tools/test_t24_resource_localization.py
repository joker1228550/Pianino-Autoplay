import copy
import unittest
from t24_resource_localization import PHASES, summarize_phases

def fixture():
    phases=[]; cycles=[]
    for i in range(1,13):
        start=(i-1)*5000
        for j,phase in enumerate(PHASES):
            handles=200+i+(2 if j==5 else 0)
            phases.append(dict(cycle=i,phase=phase,pid=123,elapsed_ms=start+10*j,
                private_bytes=1000000+i*100,working_set_bytes=1200000,handles=handles,
                gdi=40,user_objects=12,cpu_100ns=start*1000+j*100,
                handle_types=dict(status="observed",count=handles,by_type={"1":handles})))
        cycles.append(dict(cycle=i,pid=123,elapsed_ms=start+100,action_ms=100,
                           cpu_100ns=start*1000+1000))
    return phases,cycles

class LocalizationTests(unittest.TestCase):
    def test_transition_and_refusal_remain_diagnostic(self):
        p,c=fixture()
        result=summarize_phases(p,c,123)
        self.assertEqual(result["phase_observations"],84)
        self.assertEqual(result["transitions"][4]["counters"]["handles"]["median"],2)
        self.assertEqual(result["transitions"][5]["counters"]["handles"]["median"],-2)
        self.assertEqual(result["transitions"][6]["counters"]["handles"]["median"],1)
        self.assertFalse(result["root_cause_proven"])
        self.assertFalse(result["full_T24_accepted"])

    def test_optional_unavailable_histogram_keeps_actual_counter_delta(self):
        p,c=fixture()
        p[-1]["handle_types"]={"status":"bounded-refusal"}
        result=summarize_phases(p,c,123)
        self.assertEqual(result["transitions"][5]["handle_type_pairs_observed"],8)
        self.assertEqual(result["transitions"][5]["counters"]["handles"]["median"],-2)

    def test_partial_forged_or_mixed_measurements_are_refused(self):
        p,c=fixture()
        mutations=[
            lambda x:x.pop(),
            lambda x:x[-1].update(pid=4),
            lambda x:x[-1].update(cycle=11),
            lambda x:x[-1].update(phase="playing"),
            lambda x:x[-1].update(cpu_100ns=0),
            lambda x:x[-1].update(elapsed_ms=0),
            lambda x:x[-1].update(handle_types={"status":"observed","count":1,"by_type":{"1":2}}),
            lambda x:x[-1].update(physical_acceptance=True),
        ]
        for mutate in mutations:
            bad=copy.deepcopy(p)
            mutate(bad)
            with self.assertRaises(ValueError):
                summarize_phases(bad,c,123)

if __name__=="__main__":
    unittest.main()
