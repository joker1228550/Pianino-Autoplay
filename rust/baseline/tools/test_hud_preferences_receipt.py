"""Refusal tests for G06 receipt boundaries, never a native acceptance result."""
from copy import deepcopy
import unittest

from hud_preferences_receipt import (BUTTONS, DEFAULT, EDITED, PROFILE_STAGES, SAVED, TOGGLES, WRITER,
    actions, command_contract, digest, help_text, hud_surface, popup_bounds, popup_contract, profile_contract, stale)


def surface(value=DEFAULT):
    nodes = {"hud."+name: dict(control_type=50000, enabled=True, offscreen=False, focusable=True,
        patterns=[10000], help=help_text(value), bounds=[20+(index%8)*100, 20+(index//8)*55, 80, 36])
        for index, name in enumerate(BUTTONS)}
    for index, (name, selected) in enumerate(zip(TOGGLES, (value["auto"], value["all"], not value["still"]))):
        nodes["hud."+name] = dict(control_type=50002, enabled=True, offscreen=False, focusable=True,
            patterns=[10015], toggle=int(selected), bounds=[20+index*200, 200, 180, 22])
    nodes["screen.status"] = dict(name="Сохраните или отмените черновик")
    return nodes


def profiles():
    result = []
    for step in PROFILE_STAGES:
        saved = step in ("saved", "restarted", "restart-cancelled")
        row = dict(step=step, exists=saved, stage_exists=step == "writer-refused")
        if saved:
            row.update(bytes=len(SAVED), sha256=digest(SAVED))
        if step == "writer-refused":
            row["stage_sha256"] = digest(WRITER)
        result.append(row)
    return result


class ReceiptTests(unittest.TestCase):
    def test_complete_native_editor_requires_all_values_toggles_and_disjoint_targets(self):
        for value in (DEFAULT, EDITED):
            base = surface(value)
            hud_surface(base, value)
            for identity, key, changed in (("hud.width-down", "offscreen", True),
                    ("hud.ahead-up", "help", help_text(value | dict(ahead=4000))),
                    ("hud.reset-position", "enabled", False), ("hud.auto-show", "patterns", []),
                    ("hud.all-keys", "toggle", int(not value["all"])),
                    ("hud.height-up", "bounds", base["hud.width-up"]["bounds"]),
                    ("hud.save", "focusable", False)):
                nodes = deepcopy(base); nodes[identity][key] = changed
                with self.subTest(identity=identity, key=key), self.assertRaises(ValueError):
                    hud_surface(nodes, value)
            nodes = deepcopy(base); del nodes["hud.width-up"]
            with self.assertRaises(ValueError): hud_surface(nodes, value)

    def test_save_failure_requires_visible_accessible_reason(self):
        nodes = surface(EDITED)
        with self.assertRaises(ValueError): hud_surface(nodes, EDITED, error=True)
        nodes["screen.status"]["name"] = "Настройки заняты: desktop-settings.v1.writing"
        hud_surface(nodes, EDITED, error=True)
        nodes["screen.status"]["name"] = ""
        with self.assertRaises(ValueError): hud_surface(nodes, EDITED, error=True)

    def test_owned_popup_requires_actual_geometry_owner_and_visibility(self):
        for value in (DEFAULT, EDITED):
            row = dict(pid=7, hwnd=50, viewport=[25,40,880,520], popup=dict(
                pid=7, hwnd=55, owner=50, dpi=96, bounds=popup_bounds([25,40,880,520], value)))
            popup_contract(row, value, True)
            for key, changed in (("owner", 51), ("pid", 8), ("hwnd", 50), ("dpi", 120),
                    ("bounds", [0,0,100,100])):
                candidate = deepcopy(row); candidate["popup"][key] = changed
                with self.subTest(key=key), self.assertRaises(ValueError): popup_contract(candidate, value, True)
            with self.assertRaises(ValueError): popup_contract(row, value, False)
            popup_contract(row | dict(popup=None), value, False)
        self.assertEqual(popup_bounds([0,0,880,520], DEFAULT), [8,59,864,389])
        self.assertEqual(popup_bounds([0,0,880,520], EDITED), [26,49,828,412])

    def test_cancel_and_writer_failure_cannot_be_relabelled_as_saved(self):
        base = profiles()
        profile_contract(base)
        for index, change in ((1, dict(exists=True)), (2, dict(sha256=digest(SAVED))),
                (4, dict(stage_exists=False)), (4, dict(stage_sha256="0"*64)),
                (5, dict(bytes=16)), (6, dict(sha256="0"*64)), (7, dict(stage_exists=True))):
            rows = deepcopy(base); rows[index].update(change)
            with self.subTest(index=index, change=change), self.assertRaises(ValueError): profile_contract(rows)
        with self.assertRaises(ValueError): profile_contract(base[:-1])

    def test_compact_route_explicit_save_and_keyboard_focus_are_exact(self):
        base = [dict(label=label, request=dict(op=op, **({"id": identity} if identity else {})))
            for label, op, identity in actions()]
        command_contract(base)
        self.assertEqual([row["request"]["id"] for row in base if row["label"].endswith("controls")],
            ["workspace.controls"]*3)
        for label, target in (("cancel-controls", "studio.controls"), ("save-focus-width", "hud.save"),
                ("explicit-save", "hud.legacy-import"), ("explicit-show", "studio.play")):
            rows = deepcopy(base)
            next(row for row in rows if row["label"] == label)["request"]["id"] = target
            with self.subTest(label=label), self.assertRaises(ValueError): command_contract(rows)
        with self.assertRaises(ValueError): command_contract(base[:-1])
        with self.assertRaises(ValueError): command_contract([*base, base[0]])

    def test_cancelled_save_requires_exact_element_unavailable_failure(self):
        reply = dict(ok=False, error="System.Windows.Automation.ElementNotAvailableException", hresult=-2147220991)
        stale(reply)
        for change in (dict(ok=True), dict(error="System.TimeoutException"), dict(hresult=-1)):
            with self.assertRaises(ValueError): stale(reply | change)


if __name__ == "__main__":
    unittest.main()
