"""Portable hostile receipt mutations; synthetic cases are not native proof."""
from copy import deepcopy
import unittest

from browser_receipt import png_bytes
from r2_personal_assist_inputs import fixture_bytes, variant_bytes
from score_fragment_receipt import (ACTIONS, BOUNDARIES, CUE, END, FRAGMENT, LEARNING,
    NO_PANE, PROCESS, RATE, SOURCE_METRICS, STEPS, command_contract, compact_pixels, compact_song, digest,
    fragment_surface, input_contract, learning_surface, library_song, observation_order, owned_surface,
    pointer_target, ranges, selection_contract, source_contract, stale_refusal)


def button(enabled=True, focused=False):
    return dict(control_type=50000, patterns=[10000], enabled=enabled,
                offscreen=False, focused=focused, name="Action")


def pane(selected=(-1, -1), speed=100, enabled=True, compact=False):
    prefix = "" if selected == (-1, -1) else f"Начало {selected[0]/RATE:.3f} с, конец {selected[1]/RATE:.3f} с исходной партии. "
    return dict(control_type=50033, patterns=[], enabled=enabled, offscreen=False, focusable=True,
        focused=True, name="Выделите фрагмент" if selected == (-1, -1) else "Фрагмент 00:01.0–00:02.0",
        help=prefix+f"Скорость отображения {speed} %. Стрелки Shift Ctrl+A Escape Enter",
        bounds=[119, 320, 600 if compact else 1000, 80])


def learning(prepared):
    nodes = {"learning.back": button(), "learning.exercise.choose": button(prepared),
        "learning.exercise.start": button(prepared), "learning.tab.exercises": dict(selected=True)}
    if prepared:
        nodes["learning.exercise.whole"] = button()
    else:
        nodes["learning.assist"] = button(focused=True)
        nodes["learning.exercise.setup-required"] = dict(name="Откройте «Настроить помощь», затем выберите фрагмент.")
    return nodes


def action(label, op, identity):
    request = dict(op=op)
    if op in ("bind", "bind-native-settings"): request.update(pid=7, hwnd=17 if op == "bind" else 18)
    elif op in ("invoke", "focus", "range", "select-index"):
        request.update(id=identity, text="", number=1.25 if op == "range" else 1 if op == "select-index" else 0)
    elif op in ("keep", "retained", "retained-invoke"):
        request["key"] = "old-score" if "score" in label else "old-learn"
        if op == "keep": request["id"] = identity
    return dict(label=label, request=request)


def ordered():
    commands, rows, at = [], [], 0
    for step in STEPS:
        target = next(i for i, item in enumerate(ACTIONS) if item[0] == BOUNDARIES[step])
        while at <= target:
            commands.append(action(*ACTIONS[at]))
            at += 1
        commands.append(dict(label=step+"-snapshot-0", request=dict(op="snapshot")))
        rows.append(dict(step=step, command=len(commands)))
    commands.extend(action(*item) for item in ACTIONS[at:])
    return commands, rows


def scenario():
    commands, rows = ordered()
    snapshots = {}
    for index, row in enumerate(rows):
        step = row["step"]
        prepared = index >= STEPS.index("prepared-learning")
        loaded = index >= STEPS.index(PROCESS+"-studio")
        variant = STEPS.index("replaced") <= index < STEPS.index("reopened")
        compact = STEPS.index("reverse-compact") <= index < STEPS.index("source-wide")
        values = dict.fromkeys((str(k) for k in SOURCE_METRICS), 0)
        values.update({"315": int(not loaded), "981": int(prepared),
            "316": (332640 if prepared else 232848) if loaded else 0,
            "286": (44 if variant else 43) if loaded else 0, "70": 9 if loaded else 0})
        if STEPS.index("cued") <= index < STEPS.index("prepared-learning"):
            values["0"] = CUE
        if prepared: values.update({"5": 70, "8": 6, "9": 1, "11": 1, "29": 1})
        row.update(values=values, phase="Ready", game_open=0, document_metrics={"18": 0, "19": 0},
            take_active=0 if prepared else -1, project_sha256=digest(variant_bytes() if variant else fixture_bytes()),
            exercise={"12": 0, "14": 0, "15": 0, "18": 0})
        nodes = {"pianino.studio": dict(process_id=7, native_window_handle=17, parent="", bounds=[20, 20, 880 if compact else 1366, 520 if compact else 768])}
        if step in LEARNING: nodes.update(learning(LEARNING[step]))
        if step not in NO_PANE: nodes[FRAGMENT] = pane(speed=70 if prepared else 100, compact=compact)
        snapshots[row["command"]] = (nodes, "studio", 17)
    by_step = {row["step"]: row for row in rows}
    automatic, draft, reverse, shifted, created = ranges(by_step, snapshots)
    selected = (-1, -1)
    for index, row in enumerate(rows):
        step = row["step"]
        if step == "auto-selected": selected = automatic
        if step == "reverse-selected": selected = reverse
        if step == "keyboard-shifted": selected = shifted
        if step in ("cleared", "replaced"): selected = (-1, -1)
        if step == "keyboard-created": selected = created
        captured = step in ("click-down", "auto-draft", "escape-draft", "reverse-draft")
        preview = {"auto-draft": automatic, "escape-draft": draft, "reverse-draft": reverse}.get(step, selected)
        row["fragment"] = dict(zip((str(k) for k in range(20, 25)), (*selected, int(captured), *preview)))
        nodes = snapshots[row["command"]][0]
        if FRAGMENT in nodes:
            compact = STEPS.index("reverse-compact") <= index < STEPS.index("source-wide")
            nodes[FRAGMENT] = pane(preview, 70 if index >= STEPS.index("prepared-learning") else 100, not captured, compact)
        if LEARNING.get(step): row["exercise"] = {"12": 2, "14": selected[0], "15": selected[1], "18": 70}
    return commands, rows, by_step, snapshots


class ScoreFragmentControls(unittest.TestCase):
    def test_compact_source_switch_requires_its_actual_selection_container(self):
        for number, title in ((43, "Original nine-note exercise"), (44, "Variant nine-note exercise")):
            identity = f"studio.compact.song.{number}"
            nodes = {identity: dict(name=title, control_type=50007, patterns=[10000, 10010, 10017],
                enabled=True, focusable=True, offscreen=False, parent="studio.compact", selection_container="studio.compact")}
            compact_song(nodes, identity)
            for key, value in (("parent", "library.list"), ("selection_container", "library.list"),
                    ("control_type", 50000), ("patterns", [10000]), ("name", "Unknown song"), ("enabled", False)):
                bad = deepcopy(nodes); bad[identity][key] = value
                with self.subTest(number=number, key=key), self.assertRaises(ValueError): compact_song(bad, identity)
            with self.assertRaises(ValueError): compact_song(nodes, f"library.song.{number}")

    def test_library_source_is_an_invokable_selection_item_without_relaxing_buttons(self):
        from score_fragment_receipt import button as require_button
        row = dict(name="Original nine-note exercise", control_type=50007, patterns=[10000, 10010, 10017],
            enabled=True, focusable=True, offscreen=False, parent="library.list", selection_container="library.list")
        nodes = {"library.song.43": row}
        library_song(nodes, "library.song.43")
        with self.assertRaises(ValueError): require_button(nodes, "library.song.43")
        for key, value in (("control_type", 50000), ("patterns", [10010, 10017]), ("enabled", False),
                ("name", "Variant nine-note exercise"), ("parent", "another.list"),
                ("selection_container", "another.list"), ("offscreen", True)):
            bad = deepcopy(nodes); bad["library.song.43"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): library_song(bad, "library.song.43")

    def test_score_is_a_noninvoking_focus_surface_with_source_time_and_speed(self):
        nodes = {FRAGMENT: pane((61740, 123480), 70)}
        fragment_surface(nodes, (61740, 123480), 70)
        for key, value in (("control_type", 50000), ("focusable", False), ("patterns", [10000]),
                ("enabled", False), ("offscreen", True), ("help", "Скорость 100 %.")):
            bad = deepcopy(nodes); bad[FRAGMENT][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): fragment_surface(bad, (61740, 123480), 70)
        bad = deepcopy(nodes); bad[FRAGMENT]["help"] = nodes[FRAGMENT]["help"].replace("1.400", "2.000")
        with self.assertRaises(ValueError): fragment_surface(bad, (61740, 123480), 70)

    def test_source_axis_uses_actual_surface_cursor_duration_and_speed(self):
        _, _, by_step, snapshots = scenario()
        row = by_step["prepared-idle"]
        nodes = snapshots[row["command"]][0]
        self.assertEqual(pointer_target(nodes, row, 40, 70), ((499, 340), 123480))
        moved = deepcopy(row); moved["values"].update({"0": 8*RATE, "316": 20*RATE})
        self.assertEqual(pointer_target(nodes, moved, 10, 70)[1], END)
        bad = deepcopy(nodes); bad[FRAGMENT]["bounds"][2] = 600.5
        with self.assertRaises(ValueError): pointer_target(bad, row, 40, 70)

    def test_click_draft_cancel_and_reopened_source_are_independent(self):
        _, _, by_step, snapshots = scenario()
        selected = selection_contract(by_step, snapshots)
        self.assertEqual(selected["automatic"], [44100, 110250])
        self.assertEqual(selected["reverse_at_70_percent"], [61740, 123480])
        cases = (("click-focused", "20", 0), ("auto-draft", "20", 44100),
            ("auto-selected", "22", 1), ("escape-cancelled", "21", 154350),
            ("reverse-selected", "20", 88200), ("cleared", "21", 100000),
            ("replaced", "20", 82688), ("reopened", "21", 126788))
        for step, key, value in cases:
            bad = deepcopy(by_step); bad[step]["fragment"][key] = value
            with self.subTest(step=step), self.assertRaises(ValueError): selection_contract(bad, snapshots)

    def test_learning_receives_exact_range_without_rounding_to_bars_or_display_time(self):
        _, _, by_step, snapshots = scenario()
        selection_contract(by_step, snapshots)
        for step in ("prepared-learning", "keyboard-learning"):
            for key, value in (("14", 0), ("15", END), ("18", 100), ("12", 3)):
                bad = deepcopy(by_step); bad[step]["exercise"][key] = value
                with self.subTest(step=step, key=key), self.assertRaises(ValueError): selection_contract(bad, snapshots)
        for prepared in (False, True):
            nodes = learning(prepared)
            learning_surface(nodes, prepared)
            nodes["studio.play"] = button()
            with self.assertRaises(ValueError): learning_surface(nodes, prepared)

    def test_no_selection_navigation_may_seek_start_or_edit_the_source(self):
        _, _, by_step, _ = scenario()
        source_contract(by_step)
        for step in ("click-focused", "auto-selected", "escape-cancelled", "auto-learning", "prepared-idle",
                "reverse-draft", "keyboard-learning", "keyboard-returned", "replaced", "reopened"):
            for key, value in (("0", by_step[step]["values"]["0"]+1), ("20", 1), ("43", 1), ("70", 8),
                               ("316", by_step[step]["values"]["316"]+1)):
                bad = deepcopy(by_step); bad[step]["values"][key] = value
                with self.subTest(step=step, key=key), self.assertRaises(ValueError): source_contract(bad)
        for key, value in (("take_active", 1), ("phase", "Playing"), ("project_sha256", "0"*64),
                           ("document_metrics", {"18": 1, "19": 1})):
            bad = deepcopy(by_step); bad["keyboard-learning"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): source_contract(bad)

    def test_exact_actions_and_each_snapshot_keep_their_operation_boundary(self):
        commands, rows, _, _ = scenario()
        command_contract(commands)
        observation_order(rows, commands)
        changed = deepcopy(commands)
        next(r for r in changed if r["label"] == "learn-auto")["request"]["id"] = "studio.play"
        with self.assertRaises(ValueError): command_contract(changed)
        changed = deepcopy(commands)
        next(r for r in changed if r["label"] == "cue-source")["request"]["number"] = 1.26
        with self.assertRaises(ValueError): command_contract(changed)
        changed = deepcopy(rows)
        next(r for r in changed if r["step"] == "escape-cancelled")["command"] = next(r for r in rows if r["step"] == "escape-draft")["command"]
        with self.assertRaises(ValueError): observation_order(changed, commands)

    def test_stale_and_native_owner_checks_refuse_unrelated_failures(self):
        owner = dict(pid=7, hwnd=17)
        nodes = {"pianino.studio": dict(process_id=7, native_window_handle=17, parent="")}
        owned_surface(nodes, owner)
        for key, value in (("process_id", 8), ("native_window_handle", 18), ("parent", "hidden")):
            bad = deepcopy(nodes); bad["pianino.studio"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): owned_surface(bad, owner)
        reply = dict(ok=False, hresult=-2147220991, error="System.Windows.Automation.ElementNotAvailableException")
        stale_refusal(reply)
        for key, value in (("ok", True), ("hresult", -2147220992), ("error", "System.NullReferenceException")):
            bad = dict(reply); bad[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): stale_refusal(bad)

    def test_pointer_and_key_records_must_use_owned_bounds_and_exact_preceding_reads(self):
        _, _, by_step, snapshots = scenario()
        owner = dict(pid=7, hwnd=17)
        rows = (("click-down", 0x201, "cued", 10, 1), ("click-up", 0x202, "click-down", 10, 0),
            ("auto-down", 0x201, "click-focused", 10, 1), ("auto-move", 0x200, "click-focused", 25, 1),
            ("auto-up", 0x202, "auto-draft", 25, 0), ("escape-down", 0x201, "auto-selected", 20, 1),
            ("escape-move", 0x200, "auto-selected", 35, 1),
            ("reverse-down", 0x201, "prepared-idle", 40, 1),
            ("reverse-move", 0x200, "prepared-idle", 20, 1), ("reverse-up", 0x202, "reverse-draft", 20, 0))
        report = dict(pointer=[], owned_keys=[])
        for label, message, before, percent, wp in rows:
            base = by_step["prepared-idle" if label.startswith("reverse") else "cued"]
            point, _ = pointer_target(snapshots[base["command"]][0], base, percent, 70 if label.startswith("reverse") else 100)
            report["pointer"].append(dict(label=label, message=message, point=list(point), wp=wp,
                pid=7, hwnd=17, command=by_step[before]["command"], physical=False))
        for label, key, before in (("escape-draft", 27, "escape-draft"), ("shift-range", 39, "keyboard-focused"),
                ("learn-keyboard", 13, "keyboard-shifted"), ("clear-range", 27, "clear-focused"), ("create-range", 39, "cleared")):
            report["owned_keys"].append(dict(label=label, key=key, process=PROCESS, pid=7, hwnd=17,
                command=by_step[before]["command"], physical=False,
                messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]))
        input_contract(report, by_step, snapshots, owner)
        for key, value in (("hwnd", 18), ("pid", 8), ("command", 1), ("wp", 0), ("physical", True), ("point", [0, 0])):
            bad = deepcopy(report); bad["pointer"][0][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): input_contract(bad, by_step, snapshots, owner)
        bad = deepcopy(report); bad["pointer"].append(deepcopy(report["pointer"][-1]))
        with self.assertRaises(ValueError): input_contract(bad, by_step, snapshots, owner)
        bad = deepcopy(report); bad["owned_keys"][2]["key"] = 32
        with self.assertRaises(ValueError): input_contract(bad, by_step, snapshots, owner)

    def test_compact_pixels_require_both_actual_source_scaled_boundaries(self):
        _, _, by_step, snapshots = scenario()
        row = by_step["reverse-compact"]
        nodes = snapshots[row["command"]][0]
        rgb = bytearray(value for i in range(880*520) for value in (i % 113, i % 79, i % 53))
        for boundary in (219, 339):
            for y in range(300, 380):
                for x in (boundary-1, boundary): rgb[(y*880+x)*3:(y*880+x)*3+3] = bytes((170, 135, 255))
        compact_pixels(png_bytes(880, 520, rgb), nodes, row)
        damaged = bytearray(rgb)
        for y in range(300, 380):
            for x in (338, 339): damaged[(y*880+x)*3:(y*880+x)*3+3] = bytes((0, 0, 0))
        with self.assertRaises(ValueError): compact_pixels(png_bytes(880, 520, damaged), nodes, row)
        with self.assertRaises(ValueError): compact_pixels(png_bytes(880, 520, bytes(880*520*3)), nodes, row)


if __name__ == "__main__":
    unittest.main()
