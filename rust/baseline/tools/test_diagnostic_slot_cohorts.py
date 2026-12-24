import copy
import unittest
from diagnostic_slot_cohorts import SlotCohorts, validate_rows


class CohortTests(unittest.TestCase):
    def test_retention_reuse_and_bounds(self):
        t = SlotCohorts()
        phases, sidecar = [], []
        for i in range(1, 9):
            entries = [(4, 1, 1, 0), (8, 2, 1 if i == 1 else 2, 0)]
            if i >= 2:
                entries.append((12, 2, 1, 0))
            counts = t.observe(entries)
            row = dict(cycle=i, phase="settled", pid=42)
            sidecar.append(dict(**row, counts=counts))
            phases.append(dict(**row, handle_types=dict(status="observed",
                by_type={"1": 1, "2": 1 if i == 1 else 2})))
        self.assertTrue(validate_rows(sidecar, phases))
        self.assertEqual(sidecar[1]["counts"]["2"]["departed"], 1)
        self.assertEqual(sidecar[-1]["counts"]["2"]["new_age_ge6"], 2)
        self.assertEqual(sidecar[-1]["counts"]["1"]["initial_continuous"], 1)
        bad = copy.deepcopy(sidecar)
        bad[-1]["counts"]["2"]["retained"] += 1
        with self.assertRaises(ValueError):
            validate_rows(bad, phases)
        with self.assertRaises(ValueError):
            validate_rows(sidecar[:-1], phases)
        with self.assertRaises(ValueError):
            t.observe([(4, 1, 1, 0), (4, 2, 1, 0)])

    def test_disappearance_and_reappearance_is_not_continuity(self):
        t = SlotCohorts()
        t.observe([(4, 1, 1, 0), (8, 2, 0, 0)])
        second = t.observe([(4, 1, 1, 0)])
        self.assertEqual(second["2"]["present"], 0)
        third = t.observe([(4, 1, 1, 0), (8, 2, 0, 0)])
        self.assertEqual(third["2"]["initial_present"], 1)
        self.assertEqual(third["2"]["initial_continuous"], 0)


if __name__ == "__main__":
    unittest.main()
