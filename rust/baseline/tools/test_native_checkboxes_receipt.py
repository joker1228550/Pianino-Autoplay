"""Portable checkbox proof contracts; these fixtures never launch Windows."""
import ast
from copy import deepcopy
from hashlib import sha256
import json
from pathlib import Path
import re
import tempfile
import time
from types import SimpleNamespace
from unittest.mock import Mock
import unittest

from browser_receipt import require
from native_checkboxes_receipt import POINTER_POINTS, POINTER_SEQUENCE, SCHEMA, SUBDIR, pointer_contract
from test_midi_import_settings_receipt import FakeWin32, fixture, load_dispatch


def initialize_actual_subclass(root):
    """Run its real initializer with file fixtures and a fake Win32 boundary."""
    path = Path(__file__).with_name("native_checkboxes_window.py")
    tree = ast.parse(path.read_text(encoding="utf-8"))
    proof = next(node for node in tree.body if isinstance(node, ast.ClassDef) and node.name == "Proof")
    init = next(node for node in proof.body if isinstance(node, ast.FunctionDef) and node.name == "__init__")
    scope = dict(Path=Path, re=re, sha256=sha256, json=json, time=time,
        Win32=FakeWin32, require=require, SCHEMA=SCHEMA, SUBDIR=SUBDIR,
        SOURCE_FILES=(), ROOT=root)
    exec(compile(ast.Module(body=[init], type_ignores=[]), str(path), "exec"), scope)
    inputs = []
    for name in ("exe", "bank", "midi"):
        item = root / (name + ".fixture")
        item.write_bytes(("owned test " + name).encode())
        inputs.append(item)
    output, scales = root / "proof", root / "scales"
    output.mkdir(); scales.mkdir()
    commit = "c" * 40
    parent = dict(commit=commit, **{name + "_sha256":sha256(item.read_bytes()).hexdigest()
        for name, item in zip(("exe", "bank", "midi"), inputs)})
    (output / "window-check.json").write_text(json.dumps(parent), encoding="utf-8")
    instance = SimpleNamespace()
    scope["__init__"](instance, *inputs, output, commit, scales)
    return instance


class CheckboxInheritedDispatch(unittest.TestCase):
    def test_real_subclass_initializer_supports_inherited_first_owned_click(self):
        with tempfile.TemporaryDirectory() as directory:
            proof = initialize_actual_subclass(Path(directory))
            # Its inherited launch registers one process before open() calls
            # the same actual dispatcher as the MIDI and timing harnesses.
            proof.process = SimpleNamespace(pid=4241, poll=lambda: None)
            proof.hwnd = 1001
            proof.evidence["processes"].append(4241)
            proof.metric = lambda key: 0
            prepare = Mock(return_value=([708, 106], {"file": "fixture-only-read"}))
            load_dispatch(prepare)(proof, "shortcuts")
            prepare.assert_called_once_with(1001, 4241, "studio.controls", proof.output, SCHEMA, 1)
            self.assertEqual(len(proof.ui.posted), 3)
            self.assertEqual(len(proof.evidence["pointers"]), 1)
            row = proof.evidence["pointers"][0]
            self.assertEqual((row["launch"], row["pid"], row["action"]), (1, 4241, "shortcuts"))
            self.assertEqual(len(row["messages"]), 3)


class CheckboxPointerReceipt(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)

    def test_one_process_has_three_owned_panel_opens(self):
        rows = fixture(POINTER_SEQUENCE, POINTER_POINTS, self.root, SCHEMA)
        self.assertEqual(pointer_contract(rows, [4241], self.root), 4)
        self.assertEqual(sum(row["action"] == "keyboard-timing" for row in rows), 3)

    def test_route_still_rejects_extra_processes_and_missing_or_repeated_actions(self):
        rows = fixture(POINTER_SEQUENCE, POINTER_POINTS, self.root, SCHEMA)
        for processes in ([], [4241, 4242], [4241, 4242, 4243], [True], [0], [9999]):
            with self.subTest(processes=processes), self.assertRaises(ValueError):
                pointer_contract(rows, processes, self.root)
        for changed in (None, rows[:-1], rows + [rows[-1]], [rows[1], rows[0], *rows[2:]]):
            with self.subTest(changed=changed is None), self.assertRaises(ValueError):
                pointer_contract(changed, [4241], self.root)

    def test_each_reopen_retains_owner_activity_geometry_and_complete_queued_pair(self):
        original = fixture(POINTER_SEQUENCE, POINTER_POINTS, self.root, SCHEMA)
        changes = (("pid", 9999), ("hwnd", 9999), ("launch", 2),
                   ("point", [415, 357]), ("dispatch", "SendMessageW"),
                   ("enabled", False), ("dpi", 120), ("frame", 1), ("audition", 1),
                   ("messages", original[2]["messages"][:-1]))
        for key, value in changes:
            rows = deepcopy(original)
            rows[2][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                pointer_contract(rows, [4241], self.root)
        rows = deepcopy(original)
        rows[2]["messages"][1]["queued"] = False
        with self.assertRaises(ValueError):
            pointer_contract(rows, [4241], self.root)


if __name__ == "__main__":
    unittest.main()
