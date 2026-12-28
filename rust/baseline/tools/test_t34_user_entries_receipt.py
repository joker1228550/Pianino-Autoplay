"""Synthetic continuous-entry refusal controls; never native qualification."""
import copy
import json
from pathlib import Path
import struct
import tempfile
import unittest
from unittest import mock

import t34_user_entries_receipt as R
import t34_user_entries_window as O
from test_t34_user_receipt import COMMIT, IMAGE, NONCE, data, entry_raw, stack_raw


class Artifact:
    def __init__(self, root):
        self.root, self.ready, self.replies, self.traces = root, *data()
        self.stdout, self.wire = bytearray(), []
        self.report = dict(schema=R.SCHEMA, commit=COMMIT, nonce=NONCE, status="complete",
            entry_control_qualified=True, execution_completed=True, cleanup_errors=[], job_closed=True,
            captures=[], calls=[], source_files=[], debugger_exit_code=0,
            capture_kind="continuous-hardware-api-entries", debugger=dict(installed_only=True),
            **dict.fromkeys(R.FALSE_FLAGS, False))
        image = bytearray(512); image[:2] = b"MZ"; struct.pack_into("<I", image, 60, 128)
        image[128:132] = b"PE\0\0"; struct.pack_into("<H", image, 132, 0x8664)
        struct.pack_into("<H", image, 152, 0x20b); struct.pack_into("<I", image, 208, IMAGE[1] - IMAGE[0])
        self.report["fixture_exe"] = self.write("t34_user_fixture.exe", bytes(image))
        self.report["process"] = dict(pid=self.ready["pid"], exit_code=0, debugger_detached=True,
            created_filetime=self.ready["created_filetime"], image_sha256=R.digest(image),
            args=["C:\\owned\\t34_user_fixture.exe", "--owned-user-fixture-v1"])
        done = dict(done=True, operations=12, owners_joined=2, user_before_join=self.ready["user_baseline"], user_after_join=0)
        self.report["fixture_transcript"] = self.write("fixture.jsonl",
            b"".join((json.dumps(row) + "\n").encode() for row in [self.ready, *self.replies, done]))
        attach = (f"{IMAGE[0]:x} {IMAGE[1]:x} t34_user_fixture (export symbols)\r\n"
                  f"{R.prefix(NONCE, 'ATTACHED')} {self.ready['pid']:x}\r\n").encode()
        self.capture("attach", R.expected_commands(NONCE)[0][1], attach, initial=True)
        armed = "".join(f"{slot} e {self.ready['apis'][api]:x} e 1 0001 (0001)  0:**** USER32!{api}\r\n"
                        for slot, api in enumerate(R.API_ORDER)).encode()
        self.capture("continuous-arm", O.entry_commands(NONCE), armed)
        self.wire.append("g\n")
        for ordinal, ((_, operation, _), trace) in enumerate(zip(R.PLAN, self.traces), 1):
            raw = entry_raw(ordinal, trace["entry"]).splitlines(keepends=True)[0] + stack_raw(trace["entry"])
            raw += f"{R.prefix(NONCE, 'ENTRY_DONE')} {ordinal}\r\n".encode()
            record = self.write(f"call-{ordinal:02d}-entry.raw", raw)
            self.report["calls"].append(dict(ordinal=ordinal, api=R.APIS[operation], entry=record, span=self.append(raw)))
        self.capture("detach", ["bc *", "bl"]); self.wire.append("qd\n")
        self.report["supporting_files"] = [self.write("debugger-version.txt", b"Synthetic CDB control\n"),
            self.write("cdb.stdout.raw", bytes(self.stdout)), self.write("cdb.commands.jsonl",
                b"".join((json.dumps(dict(at_ns=i, command=command)) + "\n").encode() for i, command in enumerate(self.wire, 1)))]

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
        self.report["captures"].append(dict(ordinal=ordinal, label=label,
            command=self.write(f"{ordinal:02d}-{label}.cdb", command.encode()),
            reply=self.write(f"{ordinal:02d}-{label}.raw", raw), span=self.append(raw)))
        if not initial: self.wire.append(command)


class Refusals(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(); self.addCleanup(temp.cleanup)
        self.root = Path(temp.name); self.artifact = Artifact(self.root)
        patch = mock.patch.object(R, "source_binding", return_value=[])
        patch.start(); self.addCleanup(patch.stop)

    def verify(self):
        (self.root / "check.json").write_text(json.dumps(self.artifact.report))
        return R.verify(self.root, COMMIT)

    def mutate(self, container, field, mutate):
        row = container[field]
        container[field] = self.artifact.write(row["file"], mutate((self.root / row["file"]).read_bytes()))

    def test_complete_synthetic_entry_control_has_no_return_or_studio_authority(self):
        result = self.verify()
        self.assertEqual(result["observed_api_entries"], 12)
        self.assertEqual(result["continuously_armed_apis"], list(R.API_ORDER))
        self.assertTrue(result["continuous_entry_control_qualified"])
        self.assertTrue(all(result[flag] is False for flag in R.FALSE_FLAGS))

    def test_capture_scope_cannot_be_promoted(self):
        for flag in R.FALSE_FLAGS:
            with self.subTest(flag=flag):
                self.artifact.report[flag] = True
                with self.assertRaisesRegex(ValueError, "incomplete/overstated"): self.verify()
                self.artifact.report[flag] = False

    def test_four_slots_must_stay_armed_with_automatic_resume(self):
        row = self.artifact.report["captures"][1]
        original = (self.root / row["command"]["file"]).read_bytes()
        for before, after in ((b"ba0 e1", b"bp0"), (b"ba3 e1", b"ba0 e1"), (b"; gc", b"; bc *; gc"),
                              (b"; gc", b"; g"), (b"r @$t0 = 0", b"r @$t0 = 1")):
            with self.subTest(after=after):
                row["command"] = self.artifact.write(row["command"]["file"], original.replace(before, after))
                with self.assertRaisesRegex(ValueError, "changed authority"): self.verify()

    def test_actual_bl_requires_four_enabled_hardware_slots_at_the_actual_exports(self):
        row = self.artifact.report["captures"][1]
        original = (self.root / row["reply"]["file"]).read_bytes()
        address = f'{self.artifact.ready["apis"][R.API_ORDER[0]]:x}'.encode()
        for raw in (original.replace(b"0 e ", b"0 d "), original.replace(b" e 1 0001", b"  0001"),
                    original.replace(address, b"123456"), original.replace(b"3 e ", b"4 e ")):
            row["reply"] = self.artifact.write(row["reply"]["file"], raw)
            with self.assertRaises(ValueError): self.verify()

    def test_no_extra_commands_or_rearming_between_calls(self):
        self.artifact.report["captures"].insert(2, copy.deepcopy(self.artifact.report["captures"][1]))
        with self.assertRaisesRegex(ValueError, "rearmed or interrupted"): self.verify()

    def test_wire_cannot_hide_an_external_debugger_command(self):
        files = self.artifact.report["supporting_files"]
        self.mutate(files, 2, lambda raw: raw + b'{"at_ns":999,"command":"bc *\\n"}\n')
        with self.assertRaisesRegex(ValueError, "extra debugger input"): self.verify()

    def test_equal_wire_times_remain_refused(self):
        files = self.artifact.report["supporting_files"]
        self.mutate(files, 2, lambda raw: raw.replace(b'"at_ns": 2', b'"at_ns": 1'))
        with self.assertRaisesRegex(ValueError, "input/order differs"): self.verify()

    def test_no_call_or_owner_is_inferred_from_a_missing_entry(self):
        self.artifact.report["calls"].pop()
        with self.assertRaisesRegex(ValueError, "entries missing"): self.verify()

    def test_entry_from_another_thread_cannot_expand_qualification(self):
        call = self.artifact.report["calls"][0]
        self.mutate(call, "entry", lambda raw: raw.replace(b"CreateMenu 42 31 ", b"CreateMenu 42 99 "))
        with self.assertRaisesRegex(ValueError, "owner/API address"): self.verify()

    def test_counter_and_complete_stack_are_required(self):
        call = self.artifact.report["calls"][0]
        original = (self.root / call["entry"]["file"]).read_bytes()
        for raw in (original.replace(b"ENTRY 1 ", b"ENTRY 2 "), original.replace(b"ENTRY_DONE 1", b"ENTRY_DONE 2"),
                    original.replace(b"ntdll!RtlUserThreadStart", b"warning: stack unwind failed")):
            call["entry"] = self.artifact.write(call["entry"]["file"], raw)
            with self.assertRaises(ValueError): self.verify()

    def test_unrecorded_automatic_entry_in_complete_stdout_is_refused(self):
        files = self.artifact.report["supporting_files"]
        extra = f"{R.prefix(NONCE, 'ENTRY')} 13 CreateMenu 42 31\r\n".encode()
        self.mutate(files, 1, lambda raw: raw + extra)
        with self.assertRaisesRegex(ValueError, "additional automatic"): self.verify()

    def test_selected_entry_must_remain_in_its_original_stdout_position(self):
        self.artifact.report["calls"][0]["span"] = self.artifact.report["calls"][1]["span"]
        with self.assertRaisesRegex(ValueError, "missing/reordered"): self.verify()

    def test_fixture_object_probes_do_not_hide_wrong_destroy_arguments(self):
        call = self.artifact.report["calls"][4]
        handle = f'{self.artifact.replies[4]["handle"]:x}'.encode()
        self.mutate(call, "entry", lambda raw: raw.replace(b" " + handle + b" ", b" 9999 "))
        with self.assertRaisesRegex(ValueError, "actual destroy entry"): self.verify()

    def test_fixture_balance_and_joins_are_required_without_return_claims(self):
        report = self.artifact.report
        original = (self.root / report["fixture_transcript"]["file"]).read_bytes()
        for old, new in ((b'"owners_joined": 2', b'"owners_joined": 1'),
                         (b'"user_after": 3', b'"user_after": 7')):
            report["fixture_transcript"] = self.artifact.write("fixture.jsonl", original.replace(old, new))
            with self.assertRaises(ValueError): self.verify()

    def test_cleanup_and_retained_process_identity_are_required(self):
        process = self.artifact.report["process"]
        for field, bad in (("debugger_detached", False), ("exit_code", 97), ("created_filetime", 999)):
            previous = process[field]; process[field] = bad
            with self.assertRaises(ValueError): self.verify()
            process[field] = previous
        self.artifact.report["cleanup_errors"] = ["owner did not exit"]
        with self.assertRaises(ValueError): self.verify()

    def test_missing_and_modified_raw_evidence_are_refused(self):
        path = self.root / self.artifact.report["calls"][0]["entry"]["file"]
        path.write_bytes(path.read_bytes() + b"changed")
        with self.assertRaisesRegex(ValueError, "file changed"): self.verify()
        path.unlink()
        with self.assertRaisesRegex(ValueError, "missing/bounded"): self.verify()


if __name__ == "__main__":
    unittest.main()
