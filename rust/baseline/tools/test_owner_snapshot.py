"""Bounded read-only retries never turn malformed native evidence into PASS."""
from copy import deepcopy
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

from studio_owner_workflow_window import Proof


def snapshot():
    def node(name, serial, root=False):
        return dict(automation_id=name, runtime_id=[42, 123, serial], process_id=123,
                    name=name, control_type=50033 if root else 50020,
                    enabled=True, focusable=False, focused=False, offscreen=False,
                    control=True, content=True, bounds=[28, 51, 880, 520],
                    bounds_empty=False, patterns=[], parent="" if root else "pianino.studio")
    return dict(process_id=123, focused="", nodes=[node("pianino.studio", 1, True),
                node("game.preparing", 2)])


UNAVAILABLE = dict(ok=False, error="System.Windows.Automation.ElementNotAvailableException",
                   hresult=-2147220991)


def proof(responses):
    value = Proof.__new__(Proof)
    value.process = SimpleNamespace(pid=123)
    value.client = SimpleNamespace(call=Mock(side_effect=responses))
    return value


class OwnerSnapshot(unittest.TestCase):
    @patch("studio_owner_workflow_window.time.sleep")
    def test_retired_fragment_retries_only_snapshot_and_keeps_the_final_tree_strict(self, sleep):
        current = snapshot()
        value = proof([UNAVAILABLE, dict(ok=True, result=current)])
        self.assertEqual(value.read("scene transition")["game.preparing"], current["nodes"][1])
        self.assertEqual(value.client.call.call_count, 2)
        for call in value.client.call.call_args_list:
            self.assertEqual(call.args, ("scene transition", "snapshot"))
            self.assertEqual(call.kwargs, dict(allow_error=True))
        sleep.assert_called_once_with(.15)

    @patch("studio_owner_workflow_window.time.sleep")
    def test_repeated_unavailability_has_a_three_read_limit(self, sleep):
        value = proof([UNAVAILABLE] * 4)
        with self.assertRaisesRegex(AssertionError, "after three read-only snapshots"):
            value.read("scene transition")
        self.assertEqual(value.client.call.call_count, 3)
        self.assertEqual(sleep.call_count, 2)

    def test_successful_but_malformed_snapshots_fail_without_retry(self):
        for mutate, reason in (
            (lambda row: row.update(parent=""), "UIA orphan node"),
            (lambda row: row.update(process_id=456), "owned process"),
            (lambda row: row.update(runtime_id=[42, 123, 1]), "identity duplicated"),
        ):
            with self.subTest(reason=reason):
                current = deepcopy(snapshot())
                mutate(current["nodes"][1])
                value = proof([dict(ok=True, result=current), dict(ok=True, result=snapshot())])
                with self.assertRaisesRegex(ValueError, reason):
                    value.read("invalid tree")
                self.assertEqual(value.client.call.call_count, 1)

    def test_unrelated_errors_are_not_retried(self):
        for response in (
            dict(UNAVAILABLE, hresult=-1),
            dict(UNAVAILABLE, error="System.InvalidOperationException"),
        ):
            value = proof([response, dict(ok=True, result=snapshot())])
            with self.assertRaisesRegex(ValueError, "UIA failed read"):
                value.read("failed read")
            self.assertEqual(value.client.call.call_count, 1)

    def test_actions_are_never_replayed_after_retirement(self):
        value = proof([RuntimeError("retired action"), dict(ok=True)])
        with self.assertRaisesRegex(RuntimeError, "retired action"):
            value.invoke("game.back")
        value.client.call.assert_called_once_with("game.back", "invoke", id="game.back")


if __name__ == "__main__":
    unittest.main()
