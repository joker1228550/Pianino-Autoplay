import copy
import unittest
from diagnostic_call_boundaries import validate, SITES, FIELDS, OBSERVATIONS


class BoundaryControls(unittest.TestCase):
    def test_exact_counts_refuse_missing_nested_and_foreign_observations(self):
        phases, rows = [], []
        for i, (cycle, phase) in enumerate(OBSERVATIONS, 1):
            identity = dict(cycle=cycle, phase=phase, pid=42)
            phases.append(identity)
            values = {s: dict.fromkeys(FIELDS, 0) for s in SITES}
            values["return_raw"].update(calls=2*i, observed=i, nested=i,
                                        increases=i, added=3*i)
            rows.append(dict(**identity, values=values))
        self.assertEqual(validate(rows, phases, 42)["return_raw"]["added"], 72)
        for key, value in (("calls", 99), ("nested", 0), ("added", 0),
                           ("observed", True), ("increases", 99)):
            bad = copy.deepcopy(rows)
            bad[-1]["values"]["return_raw"][key] = value
            with self.assertRaises(ValueError):
                validate(bad, phases, 42)
        bad = copy.deepcopy(rows)
        bad[-1]["pid"] = 43
        with self.assertRaises(ValueError):
            validate(bad, phases, 42)
        with self.assertRaises(ValueError):
            validate(rows[:-1], phases, 42)
