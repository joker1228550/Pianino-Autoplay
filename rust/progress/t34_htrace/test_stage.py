"""Stage source closure and pre-cleanup observation controls, without UIA."""
import copy
import hashlib
from pathlib import Path
import re
import tempfile
from types import SimpleNamespace
import unittest

from binding import harness_binding, source_binding
from failure import METRICS, metric_batch, observe_failure
from stage_client import INPUTS, STACK_LIMIT_CHARS, prepare_generated, render_sources, source_receipt

REPO = Path(__file__).resolve().parents[3]
BASELINE = REPO / "rust/baseline/tools"


class StageSources(unittest.TestCase):
    def test_generated_action_preserves_the_exact_order_and_count_of_uia_calls(self):
        generated = render_sources(BASELINE)
        old = (BASELINE / "accessibility_client.cs").read_text()
        new = generated["accessibility_client.cs"].decode()
        marker = "    public static object Action("
        self.assertEqual(new[:new.index(marker)], old[:old.index(marker)])
        old_action, new_action = old[old.index(marker):], new[new.index(marker):]
        calls = re.compile(r"\b(Find|GetCurrentPattern|Invoke|Toggle|SetFocus|Select|AddToSelection|"
                           r"RemoveFromSelection|SetValue|GetRuntimeId|FindAll|FindFirst)\s*\(")
        self.assertEqual(calls.findall(new_action), calls.findall(old_action))
        self.assertEqual(calls.findall(new_action).count("Invoke"), 1)
        self.assertNotRegex(new_action, r"\b(for|while)\s*\(")
        self.assertIn('error.Data["pianino_uia_action_stage"] = actionStage;\n            throw;', new_action)
        self.assertEqual(new_action.count('string actionStage = "find";'), 1)
        self.assertEqual(new_action.count('actionStage = "pattern";'), 1)
        self.assertEqual(new_action.count('actionStage = "invoke";'), 1)

    def test_stack_is_bounded_and_original_innermost_exception_fields_are_preserved(self):
        ps = render_sources(BASELINE)["accessibility_client.ps1"].decode()
        old = (BASELINE / "accessibility_client.ps1").read_text()
        for field in ("error = $cause.GetType().FullName", "hresult = $cause.HResult",
                      "message = $cause.Message"):
            self.assertIn(field, ps)
        self.assertEqual(ps.split("        } catch {", 1)[0], old.split("        } catch {", 1)[0])
        self.assertIn("$actionStage = $null", ps)
        self.assertIn("$cause.Data.Contains('pianino_uia_action_stage')", ps)
        self.assertIn(f"[Math]::Min($originalStack.Length, {STACK_LIMIT_CHARS})", ps)
        self.assertIn("$response.exception_stack_truncated", ps)
        self.assertNotIn("GetRuntimeId", ps)

    def test_changed_baseline_source_is_refused_before_generation(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            for name in INPUTS:
                (root / name).write_bytes((BASELINE / name).read_bytes())
            for name in INPUTS:
                raw = (root / name).read_bytes()
                (root / name).write_bytes(raw + b"\n")
                with self.subTest(name=name), self.assertRaisesRegex(ValueError, "source differs"):
                    render_sources(root)
                (root / name).write_bytes(raw)

    def test_generated_files_are_exact_and_cannot_overwrite_an_existing_client(self):
        with tempfile.TemporaryDirectory() as folder:
            script, receipt = prepare_generated(BASELINE, folder)
            generated = render_sources(BASELINE)
            self.assertEqual(receipt, source_receipt(generated))
            for name, raw in generated.items():
                self.assertEqual((script.parent / name).read_bytes(), raw)
            with self.assertRaises(FileExistsError):
                prepare_generated(BASELINE, folder)
            self.assertEqual(receipt["additional_uia_reads"], 0)
            self.assertEqual(receipt["action_retries"], 0)

    def test_whole_harness_manifest_and_original_baseline_bind_exact_files(self):
        manifest = harness_binding(REPO)
        self.assertEqual(len(manifest["files"]), 26)
        for row in manifest["files"]:
            raw = (REPO / row["file"]).read_bytes()
            self.assertEqual((len(raw), hashlib.sha256(raw).hexdigest()), (row["bytes"], row["sha256"]))
        self.assertEqual(source_binding(REPO)["files"], 340)


class FailureObservation(unittest.TestCase):
    def proof(self):
        events = []
        process = SimpleNamespace(pid=42)
        process.poll = lambda: events.append("poll") or None
        ui = SimpleNamespace(process_id=lambda h: 42, is_window=lambda h: True,
                             enabled=lambda h: True)

        def pid(hwnd, pointer):
            pointer._obj.value = 42
            return 7

        def send(hwnd, message, key, lp, flags, timeout, pointer):
            events.append(("metric", key, timeout))
            pointer._obj.value = key
            return 1

        ui.pid, ui.send = pid, send
        debugger = SimpleNamespace(closed=False, running=True, reader_error=None,
                                   process=SimpleNamespace(poll=lambda: None))

        def checkpoint(phase, body):
            events.append(("checkpoint", phase))
            debugger.running = False
            return {"file": "10-failure_observed.raw", "sha256": "a" * 64, "pid": 42}

        def finish():
            events.append("detach")
            debugger.closed = True

        debugger.checkpoint, debugger.finish = checkpoint, finish
        command = {"label": "open_32", "request": {"op": "invoke", "id": "controls.open-diagnostics"}}
        response = {"ok": False, "error": "OriginalError", "hresult": -2147220991,
                    "action_stage": "pattern", "exception_stack": "original stack"}
        client = SimpleNamespace(process=SimpleNamespace(pid=43, poll=lambda: None),
            last_response=response, evidence={"commands": [command]})
        proof = SimpleNamespace(host=SimpleNamespace(process=process, main=99), handle=88,
            ui=ui, debugger=debugger, client=client,
            evidence={"trace_status": "failed", "trace_error": "ValueError: original UIA refusal"},
            save=lambda: events.append("save"))
        return proof, events

    def test_observation_precedes_detach_and_preserves_the_original_failure(self):
        proof, events = self.proof()
        original = copy.deepcopy(proof.evidence)
        report = observe_failure(proof)
        self.assertTrue(report["ownership"]["ownership_verified"])
        self.assertIsNone(report["ownership"]["exit_code"])
        self.assertEqual([r["metric"] for r in report["native_metrics"]["rows"]], list(METRICS))
        self.assertEqual(report["failure_checkpoints_attempted"], 1)
        self.assertEqual(events[-3:], ["save", ("checkpoint", "failure_observed"), "detach"])
        self.assertTrue(report["normal_detach"])
        self.assertEqual(report["uia_requests_added"], 0)
        self.assertEqual(proof.evidence["trace_error"], original["trace_error"])
        self.assertEqual(proof.evidence["trace_status"], "failed")

    def test_actual_exit_or_foreign_owner_prevents_native_and_debugger_calls(self):
        for mode in ("exited", "foreign"):
            proof, events = self.proof()
            if mode == "exited":
                proof.host.process.poll = lambda: 123
            else:
                proof.ui.process_id = lambda h: 77
            report = observe_failure(proof)
            with self.subTest(mode=mode):
                self.assertFalse(report["ownership"]["ownership_verified"])
                self.assertEqual(report["native_metrics"]["status"], "skipped")
                self.assertEqual(report["failure_checkpoints_attempted"], 0)
                self.assertFalse(any(isinstance(e, tuple) for e in events))

    def test_stopped_debugger_never_receives_synchronous_native_metrics(self):
        proof, events = self.proof()
        proof.debugger.running = False
        report = observe_failure(proof)
        self.assertEqual(report["native_metrics"]["status"], "skipped")
        self.assertEqual(report["failure_checkpoints_attempted"], 0)
        self.assertFalse(any(isinstance(e, tuple) for e in events))

    def test_native_timeout_stops_the_batch_without_retry(self):
        proof, events = self.proof()
        proof.ui.send = lambda *args: events.append("send_failed") or 0
        report = observe_failure(proof)
        rows = report["native_metrics"]["rows"]
        self.assertEqual(report["native_metrics"]["status"], "message-failed")
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0]["timeout_ms"], 250)
        self.assertEqual(events.count("send_failed"), 1)

    def test_total_metric_deadline_stops_before_another_request(self):
        proof, events = self.proof()
        times = iter((0, .1, .11, .12, 3.1, 3.2))
        report = metric_batch(proof, {"ownership_verified": True, "owner_hwnd": 99}, lambda: next(times))
        self.assertEqual(report["status"], "bounded-stop")
        self.assertEqual(len(report["rows"]), 1)

    def test_debugger_failure_is_recorded_without_replacing_the_uia_error(self):
        for stage in ("checkpoint", "detach"):
            proof, events = self.proof()
            def fail(*args):
                raise RuntimeError("debugger failed")
            if stage == "checkpoint":
                proof.debugger.checkpoint = fail
            else:
                proof.debugger.finish = fail
            report = observe_failure(proof)
            with self.subTest(stage=stage):
                self.assertEqual(report["errors"], ["RuntimeError: debugger failed"])
                self.assertEqual(report["failure_checkpoints_attempted"], 1)
                self.assertFalse(report["normal_detach"])
                self.assertEqual(proof.evidence["trace_error"], "ValueError: original UIA refusal")
                self.assertEqual(proof.evidence["trace_status"], "failed")


if __name__ == "__main__":
    unittest.main()
