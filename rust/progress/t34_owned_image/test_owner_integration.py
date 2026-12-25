"""Owned thread lifetime integration; no Windows process or native API call."""
from pathlib import Path
import json
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import disk_capture
import disk_receipt
import owner_thread
from test_owner_thread import FakeApi, FakeClock, FakeOwned, FRAMES, HWND, NONCE, PID, TID


class OwnerIntegrationTests(unittest.TestCase):
    def harness(self, *, constructor_error=False, controller_error=False,
                sample_error=False, detach_error=False, close_error=False):
        calls = []
        pool = disk_capture.Pool()
        pool.collect = lambda controller: calls.append("held-images")
        pool.mark = lambda name, details: calls.append(name)

        class Owner:
            def __init__(self, owned, hwnd):
                calls.append(("hold-owner", owned.process.pid, hwnd))
                self.closed = False
                if constructor_error:
                    raise owner_thread.OwnerThreadError("owner open failed", {"status": "failed", "close": True})

            def sample(self, frame, verify_paused, *, nonce):
                verify_paused()
                calls.append(("owner-sample", frame["phase"], nonce))
                if sample_error:
                    raise ValueError("owner generation drift")

            def close(self):
                if not self.closed:
                    calls.append("owner-close")
                    self.closed = True
                if close_error:
                    raise ValueError("owned close failed")

            def report(self):
                return {"closed": self.closed}

        class Controller:
            def __init__(self, cdb, owned, output):
                calls.append("controller-constructor")
                if controller_error:
                    raise RuntimeError("debugger constructor failed")
                self.process = SimpleNamespace(returncode=0)
                self.closed = False
                self.nonce = "a" * 32

            def _collect(self, start, phase, seconds=30):
                calls.append(("original-frame", phase))
                return {"phase": phase}

            def verify_paused(self):
                calls.append("paused-guard")

            def finish(self):
                calls.append("original-detach")
                if detach_error:
                    raise RuntimeError("original detach failed")
                self.closed = True

        class Base:
            pass

        with patch.object(disk_capture.module_capture, "workload", return_value=Base), \
                patch.object(disk_capture.module_capture, "MetadataController", Controller), \
                patch.object(owner_thread, "OwnerThread", Owner):
            cls = disk_capture.workload(Path("unused"), pool)
        cycles = cls()
        cycles.debug_target = SimpleNamespace(process=SimpleNamespace(pid=55))
        cycles.host = SimpleNamespace(main=123)
        cycles.cdb = "unused-cdb"
        cycles.output = Path("unused-output")
        return calls, pool, cycles

    def test_owner_is_held_before_attach_and_samples_before_held_image_collection(self):
        calls, pool, cycles = self.harness()
        controller = cycles.open_debugger()
        self.assertEqual(calls, [("hold-owner", 55, 123), "controller-constructor"])
        controller._collect(0, "detach")
        self.assertEqual(calls[-4:], [("original-frame", "detach"), "paused-guard",
                                      ("owner-sample", "detach", "a" * 32), "held-images"])
        controller.finish()
        self.assertEqual(calls[-3:], ["original-detach", "qd_completed_ns", "owner-close"])
        pool.close()
        self.assertEqual(calls.count("owner-close"), 1)

    def test_initial_owner_failure_retains_partial_report_without_starting_debugger(self):
        calls, pool, cycles = self.harness(constructor_error=True)
        with self.assertRaisesRegex(owner_thread.OwnerThreadError, "owner open failed"):
            cycles.open_debugger()
        self.assertEqual(calls, [("hold-owner", 55, 123)])
        self.assertEqual(pool.owner_thread_failure, {"status": "failed", "close": True})
        self.assertIsNone(pool.owner_thread)
        pool.close()
        with self.assertRaisesRegex(ValueError, "cannot restart"):
            cycles.open_debugger()

    def test_debugger_constructor_failure_keeps_owner_for_finally_cleanup(self):
        calls, pool, cycles = self.harness(controller_error=True)
        with self.assertRaisesRegex(RuntimeError, "debugger constructor failed"):
            cycles.open_debugger()
        self.assertIsNotNone(pool.owner_thread)
        self.assertFalse(pool.owner_thread.closed)
        pool.close()
        self.assertEqual(calls[-1], "owner-close")
        self.assertEqual(calls.count("owner-close"), 1)

    def test_failed_owner_sample_cannot_continue_to_image_collection(self):
        calls, pool, cycles = self.harness(sample_error=True)
        controller = cycles.open_debugger()
        with self.assertRaisesRegex(ValueError, "owner generation drift"):
            controller._collect(0, "detach")
        self.assertNotIn("held-images", calls)
        pool.close()
        self.assertEqual(calls.count("owner-close"), 1)

    def test_detach_exception_is_retained_when_owned_cleanup_also_fails(self):
        calls, pool, cycles = self.harness(detach_error=True, close_error=True)
        controller = cycles.open_debugger()
        with self.assertRaisesRegex(RuntimeError, "original detach failed"):
            controller.finish()
        self.assertNotIn("qd_completed_ns", calls)
        self.assertEqual(calls.count("owner-close"), 1)
        with self.assertRaisesRegex(ValueError, "owned close failed"):
            pool.close()
        self.assertEqual(calls.count("owner-close"), 1)


class OwnerReadbackIntegrationTests(unittest.TestCase):
    def fixture(self, root):
        owned, api, clock = FakeOwned(), FakeApi(), FakeClock()
        owned.image_sha256 = disk_receipt.EXE_SHA
        owner = owner_thread.OwnerThread(owned, HWND, api=api, clock=clock)
        for frame in FRAMES:
            owner.sample(frame, lambda: None, nonce=NONCE)
        owner.close()
        observation = owner.report()
        source = {"commit": "c" * 40, "files": []}
        overall = {"proof_commit": source["commit"], "product_commit": disk_receipt.PRODUCT,
                   "run_id": 77, "run_attempt": 1}
        supervisor = {"worker_pid": 606, "supervisor_pid": 707, "job_assigned_ns": 900}
        expected = {"pid": PID, "capture_nonce": NONCE, "references": []}
        for pc, tid, slot in ((10, TID, 16), (20, TID, 16), (30, TID + 1, 20)):
            expected["references"].append({"request_id": "d" * 64, "pc": pc,
                "ordinal": 2, "phase": "settled_50", "frame_sha256": FRAMES[1]["sha256"],
                "handle_slot": slot, "allocation_context": {"process_id": PID, "thread_id": tid}})
        phases = [{"event": "qd_completed_ns", "monotonic_ns": observation["close"]["started"]["monotonic_ns"]},
                  {"event": "target_exit_ns", "monotonic_ns": observation["close"]["finished"]["monotonic_ns"]}]
        envelope = {"schema": "pianino.t34-owned-image.owner-thread-envelope.v1", **overall,
                    "source_sha256": disk_receipt.digest(disk_receipt.canonical(source)),
                    "worker_pid": supervisor["worker_pid"], "supervisor_pid": supervisor["supervisor_pid"],
                    "target_pid": PID, "exe_sha256": disk_receipt.EXE_SHA,
                    "capture_nonce": NONCE, "observation": observation}
        debug = root / "capture/reuse/diagnostic-export/debugger"
        debug.mkdir(parents=True)
        (debug / "frames.json").write_text(json.dumps({"nonce": NONCE, "frames": FRAMES}), encoding="utf-8")
        (debug.parent / "htrace-arm.json").write_text(json.dumps({"process": {"pid": PID, "hwnd": HWND}}), encoding="utf-8")
        self.save(root, envelope, overall)
        return overall, supervisor, source, expected, phases, envelope

    def save(self, root, envelope, overall):
        path = root / "owner-thread.json"
        path.write_text(json.dumps(envelope), encoding="utf-8")
        overall["owner_thread"] = disk_receipt.file_record(path)

    def test_raw_reference_join_keeps_owner_and_other_threads_distinct(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            overall, supervisor, source, expected, phases, _ = self.fixture(root)
            result = disk_receipt.owner_thread_readback(root, overall, supervisor, source, expected, phases)
        self.assertEqual((result["references"], result["owner_thread_references"], result["other_thread_references"]), (3, 2, 1))
        self.assertEqual([row["owner_gui_thread"] for row in result["snapshot_handle_groups"]], [True, False])
        self.assertEqual([row["references"] for row in result["snapshot_handle_groups"]], [2, 1])
        self.assertTrue(result["owner_thread_generation_held_across_capture"])
        self.assertFalse(result["other_thread_generations_proven"])
        self.assertFalse(result["apartment_measured"])
        self.assertFalse(result["event_ownership_proven"])
        self.assertFalse(result["root_cause_proven"])

    def test_rehashed_header_or_foreign_job_interval_cannot_replace_observer_identity(self):
        for key, changed in (("proof_commit", "d" * 40), ("run_id", 78), ("run_attempt", True),
                             ("worker_pid", 607), ("supervisor_pid", 708), ("target_pid", PID + 1),
                             ("capture_nonce", "e" * 32), ("source_sha256", "f" * 64)):
            with self.subTest(field=key), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                overall, supervisor, source, expected, phases, envelope = self.fixture(root)
                envelope[key] = changed
                self.save(root, envelope, overall)
                with self.assertRaises(ValueError):
                    disk_receipt.owner_thread_readback(root, overall, supervisor, source, expected, phases)
        for change in ("assignment", "detach", "exit"):
            with self.subTest(interval=change), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                overall, supervisor, source, expected, phases, envelope = self.fixture(root)
                if change == "assignment":
                    supervisor["job_assigned_ns"] = envelope["observation"]["initial"]["started"]["monotonic_ns"] + 1
                elif change == "detach":
                    phases[0]["monotonic_ns"] += 1
                else:
                    phases[1]["monotonic_ns"] -= 1
                with self.assertRaisesRegex(ValueError, "actual Job/detach/exit"):
                    disk_receipt.owner_thread_readback(root, overall, supervisor, source, expected, phases)


if __name__ == "__main__":
    unittest.main()
