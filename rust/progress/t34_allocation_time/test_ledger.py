"""Lifecycle counterexamples, not resource-count acceptance substitutes."""
import unittest

import allocation_protocol as p
from ledger import Ledger
from test_protocol import NONCE, entry, raw_return, stack


def complete(ledger, operation=None, **returned):
    operation = operation or entry()
    live = p.parse_stack(stack(), NONCE, operation) if operation["api"] == "NtCreateEvent" else None
    ledger.begin(operation, live)
    observed = p.parse_return(raw_return(api=operation["api"], **returned), NONCE, operation)
    ledger.finish(observed)


def opened():
    ledger = Ledger(10, 123456789, 20)
    complete(ledger)
    return ledger


class LifetimeLedger(unittest.TestCase):
    def test_close_then_slot_reuse_has_distinct_generations(self):
        ledger = opened()
        complete(ledger, entry(api="NtClose", rcx=0x44), read=0, handle=0)
        complete(ledger)
        rows = ledger.complete()["generations"]
        self.assertEqual(rows[0]["handle"], rows[1]["handle"])
        self.assertNotEqual(rows[0]["generation"], rows[1]["generation"])
        self.assertEqual(rows[0]["closed_at"], 2)
        self.assertIsNone(rows[1]["closed_at"])

    def test_active_slot_reuse_stops_observer(self):
        ledger = opened()
        with self.assertRaisesRegex(ValueError, "without an observed close"):
            complete(ledger)
        self.assertIsNotNone(ledger.report()["failure"])
        with self.assertRaises(ValueError):
            ledger.complete()

    def test_duplicate_is_alias_of_exact_source_generation(self):
        ledger = opened()
        operation = entry(api="NtDuplicateObject", rcx=p.U64, rdx=0x44, r8=p.U64, r9=0x5000, flags=2)
        complete(ledger, operation, handle=0x48)
        rows = ledger.complete()["generations"]
        self.assertEqual(rows[1]["alias_of"], rows[0]["generation"])
        self.assertIsNone(rows[0]["closed_at"])

    def test_successful_close_source_closes_exact_generation(self):
        ledger = opened()
        operation = entry(api="NtDuplicateObject", rcx=p.U64, rdx=0x44, r8=p.U64, r9=0x5000, flags=3)
        complete(ledger, operation, handle=0x48)
        rows = ledger.complete()["generations"]
        self.assertEqual(rows[0]["close_reason"], "DUPLICATE_CLOSE_SOURCE")
        self.assertNotIn(0x44, ledger.active)
        self.assertIn(0x48, ledger.active)

    def test_failed_close_source_is_ambiguous_not_assumed_alive_or_closed(self):
        ledger = opened()
        operation = entry(api="NtDuplicateObject", rcx=p.U64, rdx=0x44, r8=p.U64, r9=0x5000, flags=3)
        with self.assertRaisesRegex(ValueError, "lifetime unproven"):
            complete(ledger, operation, status=0xc000009a, read=0, handle=0)
        self.assertIsNone(ledger.report()["generations"][0]["closed_at"])
        self.assertEqual(ledger.report()["events"][-1]["return"]["status"], 0xc000009a)

    def test_failed_close_preserves_active_generation(self):
        ledger = opened()
        complete(ledger, entry(api="NtClose", rcx=0x44), status=0xc0000008, read=0, handle=0)
        self.assertIn(0x44, ledger.active)
        self.assertIsNone(ledger.complete()["generations"][0]["closed_at"])

    def test_failed_create_never_makes_a_generation(self):
        ledger = Ledger(10, 123, 20)
        complete(ledger, status=0xc00000f2, read=0, handle=0)
        self.assertEqual(ledger.complete()["generations"], [])

    def test_other_process_duplicate_requires_more_identity_evidence(self):
        for source, target in [(123, p.U64), (p.U64, 123)]:
            ledger = opened()
            with self.subTest(source=source, target=target), self.assertRaisesRegex(ValueError, "process identity"):
                ledger.begin(entry(api="NtDuplicateObject", rcx=source, rdx=0x44, r8=target, r9=0x5000, flags=2))

    def test_null_target_close_source_cannot_read_an_unqualified_output_pointer(self):
        for output in (0, 0x5000):
            operation = entry(api="NtDuplicateObject", rcx=p.U64, rdx=0x44, r8=0, r9=output, flags=1)
            with self.subTest(output=output), self.assertRaisesRegex(ValueError, "process identity"):
                opened().begin(operation)
            with self.subTest(output=output), self.assertRaisesRegex(ValueError, "unqualified"):
                p.return_command(NONCE, operation)

    def test_other_thread_can_close_but_is_not_claimed_generation_bound(self):
        ledger = opened()
        operation = entry(api="NtClose", tid=21, rcx=0x44)
        complete(ledger, operation, tid=21, read=0, handle=0)
        self.assertFalse(ledger.complete()["other_thread_generations_proven"])

    def test_concurrent_invocations_fail_instead_of_overwriting_return_slot(self):
        ledger = opened()
        first = entry()
        ledger.begin(first, p.parse_stack(stack(), NONCE, first))
        with self.assertRaisesRegex(ValueError, "single hardware return slot"):
            ledger.begin(entry(api="NtClose", rcx=0x44))
        self.assertEqual(ledger.report()["pending_ordinal"], 2)
        self.assertEqual(len(ledger.report()["events"]), 2)

    def test_pending_invocation_prevents_completion(self):
        ledger = opened()
        operation = entry(api="NtClose", rcx=0x44)
        ledger.begin(operation)
        with self.assertRaises(ValueError):
            ledger.complete()

    def test_budget_exhaustion_is_retained_failure(self):
        ledger = Ledger(10, 123, 20)
        for _ in range(p.MAX_EVENTS):
            complete(ledger, status=0xc00000f2, read=0, handle=0)
        with self.assertRaisesRegex(ValueError, "budget"):
            complete(ledger)
        self.assertIsNotNone(ledger.report()["failure"])

    def test_capture_does_not_claim_object_owner_or_resource_acceptance(self):
        report = opened().complete()
        for key in ("kernel_object_identity_proven", "allocator_ownership_proven", "root_cause_proven", "strict_T34_accepted"):
            self.assertIs(report[key], False)


if __name__ == "__main__":
    unittest.main()
