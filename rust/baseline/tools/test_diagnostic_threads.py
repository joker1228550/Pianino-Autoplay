"""Synthetic refusal/race controls. These never count as native qualification."""
import copy
import hashlib
import json
from pathlib import Path
import tempfile
import unittest

from diagnostic_threads import SCOPE, ThreadApi, ThreadInventory
from diagnostic_thread_ownership import (PHASES, FIXTURE_SCHEMA, QUAL_SCHEMA, check_fixture,
    check_rows, check_snapshot, check_studio_claims, file_row, summarize, verify_qualification)

PID, BIRTH, SHA = 123, 1000, "a" * 64
MODULE = dict(base=0x1000, bytes=0x1000, name="t34_thread_fixture.exe", path="C:\\owned\\t34_thread_fixture.exe")


def gui(present=True):
    if not present:
        return dict(status="unavailable", winerror=5)
    return dict(status="observed", flags=0,
                windows={key:0 for key in ("active", "focus", "capture", "menu", "move", "caret")})


def observed(tid=11, birth=1100, pc=0x1100, queued=True):
    return dict(status="observed", tid=tid, pid=PID, created_filetime=birth,
                start=dict(status="observed", pc=pc), gui=gui(queued),
                module=dict(status="observed", **MODULE, rva=pc-MODULE["base"],
                    image_sha256=SHA, image_bytes=4096, disk_identity_only=True))


def snapshot(rows=None):
    rows = [observed()] if rows is None else rows
    return dict(status="observed", enumerated=len(rows)+2, threads=rows,
                opened_threads=len(rows), closed_threads=len(rows))


class FakeApi:
    def __init__(self, mode=None):
        self.mode, self.opened_threads, self.closed_threads = mode, 0, 0
        self.queried, self.gui_tids, self.identity_calls, self.module_calls = [], [], {}, 0

    def threads(self):
        return [(999, 91), (PID, 11)]

    def modules(self, _pid):
        self.module_calls += 1
        row = dict(MODULE)
        if self.mode == "module-changed" and self.module_calls == 2:
            row["path"] = "C:\\replacement.dll"
        return [row]

    def open_thread(self, tid):
        self.queried.append(tid)
        self.opened_threads += 1
        return tid + 100

    def close_thread(self, handle):
        if self.mode == "close-failed":
            raise ValueError("owned close failed")
        self.closed_threads += 1

    def thread_identity(self, handle):
        count = self.identity_calls.get(handle, 0) + 1
        self.identity_calls[handle] = count
        return dict(tid=handle-100, pid=999 if self.mode == "foreign-owner" else PID,
            created_filetime=2200 if self.mode == "changed-birth" and count == 2 else 1100,
            signaled=(self.mode == "retired-before" or (self.mode == "retired-after" and count == 2)),
            exit_filetime=1200 if self.mode == "retired-after" and count == 2 else None)

    def start_address(self, _handle):
        return dict(status="observed", pc=0x1100)

    def gui(self, tid):
        self.gui_tids.append(tid)
        return gui(self.mode != "gui-unavailable")

    def image(self, module, pc):
        return dict(status="observed", **module, rva=pc-module["base"],
                    image_sha256=SHA, image_bytes=4096, disk_identity_only=True)


class CaptureControls(unittest.TestCase):
    def test_foreign_snapshot_pid_is_filtered_before_any_handle_or_gui_query(self):
        api = FakeApi()
        result = ThreadInventory(api, PID).sample()
        check_snapshot(result, PID)
        self.assertEqual(api.queried, [11])
        self.assertEqual(api.gui_tids, [11])
        self.assertEqual(api.opened_threads, api.closed_threads)
        self.assertTrue(result["threads"][0]["module"]["disk_identity_only"])

    def test_changed_owner_or_retired_thread_never_reaches_numeric_gui_query(self):
        for mode in ("foreign-owner", "retired-before"):
            api = FakeApi(mode)
            result = ThreadInventory(api, PID).sample()
            with self.subTest(mode=mode):
                check_snapshot(result, PID)
                self.assertEqual(api.gui_tids, [])
                self.assertEqual(result["threads"][0]["status"], "unavailable")
                self.assertEqual(api.opened_threads, api.closed_threads)

    def test_native_exit_during_gui_discards_observations_from_that_numeric_tid(self):
        api = FakeApi("retired-after")
        result = ThreadInventory(api, PID).sample()
        check_snapshot(result, PID)
        self.assertEqual(result["threads"], [dict(status="retired_during_sample", tid=11,
            pid=PID, created_filetime=1100, exit_filetime=1200)])
        self.assertEqual(api.opened_threads, api.closed_threads)

    def test_retirement_race_requeries_exit_time_only_after_signaled(self):
        api = ThreadApi.__new__(ThreadApi)
        api.thread_id, api.thread_pid = lambda _:11, lambda _:PID
        api.thread_times = object()
        calls = []
        def times(_handle, _function):
            calls.append("times")
            return (1100, 0) if len(calls) == 1 else (1100, 1200)
        def signaled(_handle):
            calls.append("signaled")
            return True
        api.times, api.signaled = times, signaled
        result = api.thread_identity(111)
        self.assertEqual(calls, ["times", "signaled", "times"])
        self.assertEqual(result["exit_filetime"], 1200)

    def test_live_thread_never_exposes_undefined_exit_time(self):
        api = ThreadApi.__new__(ThreadApi)
        api.thread_id, api.thread_pid = lambda _:11, lambda _:PID
        api.thread_times = object()
        api.times, api.signaled = lambda *_:(1100, 999999), lambda _:False
        self.assertIsNone(api.thread_identity(111)["exit_filetime"])

    def test_changed_birth_gui_failure_and_reloaded_module_are_not_ownership_claims(self):
        for mode in ("changed-birth", "gui-unavailable", "module-changed"):
            api = FakeApi(mode)
            result = ThreadInventory(api, PID).sample()
            check_snapshot(result, PID)
            row = result["threads"][0]
            with self.subTest(mode=mode):
                if mode == "changed-birth":
                    self.assertEqual(set(row), {"status", "tid", "error"})
                else:
                    key = "gui" if mode == "gui-unavailable" else "module"
                    self.assertEqual(row[key]["status"], "unavailable")
                self.assertEqual(api.opened_threads, api.closed_threads)

    def test_cleanup_failure_cannot_be_read_back_as_observed_ownership(self):
        result = ThreadInventory(FakeApi("close-failed"), PID).sample()
        self.assertEqual(result["status"], "unavailable")
        with self.assertRaises(ValueError):
            check_snapshot(result, PID)


def controls():
    native, rows = [], []
    opened = 0
    user_counts = [1, 2, 3, 2, 1, 1]
    for index, phase in enumerate(PHASES):
        threads = []
        samples = [observed(tid=10, birth=BIRTH, pc=0x1300)]
        for lane in (1, 2):
            queued, exited = index >= lane, index >= lane+2
            thread = dict(lane=lane, tid=10+lane, created_filetime=1000+lane,
                expected_start_pc=0x1000+lane*0x100, handle=0 if index == 5 else 100+lane,
                original_handle=100+lane, queue_requested=queued, queue_initialized=queued,
                exited=exited, native_exit_code=0 if exited else 259, worker_tid=10+lane,
                worker_lane=lane, peek_result=0 if queued else -1, peek_last_error=0)
            threads.append(thread)
            if not exited:
                samples.append(observed(thread["tid"], thread["created_filetime"], thread["expected_start_pc"], queued))
        native.append(dict(schema=FIXTURE_SCHEMA, phase=phase, pid=PID, main_tid=10,
            process_created_filetime=BIRTH, user_objects=user_counts[index], handles_closed=index == 5, threads=threads))
        if index < 5:
            state = snapshot(samples)
            opened += len(samples)
            state["opened_threads"] = state["closed_threads"] = opened
            rows.append(dict(ordinal=index+1, phase=phase, index=index, pid=PID,
                process_created_filetime=BIRTH, start_ns=100+index*100, end_ns=150+index*100,
                resources={"fixture_user_objects":user_counts[index]},
                counters_before=dict(handles=20, gdi=0, user_objects=user_counts[index]),
                counters_after=dict(handles=20, gdi=0, user_objects=user_counts[index]), snapshot=state))
    return native, rows


class ReaderControls(unittest.TestCase):
    def test_known_native_entry_queue_and_exit_controls_have_distinct_generations(self):
        native, rows = controls()
        target = dict(pid=PID, created_filetime=BIRTH, image_sha256=SHA)
        owner_session = dict(pid=999, created_filetime=90, nonce="b"*32, origin_ns=90)
        expected = [(phase, i, {"fixture_user_objects":native[i]["user_objects"]}) for i, phase in enumerate(PHASES[:-1])]
        check_rows(rows, expected, target, owner_session)
        self.assertIs(check_fixture(native, rows, target, SHA), native[0])

    def test_wrong_native_pc_birth_queue_lifetime_and_user_effect_refused(self):
        mutations = [lambda n,r:r[1]["snapshot"]["threads"][1]["start"].update(pc=0x1101),
            lambda n,r:r[2]["snapshot"]["threads"][1].update(created_filetime=9000),
            lambda n,r:r[1]["snapshot"]["threads"][1].update(gui=gui(False)),
            lambda n,r:n[3]["threads"][0].update(native_exit_code=259),
            lambda n,r:r[0]["counters_after"].update(user_objects=2),
            lambda n,r:n[-1].update(user_objects=2),
            lambda n,r:r[3]["snapshot"]["threads"].append(observed(11,1001,0x1100))]
        for mutation in mutations:
            native, rows = controls()
            mutation(native, rows)
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                check_fixture(native, rows, dict(pid=PID, created_filetime=BIRTH, image_sha256=SHA), SHA)

    def test_malformed_or_overstated_gui_module_and_duplicate_tid_are_refused(self):
        mutations = [lambda s:s["threads"][0].update(pid=999),
            lambda s:s["threads"][0].update(gui={"status":"not-gui"}),
            lambda s:s["threads"][0]["module"].update(rva=1),
            lambda s:s["threads"][0]["module"].update(disk_identity_only=False),
            lambda s:s["threads"].append(copy.deepcopy(s["threads"][0])),
            lambda s:s.update(closed_threads=0)]
        for mutation in mutations:
            value = snapshot()
            mutation(value)
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                check_snapshot(value, PID)

    def test_phase_or_process_identity_change_is_not_the_original_resource_sample(self):
        native, original = controls()
        expected = [(phase, i, {"fixture_user_objects":native[i]["user_objects"]}) for i, phase in enumerate(PHASES[:-1])]
        mutations = [lambda r:r.pop(1), lambda r:r[1].update(process_created_filetime=9000),
            lambda r:r[1].update(phase="invented"), lambda r:r[1].update(start_ns=0),
            lambda r:r[1]["resources"].update(fixture_user_objects=99)]
        for mutation in mutations:
            rows = copy.deepcopy(original)
            mutation(rows)
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                check_rows(rows, expected, dict(pid=PID, created_filetime=BIRTH, image_sha256=SHA),
                           dict(origin_ns=90))

    def test_reused_tid_and_unavailable_cohort_do_not_manufacture_observed_exit(self):
        def row(index, snap):
            counters = dict(handles=200, gdi=50, user_objects=14)
            return dict(phase="cycle", index=index, snapshot=snap, resources=counters,
                        counters_before=counters, counters_after=counters)
        before = row(25, snapshot([observed()]))
        after = row(26, snapshot([observed(birth=2200)]))
        report = summarize([before, after])
        change = report["changes"][0]
        self.assertEqual(change["appeared"][0]["created_filetime"], 2200)
        self.assertEqual(change["disappeared"][0]["created_filetime"], 1100)
        self.assertTrue(report["disappeared_is_not_observed_exit"])
        before["snapshot"] = dict(status="unavailable", threads=[])
        report = summarize([before, after])
        self.assertIsNone(report["changes"][0]["appeared"])
        self.assertIsNone(report["changes"][0]["disappeared"])

    def test_original_resource_to_snapshot_drift_is_not_a_stable_phase_attribution(self):
        before = dict(phase="cycle", index=25, snapshot=snapshot(),
            resources=dict(handles=200,gdi=50,user_objects=14),
            counters_before=dict(handles=200,gdi=50,user_objects=15),
            counters_after=dict(handles=200,gdi=50,user_objects=15))
        after = copy.deepcopy(before)
        after["index"] = 26
        after["resources"]["user_objects"] = 15
        self.assertFalse(summarize([before, after])["changes"][0]["stable_counter_brackets"])


def qualification_files(root):
    # These bytes explicitly are not a PE or a claim of Windows execution.
    # The fixture exercises independent receipt refusal, not native APIs.
    image = root / "t34_thread_fixture.exe"
    image.write_bytes(b"synthetic reader control only")
    fixture_sha = hashlib.sha256(image.read_bytes()).hexdigest()
    native, rows = controls()
    for row in rows:
        for thread in row["snapshot"]["threads"]:
            thread["module"]["image_sha256"] = fixture_sha
    for name, content in (("thread-fixture.jsonl", native), ("thread-samples.jsonl", rows)):
        (root/name).write_text("".join(json.dumps(row)+"\n" for row in content), encoding="utf-8")
    (root/"thread-fixture.stderr.txt").write_bytes(b"")
    owner_session = dict(pid=999, created_filetime=90, nonce="b"*32, origin_ns=90)
    record = dict(schema=QUAL_SCHEMA, commit="c"*40, passed=True, source_files=[],
        process_exit=0, cleanup_errors=[], studio_executed=False, root_cause_proven=False,
        strict_t34_accepted=False, session=owner_session, ended_ns=600,
        observer=dict(process=dict(pid=PID,created_filetime=BIRTH,image_sha256=fixture_sha),
            session=owner_session, scope=SCOPE, samples=5, process_handle_closed=True,
            opened_threads=rows[-1]["snapshot"]["opened_threads"],
            closed_threads=rows[-1]["snapshot"]["closed_threads"], thread_handles_retained_between_samples=False),
        commands=[dict(command="next", expected_phase=phase, at_ns=160+i*100) for i,phase in enumerate(PHASES[1:])],
        local_types=dict(status="observed",types={"Thread":8,"Event":18}),
        fixture_thread_type=dict(status="observed",types={"Thread":8}),
        fixture_type_input=dict(pid=PID,created_filetime=BIRTH,tid=11,thread_created_filetime=1001,handle=101),
        fixture_exe=file_row(image), fixture_transcript=file_row(root/"thread-fixture.jsonl"),
        samples=file_row(root/"thread-samples.jsonl"), stderr=file_row(root/"thread-fixture.stderr.txt"))
    return record


class ReceiptControls(unittest.TestCase):
    def test_actual_studio_receipt_rejects_scope_overclaim_before_summary(self):
        report = dict(schema="pianino.t34-owned-threads.v1", commit="c"*40, steady=False,
            source_files=[], observer={}, qualification={}, samples={}, root_cause_proven=False,
            strict_t34_accepted=False, physical_acceptance=False)
        check_studio_claims(report)
        for key in ("root_cause_proven", "strict_t34_accepted", "physical_acceptance", "thread_creator_proven"):
            bad = dict(report, **{key:True})
            with self.subTest(key=key), self.assertRaises(ValueError):
                check_studio_claims(bad)

    def test_full_independent_reader_accepts_only_the_bounded_synthetic_control_scope(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            report = qualification_files(root)
            (root/"thread-qualification.json").write_text(json.dumps(report), encoding="utf-8")
            result = verify_qualification(root, "c"*40, source_files=[])
            self.assertEqual(result["qualified_native_threads"], 2)
            self.assertFalse(result["studio_executed"])
            self.assertFalse(result["strict_t34_accepted"])

    def test_overstatement_cross_run_type_input_wrong_command_and_cleanup_refused(self):
        mutations = [lambda r:r.update(strict_t34_accepted=True), lambda r:r.update(studio_executed=True),
            lambda r:r["fixture_thread_type"]["types"].update(Thread=9),
            lambda r:r["fixture_type_input"].update(handle=102),
            lambda r:r["commands"][2].update(expected_phase="queue-a"),
            lambda r:r["commands"][2].update(at_ns=1),
            lambda r:r["observer"]["session"].update(nonce="d"*32),
            lambda r:r["observer"].update(thread_handles_retained_between_samples=True),
            lambda r:r.update(cleanup_errors=["unjoined fixture"])]
        for mutation in mutations:
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                report = qualification_files(root)
                # Decouple shared test objects, as actual independent JSON is.
                report = json.loads(json.dumps(report))
                mutation(report)
                (root/"thread-qualification.json").write_text(json.dumps(report), encoding="utf-8")
                with self.assertRaises(ValueError):
                    verify_qualification(root, "c"*40, source_files=[])

    def test_changed_raw_evidence_and_duplicate_json_fields_are_not_repaired(self):
        for mode in ("raw", "duplicate"):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                report = qualification_files(root)
                text = json.dumps(report)
                if mode == "raw":
                    with (root/"thread-samples.jsonl").open("ab") as stream:
                        stream.write(b"{}\n")
                else:
                    text = text[:-1] + ',"passed":true}'
                (root/"thread-qualification.json").write_text(text, encoding="utf-8")
                with self.assertRaises(ValueError):
                    verify_qualification(root, "c"*40, source_files=[])


if __name__ == "__main__":
    unittest.main()
