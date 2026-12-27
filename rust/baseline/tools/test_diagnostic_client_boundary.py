"""Portable refusal/ordering controls; synthetic metadata is not native evidence."""
import copy
import contextlib
import gzip
import hashlib
import io
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest

from accessibility_window import Client
from diagnostic_client_boundary import ExitBoundary, ObservedEvidence, run_finalized
from diagnostic_client_boundary_receipt import (BOUNDS, CLASS, EXE_SHA256, PHASES, PRODUCT, SCHEMA,
    command_anchor, guard_cached_sources, parse, pin, row_hash, validate_finalization, validate_trace)


def evidence(pid=100, owner=1000, panel_base=2000):
    value = dict(commit=PRODUCT, exe_sha256=EXE_SHA256, passed=False,
        error="ValueError: T34 short repeated-close resource screen exceeded limits",
        process=dict(pid=pid, hwnd=owner), client_startup=dict(pid=pid + 1), commands=[],
        cycle_uia_second=dict(client_startup=dict(pid=pid + 2), commands=[]),
        cycles=[dict(index=i, panel=panel_base + i) for i in range(1, 51)])

    def add(session, label, **request):
        rows = session["commands"]
        rows.append(dict(ordinal=len(rows) + 1, label=label, request=request,
                         response_bytes=31, response_sha256=row_hash(dict(label=label, pid=pid))))

    add(value, "home_bind", op="bind", pid=pid, hwnd=owner)
    for label, ident in (("home_controls", "home.controls"), ("search", "controls.find")):
        add(value, label, op="invoke", id=ident, text="", number=0)
    add(value, "query", op="set-value", id="controls.find", text="диагностика отчёт", number=0)
    add(value, "search_snapshot", op="snapshot")
    add(value, "open", op="invoke", id="controls.open-diagnostics", text="", number=0)
    add(value, "diagnostics_bind", op="bind-native-settings", hwnd=panel_base + 1, pid=pid)
    for index in range(1, 51):
        session = value if index <= 25 else value["cycle_uia_second"]
        if index > 1:
            add(session, f"owner_bind_{index}", op="bind", hwnd=owner, pid=pid)
            add(session, f"find_{index}", op="invoke", id="controls.find", text="", number=0)
            add(session, f"query_{index}", op="set-value", id="controls.find", text="диагностика отчёт", number=0)
            add(session, f"open_{index}", op="invoke", id="controls.open-diagnostics", text="", number=0)
            add(session, f"panel_bind_{index}", op="bind-native-settings", hwnd=panel_base + index, pid=pid)
        add(session, f"close_{index}", op="invoke", id="114", text="", number=0)
        if index in (25, 50):
            add(session, "client_quit", op="quit")
    return value


def fixture():
    original, reference = evidence(), evidence(300, 3000, 4000)
    identity = dict(pid=100, created_100ns=100000, owner_hwnd=1000, exe_sha256=EXE_SHA256)
    clients = [dict(pid=101, created_100ns=110000), dict(pid=102, created_100ns=120000)]
    trace = dict(schema=SCHEMA, collector_commit="a" * 40, workload_commit=PRODUCT, exe_sha256=EXE_SHA256,
        collector_sources=[], workload_sources=[], diagnostic_only=True, instrumented_run=True, atomic_with_resources=False,
        full_t34=False, root_cause_proven=False, bounds=copy.deepcopy(BOUNDS), identity=identity, clients=clients,
        reference={}, original_cycles={}, progress={}, original_passed=False, original_error=original["error"], snapshots=[])
    waited = 1_200_000_000
    for index, phase in enumerate(PHASES):
        start = 1_000_000_000 + index * 100_000_000
        if index >= 4:
            start += 400_000_000
        if phase == "quiet_150ms":
            start += 100_000_000
        client = clients[0 if index < 5 else 1]
        cycle = 26 if phase == "cycle26_settled" else 25
        live = phase in ("open_26", "panel_bind_26")
        windows = [dict(hwnd=1000, pid=100, tid=10, class_name="Pianino.Studio", visible=True, parent_hwnd=0, owner_hwnd=0)]
        if live:
            windows.append(dict(hwnd=2026, pid=100, tid=10, class_name=CLASS, visible=True, parent_hwnd=0, owner_hwnd=1000))
        trace["snapshots"].append(dict(ordinal=index + 1, phase=phase, started_ns=start, finished_ns=start + 1000,
            identity=copy.deepcopy(identity), client=dict(**client, exit_code=0 if index in (2, 3, 4) else None),
            wait_returned_ns=waited if index in (2, 3, 4) else None, preceding_cycle=cycle,
            preceding_cycle_sha256=row_hash(original["cycles"][cycle - 1]), command=command_anchor(original, phase),
            resources=dict(private_bytes=100000, working_set_bytes=150000, handles=270, gdi=51, user_objects=14, cpu_100ns=1000 + index),
            handle_types=dict(status="observed", count=270, by_type={"18": 270}),
            windows=dict(status="observed", windows=windows, pid=100, owner_hwnd=1000,
                         started_ns=start + 100, finished_ns=start + 500, enumerated_candidates=len(windows), distinct_candidates=len(windows)),
            panel_alive=live, panel_hwnd=2026 if live else None))
    return trace, original, reference


class ReaderControls(unittest.TestCase):
    def setUp(self):
        self.trace, self.original, self.reference = fixture()

    def verify(self):
        return validate_trace(self.trace, self.original, self.reference)

    def test_complete_metadata_never_accepts_t34_or_allocation_owner(self):
        result = self.verify()
        self.assertTrue(result["diagnostic_reader_passed"])
        self.assertTrue(result["all_snapshots_observed"])
        self.assertFalse(result["original_screen_passed"])
        self.assertFalse(result["full_t34"])
        self.assertFalse(result["root_cause_proven"])

    def test_actual_native_coarse_clock_spans_preserve_the_failed_resource_gate(self):
        root = Path(__file__).parent / "fixtures/c13-client-boundary"
        origin = json.loads((root / "origin.json").read_text())
        values = {}
        for name, expected in origin["files"].items():
            with gzip.open(root / (name + ".gz"), "rb") as source:
                raw = source.read(expected["bytes"] + 1)
            self.assertEqual(len(raw), expected["bytes"])
            self.assertEqual(hashlib.sha256(raw).hexdigest(), expected["sha256"])
            values[name] = parse(raw)
        trace = values["client-boundary.json"]
        original = values["cycles.json"]
        reference = values["client-boundary-reference.json"]
        self.assertEqual(trace["collector_commit"], origin["controller_commit"])
        self.assertTrue(any(row["started_ns"] == row["finished_ns"] for row in trace["snapshots"]))
        result = validate_trace(trace, original, reference)
        self.assertTrue(result["diagnostic_reader_passed"])
        self.assertFalse(result["original_screen_passed"])
        self.assertFalse(result["full_t34"])
        self.assertFalse(result["root_cause_proven"])
        # Equal ticks are permitted; reversing one span remains invalid.
        changed = copy.deepcopy(trace)
        changed["snapshots"][0]["finished_ns"] -= 1
        with self.assertRaisesRegex(ValueError, "time/byte bound"):
            validate_trace(changed, original, reference)

    def test_missing_reordered_or_duplicate_phase_refused(self):
        for change in (lambda rows: rows.pop(3), lambda rows: rows.reverse(),
                       lambda rows: rows.__setitem__(4, copy.deepcopy(rows[3]))):
            with self.subTest(change=change):
                self.setUp()
                change(self.trace["snapshots"])
                with self.assertRaises(ValueError):
                    self.verify()

    def test_process_generation_and_client_reuse_refused(self):
        for key in ("pid", "created_100ns", "owner_hwnd", "exe_sha256"):
            with self.subTest(key=key):
                self.setUp()
                self.trace["snapshots"][4]["identity"][key] = 1 if key != "exe_sha256" else "0" * 64
                with self.assertRaisesRegex(ValueError, "identity"):
                    self.verify()
        self.setUp()
        self.trace["snapshots"][5]["client"] = dict(self.trace["snapshots"][0]["client"])
        with self.assertRaisesRegex(ValueError, "client changed"):
            self.verify()

    def test_quiet_time_missing_wait_and_backwards_clock_refused(self):
        for index, key, value in ((3, "started_ns", 1_250_000_000), (4, "wait_returned_ns", None),
                                  (6, "started_ns", 1), (3, "finished_ns", 99_000_000_000)):
            with self.subTest(index=index, key=key):
                self.setUp()
                self.trace["snapshots"][index][key] = value
                with self.assertRaises(ValueError):
                    self.verify()

    def test_operation_substitution_refused_even_with_rebound_anchor(self):
        self.original["cycle_uia_second"]["commands"][1]["request"]["op"] = "toggle"
        self.trace["snapshots"][7]["command"] = command_anchor(self.original, "find_26")
        with self.assertRaisesRegex(ValueError, "operation stream"):
            self.verify()

    def test_non_boundary_extra_action_refused(self):
        self.original["commands"][0]["request"]["op"] = "watch"
        with self.assertRaisesRegex(ValueError, "operation stream"):
            self.verify()

    def test_foreign_bind_does_not_disappear_in_normalization(self):
        self.original["cycle_uia_second"]["commands"][4]["request"]["hwnd"] += 5000
        with self.assertRaisesRegex(ValueError, "foreign command panel"):
            self.verify()

    def test_wrong_response_or_preceding_sample_refused(self):
        for change in (lambda row: row["command"].update(response_sha256="0" * 64),
                       lambda row: row.update(preceding_cycle_sha256="0" * 64)):
            with self.subTest(change=change):
                self.setUp()
                change(self.trace["snapshots"][6])
                with self.assertRaisesRegex(ValueError, "binding"):
                    self.verify()

    def test_live_after_actual_wait_and_late_window_refused(self):
        self.trace["snapshots"][2]["client"]["exit_code"] = None
        with self.assertRaisesRegex(ValueError, "exit state"):
            self.verify()
        self.setUp()
        self.trace["snapshots"][-1]["panel_alive"] = True
        with self.assertRaisesRegex(ValueError, "panel liveness"):
            self.verify()

    def test_unknown_metadata_is_explicit_and_never_complete(self):
        row = self.trace["snapshots"][4]
        row["windows"].update(status="refused", windows=[], reason="time-bound")
        row.update(panel_alive=None, panel_hwnd=None, handle_types=dict(status="unavailable", ntstatus="c0000003"))
        result = self.verify()
        self.assertFalse(result["all_snapshots_observed"])
        self.assertEqual(len(result["refusals"]), 2)
        row["panel_alive"] = False
        with self.assertRaisesRegex(ValueError, "promoted"):
            self.verify()

    def test_changed_bounds_claim_or_raw_outcome_refused(self):
        for key, value in (("full_t34", True), ("original_passed", True), ("workload_commit", "b" * 40)):
            with self.subTest(key=key):
                self.setUp()
                self.trace[key] = value
                with self.assertRaises(ValueError):
                    self.verify()

    def test_duplicate_and_nonfinite_json_refused(self):
        for raw in (b'{"phase":1,"phase":2}', b'{"started_ns":NaN}'):
            with self.assertRaises(ValueError):
                parse(raw)

    def test_first_exit_anchor_does_not_require_future_second_client(self):
        original = evidence()
        del original["cycle_uia_second"]
        self.assertEqual(command_anchor(original, "before_quit")["label"], "close_25")
        self.assertEqual(command_anchor(original, "quit_ack")["label"], "client_quit")

    def test_cached_original_helper_must_have_exact_old_path_and_bytes(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            name = "rust/baseline/tools/boundary_test_dependency.py"
            original = root / name
            original.parent.mkdir(parents=True)
            original.write_bytes(b"VALUE = 1\n")
            expected = pin(original.read_bytes(), name)
            modules = {"boundary_test_dependency": SimpleNamespace(__file__=str(original))}
            guard_cached_sources(root, [expected], modules)
            original.write_bytes(b"VALUE = 2\n")
            with self.assertRaisesRegex(ValueError, "bytes differ"):
                guard_cached_sources(root, [expected], modules)
            other = root / "collector" / name
            other.parent.mkdir(parents=True)
            other.write_bytes(b"VALUE = 1\n")
            modules["boundary_test_dependency"].__file__ = str(other)
            with self.assertRaisesRegex(ValueError, "another checkout"):
                guard_cached_sources(root, [expected], modules)


class Clock:
    def __init__(self):
        self.now, self.sleeps = 1_000_000_000, []

    def __call__(self):
        self.now += 1_000_000
        return self.now

    def sleep(self, duration):
        if duration < 0:
            raise ValueError("negative sleep")
        self.sleeps.append(duration)
        self.now += round(duration * 1_000_000_000)


class OriginalFinishControls(unittest.TestCase):
    def client(self, call_error=None, wait_error=None):
        calls = []
        process = SimpleNamespace(pid=42, returncode=None)
        process.stdin = SimpleNamespace(close=lambda: calls.append("stdin_close"))

        def wait(*args, **kwargs):
            calls.append(("actual_wait", args, kwargs))
            if wait_error:
                raise wait_error
            process.returncode = 0
            return 0

        def call(label, operation, **arguments):
            calls.append((label, operation, arguments))
            if call_error:
                raise call_error
            return {"ok": True, "result": True}

        process.wait = wait
        client = SimpleNamespace(process=process, evidence={}, call=call, cleanup=lambda: calls.append("cleanup"))
        return client, calls

    def test_actual_original_finish_is_invoked_once_without_extra_uia(self):
        client, calls = self.client()
        clock, seen = Clock(), []
        before_call, before_wait = client.call, client.process.wait

        def observe(phase, owner, waited):
            self.assertIs(owner, client)
            seen.append((phase, clock(), waited))

        hooks = ExitBoundary(client, observe, clock, clock.sleep)
        hooks.install()
        Client.finish(client)  # Execute the existing method, not a copied implementation.
        self.assertEqual(calls, [("client_quit", "quit", {}), "stdin_close", ("actual_wait", (), {"timeout": 10}), "cleanup"])
        self.assertEqual([row[0] for row in seen], ["quit_ack", "wait_returned", "quiet_150ms", "quiet_500ms"])
        self.assertGreaterEqual(seen[2][1] - seen[2][2], 150_000_000)
        self.assertGreaterEqual(seen[3][1] - seen[3][2], 500_000_000)
        self.assertTrue(all(0 <= value <= .025 for value in clock.sleeps))
        self.assertIs(client.call, before_call)
        self.assertIs(client.process.wait, before_wait)
        self.assertEqual(client.evidence["client_exit"], 0)

    def test_call_wait_and_observation_errors_propagate_and_restore(self):
        for failure in ("call", "wait", "quit_ack", "quiet_150ms"):
            with self.subTest(failure=failure):
                error = RuntimeError(failure)
                client, _ = self.client(error if failure == "call" else None, error if failure == "wait" else None)
                before_call, before_wait = client.call, client.process.wait
                clock = Clock()

                def observe(phase, _owner, _waited):
                    if phase == failure:
                        raise error

                hooks = ExitBoundary(client, observe, clock, clock.sleep)
                hooks.install()
                with self.assertRaises(RuntimeError) as caught:
                    Client.finish(client)
                self.assertIs(caught.exception, error)
                self.assertIs(client.call, before_call)
                self.assertIs(client.process.wait, before_wait)

    def test_container_observers_run_after_actual_sample_and_only_cycle26(self):
        seen = []
        value = ObservedEvidence({}, lambda phase, row: seen.append((phase, value["client_transition"][phase] is row)),
                                 lambda row: seen.append((row["index"], len(value["cycles"]))))
        value["cycles"], value["client_transition"] = [], {}
        for i in range(1, 51):
            value["cycles"].append(dict(index=i))
        sample = {"handles": 271}
        value["client_transition"]["before_exit"] = sample
        self.assertEqual(seen, [(26, 26), ("before_exit", True)])

    def test_double_finalization_failure_preserves_primary_and_attempts_cleanup(self):
        primary, secondary = ValueError("strict resource failure"), OSError("cannot write sidecar")
        calls, reports = [], []

        def fail(error):
            raise error

        with self.assertRaises(ValueError) as caught:
            run_finalized(lambda: fail(primary), (
                ("write-boundary", lambda: fail(secondary)),
                ("close-observer", lambda: (calls.append("closed"), fail(RuntimeError("close failed")))),
            ), lambda error, failures: reports.append((error, failures)))
        self.assertIs(caught.exception, primary)
        self.assertEqual(calls, ["closed"])
        self.assertEqual(reports[0][0], "ValueError: strict resource failure")
        self.assertEqual([row["stage"] for row in reports[0][1]], ["write-boundary", "close-observer"])
        with self.assertRaisesRegex(ValueError, "finalization failed"):
            validate_finalization(dict(schema="pianino.client-boundary-finalize.v1", workload_error=reports[0][0],
                                       finalization_errors=reports[0][1]), dict(error=reports[0][0]))

    def test_successful_body_cannot_hide_finalization_failure(self):
        error = OSError("close failed")

        def fail():
            raise error

        with self.assertRaises(OSError) as caught:
            run_finalized(lambda: 42, (("close-observer", fail),), lambda _error, _failures: None)
        self.assertIs(caught.exception, error)

    def test_terminal_sidecar_failure_does_not_replace_original_failure(self):
        primary = ValueError("original workload")

        def body():
            raise primary

        def report(_error, _failures):
            raise OSError("terminal sidecar unavailable")

        with contextlib.redirect_stderr(io.StringIO()) as error_stream:
            with self.assertRaises(ValueError) as caught:
                run_finalized(body, (), report)
        self.assertIs(caught.exception, primary)
        self.assertIn("terminal sidecar unavailable", error_stream.getvalue())


if __name__ == "__main__":
    unittest.main()
