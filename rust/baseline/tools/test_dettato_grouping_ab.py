import copy
import unittest
from dettato_grouping_ab import validate_pair


class GroupingPairTests(unittest.TestCase):
    def fixture(self):
        a = dict(receipt={"notes": 5}, segments=[{"segment_info": 1}],
                 stitch=[{"notes": 5}], midi_sha256="a"*64, worker_cap=4,
                 grouping=[dict(grouping_stage=k, rows=5, candidate=False)
                           for k in ("linkage", "overlap")])
        b = copy.deepcopy(a)
        for row in b["grouping"]:
            row["candidate"] = True
        return a, b

    def test_equal_actual_route(self):
        a, b = self.fixture()
        validate_pair(a, b)

    def test_mutations_fail(self):
        for key, value in (("receipt", {}), ("segments", []), ("stitch", []),
                           ("midi_sha256", "b"*64), ("worker_cap", 2), ("grouping", [])):
            a, b = self.fixture()
            b[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                validate_pair(a, b)

    def test_wrong_route_and_changed_scope_fail(self):
        for mutation in (lambda b: b["grouping"][0].update(candidate=False),
                         lambda b: b["grouping"][1].update(rows=7)):
            a, b = self.fixture()
            mutation(b)
            with self.assertRaises(ValueError):
                validate_pair(a, b)


if __name__ == "__main__":
    unittest.main()
