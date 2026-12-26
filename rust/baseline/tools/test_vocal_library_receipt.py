"""Synthetic refusal controls for G05, never substitutes for a native proof."""
from copy import deepcopy
from hashlib import sha256
from pathlib import PureWindowsPath
import struct
import unittest

from r2_personal_assist_inputs import fixture_bytes
from vocal_library_receipt import (ACTIONS, LINKED, NAMES, PCM_FRAMES, QUERY, TITLE, binding, binding_bytes, check_binding,
    command_contract, detail_surface, library_surface, native_dialog, stale)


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


def details(first=0, frames=PCM_FRAMES):
    nodes = {}
    millis = frames * 1000 // 44100
    for name, label in (("track-availability", "Доступность: файл и PCM проверены"),
            ("track-duration", f"Длительность: {millis//60000:02}:{millis//1000%60:02}.{millis%1000:03} · PCM"),
            ("track-related", f"Связанные композиции: {first+1}–{min(first+3, len(LINKED))} из {len(LINKED)}")):
        nodes["p09."+name] = dict(control_type=50020, offscreen=False, name=label, patterns=[])
    if not frames:
        nodes["p09.track-availability"]["name"] = "Доступность: файл доступен"
        nodes["p09.track-duration"]["name"] = "Длительность: не рассчитана · Обновить"
    for index, ident in enumerate(LINKED):
        if first <= index < first+3:
            label = f"Original nine-note exercise · #{ident}" if ident == 43 else f"Композиция #{ident} · нет в текущей библиотеке"
            nodes[f"p09.track-related.{index}"] = dict(control_type=50020, offscreen=False,
                name=label, patterns=[], bounds=[48, 330+(index-first)*22, 550, 12])
    for name, x, enabled in (("track-links-prev", 648, first > 0), ("track-links-next", 744, first+3 < len(LINKED))):
        nodes["p09."+name] = dict(control_type=50000, enabled=enabled, offscreen=False,
            patterns=[10000], bounds=[x, 318, 88, 28])
    return nodes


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

    def test_details_require_actual_pcm_and_exact_paged_links(self):
        for first in (0, 3, 6):
            for frames in (0, PCM_FRAMES):
                base = details(first, frames)
                detail_surface(base, frames, LINKED, first)
                changes = (("p09.track-duration", "name", "Длительность: 00:02.000 · PCM"),
                    ("p09.track-availability", "name", "Доступность: файл не найден"),
                    ("p09.track-related", "name", "Связанные композиции: 1–3 из 3"),
                    (f"p09.track-related.{first}", "name", "Unrelated title · #999"),
                    (f"p09.track-related.{first}", "patterns", [10000]),
                    (f"p09.track-related.{first}", "offscreen", True),
                    (f"p09.track-related.{first}", "bounds", [650, 325, 200, 20]),
                    ("p09.track-links-next", "enabled", first+3 >= len(LINKED)))
                for name, key, value in changes:
                    candidate = deepcopy(base); candidate[name][key] = value
                    with self.subTest(first=first, frames=frames, name=name, key=key), self.assertRaises(ValueError):
                        detail_surface(candidate, frames, LINKED, first)
                candidate = deepcopy(base); candidate["p09.track-related.99"] = dict(name="Unrelated #99")
                with self.assertRaises(ValueError): detail_surface(candidate, frames, LINKED, first)
        for invalid in (-1, 2**64, True):
            with self.subTest(frames=invalid), self.assertRaises(ValueError):
                detail_surface(details(), invalid, LINKED)

    def test_consistently_wrong_measured_pcm_is_not_its_own_duration_oracle(self):
        self.assertEqual(PCM_FRAMES, 7536)
        detail_surface(details(), PCM_FRAMES, LINKED)
        for frames in (1, PCM_FRAMES-1, PCM_FRAMES+1, 44100, 44100*3600*6):
            # Producer metrics and visible duration agree with each other,
            # but neither is allowed to redefine the exact retained MP3.
            with self.subTest(frames=frames), self.assertRaises(ValueError):
                detail_surface(details(frames=frames), frames, LINKED)


if __name__ == "__main__":
    unittest.main()
