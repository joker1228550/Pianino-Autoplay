"""Portable mutation controls for the P02 reader; not native Windows evidence."""
from copy import deepcopy
import unittest

from browser_receipt import png_bytes
from score_parts_receipt import (ACTIONS, BOUNDARIES, EMPTY, FRAGMENT, HUMAN, PROGRAM,
    PROCESS, SHOWN, SOURCE_METRICS, STEPS, TAKES, command_contract, digest,
    fixture_bytes, input_contract, note_pixel_targets, observation_order, part_surface,
    retained_checkbox, source_contract, variant_bytes, visible_pixels)

ASSIGNED = [0, 1, 1, 0, 1, 1, 0, 1, 1]


def action(label, op, identity):
    request = dict(op=op)
    if op in ("bind", "bind-native-settings"): request.update(pid=7, hwnd=17 if op == "bind" else 18)
    elif op in ("invoke", "focus", "toggle", "select-index"):
        request.update(id=identity, text="", number=(2 if label == "replacement-speed" else 1) if op == "select-index" else 0)
    elif op in ("keep", "retained-toggle"):
        request["key"] = "old-take" if "take" in label else "old-source"
        if op == "keep": request["id"] = identity
    return dict(label=label, request=request)


def scenario():
    commands, rows, at = [], [], 0
    for index, step in enumerate(STEPS):
        target = next(i for i, entry in enumerate(ACTIONS) if entry[0] == BOUNDARIES[step])
        while at <= target: commands.append(action(*ACTIONS[at])); at += 1
        commands.append(dict(label=step+"-snapshot-0", request=dict(op="snapshot")))
        prepared = index >= STEPS.index("prepared")
        loaded = index >= STEPS.index(PROCESS+"-studio")
        stage = max((n for n, boundary in enumerate(TAKES) if index >= STEPS.index(boundary)), default=-1)
        variant = STEPS.index("replaced-source") <= index < STEPS.index("reopened")
        values = dict.fromkeys((str(k) for k in SOURCE_METRICS), 0)
        values.update({"981": int(prepared), "315": int(not loaded), "70": 9 if loaded else 0,
            "286": (44 if variant else 43) if loaded else 0,
            "316": (332640 if stage == 0 else 273939) if prepared else 232848 if loaded else 0})
        if prepared: values.update({"5": 70 if stage == 0 else 85, "8": 6, "9": 1, "11": 1, "29": 1})
        rows.append(dict(step=step, command=len(commands), phase="Ready", game_open=0,
            document_metrics={"18": 0, "19": 0}, values=values,
            project_sha256=digest(variant_bytes() if variant else fixture_bytes()),
            parts=dict(shown=list(SHOWN[step]), owner=21+stage if prepared else -1, active=0 if prepared else -1,
                assigned=ASSIGNED.copy() if prepared else None)))
    commands.extend(action(*row) for row in ACTIONS[at:])
    return commands, rows, {r["step"]: r for r in rows}


def surface(shown=(1, 1), assigned=ASSIGNED, size=(880, 520)):
    width, height = size
    nodes = {"pianino.studio": dict(bounds=[20, 20, width, height]),
        FRAGMENT: dict(bounds=[119, 284, 726, 51] if height == 520 else [303, 386, 797, 134])}
    for index, (identity, name, description, count) in enumerate((
            (HUMAN, "Показать ваши ноты", "Ваша партия", sum(assigned)),
            (PROGRAM, "Показать помощь программы", "Сопровождение программы", 9-sum(assigned)))):
        state = "показаны" if shown[index] else "скрыты"
        nodes[identity] = dict(control_type=50002, patterns=[10015], focusable=True, focused=True,
            enabled=True, offscreen=False, toggle=shown[index], name=f"{name} · {count} нот",
            help=f"{description}: {count} из 9 нот; на партитуре {state}. Enter или пробел меняет только показ нот. "
                "Звучание, назначение нот и исходная попытка сохраняются.", bounds=[650+102*index, 195, 98 if index == 0 else 102, 24])
    if not any(shown): nodes["studio.score.parts-hidden"] = dict(control_type=50020, name=EMPTY, offscreen=False, patterns=[])
    return nodes


class ScorePartsControls(unittest.TestCase):
    def test_toggles_are_checkboxes_with_actual_assignment_counts_and_help(self):
        for shown in ((1, 1), (1, 0), (0, 0), (0, 1)): part_surface(surface(shown), shown, ASSIGNED)
        for identity, key, value in ((HUMAN, "control_type", 50000), (PROGRAM, "patterns", [10000]),
                (HUMAN, "patterns", [10000, 10015]), (HUMAN, "toggle", 0), (PROGRAM, "focusable", False),
                (HUMAN, "name", "Показать ваши ноты · 5 нот"), (PROGRAM, "help", "Помощь включена")):
            bad = surface(); bad[identity][key] = value
            with self.subTest(identity=identity, key=key), self.assertRaises(ValueError): part_surface(bad, (1, 1), ASSIGNED)
        # Source masks with a different raw note count must relabel both totals,
        # even if a separate scorer reports the same unique attack count.
        changed = ASSIGNED.copy(); changed[0] = 1
        with self.assertRaises(ValueError): part_surface(surface(), (1, 1), changed)

    def test_both_hidden_needs_explicit_guidance_and_restoring_removes_it(self):
        nodes = surface((0, 0)); part_surface(nodes, (0, 0), ASSIGNED)
        for key, value in (("name", "Композиция пуста"), ("offscreen", True), ("patterns", [10000])):
            bad = deepcopy(nodes); bad["studio.score.parts-hidden"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): part_surface(bad, (0, 0), ASSIGNED)
        del nodes["studio.score.parts-hidden"]
        with self.assertRaises(ValueError): part_surface(nodes, (0, 0), ASSIGNED)
        nodes = surface(); nodes["studio.score.parts-hidden"] = surface((0, 0))["studio.score.parts-hidden"]
        with self.assertRaises(ValueError): part_surface(nodes, (1, 1), ASSIGNED)

    def test_view_choices_never_mutate_the_assignment_take_or_score(self):
        _, _, rows = scenario(); source_contract(rows)
        for step in ("human-only", "both-hidden", "pointer-restored", "returned", "stale-take-refused", "stale-source-refused"):
            for field, value in (("assigned", [1]*9), ("owner", 999), ("active", 1)):
                bad = deepcopy(rows); bad[step]["parts"][field] = value
                with self.subTest(step=step, field=field), self.assertRaises(ValueError): source_contract(bad)
        for field in ("0", "1", "2", "3", "7", "20", "43"):
            bad = deepcopy(rows); bad["both-hidden"]["values"][field] = 1
            with self.subTest(field=field), self.assertRaises(ValueError): source_contract(bad)

    def test_new_take_source_and_reopened_document_start_with_both_visible(self):
        _, _, rows = scenario()
        for step in TAKES:
            bad = deepcopy(rows); bad[step]["parts"]["shown"] = [1, 0]
            with self.subTest(step=step), self.assertRaises(ValueError): source_contract(bad)
        for step in ("program-wide", "learning", "returned"):
            bad = deepcopy(rows); bad[step]["parts"]["shown"] = [1, 1]
            with self.subTest(step=step), self.assertRaises(ValueError): source_contract(bad)
        bad = deepcopy(rows); bad["reopened"]["parts"]["owner"] = bad["prepared"]["parts"]["owner"]
        with self.assertRaises(ValueError): source_contract(bad)
        bad = deepcopy(rows); bad["replaced-source"]["project_sha256"] = digest(fixture_bytes())
        with self.assertRaises(ValueError): source_contract(bad)
        for step in ("replaced-source", "stale-source-refused", "reopened"):
            for metric, value in (("981", 0), ("5", 100), ("29", 0)):
                bad = deepcopy(rows); bad[step]["values"][metric] = value
                with self.subTest(step=step, metric=metric), self.assertRaises(ValueError): source_contract(bad)
            bad = deepcopy(rows); bad[step]["parts"].update(owner=-1, assigned=None, active=-1)
            with self.subTest(step=step), self.assertRaises(ValueError): source_contract(bad)

    def test_no_invoke_or_transport_action_can_replace_the_toggles(self):
        commands, rows, _ = scenario()
        command_contract(commands); observation_order(rows, commands)
        for label, field, value in (("hide-program", "op", "invoke"), ("hide-human", "id", "studio.play"),
                ("replacement-speed", "number", 1), ("keep-old-source", "key", "old-take")):
            bad = deepcopy(commands); next(r for r in bad if r["label"] == label)["request"][field] = value
            with self.subTest(label=label), self.assertRaises(ValueError): command_contract(bad)
        bad = deepcopy(rows); next(r for r in bad if r["step"] == "both-hidden")["command"] = next(r for r in rows if r["step"] == "human-focused")["command"]
        with self.assertRaises(ValueError): observation_order(bad, commands)

    def test_retained_checkbox_must_hold_a_real_toggle_and_no_invoke(self):
        result = dict(control_type=50002, retained_invoke=False, retained_toggle=True, patterns=[10015])
        request = dict(op="keep", id=HUMAN, key="old-take")
        retained_checkbox(result, request)
        for key, value in (("control_type", 50000), ("retained_invoke", True), ("retained_toggle", False),
                ("patterns", [10000, 10015])):
            bad = dict(result); bad[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): retained_checkbox(bad, request)

    def test_keyboard_and_click_are_bound_to_actual_owned_control_and_boundary(self):
        _, _, rows = scenario()
        owner = dict(pid=7, hwnd=17)
        snapshots = {rows["keyboard-restored"]["command"]: (surface((1, 0)), "studio", 17)}
        report = dict(owned_keys=[], pointer=[dict(label="restore-program-click", id=PROGRAM, point=[783, 187],
            pid=7, hwnd=17, command=rows["keyboard-restored"]["command"], physical=False,
            messages=[[0x200, 0], [0x201, 1], [0x202, 0]])])
        for label, key, step in (("hide-human-space", 32, "human-focused"), ("restore-human-enter", 13, "both-hidden")):
            report["owned_keys"].append(dict(label=label, key=key, process=PROCESS, pid=7, hwnd=17,
                command=rows[step]["command"], physical=False,
                messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]))
        input_contract(report, rows, snapshots, owner)
        for field, value in (("hwnd", 18), ("point", [500, 300]), ("command", 1), ("physical", True)):
            bad = deepcopy(report); bad["pointer"][0][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): input_contract(bad, rows, snapshots, owner)
        bad = deepcopy(report); bad["owned_keys"][0]["key"] = 0x71
        with self.assertRaises(ValueError): input_contract(bad, rows, snapshots, owner)

    def test_actual_pixels_require_each_shown_note_and_refuse_hidden_notes_in_both_sizes(self):
        for size in ((880, 520), (1366, 768)):
            width, height = size
            for shown in ((1, 1), (1, 0), (0, 0), (0, 1)):
                nodes = surface(shown, size=size)
                rgb = bytearray(value for i in range(width*height) for value in (i % 113, i % 79, i % 53))
                targets = note_pixel_targets(nodes)
                for index, (x, y, amount) in enumerate(targets):
                    if not shown[0 if ASSIGNED[index] else 1]: continue
                    color = (68, 255, 223) if ASSIGNED[index] else (170, 135, 255)
                    fill = bytes((a*(100-amount)+b*amount)//100 for a, b in zip((20, 22, 43), color))
                    for xx in (x-1, x, x+1): rgb[(y*width+xx)*3:(y*width+xx)*3+3] = fill
                raw = png_bytes(width, height, rgb)
                visible_pixels(raw, size, nodes, shown, ASSIGNED)
                other = (1-shown[0], shown[1])
                with self.assertRaises(ValueError): visible_pixels(raw, size, nodes, other, ASSIGNED)
                with self.assertRaises(ValueError): visible_pixels(png_bytes(width, height, bytes(width*height*3)), size, nodes, shown, ASSIGNED)


if __name__ == "__main__": unittest.main()
