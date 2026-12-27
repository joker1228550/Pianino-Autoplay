"""Fault-injected snapshot controls; these are not native Windows evidence."""
from copy import deepcopy
import unittest
from unittest.mock import patch

import catalog_source_export as exporter


STALE = dict(ok=False, error="System.Windows.Automation.ElementNotAvailableException",
             hresult=-2147220991)


def snapshot():
    nodes = []
    for index, identity in enumerate(("pianino.studio", "export.test")):
        nodes.append(dict(automation_id=identity, process_id=7, runtime_id=[42, index + 1],
            native_window_handle=17 if index == 0 else 0, name=identity,
            control_type=50033 if index == 0 else 50000, patterns=[] if index == 0 else [10000],
            enabled=True, focusable=True, focused=False, offscreen=False, control=True,
            content=True, bounds_empty=False, bounds=[20, 20, 880, 520],
            parent="" if index == 0 else "pianino.studio"))
    return dict(ok=True, result=dict(process_id=7, focused="", nodes=nodes))


class SnapshotControl(unittest.TestCase):
    def setUp(self):
        self.evidence = dict(commands=[], observations=[])
        self.replies = []
        self.pending = []
        self.pause = patch.object(exporter.time, "sleep")
        self.pause.start()
        self.addCleanup(self.pause.stop)

    def call(self, label, op, **args):
        self.assertEqual(op, "snapshot")
        self.assertEqual(args, dict(allow_error=True))
        response = self.pending.pop(0)
        self.evidence["commands"].append(dict(label=label, request=dict(op=op)))
        self.replies.append(deepcopy(response))
        return response

    def observe(self, check=lambda nodes: None):
        return exporter.observe_snapshot(self.call, self.evidence, 7, 17, "reviewed", check)

    def test_retired_read_is_retained_and_only_fresh_read_becomes_observation(self):
        self.pending = [deepcopy(STALE), snapshot()]
        nodes = self.observe()
        self.assertIn("export.test", nodes)
        self.assertEqual(self.replies[0], STALE)
        self.assertEqual([row["label"] for row in self.evidence["commands"]], ["reviewed-0", "reviewed-1"])
        self.assertEqual(self.evidence["observations"], [dict(step="reviewed", command=2)])

    def test_persistent_retirement_exhausts_original_read_budget_without_observation(self):
        self.pending = [deepcopy(STALE) for _ in range(41)]
        with self.assertRaisesRegex(ValueError, "did not settle: reviewed"):
            self.observe()
        self.assertEqual(len(self.evidence["commands"]), 40)
        self.assertEqual(len(self.pending), 1)
        self.assertEqual(self.evidence["observations"], [])

    def test_other_failure_or_a_partial_result_fails_on_first_read(self):
        for change in (dict(error="System.InvalidOperationException"), dict(hresult=-2147024891),
                       dict(ok=None), dict(result={}), dict(hresult=None)):
            with self.subTest(change=change):
                self.evidence = dict(commands=[], observations=[])
                self.pending = [{**STALE, **change}, snapshot()]
                with self.assertRaisesRegex(ValueError, "non-transient reason"):
                    self.observe()
                self.assertEqual(len(self.evidence["commands"]), 1)
                self.assertEqual(self.evidence["observations"], [])

    def test_success_without_tree_is_not_retried(self):
        self.pending = [dict(ok=True, result=True), snapshot()]
        with self.assertRaisesRegex(ValueError, "snapshot result is missing"):
            self.observe()
        self.assertEqual(len(self.evidence["commands"]), 1)

    def test_successful_reply_from_another_process_is_not_retried(self):
        reply = snapshot()
        reply["result"]["process_id"] = 8
        self.pending = [reply, snapshot()]
        with self.assertRaisesRegex(ValueError, "tree process differs"):
            self.observe()
        self.assertEqual(len(self.evidence["commands"]), 1)

    def test_successful_reply_from_another_window_is_not_retried(self):
        reply = snapshot()
        reply["result"]["nodes"][0]["native_window_handle"] = 18
        self.pending = [reply, snapshot()]
        with self.assertRaisesRegex(ValueError, "actual owned Studio HWND"):
            self.observe()
        self.assertEqual(len(self.evidence["commands"]), 1)

    def test_pending_predicate_and_retired_reads_share_one_original_budget(self):
        self.pending = [deepcopy(STALE) if n % 2 == 0 else snapshot() for n in range(41)]
        with self.assertRaisesRegex(ValueError, "did not settle: reviewed"):
            self.observe(lambda nodes: exporter.require(False, "still preparing"))
        self.assertEqual(len(self.evidence["commands"]), 40)
        self.assertEqual(self.evidence["observations"], [])

    def test_caller_deadline_is_not_swallowed_or_retried(self):
        calls = []
        def expired(label, op, **args):
            calls.append(op)
            raise ValueError("catalog source export deadline")
        with self.assertRaisesRegex(ValueError, "deadline"):
            exporter.observe_snapshot(expired, self.evidence, 7, 17, "reviewed", lambda nodes: None)
        self.assertEqual(calls, ["snapshot"])
        self.assertEqual(self.evidence["observations"], [])


if __name__ == "__main__":
    unittest.main()
