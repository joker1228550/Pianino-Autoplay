"""Targeted refusal controls for K01 navigation; no native execution claimed."""
from copy import deepcopy
import unittest

from browser_receipt import png_bytes
from search_rehearsal_receipt import (ACTIONS, BOUNDARIES, DESTINATION, DIRTY_REASON, FRAGMENT_HINT, HOME_REASON,
    PREFERENCES, PROCESS, REHEARSAL, STEPS, binding_state, command_contract, compact_pixels, cue_slider,
    keyboard_boundaries, observation_order, owned_surface, refused_open, rehearsal_surface, returned_search,
    auto_fragment_entry, search_surface, source_unchanged, stopped_rehearsal, unprepared_fragment)


def action(label, op, ident):
    request = dict(op=op)
    if op == "bind":
        request.update(pid=7, hwnd=17)
    elif op != "quit":
        request.update(id=ident, text=("дубль" if label == "take-query" else "педаль")
                       if op == "set-value" else "", number=1.25 if op == "range" else 0)
    return dict(label=label, request=request)


def search(query="педаль", enabled=True, reason=None):
    return {
        "controls.find": dict(control_type=50004, patterns=[10002], value=query, value_readonly=False,
                              enabled=True, offscreen=False),
        "controls.open-rehearsal": dict(control_type=50000, patterns=[10000], enabled=enabled,
            offscreen=False, name="Открыть MIDI-репетицию", help=DESTINATION + ". " + (reason or "Вход включается отдельно.")),
        "controls.bind.30": dict(control_type=50000, patterns=[10000], enabled=True, offscreen=False),
    }


def midi(stage=1):
    values = {str(k): 0 for k in REHEARSAL}
    values.update({"60": stage, "71": 1, "72": 1, "76": -1})
    return values


def editor(*, opened=True, dirty=False):
    saved = [113, 114, 115, 80, 82, 83]
    draft = [0] * len(saved) if dirty else saved.copy()
    values = {str(k): 0 for k in PREFERENCES}
    values.update({"120": int(opened), "121": len(saved), "122": saved[0],
        "123": (0 if dirty else len(saved)) if opened else -1,
        "124": -1, "126": draft[0] if opened else -1, "127": len(saved),
        "132": 1, "133": 1, "134": 5, "136": 1, "138": 0, "139": int(dirty)})
    return dict(step="pedal-returned", preferences=values, saved_bindings=saved,
        draft_bindings=draft if opened else None, shortcut_files=[], take_files=[])


def ordered():
    commands, rows, at = [], [], 0
    for step in STEPS:
        target = next(i for i, row in enumerate(ACTIONS) if row[0] == BOUNDARIES[step])
        while at <= target:
            commands.append(action(*ACTIONS[at])); at += 1
        commands.append(dict(label=step + "-snapshot-0", request=dict(op="snapshot")))
        rows.append(dict(step=step, command=len(commands)))
    commands.extend(action(*row) for row in ACTIONS[at:])
    return commands, rows


class SearchRehearsalControls(unittest.TestCase):
    def test_compact_capture_uses_its_own_size_and_decodes_all_pixels(self):
        size = 880 * 520 * 3
        rgb = (bytes(range(256)) * ((size + 255) // 256))[:size]
        image = png_bytes(880, 520, rgb)
        width, height, colors = compact_pixels(image)
        self.assertEqual((width, height), (880, 520))
        self.assertGreaterEqual(colors, 24)
        wrong_size = png_bytes(1080, 720, bytes(1080 * 720 * 3))
        blank = png_bytes(880, 520, bytes(880 * 520 * 3))
        corrupt = bytearray(image); corrupt[-1] ^= 1
        for invalid in (wrong_size, blank, image[:-1], bytes(corrupt)):
            with self.subTest(bytes=len(invalid)), self.assertRaises(ValueError):
                compact_pixels(invalid)

    def test_every_snapshot_matches_the_actual_bound_studio_hwnd_and_pid(self):
        owner = dict(pid=7, hwnd=17)
        nodes = {"pianino.studio": dict(process_id=7, native_window_handle=17, parent="")}
        owned_surface(nodes, owner)
        for key, value in (("process_id", 8), ("native_window_handle", 18),
                           ("native_window_handle", 0), ("parent", "rehearsal")):
            bad = deepcopy(nodes); bad["pianino.studio"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): owned_surface(bad, owner)

    def test_home_and_dirty_results_explain_the_actual_disabled_destination(self):
        for reason in (HOME_REASON, DIRTY_REASON):
            nodes = search(enabled=False, reason=reason)
            search_surface(nodes, "педаль", False, reason)
            for key, value in (("enabled", True), ("offscreen", True), ("help", reason),
                               ("patterns", []), ("name", "Начать запись")):
                bad = deepcopy(nodes); bad["controls.open-rehearsal"][key] = value
                with self.subTest(reason=reason, key=key), self.assertRaises(ValueError):
                    search_surface(bad, "педаль", False, reason)
        bad = search(); bad["controls.find"]["value"] = "дубль"
        with self.assertRaises(ValueError):
            search_surface(bad, "педаль", True)

    def test_disabled_invoke_requires_the_actual_not_enabled_hresult(self):
        reply = dict(ok=False, error="System.Windows.Automation.ElementNotEnabledException", hresult=-2147220992)
        refused_open(reply)
        for key, value in (("ok", True), ("error", "System.Windows.Automation.ElementNotAvailableException"),
                           ("hresult", -2147220991), ("error", "System.NullReferenceException")):
            changed = dict(reply); changed[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): refused_open(changed)

    def test_stage_one_never_opens_monitor_take_or_playback(self):
        stopped_rehearsal(midi(), 1)
        for key in ("60", "61", "62", "63", "64", "65", "66", "67", "68", "69", "70", "73", "74", "75", "76"):
            bad = midi(); bad[key] += 1
            with self.subTest(metric=key), self.assertRaises(ValueError): stopped_rehearsal(bad, 1)
        bad = midi(); bad["63"] = False
        with self.assertRaises(ValueError): stopped_rehearsal(bad, 1)
        nodes = {"rehearsal.back": dict(control_type=50000, patterns=[10000], enabled=True, offscreen=False,
                     name="К поиску  Esc", help="Вернуться к тому же запросу и выбранному результату поиска."),
                 "rehearsal.status": dict(control_type=50020, name="Выберите порт и канал", offscreen=False)}
        rehearsal_surface(nodes)
        bad = deepcopy(nodes); bad["rehearsal.back"]["name"] = "В студию  Esc"
        with self.assertRaises(ValueError): rehearsal_surface(bad)
        nodes["rehearsal.start"] = dict(control_type=50000, patterns=[10000], enabled=True, offscreen=False)
        with self.assertRaises(ValueError): rehearsal_surface(nodes)

    def test_dirty_draft_live_bindings_and_absent_profile_are_independent(self):
        for opened, dirty in ((True, False), (True, True), (False, False)):
            row = editor(opened=opened, dirty=dirty)
            binding_state(row, row["saved_bindings"], opened=opened, dirty=dirty)
        baseline = editor()["saved_bindings"]
        row = editor(dirty=True)
        mutations = []
        changed = deepcopy(row); changed["saved_bindings"][0] = 0; mutations.append(changed)
        changed = deepcopy(row); changed["draft_bindings"][1] = 114; mutations.append(changed)
        changed = deepcopy(row); changed["draft_bindings"][1] = False; mutations.append(changed)
        changed = deepcopy(row); changed["shortcut_files"] = ["shortcuts.v1"]; mutations.append(changed)
        changed = deepcopy(row); changed["take_files"] = ["Original.take.mid"]; mutations.append(changed)
        changed = deepcopy(row); changed["preferences"]["124"] = 0; mutations.append(changed)
        for bad in mutations:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                binding_state(bad, baseline, opened=True, dirty=True)

    def test_back_preserves_query_cursor_and_exact_draft(self):
        before, after = editor(), editor()
        returned_search(before, after, search())
        for key in ("132", "133", "134", "138", "139"):
            bad = deepcopy(after); bad["preferences"][key] += 1
            with self.subTest(key=key), self.assertRaises(ValueError): returned_search(before, bad, search())
        bad = deepcopy(after); bad["draft_bindings"][0] = 0
        with self.assertRaises(ValueError): returned_search(before, bad, search())
        with self.assertRaises(ValueError): returned_search(before, after, search("дубль"))

    def test_ordinary_enter_is_once_owned_and_cannot_be_followed_by_monitor_invoke(self):
        commands = [action("take-query", "set-value", "controls.find")]
        commands.extend(dict(label=step + "-snapshot-0", request=dict(op="snapshot"))
                        for step in ("take-ready", "take-selected", "take-open"))
        by_step = {name: dict(command=index) for name, index in
                   (("take-ready", 2), ("take-selected", 3), ("take-open", 4))}
        owner = dict(pid=7, hwnd=17)
        keys = [dict(step=step, key=key, process=PROCESS, pid=7, hwnd=17, command=index,
            physical=False, messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]])
            for step, key, index in (("take-down", 40, 2), ("take-enter", 13, 3))]
        keyboard_boundaries(keys, by_step, commands, owner)
        for bad in (keys + [keys[-1]], [keys[0], dict(keys[1], hwnd=18)],
                    [keys[0], dict(keys[1], command=2)]):
            with self.assertRaises(ValueError): keyboard_boundaries(bad, by_step, commands, owner)
        wrong = deepcopy(commands); wrong[3] = action("hidden-monitor", "invoke", "rehearsal.monitor")
        with self.assertRaises(ValueError): keyboard_boundaries(keys, by_step, wrong, owner)

    def test_exact_route_and_observation_boundaries_refuse_hidden_start_and_rebinding(self):
        commands, rows = ordered()
        command_contract(commands)
        observation_order(rows, commands)
        changed = deepcopy(commands)
        next(r for r in changed if r["label"] == "pedal-open-invoke")["request"]["id"] = "rehearsal.start"
        with self.assertRaises(ValueError): command_contract(changed)
        changed = deepcopy(commands)
        next(r for r in changed if r["label"] == "take-query")["request"]["text"] = "педаль"
        with self.assertRaises(ValueError): command_contract(changed)
        changed = [row for row in commands if row["label"] != "confirm-empty-bindings"]
        with self.assertRaises(ValueError): command_contract(changed)
        for index in (5, 17, 23, 27):
            changed = deepcopy(rows); changed[index]["command"] = rows[index - 1]["command"]
            with self.subTest(index=index), self.assertRaises(ValueError): observation_order(changed, commands)

    def test_navigation_preserves_the_exact_ready_source_and_seek_value(self):
        before = dict(phase="Ready", values={"0": 55125, "70": 9, "286": 43, "316": 6},
                      project_sha256="a" * 64, document_metrics={"18": 0, "19": 0})
        source_unchanged(before, deepcopy(before), 55125)
        for key in ("0", "70", "286", "316"):
            changed = deepcopy(before); changed["values"][key] += 1
            with self.subTest(key=key), self.assertRaises(ValueError): source_unchanged(before, changed, 55125)
        nodes = {"studio.seek": dict(control_type=50015, patterns=[10003], enabled=True, offscreen=False,
            range_readonly=False, range=[1.25, 0, 5, 5, 25])}
        cue_slider(nodes)
        for value in (0, 1.25001, float("nan"), True):
            bad = deepcopy(nodes); bad["studio.seek"]["range"][0] = value
            with self.subTest(value=value), self.assertRaises(ValueError): cue_slider(bad)

    def test_unprepared_fragment_requires_explicit_setup_and_returns_the_same_automatic_mode(self):
        def control(enabled=True):
            return dict(control_type=50000, patterns=[10000], enabled=enabled, offscreen=False)
        nodes = {name: control() for name in ("learning.assist", "learning.back")}
        nodes["learning.assist"]["focused"] = True
        nodes.update({name: control(False) for name in ("learning.exercise.choose", "learning.exercise.start")})
        nodes["learning.tab.exercises"] = dict(selected=True)
        nodes["learning.exercise.setup-required"] = dict(control_type=50020, name=FRAGMENT_HINT, offscreen=False)
        unprepared_fragment(nodes)
        for ident, field, value in (("learning.assist", "focused", False),
                ("learning.exercise.start", "enabled", True), ("learning.exercise.choose", "enabled", True),
                ("learning.tab.exercises", "selected", False),
                ("learning.exercise.setup-required", "offscreen", True)):
            bad = deepcopy(nodes); bad[ident][field] = value
            with self.subTest(ident=ident, field=field), self.assertRaises(ValueError): unprepared_fragment(bad)
        bad = deepcopy(nodes); bad["studio.play"] = control()
        with self.assertRaises(ValueError): unprepared_fragment(bad)
        returned = {"studio.learn.fragment": control(),
            "studio.seek": dict(control_type=50015, patterns=[10003], enabled=True, offscreen=False,
                range_readonly=False, range=[1.25, 0, 5, 5, 25]),
            "studio.mode.automatic": dict(selected=True), "studio.mode.semi": dict(selected=False),
            "studio.mode.manual": dict(selected=False)}
        auto_fragment_entry(returned)
        for ident in ("studio.mode.automatic", "studio.mode.semi", "studio.mode.manual"):
            bad = deepcopy(returned); bad[ident]["selected"] = not bad[ident]["selected"]
            with self.subTest(ident=ident), self.assertRaises(ValueError): auto_fragment_entry(bad)


if __name__ == "__main__":
    unittest.main()
