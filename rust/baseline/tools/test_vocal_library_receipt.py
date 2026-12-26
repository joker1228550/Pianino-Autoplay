"""Synthetic refusal controls for G05, never substitutes for a native proof."""
from copy import deepcopy
from hashlib import sha256
from pathlib import PureWindowsPath
import struct
import unittest

from r2_personal_assist_inputs import fixture_bytes
from vocal_library_receipt import (ACTIONS, NAMES, QUERY, TITLE, binding, binding_bytes, check_binding,
    command_contract, library_surface, native_dialog, stale)


def surface():
    nodes = {"p09."+name: dict(control_type=50000, enabled=True, offscreen=False, patterns=[10000],
        bounds=[20 + index*90, 450, 80, 32]) for index, name in enumerate(
        ("track-add", "track-refresh", "track-choose", "track-use", "back", "track-prev", "track-next"))}
    path = str(PureWindowsPath("C:/test/work/profile/Vocals") / NAMES[2])
    nodes["p09.track-use"]["help"] = path
    nodes.update({"p09.track-search": dict(control_type=50004, value=QUERY, value_readonly=False,
        focusable=True, enabled=True, offscreen=False, patterns=[10002], bounds=[48, 146, 580, 32]),
        "p09.track-count": dict(name="3 / 3 · всего 4"), "p09.track-name": dict(name=NAMES[2]),
        "p09.track-path": dict(name=path)})
    return nodes


def dialog(selected=False):
    row = dict(step="add-accept" if selected else "add-cancel", **{"class": "#32770"}, title=TITLE,
        pid=7, hwnd=100, owner=50, parent_enabled=False, visible=True, enabled=True, closed=True,
        parent_enabled_after=True, physical=False, message=0x111, choice=1 if selected else 2,
        button=101, button_pid=7, button_class="Button", button_descendant=True, button_visible=True,
        button_enabled=True, button_ancestors=[100], selection=None, filename=None)
    if selected:
        path = "C:\\test\\work\\profile\\Vocals\\" + NAMES[4]
        row.update(selection=dict(file="synthetic.mp3", path=path, sha256=sha256(b"audio").hexdigest()),
            filename=dict(hwnd=102, pid=7, dialog=100, parent=103, ancestors=[103, 100], descendant=True,
                visible=True, enabled=True, **{"class": "Edit"}, readback=path))
    return row


class ReceiptTests(unittest.TestCase):
    def test_action_contract_rejects_extra_missing_reordered_or_retargeted_operations(self):
        base = [dict(label=label, request=dict(op=op, **({"id": ident} if ident else {}))) for label, op, ident in ACTIONS]
        command_contract(base)
        changed = deepcopy(base); changed[16], changed[17] = changed[17], changed[16]
        retargeted = deepcopy(base); retargeted[16]["request"]["id"] = "p09.arm"
        for candidate in (base[:-1], [base[0], *base], changed, retargeted):
            with self.assertRaises(ValueError): command_contract(candidate)

    def test_binding_requires_exact_source_settings_and_explicit_saved_filename(self):
        audio = b"local audio"
        path = PureWindowsPath("C:/test/work/profile/Vocals") / NAMES[2]
        raw = binding_bytes(43, sha256(fixture_bytes()).digest(), path, audio)
        self.assertEqual(check_binding(raw, NAMES[2], audio)["path"], str(path))
        for filename, candidate in ((NAMES[0], raw), (NAMES[2], raw[:-1]+b"x")):
            with self.subTest(filename=filename), self.assertRaises(ValueError):
                check_binding(candidate, filename, audio)
        for at, data in ((8, struct.pack("<Q", 44)), (88, b"\x64"), (89, struct.pack("<q", 0)), (97, b"\x01")):
            changed = bytearray(raw[:-32]); changed[at:at+len(data)] = data
            with self.subTest(at=at), self.assertRaises(ValueError):
                check_binding(bytes(changed)+sha256(changed).digest(), NAMES[2], audio)
        with self.assertRaises(ValueError):
            binding(binding_bytes(43, sha256(fixture_bytes()).digest(), "relative.mp3", audio))

    def test_library_search_rejects_readonly_hidden_value_wrong_selection_and_old_count(self):
        base = surface()
        library_surface(base, QUERY, NAMES[2], 3, 3, 4)
        for ident, key, value in (("p09.track-search", "value_readonly", True),
                ("p09.track-search", "patterns", []), ("p09.track-search", "value", ""),
                ("p09.track-search", "offscreen", True), ("p09.track-name", "name", NAMES[0]),
                ("p09.track-count", "name", "1 / 3 · всего 4"), ("p09.track-use", "help", "C:\\other.mp3"),
                ("p09.track-add", "bounds", [60, 150, 80, 20])):
            nodes = deepcopy(base); nodes[ident][key] = value
            with self.subTest(ident=ident, key=key), self.assertRaises(ValueError):
                library_surface(nodes, QUERY, NAMES[2], 3, 3, 4)

    def test_cancel_and_accept_require_actual_owned_native_dialog_controls(self):
        owner = dict(pid=7, hwnd=50)
        for selected in (False, True):
            base = dialog(selected)
            native_dialog(base, owner, b"audio", selected)
            for key, value in (("owner", 51), ("pid", 8), ("parent_enabled", True),
                    ("physical", True), ("closed", False), ("choice", 3),
                    ("button_pid", 8), ("button_ancestors", [50, 100])):
                row = deepcopy(base); row[key] = value
                with self.subTest(selected=selected, key=key), self.assertRaises(ValueError):
                    native_dialog(row, owner, b"audio", selected)
        row = dialog(False); row["selection"] = dict(path="C:\\anything.mp3")
        with self.assertRaises(ValueError): native_dialog(row, owner, b"audio", False)
        for key, value in (("path", "C:\\unrelated\\Added Local.mp3"), ("sha256", "0"*64)):
            row = dialog(True); row["selection"][key] = value
            with self.assertRaises(ValueError): native_dialog(row, owner, b"audio", True)

    def test_stale_bind_requires_element_unavailable_and_never_accepts_other_failures(self):
        reply = dict(ok=False, error="System.Windows.Automation.ElementNotAvailableException", hresult=-2147220991)
        stale(reply)
        for changed in (dict(ok=True), dict(error="System.TimeoutException"), dict(hresult=-1)):
            with self.assertRaises(ValueError): stale(reply | changed)


if __name__ == "__main__":
    unittest.main()
