import copy
import unittest
from diagnostic_api_counts import METRICS, validate


class ApiCounterTests(unittest.TestCase):
    def test_identity_monotonicity_and_actual_calls(self):
        phases = [dict(cycle=1, phase="before", pid=7), dict(cycle=1, phase="settled", pid=7)]
        rows = [dict(**p, counters=dict.fromkeys(METRICS, 0)) for p in phases]
        rows[1]["counters"].update(listener_probe=2, listener_yes=1, raise_property=3,
                                   raise_failures=1, return_calls=2, host_calls=2)
        self.assertTrue(validate(phases, rows))
        for key, value in (("listener_yes", 3), ("raise_failures", 4),
                           ("host_failures", 3), ("return_calls", -1)):
            bad = copy.deepcopy(rows)
            bad[1]["counters"][key] = value
            with self.assertRaises(ValueError):
                validate(phases, bad)
        bad = copy.deepcopy(rows)
        bad[1]["pid"] = 9
        with self.assertRaises(ValueError):
            validate(phases, bad)
        bad = copy.deepcopy(rows)
        bad[0]["counters"]["return_calls"] = 3
        with self.assertRaises(ValueError):
            validate(phases, bad)


if __name__ == "__main__":
    unittest.main()
