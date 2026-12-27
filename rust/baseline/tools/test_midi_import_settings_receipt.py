"""Portable dispatch guards and receipt controls, never native MIDI evidence."""
import ast
from copy import deepcopy
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
from types import SimpleNamespace
import unittest

from browser_receipt import require
from midi_import_settings_receipt import POINTER_POINTS, POINTER_SEQUENCE, pointer_contract

PROCESSES = [4241, 4242, 4243]
MAIN_CLASS = "Pianino.Neon.Preview.M1"


def fixture(sequence=POINTER_SEQUENCE, points=POINTER_POINTS):
    rows = []
    for ordinal, (launch, action) in enumerate(sequence, 1):
        x, y = points[action]
        point = x | y << 16
        rows.append(dict(ordinal=ordinal, launch=launch, action=action,
            pid=PROCESSES[launch - 1], hwnd=1000 + launch, **{"class":MAIN_CLASS},
            client=[880, 520], dpi=96, visible=True, enabled=True, frame=0, audition=0,
            point=[x, y], dispatch="PostMessageW", physical=False,
            messages=[dict(message=message, wp=flag, lp=point, queued=True)
                      for message, flag in ((0x200, 0), (0x201, 1), (0x202, 0))]))
    return rows


class PointerReceipt(unittest.TestCase):
    def test_complete_three_launch_sequence_has_nine_explicit_panel_opens(self):
        rows = fixture()
        self.assertEqual(pointer_contract(rows, PROCESSES), 15)
        self.assertEqual(sum(row["action"] == "midi-import" for row in rows), 9)

    def test_rejects_missing_repeated_or_reordered_pointer_actions(self):
        rows = fixture()
        for changed in (None, rows[:-1], rows + [rows[-1]], [rows[1], rows[0], *rows[2:]]):
            with self.subTest(changed=changed is None), self.assertRaises(ValueError):
                pointer_contract(changed, PROCESSES)

    def test_rejects_unbound_or_reused_process_inventory(self):
        for processes in (None, [], PROCESSES[:2], [4241, 4241, 4243],
                          [True, 4242, 4243], [0, 4242, 4243], [9999, 4242, 4243]):
            with self.subTest(processes=processes), self.assertRaises(ValueError):
                pointer_contract(fixture(), processes)
        rows = fixture()
        for row in rows:
            if row["launch"] == 2:
                row["pid"] = 9000
        with self.assertRaises(ValueError):
            pointer_contract(rows, PROCESSES)

    def test_rejects_sent_input_owner_changes_active_playback_and_changed_geometry(self):
        changes = (("dispatch", "SendMessageTimeoutW"), ("physical", True),
                   ("pid", 9000), ("hwnd", 9999), ("launch", 2), ("ordinal", True),
                   ("class", "Foreign.Window"), ("client", [880, 521]), ("client", [880.0, 520]),
                   ("dpi", 120), ("visible", False), ("enabled", False), ("enabled", 1),
                   ("frame", 1), ("frame", False), ("audition", 1),
                   ("point", [416, 357]), ("point", [415.0, 357]))
        for key, value in changes:
            rows = fixture()
            rows[2][key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                pointer_contract(rows, PROCESSES)

    def test_rejects_missing_duplicate_partial_or_unqueued_button_pairs(self):
        messages = fixture()[2]["messages"]
        changes = [None, messages[:-1], messages + [messages[-1]],
                   [messages[0], messages[2], messages[1]]]
        for key, value in (("message", 0x203), ("wp", True), ("lp", 0),
                           ("queued", False), ("queued", 1)):
            changed = deepcopy(messages)
            changed[1][key] = value
            changes.append(changed)
        for changed in changes:
            rows = fixture()
            rows[2]["messages"] = changed
            with self.subTest(messages=changed), self.assertRaises(ValueError):
                pointer_contract(rows, PROCESSES)


def load_dispatch():
    # Execute only the actual portable function, not the module's Windows DLL
    # setup. These fake APIs test its guards and exactly-once queue behavior.
    path = Path(__file__).with_name("midi_import_settings_window.py")
    tree = ast.parse(path.read_text(encoding="utf-8"))
    node = next(node for node in tree.body
                if isinstance(node, ast.FunctionDef) and node.name == "queued_main_click")
    scope = dict(C=C, W=W, require=require, MAIN_CLASS=MAIN_CLASS)
    exec(compile(ast.Module(body=[node], type_ignores=[]), str(path), "exec"), scope)
    return scope["queued_main_click"]


class FakeWin32:
    def __init__(self):
        self.windows, self.owner, self.klass = [1001], 4241, MAIN_CLASS
        self.valid, self.shown, self.active = True, True, True
        self.size, self.dpi, self.fail_post = (880, 520), 96, None
        self.posted = []

    def find(self, process, klass):
        return self.windows

    def is_window(self, hwnd):
        return self.valid

    def visible(self, hwnd):
        return self.shown

    def enabled(self, hwnd):
        return self.active

    def pid(self, hwnd, output):
        C.cast(output, C.POINTER(W.DWORD)).contents.value = self.owner
        return 1

    def class_name(self, hwnd, output, maximum):
        output.value = self.klass
        return len(self.klass)

    def get_client(self, hwnd, output):
        rect = C.cast(output, C.POINTER(W.RECT)).contents
        rect.right, rect.bottom = self.size
        return 1

    def get_dpi(self, hwnd):
        return self.dpi

    def post(self, hwnd, message, wp, lp):
        self.posted.append((hwnd, message, wp, lp))
        return len(self.posted) != self.fail_post

    def message(self, *args):
        raise AssertionError("synchronous pointer dispatch")


def proof_fixture():
    metrics = {0: 0, 43: 0}
    proof = SimpleNamespace(ui=FakeWin32(), hwnd=1001,
        process=SimpleNamespace(pid=4241, poll=lambda: None),
        evidence=dict(processes=[4241], pointers=[]), metric=metrics.__getitem__)
    return proof, metrics


class QueuedDispatch(unittest.TestCase):
    def test_queues_one_owned_move_down_up_with_receipt(self):
        dispatch = load_dispatch()
        for action, (x, y) in POINTER_POINTS.items():
            proof, _ = proof_fixture()
            dispatch(proof, action, x, y)
            point = x | y << 16
            self.assertEqual(proof.ui.posted, [(1001, message, flag, point)
                for message, flag in ((0x200, 0), (0x201, 1), (0x202, 0))])
            self.assertEqual(proof.evidence["pointers"], [dict(fixture()[0 if action == "shortcuts" else 1], ordinal=1)])

    def test_refuses_owner_geometry_and_activity_changes_before_mutation(self):
        dispatch = load_dispatch()
        changes = (("windows", []), ("windows", [1001, 1002]), ("owner", 9999),
                   ("klass", "Foreign.Window"), ("valid", False), ("shown", False),
                   ("active", False), ("size", (880, 521)), ("dpi", 120))
        for key, value in changes:
            proof, _ = proof_fixture()
            setattr(proof.ui, key, value)
            with self.subTest(key=key), self.assertRaises(ValueError):
                dispatch(proof, "midi-import", 415, 357)
            self.assertEqual(proof.ui.posted, [])
            self.assertEqual(proof.evidence["pointers"], [])
        for failure in ("exited", "inventory", "frame", "audition", "outside"):
            proof, metrics = proof_fixture()
            x, y = 415, 357
            if failure == "exited":
                proof.process.poll = lambda: 0
            elif failure == "inventory":
                proof.evidence["processes"] = [9999]
            elif failure == "frame":
                metrics[0] = 1
            elif failure == "audition":
                metrics[43] = 1
            else:
                x = 880
            with self.subTest(failure=failure), self.assertRaises(ValueError):
                dispatch(proof, "midi-import", x, y)
            self.assertEqual(proof.ui.posted, [])
            self.assertEqual(proof.evidence["pointers"], [])

    def test_failed_post_is_retained_without_retry_or_claimed_complete_pair(self):
        dispatch = load_dispatch()
        for failure in (1, 2, 3):
            proof, _ = proof_fixture()
            proof.ui.fail_post = failure
            with self.subTest(failure=failure), self.assertRaises(ValueError):
                dispatch(proof, "midi-import", 415, 357)
            self.assertEqual(len(proof.ui.posted), failure)
            self.assertEqual(len(proof.evidence["pointers"]), 1)
            self.assertEqual(len(proof.evidence["pointers"][0]["messages"]), failure - 1)


if __name__ == "__main__":
    unittest.main()
