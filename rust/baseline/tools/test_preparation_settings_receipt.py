"""Pure negative controls for a receipt, never native preparation evidence."""
from copy import deepcopy
import ast
import ctypes as C
from ctypes import wintypes as W
import unittest
import tempfile
from pathlib import Path
from unittest.mock import Mock
from browser_receipt import require
from test_midi_import_settings_receipt import MAIN_CLASS, proof_fixture
from test_studio_action_point import bound_fixture

from preparation_settings_receipt import SCHEMA, POINTER_POINTS, POINTER_SEQUENCE, pointer_contract


def fixture(root):
    rows = []
    for ordinal, (launch, action) in enumerate(POINTER_SEQUENCE, 1):
        x, y = (708, 106) if action == "shortcuts" else POINTER_POINTS[action]
        point = x | y << 16
        rows.append(dict(ordinal=ordinal, launch=launch, action=action,
            pid=4240 + launch, hwnd=1000 + launch, **{"class":"Pianino.Neon.Preview.M1"},
            client=[880, 520], dpi=96, visible=True, enabled=True, frame=0, audition=0,
            point=[x, y], dispatch="PostMessageW", physical=False,
            messages=[dict(message=message, wp=flag, lp=point, queued=True)
                      for message, flag in ((0x200, 0), (0x201, 1), (0x202, 0))]))
        if action == "shortcuts":
            bound_fixture(root, rows[-1], SCHEMA)
    return rows


class PointerReceipt(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)

    def fixture(self):
        return fixture(self.root)

    def test_actual_preparation_dispatch_uses_current_bounds_before_one_queued_pair(self):
        path = Path(__file__).with_name("preparation_settings_window.py")
        module = ast.parse(path.read_bytes())
        proof_class = next(node for node in module.body
                           if isinstance(node, ast.ClassDef) and node.name == "Proof")
        click = next(node for node in proof_class.body
                     if isinstance(node, ast.FunctionDef) and node.name == "click")
        reference = {"file": "fixture-only-retained-read"}
        prepare = Mock(return_value=([708, 106], reference))
        scope = dict(C=C, W=W, require=require, MAIN_CLASS=MAIN_CLASS,
                     prepare_reference=prepare)
        exec(compile(ast.Module(body=[click], type_ignores=[]), str(path), "exec"), scope)
        proof, _ = proof_fixture()
        proof.launch_count = 1
        proof.evidence["schema"] = SCHEMA
        scope["click"](proof, "shortcuts")
        prepare.assert_called_once_with(1001, 4241, "studio.controls", proof.output, SCHEMA, 1)
        self.assertEqual(len(proof.ui.posted), 3)
        self.assertEqual(proof.evidence["pointers"][0]["preparation"], reference)
        with self.assertRaises(ValueError):
            scope["click"](proof, "shortcuts", 497, 106)
        self.assertEqual(len(proof.ui.posted), 3)

    def test_complete_three_launch_sequence_has_eight_explicit_panel_opens(self):
        rows = self.fixture()
        self.assertEqual(pointer_contract(rows, self.root), 12)
        self.assertEqual(sum(row["action"] == "preparation" for row in rows), 8)

    def test_rejects_missing_repeated_or_reordered_pointer_actions(self):
        rows = self.fixture()
        for changed in (None, rows[:-1], rows + [rows[-1]], [rows[1], rows[0], *rows[2:]]):
            with self.subTest(changed=changed is None), self.assertRaises(ValueError):
                pointer_contract(changed, self.root)

    def test_rejects_sent_input_owner_changes_active_playback_and_changed_geometry(self):
        changes = (("dispatch", "SendMessageTimeoutW"), ("physical", True),
                   ("pid", 9000), ("hwnd", 9999), ("launch", 2), ("ordinal", True),
                   ("class", "Foreign.Window"), ("client", [880, 521]), ("dpi", 120),
                   ("visible", False), ("enabled", False), ("enabled", 1),
                   ("frame", 1), ("audition", 1), ("point", [416, 313]))
        for key, value in changes:
            rows = self.fixture()
            rows[2][key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                pointer_contract(rows, self.root)
        rows = self.fixture()
        for row in rows:
            if row["launch"] == 2:
                row["pid"] = rows[0]["pid"]
        with self.assertRaises(ValueError):
            pointer_contract(rows, self.root)

    def test_rejects_missing_duplicate_partial_or_unqueued_button_pairs(self):
        messages = self.fixture()[2]["messages"]
        changes = [messages[:-1], messages + [messages[-1]],
                   [messages[0], messages[2], messages[1]]]
        for key, value in (("message", 0x203), ("wp", True), ("lp", 0),
                           ("queued", False), ("queued", 1)):
            changed = deepcopy(messages)
            changed[1][key] = value
            changes.append(changed)
        for changed in changes:
            rows = self.fixture()
            rows[2]["messages"] = changed
            with self.subTest(messages=changed), self.assertRaises(ValueError):
                pointer_contract(rows, self.root)


if __name__ == "__main__":
    unittest.main()
