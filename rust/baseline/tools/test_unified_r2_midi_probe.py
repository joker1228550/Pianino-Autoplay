"""Synthetic refusal controls for MIDI receipts; no retained PE is executed."""
from copy import deepcopy
from hashlib import sha256
import json
from pathlib import Path
import tempfile
import unittest

import unified_r2_midi_probe as reader


def timing(processed=1, delivered=1):
    return dict(total=4, processed=processed, delivered=delivered, skipped=0,
                restored=0, max_due_lag_frames=44, deadline_failed=False)


def snapshot(phase, frame=0, *, started=False, completed=False, error=None):
    closed = phase == "Closed"
    return dict(phase=phase, frame=frame, duration=reader.DURATION,
                timing=timing() if started else None, completed=completed,
                cleanup_confirmed=closed, helper_keys_clean=closed,
                helper_final_ack=closed, error=error)


def events(sequence):
    return [dict(sequence=i, scan=scan, edge=edge, extra=0, qpc_100ns=1000+i)
            for i, (scan, edge) in enumerate(sequence, 1)]


def fixture():
    cases = []
    for name in reader.CASES:
        complete, failed = name == reader.CASES[0], name == "focus-loss"
        started = name != "stop-before-start"
        rows = [snapshot("Preparing"), snapshot("AwaitingStart")]
        if started:
            rows.append(snapshot("Playing", 1, started=True))
            if complete:
                rows += [snapshot("Paused", 1000, started=True),
                         snapshot("Paused", 0, started=True),
                         snapshot("Playing", 44, started=True)]
            else:
                rows.append(snapshot("Playing", 100, started=True))
        final = snapshot("Closed", reader.DURATION if complete else 200 if started else 0,
                         started=started, completed=complete,
                         error="fixture actual focus failure" if failed else None)
        if complete:
            final["timing"] = timing(4, 5)
        rows.append(final)
        target = events([(20, "down"), (20, "up")]) if started else []
        alternate = []
        if failed:
            target = target[:1]
            alternate = [dict(sequence=1, scan=20, edge="up", extra=0, qpc_100ns=1002)]
        if complete:
            target = events([(20, "down"), (20, "up"), (20, "down"),
                             (20, "up"), (21, "down"), (21, "up")])
        pause = dict(frame=1000, after_wait_frame=1000, held_before=1, held_after=0,
                     event_count_before_wait=2, event_count_after_wait=2,
                     seek_before_frame=1000, seek_after_frame=0,
                     event_count_before_seek=2, event_count_after_seek=2,
                     seek_ticket_changed=True, resumed=True) if complete else None
        cases.append(dict(name=name, elapsed_ms=3000, worker_joined=True,
            result_ok=not failed, result_error=final["error"], observed_down=started,
            held_before_action=int(started), final_target_held=0, final_alternate_held=0,
            final_global_keys_up=True, transitions=rows, final=final,
            target_events=target, alternate_events=alternate, pause=pause))
    return dict(schema="pianino-midi-native-probe-v1",
                scope="owned Windows child targets and original synthetic notes",
                physical_input_acceptance=False, real_game_acceptance=False,
                target_pid=100, target_title="GTA V Pianino owned Assist fixture-A",
                alternate_pid=101, alternate_title="GTA V Pianino owned Assist fixture-B",
                fixture=deepcopy(reader.FIXTURE), cases=cases, failures=[])


class NativeMidiReader(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="midi-reader-unit-")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        for name in reader.CASES:
            folder = self.root / "midi" / name
            folder.mkdir(parents=True)
            (folder / "active-session.p09").write_bytes(b"PNP09S01C")

    def read(self, value):
        return reader.read_native(json.dumps(value).encode(), self.root)

    def test_complete_synthetic_receipt_and_optional_cleaning_are_accepted(self):
        result = self.read(fixture())
        self.assertEqual(result["case_names"], list(reader.CASES))
        self.assertTrue(result["drop_join_checked"] and result["helper_final_checked"])
        value = fixture()
        for row in value["cases"]:
            row["transitions"].insert(-1, snapshot("Cleaning", row["final"]["frame"],
                                                  started=row["observed_down"]))
        self.read(value)
        value = fixture()
        for row in value["cases"]:
            row["transitions"][0] = snapshot("AwaitingStart")
        self.read(value)

    def test_stop_drop_and_final_ack_are_not_replaced_by_success_flags(self):
        for index in range(len(reader.CASES)):
            for field, bad in (("worker_joined", False), ("result_ok", not fixture()["cases"][index]["result_ok"]),
                               ("final_global_keys_up", False), ("final_target_held", True),
                               ("final_alternate_held", 1), ("elapsed_ms", 30001)):
                value = fixture()
                value["cases"][index][field] = bad
                with self.subTest(case=index, field=field), self.assertRaises(ValueError):
                    self.read(value)
            for flag in ("helper_keys_clean", "helper_final_ack", "cleanup_confirmed"):
                value = fixture()
                value["cases"][index]["final"][flag] = False
                with self.subTest(case=index, flag=flag), self.assertRaises(ValueError):
                    self.read(value)
        for index in (1, 2, 4):
            value = fixture()
            value["cases"][index]["final"]["completed"] = True
            with self.subTest(case=index), self.assertRaises(ValueError):
                self.read(value)

    def test_terminal_errors_and_order_must_match_the_actual_operation(self):
        for index, field, bad in ((3, "result_error", None), (2, "result_error", "worker failed"),
                                   (0, "observed_down", False), (1, "held_before_action", 0)):
            value = fixture()
            value["cases"][index][field] = bad
            with self.subTest(case=index, field=field), self.assertRaises(ValueError):
                self.read(value)
        value = fixture()
        value["cases"][3]["final"]["error"] = "different failure"
        with self.assertRaises(ValueError):
            self.read(value)
        for phase in ("Playing", "Cleaning"):
            value = fixture()
            early = snapshot(phase, 10, started=True, completed=True)
            value["cases"][2]["transitions"].insert(-1, early)
            with self.subTest(phase=phase), self.assertRaises(ValueError):
                self.read(value)
        value = fixture()
        value["cases"][0]["transitions"][4]["phase"] = "Playing"
        with self.assertRaises(ValueError):
            self.read(value)

    def test_pause_and_seek_require_frozen_clock_fresh_ticket_and_no_extra_edges(self):
        for field, bad in (("after_wait_frame", 1001), ("held_before", 0), ("held_after", 1),
                           ("seek_before_frame", 0), ("seek_after_frame", 1),
                           ("event_count_after_wait", 3), ("event_count_after_seek", 3),
                           ("seek_ticket_changed", False), ("resumed", False)):
            value = fixture()
            value["cases"][0]["pause"][field] = bad
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.read(value)
        # bool is equal to 1 in Python, but is never a source-clock integer.
        for field in ("frame", "after_wait_frame", "seek_before_frame"):
            value = fixture()
            row = value["cases"][0]
            for key in ("frame", "after_wait_frame", "seek_before_frame"):
                row["pause"][key] = 1
            row["transitions"][3]["frame"] = 1
            row["pause"][field] = True
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.read(value)
        value = fixture()
        value["cases"][0]["transitions"][4]["frame"] = 1
        with self.assertRaises(ValueError):
            self.read(value)
        value = fixture()
        value["cases"][0]["transitions"][5]["frame"] = 22050
        with self.assertRaises(ValueError):
            self.read(value)

    def test_raw_events_require_original_scans_tag_order_and_balanced_ownership(self):
        for trace in ([], events([(20, "down")]), events([(20, "up")]),
                      events([(20, "down"), (20, "down"), (20, "up")])):
            value = fixture()
            value["cases"][1]["target_events"] = trace
            with self.subTest(trace=trace), self.assertRaises(ValueError):
                self.read(value)
        for field, bad in (("extra", 0x5049414e), ("scan", 22), ("sequence", True),
                           ("qpc_100ns", 0), ("edge", "Down")):
            value = fixture()
            value["cases"][1]["target_events"][0][field] = bad
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.read(value)
        value = fixture()
        value["cases"][3]["alternate_events"][0]["edge"] = "down"
        with self.assertRaises(ValueError):
            self.read(value)
        value = fixture()
        row = value["cases"][1]
        row["alternate_events"] = row["target_events"][1:]
        row["alternate_events"][0]["sequence"] = 1
        row["target_events"] = row["target_events"][:1]
        with self.assertRaises(ValueError):
            self.read(value)

    def test_delivery_counters_and_actual_schedule_are_independent(self):
        for field, bad in (("total", 5), ("processed", 3), ("delivered", 4), ("restored", 1),
                           ("skipped", 1), ("deadline_failed", True), ("max_due_lag_frames", 3970)):
            value = fixture()
            value["cases"][0]["final"]["timing"][field] = bad
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.read(value)
        value = fixture()
        value["cases"][0]["target_events"][4]["scan"] = 20
        value["cases"][0]["target_events"][5]["scan"] = 20
        with self.assertRaises(ValueError):
            self.read(value)
        value = fixture()
        value["cases"][1]["final"]["timing"]["delivered"] = 0
        with self.assertRaises(ValueError):
            self.read(value)

    def test_source_clock_is_zero_before_start_and_never_regresses_before_seek(self):
        for index in range(len(reader.CASES)):
            for field, bad in (("frame", 80000), ("timing", timing())):
                value = fixture()
                value["cases"][index]["transitions"][1][field] = bad
                with self.subTest(case=index, field=field), self.assertRaises(ValueError):
                    self.read(value)
        value = fixture()
        value["cases"][0]["transitions"][2]["frame"] = 80000
        with self.assertRaises(ValueError):
            self.read(value)

    def test_interrupted_trace_starts_with_the_actual_first_scheduled_note(self):
        for index in (1, 2, 3):
            value = fixture()
            row = value["cases"][index]
            for event in row["target_events"] + row["alternate_events"]:
                event["scan"] = 21
            with self.subTest(case=index), self.assertRaises(ValueError):
                self.read(value)
        for index in (1, 2):
            value = fixture()
            row = value["cases"][index]
            row["target_events"] = events([(20, "down"), (20, "up"),
                                           (20, "down"), (20, "up")])
            row["final"]["timing"] = timing(3, 3)
            with self.subTest(case=index, replay=True), self.assertRaises(ValueError):
                self.read(value)

    def test_stop_before_start_cannot_emit_notes_or_consume_the_plan(self):
        for field, bad in (("observed_down", True), ("held_before_action", 1),
                           ("target_events", events([(20, "down"), (20, "up")]))):
            value = fixture()
            value["cases"][-1][field] = bad
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.read(value)
        for field, bad in (("frame", 1), ("timing", timing())):
            value = fixture()
            value["cases"][-1]["final"][field] = bad
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.read(value)

    def test_recovery_marker_bytes_do_not_follow_successful_summary_flags(self):
        for raw in (b"PNP09S01A", b"PNP09S01R", b"PNP09S01Cextra"):
            marker = self.root / "midi" / reader.CASES[2] / "active-session.p09"
            marker.write_bytes(raw)
            with self.subTest(marker=raw), self.assertRaises(ValueError):
                self.read(fixture())

    def test_schema_target_identity_case_set_and_scope_are_strict(self):
        for field, bad in (("cases", fixture()["cases"][:-1]), ("failures", ["actual failure"]),
                           ("physical_input_acceptance", True), ("real_game_acceptance", True),
                           ("alternate_pid", 100), ("target_pid", True),
                           ("alternate_title", "GTA V Pianino owned Assist fixture-A")):
            value = fixture()
            value[field] = bad
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.read(value)
        value = fixture()
        value["fixture"]["duration"] -= 1
        with self.assertRaises(ValueError):
            self.read(value)
        value = fixture()
        value["cases"][1], value["cases"][2] = value["cases"][2], value["cases"][1]
        with self.assertRaises(ValueError):
            self.read(value)
        with self.assertRaises(ValueError):
            reader.read_native(b'{"failures":[],"failures":["hidden"]}', self.root)


class ExactMidiInvocation(unittest.TestCase):
    def test_shared_runner_bytes_exit_and_commit_bind_the_separate_midi_receipt(self):
        with tempfile.TemporaryDirectory(prefix="midi-invocation-unit-") as temporary:
            root = Path(temporary)
            native = root / "native"
            for name in reader.CASES:
                folder = native / "midi" / name
                folder.mkdir(parents=True)
                (folder / "active-session.p09").write_bytes(b"PNP09S01C")
            binary = b"MZsynthetic-midi-reader-fixture-never-executed"
            (root / "assist_native_probe.exe").write_bytes(binary)
            (native / "midi-native.json").write_text(json.dumps(fixture()))
            invocation = dict(schema="pianino.unified-r2.assist-invocation.v1", commit="1"*40,
                              exe_bytes=len(binary), exe_sha256=sha256(binary).hexdigest(),
                              arguments=["native"], physical_input=False, physical_game=False)
            (root / "invocation.json").write_text(json.dumps(invocation))
            (root / "exit.json").write_text('{"code":0,"elapsed_ms":40000}')
            result = reader.verify(root, "1"*40)
            self.assertTrue(result["passed"])
            self.assertFalse(result["physical_input"] or result["physical_sound"]
                             or result["physical_game"] or result["production_acceptance"])
            with self.assertRaises(ValueError):
                reader.verify(root, "2"*40)
            for code in (1, "timeout", False):
                (root / "exit.json").write_text(json.dumps(dict(code=code, elapsed_ms=40000)))
                with self.subTest(code=code), self.assertRaises(ValueError):
                    reader.verify(root, "1"*40)
            (root / "exit.json").write_text('{"code":0,"elapsed_ms":40000}')
            (root / "assist_native_probe.exe").write_bytes(binary + b"modified")
            with self.assertRaises(ValueError):
                reader.verify(root, "1"*40)


if __name__ == "__main__":
    unittest.main()
