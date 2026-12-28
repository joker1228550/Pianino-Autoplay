#!/usr/bin/env python3
"""Exercise the real native proof's queued-Invoke destination wait.

The clock and owned window are a deterministic transport double. These
controls verify the harness only; they do not claim native Windows input.
"""
import math
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import desktop_settings_window
import rehearsal_take_window


class Clock:
    def __init__(self):
        self.now = 0.0

    def monotonic(self):
        return self.now

    def sleep(self, seconds):
        self.now += seconds


class QueuedWindow(rehearsal_take_window.Proof):
    def __init__(self, clock, dispatch_after=.075, invoke_latency=0):
        self.clock = clock
        self.dispatch_after = dispatch_after
        self.invoke_latency = invoke_latency
        self.dispatch_at = None
        self.stopped_at = None
        self.verified = True
        self.invocations = []
        self.process = SimpleNamespace(poll=lambda: None)
        self.evidence = {"count_in_checks": []}

    def rehearsal_metric(self, key):
        now = self.clock.monotonic()
        stopped = self.stopped_at is not None and now >= self.stopped_at
        started = self.dispatch_at is not None and now >= self.dispatch_at
        recording = started and now >= self.dispatch_at + 3
        values = {60: 1 if stopped else 3 if recording else 2,
                  63: int(self.verified),
                  75: math.ceil(self.dispatch_at + 3 - now)
                      if started and not stopped and not recording else 0}
        return values[key]

    def invoke(self, name, step=None):
        self.invocations.append((name, step))
        if self.dispatch_after is not None:
            self.dispatch_at = self.clock.monotonic() + self.dispatch_after
        self.clock.sleep(self.invoke_latency)


class CountInAcknowledgement(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.enterContext(patch.object(rehearsal_take_window, "time", self.clock))
        self.enterContext(patch.object(desktop_settings_window, "time", self.clock))

    def test_queued_invoke_is_not_a_count_in_acknowledgement(self):
        old = QueuedWindow(self.clock)
        old.invoke("rehearsal.record", "old immediate assertion")
        # Reproduce the original native failure without waiting or another
        # command: Invoke succeeded while its posted action is still pending.
        self.assertEqual(old.rehearsal_metric(75), 0)
        proof = QueuedWindow(self.clock)
        observed = proof.begin_count_in("cancellation")
        receipt = proof.evidence["count_in_checks"][0]
        self.assertTrue(receipt["acknowledged"])
        self.assertEqual([entry["count"] for entry in receipt["reads"]], [0, 0, 0, 3])
        self.assertEqual(proof.invocations, [("rehearsal.record", "cancellation")])
        self.assertGreaterEqual(observed, proof.dispatch_at)

    def test_deadline_is_measured_after_the_actual_count_in_observation(self):
        proof = QueuedWindow(self.clock, dispatch_after=1.5)
        observed = proof.begin_count_in("delayed owner")
        self.assertGreater(observed + 3.25, proof.dispatch_at + 3)
        self.assertLess(3.25, proof.dispatch_at + 3)
        self.assertEqual(len(proof.invocations), 1)

    def test_missing_dispatch_times_out_without_reinvoking_record(self):
        proof = QueuedWindow(self.clock, dispatch_after=None)
        with self.assertRaisesRegex(AssertionError, "actual count-in acknowledgement"):
            proof.begin_count_in("never dispatched")
        self.assertEqual(len(proof.invocations), 1)
        self.assertFalse(proof.evidence["count_in_checks"][0]["acknowledged"])
        self.assertGreaterEqual(self.clock.monotonic(), 3)
        self.assertLess(self.clock.monotonic(), 3.03)

    def test_already_recording_cannot_replace_count_in_observation(self):
        proof = QueuedWindow(self.clock, dispatch_after=0, invoke_latency=3.1)
        with self.assertRaisesRegex(ValueError, "without an observed count-in"):
            proof.begin_count_in("late return")
        self.assertFalse(proof.evidence["count_in_checks"][0]["acknowledged"])

    def test_stopped_owner_cannot_pass_as_an_unstarted_count_in(self):
        proof = QueuedWindow(self.clock, dispatch_after=1)
        proof.stopped_at = .05
        with self.assertRaisesRegex(ValueError, "without an observed count-in"):
            proof.begin_count_in("interrupted owner")
        self.assertEqual(len(proof.invocations), 1)

    def test_verified_note_is_required_before_any_action(self):
        proof = QueuedWindow(self.clock)
        proof.verified = False
        with self.assertRaisesRegex(ValueError, "verified idle monitor"):
            proof.begin_count_in("unverified")
        self.assertEqual(proof.invocations, [])

    def test_existing_count_in_cannot_be_mistaken_for_the_requested_one(self):
        proof = QueuedWindow(self.clock)
        proof.dispatch_at = 0
        with self.assertRaisesRegex(ValueError, "verified idle monitor"):
            proof.begin_count_in("already active")
        self.assertEqual(proof.invocations, [])

    def test_a_real_remaining_count_in_is_accepted_after_a_slow_invoke(self):
        proof = QueuedWindow(self.clock, dispatch_after=0, invoke_latency=1.25)
        observed = proof.begin_count_in("remaining count-in")
        self.assertEqual(observed, 1.25)
        self.assertEqual(proof.evidence["count_in_checks"][0]["reads"][0]["count"], 2)


if __name__ == "__main__":
    unittest.main()
