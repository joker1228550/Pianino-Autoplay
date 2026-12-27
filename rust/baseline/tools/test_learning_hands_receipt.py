"""Portable refusal cases for P03 receipts. Synthetic bytes are not native proof."""
from copy import deepcopy
import unittest

from browser_receipt import png_bytes
from learning_hands_receipt import (ACTIONS, BASE_HANDS, BOUNDARIES, DRAFTS, DRAFT_SETTINGS, END, FLIP,
    NEXT, PREVIOUS, PROCESS, RATE, RETAINED_KEYS, SOURCE_METRICS, STEPS, command_contract, digest,
    exercise_surface, fixture_bytes, key_contract, note_data, observation_order,
    selected_pixels, source_contract, settings_surface, navigation_surface)
from score_fragment_receipt import stale_refusal


def action(label, op, identity):
    request = dict(op=op)
    if op in ("bind", "bind-native-settings"):
        request.update(pid=7, hwnd=17 if op == "bind" else 18)
    elif op in ("invoke", "focus", "select-index"):
        request.update(id=identity, text="", number=(2 if label == "replacement-speed" else 1) if op == "select-index" else 0)
    elif op in ("keep", "retained-invoke"):
        request["key"] = RETAINED_KEYS[label]
        if op == "keep": request["id"] = identity
    return dict(label=label, request=request)


def ordered():
    commands, rows, at = [], [], 0
    for step in STEPS:
        target = next(i for i, item in enumerate(ACTIONS) if item[0] == BOUNDARIES[step])
        while at <= target:
            commands.append(action(*ACTIONS[at])); at += 1
        commands.append(dict(label=step+"-snapshot-0", request=dict(op="snapshot")))
        rows.append(dict(step=step, command=len(commands)))
    commands.extend(action(*item) for item in ACTIONS[at:])
    return commands, rows


def scenario():
    commands, rows = ordered()
    for index, row in enumerate(rows):
        step = row["step"]
        prepared = index >= STEPS.index("prepared")
        replaced = index >= STEPS.index("replacement-prepared")
        loaded = index >= STEPS.index(PROCESS+"-studio")
        values = dict.fromkeys((str(k) for k in SOURCE_METRICS), 0)
        values.update({"981": int(prepared), "315": int(not loaded), "70": 9 if loaded else 0,
            "286": 43 if loaded else 0, "316": (273939 if replaced else 332640) if prepared else 232848 if loaded else 0})
        if prepared: values.update({"5": 85 if replaced else 70, "8": 6, "9": 1, "11": 1, "29": 1})
        notes = dict(selected=-1, owner=12 if replaced else 11 if prepared else -1, active=0 if prepared else -1,
            desk=0, range=[0, 0], part=0, speed=0, target=0, count_in=0, hands=None,
            assigned=BASE_HANDS.copy() if prepared else None)
        if step in DRAFTS:
            selected, hands, _, part, end = DRAFTS[step]
            speed, target, count_in = DRAFT_SETTINGS[step]
            notes.update(selected=selected, hands=hands.copy(), part=part, range=[0, end], desk=2,
                speed=speed, target=target, count_in=count_in)
        row.update(values=values, notes=notes, phase="Ready", game_open=0,
            document_metrics={"18": 0, "19": 0}, project_sha256=digest(fixture_bytes()))
    return commands, rows, {r["step"]: r for r in rows}


def surface(selected=1, hands=None, count=9):
    hands = BASE_HANDS if hands is None else hands
    pitch, start, end = note_data(selected)
    hand, other = ("правая", "левая") if hands[selected] else ("левая", "правая")
    help_text = (f"Нота {selected+1} из {count}: {pitch}, {start/RATE:.3f}–{end/RATE:.3f} с исходной партии; рука: {hand}. "
        "Стрелки вверх и вниз выбирают ноту. Enter или пробел на кнопке смены руки меняет её только в упражнении. "
        "Исходная попытка сохраняется; запуск — отдельно.")
    nodes = {"learning.tab.exercises": dict(selected=True)}
    for identity, enabled, name in ((PREVIOUS, selected > 0, "Предыдущая нота"),
            (NEXT, selected+1 < count, "Следующая нота"), (FLIP, True, f"{pitch} · {hand} → {other}")):
        nodes[identity] = dict(control_type=50000, patterns=[10000], enabled=enabled, offscreen=False,
            focusable=True, focused=True, name=name, help=help_text)
    return nodes


class LearningHandsControls(unittest.TestCase):
    def test_each_action_names_the_selected_source_note_and_current_hand(self):
        for step, (selected, hands, count, _, _) in DRAFTS.items():
            nodes = surface(selected, hands, count)
            exercise_surface(nodes, selected, hands, count)
        nodes = surface()
        for identity, key, value in ((FLIP, "name", "C4 · левая → правая"),
                (FLIP, "help", nodes[FLIP]["help"].replace("0.500", "0.714")),
                (PREVIOUS, "name", "↑"), (NEXT, "focusable", False), (FLIP, "patterns", []),
                (FLIP, "offscreen", True)):
            bad = deepcopy(nodes); bad[identity][key] = value
            with self.subTest(identity=identity, key=key), self.assertRaises(ValueError):
                exercise_surface(bad, 1, BASE_HANDS)
        for selected, identity in ((0, PREVIOUS), (8, NEXT)):
            bad = surface(selected); bad[identity]["enabled"] = True
            with self.subTest(selected=selected), self.assertRaises(ValueError): exercise_surface(bad, selected, BASE_HANDS)

    def test_note_draft_changes_do_not_change_the_source_assignment_or_take(self):
        _, _, rows = scenario()
        source_contract(rows)
        for step in ("whole", "flipped", "keyboard-flipped", "profile", "source-returned", "reopened", "stale-refused",
                "settings-away", "settings-returned", "studio-away", "studio-returned"):
            for field, value in (("owner", 99), ("assigned", [1]*9), ("active", 1)):
                bad = deepcopy(rows); bad[step]["notes"][field] = value
                with self.subTest(step=step, field=field), self.assertRaises(ValueError): source_contract(bad)
        bad = deepcopy(rows)
        for step in ("replacement-prepared", "stale-refused", "source-final"): bad[step]["notes"]["owner"] = 11
        with self.assertRaises(ValueError): source_contract(bad)

    def test_source_score_cue_document_speed_and_transport_must_all_remain_unchanged(self):
        _, _, rows = scenario()
        for metric, value in (("0", 1), ("1", 1), ("20", 1), ("43", 1), ("5", 100), ("316", 332641)):
            bad = deepcopy(rows); bad["keyboard-flipped"]["values"][metric] = value
            with self.subTest(metric=metric), self.assertRaises(ValueError): source_contract(bad)
        for field, value in (("phase", "Playing"), ("game_open", 1), ("project_sha256", "0"*64),
                ("document_metrics", {"18": 1, "19": 1})):
            bad = deepcopy(rows); bad["flipped"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): source_contract(bad)

    def test_local_cursor_hands_range_and_return_are_independently_checked(self):
        _, _, rows = scenario()
        for step, field, value in (("second", "selected", 0), ("flipped", "hands", BASE_HANDS),
                ("keyboard-restored", "hands", DRAFTS["keyboard-flipped"][1]), ("wide-note", "selected", 1),
                ("returned-exercise", "hands", BASE_HANDS), ("reopened", "hands", BASE_HANDS),
                ("source-returned", "desk", 2), ("replacement-prepared", "range", [0, END]),
                ("flipped", "part", 0), ("second", "count_in", 1)):
            bad = deepcopy(rows); bad[step]["notes"][field] = value
            with self.subTest(step=step, field=field), self.assertRaises(ValueError): source_contract(bad)

    def test_navigation_preserves_manual_tempo_target_count_and_cursor_until_explicit_replacement(self):
        _, _, rows = scenario()
        source_contract(rows)
        for step in ("settings-returned", "settings-stale-refused", "studio-returned", "studio-stale-refused",
                "reopened", "back-stale-refused", "escape-ready", "escape-returned", "escape-stale-refused",
                "replacement-choices"):
            for field, value in (("selected", 0), ("hands", BASE_HANDS), ("part", 0), ("range", [0, 176400]),
                    ("speed", 70), ("target", 0), ("count_in", 0)):
                bad = deepcopy(rows); bad[step]["notes"][field] = value
                with self.subTest(step=step, field=field), self.assertRaises(ValueError): source_contract(bad)
        for step in ("replacement-prepared", "stale-refused"):
            for field, value in (("selected", 8), ("target", 100), ("count_in", 1),
                    ("hands", DRAFTS["reopened"][1])):
                bad = deepcopy(rows); bad[step]["notes"][field] = value
                with self.subTest(step=step, field=field), self.assertRaises(ValueError): source_contract(bad)

    def test_displayed_draft_settings_are_checked_independently_of_hidden_metrics(self):
        nodes = {name: dict(control_type=50000, patterns=[10000], enabled=True, offscreen=False, name=label)
            for name, label in (("learning.exercise.speed", "Темп: 85%"),
                ("learning.exercise.target", "Цель: 100%"), ("learning.exercise.count", "Отсчёт: 3 секунды"))}
        settings_surface(nodes, 85, 100, 1)
        for identity, field, value in (("learning.exercise.speed", "name", "Темп: 70%"),
                ("learning.exercise.target", "name", "Цель: выкл."),
                ("learning.exercise.count", "name", "Отсчёт: выкл."),
                ("learning.exercise.count", "enabled", False)):
            bad = deepcopy(nodes); bad[identity][field] = value
            with self.subTest(identity=identity, field=field), self.assertRaises(ValueError):
                settings_surface(bad, 85, 100, 1)

    def test_hidden_draft_has_no_learning_actions_in_settings_or_studio(self):
        for step, selected, target in (("settings-away", "navigation.settings", "settings.appearance"),
                ("studio-away", "studio.mode.semi", "studio.play")):
            nodes = {identity: dict(control_type=50000, patterns=[10000], enabled=True, offscreen=False,
                selected=identity == selected) for identity in (selected, target)}
            navigation_surface(nodes, step)
            bad = deepcopy(nodes); bad[FLIP] = surface()[FLIP]
            with self.subTest(step=step), self.assertRaises(ValueError): navigation_surface(bad, step)
            bad = deepcopy(nodes); bad[selected]["selected"] = False
            with self.subTest(step=step), self.assertRaises(ValueError): navigation_surface(bad, step)

    def test_native_actions_and_snapshots_are_bound_to_their_real_boundary(self):
        commands, rows, _ = scenario()
        command_contract(commands)
        observation_order(rows, commands)
        for label, field, value in (("flip-note", "id", "learning.exercise.start"),
                ("replacement-speed", "number", 1), ("keep-old-hand", "key", "another"),
                ("stale-settings-hand", "key", "old-hand"), ("stale-back-hand", "key", "studio-hand"),
                ("stale-escape-hand", "key", "back-hand"),
                ("navigate-studio", "id", "learning.back")):
            bad = deepcopy(commands); next(r for r in bad if r["label"] == label)["request"][field] = value
            with self.subTest(label=label), self.assertRaises(ValueError): command_contract(bad)
        bad = deepcopy(rows)
        next(r for r in bad if r["step"] == "flipped")["command"] = next(r for r in rows if r["step"] == "second-again")["command"]
        with self.assertRaises(ValueError): observation_order(bad, commands)

    def test_owned_keys_require_exact_owner_count_and_preceding_observation(self):
        _, _, rows = scenario()
        keys = [("note-down", 40, "focused"), ("note-space", 32, "keyboard-next"),
            ("note-up", 38, "keyboard-flipped"), ("note-enter", 13, "keyboard-previous"),
            *(("last-note-"+str(i), 40, "keyboard-restored") for i in range(2, 9)),
            ("leave-escape", 27, "escape-ready")]
        report = dict(owned_keys=[dict(label=label, key=key, process=PROCESS, pid=7, hwnd=17,
            command=rows[step]["command"], physical=False,
            messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]) for label, key, step in keys])
        owner = dict(pid=7, hwnd=17)
        key_contract(report, rows, owner)
        for field, value in (("hwnd", 18), ("pid", 8), ("command", 1), ("key", 65), ("physical", True)):
            bad = deepcopy(report); bad["owned_keys"][0][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): key_contract(bad, rows, owner)
        bad = deepcopy(report); bad["owned_keys"].append(deepcopy(bad["owned_keys"][-1]))
        with self.assertRaises(ValueError): key_contract(bad, rows, owner)

    def test_stale_action_must_refuse_as_element_unavailable(self):
        reply = dict(ok=False, hresult=-2147220991, error="System.Windows.Automation.ElementNotAvailableException")
        stale_refusal(reply)
        for field, value in (("ok", True), ("hresult", -2147220992), ("error", "System.NullReferenceException")):
            bad = dict(reply); bad[field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): stale_refusal(bad)

    def test_actual_selected_note_outline_is_required_at_compact_and_wide_sizes(self):
        for width, height, card_x, card_y, card_width, selected in ((880, 520, 24, 228, 832, 1),
                (1366, 768, 208, 304, 1134, 8)):
            nodes = {"pianino.studio": dict(bounds=[20, 20, width, height]),
                "learning.material": dict(bounds=[20+card_x+14, 20+card_y+3, card_width-320, 30])}
            rgb = bytearray(value for i in range(width*height) for value in (i % 113, i % 79, i % 53))
            short = height < 680
            left, top, span = card_x+40, card_y+(119 if short else 135), card_width-56
            tall = height-94-(38 if short else 76)-top-12
            _, start, _ = note_data(selected)
            x = left+start*span//END
            y = top+tall-4-24*(tall-8)//48
            for yy in (y-4, y-3):
                for xx in range(x, x+4): rgb[(yy*width+xx)*3:(yy*width+xx)*3+3] = bytes((243, 246, 255))
            raw = png_bytes(width, height, rgb)
            selected_pixels(raw, (width, height), nodes, selected)
            with self.assertRaises(ValueError): selected_pixels(raw, (width, height), nodes, 0)
            for yy in (y-4, y-3):
                for xx in range(x, x+4): rgb[(yy*width+xx)*3:(yy*width+xx)*3+3] = b"\0\0\0"
            with self.assertRaises(ValueError): selected_pixels(png_bytes(width, height, rgb), (width, height), nodes, selected)


if __name__ == "__main__": unittest.main()
