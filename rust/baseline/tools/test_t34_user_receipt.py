"""Synthetic refusal controls only; none of these tests are native evidence."""
import copy
import io
from pathlib import Path
import struct
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock
import json

import t34_user_receipt as R
import t34_user_observer as O

NONCE = "1234567890abcdef" * 2
COMMIT = "a" * 40
IMAGE = (0x140000000, 0x140040000)


def data(reuse=False):
    ready = dict(schema="pianino.owned-user-fixture.v1", ready=True, pid=0x42,
        main_tid=0x30, owner_tids=[0x31, 0x32], created_filetime=1234567,
        image_base=IMAGE[0], user_baseline=2,
        apis={name: 0x7ffa00001000 + i * 0x100 for i, name in enumerate(sorted(set(R.APIS.values())))})
    rows, traces, live = [], [], {}
    for ordinal, (lane, operation, slot) in enumerate(R.PLAN, 1):
        before = len(live)
        handle = slot + 0x1000 if slot else 0
        if reuse and slot == 5: handle = 0x1001
        if operation.endswith("_create"):
            live[slot] = (lane, handle)
            result, valid, probe = handle, True, 1
            argument = 0x900000 if operation == "accelerator_create" else 0
        elif operation.endswith("_destroy"):
            _, handle = live.pop(slot)
            result, valid, probe = 1, False, (-1 if operation == "menu_destroy" else 0)
            argument = handle
        else:
            result, valid, probe, argument = 0, False, 0, 0
        entry = dict(pid=ready["pid"], tid=ready["owner_tids"][lane], rsp=0x800008,
            rip=ready["apis"][R.APIS[operation]], rcx=argument, rdx=1, r8=0,
            return_address=IMAGE[0] + 0x1000 + ordinal * 0x20)
        returned = dict(pid=entry["pid"], tid=entry["tid"], rsp=entry["rsp"] + 8,
                        rip=entry["return_address"], result=result)
        rows.append(dict(ordinal=ordinal, lane=lane, tid=entry["tid"], operation=operation,
            slot=slot, handle=handle, result=result, valid=valid, probe=probe,
            user_before=ready["user_baseline"] + before, user_after=ready["user_baseline"] + len(live),
            remaining=sum(owner == lane for owner, _ in live.values()), elapsed_ns=ordinal * 100))
        traces.append(dict(entry=entry, returned=returned))
    return ready, rows, traces


def entry_raw(ordinal, entry):
    api = R.APIS[R.PLAN[ordinal - 1][1]]
    fields = (entry[key] for key in ("pid", "tid", "rsp", "rip", "rcx", "rdx", "r8", "return_address"))
    return (f"0:001> {R.prefix(NONCE, 'ENTRY')} {ordinal} {api} " + " ".join(f"{x:x}" for x in fields)
            + f"\r\n{R.prefix(NONCE, 'ENTRY_DONE')} {ordinal}\r\n").encode()


def return_raw(ordinal, returned):
    api = R.APIS[R.PLAN[ordinal - 1][1]]
    fields = (returned[key] for key in ("pid", "tid", "rsp", "rip", "result"))
    return (f"0:001> {R.prefix(NONCE, 'RETURN')} {ordinal} {api} " + " ".join(f"{x:x}" for x in fields)
            + f"\r\n{R.prefix(NONCE, 'RETURN_DONE')} {ordinal}\r\n").encode()


def stack_raw(entry):
    return (f"{R.prefix(NONCE, 'STACK')}\r\n # Child-SP RetAddr Call Site\r\n"
        f"00 {entry['rsp']:x} {entry['return_address']:x} user32!CreateMenu\r\n"
        f"01 {entry['rsp'] + 0x50:x} {IMAGE[0] + 0x3000:x} t34_user_fixture+0x1000\r\n"
        f"02 {entry['rsp'] + 0x90:x} 00000000`00000000 ntdll!RtlUserThreadStart\r\n").encode()


class SyntheticArtifact:
    """Build an explicit fake protocol transcript to exercise the reader."""
    def __init__(self, root):
        self.root, self.ready, self.replies, self.traces = root, *data()
        self.stdout, self.wire = bytearray(), []
        self.report = dict(schema=R.SCHEMA, status="complete", qualified=True,
            execution_completed=True, cleanup_errors=[], job_closed=True, commit=COMMIT,
            nonce=NONCE, source_files=[], capture_kind="hardware-execution-breakpoints",
            debugger_exit_code=0, debugger=dict(installed_only=True), captures=[], calls=[],
            **dict.fromkeys(R.FALSE_FLAGS, False))
        image = bytearray(512); image[:2] = b"MZ"; struct.pack_into("<I", image, 60, 128)
        image[128:132] = b"PE\0\0"; struct.pack_into("<H", image, 132, 0x8664)
        struct.pack_into("<H", image, 152, 0x20b); struct.pack_into("<I", image, 208, IMAGE[1] - IMAGE[0])
        self.report["fixture_exe"] = self.write("t34_user_fixture.exe", bytes(image))
        self.report["process"] = dict(pid=self.ready["pid"], exit_code=0, debugger_detached=True,
            args=["C:\\owned\\t34_user_fixture.exe", "--owned-user-fixture-v1"],
            created_filetime=self.ready["created_filetime"], image_sha256=R.digest(image))
        done = dict(done=True, operations=len(R.PLAN), owners_joined=2,
                    user_before_join=self.ready["user_baseline"], user_after_join=0)
        self.report["fixture_transcript"] = self.write("fixture.jsonl",
            b"".join((json.dumps(row) + "\n").encode() for row in [self.ready, *self.replies, done]))
        attach = (f"start end module name\r\n{IMAGE[0]:x} {IMAGE[1]:x} t34_user_fixture (export symbols)\r\n"
                  f"{R.prefix(NONCE, 'ATTACHED')} {self.ready['pid']:x}\r\n").encode()
        self.capture("attach", [".expr /s masm", ".inline 0", "version", ".reload /f t34_user_fixture.exe", "lm m t34_user_fixture",
            f'.printf "{R.prefix(NONCE, "ATTACHED")} %x\\n", @$tpid'], attach, initial=True)
        for ordinal, ((_, operation, _), trace) in enumerate(zip(R.PLAN, self.traces), 1):
            api, entry, returned = R.APIS[operation], trace["entry"], trace["returned"]
            self.capture(f"arm-{ordinal}", [".expr /s masm", "bc *", O.entry_command(NONCE, ordinal, api), "bl"])
            self.wire.append("g\n")
            eraw = entry_raw(ordinal, entry); entry_span = self.append(eraw)
            efile = self.write(f"call-{ordinal:02d}-entry.raw", eraw)
            stack = self.capture(f"stack-{ordinal}", [".inline 0", ".echo " + R.prefix(NONCE, "STACK"), "knL 0x40"], stack_raw(entry))
            self.capture(f"return-{ordinal}", ["bc *", O.return_command(NONCE, ordinal, api, entry), "bl"])
            self.wire.append("g\n")
            rraw = return_raw(ordinal, returned); return_span = self.append(rraw)
            rfile = self.write(f"call-{ordinal:02d}-return.raw", rraw)
            self.capture(f"clear-{ordinal}", ["bc *", "bl"]); self.wire.append("g\n")
            self.report["calls"].append(dict(ordinal=ordinal, api=api, entry=efile,
                returned=rfile, stack=stack, entry_span=entry_span, return_span=return_span))
        self.capture("detach", ["bc *", "bl"]); self.wire.append("qd\n")
        self.report["supporting_files"] = [self.write("debugger-version.txt", b"Synthetic control; not a native debugger version\n"),
            self.write("cdb.stdout.raw", bytes(self.stdout)), self.write("cdb.commands.jsonl",
                b"".join((json.dumps(dict(at_ns=i, command=command)) + "\n").encode() for i, command in enumerate(self.wire, 1)))]
        self.save()

    def write(self, name, raw):
        (self.root / name).write_bytes(raw)
        return dict(file=name, bytes=len(raw), sha256=R.digest(raw))

    def append(self, raw):
        start = len(self.stdout); self.stdout.extend(raw); return [start, len(self.stdout)]

    def capture(self, label, body, detail=b"", initial=False):
        ordinal = len(self.report["captures"]) + 1
        command = "\n".join([f'.echo {R.prefix(NONCE, "BEGIN")} {ordinal}', *body,
                              f'.echo {R.prefix(NONCE, "END")} {ordinal}', ""])
        raw = (f"{R.prefix(NONCE, 'BEGIN')} {ordinal}\r\n".encode() + detail
               + f"{R.prefix(NONCE, 'END')} {ordinal}\r\n".encode())
        row = self.write(f"{ordinal:02d}-{label}.raw", raw)
        self.report["captures"].append(dict(ordinal=ordinal, label=label,
            command=self.write(f"{ordinal:02d}-{label}.cdb", command.encode()), reply=row, span=self.append(raw)))
        if not initial: self.wire.append(command)
        return row

    def save(self):
        (self.root / "check.json").write_text(json.dumps(self.report), encoding="utf-8")


class NativeFields(unittest.TestCase):
    def setUp(self):
        self.ready, self.rows, self.traces = data()
        self.entry, self.returned = self.traces[0].values()

    def parse(self, raw):
        return R.parse_entry(raw, NONCE, 1, "CreateMenu", self.ready["pid"],
                             self.ready["owner_tids"][0], self.ready["apis"]["CreateMenu"], IMAGE)

    def test_native_entry_and_return_bind(self):
        self.assertEqual(self.entry, self.parse(entry_raw(1, self.entry)))
        self.assertEqual(self.returned, R.parse_return(return_raw(1, self.returned), NONCE, 1, "CreateMenu", self.entry))
        self.assertEqual(len(R.parse_stack(stack_raw(self.entry), NONCE, self.entry)), 3)

    def test_wrong_pid_tid_export_or_caller_refused(self):
        for field, value in (("pid", 7), ("tid", 8), ("rip", 9), ("return_address", IMAGE[1]), ("rsp", 3)):
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.parse(entry_raw(1, {**self.entry, field: value}))

    def test_return_must_match_same_call_thread_and_stack(self):
        for field in ("pid", "tid", "rsp", "rip"):
            with self.subTest(field=field), self.assertRaises(ValueError):
                R.parse_return(return_raw(1, {**self.returned, field: self.returned[field] + 1}), NONCE, 1, "CreateMenu", self.entry)

    def test_missing_duplicate_partial_foreign_or_wrong_marker_refused(self):
        raw = entry_raw(1, self.entry)
        controls = [raw + raw, raw.rstrip(), raw.replace(NONCE.encode(), b"f" * 32),
            raw.replace(b"ENTRY 1 ", b"ENTRY 2 "), raw.replace(b"CreateMenu", b"DestroyMenu"),
            b"0:001> no event\r\n", raw + b"WARNING: Stack unwind information not available\r\n"]
        for altered in controls:
            with self.subTest(altered=altered[:80]), self.assertRaises(ValueError): self.parse(altered)

    def test_incomplete_or_wrong_stack_refused(self):
        raw = stack_raw(self.entry)
        controls = [raw.replace(b"00 800008", b"00 800010"), raw.replace(b"01 ", b"03 "),
            raw.replace(b"00000000`00000000", b"00000000`00001000"), raw.split(b"02 ")[0],
            raw.replace(b"800058", b"800008"), raw + b"Following frames may be wrong\n"]
        for altered in controls:
            with self.subTest(altered=altered[:80]), self.assertRaises(ValueError): R.parse_stack(altered, NONCE, self.entry)

    def test_two_distinct_retained_owner_threads_required(self):
        for threads in ([0x31, 0x31], [0x30, 0x32], [0x31], [True, 0x32]):
            with self.subTest(threads=threads), self.assertRaises(ValueError):
                R.fixture_ready({**self.ready, "owner_tids": threads}, self.ready["pid"])

    def test_hardware_breakpoint_escaping_is_exact(self):
        self.assertEqual(O.entry_command("0" * 32, 1, "CreateMenu"),
            'ba0 e1 user32!CreateMenu ".printf \\"PN_USER_' + "0" * 32 + '_ENTRY 1 CreateMenu %x %x %p %p %p %p %p %p\\\\n\\", @$tpid, @$tid, @rsp, @rip, @rcx, @rdx, @r8, poi(@rsp); .echo PN_USER_' + "0" * 32 + '_ENTRY_DONE 1"')
        self.assertIn(", @eax;", O.return_command(NONCE, 1, "DestroyMenu", self.entry))
        self.assertIn(", @rax;", O.return_command(NONCE, 1, "CreateMenu", self.entry))


class FramingAndCleanup(unittest.TestCase):
    def test_debugger_wire_uses_actual_performance_counter_with_coarse_monotonic_clock(self):
        # Actual Windows repair-2 run: 86 exact commands, but 75 adjacent
        # GetTickCount64-based timestamps were equal. Preserve measured QPC
        # values verbatim rather than fabricating an increasing sequence.
        with tempfile.TemporaryDirectory() as directory:
            controller = O.Debugger.__new__(O.Debugger)
            controller.output = Path(directory)
            controller.process = SimpleNamespace(poll=lambda: None, stdin=io.BytesIO())
            ticks = [123456789001, 123456789800]
            with mock.patch.object(O.time, "monotonic_ns", return_value=1662828000000), \
                    mock.patch.object(O.time, "perf_counter_ns", side_effect=ticks):
                controller.write(b"g\n"); controller.write(b"qd\n")
            rows = [json.loads(raw) for raw in (controller.output / "cdb.commands.jsonl").read_bytes().splitlines()]
            self.assertEqual(rows, [dict(at_ns=ticks[0], command="g\n"), dict(at_ns=ticks[1], command="qd\n")])
            self.assertEqual(controller.process.stdin.getvalue(), b"g\nqd\n")

    def test_checksum_warning_fragment_is_never_reassembled_as_register_evidence(self):
        # Actual first Windows failure: lazy symbol resolution inserted this
        # warning between the printed API name and its numeric arguments.
        ready, _, traces = data()
        raw = entry_raw(1, traces[0]["entry"]).replace(b"CreateMenu ",
            b"CreateMenu *** WARNING: Unable to verify checksum for fixture.exe\r\n")
        with self.assertRaises(ValueError):
            R.parse_entry(raw, NONCE, 1, "CreateMenu", ready["pid"], ready["owner_tids"][0],
                          ready["apis"]["CreateMenu"], IMAGE)

    def test_entry_and_return_need_their_own_complete_end_marker(self):
        ready, _, traces = data(); entry, returned = traces[0].values()
        for raw in (entry_raw(1, entry).split(R.prefix(NONCE, "ENTRY_DONE").encode())[0],
                    entry_raw(1, entry).replace(b"ENTRY_DONE 1", b"ENTRY_DONE 2")):
            with self.assertRaises(ValueError):
                R.parse_entry(raw, NONCE, 1, "CreateMenu", ready["pid"], ready["owner_tids"][0],
                              ready["apis"]["CreateMenu"], IMAGE)
        raw = return_raw(1, returned).split(R.prefix(NONCE, "RETURN_DONE").encode())[0]
        with self.assertRaises(ValueError): R.parse_return(raw, NONCE, 1, "CreateMenu", entry)

    def test_paused_debuggee_abort_ends_both_owners_before_waiting(self):
        calls = []
        class Process:
            def __init__(self, name): self.name, self.killed = name, False
            def poll(self): return 1 if self.killed else None
            def kill(self): calls.append("kill-" + self.name); self.killed = True
            def wait(self, timeout):
                if not (fixture.killed and debugger.killed): raise RuntimeError("paused debug event still owned")
                calls.append("wait-" + self.name); return 1
        fixture, debugger = Process("fixture"), Process("debugger")
        controller = O.Debugger.__new__(O.Debugger)
        controller.owned, controller.process, controller.thread = SimpleNamespace(process=fixture), debugger, None
        controller.abort()
        self.assertEqual(calls, ["kill-fixture", "kill-debugger", "wait-fixture", "wait-debugger"])


class Lifetimes(unittest.TestCase):
    def test_accelerator_input_requires_the_actual_aligned_native_buffer(self):
        ready, rows, traces = data()
        traces[2]["entry"]["rcx"] += 2
        with self.assertRaisesRegex(ValueError, "aligned accelerator"):
            R.lifecycle(ready, rows, traces)

    def test_both_native_object_kinds_destroy_exactly_once(self):
        ready, rows, traces = data()
        generations = R.lifecycle(ready, rows, traces)
        self.assertEqual(len(generations), 5)
        self.assertEqual([(row["create"], row["destroy"]) for row in generations], [(1, 7), (2, 5), (3, 6), (4, 8), (9, 10)])

    def test_numeric_reuse_is_a_new_generation_not_a_claim(self):
        ready, rows, traces = data(reuse=True)
        generations = R.lifecycle(ready, rows, traces)
        self.assertEqual(generations[0]["handle"], generations[-1]["handle"])
        self.assertEqual([row["reused_value"] for row in generations], [False] * 4 + [True])
        self.assertIn("numeric_reuse_qualified", R.FALSE_FLAGS)

    def test_fixture_probe_user_balance_owner_and_order_fail_closed(self):
        cases = [(0, "valid", False), (0, "probe", 0), (4, "valid", True), (4, "probe", 1),
                 (2, "user_after", 99), (0, "user_before", 99), (5, "remaining", 99),
                 (4, "tid", 0x31), (4, "lane", 0), (4, "slot", 1), (1, "elapsed_ns", 100)]
        for index, field, value in cases:
            ready, rows, traces = data(); rows[index][field] = value
            with self.subTest(index=index, field=field), self.assertRaises(ValueError): R.lifecycle(ready, rows, traces)

    def test_native_return_must_equal_real_object_probe(self):
        ready, rows, traces = data(); traces[0]["returned"]["result"] += 1
        with self.assertRaises(ValueError): R.lifecycle(ready, rows, traces)

    def test_destroy_argument_and_success_are_observed(self):
        for field, value in (("rcx", 0), ("rcx", 0x1001)):
            ready, rows, traces = data(); traces[4]["entry"][field] = value
            with self.assertRaises(ValueError): R.lifecycle(ready, rows, traces)
        ready, rows, traces = data(); traces[4]["returned"]["result"] = rows[4]["result"] = 0
        with self.assertRaises(ValueError): R.lifecycle(ready, rows, traces)

    def test_invalid_native_destroy_cannot_be_reported_as_success(self):
        for index in (10, 11):
            ready, rows, traces = data(); traces[index]["returned"]["result"] = rows[index]["result"] = 1
            with self.assertRaises(ValueError): R.lifecycle(ready, rows, traces)

    def test_live_handle_alias_is_refused(self):
        ready, rows, traces = data(); rows[1]["handle"] = rows[1]["result"] = rows[0]["handle"]
        traces[1]["returned"]["result"] = rows[1]["handle"]
        with self.assertRaises(ValueError): R.lifecycle(ready, rows, traces)

    def test_missing_destruction_is_not_balance(self):
        ready, rows, traces = data()
        with self.assertRaises(ValueError): R.lifecycle(ready, rows[:-1], traces[:-1])


class Evidence(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(); self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.artifact = SyntheticArtifact(self.root)
        binding = mock.patch.object(R, "source_binding", return_value=[])
        binding.start(); self.addCleanup(binding.stop)

    def verify(self):
        self.artifact.save()
        return R.verify(self.root, COMMIT)

    def test_complete_synthetic_protocol_is_readable_not_native_proof(self):
        result = self.verify()
        self.assertEqual((result["native_calls"], result["balanced_objects"]), (12, 5))
        self.assertTrue(all(result[flag] is False for flag in R.FALSE_FLAGS))

    def test_overstated_scope_or_failed_cleanup_refused(self):
        for flag in (*R.FALSE_FLAGS, "cleanup_errors", "job_closed"):
            with self.subTest(flag=flag):
                before = copy.deepcopy(self.artifact.report[flag])
                self.artifact.report[flag] = ["lost owner"] if flag == "cleanup_errors" else flag != "job_closed"
                with self.assertRaises(ValueError): self.verify()
                self.artifact.report[flag] = before

    def test_missing_call_capture_or_support_refused(self):
        for field in ("calls", "captures", "supporting_files"):
            with self.subTest(field=field):
                value = self.artifact.report[field].pop()
                with self.assertRaises(ValueError): self.verify()
                self.artifact.report[field].append(value)

    def test_unobserved_process_exit_or_birth_refused(self):
        for field, value in (("exit_code", 97), ("debugger_detached", False), ("created_filetime", 1), ("pid", 99)):
            with self.subTest(field=field):
                before = self.artifact.report["process"][field]
                self.artifact.report["process"][field] = value
                with self.assertRaises(ValueError): self.verify()
                self.artifact.report["process"][field] = before

    def test_hardware_capture_flag_does_not_hide_software_command(self):
        row = self.artifact.report["captures"][1]
        raw = (self.root / row["command"]["file"]).read_bytes().replace(b"ba0 e1 ", b"bp0 ")
        row["command"] = self.artifact.write(row["command"]["file"], raw)
        with self.assertRaisesRegex(ValueError, "command changed authority"): self.verify()

    def test_unknown_actual_debugger_input_refused(self):
        row = self.artifact.report["supporting_files"][-1]
        raw = (self.root / row["file"]).read_bytes() + b'{"at_ns":99999,"command":".call anything\\n"}\n'
        self.artifact.report["supporting_files"][-1] = self.artifact.write(row["file"], raw)
        with self.assertRaisesRegex(ValueError, "extra debugger input"): self.verify()

    def test_equal_or_decreasing_wire_timestamps_remain_refused(self):
        row = self.artifact.report["supporting_files"][-1]
        original = (self.root / row["file"]).read_bytes()
        for tick in (1, 0):
            with self.subTest(second_timestamp=tick):
                rows = [json.loads(raw) for raw in original.splitlines()]
                rows[1]["at_ns"] = tick
                raw = b"".join((json.dumps(value) + "\n").encode() for value in rows)
                self.artifact.report["supporting_files"][-1] = self.artifact.write(row["file"], raw)
                with self.assertRaisesRegex(ValueError, "actual debugger input differs"): self.verify()

    def test_return_from_another_output_position_refused(self):
        self.artifact.report["calls"][0]["return_span"] = self.artifact.report["calls"][0]["entry_span"]
        with self.assertRaisesRegex(ValueError, "missing/reordered"): self.verify()

    def test_stack_must_be_same_command_phase(self):
        self.artifact.report["calls"][0]["stack"] = self.artifact.report["calls"][1]["stack"]
        with self.assertRaises(ValueError): self.verify()

    def test_raw_file_tampering_missing_file_and_path_escape_refused(self):
        row = self.artifact.report["calls"][0]["entry"]
        path = self.root / row["file"]; raw = path.read_bytes(); path.write_bytes(raw + b"altered")
        with self.assertRaisesRegex(ValueError, "file changed"): self.verify()
        path.unlink()
        with self.assertRaisesRegex(ValueError, "missing/bounded file"): self.verify()
        path.write_bytes(raw); row["file"] = "../escape.raw"
        with self.assertRaisesRegex(ValueError, "file scope"): self.verify()

    def test_json_duplicate_keys_and_nonfinite_values_refused(self):
        for raw in (b'{"x":1,"x":2}', b'{"x":NaN}', b'{"x":Infinity}'):
            with self.assertRaises(ValueError): R.json_value(raw)

    def test_wrong_architecture_and_non_pe_image_refused(self):
        raw = bytearray((self.root / "t34_user_fixture.exe").read_bytes())
        struct.pack_into("<H", raw, 132, 0x14c)
        with self.assertRaises(ValueError): R.image_size(raw)
        with self.assertRaises(ValueError): R.image_size(b"not an executable")


if __name__ == "__main__":
    unittest.main()
