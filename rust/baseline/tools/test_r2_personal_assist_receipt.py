"""Adversarial reader controls only: these objects are not native UI evidence."""
from copy import deepcopy
import json
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch

from assist_owner_receipt import MODES
from test_assist_owner_receipt import choice, panel
from r2_personal_assist_receipt import (CAPTURES, CAPTURE_STEPS, PANEL_CLASS, assessment_playing, assessment_ready, assist_entry, assist_entry_action, capture_binding, canonical_preferences, checked_binary, completed_library_history, digest, invalid_selection,
    learning_assist, learning_cancel_preserved, learning_prepared, learning_prepared_start, library_list, library_refusal, measured_adaptive_constraint, native_tree, preferences,
    playing_studio, prepared_start, preview, skill_bytes, transcript, verify)
from r2_personal_assist_inputs import BANK_SHA256, FONTS, bank_bytes, fixture_bytes, font_bytes, prepare, variant_bytes


def personal_panel(mode=5, ceiling=1, speed=1, measured=True, selected=True):
    nodes = panel(mode, ceiling, speed)
    nodes["1006"]["name"] = "Подготовить"
    nodes["1004"]["name"] = "На старте: ваша партия 3 из 9 нот (33.3%); сопровождение 6 (66.7%)."
    for ident in ("1008", "1009", "1010"):
        nodes[ident] = dict(name="Profile", control_type=50020 if ident == "1008" else 50000,
            bounds=[20, (int(ident)-1000)*42, 400, 28], enabled=True, offscreen=False)
    nodes["1008"]["name"] = ("Virtual Piano · 1.0 нот/с · повтор от 1000 мс" if measured
        else "Базовая помощь · измеренный профиль не выбран")
    nodes["1009"]["name"] = "Профиль: measured-skill.json" if selected else "Выбрать профиль навыка…"
    nodes["1010"].update(enabled=measured, name="Базовая помощь")
    return nodes


def native_snapshot():
    nodes = personal_panel()
    for index in range(201, 206):
        nodes[str(index)] = dict(name="Native label", control_type=50020,
            bounds=[5, index-200, 10, 2], enabled=True, offscreen=False)
    for index, (ident, row) in enumerate(nodes.items()):
        role = row["control_type"]
        row.update(automation_id=ident, process_id=4242, framework="Win32", parent="",
            native_window_handle=10000+index, runtime_id=[42, index], bounds_empty=False,
            class_name={50003:"ComboBox", 50000:"Button", 50020:"Static"}[role],
            focusable=role != 50020, focused=False, control=True, content=True,
            patterns=[10001, 10005] if role == 50003 else [10000] if role == 50000 else [])
    return dict(process_id=4242, focused="1001", nodes=list(nodes.values()))


def protocol_fixture(folder):
    process = dict(label="first", pid=4242, hwnd=1000)
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    commands, lines = [], [(json.dumps(ready)+"\n").encode()]
    def add(label, request, result):
        raw = (json.dumps(dict(ok=True, result=result), ensure_ascii=False)+"\n").encode()
        lines.append(raw)
        commands.append(dict(ordinal=len(commands)+1, label=label, request=request,
            response_bytes=len(raw), response_sha256=digest(raw)))
    add("first-bind", dict(op="bind", pid=4242, hwnd=1000),
        dict(process_id=4242, native_window_handle=1000, automation_id="pianino.studio"))
    add("profile-bind", dict(op="bind-native-settings", pid=4242, hwnd=2000),
        dict(process_id=4242, native_window_handle=2000, class_name=PANEL_CLASS))
    add("profile-choice", dict(op="select-index", id="1001", number=5, text=""), choice())
    add("profile-snapshot", dict(op="snapshot"), native_snapshot())
    add("select-profile", dict(op="invoke", id="1009"), True)
    add("client_quit", dict(op="quit"), True)
    raw = b"".join(lines)
    (folder / "transcript.jsonl").write_bytes(raw)
    return dict(processes=[process], client=ready, client_exit=0, commands=commands,
        transcript=dict(file="transcript.jsonl", bytes=len(raw), sha256=digest(raw)))


def learning_prepare_fixture():
    # The first C10 trace really reached Ready Learning after commands 79/80.
    # The later Back/Studio/Start sequence here is synthetic refusal data;
    # it does not relabel the original incomplete native run as a success.
    def invoke(label, ordinal, identity):
        return dict(label=label, ordinal=ordinal, request=dict(op="invoke", id=identity, text="", number=0))
    commands = [invoke("fixed-prepare", 79, "1006"),
                dict(label="fixed-prepare-rebind", ordinal=80, request=dict(op="bind", pid=2400, hwnd=131502)),
                invoke("fixed-return-studio", 82, "learning.back"), invoke("fixed-start", 84, "studio.play")]
    values = {str(key): 0 for key in (0, 1, 2, 3, 5, 7, 8, 9, 11, 20, 29, 43, 70, 140, 141, 286, 404, 981)}
    values.update({"5": 85, "8": 1, "9": 4, "11": 4, "29": 1, "70": 9,
                   "140": -1, "141": -1, "286": 43, "404": 12250, "981": 1})
    ready = dict(kind="studio", phase="Ready", process="first", pid=2400, hwnd=131502,
                 project_sha256=digest(fixture_bytes()), document_metrics={"18": 0, "19": 0},
                 values=values, game_open=0)
    unprepared = dict.fromkeys(values, 0)
    unprepared.update({"70": 9, "140": -1, "141": -1, "286": 43, "404": -1})
    selected = dict(ready, command=78, kind="panel", panel_owner=131502, panel_hwnd=393730,
                    parent_enabled=False, panel_metrics={"5": 1}, values=unprepared)
    observations = {"fixed-selected": selected,
                    "fixed-prepared-learning": dict(ready, command=81),
                    "fixed-prepared": dict(ready, command=83),
                    "fixed-playing": dict(ready, command=85, phase="Playing")}
    def button(name, enabled=True):
        return dict(name=name, control_type=50000, enabled=enabled, offscreen=False, patterns=[10000])
    learning = {"navigation.menu": button("Разделы"), "learning.assist": button("Настроить помощь"),
                "learning.exercise.start": button("Начать упражнение"),
                "learning.exercise.pause": button("Пауза", False),
                "learning.exercise.stop": button("Стоп", False), "learning.back": button("Вернуться в студию")}
    studio = {"navigation.studio": dict(name="Студия · выбран", selected=True, offscreen=False),
              "studio.play": button("Начать"), "studio.mode.semi": dict(selected=True)}
    snapshots = {81: (learning,), 83: (studio,)}
    raw = b"PNASST1\0" + bytes((4, 1, 85, 1)) + struct.pack("<I", len(skill_bytes())) + skill_bytes()
    checks = {name: dict(step=name, command=row["command"], exists=True, stage_exists=False,
                        bytes=len(raw), sha256=digest(raw)) for name, row in observations.items()
              if name in ("fixed-prepared-learning", "fixed-prepared")}
    return commands, {name: deepcopy(row) for name, row in observations.items()}, snapshots, checks


class Refusals(unittest.TestCase):
    def test_assist_entry_edits_selected_semi_through_its_explicit_profile_action(self):
        mode = dict(control_type=50000, selected=True, enabled=True, offscreen=False, patterns=[10000, 10010])
        nodes = {"studio.mode.semi": mode,
                 "studio.skill.setup": dict(control_type=50000, enabled=True, offscreen=False, patterns=[10000])}
        self.assertEqual(assist_entry(nodes), "studio.skill.setup")
        mode["selected"] = False
        self.assertEqual(assist_entry(nodes), "studio.mode.semi")
        for selected in (False, True):
            mode["selected"] = selected
            identity = "studio.skill.setup" if selected else "studio.mode.semi"
            for field, value in (("enabled", False), ("offscreen", True), ("patterns", []), ("control_type", 50020)):
                wrong = deepcopy(nodes)
                wrong[identity][field] = value
                with self.subTest(selected=selected, field=field), self.assertRaises(ValueError):
                    assist_entry(wrong)
        for selected in (None, 0, 1, "true"):
            wrong = deepcopy(nodes)
            wrong["studio.mode.semi"]["selected"] = selected
            with self.subTest(selected=selected), self.assertRaises(ValueError):
                assist_entry(wrong)

    def test_assist_reentry_refuses_idempotent_mode_click_and_unbound_choice(self):
        nodes = {"studio.mode.semi": dict(selected=True),
                 "studio.skill.setup": dict(control_type=50000, enabled=True, offscreen=False, patterns=[10000])}
        observations = {"stale-assist-entry": dict(kind="studio", phase="Stopped", command=104,
                                                   game_open=0, values={"43": 0})}
        commands = [dict(label="stale-open-assist", ordinal=105,
                         request=dict(op="invoke", id="studio.skill.setup", text="", number=0))]
        snapshots = {104: (nodes,)}
        assist_entry_action(commands, observations, snapshots, "stale")
        for field, value in (("id", "studio.mode.semi"), ("number", True), ("text", "unowned")):
            wrong = deepcopy(commands)
            wrong[0]["request"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                assist_entry_action(wrong, observations, snapshots, "stale")
        for wrong in (commands * 2, [dict(commands[0], ordinal=107)]):
            with self.assertRaises(ValueError):
                assist_entry_action(wrong, observations, snapshots, "stale")

    def test_learning_prepare_requires_idle_exercise_and_visible_back_without_studio_transport(self):
        _, _, snapshots, _ = learning_prepare_fixture()
        good = snapshots[81][0]
        learning_prepared(good)
        for identity, field, value in (("learning.exercise.start", "enabled", False),
                ("learning.exercise.pause", "enabled", True), ("learning.exercise.stop", "enabled", True),
                ("learning.back", "enabled", False), ("learning.back", "name", "Начать"),
                ("learning.back", "patterns", []), ("learning.back", "offscreen", True)):
            wrong = deepcopy(good)
            wrong[identity][field] = value
            with self.subTest(identity=identity, field=field), self.assertRaises(ValueError):
                learning_prepared(wrong)
        for identity in ("studio.play", "studio.pause", "studio.stop"):
            wrong = deepcopy(good)
            wrong[identity] = dict(enabled=False)
            with self.subTest(hidden=identity), self.assertRaises(ValueError):
                learning_prepared(wrong)

    def test_learning_prepare_requires_explicit_return_and_preserves_take_source_and_preferences(self):
        commands, observations, snapshots, checks = learning_prepare_fixture()
        learning_prepared_start(commands, observations, snapshots, checks)
        for position in range(len(commands)):
            wrong = deepcopy(commands)
            del wrong[position]
            with self.subTest(missing_action=position), self.assertRaises(ValueError):
                learning_prepared_start(wrong, observations, snapshots, checks)
        for field, value in (("id", "studio.play"), ("text", "start"), ("number", 1), ("number", False)):
            wrong = deepcopy(commands)
            wrong[2]["request"][field] = value
            with self.subTest(return_payload=field, value=value), self.assertRaises(ValueError):
                learning_prepared_start(wrong, observations, snapshots, checks)
        for position, ordinal in ((0, 82), (1, 82), (2, 80), (3, 82)):
            wrong = deepcopy(commands)
            wrong[position]["ordinal"] = ordinal
            with self.subTest(reordered=position), self.assertRaises(ValueError):
                learning_prepared_start(wrong, observations, snapshots, checks)
        extra = commands[:2] + [dict(commands[3], label="hidden-extra-start", ordinal=81)] + commands[2:]
        with self.assertRaises(ValueError):
            learning_prepared_start(extra, observations, snapshots, checks)
        for step in ("fixed-prepared-learning", "fixed-prepared"):
            for field, value in (("phase", "Playing"), ("pid", 2401), ("hwnd", 393730), ("game_open", 1),
                    ("project_sha256", digest(variant_bytes())), ("document_metrics", {"18": 0, "19": 1})):
                wrong = deepcopy(observations)
                wrong[step][field] = value
                with self.subTest(step=step, field=field), self.assertRaises(ValueError):
                    learning_prepared_start(commands, wrong, snapshots, checks)
            for key in observations[step]["values"]:
                wrong = deepcopy(observations)
                wrong[step]["values"][key] += 1
                with self.subTest(step=step, metric=key), self.assertRaises(ValueError):
                    learning_prepared_start(commands, wrong, snapshots, checks)
            for field, value in (("command", 79), ("exists", False), ("stage_exists", True),
                                 ("bytes", 1), ("sha256", "f" * 64)):
                wrong = deepcopy(checks)
                wrong[step][field] = value
                with self.subTest(step=step, preference=field), self.assertRaises(ValueError):
                    learning_prepared_start(commands, observations, snapshots, wrong)
        # The original failure never observed Studio or invoked Back/Start.
        incomplete = {name: row for name, row in observations.items() if name != "fixed-prepared"}
        with self.assertRaisesRegex(ValueError, "observations missing"):
            learning_prepared_start(commands[:2], incomplete, snapshots, checks)

    def test_prepare_requires_a_stopped_snapshot_before_a_separate_start(self):
        commands = [dict(label="assist-prepare", ordinal=1, request=dict(op="invoke", id="1006")),
                    dict(label="assist-start", ordinal=3, request=dict(op="invoke", id="studio.play"))]
        before = dict(command=2, kind="studio", phase="Ready", process="first", pid=17, hwnd=100,
                      values={"0": 0, "43": 0, "981": 1}, game_open=0,
                      project_sha256=digest(fixture_bytes()), document_metrics={"18": 0, "19": 0})
        after = dict(before, command=4, phase="Playing")
        observations = {"assist-prepared": before, "assist-playing": after}
        snapshots = {2: ({"studio.play": dict(enabled=True), "studio.mode.semi": dict(selected=True)},)}
        prepared_start(commands, observations, snapshots, "assist")
        # The actual C9 UIA client emits empty text and integer zero for every
        # Invoke. These defaults do not change the two distinct user actions.
        wire = deepcopy(commands)
        for command in wire:
            command["request"].update(text="", number=0)
        prepared_start(wire, observations, snapshots, "assist")
        for index in (0, 1):
            for field, value in (("text", "start"), ("number", 1), ("number", False),
                                 ("number", 0.0), ("number", "0"), ("extra", 0)):
                wrong = deepcopy(wire)
                wrong[index]["request"][field] = value
                with self.subTest(action=index, field=field, value=value), self.assertRaises(ValueError):
                    prepared_start(wrong, observations, snapshots, "assist")
            for missing in ("op", "id", "text", "number"):
                wrong = deepcopy(wire)
                del wrong[index]["request"][missing]
                with self.subTest(action=index, missing=missing), self.assertRaises(ValueError):
                    prepared_start(wrong, observations, snapshots, "assist")
            repeated = deepcopy(wire)
            repeated.insert(index, deepcopy(wire[index]))
            with self.subTest(repeated=index), self.assertRaises(ValueError):
                prepared_start(repeated, observations, snapshots, "assist")
        for field, value in (("phase", "Playing"), ("game_open", 1), ("kind", "panel")):
            wrong = deepcopy(observations)
            wrong["assist-prepared"][field] = value
            with self.subTest(prepared=field), self.assertRaises(ValueError):
                prepared_start(commands, wrong, snapshots, "assist")
        for key, value in (("0", 1), ("43", 1), ("981", 0)):
            wrong = deepcopy(observations)
            wrong["assist-prepared"]["values"][key] = value
            with self.subTest(metric=key), self.assertRaises(ValueError):
                prepared_start(commands, wrong, snapshots, "assist")
        for field, value in (("pid", 18), ("phase", "Ready"), ("project_sha256", digest(variant_bytes()))):
            wrong = deepcopy(observations)
            wrong["assist-playing"][field] = value
            with self.subTest(started=field), self.assertRaises(ValueError):
                prepared_start(commands, wrong, snapshots, "assist")
        for replacement in ([], [commands[0], dict(commands[1], ordinal=2)],
                [commands[0], dict(commands[1], request=dict(op="invoke", id="1006"))]):
            with self.subTest(commands=replacement), self.assertRaises(ValueError):
                prepared_start(replacement, observations, snapshots, "assist")

    def test_actual_c8_completed_history_uses_title_and_outcome_after_timestamp(self):
        from attempt_review_receipt import summary
        from hashlib import sha256
        fixture = Path(__file__).with_name("fixtures") / "r2-c8-practice.pnh"
        raw = fixture.read_bytes()
        self.assertEqual(sha256(raw).hexdigest(),
                         "df89d9ca62564fd048d26eb65966b417401d5846727866c8c939998bbb49cbd0")
        rows = summary(raw)
        self.assertEqual(len(rows), 2)
        self.assertEqual(rows[1]["fields"][:4],
                         ["1798296287510", "Variant nine-note exercise", "Пьеса", "Завершено"])
        self.assertFalse(any(row["fields"][0] == "Variant nine-note exercise"
                             and row["fields"][2] == "Завершено" for row in rows))
        self.assertTrue(completed_library_history(raw))
        # Retain the real binary row layout while independently changing its
        # title, kind, result, checksum, or removing the completed row.
        def encode(items):
            body = bytearray(b"PNLEARN1")
            for row in items:
                body += row["id"].to_bytes(16, "little")
                for field in row["fields"]:
                    encoded = field.encode("utf-8")
                    body += struct.pack("<H", len(encoded)) + encoded
            return bytes(body) + sha256(body).digest()
        self.assertFalse(completed_library_history(encode(rows[:1])))
        for index, value in ((1, "Other exercise"), (2, "Фрагмент"), (3, "Прервано")):
            changed = deepcopy(rows)
            changed[1]["fields"][index] = value
            with self.subTest(field=index):
                self.assertFalse(completed_library_history(encode(changed)))
        with self.assertRaisesRegex(ValueError, "checksum/header"):
            completed_library_history(raw[:-1] + bytes((raw[-1] ^ 1,)))

    def test_measured_constraint_rejects_equal_counts_or_inequivalent_preview_settings(self):
        before = dict(phase="Ready",kind="panel",process="first",pid=17,hwnd=100,panel_hwnd=200,
            panel_owner=100,parent_enabled=False,project_sha256=digest(fixture_bytes()),
            document_metrics={"18":0,"19":0},panel_metrics={"1":1,"2":5,"3":2,"4":85,"5":8,"6":1,"9":0,"10":0})
        after = deepcopy(before)
        after["panel_metrics"].update({"5":1,"6":8,"9":1,"10":1})
        measured_adaptive_constraint(before,after)
        for key,value in (("2",4),("3",1),("4",70),("9",0),("10",0),("1",0)):
            wrong = deepcopy(after)
            wrong["panel_metrics"][key] = value
            with self.subTest(metric=key), self.assertRaises(ValueError):
                measured_adaptive_constraint(before,wrong)
        # Exactly the old C7 fixed1-versus-measured1 evidence must not claim
        # a stronger allocation constraint merely because profile flags differ.
        equal = deepcopy(before)
        equal["panel_metrics"].update({"5":1,"6":8})
        with self.assertRaisesRegex(ValueError,"did not constrain"):
            measured_adaptive_constraint(equal,after)
        fixed_before, fixed_after = deepcopy(before), deepcopy(after)
        fixed_before["panel_metrics"]["2"] = fixed_after["panel_metrics"]["2"] = 4
        with self.assertRaisesRegex(ValueError,"same adaptive"):
            measured_adaptive_constraint(fixed_before,fixed_after)
        for key,value in (("phase","Playing"),("pid",18),("panel_hwnd",201),
                ("project_sha256",digest(variant_bytes())),("document_metrics",{"18":1,"19":1})):
            with self.subTest(changed=key), self.assertRaises(ValueError):
                measured_adaptive_constraint(before,dict(after,**{key:value}))

    def test_studio_start_allows_real_disabled_learning_shortcuts_but_not_the_learning_page(self):
        good = {name:dict(control_type=50000, enabled=enabled, offscreen=False, patterns=[10000])
            for name,enabled in (("studio.stop",True), ("studio.pause",True), ("studio.play",False),
                                 ("studio.skill.assess",False), ("studio.skill.review",False), ("studio.learn.fragment",False))}
        good.update({"navigation.studio":dict(name="Студия · выбран", selected=True, enabled=True, offscreen=False), "studio.mode.semi":dict(enabled=False),
                     "screen.status":dict(name="Воспроизведение")})
        self.assertTrue(playing_studio(good))
        for name in ("learning.assist", "learning.profile", "learning.calibration", "learning.assessment.playing"):
            wrong = deepcopy(good)
            wrong[name] = dict(enabled=False)
            with self.subTest(hidden=name):
                self.assertFalse(playing_studio(wrong))
        for name,field,value in (("studio.stop","enabled",False), ("studio.pause","offscreen",True),
                ("studio.play","enabled",True), ("studio.skill.review","enabled",True),
                ("studio.skill.assess","control_type",50020), ("studio.learn.fragment","patterns",[]),
                ("navigation.studio","selected",False), ("studio.mode.semi","enabled",True),
                ("screen.status","name","Завершено")):
            wrong = deepcopy(good)
            wrong[name][field] = value
            with self.subTest(control=name,field=field):
                self.assertFalse(playing_studio(wrong))

    def test_executable_reader_accepts_recorded_digest_and_checks_new_exact_lengths(self):
        raw = bytearray(256)
        raw[:2] = b"MZ"
        struct.pack_into("<I",raw,60,128)
        raw[128:132] = b"PE\0\0"
        struct.pack_into("<H",raw,132,0x8664)
        struct.pack_into("<H",raw,152,0x20b)
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            path = root/"pianino-neon.exe"
            path.write_bytes(raw)
            legacy = dict(exe_sha256=digest(raw))
            self.assertEqual(checked_binary(root,path.name,legacy,"exe"),raw)
            self.assertEqual(checked_binary(root,path.name,dict(legacy,exe_bytes=len(raw)),"exe"),raw)
            for size in (None,True,256.,"256",255,257):
                with self.subTest(bytes=size), self.assertRaisesRegex(ValueError,"expected length"):
                    checked_binary(root,path.name,dict(legacy,exe_bytes=size),"exe")
            for digest_value in (None,"", "0"*64,digest(raw).upper()):
                with self.subTest(digest=digest_value), self.assertRaises(ValueError):
                    checked_binary(root,path.name,dict(exe_sha256=digest_value),"exe")
            path.write_bytes(raw+b"changed")
            with self.assertRaisesRegex(ValueError,"digest differs"):
                checked_binary(root,path.name,legacy,"exe")
            for position,value in ((0,0),(128,0),(132,0),(152,0)):
                wrong = bytearray(raw)
                wrong[position] = value
                path.write_bytes(wrong)
                with self.subTest(header=position), self.assertRaisesRegex(ValueError,"AMD64 PE32"):
                    checked_binary(root,path.name,dict(exe_sha256=digest(wrong)),"exe")
            path.write_bytes(b"MZ")
            with self.assertRaisesRegex(ValueError,"length bound"):
                checked_binary(root,path.name,dict(exe_sha256=digest(b"MZ")),"exe")

    def test_input_producer_records_lengths_of_the_exact_retained_executables(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            binary = root/"built"
            binary.mkdir()
            exe, worker = b"MZ"+bytes(254), b"MZ"+bytes(382)
            (binary/"pianino-neon.exe").write_bytes(exe)
            (binary/"pianino-profile.exe").write_bytes(worker)
            with patch("r2_personal_assist_inputs.subprocess.check_output",return_value=b"b"*40+b"\n"), \
                    patch("r2_personal_assist_inputs.verified_loader",return_value=(b"local-loader",{})):
                report = prepare(root/"inputs",binary,"a"*40)
            saved = json.loads((root/"inputs/proof/inputs.json").read_text())
            self.assertEqual(saved,report)
            self.assertEqual((saved["exe_bytes"],saved["worker_bytes"]),(len(exe),len(worker)))
            for name,expected in (("pianino-neon.exe",exe),("pianino-profile.exe",worker)):
                self.assertEqual((root/"inputs/proof/bin"/name).read_bytes(),expected)

    def test_learning_assist_has_a_real_entry_and_explains_the_empty_home_refusal(self):
        good = {"navigation.learning": dict(name="Обучение · выбран", selected=True, offscreen=False), "learning.assist": dict(control_type=50000, enabled=True,
            offscreen=False, patterns=[10000], name="Настроить помощь", help="Откройте композицию.")}
        learning_assist(good, enabled=True)
        empty = deepcopy(good)
        empty["learning.assist"]["enabled"] = False
        learning_assist(empty, enabled=False)
        for expected, base in ((True, good), (False, empty)):
            for field, value in (("enabled", not expected), ("patterns", []), ("offscreen", True),
                    ("control_type", 50020), ("name", "Другая операция")):
                wrong = deepcopy(base)
                wrong["learning.assist"][field] = value
                with self.subTest(expected=expected, field=field), self.assertRaises(ValueError):
                    learning_assist(wrong, enabled=expected)
        empty["learning.assist"]["help"] = ""
        with self.assertRaises(ValueError):
            learning_assist(empty, enabled=False)
        good["studio.play"] = dict(enabled=False)
        with self.assertRaises(ValueError):
            learning_assist(good, enabled=True)

    def test_learning_cancel_cannot_change_a_stopped_measured_take_or_hide_edits(self):
        values = {str(key): 0 for key in (0, 1, 2, 3, 5, 7, 8, 9, 11, 20, 29, 43, 70, 286, 404, 981)}
        values.update({"5": 85, "11": 4, "29": 1, "70": 9, "286": 43, "404": 12250, "981": 1})
        before = dict(phase="Stopped", process="first", pid=17, hwnd=100, values=values,
            project_sha256=digest(fixture_bytes()), document_metrics={"18": 0, "19": 0})
        learning_cancel_preserved(before, deepcopy(before))
        for field, value in (("phase", "Playing"), ("pid", 18), ("hwnd", 101),
                ("project_sha256", digest(variant_bytes())),
                ("document_metrics", {"18": 1, "19": 1}), ("document_metrics", {"18": 0, "19": 2})):
            with self.subTest(field=field), self.assertRaises(ValueError):
                learning_cancel_preserved(before, dict(before, **{field: value}))
        for key in values:
            changed = deepcopy(before)
            changed["values"][key] += 1
            with self.subTest(metric=key), self.assertRaises(ValueError):
                learning_cancel_preserved(before, changed)
        wrong_baseline = deepcopy(before)
        wrong_baseline["values"]["404"] = 0
        with self.assertRaises(ValueError):
            learning_cancel_preserved(wrong_baseline, deepcopy(wrong_baseline))

    def test_assessment_ready_requires_the_visible_skills_page_and_both_real_actions(self):
        good = {"pianino.studio": {}, "navigation.menu": dict(control_type=50000, name="Разделы",
                offscreen=False, enabled=True, patterns=[10000])}
        for name, caption in (("title", "Тест навыков"),
                ("ready", "Играйте в момент подсветки. Для чёрных клавиш удерживайте Shift."),
                ("status", "Пройдите тест и сохраните профиль.")):
            good["learning.assessment."+name] = dict(control_type=50020, name=caption, enabled=True, offscreen=False)
        for name, caption in (("start", "Начать   Enter"), ("cancel", "Отмена   Esc")):
            good["learning.assessment."+name] = dict(control_type=50000, name=caption,
                enabled=True, offscreen=False, patterns=[10000])
        assessment_ready(good)
        for name in ("title", "ready", "status", "start", "cancel"):
            bad = deepcopy(good)
            del bad["learning.assessment."+name]
            with self.subTest(missing=name), self.assertRaises(ValueError):
                assessment_ready(bad)
        for name, field, value in (("start", "enabled", False), ("cancel", "patterns", []),
                ("ready", "name", "Нет открытой композиции"), ("title", "name", "Pianino Studio"),
                ("status", "offscreen", True), ("cancel", "control_type", 50020)):
            bad = deepcopy(good)
            bad["learning.assessment."+name][field] = value
            with self.subTest(name=name, field=field), self.assertRaises(ValueError):
                assessment_ready(bad)
        for ident in ("home.music", "navigation.studio", "studio.play", "piano.key.60", "learning.assessment.playing"):
            bad = deepcopy(good)
            bad[ident] = dict(control_type=50000, enabled=False)
            with self.subTest(hidden=ident), self.assertRaises(ValueError):
                assessment_ready(bad)

    def test_failed_c6_generic_panel_snapshot_is_not_assessment_ready(self):
        previous_failure = {"pianino.studio": dict(name="Pianino Studio"), "screen.status":
            dict(name="Нет открытой композиции — дополнительная панель. Escape возвращает к предыдущему экрану.")}
        with self.assertRaisesRegex(ValueError, "Ready semantics"):
            assessment_ready(previous_failure)

    def test_assessment_start_requires_playing_surface_and_keeps_cancel_available(self):
        good = {"pianino.studio": {}, "navigation.menu": dict(control_type=50000, name="Разделы",
                offscreen=False, enabled=True, patterns=[10000])}
        for name, caption in (("title", "Тест навыков"), ("playing", "Группа 1 из 72"),
                ("status", "Играйте в момент подсветки")):
            good["learning.assessment."+name] = dict(control_type=50020, name=caption, enabled=True, offscreen=False)
        good["learning.assessment.cancel"] = dict(control_type=50000, name="Отмена   Esc",
            enabled=True, offscreen=False, patterns=[10000])
        assessment_playing(good)
        for ident in ("learning.assessment.ready", "learning.assessment.start", "home.music", "studio.play"):
            wrong = deepcopy(good)
            wrong[ident] = dict(control_type=50000, enabled=True)
            with self.subTest(wrong_stage=ident), self.assertRaises(ValueError):
                assessment_playing(wrong)
        for ident in ("title", "playing", "status", "cancel"):
            wrong = deepcopy(good)
            del wrong["learning.assessment."+ident]
            with self.subTest(missing=ident), self.assertRaises(ValueError):
                assessment_playing(wrong)
        good["learning.assessment.cancel"]["enabled"] = False
        with self.assertRaises(ValueError):
            assessment_playing(good)

    def test_capture_requires_the_named_state_and_exact_owned_observation(self):
        self.assertEqual(set(CAPTURES), set(CAPTURE_STEPS))
        name, step = "personal-fixed-panel.png", "fixed-selected"
        observed = dict(command=48, process="first", pid=4242, hwnd=1000,
                        kind="panel", panel_hwnd=2000, panel_owner=1000)
        row = dict(file=name, step=step, command=48, process="first", pid=4242,
                   hwnd=1000, kind="panel", capture_hwnd=2000)
        observations = {step: observed, "adaptive-selected": dict(observed)}
        capture_binding(name, row, observations)
        for key, value in (("step", "adaptive-selected"), ("command", 47),
                ("process", "restart"), ("pid", 4243), ("hwnd", 2000),
                ("kind", "studio"), ("capture_hwnd", 1000), ("file", "personal-adaptive-panel.png")):
            wrong = dict(row, **{key: value})
            with self.subTest(key=key), self.assertRaises(ValueError):
                capture_binding(name, wrong, observations)
        wrong_owner = {step: dict(observed, panel_owner=1001)}
        with self.assertRaises(ValueError):
            capture_binding(name, row, wrong_owner)

    def test_studio_capture_cannot_reuse_a_panel_or_unobserved_command(self):
        name, step = "home-880x520.png", "initial-home"
        observed = dict(command=2, process="first", pid=4242, hwnd=1000, kind="studio")
        row = dict(file=name, step=step, capture_hwnd=1000, **observed)
        capture_binding(name, row, {step: observed})
        for key, value in (("capture_hwnd", 2000), ("command", 3)):
            with self.subTest(key=key), self.assertRaises(ValueError):
                capture_binding(name, dict(row, **{key: value}), {step: observed})

    def test_second_original_fixture_changes_only_local_track_name(self):
        before, after = fixture_bytes(), variant_bytes()
        self.assertNotEqual(before, after)
        self.assertEqual(before[:18], after[:18])
        self.assertEqual(struct.unpack_from(">I", after, 18)[0], len(after)-22)
        self.assertEqual(before[22:].replace(b"\xff\x03\x0eAttempt review", b""),
                         after[22:].replace(b"\xff\x03\x10R2 local variant", b""))

    def test_assist_library_requires_visible_invokable_real_rows(self):
        nodes = {"studio.compact":dict(control_type=50008)}
        for ident in (43, 44, 45):
            nodes[f"studio.compact.song.{ident}"] = dict(parent="studio.compact", control_type=50007,
                enabled=True, offscreen=False, patterns=[10000])
        library_list(nodes)
        for field, value in (("enabled", False), ("offscreen", True), ("patterns", [])):
            bad = deepcopy(nodes)
            bad["studio.compact.song.45"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                library_list(bad)

    def test_corrupt_source_must_not_replace_take_or_reset_score(self):
        values = {str(key):0 for key in (0, 1, 2, 3, 5, 7, 8, 9, 11, 20, 29, 43, 70, 286, 316, 404, 690, 691, 692, 694, 695, 697, 981)}
        values.update({"286":44, "981":1, "7":3, "20":3, "70":9, "404":13250, "692":2})
        before = dict(phase="Finished", values=values)
        after = deepcopy(before)
        after["values"].update({"694":1, "695":2, "697":3})
        library_refusal(before, after)
        for key, value in (("286",45), ("981",0), ("7",0), ("404",0), ("692",3), ("694",0)):
            bad = deepcopy(after)
            bad["values"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                library_refusal(before, bad)

    def test_local_instrument_fixture_and_fonts_match_pins(self):
        bank = bank_bytes()
        self.assertEqual(len(bank), 3984)
        self.assertEqual(digest(bank), BANK_SHA256)
        self.assertEqual({name:digest(raw) for name, raw in font_bytes().items()}, FONTS)

    def test_changed_or_additional_font_is_rejected_before_publication(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            for name, raw in font_bytes().items():
                (root/name).write_bytes(raw)
            (root/"unexpected.mid").write_bytes(b"not a font")
            with self.assertRaisesRegex(ValueError, "font inventory"):
                font_bytes(root)
            (root/"unexpected.mid").unlink()
            (root/"Manrope-Regular.ttf").write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "font inventory"):
                font_bytes(root)

    def test_local_input_prepare_cannot_replace_an_existing_root(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            sentinel = root/"keep.txt"
            sentinel.write_bytes(b"preserve prior inputs")
            with patch("r2_personal_assist_inputs.subprocess.check_output", return_value=b"b"*40+b"\n"):
                with self.assertRaisesRegex(ValueError, "previous native input root"):
                    prepare(root, root, "a"*40)
            self.assertEqual(sentinel.read_bytes(), b"preserve prior inputs")

    def test_preference_decoder_rejects_wrong_version_trailing_bytes_and_enum_values(self):
        for level in range(5):
            for fixed in (0, 1):
                for speed in (50, 70, 85, 100):
                    self.assertEqual(preferences(b"PNASST1\0"+bytes((level, fixed, speed))),
                        dict(level=level, fixed=bool(fixed), speed=speed))
        valid = b"PNASST1\0\x01\x00\x46"
        for bad in (valid[:-1], valid+b"\0", valid*100, b"PNASST0\0"+valid[8:],
                    b"PNASST2\0"+valid[8:], valid[:8]+b"\x05\0\x46",
                    valid[:9]+b"\x02\x46", valid[:-1]+b"\x47"):
            with self.subTest(bad=bad[:12]), self.assertRaises(ValueError):
                preferences(bad)

    def test_canonical_preferences_keep_exact_measured_bytes_and_reject_legacy_as_a_new_save(self):
        profile = skill_bytes(13.25)
        raw = b"PNASST1\0" + bytes((1, 0, 70, 1)) + struct.pack("<I", len(profile)) + profile
        self.assertEqual(canonical_preferences(raw, profile), dict(level=1, fixed=False, speed=70))
        legacy = b"PNASST1\0" + bytes((1, 0, 70))
        self.assertEqual(preferences(legacy), preferences(raw))
        with self.assertRaisesRegex(ValueError, "lost their exact selected profile"):
            canonical_preferences(legacy, profile)
        with self.assertRaisesRegex(ValueError, "lost their exact selected profile"):
            canonical_preferences(raw, skill_bytes())
        for changed in (raw[:-1], raw+b"x", raw[:11]+b"\x02"+raw[12:],
                        raw[:12]+struct.pack("<I", len(profile)-1)+profile,
                        raw[:16]+profile.replace(b'"Schema":1', b'"Schema":9')):
            with self.subTest(changed=changed[:16]), self.assertRaises(ValueError):
                preferences(changed)
        no_hints = raw[:11]+b"\0"+raw[12:]
        with self.assertRaisesRegex(ValueError, "lost their exact selected profile"):
            canonical_preferences(no_hints, profile)

    def test_native_profile_controls_bind_to_owned_real_classes_and_patterns(self):
        snapshot = native_snapshot()
        self.assertEqual(len(native_tree(snapshot, 4242)), 15)
        for ident, field, value in (("1008", "control_type", 50000),
                ("1009", "process_id", 7), ("1009", "patterns", []),
                ("1010", "class_name", "Canvas"), ("1009", "automation_id", "profile.select")):
            bad = deepcopy(snapshot)
            next(n for n in bad["nodes"] if n["automation_id"] == ident)[field] = value
            with self.subTest(ident=ident, field=field), self.assertRaises(ValueError):
                native_tree(bad, 4242)
        bad = deepcopy(snapshot)
        bad["nodes"] = [n for n in bad["nodes"] if n["automation_id"] != "1010"]
        with self.assertRaises(ValueError):
            native_tree(bad, 4242)

    def test_measured_preview_requires_source_counts_summary_and_selected_file(self):
        self.assertEqual(preview(personal_panel(), 5, 1, 1, True, True), dict(human=3, total=9, backing=6))
        for control, field, value in (("1004", "name", "На старте: ваша партия 3 из 10 нот (30.0%); сопровождение 7 (70.0%)."),
                ("1004", "name", "На старте: ваша партия 3 из 9 нот (33.4%); сопровождение 6 (66.7%)."),
                ("1008", "name", "Базовая помощь · измеренный профиль не выбран"),
                ("1009", "name", "Выбрать профиль навыка…"), ("1010", "enabled", False)):
            bad = personal_panel()
            bad[control][field] = value
            with self.subTest(control=control, field=field), self.assertRaises(ValueError):
                preview(bad, 5, 1, 1, True, True)

    def test_restart_choice_must_not_silently_restore_measured_skill(self):
        preview(personal_panel(measured=False, selected=False), 5, 1, 1, False, False)
        with self.assertRaises(ValueError):
            preview(personal_panel(), 5, 1, 1, False, False)

    def test_invalid_selection_latch_survives_difficulty_change_and_allows_explicit_base(self):
        nodes = personal_panel(mode=2, measured=False, selected=False)
        nodes["1004"]["name"] = "На старте: партия пока недоступна."
        nodes["1005"]["name"] = "Профиль навыка повреждён."
        nodes["1006"]["enabled"] = False
        nodes["1010"]["enabled"] = True
        invalid_selection(nodes, 2)
        nodes["1001"]["selection_names"] = [MODES[4]]
        invalid_selection(nodes, 4)
        for control, enabled in (("1006", True), ("1010", False)):
            bad = deepcopy(nodes)
            bad[control]["enabled"] = enabled
            with self.subTest(control=control), self.assertRaises(ValueError):
                invalid_selection(bad, 4)

    def test_transcript_requires_owned_binding_and_exact_reply_bytes(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            report = protocol_fixture(folder)
            commands, replies, actions, snapshots = transcript(folder, report)
            self.assertEqual(len(commands), 6)
            self.assertEqual(len(replies), 7)
            self.assertIn(("select-profile", "1009"), actions)
            self.assertEqual(snapshots[4][2:], ("panel", 2000))
            for index, field, value in ((1, "pid", 7), (1, "hwnd", 3000),
                    (2, "number", 4), (4, "id", "navigation.studio")):
                bad = deepcopy(report)
                bad["commands"][index]["request"][field] = value
                with self.subTest(index=index, field=field), self.assertRaises(ValueError):
                    transcript(folder, bad)
            bad = deepcopy(report)
            bad["commands"][3]["response_sha256"] = "0"*64
            with self.assertRaisesRegex(ValueError, "identity"):
                transcript(folder, bad)

    def test_changed_profile_fixture_preserves_schema_and_changes_exact_bytes(self):
        before, after = skill_bytes(), skill_bytes(13.25)
        self.assertNotEqual(digest(before), digest(after))
        a, b = json.loads(before), json.loads(after)
        self.assertEqual(a.pop("TimingOffsetMs"), 12.25)
        self.assertEqual(b.pop("TimingOffsetMs"), 13.25)
        self.assertEqual(a, b)

    def test_passed_flag_is_not_native_evidence(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            (folder / "check.json").write_text(json.dumps(dict(passed=True, execution_completed=False)))
            with self.assertRaisesRegex(ValueError, "execution/scope"):
                verify(folder, "a"*40)


if __name__ == "__main__":
    unittest.main()
