import unittest

from dettato_routes import checked, compare, validate


def context():
    part = dict(count=2, sha="a"*64)
    return dict(windows=[dict(start=0, end=5, prob="b"*64, embedding="c"*64,
                              partition=part.copy())],
                stages=[part.copy() for _ in range(4)],
                groups=[dict(size=3, sha="d"*64, gm=42, argmax=42, note=40, head=42),
                        dict(size=2, sha="e"*64, gm=40, argmax=40, note=40, head=40)],
                rendered=5, gm42=3, duplicates=0)


def diff(a, b, lineage="f"*64):
    batch = dict(segment=1, phase="grouper_input", count=5, lineage="f"*64,
                 onsets="1"*64, offsets="2"*64, confidence="3"*64)
    return compare(a, b, batch, dict(batch, lineage=lineage))


class TestRoutes(unittest.TestCase):
    def test_permutation_and_floating_change_are_not_label_changes(self):
        b = context()
        b["groups"].reverse()
        b["windows"][0]["prob"] = "4"*64
        row = diff(context(), b)
        self.assertIsNone(row["first_observed_structural_difference"])
        self.assertEqual(row["first_changed_window_zero_based"]["prob"], 0)

    def test_equal_membership_label_switch(self):
        b = context()
        b["groups"][0]["gm"] = 40
        b["gm42"] = 0
        row = diff(context(), b)
        self.assertEqual(row["first_observed_structural_difference"], "instrument_selection")
        self.assertEqual(row["unchanged_group_switches_size_linux_windows"], [[3, 42, 40]])
        self.assertIsNone(diff(context(), b, "1"*64)["unchanged_group_switches_size_linux_windows"])

    def test_transient_split_and_reconvergence(self):
        b = context()
        b["stages"][1]["sha"] = "9"*64
        self.assertEqual(diff(context(), b)["changed_partitions"], ["global_merge"])
        b["windows"][0]["partition"]["sha"] = "9"*64
        self.assertEqual(diff(context(), b)["first_observed_structural_difference"],
                         "window_partition_or_geometry")

    def test_conflicting_partition_is_rejected(self):
        b = context()
        b["groups"][1]["sha"] = "0"*64
        with self.assertRaises(ValueError):
            diff(context(), b)

    def test_counts_coverage_identifiers_and_scope_fail_closed(self):
        for mutate in (lambda r: r.update(gm42=4), lambda r: r.update(duplicates=True),
                       lambda r: r["windows"][0].update(start=1),
                       lambda r: r["groups"][1].update(sha="d"*64),
                       lambda r: r["groups"][0].update(gm=False),
                       lambda r: r.update(note_ids=[]), lambda r: r.update(promoted=True)):
            row = context()
            mutate(row)
            with self.assertRaises(ValueError):
                validate(row, 5)

    def test_source_and_context_binding(self):
        tick = dict(commit="c"*40, platform="linux", results=[
            dict(case="fixture", result=dict(trace=[{}, {}, dict(count=5)]))])
        report = dict(commit=tick["commit"], platform="linux", cases={"fixture": [context()]})
        checked(report, tick)
        for change in (dict(commit="b"*40), dict(platform="windows"), dict(cases={"fixture": []})):
            with self.assertRaises(ValueError):
                checked(dict(report, **change), tick)
