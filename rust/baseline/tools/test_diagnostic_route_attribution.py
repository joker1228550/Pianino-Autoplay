import copy
import unittest
from diagnostic_route_attribution import (PHASES, COUNT, check_phases, summarize,
    KNOWN_TYPES, calibrated_types, named_delta, route_plan, ISOLATION_ARMS, CHILD_ARMS)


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
    def test_isolation_arms_keep_native_modal_and_distinguish_bind_search_invoke(self):
        self.assertEqual(len(ISOLATION_ARMS), 6)
        self.assertFalse(route_plan("native")["client"])
        bind = route_plan("bind-native")
        self.assertTrue(bind["client"] and bind["rebind"])
        self.assertFalse(bind["search"] or bind["invoke"] or bind["child"])
        search = route_plan("search-uia")
        self.assertTrue(search["search"])
        self.assertFalse(search["invoke"])
        invoke = route_plan("invoke-uia")
        self.assertTrue(invoke["invoke"])
        self.assertFalse(invoke["search"])
        reuse = route_plan("main-uia-reuse")
        self.assertTrue(reuse["search"] and reuse["invoke"])
        self.assertFalse(reuse["rebind"])
        self.assertTrue(route_plan("main-uia")["rebind"])
        self.assertTrue(route_plan("full-uia")["child"])
        with self.assertRaises(ValueError):
            route_plan("unknown")

    def test_child_binding_and_child_invoke_are_independently_controlled(self):
        self.assertEqual(CHILD_ARMS, ("native", "main-uia", "child-bind-only", "full-uia"))
        main, bind, full = [route_plan(arm) for arm in CHILD_ARMS[1:]]
        for key in ("client", "home_uia", "rebind", "search", "invoke"):
            self.assertTrue(main[key] and bind[key] and full[key])
        self.assertEqual((main["child_bind"], main["child"]), (False, False))
        self.assertEqual((bind["child_bind"], bind["child"]), (True, False))
        self.assertEqual((full["child_bind"], full["child"]), (True, True))

    def test_known_objects_map_only_calibrated_types_and_refuse_ambiguous_inputs(self):
        proof = dict(status="observed", types={name: i+18 for i, name in enumerate(KNOWN_TYPES)})
        self.assertEqual(named_delta({"18": 7, "999": -2}, proof),
                         {"Event": 7, "unclassified-999": -2})
        self.assertIsNone(named_delta(None, proof))
        for change in (lambda p:p.update(status="unavailable"),
                       lambda p:p["types"].pop("Event"),
                       lambda p:p["types"].update(Event=p["types"]["Thread"]),
                       lambda p:p["types"].update(Event=0),
                       lambda p:p["types"].update(Event=True),
                       lambda p:p["types"].update(Unknown=999)):
            broken = copy.deepcopy(proof)
            change(broken)
            with self.assertRaises(ValueError):
                calibrated_types(broken)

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
