"""Portable refusal controls, not a substitute for native window evidence."""
import ast
from pathlib import Path
import unittest

from diagnostic_owned_windows import MAX_CANDIDATES, MAX_OWNED, OwnedWindows, Refused


def row(pid=77, tid=8, name="Pianino.Neon", visible=False, parent=0, owner=0):
    return dict(pid=pid, tid=tid, class_name=name, visible=visible,
                parent_hwnd=parent, owner_hwnd=owner)


class FakeWindows:
    def __init__(self):
        self.process = 77
        self.rows = {10: row(visible=True), 11: row(parent=10), 12: row(parent=90),
                     20: row(name="Owned.Message"), 21: row(parent=20),
                     90: row(pid=88, name="FOREIGN"), 91: row(pid=88, name="FOREIGN.MSG")}
        self.roots = [10, 90]
        self.children = {10: [11], 90: [12], 20: [21]}
        self.messages = [20, 91]
        self.metadata_reads, self.identity_reads = [], {}
        self.on_identity, self.on_metadata = None, None

    def process_id(self, handle):
        assert handle == 500
        return self.process

    def identity(self, hwnd):
        self.identity_reads[hwnd] = self.identity_reads.get(hwnd, 0) + 1
        if self.on_identity:
            self.on_identity(hwnd, self.identity_reads[hwnd])
        r = self.rows.get(hwnd)
        return (r["tid"], r["pid"]) if r else (0, 0)

    def exists(self, hwnd):
        return hwnd in self.rows

    def metadata(self, hwnd):
        self.metadata_reads.append(hwnd)
        if self.on_metadata:
            self.on_metadata(hwnd)
        return {k: v for k, v in self.rows[hwnd].items() if k not in ("pid", "tid")}

    def top_windows(self, visit):
        for hwnd in self.roots:
            visit(hwnd)

    def child_windows(self, hwnd, visit):
        for child in self.children.get(hwnd, []):
            visit(child)

    def next_message_window(self, after):
        index = self.messages.index(after) + 1 if after else 0
        return self.messages[index] if index < len(self.messages) else 0


class OwnedWindowTests(unittest.TestCase):
    def sample(self, api, clock=lambda: 1):
        return OwnedWindows(api, 500, 77, 10, clock=clock).sample()

    def refused(self, result, reason):
        self.assertEqual((result["status"], result["reason"], result["windows"]),
                         ("refused", reason, []))

    def test_filters_before_metadata_including_hidden_message_and_foreign_parent_child(self):
        api = FakeWindows()
        result = self.sample(api)
        self.assertEqual(result["status"], "observed")
        self.assertEqual([r["hwnd"] for r in result["windows"]], [10, 11, 12, 20, 21])
        self.assertTrue(all(r["pid"] == 77 for r in result["windows"]))
        self.assertNotIn(90, api.metadata_reads)
        self.assertNotIn(91, api.metadata_reads)
        self.assertFalse(next(r for r in result["windows"] if r["hwnd"] == 20)["visible"])

    def test_wrong_retained_process_refuses_before_window_reads(self):
        api = FakeWindows()
        api.process = 78
        self.refused(self.sample(api), "stale-process")
        self.assertEqual(api.metadata_reads, [])

    def test_owner_thread_change_between_snapshots_is_refused(self):
        api = FakeWindows()
        observer = OwnedWindows(api, 500, 77, 10, clock=lambda: 1)
        self.assertEqual(observer.sample()["status"], "observed")
        api.rows[10]["tid"] += 1
        self.refused(observer.sample(), "stale-owner")

    def test_pid_change_during_metadata_cannot_become_owned_evidence(self):
        api = FakeWindows()
        api.on_metadata = lambda h: api.rows[h].update(pid=88) if h == 11 else None
        self.refused(self.sample(api), "changed-window")

    def test_destroyed_window_discards_all_partial_rows(self):
        api = FakeWindows()
        api.on_identity = lambda h, n: api.rows.pop(h, None) if h == 11 and n == 2 else None
        self.refused(self.sample(api), "changed-window")

    def test_revalidation_rejects_changed_class_or_relation(self):
        for field, value in (("class_name", "Replacement"), ("parent_hwnd", 99), ("visible", True)):
            with self.subTest(field=field):
                api = FakeWindows()
                def change(h, n):
                    if h == 11 and n == 3:
                        api.rows[h][field] = value
                api.on_identity = change
                self.refused(self.sample(api), "changed-window")

    def test_candidate_count_and_owned_count_are_distinct_bounds(self):
        api = FakeWindows()
        api.roots = [10] + list(range(100, 100 + MAX_CANDIDATES))
        api.rows.update({h: row(pid=88) for h in api.roots[1:]})
        result = self.sample(api)
        self.refused(result, "candidate-bound")
        self.assertEqual(result["enumerated_candidates"], MAX_CANDIDATES + 1)
        api = FakeWindows()
        api.roots = [10] + list(range(100, 100 + MAX_OWNED))
        api.rows.update({h: row() for h in api.roots[1:]})
        self.refused(self.sample(api), "window-bound")

    def test_repeated_message_enumeration_is_bounded_refusal(self):
        api = FakeWindows()
        api.next_message_window = lambda after: 20
        self.refused(self.sample(api), "enumeration-repeated")

    def test_capture_time_and_truncated_class_refuse(self):
        ticks = iter(range(0, 2_000_000_000, 100_000_000))
        self.refused(self.sample(FakeWindows(), clock=lambda: next(ticks)), "time-bound")
        api = FakeWindows()
        def truncated(_):
            raise Refused("class-truncated")
        api.on_metadata = truncated
        self.refused(self.sample(api), "class-truncated")

    def test_native_adapter_has_only_the_reviewed_read_only_api_surface(self):
        tree = ast.parse(Path(__file__).with_name("diagnostic_owned_windows.py").read_text())
        calls = {n.args[1].value for n in ast.walk(tree) if isinstance(n, ast.Call)
                 and isinstance(n.func, ast.Name) and n.func.id == "api"}
        self.assertEqual(calls, {"EnumWindows", "EnumChildWindows", "FindWindowExW",
            "GetWindowThreadProcessId", "GetClassNameW", "IsWindowVisible", "GetAncestor",
            "GetWindow", "IsWindow", "GetProcessId"})


if __name__ == "__main__":
    unittest.main()
