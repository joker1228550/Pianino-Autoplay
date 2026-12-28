"""Pure refusal controls; these fixtures are never reported as native evidence."""
from copy import deepcopy
import json
from pathlib import Path
import tempfile
import unittest

from assist_owner_receipt import (LEVELS, MODES, PANEL_CLASS, SPEEDS, choice_contract,
    digest, fixed_manual_record, geometry, launch_contract, mode_switch_contract, native_tree, preview_contract,
    review_idle, transcript, verify)
from attempt_review_receipt import encoded, fixture_bytes, ranking_bytes


def fixed_record_fixture():
    seed = json.loads(json.loads(ranking_bytes())["Snapshot"])["Recent"][0]
    actual = dict(seed, Id="0" * 30 + "50", Chart="a" * 64,
        Song="Original nine-note exercise", CompletedUtc="2026-12-27T15:19:22.4295874Z",
        Level=1, Score=0, BestCombo=0, Perfect=0, Great=0, Good=0,
        Miss=8, Wrong=0, UserNotes=8, ProgramNotes=1, ExpectedAttacks=8)
    return seed, actual


def choice(control="1001", index=5):
    items = MODES if control == "1001" else LEVELS if control == "1002" else SPEEDS
    return dict(api="ExpandCollapsePattern/SelectionItemPattern", process_id=4242,
        automation_id=control, index=index, items=list(items), before=[items[0]], after=[items[index]])


def panel(mode=5, ceiling=1, speed=3):
    nodes = {str(index): dict(name="Control", control_type=50020, bounds=[20, (index-1000)*42, 400, 28],
                             enabled=True, offscreen=False) for index in range(1001, 1008)}
    for identity, name in (("1001", MODES[mode]), ("1002", LEVELS[ceiling]), ("1003", SPEEDS[speed])):
        nodes[identity].update(control_type=50003, selection_names=[name])
    nodes["1002"].update(enabled=mode == 5, offscreen=mode != 5)
    nodes["1004"]["name"] = "На старте: ваша партия 8 из 9 нот (88.9%); сопровождение 1 (11.1%)."
    nodes["1005"]["name"] = "Во время игры сложность не поднимется выше выбранной. Доли показаны на старте."
    for identity, name in (("1006", "Начать"), ("1007", "Отмена")):
        nodes[identity].update(control_type=50000, name=name)
    return nodes


def transcript_fixture(folder):
    process = dict(label="guard", pid=4242, hwnd=1000)
    rows = [dict(ready=True, apartment="MTA", api="System.Windows.Automation")]
    commands = []
    def add(label, request, response):
        raw = (json.dumps(response, ensure_ascii=False) + "\n").encode()
        rows.append(response)
        commands.append(dict(ordinal=len(commands)+1, label=label, request=request,
                             response_bytes=len(raw), response_sha256=digest(raw)))
    add("guard-bind", dict(op="bind", pid=4242, hwnd=1000), dict(ok=True,
        result=dict(process_id=4242, native_window_handle=1000, automation_id="pianino.studio")))
    add("guard-keep-assist", dict(op="keep", id="studio.assist", key="guard-assist"), dict(ok=True,
        result=dict(process_id=4242, automation_id="studio.assist", retained_invoke=True)))
    add("guard-panel-bind", dict(op="bind-native-settings", pid=4242, hwnd=2000), dict(ok=True,
        result=dict(class_name=PANEL_CLASS, process_id=4242, native_window_handle=2000)))
    add("select-ceiling", dict(op="select-index", id="1002", number=1, text=""),
        dict(ok=True, result=choice("1002", 1)))
    add("guard-start-rebind", dict(op="bind", pid=4242, hwnd=1000), dict(ok=True,
        result=dict(process_id=4242, native_window_handle=1000, automation_id="pianino.studio")))
    add("guard-active-change-denied", dict(op="retained-invoke", key="guard-assist"),
        dict(ok=False, error="System.Windows.Automation.ElementNotAvailableException", hresult=-2147220991))
    add("client_quit", dict(op="quit"), dict(ok=True, result=True))
    raw = b"".join((json.dumps(row, ensure_ascii=False)+"\n").encode() for row in rows)
    (folder / "transcript.jsonl").write_bytes(raw)
    return dict(commands=commands, processes=[process], client=rows[0], client_exit=0,
                transcript=dict(file="transcript.jsonl", bytes=len(raw), sha256=digest(raw)))


class Refusals(unittest.TestCase):
    def test_mode_switch_requires_all_five_round_trips_from_real_ordered_choices(self):
        for prefix, fixed_step, fixed_action in (("guard", "fixed", "select-fixed"),
                                                  ("fresh-game", "level", "select-level")):
            commands, stages = [], {}
            for level in range(5):
                for action, step, index in ((fixed_action, fixed_step, level),
                                            ("select-fixed-to-adaptive", "fixed-to-adaptive", 5),
                                            ("select-adaptive-to-fixed", "adaptive-to-fixed", level)):
                    ordinal = len(commands) * 3 + 1
                    commands.append(dict(label=f"{prefix}-{action}-{level}", ordinal=ordinal,
                        request=dict(op="select-index", id="1001", text="", number=index)))
                    stages[f"{prefix}-{step}-{level}"] = dict(command=ordinal + 2)
            def check(selected, observed):
                mode_switch_contract(selected, observed, prefix,
                    fixed_step=fixed_step, fixed_action=fixed_action)
            check(commands, stages)
            for index in (0, 1, 2, 12, 14):
                with self.subTest(prefix=prefix, missing=index), self.assertRaises(ValueError):
                    check(commands[:index] + commands[index + 1:], stages)
            for changed in (
                dict(op="invoke", id="1001", text="", number=5),
                dict(op="select-index", id="1002", text="", number=5),
                dict(op="select-index", id="1001", text="", number=2),
            ):
                bad = deepcopy(commands)
                bad[1]["request"] = changed
                with self.subTest(prefix=prefix, request=changed), self.assertRaises(ValueError):
                    check(bad, stages)
            for changed in (0, commands[1]["ordinal"], commands[2]["ordinal"] + 1):
                bad = deepcopy(stages)
                bad[f"{prefix}-fixed-to-adaptive-0"]["command"] = changed
                with self.subTest(prefix=prefix, reordered=changed), self.assertRaises(ValueError):
                    check(commands, bad)
            bad = deepcopy(stages)
            del bad[f"{prefix}-adaptive-to-fixed-4"]
            with self.subTest(prefix=prefix, missing_observation=True), self.assertRaises(ValueError):
                check(commands, bad)

    def test_fixed_manual_result_uses_ranked_store_and_preserves_seed_backup_and_source(self):
        seed, actual = fixed_record_fixture()
        raw = encoded([actual, seed], [seed, actual])
        self.assertEqual(fixed_manual_record(fixture_bytes(), raw, ranking_bytes(),
                         summary_absent=True), actual)
        for source, backup, absent in ((b"changed", ranking_bytes(), True),
                                      (fixture_bytes(), raw, True),
                                      (fixture_bytes(), ranking_bytes(), False),
                                      (fixture_bytes(), ranking_bytes(), 1)):
            with self.subTest(absent=absent), self.assertRaises(ValueError):
                fixed_manual_record(source, raw, backup, summary_absent=absent)

    def test_fixed_manual_result_rejects_missing_duplicate_changed_or_wrong_completed_rows(self):
        seed, actual = fixed_record_fixture()
        pairs = [([seed], [seed]), ([actual, actual, seed], [seed, actual]),
                 ([actual, seed], [seed]), ([actual, seed], [seed, dict(actual, Miss=7)]),
                 ([actual, dict(seed, Score=99)], [seed, actual])]
        for key, value in (("Level", 2), ("Score", 1), ("BestCombo", 1), ("Perfect", 1),
                           ("Great", 1), ("Good", 1), ("Miss", 7), ("Wrong", 1),
                           ("UserNotes", 9), ("ProgramNotes", 0), ("ExpectedAttacks", 9),
                           ("Level", True), ("Miss", 8.0), ("Song", "Another source"),
                           ("Id", seed["Id"]), ("Id", "invalid"), ("Chart", seed["Chart"]),
                           ("Chart", "z" * 64), ("CompletedUtc", "2026-99-27T15:19:22.4295874Z")):
            bad = dict(actual, **{key: value})
            pairs.append(([bad, seed], [seed, bad]))
        for index, (recent, records) in enumerate(pairs):
            with self.subTest(case=index), self.assertRaises(ValueError):
                fixed_manual_record(fixture_bytes(), encoded(recent, records), ranking_bytes(),
                                    summary_absent=True)

    def test_fixed_manual_result_rejects_changed_checksum_version_or_duplicate_envelope_field(self):
        seed, actual = fixed_record_fixture()
        raw = encoded([actual, seed], [seed, actual])
        envelope = json.loads(raw)
        invalid = [json.dumps(dict(envelope, Sha256="0" * 64)).encode(),
                   json.dumps(dict(envelope, Version=True)).encode(),
                   json.dumps(dict(envelope, Snapshot={})).encode(),
                   b'{"Version":1,' + raw[1:]]
        for index, bad in enumerate(invalid):
            with self.subTest(case=index), self.assertRaises(ValueError):
                fixed_manual_record(fixture_bytes(), bad, ranking_bytes(), summary_absent=True)

    def test_review_readiness_distinguishes_no_owner_from_idle_review(self):
        # Home, Library, and the uncommitted native choices have no Training.
        # The production diagnostic returns -1 for both review fields there.
        self.assertTrue(review_idle(0, -1, -1))
        for view in range(5):
            with self.subTest(view=view):
                self.assertTrue(review_idle(1, view, 0))
                self.assertTrue(review_idle(1, view, 0, view))
                self.assertFalse(review_idle(1, view, 0, (view + 1) % 5))

    def test_review_readiness_rejects_missing_owner_for_requested_page_and_mixed_sentinels(self):
        invalid = ((0, -1, -1, 0), (0, 0, 0, None), (0, -1, 0, None),
            (0, 0, -1, None), (1, -1, -1, None), (1, 0, -1, None),
            (1, 0, 1, None), (1, -1, 0, None), (1, 5, 0, None),
            (2, 0, 0, None), (-1, -1, -1, None), (True, 0, 0, None),
            (1, False, 0, None), (1, 0, False, None), (1, 0, 0, False),
            (1, 0, 0, 5), (None, -1, -1, None))
        for values in invalid:
            with self.subTest(values=values):
                self.assertFalse(review_idle(*values))

    def test_native_modal_has_real_numeric_children_without_canvas_parent(self):
        nodes = panel()
        for index in range(201, 206):
            nodes[str(index)] = dict(name="Native label", control_type=50020, bounds=[5, index-200, 10, 2],
                                     enabled=True, offscreen=False)
        for index, (ident, row) in enumerate(nodes.items()):
            role = row["control_type"]
            row.update(automation_id=ident, process_id=4242, framework="Win32", parent="",
                native_window_handle=10000+index, runtime_id=[42, index], bounds_empty=False,
                class_name={50003: "ComboBox", 50000: "Button", 50020: "Static"}[role],
                focusable=role != 50020, focused=False, control=True, content=True,
                patterns=[10001, 10005] if role == 50003 else [10000] if role == 50000 else [])
        snapshot = dict(process_id=4242, focused="1001", nodes=list(nodes.values()))
        self.assertEqual(set(native_tree(snapshot, 4242)), set(nodes))
        self.assertNotIn("pianino.studio", native_tree(snapshot, 4242))
        for field, value in (("process_id", 7), ("automation_id", "studio.assist"),
                             ("native_window_handle", nodes["1002"]["native_window_handle"]),
                             ("patterns", []), ("parent", "pianino.studio")):
            bad = deepcopy(snapshot)
            bad["nodes"][0][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                native_tree(bad, 4242)

        recovery = deepcopy(nodes["1007"])
        recovery.update(automation_id="1008", name="Восстановить выбор",
                        native_window_handle=20008, runtime_id=[42, 20008])
        snapshot["nodes"].append(recovery)
        next(row for row in snapshot["nodes"] if row["automation_id"] == "1005")["name"] = \
            "Сохранённый выбор Assist повреждён. Выберите параметры заново."
        self.assertIn("1008", native_tree(snapshot, 4242))
        for field, value in (("control_type", 50020), ("class_name", "Static"),
                             ("name", "Удалить профиль"), ("patterns", []),
                             ("enabled", False), ("offscreen", True)):
            bad = deepcopy(snapshot)
            bad["nodes"][-1][field] = value
            with self.subTest(recovery_field=field), self.assertRaises(ValueError):
                native_tree(bad, 4242)
        healthy = deepcopy(snapshot)
        next(row for row in healthy["nodes"] if row["automation_id"] == "1005")["name"] = \
            "Настройки готовы."
        with self.assertRaisesRegex(ValueError, "visibility"):
            native_tree(healthy, 4242)
        healthy["nodes"][-1].update(offscreen=True, enabled=False)
        self.assertIn("1008", native_tree(healthy, 4242))

    def test_ordinary_startup_rejects_hidden_practice_or_positional_source(self):
        process = dict(pid=4242, hwnd=1000, args=[r"C:\bundle\Pianino_Studio.exe", "--ci",
                       "--extended-keys", "--layout", "studio", r"C:\bundle\bank.bin"])
        launch_contract(process, "Pianino_Studio.exe", "bank.bin")
        for injected in (["--part", "easy"], [r"C:\fixture.mid"]):
            bad = deepcopy(process)
            bad["args"] += injected
            with self.subTest(injected=injected), self.assertRaises(ValueError):
                launch_contract(bad, "Pianino_Studio.exe", "bank.bin")
        for index, value in ((0, "another.exe"), (4, "virtual"), (5, "another.bin")):
            bad = deepcopy(process)
            bad["args"][index] = value
            with self.subTest(index=index), self.assertRaises(ValueError):
                launch_contract(bad, "Pianino_Studio.exe", "bank.bin")

    def test_preview_requires_exact_source_count_and_decimal_percentages(self):
        self.assertEqual(preview_contract(panel(), 5, 1, 3), dict(human=8, total=9, accompaniment=1))
        beginner = panel(mode=0)
        with self.assertRaisesRegex(ValueError, "counts"):
            preview_contract(beginner, 0, 2, 3)
        beginner["1004"]["name"] = "На старте: ваша партия 4 из 9 нот (44.4%); сопровождение 5 (55.6%)."
        self.assertEqual(preview_contract(beginner, 0, 2, 3)["human"], 4)
        for text in (
            "На старте: ваша партия 8 из 10 нот (80.0%); сопровождение 2 (20.0%).",
            "На старте: ваша партия 8 из 9 нот (88.0%); сопровождение 1 (12.0%).",
            "На старте: ваша партия 9 из 9 нот (100.0%); сопровождение 0 (0.0%).",
            "Ваша итоговая партия: 8 из 9 нот (88.9%).",
        ):
            bad = panel()
            bad["1004"]["name"] = text
            with self.subTest(text=text), self.assertRaises(ValueError):
                preview_contract(bad, 5, 1, 3)

    def test_adaptive_needs_editable_visible_ceiling_and_start(self):
        for control, field, value in (("1002", "enabled", False), ("1002", "offscreen", True),
                                       ("1002", "selection_names", ["Эксперт"]), ("1006", "enabled", False)):
            bad = panel()
            bad[control][field] = value
            with self.subTest(control=control, field=field), self.assertRaises(ValueError):
                preview_contract(bad, 5, 1, 3)
        fixed = panel(mode=2)
        preview_contract(fixed, 2, 1, 3)
        fixed.pop("1002")  # Hidden native controls may be absent from UIA.
        preview_contract(fixed, 2, 1, 3)
        fixed = panel(mode=2)
        fixed["1002"].update(enabled=True, offscreen=False)
        with self.assertRaises(ValueError):
            preview_contract(fixed, 2, 1, 3)

    def test_preview_rejects_overlapping_native_pointer_targets(self):
        bad = panel()
        bad["1007"]["bounds"] = bad["1006"]["bounds"]
        with self.assertRaisesRegex(ValueError, "overlap"):
            preview_contract(bad, 5, 1, 3)

    def test_main_control_must_fit_actual_client_at_both_sizes(self):
        for size in ((880, 520), (1280, 720)):
            nodes = {"pianino.studio": dict(bounds=[20, 40, *size], offscreen=False, control_type=50032),
                     "studio.assist": dict(bounds=[21, 41, 100, 30], offscreen=False, control_type=50000)}
            geometry(nodes, size)
            nodes["studio.assist"]["bounds"][0] = 20 + size[0]
            with self.subTest(size=size), self.assertRaisesRegex(ValueError, "outside"):
                geometry(nodes, size)

    def test_selection_requires_actual_pattern_item_inventory_and_selected_label(self):
        choice_contract(choice(), "1001", 5)
        for field, value in (("api", "WM_COMMAND"), ("after", ["Средний"]),
                             ("items", ["Адаптивный"]), ("automation_id", "1003")):
            bad = choice()
            bad[field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                choice_contract(bad, "1001", 5)
        for control, index in (("1009", 1), ("1001", True), ("1001", -1), ("1003", 4)):
            with self.subTest(control=control, index=index), self.assertRaises(ValueError):
                choice_contract(choice(), control, index)

    def test_transcript_rejects_changed_reply_hash_or_unowned_rebind(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            report = transcript_fixture(folder)
            snapshots, actions = transcript(folder, report)
            self.assertFalse(snapshots)
            self.assertIn(("guard-active-change-denied", "retained-invoke", "guard-assist"), actions)
            bad = deepcopy(report)
            bad["commands"][2]["response_sha256"] = "0" * 64
            with self.assertRaisesRegex(ValueError, "identity"):
                transcript(folder, bad)
            bad = deepcopy(report)
            bad["commands"][4]["request"]["pid"] = 7
            with self.assertRaisesRegex(ValueError, "binding"):
                transcript(folder, bad)

    def test_transcript_rejects_foreign_control_choice_and_success_instead_of_refusal(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            report = transcript_fixture(folder)
            bad = deepcopy(report)
            bad["commands"][3]["request"]["id"] = "1001"
            with self.assertRaises(ValueError):
                transcript(folder, bad)
            raw = (folder / "transcript.jsonl").read_bytes().splitlines(keepends=True)
            raw[-2] = (json.dumps(dict(ok=True, result=True))+"\n").encode()
            combined = b"".join(raw)
            (folder / "transcript.jsonl").write_bytes(combined)
            report["transcript"].update(bytes=len(combined), sha256=digest(combined))
            report["commands"][-2].update(response_bytes=len(raw[-2]), response_sha256=digest(raw[-2]))
            with self.assertRaisesRegex(ValueError, "not refused"):
                transcript(folder, report)

    def test_own_passed_flag_is_not_native_evidence(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            (folder / "check.json").write_text(json.dumps(dict(passed=True, execution_completed=False)), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "incomplete"):
                verify(folder, folder / "unlaunched.exe", folder / "bank.bin", "a" * 40)


if __name__ == "__main__":
    unittest.main()
