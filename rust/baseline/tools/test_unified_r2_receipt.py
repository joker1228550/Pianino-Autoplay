"""Refuse incomplete design routes and inflated scope in detached R2 readback.

These are reader controls, not native UI observations or product acceptance.
"""
import copy
from hashlib import sha256
import unittest

import unified_r2_receipt as reader
from test_assist_owner_receipt import panel as assist_panel


def navigation_fixture():
    return {identity: dict(name=label + (" · выбран" if identity == "navigation.studio" else ""),
                          selected=identity == "navigation.studio", offscreen=False, bounds_empty=False)
            for identity, label in reader.NAVIGATION.items()}


def short_take_fixture():
    # Refusal-control data only. Native proof never imports this test module.
    plan = reader.fixture_plan()
    plan.update(level=3, ceiling=3, offset_ms=20.125)
    plan["phrases"] = [dict(start=0, end=9, level=3)]
    for target in plan["targets"]:
        target["human"] = target["id"] in (1, 3, 5, 7)
    owner = dict(pid=42, hwnd=420)
    events, strikes = [], []
    for identity, ms in zip((1, 3, 5), (496, 1696, 2896)):
        frame = ms * 441 // 10
        events.append(dict(attack_id=identity, grade=0, actual_pitch=60, actual_frame=frame))
        strikes.append(dict(**owner, physical=False, planned_ms=ms, message="WM_KEYDOWN/WM_KEYUP",
            key=0x54, scan=20, keydown_lparam=1 | (20 << 16), keyup_lparam=1 | (20 << 16) | (3 << 30),
            before_frame=frame, after_frame=frame+1))
    events.append(dict(attack_id=7, grade=3, actual_pitch=None, actual_frame=None))
    context = dict(source=sha256(reader.fixture_bytes()).digest(),
        input=bytes.fromhex("4346133236e78577722e467a4af2d9b8fae45773a2a60df0d42ae54606b9d038"))
    return dict(context=context, snapshot=dict(plan=plan, outcome=1, events=events)), strikes, owner


class ReadbackRefusals(unittest.TestCase):
    def test_unmapped_manual_cannot_silently_change_mode_or_hide_its_reason(self):
        nodes = navigation_fixture()
        for identity in (*reader.MODES, "studio.learn.fragment", "studio.play", "studio.pause", "studio.stop", "screen.status"):
            nodes[identity] = dict(offscreen=False, bounds_empty=False, selected=identity == reader.MODES[0])
        nodes["screen.status"]["name"] = "Для ноты нет клавиши. Проверьте раскладку"
        reader.manual_unmapped(nodes)
        for identity, field, value in ((reader.MODES[2], "selected", True),
                                        ("screen.status", "offscreen", True),
                                        ("screen.status", "name", "Готово")):
            bad = copy.deepcopy(nodes)
            bad[identity][field] = value
            with self.assertRaises(ValueError):
                reader.manual_unmapped(bad)

    def test_unmapped_manual_refusal_preserves_source_and_never_prepares_or_starts(self):
        before = dict(phase="Ready", values={"0": 0, "43": 0, "70": 9, "286": 43, "981": 0},
                      review={"18": 0, "19": 0}, keyboard_virtual=0)
        reader.manual_refusal_preserves_source(before, before)
        for group, key, value in (("values", "0", 1), ("values", "43", 1), ("values", "70", 8),
                                  ("values", "286", 44), ("values", "981", 1),
                                  ("review", "18", 1), ("review", "19", 1),
                                  (None, "phase", "Playing"), (None, "keyboard_virtual", 1)):
            after = copy.deepcopy(before)
            (after if group is None else after[group])[key] = value
            with self.subTest(group=group, key=key), self.assertRaises(ValueError):
                reader.manual_refusal_preserves_source(before, after)

    def test_measured_preview_cannot_revert_to_generic_eight_note_assignment(self):
        nodes = assist_panel(mode=5, ceiling=3, speed=3)
        nodes["1006"]["name"] = "Подготовить"
        reader.prepared_preview(nodes, 5, 3, 3)
        with self.assertRaises(ValueError):
            reader.prepared_preview(nodes, 5, 3, 3, measured=True)
        nodes["1004"]["name"] = "На старте: ваша партия 4 из 9 нот (44.4%); сопровождение 5 (55.6%)."
        self.assertEqual(reader.prepared_preview(nodes, 5, 3, 3, measured=True)["human"], 4)
        for key, value in (("1006", "Начать"), ("1004", "На старте: ваша партия 4 из 9 нот (44.5%); сопровождение 5 (55.5%).")):
            bad = copy.deepcopy(nodes)
            bad[key]["name"] = value
            with self.assertRaises(ValueError):
                reader.prepared_preview(bad, 5, 3, 3, measured=True)

    def test_persistent_preferences_require_exact_choice_and_confirmed_skill_bytes(self):
        profile = reader.skill_fixture()
        raw = b"PNASST1\0" + bytes((3, 0, 100, 1)) + len(profile).to_bytes(4, "little") + profile
        reader.persisted_preferences(raw)
        for index in (0, 8, 9, 10, 11, 12, len(raw)-1):
            bad = bytearray(raw)
            bad[index] ^= 1
            with self.subTest(index=index), self.assertRaises(ValueError):
                reader.persisted_preferences(bad)
        with self.assertRaises(ValueError):
            reader.persisted_preferences(raw + b" ")

    def test_empty_home_is_ready_only_with_the_actual_absent_training_sentinels(self):
        self.assertTrue(reader.review_ready(0, -1, -1))
        for page, busy in ((0, 0), (-1, 0), (0, -1), (-1, 1)):
            with self.subTest(page=page, busy=busy):
                self.assertFalse(reader.review_ready(0, page, busy))
        self.assertFalse(reader.review_ready(0, -1, -1, requested_page=0))

    def test_prepared_training_must_exist_and_be_idle_on_the_requested_page(self):
        for page in range(5):
            self.assertTrue(reader.review_ready(1, page, 0))
            self.assertTrue(reader.review_ready(1, page, 0, requested_page=page))
            self.assertFalse(reader.review_ready(1, page, 1))
            self.assertFalse(reader.review_ready(1, page, 0, requested_page=(page + 1) % 5))
        for training, page, busy in ((1, -1, -1), (1, -1, 0), (1, 5, 0),
                                     (2, 0, 0), (-1, -1, -1), (True, 0, 0), (0, -1, None)):
            with self.subTest(training=training, page=page, busy=busy):
                self.assertFalse(reader.review_ready(training, page, busy))

    def test_learning_cannot_be_hidden_or_replaced_by_settings(self):
        source = navigation_fixture()
        reader.navigation(source)
        for mutation in ("missing", "hidden", "wrong_label"):
            nodes = copy.deepcopy(source)
            if mutation == "missing":
                del nodes["navigation.learning"]
            elif mutation == "hidden":
                nodes["navigation.learning"]["offscreen"] = True
            else:
                nodes["navigation.learning"]["name"] = "Настройки"
            with self.assertRaises(ValueError):
                reader.navigation(nodes)

    def test_unapproved_ninth_permanent_destination_is_not_silently_accepted(self):
        nodes = navigation_fixture()
        nodes["navigation.extra"] = dict(name="Ещё", offscreen=False, bounds_empty=False)
        with self.assertRaises(ValueError):
            reader.navigation(nodes)

    def test_three_labels_alone_do_not_establish_selected_mode(self):
        nodes = {identity: dict(selected=identity == reader.MODES[1]) for identity in reader.MODES}
        reader.selected_mode(nodes, reader.MODES[1])
        for identity in reader.MODES:
            changed = copy.deepcopy(nodes)
            del changed[identity]["selected"]
            with self.assertRaises(ValueError):
                reader.selected_mode(changed, reader.MODES[1])
        nodes[reader.MODES[0]]["selected"] = True
        with self.assertRaises(ValueError):
            reader.selected_mode(nodes, reader.MODES[1])

    def test_semiauto_cannot_omit_personal_skill_entry(self):
        nodes = navigation_fixture()
        for identity in (*reader.MODES, "studio.learn.fragment", "studio.play", "studio.pause", "studio.stop",
                         "studio.skill.assess", "studio.skill.setup", "studio.skill.review"):
            nodes[identity] = dict(offscreen=False, bounds_empty=False)
        reader.main_screen(nodes, semi=True)
        del nodes["studio.skill.assess"]
        with self.assertRaises(ValueError):
            reader.main_screen(nodes, semi=True)

    def test_software_proof_never_turns_into_physical_or_full_acceptance(self):
        report = dict(schema=reader.SCHEMA, execution_completed=True, **dict.fromkeys(reader.FALSE_FLAGS, False))
        reader.acceptance_flags(report)
        for key in (*reader.FALSE_FLAGS, "execution_completed", "schema"):
            changed = dict(report)
            changed[key] = True if key in reader.FALSE_FLAGS else False
            with self.assertRaises(ValueError):
                reader.acceptance_flags(changed)

    def test_raised_window_minimum_cannot_be_reported_as_compact_pass(self):
        reader.actual_size("studio-small", [880, 520])
        reader.actual_size("learning-small", [880, 520])
        reader.actual_size("studio", [1280, 720])
        for size in ([1034, 680], [1280, 720], [880, 680]):
            with self.assertRaises(ValueError):
                reader.actual_size("studio-small", size)
            with self.assertRaises(ValueError):
                reader.actual_size("learning-small", size)

    def test_learning_tabs_need_selected_state_and_actual_exercise_controls(self):
        nodes = navigation_fixture()
        for identity in (*reader.LEARNING, *reader.LEARNING_TABS,
                         "learning.exercise.choose", "learning.exercise.start", "learning.exercise.pause",
                         "learning.exercise.stop", "learning.exercise.hand", "learning.exercise.speed",
                         "learning.exercise.target", "learning.exercise.count"):
            nodes[identity] = dict(offscreen=False, bounds_empty=False,
                                  selected=identity == "learning.tab.exercises")
        reader.learning_screen(nodes)
        for identity in ("learning.tab.exercises", "learning.exercise.choose", "learning.exercise.start"):
            incomplete = copy.deepcopy(nodes)
            del incomplete[identity]
            with self.assertRaises(ValueError):
                reader.learning_screen(incomplete)
        nodes["learning.tab.profile"]["selected"] = True
        with self.assertRaises(ValueError):
            reader.learning_screen(nodes)

    def test_selected_profile_label_does_not_hide_an_unchanged_generic_plan(self):
        detail, strikes, owner = short_take_fixture()
        reader.short_attempt(detail, strikes, owner)
        for target in detail["snapshot"]["plan"]["targets"]:
            target["human"] = target["id"] != 0
        with self.assertRaises(ValueError):
            reader.short_attempt(detail, strikes, owner)

    def test_selected_profile_requires_actual_input_digest_and_owned_attack_clock(self):
        for mutation in ("wrong_profile", "wrong_owner", "wrong_clock"):
            detail, strikes, owner = short_take_fixture()
            if mutation == "wrong_profile":
                detail["context"]["input"] = bytes(32)
            elif mutation == "wrong_owner":
                strikes[0]["pid"] += 1
            else:
                strikes[0]["after_frame"] = strikes[0]["before_frame"] - 1
            with self.assertRaises(ValueError):
                reader.short_attempt(detail, strikes, owner)


if __name__ == "__main__":
    unittest.main()
