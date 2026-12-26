"""Portable parser, ownership and refusal controls; no native PASS claim."""
from copy import deepcopy
import ctypes as C
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import diagnostic_object_census as census
from diagnostic_object_census import (
    BOUNDS, CAPTURE_FLAGS, HandleEntry, MAX_CAPTURE_NS, MAX_HANDLES, MAX_RECORD_BYTES,
    PssHandle, PssThread, Refused, canonical, owned_native, parse_handle_buffer,
    pss_handle_metadata, pss_rows, refusal, safe_name, thread_modules, type_correspondence,
)
from diagnostic_object_census_receipt import (
    MAX_CHILD_WALL_NS, POSITION, SCHEMA, SCOPE, expected_phases, parse, pin,
    read_bounded, row_hash, validate_capture, validate_trace,
)
from diagnostic_object_census_window import Evidence, child_capture


def identity():
    return dict(pid=77, created_100ns=100, owner_hwnd=10, exe_sha256="e" * 64)


def capture():
    return dict(status="observed", identity=identity(), capture_flags=CAPTURE_FLAGS,
        pointer_bits=64, capture_ns=1000,
        before=dict(status="observed", rows=[dict(handle=4, type_index=7), dict(handle=8, type_index=8)]),
        after=dict(status="observed", rows=[dict(handle=4, type_index=7), dict(handle=8, type_index=8)]),
        pss_handles=[dict(handle=4, flags=9, object_type=4, type_name="Event"),
                     dict(handle=8, flags=0, object_type=None, type_name=None)],
        threads=[dict(pid=77, tid=12, created_100ns=101, start_address=4100, terminated=False)],
        modules=dict(status="observed", rows=[dict(base=4096, size=512, name="UIAutomationCore.dll")]))


def fixture(steady=False):
    cycles = [dict(client_pid=100 if steady or i <= 25 else 200)
              for i in range(1, 1001 if steady else 51)]
    original = dict(commit="a" * 40, passed=False, error="ValueError: original resource refusal",
        process=dict(pid=77, hwnd=10, ci=True, image_sha256="e" * 64),
        exe_sha256="e" * 64, cycles=cycles,
        cycle_schema="pianino.diagnostic-cycles.steady.v1" if steady else "pianino.diagnostic-cycles.v3",
        client_transition={})
    phases = expected_phases(original, steady)
    snapshots = []
    for ordinal, (phase, count, client) in enumerate(phases, 1):
        resource = dict(handles=200 + ordinal, private_bytes=1024 * ordinal)
        original["client_transition"][phase] = resource
        snapshots.append(dict(ordinal=ordinal, phase=phase, preceding_cycle=count,
            uia_pid=client, resource_sha256=row_hash(resource), started_ns=ordinal * 10000,
            finished_ns=ordinal * 10000 + 1000, capture=capture()))
    original_pin = pin(canonical(original), "cycles.json")
    reference_pin = pin(b"original retained cycles", "object-census-reference.json")
    trace = dict(schema=SCHEMA, collector_commit="b" * 40, workload_commit=original["commit"],
        mode="steady" if steady else "short", diagnostic_only=True, instrumented_run=True,
        atomic_with_resources=False, full_t34=False, root_cause_proven=False,
        scope=SCOPE, position=POSITION, bounds=deepcopy(BOUNDS), collector_sources=[], workload_sources=[],
        identity=identity(), process=deepcopy(original["process"]), reference=deepcopy(reference_pin),
        original_cycles=deepcopy(original_pin), progress=pin(b"progress", "object-census-progress.jsonl"),
        original_passed=False, original_error=original["error"], snapshots=snapshots)
    return trace, original, original_pin, reference_pin


class CensusReaderTests(unittest.TestCase):
    def reject(self, mutate):
        values = fixture()
        mutate(values[0])
        with self.assertRaises((ValueError, KeyError, TypeError)):
            validate_trace(*values)

    def test_complete_short_and_steady_keep_original_failure(self):
        for steady, count in ((False, 5), (True, 2)):
            values = fixture(steady)
            before = canonical(values[1])
            result = validate_trace(*values)
            self.assertEqual(len(result), count)
            self.assertEqual(result[0]["threads"][0]["module_name"], "UIAutomationCore.dll")
            self.assertFalse(result[0]["root_cause_proven"])
            self.assertEqual(canonical(values[1]), before)
            self.assertFalse(values[0]["original_passed"])

    def test_original_result_flags_and_pins_cannot_be_promoted(self):
        for field in ("full_t34", "root_cause_proven", "atomic_with_resources", "original_passed"):
            with self.subTest(field=field):
                self.reject(lambda t: t.update({field: True}))
        self.reject(lambda t: t.update(instrumented_run=False))
        self.reject(lambda t: t.update(original_error=None))
        self.reject(lambda t: t["reference"].update(sha256="0" * 64))
        self.reject(lambda t: t["original_cycles"].update(bytes=9999))

    def test_exact_phase_order_counts_uia_owner_and_resource_are_required(self):
        self.reject(lambda t: t["snapshots"].pop(1))
        self.reject(lambda t: t["snapshots"].reverse())
        self.reject(lambda t: t["snapshots"][1].update(uia_pid=100))
        self.reject(lambda t: t["snapshots"][2].update(preceding_cycle=26))
        self.reject(lambda t: t["snapshots"][2].update(resource_sha256="0" * 64))
        self.reject(lambda t: t["snapshots"][2].update(ordinal=True))

    def test_pid_reuse_foreign_hwnd_or_executable_cannot_be_observed(self):
        self.reject(lambda t: t["identity"].update(pid=88))
        self.reject(lambda t: t["identity"].update(owner_hwnd=99))
        self.reject(lambda t: t["identity"].update(exe_sha256="0" * 64))
        self.reject(lambda t: t["snapshots"][1]["capture"]["identity"].update(created_100ns=99))
        self.reject(lambda t: t["snapshots"][1]["capture"]["threads"][0].update(pid=88))
        self.reject(lambda t: t["snapshots"][1]["capture"]["threads"][0].update(created_100ns=99))

    def test_extra_paths_names_memory_or_unsupported_flags_are_refused(self):
        mutations = [
            lambda c: c.update(memory="private"),
            lambda c: c["pss_handles"][0].update(object_name="private"),
            lambda c: c["threads"][0].update(context="private"),
            lambda c: c["modules"]["rows"][0].update(name="C:\\private\\app.dll"),
            lambda c: c["pss_handles"][0].update(type_name="\\private"),
            lambda c: c.update(capture_flags=CAPTURE_FLAGS | 8),
            lambda c: c.update(pointer_bits=32),
        ]
        for mutate in mutations:
            with self.subTest(mutate=mutate):
                self.reject(lambda t: mutate(t["snapshots"][0]["capture"]))

    def test_native_refusal_is_explicit_and_has_no_partial_capture(self):
        values = fixture()
        values[0]["snapshots"][0]["capture"] = refusal("pss-capture", 5)
        result = validate_trace(*values)
        self.assertEqual(result[0], dict(phase="before_exit", status="refused", reason="pss-capture", code=5))
        self.reject(lambda t: t["snapshots"][0]["capture"].update(status="refused", reason="pss-capture", code=5))
        self.reject(lambda t: t["snapshots"][0].update(capture=refusal("pss-capture", 5) | {"rows": []}))

    def test_unavailable_handle_or_module_observation_stays_unknown(self):
        value = capture()
        value["before"] = refusal("handle-query", 5)
        value["modules"] = refusal("module-changed")
        result = validate_capture(value, identity())
        self.assertIsNone(result["type_index_names"])
        self.assertIsNone(result["before_by_type"])
        self.assertEqual(result["threads"][0]["module_status"], "module-snapshot-unavailable")
        self.assertIsNone(result["threads"][0]["module_name"])

    def test_duplicate_unsorted_empty_and_overlapping_metadata_are_refused(self):
        self.reject(lambda t: t["snapshots"][0]["capture"]["threads"].append(
            deepcopy(t["snapshots"][0]["capture"]["threads"][0])))
        self.reject(lambda t: t["snapshots"][0]["capture"]["pss_handles"].reverse())
        self.reject(lambda t: t["snapshots"][0]["capture"].update(threads=[]))
        self.reject(lambda t: t["snapshots"][0]["capture"]["modules"]["rows"].append(
            dict(base=4100, size=500, name="other.dll")))

    def test_capture_and_child_deadlines_cannot_be_hidden(self):
        self.reject(lambda t: t["snapshots"][0]["capture"].update(capture_ns=MAX_CAPTURE_NS + 1))
        self.reject(lambda t: t["snapshots"][0].update(finished_ns=MAX_CHILD_WALL_NS + 10001))
        self.reject(lambda t: t["snapshots"][1].update(started_ns=1))
        self.reject(lambda t: t["snapshots"][0]["capture"].update(capture_ns=True))

    def test_nonfinite_duplicate_json_and_large_input_are_refused(self):
        for raw in (b'{"pid":77,"pid":88}', b'{"x":NaN}', b'{"x":Infinity}'):
            with self.assertRaises(ValueError):
                parse(raw)
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "oversized.json"
            path.write_bytes(b"x" * 20)
            with self.assertRaises(ValueError):
                read_bounded(path, 19)


class CensusParserTests(unittest.TestCase):
    def test_checked_x64_layout_and_bounded_handle_buffer(self):
        self.assertEqual((C.sizeof(PssHandle), C.sizeof(PssThread), C.sizeof(HandleEntry)), (136, 120, 40))
        entries = [HandleEntry(8, 1, 1, 0, 9, 0, 0), HandleEntry(4, 1, 1, 0, 7, 0, 0)]
        raw = (2).to_bytes(8, "little") + bytes(8) + b"".join(bytes(item) for item in entries)
        self.assertEqual(parse_handle_buffer(raw, len(raw)), [dict(handle=4, type_index=7), dict(handle=8, type_index=9)])
        for corrupt, returned in ((raw, len(raw)-1), (raw[:16], 16),
                ((MAX_HANDLES+1).to_bytes(8, "little") + raw[8:], len(raw))):
            with self.assertRaises(ValueError):
                parse_handle_buffer(corrupt, returned)
        duplicate = raw[:16] + bytes(entries[0]) * 2
        with self.assertRaises(ValueError):
            parse_handle_buffer(duplicate, len(duplicate))

    def test_correspondence_requires_both_adjacent_indexes_and_keeps_conflict(self):
        before = [dict(handle=4, type_index=7), dict(handle=8, type_index=7), dict(handle=12, type_index=8)]
        pss = [dict(handle=4, type_name="Event"), dict(handle=8, type_name="Mutant"), dict(handle=12, type_name="Thread")]
        after = deepcopy(before)
        after[2]["type_index"] = 9
        result = type_correspondence(before, pss, after)
        self.assertEqual(result[0], dict(type_index=7, name=None, witnesses=2, status="conflicting-names"))
        self.assertTrue(all(row["name"] is None for row in result))
        self.assertEqual(result[1]["status"], "unknown")

    def test_module_endpoint_is_exclusive_and_zero_start_is_unknown(self):
        rows = [dict(start_address=0), dict(start_address=4096), dict(start_address=4608)]
        result = thread_modules(rows, [dict(base=4096, size=512, name="owner.dll")])
        self.assertEqual([row["module_status"] for row in result], ["start-unavailable", "matched-range", "unmapped"])
        self.assertTrue(safe_name("UIAutomationCore.dll", 260))
        for value in ("", "a/b.dll", "a\\b.dll", "x\x00", "x\ud800", "a" * 260):
            self.assertFalse(safe_name(value, 260))

    def test_owned_descriptor_is_released_after_body_failure_and_reports_cleanup(self):
        released, cleanup = [], []
        def create(pointer):
            C.cast(pointer, C.POINTER(C.c_void_p))[0] = 123
            return 0
        def free(value):
            released.append(value)
            return 5
        with self.assertRaisesRegex(RuntimeError, "original"):
            with owned_native(create, free, "pss-capture", cleanup):
                raise RuntimeError("original")
        self.assertEqual(released, [123])
        self.assertEqual(cleanup, [dict(operation="pss-capture", code=5)])
        with self.assertRaises(Refused):
            with owned_native(lambda _: 5, free, "pss-capture", cleanup):
                self.fail("failed acquisition entered")
        self.assertEqual(released, [123])

    def test_transition_observer_stores_original_bytes_before_callback(self):
        observed = []
        evidence = Evidence(dict(passed=False), lambda key, value: observed.append((key, deepcopy(value))))
        evidence["client_transition"] = {}
        original = dict(handles=264, user_objects=14)
        evidence["client_transition"]["before_exit"] = original
        self.assertIs(evidence["client_transition"]["before_exit"], original)
        self.assertEqual(observed, [("before_exit", original)])
        self.assertEqual(parse(canonical(evidence))["client_transition"]["before_exit"], original)
        with self.assertRaises(ValueError):
            evidence["client_transition"]["before_exit"] = original
        with self.assertRaises(ValueError):
            evidence["client_transition"] = {}

    def test_native_capture_is_explicitly_unavailable_on_non_windows(self):
        with patch.object(census.sys, "platform", "linux"):
            self.assertEqual(census.capture(identity(), Path("not-read.exe")), refusal("unsupported-platform"))

    def test_documented_type_does_not_dereference_optional_name_buffers(self):
        row = PssHandle(handle=4, flags=9, object_type=4,
                        type_length=65535, type_name=1, object_length=65535, object_name=1)
        with patch.object(C, "string_at", side_effect=AssertionError("name pointer read")):
            self.assertEqual(pss_handle_metadata(row),
                dict(handle=4, flags=9, object_type=4, type_name="Event"))
            row.flags, row.object_type = 0, 0xffffffff
            self.assertEqual(pss_handle_metadata(row),
                dict(handle=4, flags=0, object_type=None, type_name=None))
            row.flags, row.object_type = 1, 0
            self.assertIsNone(pss_handle_metadata(row)["type_name"])

    def test_documented_type_provenance_cannot_be_forged(self):
        for update in (dict(flags=0), dict(flags=16), dict(flags=True),
                       dict(object_type=None), dict(object_type=True),
                       dict(object_type=7), dict(type_name="Thread")):
            with self.subTest(update=update):
                value = capture()
                value["pss_handles"][0].update(update)
                with self.assertRaises(ValueError):
                    validate_capture(value, identity())

    @unittest.skipUnless(census.sys.platform == "win32", "native Windows collector control")
    def test_native_unnamed_event_has_documented_object_type(self):
        api = census.Native()
        kernel = C.WinDLL("kernel32", use_last_error=True)
        create = kernel.CreateEventW
        create.restype = census.PTR
        create.argtypes = (census.PTR, census.I32, census.I32, C.c_wchar_p)
        event = create(None, True, False, None)
        self.assertTrue(event, "owned unnamed event creation failed")
        cleanup = []
        try:
            handles, threads = pss_rows(api, api.current(), os.getpid(), lambda: None, cleanup)
            observed = next(row for row in handles if row["handle"] == event)
            self.assertEqual(observed["object_type"], 4)
            self.assertEqual(observed["type_name"], "Event")
            self.assertEqual(observed["flags"] & 1, 1)
            self.assertTrue(threads)
        finally:
            self.assertTrue(api.close(event), "owned event close failed")
        self.assertEqual(cleanup, [], "PSS local resource cleanup failed")

    def test_child_timeout_terminates_only_the_spawned_observer(self):
        state = dict(killed=0, waited=0, command=None)
        class Child:
            returncode = None
            def wait(self, timeout):
                state["waited"] += 1
                if state["waited"] == 1:
                    raise subprocess.TimeoutExpired("observer", timeout)
                self.returncode = 1
                return 1
            def kill(self):
                state["killed"] += 1
            def poll(self):
                return self.returncode
        def spawn(command, **kwargs):
            state["command"] = command
            self.assertTrue(kwargs["close_fds"])
            self.assertNotIn("shell", kwargs)
            return Child()
        with patch("diagnostic_object_census_window.subprocess.Popen", spawn):
            result = child_capture(identity(), Path("owned.exe"))
        self.assertEqual(result, refusal("collector-timeout"))
        self.assertEqual(state["killed"], 1)
        self.assertTrue(state["command"][2].endswith("diagnostic_object_census.py"))


if __name__ == "__main__":
    unittest.main()
