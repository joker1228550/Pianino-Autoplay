"""Portable refusal controls; synthetic fixtures are never Windows execution evidence."""
from copy import deepcopy
import unittest

from browser_receipt import png_bytes
from learning_review_receipt import (ACTIONS, ASSIGNED, BOUNDARIES, CLIP_STEPS, END, FIRST_END, KEYS,
    MISSING_TIME, PLAYING, PROCESS, RATE, RESTORED, RETAINED_KEYS, STEPS, TIMELINE, VIEWS, command_contract, digest,
    fixture_bytes, input_contract, missed_events, observation_order, review_surface,
    return_surface, saved_context, saved_contract, scaled, source_contract, timeline_pixels)
from attempt_review_receipt import decode_detail, encode_test_detail, fixture_plan


def action(label, op, identity):
    request = dict(op=op)
    if op in ("bind", "bind-native-settings"): request.update(pid=7, hwnd=17 if op == "bind" else 18)
    elif op in ("invoke", "focus", "select-index"):
        request.update(id=identity, text="", number={"mode": 5, "ceiling": 4, "speed": 1}[label] if op == "select-index" else 0)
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
    assigned = ASSIGNED.copy()
    events = [[j+1, scaled(22050+26460*(i-1)), -1, 60, -1, MISSING_TIME, 3]
              for j, i in enumerate(i for i, v in enumerate(assigned) if v)]
    for index, row in enumerate(rows):
        step = row["step"]
        prepared = index >= STEPS.index("prepared")
        loaded = index >= STEPS.index(PROCESS+"-studio")
        completed = index >= STEPS.index("source-finished")
        clip = step in CLIP_STEPS
        ended = completed and step not in PLAYING
        values = dict.fromkeys((str(k) for k in (0, 1, 2, 3, 5, 7, 8, 9, 11, 20, 29, 43, 70, 286, 316, 981)), 0)
        values.update({"981": int(prepared), "70": 9 if loaded else 0, "286": 43 if loaded else 0})
        local_events = deepcopy(events) if ended else []
        local_assigned = assigned.copy() if prepared else None
        if clip:
            local_assigned = [0]*7+[1, 0]
            local_events = [[1, scaled(22050+26460*6-FIRST_END), -1, 60, -1, MISSING_TIME, 3]] if ended else []
        if prepared:
            values.update({"5": 70, "8": sum(local_assigned), "9": 4, "11": 4, "29": 0,
                "7": len(local_events), "20": len(local_events), "316": 50400 if clip else 340200,
                "0": (50400 if clip else 340200) if ended else 0})
        data = dict(owner=11 if prepared else -1, active=int(step in PLAYING) if prepared else -1,
            selected=-2, cursor=-2, count=-2, range=[-2, -2], problems=-2, event=[-2]*4,
            events=local_events, assigned=local_assigned, draft=[0]*6,
            timing=[12250, 1, 0] if ended else [MISSING_TIME, int(prepared), MISSING_TIME])
        if step in ("repeat-setup", "navigation-repeat-setup"): data["draft"] = [2, FIRST_END, END, 0, 70, 0]
        if step in RESTORED: data["draft"] = [1, FIRST_END, END, 0, 70, 0]
        if step == "whole-setup": data["draft"] = [2, 0, END, 0, 70, 0]
        if step in VIEWS:
            selected, cursor = VIEWS[step]
            interval = [FIRST_END, END] if clip or selected == 1 else [0, FIRST_END] if selected == 0 else [0, END]
            subset = local_events if selected == -1 else [e for e in local_events
                if scaled(interval[0]) <= e[1] < scaled(interval[1])]
            cursor = len(subset)-1 if cursor == -1 else cursor
            event = subset[cursor]
            data.update(selected=selected, cursor=cursor, count=len(subset), range=interval,
                problems=1 if clip else 2, event=[event[0], event[1], -1, MISSING_TIME])
        row.update(values=values, review=data, phase="Playing" if step in PLAYING
            else "Finished" if completed else "Ready", game_open=0,
            document_metrics={"18": 0, "19": 0}, project_sha256=digest(fixture_bytes()))
    return commands, rows, {r["step"]: r for r in rows}


def surface(row):
    d = row["review"]
    help_text = (f"Нота {d['cursor']+1} из {d['count']}. Участок {d['range'][0]/RATE:.3f}–{d['range'][1]/RATE:.3f} с исходной партии; темп 70 %. "
        "Влево и вправо — ноты; вверх и вниз — проблемные места; Home и End — края; 0 — все, 1–3 — фрагменты. Enter на шкале открывает настройку упражнения. Просмотр не запускает исполнение.")
    nodes = {"pianino.studio": dict(bounds=[20, 20, 880, 520]),
        TIMELINE: dict(control_type=50033, enabled=True, focusable=True, offscreen=False, focused=True,
            patterns=[], bounds=[48, 384, 816, 42], help=help_text),
        "learning.tab.review": dict(selected=True)}
    for identity, enabled, name in (
        ("all", True, "Все ноты"), *((f"problem.{i}", i < d["problems"], f"Фрагмент {i+1}") for i in range(3)),
        ("problem.previous", d["selected"] != 0, "Предыдущий участок"),
        ("problem.next", d["selected"] < d["problems"]-1, "Следующий участок"),
        ("note.first", d["cursor"] > 0, "Первая нота разбора"),
        ("note.previous", d["cursor"] > 0, "Предыдущая нота разбора"),
        ("note.next", d["cursor"]+1 < d["count"], "Следующая нота разбора"),
        ("note.last", d["cursor"]+1 < d["count"], "Последняя нота разбора"),
        ("exercise", True, "К упражнению"), ("repeat-take", True, "Повторить попытку")):
        nodes["learning.review."+identity] = dict(control_type=50000, patterns=[10000], enabled=enabled,
            offscreen=False, name=name)
    nodes["learning.review.all"]["selected"] = d["selected"] == -1
    for i in range(3): nodes[f"learning.review.problem.{i}"]["selected"] = d["selected"] == i
    nodes["learning.exercise.repeat"] = dict(control_type=50000, patterns=[10000],
        enabled=d["selected"] >= 0, offscreen=False)
    nodes["learning.review.detail"] = dict(name=f"Ожидалось: C4 · {d['event'][1]/RATE:.3f} с · сыграно: —")
    nodes["learning.review.timing"] = dict(name="Пропуск · отклонение: — (нет измеренной пары атак)")
    count = row["values"]["20"]
    nodes["learning.review.summary"] = dict(name=f"Очки 0 · сыграно 0 из {count} · пропуски {count} · лишние 0 · точность 0.0%")
    return nodes


class LearningReviewControls(unittest.TestCase):
    def test_saved_detail_keeps_the_same_completed_events_profile_and_source(self):
        _, _, rows = scenario()
        baseline = rows["source-finished"]
        plan = fixture_plan()
        plan.update(speed=70, ceiling=4, level=4, offset_ms=12.25)
        plan["phrases"] = [dict(start=0, end=9, level=4)]
        for target, human in zip(plan["targets"], ASSIGNED, strict=True): target["human"] = bool(human)
        snapshot = dict(plan=plan, outcome=1, reached_frame=baseline["values"]["0"],
            score=dict(points=0, combo=0, best_combo=0, results=[0, 0, 0, 4, 0]),
            events=[dict(id=e[0], attack_id=i, expected_frame=e[1], expected_pitch=e[3],
                actual_frame=None, actual_pitch=None, error_ms=None, grade=3)
                for e, i in zip(baseline["review"]["events"], (1, 3, 5, 7), strict=True)])
        detail = dict(id=17, created_ms=23, title="Original nine-note exercise", context=saved_context(), snapshot=snapshot)
        saved_contract(decode_detail(encode_test_detail(detail)), baseline)
        for field, value in (("source", b"a"*32), ("project", b"b"*32), ("input", b"c"*32)):
            bad = deepcopy(detail); bad["context"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): saved_contract(bad, baseline)
        for field, value in (("reached_frame", baseline["values"]["0"]-1), ("outcome", 2),
                ("events", [])):
            bad = deepcopy(detail); bad["snapshot"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): saved_contract(bad, baseline)
        for field, value in (("speed", 85), ("mode", 2), ("offset_ms", 0), ("level", 3)):
            bad = deepcopy(detail); bad["snapshot"]["plan"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): saved_contract(bad, baseline)

    def test_actual_source_and_clipped_take_are_independent_and_restore_exactly(self):
        _, _, rows = scenario()
        source_contract(rows)
        for step, field, value in (("all", "events", []), ("wide-problem", "assigned", [1]*9),
                ("repeat-setup", "draft", [2, 0, END, 0, 70, 0]), ("original-restored", "owner", 99),
                ("original-all", "events", rows["clip-all"]["review"]["events"]),
                ("original-restored", "selected", -1), ("original-restored", "cursor", 1),
                ("clip-stale-refused", "selected", -1),
                ("original-restored", "draft", [2, FIRST_END, END, 0, 70, 0]),
                ("clip-all", "events", rows["all"]["review"]["events"]),
                ("original-all", "timing", [0, 1, 0]), ("clip-all", "timing", [12250, 1, 17])):
            bad = deepcopy(rows); bad[step]["review"][field] = value
            with self.subTest(step=step, field=field), self.assertRaises(ValueError): source_contract(bad)

    def test_missed_attacks_keep_unmeasured_values_and_exact_speed_clock(self):
        _, _, rows = scenario()
        d = rows["source-finished"]["review"]
        missed_events(d["events"], d["assigned"])
        for index, value in ((0, d["events"][1][0]), (1, d["events"][0][1]+1),
                (2, 0), (3, 61), (4, 60), (5, 0), (6, 0)):
            bad = deepcopy(d["events"]); bad[0][index] = value
            with self.subTest(index=index), self.assertRaises(ValueError): missed_events(bad, d["assigned"])

    def test_completed_repeat_navigation_restores_exact_parent_problem_cursor_and_events(self):
        _, _, rows = scenario()
        source_contract(rows)
        for step in ("navigation-restored", "navigation-stale-refused"):
            for field, value in (("selected", -1), ("cursor", 1), ("range", [0, END]), ("owner", 12),
                    ("events", rows["navigation-clip-all"]["review"]["events"]),
                    ("assigned", rows["navigation-clip-all"]["review"]["assigned"]),
                    ("draft", [2, FIRST_END, END, 0, 70, 0])):
                bad = deepcopy(rows); bad[step]["review"][field] = value
                with self.subTest(step=step, field=field), self.assertRaises(ValueError): source_contract(bad)
        for field, value in (("selected", 1), ("draft", [1, FIRST_END, END, 0, 70, 0]),
                ("events", rows["navigation-clip-all"]["review"]["events"])):
            bad = deepcopy(rows); bad["navigation-settings"]["review"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): source_contract(bad)
        bad = deepcopy(rows); bad["navigation-repeat-finished"]["values"]["0"] -= 1
        with self.assertRaises(ValueError): source_contract(bad)

    def test_navigation_settings_exposes_only_the_real_idle_section(self):
        nodes = {identity: dict(control_type=50000, patterns=[10000], enabled=True, offscreen=False,
            selected=identity == "navigation.settings") for identity in ("navigation.settings", "settings.appearance")}
        return_surface(nodes, "navigation-settings")
        for extra in (TIMELINE, "learning.review.return", "learning.review.all"):
            bad = deepcopy(nodes); bad[extra] = {}
            with self.subTest(extra=extra), self.assertRaises(ValueError): return_surface(bad, "navigation-settings")

    def test_review_navigation_does_not_seek_edit_start_or_rescore_original(self):
        _, _, rows = scenario()
        for metric, value in (("0", 1), ("1", 1), ("3", 100), ("5", 100), ("20", 5), ("316", 1), ("43", 1)):
            bad = deepcopy(rows); bad["pointer-last"]["values"][metric] = value
            with self.subTest(metric=metric), self.assertRaises(ValueError): source_contract(bad)
        for field, value in (("phase", "Playing"), ("game_open", 1), ("document_metrics", {"18": 1, "19": 1}),
                ("project_sha256", "0"*64)):
            bad = deepcopy(rows); bad["second-problem"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): source_contract(bad)

    def test_problem_range_and_selected_measured_event_are_bound_separately(self):
        _, _, rows = scenario()
        for step, field, value in (("all", "selected", 0), ("last-note", "cursor", 0),
                ("second-problem", "range", [0, FIRST_END]), ("second-note", "count", 1),
                ("clip-all", "range", [0, END]), ("clip-all", "problems", 2),
                ("original-all", "event", [0, 0, 0, 0])):
            bad = deepcopy(rows); bad[step]["review"][field] = value
            with self.subTest(step=step, field=field), self.assertRaises(ValueError): source_contract(bad)

    def test_accessible_surface_exposes_exact_details_and_unavailable_edges(self):
        _, _, rows = scenario()
        for step in VIEWS: review_surface(surface(rows[step]), rows[step])
        row = rows["second-problem"]
        for identity, field, value in ((TIMELINE, "patterns", [10000]), (TIMELINE, "focusable", False),
                (TIMELINE, "help", "Выберите ноту"), ("learning.review.problem.1", "selected", False),
                ("learning.review.note.previous", "enabled", True), ("learning.review.problem.2", "enabled", True),
                ("learning.review.repeat-take", "enabled", False),
                ("learning.review.timing", "name", "Точно · отклонение: 0 мс"),
                ("learning.review.detail", "name", "сыграно C4"), ("learning.review.summary", "name", "100%")):
            bad = surface(row); bad[identity][field] = value
            with self.subTest(identity=identity, field=field), self.assertRaises(ValueError): review_surface(bad, row)

    def test_native_action_and_observation_boundaries_cannot_be_replayed(self):
        commands, rows, _ = scenario()
        command_contract(commands); observation_order(rows, commands)
        for label, field, value in (("repeat-problem", "id", "learning.exercise.start"),
                ("return-exercise", "id", "learning.review.exercise"),
                ("speed", "number", 3), ("keep-old-review", "key", "another"),
                ("keep-clip-review", "key", "old-review"), ("stale-clip-review", "key", "old-review"),
                ("stale-navigation-review", "key", "old-clip-review"),
                ("navigate-settings", "id", "learning.review.return")):
            bad = deepcopy(commands); next(r for r in bad if r["label"] == label)["request"][field] = value
            with self.subTest(label=label), self.assertRaises(ValueError): command_contract(bad)
        bad = deepcopy(rows)
        next(r for r in bad if r["step"] == "original-all")["command"] = next(r for r in rows if r["step"] == "all")["command"]
        with self.assertRaises(ValueError): observation_order(bad, commands)

    def test_parent_return_is_disabled_while_playing_and_retired_after_return(self):
        def control(enabled=True, name="К исходному разбору"):
            return dict(control_type=50000, patterns=[10000], enabled=enabled,
                offscreen=False, name=name)
        for step in CLIP_STEPS:
            nodes = {"learning.review.return": control(step not in PLAYING)}
            return_surface(nodes, step)
            for changed in ({}, {"learning.review.return": control(step in PLAYING)},
                    {"learning.review.return": control(step not in PLAYING, "Вернуться в студию")},
                    {**nodes, "learning.back": control()}):
                with self.subTest(step=step, changed=changed), self.assertRaises(ValueError):
                    return_surface(changed, step)
        for step in ("repeat-setup", "navigation-repeat-setup", *RESTORED, "original-all"):
            nodes = {"learning.back": control()}
            return_surface(nodes, step)
            with self.subTest(step=step), self.assertRaises(ValueError):
                return_surface({**nodes, "learning.review.return": control()}, step)

    def test_owned_key_and_pointer_cannot_target_another_window_or_boundary(self):
        _, _, rows = scenario()
        owner = dict(pid=7, hwnd=17)
        report = dict(owned_keys=[dict(label=label, key=key, process=PROCESS, pid=7, hwnd=17,
            command=rows[step]["command"], physical=False,
            messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]) for label, key, step in KEYS])
        row = rows["key-all-notes"]
        nodes = surface(row)
        rx, ry, _, _ = nodes["pianino.studio"]["bounds"]
        x, y, w, h = nodes[TIMELINE]["bounds"]
        point = [round(x-rx+w-2), round(y-ry+h/2)]
        report["pointer"] = [dict(label=label, message=msg, point=point, wp=wp, process=PROCESS,
            pid=7, hwnd=17, command=row["command"], physical=False)
            for label, msg, wp in (("last-down", 0x201, 1), ("last-up", 0x202, 0))]
        snapshots = {row["command"]: (nodes, "studio", 17)}
        input_contract(report, rows, snapshots, owner)
        for kind, field, value in (("owned_keys", "hwnd", 18), ("owned_keys", "command", 1),
                ("pointer", "pid", 8), ("pointer", "point", [0, 0]), ("pointer", "physical", True)):
            bad = deepcopy(report); bad[kind][0][field] = value
            with self.subTest(kind=kind, field=field), self.assertRaises(ValueError): input_contract(bad, rows, snapshots, owner)

    def test_actual_timeline_pixels_require_a_visible_selected_attack(self):
        _, _, rows = scenario()
        nodes = surface(rows["second-problem"])
        width, height = 880, 520
        rgb = bytearray(value for i in range(width*height) for value in (i % 113, i % 79, i % 53))
        for y in range(370, 378): rgb[(y*width+45)*3:(y*width+45)*3+3] = bytes((243, 246, 255))
        raw = png_bytes(width, height, rgb)
        timeline_pixels(raw, (width, height), nodes)
        for y in range(370, 378): rgb[(y*width+45)*3:(y*width+45)*3+3] = b"\0\0\0"
        with self.assertRaises(ValueError): timeline_pixels(png_bytes(width, height, rgb), (width, height), nodes)


if __name__ == "__main__": unittest.main()
