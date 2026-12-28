"""Portable timing route controls; no claim of a completed native timing run."""
from copy import deepcopy
import unittest
import tempfile
from pathlib import Path

from keyboard_timing_settings_receipt import SCHEMA, POINTER_POINTS, POINTER_SEQUENCE, pointer_contract
from test_midi_import_settings_receipt import PROCESSES, fixture, load_dispatch, proof_fixture


def timing_fixture(root):
    return fixture(POINTER_SEQUENCE, POINTER_POINTS, root, SCHEMA)


class TimingPointerReceipt(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)

    def test_exact_ten_panel_opens_and_one_reliable_selection(self):
        rows = timing_fixture(self.root)
        self.assertEqual(pointer_contract(rows, PROCESSES, self.root), 16)
        self.assertEqual(sum(row["action"] == "keyboard-timing" for row in rows), 10)
        self.assertEqual(sum(row["action"] == "reliable" for row in rows), 1)

    def test_rejects_missing_duplicate_reordered_and_wrong_panel_routes(self):
        rows = timing_fixture(self.root)
        changes = [rows[:-1], rows + [rows[-1]], [rows[1], rows[0], *rows[2:]]]
        for key, value in (("action", "midi-import"), ("point", [415, 357]),
                           ("pid", PROCESSES[1]), ("hwnd", 9999),
                           ("dispatch", "SendMessageW"), ("frame", 1), ("audition", 1)):
            changed = deepcopy(rows)
            changed[2][key] = value
            changes.append(changed)
        for changed in changes:
            with self.subTest(rows=len(changed)), self.assertRaises(ValueError):
                pointer_contract(changed, PROCESSES, self.root)

    def test_reliable_selection_has_its_own_exact_position_and_owner(self):
        for key, value in (("point", [470, 100]), ("launch", 2), ("pid", PROCESSES[1]),
                           ("enabled", False), ("messages", [])):
            rows = timing_fixture(self.root)
            rows[4][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                pointer_contract(rows, PROCESSES, self.root)

    def test_shared_dispatch_retains_all_timing_points_once(self):
        dispatch = load_dispatch()
        for action, coordinates in POINTER_POINTS.items():
            if action == "shortcuts":
                continue  # Shared dynamic dispatch is checked by its own native-bound reader tests.
            x, y = coordinates
            proof, _ = proof_fixture()
            dispatch(proof, action, x, y)
            row = next(row for row in timing_fixture(self.root) if row["action"] == action)
            self.assertEqual(proof.evidence["pointers"], [dict(row, ordinal=1)])
            self.assertEqual(len(proof.ui.posted), 3)


if __name__ == "__main__":
    unittest.main()
