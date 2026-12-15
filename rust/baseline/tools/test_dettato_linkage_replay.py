import unittest

from dettato_linkage_probe import parse
from dettato_linkage_replay import analyze, replay, boundary


def recording(other=False):
    rows = []
    for n in range(260, 7, -1):
        j = 6 if n == 8 and other else n - 1
        rows.extend([f"NN260 {n} 0 {j} follow 0.03 0.1 0.2 {261-n} 1",
                     f"NN260 {n} {j} 0 merge 0.03 0.1 0.2 1 {261-n}"])
    for i in (0, 2, 4):
        size = 254 if i == 0 else 1
        rows.extend([f"NN260 {7-i} {i} {i+1} follow 0.3 0.1 0.2 {size} 1",
                     f"NN260 {7-i} {i+1} {i} cut 0.3 0.1 0.2 1 {size}"])
    return dict(commit="control", platform="windows" if other else "linux",
                trace=parse("\n".join(rows), "control"))


class Replay(unittest.TestCase):
    def test_first_irreversible_difference_uses_sets(self):
        a = recording()
        b = recording(True)
        result = analyze(a, b)
        self.assertEqual(result["boundary"]["transferred_rows"], 253)
        self.assertEqual(result["pairs_disagree"], 506)
        self.assertEqual(result["common_groups"], 5)
        for key in ("linux", "windows"):
            self.assertEqual(result[key]["first_incompatible_merge_zero_based"], 252)
            self.assertEqual(result[key]["group_sizes"], [1] * 6 + [254])
        with self.assertRaises(ValueError):
            analyze(a, a)

    def test_neighbour_difference_does_not_prove_a_transfer(self):
        x, y = [], []
        ga, _, _ = replay(recording(), states=x)
        gb, _, _ = replay(recording(True), states=y)
        result = {key: {"decision_zero_based": 505} for key in ("linux", "windows")}
        with self.assertRaises(ValueError):
            boundary(x, y, ga, ga, result)
        with self.assertRaises(ValueError):
            boundary(x, y, ga, gb, dict(result, windows={"decision_zero_based": 503}))
        with self.assertRaises(ValueError):
            boundary(x, x, ga, gb, result)

    def test_reject_inconsistent_chain(self):
        for key, value in [("active", 0), ("edge", "0"*64), ("sizes", [2, 1]),
                           ("cutoff_delta", -0.18), ("runner_up_gap", -1),
                           ("action", "follow"), ("distance", float("inf"))]:
            doc = recording()
            doc["trace"][1][key] = value
            with self.assertRaises(ValueError):
                replay(doc)
        doc = recording()
        doc["trace"].pop()
        with self.assertRaises(ValueError):
            replay(doc)
