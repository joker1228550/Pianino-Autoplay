import copy
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

from diagnostic_heap_receipt import (
    calibration, canonical, common_clock, decode_records, helper_transcript,
    parse, pin, snapshot_provenance, stack_report, verify_commands, verify_xperf_help,
)
from diagnostic_heap_trace import Evidence, collect_inventory, command, logger_blocks, owned_logger


def help_fixture(folder):
    row = dict(installed_only=True, installation_performed=False, elevated=True,
               status="supported", path="xperf.exe")
    help_text = dict(start="    -heap Enable heap tracing\n    -Pids pid [...] Apply flags\n",
                     stackwalk="    HeapAlloc    HeapRealloc\n", heap="Heap analysis help\n")
    for name, value in help_text.items():
        (folder / ("xperf-help-" + name + ".stdout")).write_text("", encoding="utf-8")
        (folder / ("xperf-help-" + name + ".stderr")).write_text(value, encoding="utf-8")
        row[name + "_help"] = "\n" + value
    return row


def fixture():
    header = dict(kind="header", pid=77, events_lost=0, buffers_lost=0, clock=1,
                  frequency=10_000_000, start_filetime=100, end_filetime=1000)
    rows = []
    blocks = []
    for index, (address, size, freed) in enumerate(((401, 8193, False), (402, 12289, False),
                                                  (403, 4097, True))):
        stamp = 110 + index * 10
        rows.append(dict(kind="alloc", pid=77, tid=9, qpc=stamp, heap=30,
                         address=address, size=size, frames=[]))
        rows.append(dict(kind="stack", pid=77, tid=9, qpc=stamp,
                         frames=[2010 if freed else 1010, 3000]))
        blocks.append(dict(address=address, size=size, freed=freed,
                           before_qpc=stamp-1, after_qpc=stamp+1,
                           allocation_tag=29 if freed else 11))
    rows.append(dict(kind="free", pid=77, tid=9, qpc=140, heap=30, address=403, frames=[]))
    complete = dict(kind="complete", events=8, heap_events=4, stack_events=3, metadata_events=1)
    ready = dict(phase="ready", pid=77, tid=9, frequency=10_000_000,
                 retained_extent=[1000, 1100], released_extent=[2000, 2100])
    allocated = dict(phase="allocated", pid=77, heap=30, blocks=blocks)
    return [header, *rows, complete], ready, allocated


class HeapReceiptTests(unittest.TestCase):
    def test_successful_help_on_stderr_and_split_streams_are_retained(self):
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            text = command([sys.executable, "-c", "import sys; sys.stderr.buffer.write(b'help\\n')"],
                           folder, "stderr-help")
            self.assertEqual(text, "\nhelp\n")
            self.assertEqual((folder / "stderr-help.stdout").read_bytes(), b"")
            self.assertEqual((folder / "stderr-help.stderr").read_bytes(), b"help\n")
            text = command([sys.executable, "-c",
                            "import sys; print('stdout'); sys.stderr.write('stderr\\n')"],
                           folder, "split-help")
            self.assertEqual(text, "stdout\n\nstderr\n")
            self.assertEqual((folder / "split-help.stdout").read_text(), "stdout\n")
            self.assertEqual((folder / "split-help.stderr").read_text(), "stderr\n")

    def test_successful_logger_inventory_on_stderr_can_be_read(self):
        with tempfile.TemporaryDirectory() as directory:
            text = command([sys.executable, "-c",
                            "import sys; sys.stderr.write('Logger Name : owned\\nEvents Lost : 0\\n')"],
                           directory, "logger-status")
            self.assertEqual(logger_blocks(text), {"owned": {"Events Lost": "0"}})

    def test_help_text_never_overrides_failed_exit_or_command_output_cap(self):
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaisesRegex(ValueError, "diagnostic command failed"):
                command([sys.executable, "-c",
                         "import sys; sys.stderr.write('-heap -Pids HeapAlloc HeapRealloc'); sys.exit(2)"],
                        directory, "failed-help")
            with self.assertRaisesRegex(ValueError, "bounded command output"):
                command([sys.executable, "-c", "import sys; sys.stderr.write('x' * 1048577)"],
                        directory, "oversized-help")

    def test_help_requires_the_pid_option_not_a_new_process_or_substring(self):
        with tempfile.TemporaryDirectory() as directory:
            row = help_fixture(Path(directory))
            verify_xperf_help(row)
            for changed in (dict(row, start_help="-heap enabled\n-PidNewProcess command\n"),
                            dict(row, start_help="Text mentioning -heap and -Pids\n"),
                            dict(row, start_help=""), dict(row, stackwalk_help="HeapAllocOther HeapRealloc"),
                            dict(row, stackwalk_help="HeapAlloc"), dict(row, stackwalk_help=None)):
                with self.assertRaisesRegex(ValueError, "lacks PID heap stacks"):
                    verify_xperf_help(changed)

    def test_failed_native_help_inventory_is_saved_before_refusal(self):
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            tool = folder / "xperf.exe"
            tool.write_bytes(b"test-only tool pin")
            row = dict(installed_only=True, installation_performed=False, elevated=True)
            with patch("diagnostic_heap_trace.command", side_effect=["unsupported", "", "heap help"]):
                with self.assertRaisesRegex(ValueError, "lacks PID heap stacks"):
                    collect_inventory(tool, folder, row)
            retained = parse((folder / "xperf-inventory.json").read_bytes())
            self.assertEqual(retained["status"], "refused")
            self.assertEqual(retained["start_help"], "unsupported")
            self.assertEqual(retained["sha256"], pin(tool)["sha256"])
            self.assertEqual(retained["error"], "installed xperf lacks PID heap stacks")

    def test_actual_known_alloc_free_and_exact_allocating_function_extent(self):
        records, ready, allocated = fixture()
        result = calibration(decode_records(records, 77), ready, allocated)
        self.assertEqual(result["retained_bytes"], 20482)
        self.assertEqual(result["freed_allocations"], 1)
        self.assertTrue(result["allocation_tags_observed"])

    def test_calibration_requires_observed_allocation_tags_and_distinct_extents(self):
        for tag in (None, 0, 29, 11.0, True):
            records, ready, allocated = fixture()
            allocated["blocks"][0]["allocation_tag"] = tag
            with self.assertRaisesRegex(ValueError, "allocation oracle differs"):
                calibration(decode_records(records, 77), ready, allocated)
        for extent in ([1000, 1100], [1050, 1150], [1099, 2100]):
            records, ready, allocated = fixture()
            ready["released_extent"] = extent
            with self.assertRaisesRegex(ValueError, "extents overlap"):
                calibration(decode_records(records, 77), ready, allocated)

    def test_native_helper_transcript_binds_ready_allocated_and_released_in_order(self):
        _, ready, allocated = fixture()
        released = dict(phase="released", pid=77)
        rows = [ready, allocated, released]
        encode = lambda values: b"\n".join(map(canonical, values)) + b"\n"
        raw = encode(rows)
        helper_transcript(raw, ready, allocated)
        numeric_freed = copy.deepcopy(allocated)
        numeric_freed["blocks"][2]["freed"] = 1
        for changed in (
            [allocated, ready, released],
            [ready, allocated],
            [*rows, released],
            [ready, allocated, dict(phase="released", pid=78)],
            [dict(ready, pid=78), allocated, released],
            [ready, dict(allocated, heap=99), released],
            [ready, numeric_freed, released],
            [dict(ready, pid=77.0), allocated, released],
        ):
            with self.assertRaises(ValueError):
                helper_transcript(encode(changed), ready, allocated)
        for bad in (raw[:-1], raw + b"\n", b"{}\nnot-json\n{}\n",
                    b'{"phase":"ready","pid":77,"pid":78}\n{}\n{}\n'):
            with self.assertRaises(ValueError):
                helper_transcript(bad, ready, allocated)
        with self.assertRaises(ValueError):
            helper_transcript(raw, dict(ready, retained_extent=[999, 1100]), allocated)
        with self.assertRaises(ValueError):
            helper_transcript(raw, ready, dict(allocated, heap=99))

    def test_independent_studio_qpc_clock_must_match_the_native_helper(self):
        records, ready, _ = fixture()
        helper, studio = decode_records(records, 77), decode_records(records, 77)
        common_clock(helper, studio, ready)
        studio["header"] = dict(studio["header"], frequency=ready["frequency"] + 1)
        with self.assertRaisesRegex(ValueError, "different QPC clocks"):
            common_clock(helper, studio, ready)

    def test_native_snapshot_counts_require_matching_named_property_validation(self):
        reader = decode_records(fixture()[0], 77)
        for count in (0, 3):
            reader["complete"].update(owned_snapshot_events=count, snapshot_properties_verified=count)
            snapshot_provenance(reader)
        for count, verified in ((None, 0), (3, 2), (0, False), (True, 1), (5, 5)):
            reader["complete"].update(owned_snapshot_events=count, snapshot_properties_verified=verified)
            with self.assertRaisesRegex(ValueError, "snapshot ownership"):
                snapshot_provenance(reader)

    def test_pid_loss_clock_and_native_completion_are_required(self):
        for mutate in (
            lambda rows: rows[0].update(events_lost=1),
            lambda rows: rows[0].update(buffers_lost=1),
            lambda rows: rows[0].update(clock=2),
            lambda rows: rows[0].update(clock=True),
            lambda rows: rows[0].update(events_lost=False),
            lambda rows: rows[0].update(end_filetime=0),
            lambda rows: rows[0].update(end_filetime=600_000_101),
            lambda rows: rows[1].update(pid=78),
            lambda rows: rows[2].update(pid=78),
            lambda rows: rows[-1].update(events=1),
            lambda rows: rows.pop(),
        ):
            rows = fixture()[0]
            mutate(rows)
            with self.assertRaises(ValueError):
                decode_records(rows, 77)

    def test_helper_refuses_missing_free_wrong_size_or_nearby_symbol(self):
        for change in ("free", "size", "extent", "timestamp", "thread", "missing_stack"):
            rows, ready, allocated = fixture()
            if change == "free":
                rows[-2]["address"] = 999
            elif change == "size":
                rows[1]["size"] += 1
            elif change == "extent":
                ready["retained_extent"] = [1020, 1100]
            elif change == "timestamp":
                allocated["blocks"][0]["before_qpc"] = 111
            elif change == "thread":
                ready["tid"] += 1
            else:
                rows[2]["frames"] = [9000]
            with self.assertRaises(ValueError):
                calibration(decode_records(rows, 77), ready, allocated)

    def test_duplicate_live_address_and_conflicting_stack_are_refused(self):
        for change in ("pointer", "inline", "duplicate_stack"):
            rows = fixture()[0]
            if change == "pointer":
                rows[3]["address"] = rows[1]["address"]
            elif change == "inline":
                rows[1]["frames"] = [999]
            else:
                rows.insert(3, copy.deepcopy(rows[2]))
                rows[-1]["events"] += 1
                rows[-1]["stack_events"] += 1
            with self.assertRaises(ValueError):
                decode_records(rows, 77)

    def test_outstanding_interval_does_not_count_a_freed_block_as_a_leak(self):
        reader = decode_records(fixture()[0], 77)
        modules = [dict(name="helper.exe", base=1000, size=3000)]
        before = stack_report(reader, 100, 135, modules)
        after = stack_report(reader, 100, 150, modules)
        self.assertEqual(before["outstanding_bytes"], 24579)
        self.assertEqual(after["outstanding_bytes"], 20482)
        self.assertEqual(after["stacks"][0]["frames"][0]["rva"], 10)
        self.assertFalse(after["full_t34"])
        self.assertFalse(after["root_cause_proven"])

    def test_realloc_replaces_real_old_address_and_destroy_ends_lifetime(self):
        rows = fixture()[0]
        rows.insert(-1, dict(kind="realloc", pid=77, tid=9, qpc=150, heap=30,
            old_address=401, old_size=8193, address=404, size=16387, frames=[1010]))
        rows[-1]["events"] += 1
        rows[-1]["heap_events"] += 1
        reader = decode_records(rows, 77)
        self.assertEqual(stack_report(reader, 100, 160, [])["outstanding_bytes"], 28676)
        rows.insert(-1, dict(kind="destroy", pid=77, tid=9, qpc=170, heap=30, frames=[]))
        rows[-1]["events"] += 1
        rows[-1]["heap_events"] += 1
        self.assertEqual(stack_report(decode_records(rows, 77), 100, 180, [])["outstanding_bytes"], 0)

    def test_attach_does_not_invent_prior_allocations(self):
        rows = fixture()[0]
        rows.insert(1, dict(kind="free", pid=77, tid=9, qpc=105, heap=31, address=900, frames=[]))
        rows[-1]["events"] += 1
        rows[-1]["heap_events"] += 1
        reader = decode_records(rows, 77)
        self.assertEqual(reader["unknown_prior_frees"], 1)
        self.assertEqual(len(reader["allocations"]), 3)

    def test_outstanding_without_a_stack_and_ambiguous_modules_refuse(self):
        rows = fixture()[0]
        rows.pop(2)
        rows[-1]["events"] -= 1
        rows[-1]["stack_events"] -= 1
        with self.assertRaises(ValueError):
            stack_report(decode_records(rows, 77), 100, 150, [])
        with self.assertRaises(ValueError):
            stack_report(decode_records(fixture()[0], 77), 100, 150,
                [dict(name="a.dll", base=1000, size=100), dict(name="b.dll", base=1000, size=100)])

    def test_report_caps_refuse_without_silently_truncating_stacks(self):
        reader = decode_records(fixture()[0], 77)
        with patch("diagnostic_heap_receipt.MAX_REPORT_GROUPS", 1):
            with self.assertRaisesRegex(ValueError, "group cap"):
                stack_report(reader, 100, 135, [])
        with patch("diagnostic_heap_receipt.MAX_REPORT_BYTES", 8):
            with self.assertRaisesRegex(ValueError, "report byte cap"):
                stack_report(reader, 100, 150, [])

    def test_sample_hooks_preserve_original_rows_and_exact_handoff(self):
        observed = []
        evidence = Evidence({}, lambda phase, row: observed.append((phase, row)))
        evidence["cycles"] = []
        evidence["client_transition"] = {}
        rows = [dict(index=index) for index in range(1, 51)]
        for row in rows:
            evidence["cycles"].append(row)
        for phase in ("before_exit", "after_exit", "after_new_client", "before_final_exit", "after_final_exit"):
            evidence["client_transition"][phase] = dict(phase=phase)
        self.assertEqual(evidence["cycles"], rows)
        self.assertIs(observed[0][1], rows[5])
        self.assertEqual([phase for phase, _ in observed], ["settled_6", "before_exit", "after_exit",
            "after_new_client", "before_final_exit", "after_final_exit"])
        with self.assertRaises(ValueError):
            evidence["cycles"] = []

    def test_only_nonce_session_with_owned_path_can_be_stopped_even_on_loss(self):
        with tempfile.TemporaryDirectory() as directory:
            target = Path(directory) / "studio.etl"
            row = {"Log Filename": str(target), "Events Lost": "0", "Log Buffers Lost": "0",
                   "Real Time Buffers Lost": "0", "Log File Mode": "Sequential",
                   "Buffer Size": "1024", "Minimum Buffers": "16", "Maximum Buffers": "16",
                   "Maximum File Size": "256"}
            self.assertEqual(owned_logger({"mine": row}, "mine", target, 77), target.resolve())
            for changed in ({**row, "Log Filename": str(target.with_name("foreign.etl"))},
                            {**row, "Events Lost": "2"}, {**row, "Log File Mode": "Circular"},
                            {**row, "Maximum File Size": "0"}, {**row, "Minimum Buffers": "128"}):
                with self.assertRaises(ValueError):
                    owned_logger({"mine": changed}, "mine", target, 77)
            self.assertEqual(owned_logger({"mine": {**row, "Events Lost": "2"}},
                "mine", target, 77, check_loss=False), target.resolve())
            self.assertEqual(owned_logger({"mine": {**row, "Maximum File Size": "0"}},
                "mine", target, 77, check_loss=False), target.resolve())
            with self.assertRaises(ValueError):
                owned_logger({"foreign": row}, "mine", target, 77, check_loss=False)

    def test_command_replay_refuses_global_or_foreign_trace_and_missing_stop(self):
        with tempfile.TemporaryDirectory() as directory:
            parent = Path(directory)
            folder = parent / "diagnostic-export"
            folder.mkdir()
            helper = parent / "diagnostic-heap-helper.exe"
            helper.write_bytes(b"test-only helper pin")
            inventory = help_fixture(folder)
            (folder / "xperf-inventory.json").write_bytes(canonical(inventory))
            receipt = dict(helper_binary=pin(helper), helper_ready=dict(pid=77), identity=dict(pid=88),
                helper_trace_name="PianinoHeap_77_0123456789abcdef", trace_name="PianinoHeap_88_0123456789abcdef",
                helper_etl="helper.etl", studio_etl="studio.etl")
            argv = [["xperf.exe", "-help", name] for name in ("start", "stackwalk", "heap")]
            labels = ["xperf-help-" + name for name in ("start", "stackwalk", "heap")]
            for label, pid in (("helper", 77), ("studio", 88)):
                name = receipt["helper_trace_name" if label == "helper" else "trace_name"]
                argv.extend([
                    ["xperf.exe", "-start", name, "-heap", "-Pids", str(pid),
                     "-BufferSize", "1024", "-MinBuffers", "16", "-MaxBuffers", "16",
                     "-stackwalk", "HeapAlloc+HeapRealloc", "-ClockType", "PerfCounter",
                     "-FileMode", "Sequential", "-MaxFile", "256", "-f", str(folder / (label + ".etl"))],
                    ["xperf.exe", "-stop", name],
                    [str(helper), "decode", str(folder / (label + ".etl")), str(pid),
                     str(folder / (label + "-events.jsonl"))]])
                labels.extend([label + "-02-start", label + "-05-stop", label + "-decode"])
            rows = [dict(label=label, args=args, started_ns=(index+1)*1_000_000)
                    for index, (label, args) in enumerate(zip(labels, argv))]
            def write_rows(current):
                (folder / "heap-commands.jsonl").write_bytes(b"\n".join(map(canonical, current)))
            write_rows(rows)
            verify_commands(folder, receipt)
            for change in ("base", "pid", "extra_pid", "new_process", "bare_stop", "foreign_stop",
                           "missing_stop", "unbounded_file"):
                changed = copy.deepcopy(rows)
                if change == "base":
                    changed[3]["args"] = ["xperf.exe", "-on", "BASE"]
                elif change == "pid":
                    changed[3]["args"][5] = "99"
                elif change == "extra_pid":
                    changed[3]["args"].insert(6, "99")
                elif change == "new_process":
                    changed[3]["args"][4] = "-PidNewProcess"
                elif change == "bare_stop":
                    changed[4]["args"].pop()
                elif change == "foreign_stop":
                    changed[4]["args"][2] = "NT Kernel Logger"
                elif change == "missing_stop":
                    changed.pop(4)
                else:
                    changed[3]["args"][19] = "0"
                write_rows(changed)
                with self.assertRaises(ValueError, msg=change):
                    verify_commands(folder, receipt)
            write_rows(rows)
            (folder / "xperf-help-start.stderr").write_text("changed native output", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "help streams differ"):
                verify_commands(folder, receipt)

    def test_duplicate_logger_and_json_fields_are_refused(self):
        with self.assertRaises(ValueError):
            logger_blocks("Logger Name : a\nEvents Lost : 0\nLogger Name : a\n")
        with self.assertRaises(ValueError):
            parse(b'{"pid":77,"pid":78}')
        with self.assertRaises(ValueError):
            parse(b'{"value":NaN}')


if __name__ == "__main__":
    unittest.main()
