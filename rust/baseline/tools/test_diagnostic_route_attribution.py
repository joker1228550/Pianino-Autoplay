import copy
import unittest
from diagnostic_route_attribution import PHASES, COUNT, check_phases, summarize


def fixture():
    rows=[]
    for i in range(1,COUNT+1):
        for j,phase in enumerate(PHASES):
            handles=200+(i//10)+(2 if j==3 else 0)
            rows.append(dict(cycle=i,phase=phase,pid=123,owner=456,
                panel=0 if j<2 else 1000+i,owner_enabled=j not in (2,3),
                panel_exists=j in (2,3),elapsed_ms=i*1000+j*10,
                private_bytes=1000000,working_set_bytes=2000000,handles=handles,
                gdi=47,user_objects=14,cpu_100ns=i*1000+j*100,
                providers=dict(created=5,dropped=0,disconnected=0,disconnect_failed=0,
                               registry=5,retired=0,last_error=0),
                handle_types=dict(status="observed",count=handles,by_type={"18":handles})))
    keys=("private_bytes","working_set_bytes","handles","gdi","user_objects")
    resources=dict(warmup_cycles=3,baseline={k:rows[3*6+5][k] for k in keys},
                   final={k:rows[48*6+5][k] for k in keys},private_growth=0.,
                   private_growth_within_10_percent=True,handle_medians_not_increased=False,
                   measured_process_cpu_seconds=49000/10000000)
    return rows,resources


class RouteControls(unittest.TestCase):
    def test_actual_growth_is_not_accepted(self):
        rows,resources=fixture()
        result=summarize(check_phases(rows,123,456),resources)
        self.assertFalse(result["strict_screen_passed"])
        self.assertFalse(result["root_cause_proven"])
        self.assertFalse(result["full_T34_accepted"])
        self.assertEqual(result["phase_handle_changes"][2]["median"],2)
        self.assertEqual(result["phase_handle_changes"][3]["median"],-2)

    def test_wrong_owner_phase_or_modal_refused(self):
        rows,_=fixture()
        for change in (lambda x:x.pop(), lambda x:x[-1].update(pid=124),
                       lambda x:x[-1].update(phase="opened"),
                       lambda x:x[-1].update(panel_exists=True),
                       lambda x:x[-1].update(owner_enabled=False),
                       lambda x:x[-1].update(cpu_100ns=0)):
            mutated=copy.deepcopy(rows)
            change(mutated)
            with self.assertRaises(ValueError):
                check_phases(mutated,123,456)


if __name__=="__main__":
    unittest.main()
