import unittest
from learning_startup_probe import initial_document_probe

class StartupProbeTests(unittest.TestCase):
    def setUp(self):
        self.events = []
    def timeout(self):
        raise ValueError("owned window message timed out: 0x8152")
    def test_transient_read_retries_once_then_requires_ready(self):
        self.assertFalse(initial_document_probe(self.timeout, lambda: True, self.events))
        self.assertFalse(initial_document_probe(lambda: False, lambda: True, self.events))
        self.assertTrue(initial_document_probe(lambda: True, lambda: True, self.events))
        self.assertEqual(len(self.events), 1)
    def test_second_timeout_is_refused(self):
        initial_document_probe(self.timeout, lambda: True, self.events)
        with self.assertRaises(ValueError):
            initial_document_probe(self.timeout, lambda: True, self.events)
        self.assertEqual(len(self.events), 2)
    def test_lost_owner_is_refused(self):
        with self.assertRaises(ValueError):
            initial_document_probe(self.timeout, lambda: False, self.events)
    def test_actions_and_other_errors_are_not_retried(self):
        def other():
            raise ValueError("owned window message timed out: 0x100")
        with self.assertRaises(ValueError):
            initial_document_probe(other, lambda: True, self.events)
        self.assertEqual(self.events, [])
    def test_normal_read_does_not_manufacture_evidence(self):
        self.assertTrue(initial_document_probe(lambda: True, lambda: True, self.events))
        self.assertEqual(self.events, [])

if __name__ == "__main__":
    unittest.main()
