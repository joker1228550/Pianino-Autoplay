"""Deferred provider transition controls, not a substitute for native T34."""
import unittest

from diagnostic_search import find_diagnostics


class DeferredSearch:
    def __init__(self, *, activate=True, destination=8):
        self.activate = activate
        self.destination = destination
        self.focused = False
        # A previous result may remain cached after leaving search. It
        # cannot authorize writing to the still-visible button provider.
        self.matches, self.selected = 1, 8
        self.pending = None
        self.polls = 0
        self.calls = []
        self.query_written_at = None

    def call(self, label, operation, **args):
        self.calls.append((label, operation, args))
        if operation == "invoke":
            self.pending = "activate"
        elif operation == "set-value":
            if not self.focused:
                raise ValueError("retired or non-editable search provider")
            self.query_written_at = self.polls
            self.matches, self.selected = 0, -1
            self.pending = "result"
        else:
            raise AssertionError("unexpected action")

    def metric(self, key):
        return {133: int(self.focused), 135: self.matches, 137: self.selected}[key]

    def wait(self, predicate, label):
        for _ in range(8):
            if predicate():
                return
            self.polls += 1
            if self.pending == "activate" and self.activate and self.polls >= 3:
                self.focused = True
                self.matches, self.selected = 0, -1
                self.pending = None
            elif self.pending == "result" and self.polls >= self.query_written_at + 2:
                self.matches, self.selected = 1, self.destination
                self.pending = None
        raise ValueError("bounded timeout: " + label)


class DiagnosticSearchTransition(unittest.TestCase):
    def test_first_and_reopened_search_wait_for_edit_before_one_value_write(self):
        for labels in ({}, dict(find_label="find_26", query_label="query_26")):
            with self.subTest(labels=labels):
                driver = DeferredSearch()
                find_diagnostics(driver.call, driver.wait, driver.metric, **labels)
                self.assertGreaterEqual(driver.query_written_at, 3)
                self.assertEqual(driver.calls, [
                    (labels.get("find_label", "search"), "invoke", dict(id="controls.find")),
                    (labels.get("query_label", "query"), "set-value",
                     dict(id="controls.find", text="диагностика отчёт")),
                ])
                self.assertEqual(driver.metric(137), 8)

    def test_cached_result_cannot_bypass_pending_invoke_or_retry_it(self):
        driver = DeferredSearch(activate=False)
        with self.assertRaisesRegex(ValueError, "ordinary search focused"):
            find_diagnostics(driver.call, driver.wait, driver.metric)
        self.assertEqual(len(driver.calls), 1)
        self.assertIsNone(driver.query_written_at)

    def test_different_setting_result_remains_a_bounded_failure(self):
        driver = DeferredSearch(destination=9)
        with self.assertRaisesRegex(ValueError, "unique diagnostics search result"):
            find_diagnostics(driver.call, driver.wait, driver.metric)
        self.assertEqual([operation for _, operation, _ in driver.calls], ["invoke", "set-value"])


if __name__ == "__main__":
    unittest.main()
