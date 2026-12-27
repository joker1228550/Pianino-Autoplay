"""Exercise the actual phase observer with owned-boundary stand-ins, not Windows."""
import copy
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import diagnostic_handle_probe as probe
from portable_journal_handles_receipt import OWNER_METRICS


class PhaseProbeControls(unittest.TestCase):
    def fixture(self):
        owner = SimpleNamespace(handle=object(), types=None, observation_count=0,
            process=SimpleNamespace(pid=101), hwnd=202, owned=Mock(),
            metric=Mock(side_effect=AssertionError("passive route queried the owner")))
        counters = dict(private_bytes=1000000, working_set_bytes=2000000, handles=10,
                        gdi=3, user_objects=2, cpu_100ns=100)
        resources = SimpleNamespace(sample=Mock(side_effect=[copy.deepcopy(counters) for _ in range(4)]))
        types = SimpleNamespace(sample=Mock(return_value=dict(status="observed", count=10, by_type={"18": 10})))
        return owner, resources, types

    def test_passive_observer_reuses_the_borrowed_handle_without_any_owner_metric_call(self):
        owner, resources, types = self.fixture()
        with patch.object(probe, "OwnedHandleTypes", return_value=types) as factory, \
                patch.object(probe.time, "monotonic", side_effect=[7.0, 7.01, 7.02, 7.03]):
            first = probe.observe_phase(owner, 1, "before-start", 7.0, resources, trace_owner=False)
            owner.observation_count = 1
            second = probe.observe_phase(owner, 1, "playing", 7.0, resources, trace_owner=False)
            factory.assert_called_once_with(owner.handle)
        owner.metric.assert_not_called()
        self.assertIs(owner.types, types)
        self.assertEqual(owner.owned.call_count, 4)
        self.assertEqual(types.sample.call_count, 2)
        self.assertEqual(resources.sample.call_count, 4)
        fields = {"cycle", "phase", "pid", "hwnd", "started_ms", "finished_ms", "before", "after", "handle_types"}
        self.assertEqual(set(first), fields)
        self.assertEqual(set(second), fields)
        self.assertEqual(first["handle_types"], dict(status="observed", count=10, by_type={"18": 10}))
        self.assertEqual((first["started_ms"], second["finished_ms"]), (0, 30))

    def test_full_owner_observer_still_collects_both_complete_owner_boundaries(self):
        owner, resources, types = self.fixture()
        owner.metric.side_effect = lambda key:key
        with patch.object(probe, "OwnedHandleTypes", return_value=types), \
                patch.object(probe.time, "monotonic", return_value=7.0):
            value = probe.observe_phase(owner, 1, "before-start", 7.0, resources, trace_owner=True)
        self.assertEqual([call.args[0] for call in owner.metric.call_args_list], list(OWNER_METRICS.values()) * 2)
        self.assertEqual(value["owner_before"], OWNER_METRICS)
        self.assertEqual(value["owner_after"], OWNER_METRICS)

    def test_missing_query_is_explicit_unavailability_without_zero_counts_or_private_error_text(self):
        owner, resources, _ = self.fixture()
        with patch.object(probe, "OwnedHandleTypes", side_effect=OSError("private path must not escape")), \
                patch.object(probe.time, "monotonic", return_value=7.0):
            value = probe.observe_phase(owner, 1, "before-start", 7.0, resources, trace_owner=False)
        self.assertEqual(value["handle_types"], dict(status="unavailable", error_type="OSError"))
        self.assertNotIn("owner_before", value)
        owner.metric.assert_not_called()

    def test_wrong_phase_or_exceeded_bound_does_not_query_types_or_owner(self):
        for count, phase in ((0, "stopped"), (105, "before-start")):
            owner, resources, types = self.fixture()
            owner.observation_count = count
            with patch.object(probe, "OwnedHandleTypes", return_value=types) as factory:
                with self.assertRaises(ValueError):
                    probe.observe_phase(owner, 1, phase, 7.0, resources, trace_owner=False)
            factory.assert_not_called()
            resources.sample.assert_not_called()
            owner.metric.assert_not_called()


if __name__ == "__main__":
    unittest.main()
