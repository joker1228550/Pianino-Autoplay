"""Offline binding, process-supervision and delivery negatives; no PE runs."""
import copy
import ctypes as C
import json
from pathlib import Path
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import retained as r


def put(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")


def pin():
    return r.legacy.pins(r.parse((r.ROOT / r.legacy.PIN_FILE).read_bytes()))


def producer(proof="a" * 40):
    value = pin(); p = value["producer"]
    return dict(schema="pianino.retained-lessons.producer.v1", repository=r.legacy.REPO, proof_commit=proof,
        run=dict(id=r.legacy.RUN, run_attempt=1, head_sha=r.PRODUCT, tree_id=r.TREE,
            path=p["workflow_path"], status="completed", conclusion="success", repository=r.legacy.REPO,
            head_repository=r.legacy.REPO), jobs=[dict(id=17, name="verify", status="completed", conclusion="success")],
        artifact=dict(id=p["artifact_id"], name=p["artifact_name"], size_in_bytes=p["artifact_bytes"],
            digest="sha256:" + p["artifact_sha256"], expired=False, workflow_run=dict(id=r.legacy.RUN, head_sha=r.PRODUCT)))


def supervisor_fixture():
    return dict(schema="pianino.retained-return.supervisor.v1", supervisor_pid=100, driver_pid=200,
        bootstrap_sha256="c" * 64, assigned_before_start=True, job_membership_observed=True,
        job_limit_flags=0x2000, job_closed=True, timeout_seconds=300, reason=None,
        driver_exit_code=0, completed=True, job_assigned_ns=10, bootstrap_sent_ns=11,
        driver_exit_ns=40, finished_ns=41, elapsed_ms=100)


def driver_fixture():
    return dict(pid=200, supervisor_pid=100, bootstrap_sha256="c" * 64, assigned_before_start=True)


class ProducerControls(unittest.TestCase):
    def test_exact_immutable_producer_and_pins_are_consumed(self):
        self.assertEqual(r.validate_producer(producer(), pin(), "a" * 40), 17)
        self.assertEqual(pin()["source_commit"], "934dd23f07d90e4fc9f4ef4d8bef770670bcd4bb")
        self.assertEqual(pin()["producer"]["artifact_id"], 17841756583)

    def test_bool_aliases_and_foreign_producer_do_not_reuse_old_equality(self):
        mutations = [lambda v: v["run"].update(run_attempt=True),
            lambda v: v["artifact"].update(expired=0), lambda v: v.update(proof_commit="b" * 40),
            lambda v: v["run"].update(head_sha="b" * 40), lambda v: v["run"].update(conclusion="failure"),
            lambda v: v["artifact"].update(digest="sha256:" + "0" * 64)]
        for mutate in mutations:
            value = producer(); mutate(value)
            with self.assertRaises(ValueError): r.validate_producer(value, pin(), "a" * 40)

    def test_missing_duplicate_or_foreign_native_job_refused(self):
        for jobs in ([], [dict(id=17, name="verify", status="completed", conclusion="failure")],
                     producer()["jobs"] * 2, [dict(id=True, name="verify", status="completed", conclusion="success")]):
            value = producer(); value["jobs"] = jobs
            with self.assertRaises(ValueError): r.validate_producer(value, pin(), "a" * 40)


class SourceControls(unittest.TestCase):
    @staticmethod
    def repository(path):
        def git(*args):
            return subprocess.run(["git", "-c", "core.autocrlf=false", "-c", "core.eol=lf", "-C", str(path), *args],
                                  capture_output=True, check=True, timeout=30).stdout
        git("init", "--quiet")
        git("config", "user.name", "synthetic-control")
        git("config", "user.email", "synthetic@example.invalid")
        (path / "source.py").write_bytes(b"VALUE = 1\n")
        (path / ".gitignore").write_bytes(b"rust/progress/p03_retained_return/ignored.py\n")
        git("add", "."); git("commit", "--quiet", "-m", "synthetic source")
        return git, git("rev-parse", "HEAD").decode().strip()

    def test_actual_git_batch_rejects_working_byte_or_object_drift(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name); _, commit = self.repository(root)
            rows = r.committed_files(root, commit, ("source.py",))
            self.assertEqual(rows[0]["sha256"], r.digest(b"VALUE = 1\n"))
            (root / "source.py").write_bytes(b"VALUE = 2\n")
            with self.assertRaisesRegex(ValueError, "Source differs"):
                r.committed_files(root, commit, ("source.py",))
            with self.assertRaises(ValueError): r.committed_files(root, "0" * 40, ("source.py",))

    def test_staged_untracked_and_ignored_proof_imports_refused(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name); git, _ = self.repository(root)
            r.clean_inputs(root)
            (root / "source.py").write_bytes(b"VALUE = 2\n"); git("add", "source.py")
            with self.assertRaises(ValueError): r.clean_inputs(root)
            git("reset", "--hard", "HEAD")
            (root / "foreign.py").write_bytes(b"unbound")
            with self.assertRaises(ValueError): r.clean_inputs(root)
            (root / "foreign.py").unlink()
            imported = root / "rust/progress/p03_retained_return/ignored.py"
            imported.parent.mkdir(parents=True); imported.write_bytes(b"unbound")
            with self.assertRaisesRegex(ValueError, "Ignored unbound proof import"): r.clean_inputs(root)

    def test_duplicate_or_traversal_source_names_refused_before_git_read(self):
        for names in (("../source.py",), ("a//b.py",), ("a.py", "a.py"), (True,), ()):
            with patch.object(r.subprocess, "run") as process:
                with self.assertRaises(ValueError): r.committed_files(Path("."), "a" * 40, names)
                process.assert_not_called()


class SupervisorControls(unittest.TestCase):
    def test_same_tick_complete_lifetime_is_valid(self):
        value = supervisor_fixture()
        for key in ("job_assigned_ns", "bootstrap_sent_ns", "driver_exit_ns", "finished_ns"):
            value[key] = 10
        r.validate_supervisor(value, driver_fixture())

    def test_exit_crash_timeout_missing_job_foreign_bootstrap_and_bool_refused(self):
        mutations = [lambda v: v.update(driver_exit_code=False), lambda v: v.update(driver_exit_code=1),
            lambda v: v.update(reason="time-bound"), lambda v: v.update(job_closed=False),
            lambda v: v.update(job_limit_flags=0), lambda v: v.update(job_membership_observed=False),
            lambda v: v.update(assigned_before_start=False), lambda v: v.update(driver_pid=100),
            lambda v: v.update(bootstrap_sha256="d" * 64), lambda v: v.update(bootstrap_sent_ns=9),
            lambda v: v.update(finished_ns=39), lambda v: v.update(elapsed_ms=True)]
        for mutate in mutations:
            value = supervisor_fixture(); mutate(value)
            with self.assertRaises(ValueError): r.validate_supervisor(value, driver_fixture())

    def test_native_anchors_cannot_be_shifted_outside_driver_or_alias_owner(self):
        value = dict(processes=[dict(pid=300)], observations=[dict(monotonic_ns=10), dict(monotonic_ns=40)],
            keys=[dict(before_ns=11, after_ns=12)], strikes=[dict(before_ns=11, after_ns=12)],
            calibration=dict(responses=[dict(before_ns=11, after_ns=12)]), duration_ms=50)
        r.native_lifetime(value, supervisor_fixture())
        mutations = [lambda v: v["processes"][0].update(pid=200), lambda v: v["observations"][0].update(monotonic_ns=9),
            lambda v: v["keys"][0].update(after_ns=41), lambda v: v["calibration"]["responses"][0].update(before_ns=9),
            lambda v: v["strikes"][0].update(after_ns=41),
            lambda v: v.update(duration_ms=200), lambda v: v.update(duration_ms=True)]
        for mutate in mutations:
            bad = copy.deepcopy(value); mutate(bad)
            with self.assertRaises(ValueError): r.native_lifetime(bad, supervisor_fixture())

    def test_real_job_ffi_requires_actual_membership_flags_and_closes(self):
        calls, behavior = [], dict(member=1, flags=0x2000, assignment=1)
        class Function:
            def __init__(self, callback): self.callback = callback
            def __call__(self, *args): return self.callback(*args)
        def membership(process, job, value): value._obj.value = behavior["member"]; return 1
        def query(job, kind, value, size, returned): value._obj.basic.flags = behavior["flags"]; return 1
        dll = SimpleNamespace(CreateJobObjectW=Function(lambda *args: 99),
            SetInformationJobObject=Function(lambda handle, kind, value, size: int(value._obj.basic.flags == 0x2000 and size == 144)),
            AssignProcessToJobObject=Function(lambda *args: behavior["assignment"]),
            IsProcessInJob=Function(membership), QueryInformationJobObject=Function(query),
            CloseHandle=Function(lambda handle: calls.append(handle) or 1))
        process = SimpleNamespace(_handle=77, poll=lambda: None)
        with patch.object(r.sys, "platform", "win32"), patch.object(C, "WinDLL", return_value=dll, create=True):
            job = r.OwnedJob(); job.assign(process); job.close(); job.close()
            self.assertEqual(calls, [99])
            for change in (dict(member=0), dict(flags=0), dict(assignment=0)):
                behavior.update(member=1, flags=0x2000, assignment=1); behavior.update(change)
                job = r.OwnedJob()
                try:
                    with self.assertRaises(ValueError): job.assign(process)
                finally: job.close()

    def run_fake_supervisor(self, mode):
        events, tick = [], [0]
        class Input:
            def write(self, raw):
                events.append(("bootstrap", json.loads(raw))); process.started = True
                return len(raw)
            def close(self): events.append(("stdin-close",))
        class Process:
            pid = 200; _handle = 77
            def __init__(self): self.started = False; self.stopped = False; self.stdin = Input()
            def poll(self):
                if self.stopped: return -9
                if self.started and mode not in ("timeout", "assignment-failure"): return 2 if mode == "native-failure" else 0
                return None
            def wait(self, timeout):
                value = self.poll()
                if value is None: raise subprocess.TimeoutExpired("synthetic", timeout)
                return value
            def kill(self): events.append(("kill-driver",)); self.stopped = True
        process = Process()
        class Job:
            def assign(self, child):
                self.child = child; events.append(("assigned",))
                if mode == "assignment-failure": raise ValueError("synthetic assignment failure")
            def close(self):
                events.append(("job-close",))
                if mode == "close-failure": raise ValueError("synthetic close failure")
                if process.poll() is None: process.stopped = True
        def clock(): tick[0] += 400 if mode == "timeout" else .01; return tick[0]
        with tempfile.TemporaryDirectory() as name, patch.object(r, "OwnedJob", return_value=Job()), \
             patch.object(r.subprocess, "Popen", return_value=process), patch.object(r.os, "getpid", return_value=100), \
             patch.object(r.time, "monotonic", side_effect=clock), patch.object(r.time, "sleep"):
            result = r.supervise(["synthetic-driver"], Path(name), "a" * 64)
            self.assertEqual(result, r.bounded_json(Path(name) / "supervisor.json"))
        return result, events

    def test_bootstrap_follows_assignment_and_native_failure_is_preserved(self):
        value, events = self.run_fake_supervisor("success")
        self.assertTrue(value["completed"]); self.assertTrue(value["job_closed"])
        self.assertEqual(events[0][0], "assigned"); self.assertEqual(events[1][0], "bootstrap")
        value, _ = self.run_fake_supervisor("native-failure")
        self.assertFalse(value["completed"]); self.assertEqual(value["driver_exit_code"], 2)

    def test_assignment_timeout_and_close_failures_never_become_complete(self):
        for mode in ("assignment-failure", "timeout", "close-failure"):
            value, events = self.run_fake_supervisor(mode)
            self.assertFalse(value["completed"]); self.assertIsNotNone(value["reason"])
            self.assertIn(("job-close",), events)
            if mode == "assignment-failure": self.assertNotIn("bootstrap", [event[0] for event in events])


def envelope_fixture(root):
    work, output = root / "work", root / "proof"
    work.mkdir(); (output / "native").mkdir(parents=True)
    (work / "source-artifact.zip").write_bytes(b"synthetic envelope; no PE")
    closure = dict(proof_commit="a" * 40, synthetic_integer=1)
    package = SimpleNamespace(files={f"member-{i}": bytes([65 + i]) for i in range(15)})
    before = {name: dict(bytes=len(raw), sha256=r.digest(raw)) for name, raw in sorted(package.files.items())}
    for name in ("source-binding-before.json", "source-binding-after.json"): put(output / name, closure)
    put(output / "pins.json", pin()); put(output / "producer-api.json", producer())
    put(output / "invocation.json", dict(schema="pianino.retained-return.invocation.v1", proof_commit="a" * 40,
        product_commit=r.PRODUCT, run_id=90001, run_attempt=1))
    put(output / "source-artifact.json", r.record(work / "source-artifact.zip"))
    for name in ("inventory-before.json", "inventory-after.json"): put(output / name, before)
    report = dict(proof_commit="a" * 40, product_commit=r.PRODUCT, driver_process=driver_fixture(),
        processes=[dict(pid=300)], observations=[dict(monotonic_ns=20)], keys=[dict(before_ns=21, after_ns=22)],
        strikes=[dict(before_ns=21, after_ns=22)], calibration=dict(responses=[dict(before_ns=21, after_ns=22)]), duration_ms=50)
    put(output / "native/native.json", report); put(output / "supervisor.json", supervisor_fixture())
    native = dict(passed=True, proof_commit="a" * 40, product_commit=r.PRODUCT, synthetic_reader_fixture=True)
    (output / "stdout.log").write_text(json.dumps(native) + "\n", encoding="utf-8")
    (output / "stderr.log").write_bytes(b"")
    return SimpleNamespace(work=work, output=output, closure=closure, package=package, report=report, native=native)


class EnvelopeControls(unittest.TestCase):
    @staticmethod
    def verify(value):
        with patch.object(r, "package_input", return_value=(b"", value.package)), \
             patch("receipt.verify_native", return_value=value.native) as native:
            result = r.verify(value.work, value.output, pin(), value.closure)
            native.assert_called_once_with(value.output / "native", value.report)
            return result

    def test_new_delivery_keeps_native_and_product_identities_distinct(self):
        with tempfile.TemporaryDirectory() as name:
            value = envelope_fixture(Path(name)); result = self.verify(value)
            self.assertTrue(result["passed"]); self.assertFalse(result["prior_T35_matrix_repeated"])
            self.assertFalse(result["rebuilt"]); self.assertFalse(result["full_acceptance"])
            self.assertEqual(result["portable_files"], 15)
            self.assertNotEqual(result["proof_commit"], result["product_commit"])

    def test_before_after_source_pin_inventory_and_native_mutations_refused(self):
        changes = [("source-binding-after.json", lambda v: v.update(synthetic_integer=True)),
            ("inventory-after.json", lambda v: v["member-0"].update(bytes=True)),
            ("source-artifact.json", lambda v: v.update(sha256="0" * 64)),
            ("invocation.json", lambda v: v.update(run_attempt=True)),
            ("native/native.json", lambda v: v.update(proof_commit="b" * 40)),
            ("supervisor.json", lambda v: v.update(driver_exit_code=2))]
        with tempfile.TemporaryDirectory() as name:
            value = envelope_fixture(Path(name))
            for filename, mutate in changes:
                path = value.output / filename; original = path.read_bytes(); current = r.parse(original); mutate(current)
                put(path, current)
                with self.assertRaises(ValueError): self.verify(value)
                path.write_bytes(original)

    def test_missing_stdout_foreign_output_and_native_reader_failure_refused(self):
        with tempfile.TemporaryDirectory() as name:
            value = envelope_fixture(Path(name)); stdout = value.output / "stdout.log"; original = stdout.read_bytes()
            for raw in (b"", original + original, b'{"passed":false}\n'):
                stdout.write_bytes(raw)
                with self.assertRaises((ValueError, json.JSONDecodeError)): self.verify(value)
            stdout.write_bytes(original)
            put(value.output / "foreign.json", {})
            with self.assertRaises(ValueError): self.verify(value)
            (value.output / "foreign.json").unlink()
            with patch.object(r, "package_input", return_value=(b"", value.package)), \
                 patch("receipt.verify_native", side_effect=ValueError("synthetic original native refusal")):
                with self.assertRaisesRegex(ValueError, "original native refusal"):
                    r.verify(value.work, value.output, pin(), value.closure)


if __name__ == "__main__":
    unittest.main()
