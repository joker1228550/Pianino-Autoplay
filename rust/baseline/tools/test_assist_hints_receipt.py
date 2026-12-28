"""Pure refusal controls only; synthetic rows never stand in for Windows execution."""
from copy import deepcopy
from hashlib import sha256
import unittest

from assist_hints_receipt import GAME, LEGACY, feedback_action, profile, keyboard_contract, toggle_contract
from assist_owner_receipt import HINTS_LABEL, native_tree as local_tree
from game_assist_receipt import native_tree as game_tree
from game_assist_live_receipt import native_tree as live_tree
from learning_choice_receipt import stored_choice, stored_selection
from fragment_feedback_receipt import GAIN, validate_rows
from attempt_review_receipt import adaptive_binding, adaptive_plan
from test_fragment_feedback_receipt import attempt, row
from test_game_assist_receipt import panel


def checkbox(value=False):
    return dict(automation_id="1012", name=HINTS_LABEL, control_type=50002,
        class_name="Button", patterns=[10015], toggle=int(value), focusable=True,
        focused=True, enabled=True, offscreen=False, process_id=4242,
        native_window_handle=21012, runtime_id=[42, 21012], framework="Win32", parent="",
        control=True, content=True, bounds=[20, 510, 640, 28], bounds_empty=False)


def native(local=False):
    value = panel()
    if local:
        value["nodes"] = [node for node in value["nodes"] if node["automation_id"] not in ("1009", "1010")]
        for node in value["nodes"]:
            if node["automation_id"] == "1003": node["offscreen"] = False
    value["nodes"].append(checkbox())
    return value


class FeedbackReaderTests(unittest.TestCase):
    def test_v1_and_v2_keep_exact_layout_and_feedback_choices(self):
        self.assertEqual(stored_selection(LEGACY, "studio"), (False, 2, 70, True))
        self.assertEqual(stored_selection(LEGACY, "virtual"), (True, 1, 85, True))
        for hints in (False, True):
            self.assertEqual(stored_selection(profile(hints), "studio"), (False, 2, 70, hints))
            self.assertEqual(stored_selection(profile(hints), "virtual"), (True, 1, 85, True))
            self.assertEqual(stored_choice(profile(hints), "studio"), (False, 2, 70))
        self.assertEqual(stored_selection(GAME, "virtual"), (True, 4, 100, False))
        self.assertIsNone(stored_selection(GAME, "studio"))
        self.assertIsNone(stored_selection(b"PNASST1\0" + bytes(8), "studio"))

    def test_truncated_trailing_unknown_flag_or_dirty_absent_slot_is_rejected(self):
        for original in (LEGACY, profile(False), GAME):
            bad = [original[:size] for size in range(len(original))] + [original + b"\0"]
            for position, value in ((0, 0), (6, ord("9")), (8, 2), (9, 2), (10, 5), (11, 90)):
                changed = bytearray(original); changed[position] = value; bad.append(bytes(changed))
            if len(original) == 18:
                for position, value in ((12, 2), (12, 255), (17, 2), (17, 255)):
                    changed = bytearray(original); changed[position] = value; bad.append(bytes(changed))
            for index, raw in enumerate(bad):
                with self.subTest(size=len(original), mutation=index), self.assertRaises(ValueError):
                    stored_selection(raw, "studio")
        for at in range(9, 13):
            bad = bytearray(GAME); bad[at] = 1
            with self.subTest(absent_field=at), self.assertRaises(ValueError):
                stored_selection(bytes(bad), "virtual")
        for magic, body in ((b"PNASST1\0", profile(False)[8:]), (b"PNASST2\0", LEGACY[8:])):
            with self.assertRaises(ValueError): stored_selection(magic + body, "studio")

    def test_local_game_and_live_native_readers_require_real_two_state_toggle(self):
        for reader, local in ((local_tree, True), (game_tree, False),
                              (lambda value, pid: live_tree(value, pid, "assist"), False)):
            current = native(local)
            self.assertIn("1012", reader(current, 4242))
            for field, value in (("process_id", 1), ("automation_id", "1013"),
                ("control_type", 50000), ("class_name", "Static"), ("patterns", [10000]),
                ("toggle", 2), ("toggle", True), ("toggle", None), ("focusable", False),
                ("name", "Сменить уровень"), ("native_window_handle", 0)):
                changed = deepcopy(current); changed["nodes"][-1][field] = value
                with self.subTest(reader=reader, field=field), self.assertRaises(ValueError):
                    reader(changed, 4242)

    def test_user_choice_must_be_visible_enabled_and_in_the_requested_state(self):
        toggle_contract(checkbox(), False)
        toggle_contract(checkbox(True), True)
        for field, value in (("enabled", False), ("offscreen", True), ("toggle", 1)):
            changed = checkbox(); changed[field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): toggle_contract(changed, False)

    def test_busy_checkbox_is_observed_but_never_admitted_as_a_user_action(self):
        for reader, local in ((local_tree, True), (game_tree, False),
                              (lambda value, pid: live_tree(value, pid, "assist"), False)):
            current = native(local)
            current["nodes"][-1].update(enabled=False, focusable=False, focused=False)
            node = reader(current, 4242)["1012"]
            self.assertFalse(node["enabled"])
            with self.assertRaises(ValueError): toggle_contract(node, False)
            current["nodes"][-1]["enabled"] = True
            with self.assertRaises(ValueError): reader(current, 4242)

    def test_feedback_actions_keep_the_actual_transport_defaults_and_reject_other_arguments(self):
        for operation in ("toggle", "focus"):
            actual = dict(op=operation, id="1012", text="", number=0)
            feedback_action(actual, operation)
            for field, value in (("op", "invoke"), ("id", "1006"), ("text", "changed"),
                                 ("number", 1), ("number", False), ("extra", 0)):
                with self.subTest(operation=operation, field=field), self.assertRaises(ValueError):
                    feedback_action(dict(actual, **{field:value}), operation)
            for field in actual:
                missing = dict(actual); del missing[field]
                with self.subTest(operation=operation, missing=field), self.assertRaises(ValueError):
                    feedback_action(missing, operation)

    def test_space_must_belong_to_the_same_focused_owned_checkbox(self):
        stage = dict(pid=4242, panel_hwnd=1000)
        before, after = (stage, {"1012": checkbox()}), (dict(stage), {"1012": checkbox(True)})
        event = dict(pid=4242, panel_hwnd=1000, child_hwnd=21012, key=0x20, scan=57,
            keydown_lparam=1 | (57 << 16), keyup_lparam=1 | (57 << 16) | (1 << 30) | (1 << 31),
            message="WM_KEYDOWN/WM_KEYUP", physical=False)
        keyboard_contract(event, before, after)
        for field, value in (("pid", 1), ("panel_hwnd", 2), ("child_hwnd", 3), ("key", 0x51),
            ("scan", 16), ("keydown_lparam", 1), ("keyup_lparam", 1), ("physical", True)):
            with self.subTest(field=field), self.assertRaises(ValueError):
                keyboard_contract(dict(event, **{field:value}), before, after)
        for value in (False, None):
            changed = deepcopy(before); changed[1]["1012"]["focused"] = value
            with self.assertRaises(ValueError): keyboard_contract(event, changed, after)

    def test_quiet_history_keeps_actual_score_and_requires_its_own_exact_hints_plan(self):
        expected = [attempt(6), attempt(7)]
        rows = [row(index + 1, value) for index, value in enumerate(expected)]
        binding = adaptive_binding()
        binding.update(start=0, end=211680, speed=70, ceiling=2, level=2,
                       assigned=[False] + [True] * 8, hints=False)
        for item in rows:
            item["fields"][7] = sha256(adaptive_plan(binding)).hexdigest()
            item["fields"][11] = "0"
        validate_rows(rows, expected, hints=False)
        for field, value in ((7, row(2, expected[1])["fields"][7]), (11, "1"),
                              (13, "8"), (18, "999"), (20, "100.00"), (22, GAIN)):
            changed = deepcopy(rows); changed[1]["fields"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                validate_rows(changed, expected, hints=False)
        with self.assertRaises(ValueError): validate_rows(rows, expected, hints=True)


if __name__ == "__main__":
    unittest.main()
