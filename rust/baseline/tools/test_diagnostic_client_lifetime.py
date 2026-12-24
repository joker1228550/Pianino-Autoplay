import copy
import unittest
from diagnostic_slot_cohorts import SlotCohorts
from diagnostic_client_lifetime import TARGETS, validate_tail


class LifetimeTests(unittest.TestCase):
    def test_real_boundary_contract(self):
        tracker = SlotCohorts()
        entries = [(4, 1, 1, 0)]
        hist = dict(status="observed", count=1, by_type={"1": 1})
        initial = dict(cycle=50, phase="settled", pid=42)
        report = dict(arm="full-uia", process=dict(pid=42, hwnd=43),
                      uia=dict(client_startup=dict(pid=44), client_exit=0),
                      phases=[dict(**initial, handle_types=hist, elapsed_ms=1, cpu_100ns=1)])
        cohorts = [dict(**initial, counts=tracker.observe(entries))]
        rows = []
        for target in (None, *TARGETS):
            rows.append(dict(cycle=51, phase="before-quit" if target is None else f"after-{target}ms",
                             pid=42, owner=43, client_pid=44, client_exit=None if target is None else 0,
                             target_ms=target, after_ms=target, elapsed_ms=2 if target is None else 2+target,
                             handle_types=hist, counts=tracker.observe(entries), private_bytes=1,
                             working_set_bytes=1, handles=1, gdi=1, user_objects=1, cpu_100ns=1))
        self.assertTrue(validate_tail(report, cohorts, rows))
        for key, value in (("client_exit", None), ("after_ms", 1), ("pid", 99), ("handles", -1)):
            bad = copy.deepcopy(rows)
            bad[-1][key] = value
            with self.assertRaises(ValueError):
                validate_tail(report, cohorts, bad)
        bad = copy.deepcopy(rows)
        bad[-1]["counts"]["1"]["entered"] = 1
        with self.assertRaises(ValueError):
            validate_tail(report, cohorts, bad)
        with self.assertRaises(ValueError):
            validate_tail(report, cohorts, rows[:-1])


if __name__ == "__main__":
    unittest.main()
