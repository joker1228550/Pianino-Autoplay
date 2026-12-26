"""Refusal controls for the detached native Assist reader; synthetic data only."""
from hashlib import sha256
import json
from pathlib import Path
import tempfile
import unittest

import unified_r2_assist_probe as reader


def edge(sequence, down, *, tag=0, scan=0x14):
    return dict(sequence=sequence, scan=scan, edge="down" if down else "up",
                extra=tag, qpc_100ns=1000 + sequence)


def snapshot(phase, frame=0, completed=False, error=None):
    closed = phase == "Closed"
    started = phase not in ("Preparing", "AwaitingStart")
    return dict(phase=phase, frame=frame, duration=reader.DURATION, origin_frame=reader.ORIGIN,
                assigned_total=1, committed_phrases=int(started), scheduled_edges=2 if closed else 0,
                hits=0, wrong=0, points=0, misses=int(completed), completed=completed,
                cleanup_confirmed=closed, helper_keys_clean=closed, helper_final_ack=closed,
                observer_started=started, observer_stopped=closed, error=error)


def fixture():
    observer = dict(requested_ns=100, before_ns=200, current_ns=400, captured_ns=600,
        before_sequence=0, current_sequence=1, captured_sequence=2, event_count=2,
        origins=["Injected", "Injected"], current_nonconsuming=True, synthetic_held_excluded=True,
        current_held_scan=False, captured_held_scan=False, focus_return_rejected=True,
        focus_error="fixture focus loss", shutdown_ok=True,
        physical_events=[dict(sequence=i+1, at_ns=300+i*200, scan=0x14, edge=kind,
                              origin="Injected", repeat=False) for i, kind in enumerate(("Down", "Up"))],
        target_events=[edge(1, True, tag=reader.TAG), edge(2, False, tag=reader.TAG)])
    cases = []
    for name in reader.CASES:
        completed, failed = name in reader.CASES[:2], name == "focus-loss"
        phases = [snapshot("Preparing"), snapshot("AwaitingStart"), snapshot("Playing", 1)]
        if name == reader.CASES[0]:
            phases += [snapshot("Paused", 25000), snapshot("Playing", 25000)]
        elif not completed:
            phases += [snapshot("Playing", 85000)]
        final = snapshot("Closed", reader.DURATION if completed else 85000,
                         completed, "fixture focus loss" if failed else None)
        if name == reader.CASES[0]:
            final["scheduled_edges"] = 1
        phases.append(final)
        cases.append(dict(name=name, elapsed_ms=3000, worker_joined=True, final_target_held=0,
            final_global_keys_up=True, result_ok=not failed, result_error=final["error"],
            pause_frame=25000 if name == reader.CASES[0] else None,
            paused_frame_after=25000 if name == reader.CASES[0] else None,
            pause_target_held_before=1 if name == reader.CASES[0] else None,
            pause_target_held_after=0 if name == reader.CASES[0] else None,
            transitions=phases, final=final,
            target_events=[edge(1, True)] if failed else [edge(1, True), edge(2, False)]))
    return dict(schema="pianino-assist-native-probe-v1", physical_input_acceptance=False,
                real_game_acceptance=False, target_pid=100, target_title="GTA V Pianino owned Assist fixture",
                observer=observer, cases=cases, failures=[])


class NativeAssistReader(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="assist-reader-unit-")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        for name in reader.CASES:
            (self.root / name).mkdir()
            (self.root / name / "active-session.p09").write_bytes(b"PNP09S01C")

    def read(self, value):
        return reader.read_native(json.dumps(value).encode(), self.root)

    def test_complete_synthetic_receipt_is_read_without_executing_any_binary(self):
        self.assertEqual(self.read(fixture())["case_names"], list(reader.CASES))
        value = fixture()
        for case in value["cases"][:-1]:
            case["transitions"].insert(-1, snapshot("Cleaning", case["final"]["frame"]))
        self.assertEqual(self.read(value)["case_names"], list(reader.CASES))

    def test_observer_success_flags_do_not_replace_raw_provenance_and_fresh_clock(self):
        for field, value in (("before_ns", 99), ("captured_ns", 300), ("current_sequence", 2),
                             ("physical_events", []), ("current_held_scan", True),
                             ("focus_error", None), ("shutdown_ok", False),
                             ("origins", ["Physical", "Physical"])):
            with self.subTest(field=field):
                receipt = fixture()
                receipt["observer"][field] = value
                with self.assertRaises(ValueError):
                    self.read(receipt)
        for field, value in (("origin", "Physical"), ("repeat", True), ("at_ns", 500),
                             ("scan", 0x15), ("sequence", 2), ("edge", "Up")):
            receipt = fixture()
            receipt["observer"]["physical_events"][0][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.read(receipt)

    def test_changed_order_early_completion_injected_score_and_unjoined_worker_are_refused(self):
        for name in reader.CASES:
            for field, value in (("hits", 1), ("wrong", 1), ("points", 1), ("helper_final_ack", False),
                                 ("observer_stopped", False), ("cleanup_confirmed", False),
                                 ("assigned_total", 0), ("scheduled_edges", 0)):
                with self.subTest(name=name, field=field):
                    receipt = fixture()
                    case = receipt["cases"][reader.CASES.index(name)]
                    case["final"][field] = value
                    with self.assertRaises(ValueError):
                        self.read(receipt)
        for field, value in (("worker_joined", False), ("elapsed_ms", 0), ("final_target_held", True),
                             ("final_global_keys_up", False), ("paused_frame_after", 25001),
                             ("pause_target_held_before", 0), ("pause_target_held_after", 1)):
            receipt = fixture()
            receipt["cases"][0][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.read(receipt)
        receipt = fixture()
        receipt["cases"][0]["transitions"][2]["completed"] = True
        with self.assertRaises(ValueError):
            self.read(receipt)
        receipt = fixture()
        receipt["cases"][-1]["final"]["error"] = "failed worker hidden by Drop"
        with self.assertRaises(ValueError):
            self.read(receipt)

    def test_real_native_key_sequence_and_independent_recovery_bytes_are_required(self):
        for trace in ([], [edge(1, True)], [edge(1, False)], [edge(1, True), edge(2, True)],
                      [edge(1, True, tag=reader.TAG), edge(2, False, tag=reader.TAG)]):
            receipt = fixture()
            receipt["cases"][2]["target_events"] = trace
            with self.subTest(trace=trace), self.assertRaises(ValueError):
                self.read(receipt)
        for raw in (b"PNP09S01A", b"PNP09S01R", b"fake clean"):
            (self.root / reader.CASES[-1] / "active-session.p09").write_bytes(raw)
            with self.subTest(marker=raw), self.assertRaises(ValueError):
                self.read(fixture())

    def test_missing_cases_failures_or_acceptance_promotion_are_refused(self):
        for field, value in (("cases", fixture()["cases"][:-1]), ("failures", ["fixture failure"]),
                             ("real_game_acceptance", True), ("physical_input_acceptance", True)):
            receipt = fixture()
            receipt[field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.read(receipt)
        with self.assertRaises(ValueError):
            reader.parse(b'{"failures":[],"failures":["hidden"]}')


class ExactInvocation(unittest.TestCase):
    def setUp(self):
        NativeAssistReader.setUp(self)

    def test_byte_bound_runner_exit_and_commit_are_required(self):
        directory = self.root / "execution"
        directory.mkdir()
        (directory / "native").mkdir()
        for name in reader.CASES:
            (directory / "native" / name).mkdir()
            (directory / "native" / name / "active-session.p09").write_bytes(b"PNP09S01C")
        binary = b"MZsynthetic-reader-fixture-never-executed"
        (directory / "assist_native_probe.exe").write_bytes(binary)
        (directory / "native/assist-native.json").write_text(json.dumps(fixture()))
        invocation = dict(schema="pianino.unified-r2.assist-invocation.v1", commit="1"*40,
                          exe_bytes=len(binary), exe_sha256=sha256(binary).hexdigest(), arguments=["native"],
                          physical_input=False, physical_game=False)
        (directory / "invocation.json").write_text(json.dumps(invocation))
        (directory / "exit.json").write_text('{"code":0,"elapsed_ms":30000}')
        self.assertTrue(reader.verify(directory, "1"*40)["passed"])
        for commit in ("2"*40, "0"*40):
            with self.assertRaises(ValueError):
                reader.verify(directory, commit)
        for code in (1, "timeout", False):
            (directory / "exit.json").write_text(json.dumps(dict(code=code, elapsed_ms=30000)))
            with self.assertRaises(ValueError):
                reader.verify(directory, "1"*40)
        (directory / "exit.json").write_text('{"code":0,"elapsed_ms":30000}')
        (directory / "assist_native_probe.exe").write_bytes(binary + b"changed")
        with self.assertRaises(ValueError):
            reader.verify(directory, "1"*40)


if __name__ == "__main__":
    unittest.main()
