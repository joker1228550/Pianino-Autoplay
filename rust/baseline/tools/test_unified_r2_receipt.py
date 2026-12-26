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


def learning_fixture():
    nodes = navigation_fixture()
    for identity in (*reader.LEARNING, *reader.LEARNING_TABS,
                     "learning.exercise.choose", "learning.exercise.start", "learning.exercise.pause",
                     "learning.exercise.stop", "learning.exercise.hand", "learning.exercise.speed",
                     "learning.exercise.target", "learning.exercise.count"):
        nodes[identity] = dict(offscreen=False, bounds_empty=False, selected=identity == "learning.tab.exercises")
    return nodes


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
    def test_game_and_p09_navigation_actions_must_be_visible_below_the_header(self):
        for pane, labels in (
            ("review", {"game.acapella": "Настроить игру и акапеллу", "game.inspect": "Что изменилось",
                        "game.back": "Назад в Студию"}),
            ("settings", {"p09.calibration": "Калибровка", "p09.live": "Запуск в игре",
                          "p09.back": "Назад или отмена"}),
        ):
            nodes = {"pianino.studio": dict(offscreen=False, bounds_empty=False, bounds=[28, 51, 1280, 720])}
            for index, (identity, label) in enumerate(labels.items()):
                nodes[identity] = dict(name=label, control_type=50000, patterns=[10000], enabled=True,
                                       offscreen=False, bounds_empty=False, bounds=[60 + 250 * index, 129, 180, 34])
            reader.game_navigation_screen(nodes, pane=pane)
            for identity in labels:
                missing = copy.deepcopy(nodes)
                del missing[identity]
                with self.subTest(pane=pane, missing=identity), self.assertRaises(ValueError):
                    reader.game_navigation_screen(missing, pane=pane)
                for field, value in (("offscreen", True), ("bounds_empty", True), ("enabled", False),
                                     ("name", "Другая команда"), ("patterns", []), ("control_type", 50020),
                                     ("bounds", [60, 66, 180, 34]), ("bounds", [1200, 129, 180, 34])):
                    invalid = copy.deepcopy(nodes)
                    invalid[identity][field] = value
                    with self.subTest(pane=pane, identity=identity, field=field), self.assertRaises(ValueError):
                        reader.game_navigation_screen(invalid, pane=pane)
            foreign = copy.deepcopy(nodes)
            foreign["p09.live" if pane == "review" else "game.acapella"] = dict(nodes[next(iter(labels))])
            with self.assertRaises(ValueError):
                reader.game_navigation_screen(foreign, pane=pane)

    def test_game_navigation_keeps_source_ready_and_refuses_input_audio_or_arming(self):
        values = dict.fromkeys(reader.HEADER_PRESERVED_KEYS, 0)
        values.update({"70": 9, "286": 43})
        before = dict(phase="Ready", values=values, keyboard_virtual=0, skill={"400": -1, "401": 0},
                      header_runtime=dict(sound_open=0, sound_phase=0, volume=65, remembered_output=0))
        settings = copy.deepcopy(before)
        runtime = dict.fromkeys((str(key) for key in reader.GAME_METRICS), 0)
        runtime.update({"100": 1, "101": 1, "111": 9, "125": -1, "132": -1, "135": 100,
                        "136": 20, "137": 63, "139": 1, "143": 18, "146": -1, "152": 56})
        settings["game_runtime"] = runtime
        reader.game_navigation_state(before, settings, pane="settings")
        returned = copy.deepcopy(settings)
        returned["game_runtime"].update({"100": 0, "101": 0})
        returned["game_runtime"].update({str(key): -1 for key in reader.GAME_METRICS if key >= 129})
        reader.game_navigation_state(before, returned, pane="studio")
        for group, key, value in ((None, "phase", "Playing"), (None, "keyboard_virtual", 1),
                                  ("values", "0", 1), ("values", "43", 1), ("values", "981", 1),
                                  ("values", "70", 8), ("values", "286", 44), ("skill", "400", 3),
                                  ("header_runtime", "sound_phase", 2), ("header_runtime", "remembered_output", 1),
                                  ("game_runtime", "106", 1), ("game_runtime", "108", 2),
                                  ("game_runtime", "110", 1), ("game_runtime", "129", 2),
                                  ("game_runtime", "130", 1), ("game_runtime", "132", 1),
                                  ("game_runtime", "140", 1), ("game_runtime", "141", 1),
                                  ("game_runtime", "146", 0), ("game_runtime", "153", 1)):
            invalid = copy.deepcopy(settings)
            (invalid if group is None else invalid[group])[key] = value
            with self.subTest(group=group, key=key), self.assertRaises(ValueError):
                reader.game_navigation_state(before, invalid, pane="settings")

    def test_game_navigation_preserves_profile_library_and_original_source_bytes(self):
        original = dict(settings=dict.fromkeys(reader.GAME_PROFILE_FILES), assist=None, p09_files={},
                        source=dict(bytes=len(reader.fixture_bytes()), sha256=sha256(reader.fixture_bytes()).hexdigest()),
                        library=dict(bytes=20, sha256="5" * 64))
        report = dict(before=original, after=copy.deepcopy(original))
        reader.game_navigation_storage(report)
        for key, value in (("assist", dict(bytes=30, sha256="1" * 64)),
                           ("p09_files", {"acapella.v1": dict(bytes=30, sha256="2" * 64)}),
                           ("source", dict(bytes=10, sha256="3" * 64)),
                           ("library", dict(bytes=20, sha256="4" * 64))):
            invalid = copy.deepcopy(report)
            invalid["after"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                reader.game_navigation_storage(invalid)
        invalid = copy.deepcopy(report)
        invalid["after"]["settings"]["preparation-settings.v1"] = dict(bytes=20, sha256="6" * 64)
        with self.assertRaises(ValueError):
            reader.game_navigation_storage(invalid)

    def test_game_navigation_allows_only_the_six_ordinary_actions_in_observed_order(self):
        commands, stages = [], {"game-before": dict(command=1)}
        for index, (label, identity, step) in enumerate(reader.GAME_ACTIONS):
            ordinal = 2 + 2 * index
            commands.append(dict(label=label, ordinal=ordinal, request=dict(op="invoke", id=identity)))
            commands.append(dict(label=step + "-snapshot", ordinal=ordinal + 1, request=dict(op="snapshot")))
            stages[step] = dict(command=ordinal + 1)
        reader.game_navigation_order(commands, stages)
        for identity in ("p09.target", "p09.arm", "p09.arm-midi", "p09.arm-manual", "p09.preview",
                         "p09.cable-test", "p09.save-profile", "p09.attach", "game.apply", "game.save"):
            invalid = copy.deepcopy(commands)
            invalid[2]["request"]["id"] = identity
            with self.subTest(identity=identity), self.assertRaises(ValueError):
                reader.game_navigation_order(invalid, stages)
        missing = commands[:2] + commands[3:]
        with self.assertRaises(ValueError):
            reader.game_navigation_order(missing, stages)
        wrong_order = copy.deepcopy(stages)
        wrong_order["game-direct-settings"]["command"] = stages["game-review"]["command"] + 1
        with self.assertRaises(ValueError):
            reader.game_navigation_order(commands, wrong_order)

    def test_current_assistance_is_retained_hard_until_an_explicit_expert_preparation(self):
        nodes = {identity: dict(selected=identity == reader.MODES[1]) for identity in reader.MODES}
        current, profile = "studio.assistance.current", "studio.assistance.next-profile"
        for identity, label in ((current, "Сейчас: по моему уровню · предел «Сложный» · 100%"),
                                 (profile, "Следующий профиль: базовый · без оценки")):
            nodes[identity] = dict(name=label, control_type=50020, patterns=[], offscreen=False, bounds_empty=False)
        reader.studio_assistance(nodes, level=3, measured=False)
        nodes[profile]["name"] = "Следующий профиль: измерен · 1.0 нот/с · аккорд 3"
        reader.studio_assistance(nodes, level=3, measured=True)
        with self.assertRaises(ValueError):
            reader.studio_assistance(nodes, level=4, measured=True)
        for identity, key, value in ((current, "name", "Сейчас: по моему уровню · предел «Эксперт» · 100%"),
                                     (current, "name", "Сейчас: по моему уровню · предел «Сложный» · 70%"),
                                     (current, "offscreen", True), (current, "control_type", 50000),
                                     (current, "patterns", [10000]),
                                     (profile, "name", "Сейчас: по моему уровню · предел «Сложный» · 100%")):
            invalid = copy.deepcopy(nodes)
            invalid[identity][key] = value
            with self.subTest(identity=identity, key=key), self.assertRaises(ValueError):
                reader.studio_assistance(invalid, level=3, measured=True)
        nodes[current]["name"] = "Сейчас: по моему уровню · предел «Эксперт» · 100%"
        reader.studio_assistance(nodes, level=4, measured=True)
        with self.assertRaises(ValueError):
            reader.studio_assistance(nodes, level=None, measured=False)
        reader.studio_assistance({}, level=None, measured=False)

    def test_header_cancel_preserves_ready_source_and_never_auditions_or_changes_output(self):
        values = dict.fromkeys(reader.HEADER_PRESERVED_KEYS, 0)
        values.update({"70": 9, "286": 43})
        baseline = dict(phase="Ready", values=values,
                        header_runtime=dict(sound_open=0, sound_phase=0, volume=65, remembered_output=0))
        sound = copy.deepcopy(baseline)
        sound["header_runtime"]["sound_open"] = 1
        reader.header_preserves_ready(baseline, sound, sound_open=1)
        returned = copy.deepcopy(baseline)
        returned["header_runtime"]["sound_phase"] = 4
        reader.header_preserves_ready(baseline, returned, sound_open=0)
        for group, key, value in ((None, "phase", "Playing"), ("values", "0", 1),
                                  ("values", "43", 1), ("values", "70", 8),
                                  ("values", "286", 44), ("values", "981", 1),
                                  ("header_runtime", "sound_open", 1), ("header_runtime", "sound_phase", 2),
                                  ("header_runtime", "volume", 64), ("header_runtime", "remembered_output", 1)):
            invalid = copy.deepcopy(returned)
            (invalid if group is None else invalid[group])[key] = value
            with self.subTest(group=group, key=key), self.assertRaises(ValueError):
                reader.header_preserves_ready(baseline, invalid, sound_open=0)

    def test_bell_visit_requires_actual_owned_visible_window_and_the_same_close_target(self):
        owner = dict(pid=42, hwnd=420)
        window = dict(hwnd=421, pid=42, thread=19, owner=420, class_name="Pianino.Neon.Notifications.Center",
                      title="Pianino · Уведомления", visible=True, enabled=True, owner_enabled=True,
                      client=[640, 560], dpi=96)
        visit = dict(opened=window, before_close=copy.deepcopy(window), closed_hwnd=421,
                     close_message="WM_CLOSE", close_result=0, visible_after=False, remaining_windows=[])
        reader.header_notification_visit(visit, owner)
        for key, value in (("hwnd", 420), ("pid", 43), ("owner", 422), ("visible", False),
                           ("class_name", "Pianino.Neon.Notifications.Toast"), ("title", "Другое окно"),
                           ("client", [1, 1]), ("dpi", 120)):
            invalid = copy.deepcopy(visit)
            invalid["opened"][key] = value
            invalid["before_close"][key] = value
            with self.subTest(window_key=key), self.assertRaises(ValueError):
                reader.header_notification_visit(invalid, owner)
        for key, value in (("closed_hwnd", 420), ("close_message", "WM_COMMAND"),
                           ("visible_after", True), ("remaining_windows", [421])):
            invalid = copy.deepcopy(visit)
            invalid[key] = value
            with self.subTest(visit_key=key), self.assertRaises(ValueError):
                reader.header_notification_visit(invalid, owner)

    def test_common_header_is_drawn_once_in_the_top_row_and_tracks_playback_readiness(self):
        nodes = {"pianino.studio": dict(offscreen=False, bounds_empty=False, bounds=[28, 51, 880, 520])}
        left = 500
        for identity, label in reader.HEADER_CONTROLS.items():
            top, height = (13, 38) if identity == "workspace.notifications" else (10, 40)
            nodes[identity] = dict(name=label, control_type=50000, patterns=[10000], enabled=True,
                                   offscreen=False, bounds_empty=False, bounds=[left, 51 + top, 100, height])
            left += 110
        reader.workspace_header(nodes, interactive=True)
        playing = copy.deepcopy(nodes)
        for identity in ("workspace.sound", "workspace.controls"):
            playing[identity]["enabled"] = False
        reader.workspace_header(playing, interactive=False)
        with self.assertRaises(ValueError):
            reader.workspace_header(playing, interactive=True)
        for identity, field, value in (("workspace.sound", "name", "Звучание"),
                                        ("workspace.controls", "patterns", []),
                                        ("workspace.notifications", "enabled", False),
                                        ("workspace.sound", "bounds", [500, 115, 100, 40]),
                                        ("workspace.controls", "bounds", [550, 61, 100, 40]),
                                        ("workspace.notifications", "bounds", [850, 64, 100, 38]),
                                        ("workspace.notifications", "offscreen", True)):
            invalid = copy.deepcopy(nodes)
            invalid[identity][field] = value
            with self.subTest(identity=identity, field=field), self.assertRaises(ValueError):
                reader.workspace_header(invalid, interactive=True)
        for identity in ("studio.sound", "studio.controls"):
            invalid = dict(nodes)
            invalid[identity] = dict(nodes["workspace.sound"])
            with self.subTest(legacy=identity), self.assertRaises(ValueError):
                reader.workspace_header(invalid, interactive=True)

    def test_result_action_is_exclusive_and_requires_the_exact_earned_finished_stage(self):
        learn = {"studio.learn.fragment": dict(offscreen=False, bounds_empty=False)}
        offer = {"studio.assist.next-level": dict(name="Показать «Эксперт»", enabled=True,
                                                  offscreen=False, bounds_empty=False)}
        earned = dict(step="offer-2-returned", phase="Finished", values={"10": 4})
        reader.result_action(learn)
        for step in ("offer-2-finished", "offer-2-returned", "earned-offer-cancelled"):
            reader.result_action(offer, earned_stage=dict(earned, step=step))
        for nodes in ({}, offer, dict(learn, **offer)):
            with self.subTest(ordinary=nodes), self.assertRaises(ValueError):
                reader.result_action(nodes)
        for nodes in ({}, learn, dict(learn, **offer)):
            with self.subTest(earned=nodes), self.assertRaises(ValueError):
                reader.result_action(nodes, earned_stage=earned)
        for key, value in (("name", "Показать «Сложный»"), ("enabled", False),
                           ("offscreen", True), ("bounds_empty", True)):
            invalid = copy.deepcopy(offer)
            invalid["studio.assist.next-level"][key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                reader.result_action(invalid, earned_stage=earned)
        for key, value in (("step", "finished"), ("step", "offer-1-finished"),
                           ("step", "earned-offer-prepared"), ("phase", "Ready"),
                           ("phase", "Playing"), ("values", {"10": -1}), ("values", {"10": 3})):
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                reader.result_action(offer, earned_stage=dict(earned, **{key: value}))

    def test_wide_reason_captions_are_actual_and_absent_from_narrow_layout(self):
        nodes = learning_fixture()
        reader.learning_reasons(nodes, present=False)
        with self.assertRaises(ValueError):
            reader.learning_reasons(nodes, present=True)
        for identity, name in reader.LEARNING_REASONS.items():
            nodes[identity] = dict(name=name, offscreen=False, bounds_empty=False)
        reader.learning_reasons(nodes, present=True)
        with self.assertRaises(ValueError):
            reader.learning_reasons(nodes, present=False)
        nodes["learning.reason.line.0"]["name"] = "Вы сделали ошибку"
        with self.assertRaises(ValueError):
            reader.learning_reasons(nodes, present=True)

    def test_earned_preview_requires_locked_expert_choice_and_actual_larger_party(self):
        nodes = assist_panel(mode=5, ceiling=4, speed=3)
        nodes["1006"]["name"] = "Подготовить"
        nodes["1004"]["name"] = "«Эксперт»: ваша партия 4 → 8 нот. На старте: ваша партия 8 из 9 нот (88.9%); сопровождение 1 (11.1%)."
        for node in nodes.values():
            node["bounds_empty"] = False
        for control in ("1001", "1002", "1003"):
            nodes[control]["enabled"] = False
        reader.offered_preview(nodes)
        for control, field, value in (("1002", "enabled", True), ("1002", "selection_names", ["Сложный"]),
                                      ("1004", "name", "На старте: ваша партия 4 из 9 нот (44.4%); сопровождение 5 (55.6%)."),
                                      ("1004", "name", "На старте: ваша партия 8 из 9 нот (88.9%); сопровождение 1 (11.1%)."),
                                      ("1004", "name", "«Эксперт»: ваша партия 4 → 8 нот. На старте: ваша партия 8 из 9 нот (88.8%); сопровождение 1 (11.2%)."),
                                      ("1006", "name", "Начать")):
            bad = copy.deepcopy(nodes)
            bad[control][field] = value
            with self.assertRaises(ValueError):
                reader.offered_preview(bad)

    def test_weak_short_take_cannot_create_an_unearned_level_offer(self):
        stage = dict(phase="Finished", values={"10": -1})
        reader.no_unearned_level_offer({}, stage)
        with self.assertRaises(ValueError):
            reader.no_unearned_level_offer({"studio.assist.next-level": {}}, stage)
        for value in (0, 4, None):
            with self.assertRaises(ValueError):
                reader.no_unearned_level_offer({}, dict(phase="Finished", values={"10": value}))

    def test_native_selection_requires_the_exact_name_after_collapse(self):
        result = dict(focused_before_expand=True, after_collapse=True, selection_reads=2,
                      selection_elapsed_ms=100, before_collapse=["Сложный"], after=["Сложный"])
        reader.settled_native_choice(result)
        for key, value in (("focused_before_expand", False), ("after_collapse", False),
                           ("after", ["Новичок"]), ("selection_reads", 1), ("selection_reads", True),
                           ("selection_elapsed_ms", 10001)):
            bad = dict(result)
            bad[key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                reader.settled_native_choice(bad)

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
        expert = raw[:8] + bytes((4,)) + raw[9:]
        reader.persisted_preferences(expert, level=4)
        with self.assertRaises(ValueError):
            reader.persisted_preferences(expert)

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
        reader.actual_size("learning-wide", [1600, 900])
        for size in ([1440, 900], [1600, 520], [1920, 1080]):
            with self.assertRaises(ValueError):
                reader.actual_size("learning-wide", size)
        for size in ([1034, 680], [1280, 720], [880, 680]):
            with self.assertRaises(ValueError):
                reader.actual_size("studio-small", size)
            with self.assertRaises(ValueError):
                reader.actual_size("learning-small", size)

    def test_learning_tabs_need_selected_state_and_actual_exercise_controls(self):
        nodes = learning_fixture()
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
