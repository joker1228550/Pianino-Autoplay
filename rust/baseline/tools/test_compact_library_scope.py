"""Portable checks for the narrow producer's cleanup, not Windows evidence."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

from manual_feedback_window import Proof


class CompactScopeTests(unittest.TestCase):
    def exercise(self, *, supported=True, fail_check=False, restored=True):
        proof = Proof.__new__(Proof)
        proof.compact_only = True
        proof.ui, proof.hwnd = Mock(), 42
        proof.evidence = {"passed": False}
        events = []
        proof.launch = Mock(side_effect=lambda *args: events.append("launch"))

        def check(*args, **kwargs):
            self.assertEqual(args[1:], (1, 2))
            self.assertEqual(kwargs, {"initialize": True})
            events.append("compact-uia")
            if fail_check:
                raise ValueError("owned check failed")

        proof.confirm_compact_uia = Mock(side_effect=check)
        proof.confirm_compact_library = Mock(side_effect=AssertionError("legacy coordinate route"))
        proof.confirm_acapella = Mock(side_effect=AssertionError("full manual feedback route"))
        proof.capture = Mock(side_effect=lambda name: events.append(name))
        proof.close = Mock(side_effect=lambda: events.append("close"))
        visit = Mock()
        visit.prepare.side_effect = lambda: dict(supported=supported, client=[1600, 900])

        def restore():
            events.append("restore")
            return {"ok": restored}

        visit.restore.side_effect = restore
        with tempfile.TemporaryDirectory(prefix="pianino-compact-scope-") as root:
            with patch("unified_r2_display.DisplayScope", return_value=visit):
                if supported and not fail_check and restored:
                    proof.run(Path(root))
                else:
                    with self.assertRaises(ValueError):
                        proof.run(Path(root))
        visit.restore.assert_called_once_with()
        self.assertEqual(proof.evidence["compact_display"]["restored"], {"ok": restored})
        return proof, events

    def test_compact_only_restores_display_before_normal_close(self):
        proof, events = self.exercise()
        self.assertEqual(events, ["launch", "compact-uia", "compact-library.png", "restore", "close"])
        self.assertTrue(proof.evidence["passed"])
        proof.confirm_acapella.assert_not_called()
        proof.confirm_compact_library.assert_not_called()

    def test_unsupported_display_never_enters_or_passes_ui_scope(self):
        proof, events = self.exercise(supported=False)
        self.assertEqual(events, ["launch", "restore"])
        self.assertFalse(proof.evidence["passed"])
        proof.confirm_compact_uia.assert_not_called()
        proof.close.assert_not_called()

    def test_failed_owned_check_still_restores_and_cannot_pass(self):
        proof, events = self.exercise(fail_check=True)
        self.assertEqual(events, ["launch", "compact-uia", "restore"])
        self.assertFalse(proof.evidence["passed"])
        proof.close.assert_not_called()

    def test_failed_restore_cannot_be_reported_as_a_clean_pass(self):
        proof, events = self.exercise(restored=False)
        self.assertEqual(events[-1], "restore")
        self.assertFalse(proof.evidence["passed"])
        proof.close.assert_not_called()


if __name__ == "__main__":
    unittest.main()
