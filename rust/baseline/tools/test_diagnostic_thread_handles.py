"""Refusal controls for sample-scoped Thread reference capture."""
import copy
import ctypes as C
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

from diagnostic_thread_handles import (DUPLICATE_ACCESS, Entry, MAX_HANDLES,
    SCOPE, ThreadHandleApi, ThreadHandleInventory, ThreadHandleObserver, compare_known_sources, parse_table)
import diagnostic_thread_handle_ownership as reader
from test_diagnostic_threads import controls as thread_controls, gui, qualification_files


def lifetime(tid=71, *, pid=11, birth=100, exited=False):
    return dict(pid=pid, tid=tid, created_filetime=birth,
                signaled=exited, exit_filetime=birth+100 if exited else None)


class FakeApi:
    def __init__(self):
        self.objects = {1:lifetime(), 2:lifetime(72, birth=101)}
        self.slots = {4:1, 8:2}
        self.copies = {}
        self.acquired_duplicates = self.closed_duplicates = self.maximum_live_duplicates = 0
        self.gui_calls, self.identity_calls = [], []
        self.on_gui = lambda: None
        self.on_compare = lambda: None
        self.duplicate_failure_at = None
        self.close_fail = set()
        self.owner_override = None
        self.compare_override = None
        self.table_calls = 0
        self.after_table = None

    def duplicate(self, process, source):
        if self.duplicate_failure_at == self.acquired_duplicates+1 or source not in self.slots:
            raise ValueError("source slot disappeared")
        self.acquired_duplicates += 1
        handle = self.acquired_duplicates+100
        self.copies[handle] = self.slots[source]
        self.maximum_live_duplicates = max(self.maximum_live_duplicates, len(self.copies))
        return handle

    def close_duplicate(self, handle):
        if handle in self.close_fail:
            raise ValueError("native close failed")
        del self.copies[handle]
        self.closed_duplicates += 1

    def compare(self, first, second):
        self.on_compare()
        equal = self.copies[first] == self.copies[second]
        return dict(same_object=equal if self.compare_override is None else self.compare_override, winerror=0)

    def thread_pid(self, handle):
        return self.owner_override if self.owner_override is not None else self.objects[self.copies[handle]]["pid"]

    def thread_identity(self, handle):
        self.identity_calls.append(handle)
        return copy.deepcopy(self.objects[self.copies[handle]])

    def gui(self, tid):
        self.gui_calls.append(tid)
        self.on_gui()
        return dict(status="unavailable", winerror=87)

    def table(self, process, thread_type):
        self.table_calls += 1
        if self.table_calls > 1 and self.after_table is not None:
            return self.after_table
        return dict(total_handles=20, thread_type_index=thread_type,
            entries=[dict(source_handle=h, enumerated_access=0x1fffff, enumerated_attributes=0)
                     for h in sorted(self.slots)])


class CaptureControls(unittest.TestCase):
    def capture(self, api):
        entry = dict(source_handle=4, enumerated_access=0x1fffff, enumerated_attributes=0)
        return ThreadHandleInventory(api, 50, 11, 8).capture(entry)

    def test_live_and_exited_source_handles_are_distinguished(self):
        api = FakeApi()
        api.objects[2] = lifetime(72, birth=101, exited=True)
        report = ThreadHandleInventory(api, 50, 11, 8).sample()
        self.assertEqual(report["status"], "observed")
        first, second = report["references"]
        self.assertEqual(first["captured"]["lifetime"], "live")
        self.assertIsNone(first["captured"]["exit_filetime"])
        self.assertEqual(second["captured"]["lifetime"], "exited")
        self.assertEqual(second["captured"]["exit_filetime"], 201)
        self.assertIsNone(second["captured"]["gui"])
        self.assertEqual(api.gui_calls, [71])
        self.assertEqual((api.acquired_duplicates, api.closed_duplicates, api.maximum_live_duplicates), (4, 4, 2))

    def test_source_slot_reuse_discards_earlier_object_metadata(self):
        api = FakeApi()
        api.on_gui = lambda: api.slots.update({4:2})
        row = self.capture(api)
        self.assertEqual(row["status"], "changed_or_unavailable")
        self.assertNotIn("captured", row)
        self.assertFalse(row["comparison"]["same_object"])
        self.assertEqual(api.copies, {})

    def test_foreign_owner_is_not_queried_for_tid_birth_or_gui(self):
        api = FakeApi()
        api.objects[1]["pid"] = 99
        row = self.capture(api)
        self.assertEqual(row["status"], "foreign_owner")
        self.assertEqual(row["captured"], {"owner_pid":99})
        self.assertEqual((api.gui_calls, api.identity_calls), ([], []))
        self.assertEqual(api.copies, {})

    def test_wrong_object_type_is_unknown_and_duplicate_closed(self):
        api = FakeApi(); api.owner_override = 0
        row = self.capture(api)
        self.assertEqual(row["status"], "unavailable")
        self.assertNotIn("captured", row)
        self.assertEqual((api.acquired_duplicates, api.closed_duplicates), (1, 1))

    def test_second_capture_failure_closes_the_first_copy(self):
        api = FakeApi(); api.duplicate_failure_at = 2
        row = self.capture(api)
        self.assertEqual(row["status"], "unavailable")
        self.assertEqual(api.copies, {})

    def test_retirement_during_gui_or_comparison_discards_gui(self):
        for boundary in ("on_gui", "on_compare"):
            with self.subTest(boundary=boundary):
                api = FakeApi()
                setattr(api, boundary, lambda: api.objects[1].update(signaled=True, exit_filetime=200))
                row = self.capture(api)
                self.assertEqual(row["captured"]["lifetime"], "retired_during_capture")
                self.assertEqual(row["captured"]["exit_filetime"], 200)
                self.assertIsNone(row["captured"]["gui"])
                self.assertEqual(api.copies, {})

    def test_changed_captured_generation_is_refused(self):
        api = FakeApi(); api.on_gui = lambda: api.objects[1].update(created_filetime=999)
        row = self.capture(api)
        self.assertEqual(row["status"], "unavailable")
        self.assertNotIn("captured", row)
        self.assertEqual(api.copies, {})

    def test_failed_close_still_attempts_every_other_copy(self):
        api = FakeApi(); api.close_fail.add(102)
        row = ThreadHandleInventory(api, 50, 11, 8).sample()
        self.assertEqual(row["status"], "unavailable")
        self.assertEqual(row["references"], [])
        self.assertEqual(set(api.copies), {102})
        self.assertNotEqual(row["acquired_duplicates"], row["closed_duplicates"])

    def test_later_numeric_slot_fields_do_not_override_captured_identity(self):
        api = FakeApi(); api.after_table = dict(total_handles=18, thread_type_index=8, entries=[])
        report = ThreadHandleInventory(api, 50, 11, 8).sample()
        self.assertEqual(report["status"], "observed")
        self.assertTrue(all(r["source_slot_after"] == "not_in_thread_table" for r in report["references"]))
        self.assertEqual(report["references"][0]["captured"]["tid"], 71)

    def test_same_and_different_native_comparison_controls(self):
        api = FakeApi()
        report = compare_known_sources(api, 50, 4, 8)
        self.assertTrue(report["same"]["same_object"])
        self.assertFalse(report["other"]["same_object"])
        self.assertEqual((report["acquired_duplicates"], report["closed_duplicates"]), (3, 3))
        self.assertEqual(api.maximum_live_duplicates, 2)
        self.assertEqual(api.copies, {})
        for constant in (True, False):
            api = FakeApi(); api.compare_override = constant
            with self.assertRaises(ValueError):
                compare_known_sources(api, 50, 4, 8)
            self.assertEqual(api.copies, {})

    def test_native_duplicate_contract_has_minimal_rights_and_no_source_close(self):
        api = ThreadHandleApi.__new__(ThreadHandleApi)
        api.acquired_duplicates = api.closed_duplicates = api.maximum_live_duplicates = 0
        api.current_process = lambda: 42
        calls = []
        def duplicate(source_process, source, destination, output, access, inherit, options):
            calls.append((source_process, source, destination, access, inherit, options))
            C.cast(output, C.POINTER(C.c_void_p))[0] = C.c_void_p(900)
            return 1
        api.duplicate_native = duplicate
        with patch.object(C, "set_last_error", create=True), patch.object(C, "get_last_error", return_value=0, create=True):
            self.assertEqual(api.duplicate(50, 4), 900)
        self.assertEqual(calls, [(50, 4, 42, DUPLICATE_ACCESS, False, 0)])
        self.assertEqual(DUPLICATE_ACCESS, 0x00100800)

    def test_finish_closes_process_even_when_stream_close_fails(self):
        for stream_failure, handle_failure in ((True, False), (False, True), (True, True)):
            with self.subTest(stream_failure=stream_failure, handle_failure=handle_failure):
                observer = ThreadHandleObserver.__new__(ThreadHandleObserver)
                observer.api, observer.stream = Mock(), Mock()
                observer.handle, observer.closed = 50, False
                if stream_failure:
                    observer.stream.close.side_effect = OSError("journal flush failed")
                if handle_failure:
                    observer.api.close.side_effect = OSError("native process close failed")
                with self.assertRaises(OSError):
                    observer.finish()
                observer.stream.close.assert_called_once_with()
                observer.api.close.assert_called_once_with(50)
                self.assertIsNone(observer.handle)
                self.assertTrue(observer.closed)
                with self.assertRaisesRegex(ValueError, "closed twice"):
                    observer.finish()
                observer.api.close.assert_called_once_with(50)


class TableControls(unittest.TestCase):
    def raw(self, entries):
        return len(entries).to_bytes(8, "little") + bytes(8) + b"".join(bytes(e) for e in entries)

    def entry(self, handle, kind):
        result = Entry(); result.handle, result.type_index, result.access = handle, kind, 0x100800
        return result

    def test_exact_native_layout_and_type_filter(self):
        raw = self.raw([self.entry(4, 18), self.entry(8, 8)])
        self.assertEqual(C.sizeof(Entry), 40)
        result = parse_table(raw, len(raw), 8)
        self.assertEqual(result["total_handles"], 2)
        self.assertEqual([r["source_handle"] for r in result["entries"]], [8])

    def test_truncation_duplicate_invalid_type_and_count_are_refused(self):
        good = self.raw([self.entry(4, 8)])
        malformed = [good[:-1], self.raw([self.entry(4, 8), self.entry(4, 18)]),
                     self.raw([self.entry(4, 0)]), self.raw([self.entry(0, 8)]),
                     (MAX_HANDLES+1).to_bytes(8, "little")+bytes(8)]
        for raw in malformed:
            with self.subTest(raw=raw[:16]), self.assertRaises(ValueError):
                parse_table(raw, len(raw), 8)
        with self.assertRaises(ValueError):
            parse_table(good, 16, 8)


def synthetic_qualification(root):
    """Synthetic receipt controls only; never real Windows or PE evidence."""
    previous, current = root/"previous", root/"current"
    previous.mkdir(); current.mkdir()
    earlier = qualification_files(previous)
    (previous/"thread-qualification.json").write_text(json.dumps(earlier))
    (current/"t34_thread_fixture.exe").write_bytes((previous/"t34_thread_fixture.exe").read_bytes())
    native, _ = thread_controls()
    for note in native:
        note["pid"], note["process_created_filetime"] = 321, 2000
        for thread in note["threads"]:
            thread["created_filetime"] += 1000
    rows = []
    for index, note in enumerate(native[:-1]):
        entries = [dict(source_handle=t["original_handle"], enumerated_access=0x1fffff,
                        enumerated_attributes=0) for t in note["threads"]]
        table = dict(total_handles=20, thread_type_index=8, entries=entries)
        refs = []
        started = 1000 + index*100
        for number, (thread, entry) in enumerate(zip(note["threads"], entries)):
            captured = dict(pid=321, tid=thread["tid"], created_filetime=thread["created_filetime"],
                lifetime="exited" if thread["exited"] else "live",
                exit_filetime=thread["created_filetime"]+100 if thread["exited"] else None,
                gui=None if thread["exited"] else gui(thread["queue_initialized"]))
            refs.append(dict(**entry, start_ns=started+number*10, end_ns=started+number*10+5,
                source_slot_after="same_numeric_fields", status="own_thread",
                comparison=dict(same_object=True, winerror=0), captured=captured))
        counters = dict(handles=20, gdi=0, user_objects=note["user_objects"])
        rows.append(dict(ordinal=index+1, phase=note["phase"], index=index, pid=321,
            process_created_filetime=2000, start_ns=started, end_ns=started+50,
            resources={"fixture_user_objects":note["user_objects"]}, counters_before=counters,
            counters_after=counters, snapshot=dict(status="observed", table_before=table, table_after=table,
                references=refs, acquired_duplicates=7+index*4, closed_duplicates=7+index*4)))
    for name, records in (("thread-fixture.jsonl", native), ("thread-handle-samples.jsonl", rows)):
        (current/name).write_text("".join(json.dumps(row)+"\n" for row in records))
    (current/"thread-fixture.stderr.txt").write_bytes(b"")
    first, other = (dict(pid=321, tid=t["tid"], created_filetime=t["created_filetime"],
                        signaled=False, exit_filetime=None) for t in native[0]["threads"])
    probe = dict(first_source=101, second_source=102, first=first, repeated=copy.deepcopy(first), different=other,
        same=dict(same_object=True, winerror=0), other=dict(same_object=False, winerror=0),
        acquired_duplicates=3, closed_duplicates=3)
    target = dict(pid=321, created_filetime=2000, image_sha256=earlier["fixture_exe"]["sha256"])
    report = dict(schema=reader.QUAL_SCHEMA, commit="c"*40, source_files=[], session=earlier["session"],
        thread_qualification=reader.file_row(previous/"thread-qualification.json"),
        fixture_exe=reader.file_row(current/"t34_thread_fixture.exe"), passed=True, process_exit=0,
        cleanup_errors=[], studio_executed=False, root_cause_proven=False, strict_t34_accepted=False,
        physical_acceptance=False, fixture_type_input=dict(pid=321,created_filetime=2000,handle=101,tid=11,thread_created_filetime=2001),
        fixture_thread_type=dict(status="observed",types={"Thread":8}), comparison_probe=probe,
        probe_counters_before=rows[0]["counters_before"], probe_counters_after=rows[0]["counters_after"],
        observer=dict(process=target,session=earlier["session"],scope=SCOPE,samples=5,thread_type_index=8,
            process_handle_closed=True,acquired_duplicates=23,closed_duplicates=23,maximum_simultaneous_duplicates=2),
        fixture_transcript=reader.file_row(current/"thread-fixture.jsonl"),
        samples=reader.file_row(current/"thread-handle-samples.jsonl"),
        stderr=reader.file_row(current/"thread-fixture.stderr.txt"),ended_ns=1600,
        commands=[dict(command="next",expected_phase=phase,at_ns=1060+i*100) for i,phase in enumerate(reader.threads.PHASES[1:])])
    return previous, current, json.loads(json.dumps(report)), native, rows


class ReaderControls(unittest.TestCase):
    def verify(self, previous, current, report):
        (current/"thread-handle-qualification.json").write_text(json.dumps(report))
        # The existing C31 reader runs in full on its synthetic control;
        # only source lookup is mocked. Native CLI never supplies this mock.
        with patch.object(reader.threads, "source_rows", return_value=[]):
            return reader.verify_qualification(current, previous, "c"*40, source_files=[])

    def test_complete_synthetic_fixture_binds_live_and_retained_exited_threads(self):
        with tempfile.TemporaryDirectory() as temporary:
            previous, current, report, _, _ = synthetic_qualification(Path(temporary))
            result = self.verify(previous,current,report)
            self.assertEqual(result["retained_exited_threads_observed"], 2)
            self.assertFalse(result["source_slot_lifetime_proven"])
            self.assertFalse(result["numeric_source_reuse_qualified"])
            self.assertFalse(result["strict_t34_accepted"])

    def test_missing_lifetime_identity_reuse_and_gui_overclaims_are_refused(self):
        mutations = [
            lambda rows:rows[0]["snapshot"]["references"].pop(),
            lambda rows:rows[3]["snapshot"]["references"][0]["captured"].update(lifetime="live",exit_filetime=None,gui=gui()),
            lambda rows:rows[0]["snapshot"]["references"][0]["captured"].update(created_filetime=9000),
            lambda rows:rows[3]["snapshot"]["references"][0]["captured"].update(gui=gui()),
            lambda rows:rows[0]["snapshot"]["references"][0]["captured"].update(exit_filetime=9999),
            lambda rows:rows[0]["snapshot"]["references"][0]["comparison"].update(same_object=False),
            lambda rows:rows[0]["snapshot"]["references"][0].update(source_slot_after="stable_identity"),
            lambda rows:rows[0]["counters_after"].update(user_objects=2),
            lambda rows:rows[0].update(start_ns=500),
        ]
        for mutate in mutations:
            with self.subTest(mutate=mutate), tempfile.TemporaryDirectory() as temporary:
                previous,current,report,_,rows=synthetic_qualification(Path(temporary))
                mutate(rows)
                path=current/"thread-handle-samples.jsonl"
                path.write_text("".join(json.dumps(row)+"\n" for row in rows))
                report["samples"]=reader.file_row(path)
                with self.assertRaises(ValueError): self.verify(previous,current,report)

    def test_cleanup_rights_source_close_owner_and_comparison_overclaims_refused(self):
        mutations = [
            lambda r:r["observer"]["scope"].update(duplicate_options=1),
            lambda r:r["observer"]["scope"].update(duplicate_options=2),
            lambda r:r["observer"]["scope"].update(duplicate_access=0x1fffff),
            lambda r:r["observer"]["scope"].update(duplicate_inherit=True),
            lambda r:r["observer"]["scope"].update(source_close=True),
            lambda r:r["observer"]["scope"].update(duplicates_retained_between_samples=True),
            lambda r:r["observer"].update(closed_duplicates=22),
            lambda r:r["observer"].update(maximum_simultaneous_duplicates=3),
            lambda r:r["observer"]["session"].update(nonce="d"*32),
            lambda r:r["observer"]["process"].update(created_filetime=3000),
            lambda r:r["comparison_probe"]["other"].update(same_object=True),
            lambda r:r["comparison_probe"]["repeated"].update(tid=12),
            lambda r:r["fixture_type_input"].update(handle=102),
            lambda r:r["fixture_thread_type"]["types"].update(Thread=9),
            lambda r:r.update(cleanup_errors=["unclosed source reference"]),
            lambda r:r.update(strict_t34_accepted=True),
            lambda r:r.update(root_cause_proven=True),
            lambda r:r.update(allocation_callsite_proven=True),
            lambda r:r["commands"][2].update(expected_phase="queue-a"),
        ]
        for mutate in mutations:
            with self.subTest(mutate=mutate), tempfile.TemporaryDirectory() as temporary:
                previous,current,report,_,_=synthetic_qualification(Path(temporary))
                mutate(report)
                with self.assertRaises(ValueError): self.verify(previous,current,report)

    def test_foreign_and_unknown_rows_cannot_expose_guessed_local_identity(self):
        api=FakeApi(); api.objects[1]["pid"]=99
        snapshot=ThreadHandleInventory(api,50,11,8).sample()
        reader.check_snapshot(snapshot,11,8,0,10**30)
        snapshot["references"][0]["captured"]["tid"]=71
        with self.assertRaises(ValueError):reader.check_snapshot(snapshot,11,8,0,10**30)
        api=FakeApi();api.on_gui=lambda:api.slots.update({4:2})
        snapshot=ThreadHandleInventory(api,50,11,8).sample()
        reader.check_snapshot(snapshot,11,8,0,10**30)
        snapshot["references"][0]["captured"]={"pid":11,"tid":71}
        with self.assertRaises(ValueError):reader.check_snapshot(snapshot,11,8,0,10**30)

    def test_raw_byte_tamper_and_duplicate_json_are_not_repaired(self):
        for kind in ("bytes","json"):
            with self.subTest(kind=kind),tempfile.TemporaryDirectory() as temporary:
                previous,current,report,_,_=synthetic_qualification(Path(temporary))
                raw=json.dumps(report)
                if kind=="bytes":
                    with (current/"thread-handle-samples.jsonl").open("ab") as stream:stream.write(b"{}\n")
                else:raw=raw[:-1]+',"passed":true}'
                (current/"thread-handle-qualification.json").write_text(raw)
                with patch.object(reader.threads,"source_rows",return_value=[]),self.assertRaises(ValueError):
                    reader.verify_qualification(current,previous,"c"*40,source_files=[])

    def test_studio_claims_and_summary_preserve_partial_capture_limits(self):
        report=dict(schema=reader.SCHEMA,commit="c"*40,steady=False,source_files=[],observer={},qualification={},samples={},
                    root_cause_proven=False,strict_t34_accepted=False,physical_acceptance=False)
        reader.check_studio_claims(report)
        for key in ("root_cause_proven","strict_t34_accepted","physical_acceptance","source_slot_identity_proven"):
            with self.subTest(key=key),self.assertRaises(ValueError):reader.check_studio_claims(dict(report,**{key:True}))
        counts=dict(handles=20,gdi=0,user_objects=1)
        row=dict(phase="cycle",index=4,resources=counts,counters_before=counts,counters_after=counts,
                 snapshot=dict(status="unavailable",references=[]))
        summary=reader.summarize([row])
        self.assertEqual(summary["unavailable_samples"],1)
        self.assertEqual(summary["sample_count"],1)
        self.assertTrue(summary["source_slots_are_not_object_identities"])
        self.assertFalse(summary["allocation_callsite_proven"])


if __name__ == "__main__":
    unittest.main()
