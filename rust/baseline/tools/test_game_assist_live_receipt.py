"""Refusal controls only; fabricated records never claim a native live run."""
from copy import deepcopy
from types import SimpleNamespace
import unittest

from attempt_review_receipt import (decode_detail, encode_test_detail, expected_context,
    fixture_bytes, fixture_plan)
from game_assist_live_receipt import (CASES, STRIP_CLASS, TITLE, activation_contract, child_contract, clock_contract, history_contract,
    input_context, native_tree, ordinary_launch, receiver_contract, review_contract, transport_contract)
from test_game_assist_receipt import panel


def detail(label):
    plan = fixture_plan()
    plan.update(mode=4 if label == CASES[0] else 5, virtual_keys=True, ceiling=4, level=4,
                phrases=[dict(start=0, end=9, level=4)])
    for target in plan["targets"]: target["human"] = target["id"] == 0
    return dict(id=123, created_ms=1_799_999_999_000, title=TITLE,
        context=dict(expected_context(fixture_bytes()), input=input_context()),
        snapshot=dict(plan=plan, outcome=2 if label == CASES[2] else 1,
            reached_frame=50_000 if label == CASES[2] else 211680,
            score=dict(points=0, combo=0, best_combo=0, results=[0, 0, 0, 1, 0]),
            events=[dict(id=1, grade=3, attack_id=0, expected_frame=0, actual_frame=None,
                         expected_pitch=36, actual_pitch=None, error_ms=None)]))


def receiver(count=16):
    return [dict(ordinal=i + 1, hwnd=500, foreground=500, scan=20, down=i % 2 == 0,
                 extended=False, repeat=False, at_ns=1_000_000 + i * 1_000) for i in range(count)]


def click(command="start"):
    return dict(command=command, api="PostMessageW mouse down/up", hwnd=800, pid=4242,
        **{"class": STRIP_CLASS}, foreground=500, dpi=96, messages=[0x201, 0x202],
        point=[135, 42] if command == "start" else [317, 42], at_ns=1 if command == "start" else 2,
        cursor_api="SetCursorPos/ClientToScreen/WindowFromPoint", cursor_hwnd=800, screen_point=[600, 100])


def child():
    return dict(pid=4243, parent_pid=4242, image_sha256="a" * 64, created_filetime=123,
                ready_wait=258, final_wait=0, exit_code=0)


def activation():
    return dict(api="SendInput mouse down/up", hwnd=500, pid=9000,
        **{"class": "Pianino.Proof.GameReceiver.9000"}, cursor_hwnd=500, cursor_pid=9000,
        cursor_api="SetCursorPos/ClientToScreen/WindowFromPoint", placement_api="SetWindowPos",
        placement_flags=0x53, raise_succeeded=True, normal_z_order_restored=True,
        client_rect=[0, 0, 800, 600], point=[400, 300], screen_point=[460, 360],
        input_size=40, input_types=[0, 0], mouse_flags=[2, 4], inserted=2, left_button_down_before=False,
        foreground_before=450, foreground_after_raise=450, foreground_before_input=450,
        foreground_after=500, at_ns=20, observed_at_ns=40,
        program_edges=0, other_edges=0, lease_clean=True,
        received=[dict(hwnd=500, foreground=500, message=message, point=[400, 300], at_ns=30 + i)
                  for i, message in enumerate((0x201, 0x202))])


class LiveRefusals(unittest.TestCase):
    def test_timestamp_clock_requires_observed_qpc_metadata(self):
        clock = dict(api="time.perf_counter_ns", implementation="QueryPerformanceCounter()",
                     resolution_seconds=0.0000001, monotonic=True, adjustable=False)
        clock_contract(clock)
        for field, value in (("api", "time.monotonic_ns"), ("implementation", "GetTickCount64()"),
                             ("resolution_seconds", 0.015625), ("resolution_seconds", 0),
                             ("resolution_seconds", float("nan")), ("resolution_seconds", True),
                             ("monotonic", False), ("adjustable", True)):
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                clock_contract(dict(clock, **{field: value}))
        with self.assertRaises(ValueError): clock_contract(None)

    def test_equal_native_ticks_are_still_refused_without_synthetic_increment(self):
        before = 861_140_000_000
        value = activation()
        value.update(at_ns=before, observed_at_ns=before + 16_000_000)
        for event in value["received"]: event["at_ns"] = before
        with self.assertRaises(ValueError): activation_contract(value, dict(hwnd=500, pid=9000), 450, before)
        rows = receiver(); rows[1]["at_ns"] = rows[0]["at_ns"]
        with self.assertRaises(ValueError): receiver_contract(rows, dict(hwnd=500), CASES[0])

    def test_ordinary_launch_cannot_be_replaced_by_diagnostic_or_direct_source_route(self):
        process = dict(pid=4242, hwnd=400, args=["C:\\bin\\pianino-neon.exe", "--layout", "studio", "C:\\piano.bin"],
                       bank="C:\\piano.bin", pianino_environment=[], exit_code=0)
        ordinary_launch(process)
        for args in ([process["args"][0], "--ci", *process["args"][1:]],
                     [*process["args"], "source.mid"], [*process["args"], "--part", "expert"],
                     [process["args"][0], "--game-performance-owner-v1", "studio", process["bank"]]):
            with self.subTest(args=args), self.assertRaises(ValueError): ordinary_launch(dict(process, args=args))
        for field, value in (("pianino_environment", ["PIANINO_LIBRARY_DIR"]), ("exit_code", 1), ("pid", True)):
            with self.subTest(field=field), self.assertRaises(ValueError): ordinary_launch(dict(process, **{field: value}))

    def test_all_three_valid_archive_shapes_have_independent_exact_binding(self):
        for label in CASES:
            raw = encode_test_detail(detail(label))
            self.assertEqual(review_contract(raw, label)["snapshot"], detail(label)["snapshot"])
        self.assertEqual(input_context().hex(), "9b05726038f956eb7931f109b83b894d6bb4d239207278fca7bd4e6d693c8dd7")

    def test_rehashed_foreign_source_project_or_input_is_refused(self):
        for field in ("source", "project", "input"):
            value = detail(CASES[0]); value["context"][field] = b"x" * 32
            with self.subTest(field=field), self.assertRaises(ValueError): review_contract(encode_test_detail(value), CASES[0])

    def test_completed_and_stopped_outcomes_are_not_interchangeable(self):
        for label in CASES:
            value = detail(label); value["snapshot"]["outcome"] = 1 if label == CASES[2] else 2
            with self.subTest(label=label), self.assertRaises(ValueError): review_contract(encode_test_detail(value), label)

    def test_fixed_and_adaptive_labels_cannot_relabel_an_archive(self):
        for original, other in ((CASES[0], CASES[1]), (CASES[1], CASES[0])):
            with self.subTest(original=original), self.assertRaises(ValueError):
                review_contract(encode_test_detail(detail(original)), other)

    def test_rehashed_plan_change_cannot_become_the_expected_saved_attempt(self):
        for field, value in (("speed", 85), ("offset_ms", 1.), ("timing_identity", 9),
                             ("level", 3), ("ceiling", 3), ("virtual_keys", False)):
            current = detail(CASES[1]); current["snapshot"]["plan"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): review_contract(encode_test_detail(current), CASES[1])
        current = detail(CASES[1]); current["snapshot"]["plan"]["targets"][1]["pitch"] = 62
        with self.assertRaises(ValueError): review_contract(encode_test_detail(current), CASES[1])
        current = detail(CASES[1]); current["snapshot"]["plan"]["phrases"] = [dict(start=0, end=9, level=3)]
        with self.assertRaises(ValueError): review_contract(encode_test_detail(current), CASES[1])

    def test_output_cannot_supply_a_fabricated_human_hit(self):
        current = detail(CASES[1]); snapshot = current["snapshot"]
        snapshot["events"][0].update(grade=0, actual_frame=0, actual_pitch=36, error_ms=0.)
        snapshot["score"] = dict(points=100, combo=1, best_combo=1, results=[1, 0, 0, 0, 0])
        raw = encode_test_detail(current)
        decode_detail(raw)  # Valid general archive, wrong for this no-human-input route.
        with self.assertRaises(ValueError): review_contract(raw, CASES[1])

    def test_receiver_requires_real_complete_or_early_stopped_balanced_edges(self):
        target = dict(hwnd=500)
        for label in CASES: receiver_contract(receiver(4 if label == CASES[2] else 16), target, label)
        for count, label in ((0, CASES[0]), (15, CASES[0]), (14, CASES[0]), (2, CASES[2]), (16, CASES[2])):
            with self.subTest(count=count, label=label), self.assertRaises(ValueError): receiver_contract(receiver(count), target, label)

    def test_receiver_rejects_held_keys_repeats_foreign_focus_and_wrong_pitch(self):
        for field, value in (("scan", 21), ("hwnd", 501), ("foreground", 501), ("extended", True),
                             ("repeat", True), ("down", True), ("at_ns", 0), ("ordinal", 4)):
            rows = receiver(); rows[1][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): receiver_contract(rows, dict(hwnd=500), CASES[0])

    def test_helper_must_be_live_then_cleanly_exited_actual_child_of_studio(self):
        parent, target = dict(pid=4242), dict(pid=9000)
        child_contract(child(), CASES[0], parent, target, "a" * 64)
        child_contract(dict(child(), exit_code=72), CASES[2], parent, target, "a" * 64)
        for field, value in (("pid", 4242), ("pid", 9000), ("parent_pid", 999), ("image_sha256", "b" * 64),
                             ("ready_wait", 0), ("final_wait", 258), ("exit_code", 73), ("created_filetime", 0)):
            with self.subTest(field=field), self.assertRaises(ValueError):
                child_contract(dict(child(), **{field: value}), CASES[0], parent, target, "a" * 64)
        with self.assertRaises(ValueError): child_contract(child(), CASES[0], parent, target, "a" * 64, (4243,))

    def test_mouse_transport_retains_actual_selected_foreground_and_no_diagnostic_message(self):
        parent, target = dict(pid=4242), dict(hwnd=500)
        transport_contract([click()], CASES[0], parent, target)
        transport_contract([click(), click("stop")], CASES[2], parent, target)
        for field, value in (("messages", [0x8152]), ("api", "diagnostic Start"), ("foreground", 501),
                             ("pid", 9000), ("point", [317, 42]), ("class", "STATIC"), ("hwnd", 0), ("dpi", 144),
                             ("cursor_hwnd", 500), ("cursor_api", "none"), ("screen_point", [None, 100])):
            with self.subTest(field=field), self.assertRaises(ValueError):
                transport_contract([dict(click(), **{field: value})], CASES[0], parent, target)
        with self.assertRaises(ValueError): transport_contract([click()], CASES[2], parent, target)

    def test_receiver_activation_refuses_foreign_cursor_window_or_geometry(self):
        target = dict(hwnd=500, pid=9000)
        activation_contract(activation(), target, 450, 10, 50)
        for field, value in (("hwnd", 501), ("pid", 4242), ("class", "STATIC"), ("cursor_hwnd", 501),
                             ("cursor_pid", 4242), ("cursor_api", "SetForegroundWindow"),
                             ("client_rect", [0, 0, 100, 100]), ("point", [801, 300]),
                             ("screen_point", [None, 360]), ("placement_flags", 0x43),
                             ("raise_succeeded", False), ("normal_z_order_restored", False)):
            with self.subTest(field=field), self.assertRaises(ValueError):
                activation_contract(dict(activation(), **{field: value}), target, 450, 10, 50)

    def test_receiver_activation_cannot_substitute_keyboard_input_partial_delivery_or_premature_start(self):
        target = dict(hwnd=500, pid=9000)
        for field, value in (("api", "diagnostic activation"), ("input_types", [1, 1]),
                             ("input_size", 28), ("mouse_flags", [2, 2]), ("inserted", 1),
                             ("partial_release", 1), ("left_button_down_before", True),
                             ("foreground_before", 500), ("foreground_after_raise", 500),
                             ("foreground_before_input", 500), ("foreground_after", 450), ("at_ns", 10),
                             ("observed_at_ns", 21), ("program_edges", 1), ("other_edges", 1), ("lease_clean", False)):
            with self.subTest(field=field), self.assertRaises(ValueError):
                activation_contract(dict(activation(), **{field: value}), target, 450, 10, 50)
        with self.assertRaises(ValueError): activation_contract(activation(), target, 450, 10, 39)

    def test_receiver_activation_requires_actual_owned_mouse_messages_after_injection(self):
        target = dict(hwnd=500, pid=9000)
        for field, value in (("hwnd", 501), ("foreground", 450), ("message", 0x100),
                             ("point", [399, 300]), ("at_ns", 20), ("at_ns", 41)):
            current = activation(); current["received"][1][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): activation_contract(current, target, 450, 10, 50)
        current = activation(); current["received"].pop()
        with self.assertRaises(ValueError): activation_contract(current, target, 450, 10, 50)

    def test_prepared_failure_cancels_real_dialog_when_target_transport_is_hidden(self):
        # A model of the observed df6 failure, never native evidence: the
        # child is awaiting Start and the target-dependent strip is hidden.
        # Only ordinary dialog WM_CLOSE requests its clean cancellation.
        from game_assist_live_window import PANEL_CLASS, Proof
        proof = Proof.__new__(Proof)
        calls, state = [], dict(cancelled=False)
        def post(hwnd, message, wp, lp):
            calls.append(("post", hwnd, message))
            if hwnd == 450 and message == 0x10: state["cancelled"] = True
            return True
        def wait(handle, milliseconds):
            calls.append(("wait", handle, milliseconds))
            return 0 if state["cancelled"] else 258
        def terminate(handle, code):
            calls.append(("terminate", handle, code))
            state["cancelled"] = True
        proof.evidence = dict(cleanup_errors=[])
        proof.process = SimpleNamespace(pid=4242, poll=lambda: None, wait=lambda timeout: 0)
        proof.ui = SimpleNamespace(find=lambda process, klass: [450] if klass == PANEL_CLASS else [],
                                   post=post, wait_process=wait, terminate_process=terminate)
        proof.child = SimpleNamespace(handle=9, finished=lambda: state["cancelled"], close=lambda: calls.append(("close-child",)))
        proof.receiver = SimpleNamespace(close=lambda: calls.append(("close-receiver",)))
        proof.hwnd, proof.client, proof.cursor_original = 400, None, None
        proof.json_file = lambda name, value: None
        proof.cleanup()
        self.assertEqual(proof.evidence["cleanup_errors"], [])
        self.assertEqual(calls[:3], [("post", 450, 0x10), ("wait", 9, 3500), ("post", 400, 0x10)])
        self.assertFalse(any(row[0] == "terminate" for row in calls))
        self.assertGreater(calls.index(("close-receiver",)), calls.index(("wait", 9, 3500)))

    def test_live_native_reader_accepts_saved_link_without_weakening_preparation_reader(self):
        value = panel()
        row = deepcopy(next(row for row in value["nodes"] if row["automation_id"] == "1007"))
        row.update(automation_id="1011", name="Открыть разбор", native_window_handle=11011,
                   runtime_id=[42, 11011], enabled=True, offscreen=False)
        value["nodes"].append(row)
        nodes = native_tree(value, 4242, "assist")
        self.assertTrue(nodes["1011"]["enabled"])
        from game_assist_receipt import native_tree as preparation_tree
        with self.assertRaises(ValueError): preparation_tree(value, 4242)
        for field, bad in (("process_id", 999), ("class_name", "STATIC"), ("patterns", []),
                           ("native_window_handle", 0), ("enabled", 1)):
            changed = deepcopy(value); changed["nodes"][-1][field] = bad
            with self.subTest(field=field), self.assertRaises(ValueError): native_tree(changed, 4242, "assist")

    def test_history_requires_exact_id_actual_phrase_mode_and_no_local_learning(self):
        current = detail(CASES[1])
        text = (TITLE + "\nАдаптивный игровой Assist · фактическая помощь по фразам · темп 100%\n"
                "В участке: атаки игрока 1 · атаки сопровождения 8 · сохранённых событий 1\n"
                "Раскладка Virtual Piano\nРазбор 0000000000000000000000000000007b\n"
                "Помощь по фразам (1):\n1 · 0:00.000 · Эксперт")
        nodes = {"1005": dict(document_text=text), "1013": dict(enabled=False), "1014": dict(enabled=True, offscreen=False)}
        history_contract(nodes, current)
        for old, new in (("0000000000000000000000000000007b", "0000000000000000000000000000007c"),
                         ("Помощь по фразам (1):", "Помощь по фразам (2):"), ("Эксперт", "Лёгкий"),
                         ("Адаптивный игровой Assist", "Игровой Assist"), ("темп 100%", "темп 85%")):
            changed = deepcopy(nodes); changed["1005"]["document_text"] = text.replace(old, new)
            with self.subTest(old=old), self.assertRaises(ValueError): history_contract(changed, current)
        changed = deepcopy(nodes); changed["1013"]["enabled"] = True
        with self.assertRaises(ValueError): history_contract(changed, current)

    def test_stopped_history_must_not_claim_rank_or_completed_attempt(self):
        current = detail(CASES[2])
        text = (TITLE + "\nАдаптивный игровой Assist · фактическая помощь по фразам · темп 100%\n"
                "атаки игрока 1 · атаки сопровождения 8 · сохранённых событий 1\n"
                "Раскладка Virtual Piano\nРазбор 0000000000000000000000000000007b\n"
                "Помощь по фразам (1):\n1 · 0:00.000 · Эксперт\nПрервано · ранг не присвоен")
        nodes = {"1005": dict(document_text=text), "1013": dict(enabled=False), "1014": dict(enabled=True, offscreen=False)}
        history_contract(nodes, current)
        nodes["1005"]["document_text"] = text.replace("ранг не присвоен", "ранг C")
        with self.assertRaises(ValueError): history_contract(nodes, current)


if __name__ == "__main__":
    unittest.main()
