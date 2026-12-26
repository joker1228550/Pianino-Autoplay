"""Regression controls for the current-bundle client's posted UIA actions."""
import unittest
import copy
from pathlib import Path

from current_bundle_window import Proof
from current_bundle_receipt import transition_barriers_contract


class _ReachedHistoricalSnapshot(Exception):
    pass


class DeferredStockSelection(Proof):
    """One real protocol property: Invoke returns before the STA consumes it."""
    def __init__(self):
        self.revision = 0
        self.opened = False
        self.pending = None
        self.invoked = []
        self.evidence = dict(commands=[], observations=[], transition_barriers=[])

    def launch(self, work):
        pass

    def metric(self, key):
        return {850: int(self.opened), 852: 0, 857: self.revision}[key]

    def invoke(self, label, identity):
        self.invoked.append((label, identity))
        self.evidence["commands"].append(dict(label=label))
        if identity == "home.import":
            self.pending = "open"
        elif identity == "import.stock":
            self.pending = "stock"
        else:
            raise AssertionError("Unexpected mutation")

    def wait(self, check, label, timeout=10, expected=None):
        if not check():
            if self.pending not in ("open", "stock"):
                raise AssertionError("Wait did not depend on the posted action")
            if self.pending == "open":
                self.opened = True
            self.pending = None
            self.revision += 1
        if not check():
            raise AssertionError("Action was consumed but the barrier did not settle")

    def observe(self, step):
        if step == "home":
            return
        if step != "historical_default":
            raise AssertionError("Unexpected snapshot")
        if self.pending is not None:
            raise AssertionError("UIA enumeration raced the pending stock-tab replacement")
        raise _ReachedHistoricalSnapshot()


class PostedSelectionBarrierTests(unittest.TestCase):
    def test_stock_tab_is_consumed_before_enumerating_its_replacement(self):
        proof = DeferredStockSelection()
        with self.assertRaises(_ReachedHistoricalSnapshot):
            proof.run(Path("unused"))
        self.assertEqual(proof.revision, 2)
        self.assertEqual(proof.evidence["opening_barrier"], dict(before=0, after=1, command=1))
        self.assertEqual(proof.invoked, [
            ("open_import", "home.import"), ("choose_stock", "import.stock")])

    def test_revision_timeout_does_not_retry_invoke_or_read_the_replaced_tree(self):
        proof = DeferredStockSelection()
        original = proof.wait
        def timeout(check, label, timeout=10, expected=None):
            if proof.pending == "stock" and not check():
                raise TimeoutError(label)
            original(check, label, timeout, expected)
        proof.wait = timeout
        with self.assertRaisesRegex(TimeoutError, "import revision after choose_stock"):
            proof.run(Path("unused"))
        self.assertEqual(proof.invoked.count(("choose_stock", "import.stock")), 1)

    def test_unexpected_second_mutation_is_refused_before_snapshot(self):
        proof = DeferredStockSelection()
        original = proof.wait
        def doubled(check, label, timeout=10, expected=None):
            pending = proof.pending == "stock"
            original(check, label, timeout, expected)
            if pending:
                proof.revision += 1
        proof.wait = doubled
        with self.assertRaisesRegex(ValueError, "unexpected selection transition"):
            proof.run(Path("unused"))


class TransitionReceiptTests(unittest.TestCase):
    def test_observed_revisions_and_command_order_are_required(self):
        rows = [dict(action="choose_stock", before=1, after=2, command=5),
                dict(action="choose_historical", before=7, after=8, command=24)]
        stages = dict(home=dict(command=2, values={"857": 0}),
                      historical_default=dict(command=5, values={"857": 2}),
                      cancelled=dict(command=21, values={"857": 7}),
                      historical_reset=dict(command=24, values={"857": 8}))
        labels = dict(open_import=3, choose_stock=4, choose_current=6, choose_historical=23, choose_current_again=25)
        opening = dict(before=0, after=1, command=3)
        transition_barriers_contract(rows, stages, labels, opening)
        mutations = [lambda x: x.pop(), lambda x: x.reverse(),
                     lambda x: x[0].update(before=False),
                     lambda x: x[0].update(after=3),
                     lambda x: x[0].update(command=4),
                     lambda x: x[1].update(before=6, after=7),
                     lambda x: x[1].update(command=25)]
        for mutate in mutations:
            invalid = copy.deepcopy(rows)
            mutate(invalid)
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                transition_barriers_contract(invalid, stages, labels, opening)
        for invalid in (None, {**opening, "after": 0}, {**opening, "command": 4},
                        {**opening, "before": False}, {**opening, "after": 2}):
            with self.subTest(opening=invalid), self.assertRaises(ValueError):
                transition_barriers_contract(rows, stages, labels, invalid)


if __name__ == "__main__":
    unittest.main()
