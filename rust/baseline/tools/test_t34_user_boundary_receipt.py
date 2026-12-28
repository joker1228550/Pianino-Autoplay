"""Synthetic boundary-reader controls; no native or strict-resource acceptance."""
import copy
import json
from pathlib import Path
import struct
import tempfile
import unittest
from unittest import mock

import t34_user_boundary_receipt as R
import t34_user_boundary_inputs as I
from test_t34_user_receipt import COMMIT, IMAGE, NONCE

PID, MAIN, WORKER = 0x42, 0x30, 0x31
USER, COM, NTDLL = 0x700000000, 0x710000000, 0x720000000
APIS = {api: USER + 0x1000 + i * 0x100 for i, api in enumerate(R.API_ORDER)}


def inventory(after=False):
    raw = ("start             end                 module name\r\n"
        f"{IMAGE[0]:x} {IMAGE[1]:x} pianino_neon (deferred)\r\n"
        f"{USER:x} {USER + 0x100000:x} USER32 (export symbols)\r\n"
        f"{COM:x} {COM + 0x100000:x} combase (deferred)\r\n"
        f"{NTDLL:x} {NTDLL + 0x100000:x} ntdll (export symbols)\r\n"
        f". 0 Id: {PID:x}.{MAIN:x} Suspend: 1 Teb: 00000000`10000000 Unfrozen\r\n"
        f"  1 Id: {PID:x}.{WORKER:x} Suspend: 1 Teb: 00000000`10010000 Unfrozen\r\n")
    if after: raw += f"# 2 Id: {PID:x}.32 Suspend: 1 Teb: 00000000`10020000 Unfrozen\r\n"
    return raw.encode()


def entry(tid=WORKER, caller=COM + 0x1000):
    sp = 0x800008
    return (f"{R.prefix(NONCE, 'ENTRY')} 1 CreateMenu {PID:x} {tid:x} {sp:x} {APIS['CreateMenu']:x} 0 0 0 {caller:x}\r\n"
        f"{R.prefix(NONCE, 'STACK')}\r\n # Child-SP RetAddr Call Site\r\n"
        f"00 {sp:x} {caller:x} USER32!CreateMenu\r\n"
        f"01 {sp + 0x50:x} {IMAGE[0] + 0x1000:x} combase!DisplayOnlyNearestName\r\n"
        f"02 {sp + 0x90:x} 00000000`00000000 ntdll!RtlUserThreadStart\r\n"
        f"{R.prefix(NONCE, 'ENTRY_DONE')} 1\r\n").encode()


def resource(n=0):
    return dict(private_bytes=100000+n, working_set_bytes=90000+n, handles=264+n,
                gdi=5, user_objects=14+n, cpu_100ns=100+n)


def detailed(n=0):
    return dict(resource(n), providers=dict(created=10, dropped=8, disconnected=8, disconnect_failed=0,
        registry=2, retired=0, last_error=0), handle_types=dict(status="unavailable"))


class Artifact:
    def __init__(self, base, calls=()):
        self.folder = base / "proof/window/diagnostic-export"; self.folder.mkdir(parents=True)
        self.root = self.folder / "user-entry-window"; self.root.mkdir()
        self.exe = base / "proof/bin/pianino-neon.exe"; self.exe.parent.mkdir()
        pe = bytearray(512); pe[:2] = b"MZ"; struct.pack_into("<I", pe, 60, 128)
        pe[128:132] = b"PE\0\0"; struct.pack_into("<H", pe, 132, 0x8664)
        struct.pack_into("<H", pe, 152, 0x20b); struct.pack_into("<I", pe, 208, IMAGE[1] - IMAGE[0])
        self.exe.write_bytes(pe)
        self.origin = dict(product_commit="b" * 40, artifact_id=123, workflow_run=456,
            binaries={"pianino-neon.exe":dict(bytes=len(pe), sha256=R.digest(pe))},
            source_files=916, m0_binary_identity=False, delivered_portable_identity=False)
        self.report = dict(schema=R.SCHEMA, commit=COMMIT, nonce=NONCE, capture_completed=True,
            studio_executed=True, cleanup_errors=[], job_closed=True, source_files=[],
            captures=[], samples=[], supporting_files=[], debugger_exit_code=0,
            debugger=dict(installed_only=True), capture_kind="continuous-hardware-api-entries",
            binary_origin=self.origin, **dict.fromkeys(R.FALSE_FLAGS, False))
        self.report["process"] = dict(pid=PID, hwnd=1234, main_tid=MAIN, created_filetime=9876,
            created_filetime_after_capture=9876, image_sha256=R.digest(pe), exit_code=0, debugger_detached=True)
        self.cycles = dict(process=dict(pid=PID, hwnd=1234), exe_sha256=R.digest(pe),
            cycles=[detailed(i) for i in range(50)], client_transition={
                "before_exit":detailed(1), "after_exit":detailed(2), "after_new_client":detailed(3)})
        for (phase, index), at in zip(R.PHASES, (1, 50, 60, 70)):
            sample = self.cycles["cycles"][25] if phase == "cycle" else self.cycles["client_transition"][phase]
            self.report["samples"].append(dict(phase=phase, index=index, pid=PID, at_ns=at,
                strict_sample=copy.deepcopy(sample), direct_sample=resource()))
        for name, at in (("armed_resource_baseline", 30), ("detached_resources", 100)):
            self.report[name] = dict(pid=PID, created_filetime=9876, at_ns=at, resources=resource())
        self.stdout, self.wire = bytearray(), []
        bodies = R.commands(NONCE)
        exports = "".join(f"{APIS[api]:x} USER32!{api}\r\n" for api in R.API_ORDER).encode()
        attach = inventory() + exports + f"{R.prefix(NONCE, 'ATTACHED')} {PID:x}\r\n".encode()
        self.capture(*bodies[0], attach, initial=True)
        slots = "".join(f"{i} e {APIS[api]:x} e 1 0001 (0001) 0:**** USER32!{api}\r\n"
                        for i, api in enumerate(R.API_ORDER)).encode()
        self.capture(*bodies[1], slots)
        self.wire.append(dict(at_ns=20, command="g\n"))
        for raw in calls: self.stdout.extend(raw)
        detach = f"{R.counter_prefix(NONCE)} {len(calls)}\r\n".encode() + inventory(after=True)
        self.capture(*bodies[2], detach)
        self.wire.append(dict(at_ns=90, command="qd\n"))
        self.report["supporting_files"] = [self.write("debugger-version.txt", b"Synthetic debugger; no native claim\n"),
            self.write("cdb.stdout.raw", bytes(self.stdout)), self.write("cdb.commands.jsonl",
                b"".join((json.dumps(row) + "\n").encode() for row in self.wire))]

    def write(self, name, raw):
        (self.root / name).write_bytes(raw)
        return dict(file=name, bytes=len(raw), sha256=R.digest(raw))

    def capture(self, label, body, detail, initial=False):
        ordinal = len(self.report["captures"]) + 1
        command = "\n".join([f'.echo {R.prefix(NONCE, "BEGIN")} {ordinal}', *body,
                              f'.echo {R.prefix(NONCE, "END")} {ordinal}', ""])
        raw = f"{R.prefix(NONCE, 'BEGIN')} {ordinal}\r\n".encode() + detail + f"{R.prefix(NONCE, 'END')} {ordinal}\r\n".encode()
        start = len(self.stdout); self.stdout.extend(raw)
        self.report["captures"].append(dict(ordinal=ordinal, label=label,
            command=self.write(f"{ordinal:02d}-{label}.cdb", command.encode()),
            reply=self.write(f"{ordinal:02d}-{label}.raw", raw), span=[start, len(self.stdout)]))
        if not initial: self.wire.append(dict(at_ns=10 if ordinal == 2 else 80, command=command))

    def save(self):
        (self.root / "check.json").write_text(json.dumps(self.report))
        (self.folder / "cycles.json").write_text(json.dumps(self.cycles))


class BoundaryRefusals(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(); self.addCleanup(temp.cleanup)
        self.artifact = Artifact(Path(temp.name))
        for target, value in (("source_binding", []), ("verify_origin", self.artifact.origin),
                              ("verify_cycles", dict(strict_screen_passed=False, passed=False, cycles=50))):
            patch = mock.patch.object(R, target, return_value=value); patch.start(); self.addCleanup(patch.stop)

    def verify(self):
        self.artifact.save()
        return R.verify(self.artifact.folder, COMMIT, self.artifact.exe)

    def mutate(self, container, field, mutate):
        row = container[field]
        container[field] = self.artifact.write(row["file"], mutate((self.artifact.root / row["file"]).read_bytes()))

    def test_zero_entries_keeps_strict_failure_and_incomplete_thread_coverage_explicit(self):
        result = self.verify()
        self.assertEqual(result["observed_api_entry_count"], 0)
        self.assertFalse(result["strict_screen_passed"])
        self.assertEqual(result["thread_ids_added"], [0x32])
        self.assertTrue(all(result[flag] is False for flag in R.FALSE_FLAGS))

    def test_nonempty_complete_stream_keeps_exact_registers_and_limited_module_candidate(self):
        self.artifact = Artifact(self.artifact.folder.parents[2] / "nonempty", calls=[entry()])
        result = self.verify()
        self.assertEqual(result["observed_api_entry_count"], 1)
        self.assertEqual(result["entry_events"][0]["registers"]["return_address"], COM + 0x1000)
        self.assertIn("lifetime at entry not proven", result["entry_events"][0]["caller"]["basis"])
        self.assertFalse(result["module_lifetime_at_entry_proven"])

    def test_no_return_or_other_binary_scope_can_be_promoted(self):
        for flag in R.FALSE_FLAGS:
            self.artifact.report[flag] = True
            with self.subTest(flag=flag), self.assertRaises(ValueError): self.verify()
            self.artifact.report[flag] = False

    def test_continuous_commands_cannot_disarm_or_inject_between_calls(self):
        row = self.artifact.report["captures"][1]
        self.mutate(row, "command", lambda raw: raw.replace(b"; gc", b"; bc *; gc"))
        with self.assertRaisesRegex(ValueError, "changed authority"): self.verify()

    def test_actual_hardware_slots_must_match_export_queries(self):
        row = self.artifact.report["captures"][1]
        self.mutate(row, "reply", lambda raw: raw.replace(f"{APIS['CreateMenu']:x}".encode(), b"111111"))
        with self.assertRaisesRegex(ValueError, "breakpoint slot/address/type"): self.verify()

    def test_actual_final_counter_cannot_hide_missing_stream_entries(self):
        row = self.artifact.report["captures"][2]
        self.mutate(row, "reply", lambda raw: raw.replace(b"_COUNT 0", b"_COUNT 1"))
        with self.assertRaisesRegex(ValueError, "entry count differs"): self.verify()

    def test_wire_cannot_add_commands_or_equal_timestamps(self):
        files = self.artifact.report["supporting_files"]
        row = files[2]; original = (self.artifact.root / row["file"]).read_bytes()
        files[2] = self.artifact.write(row["file"], original.replace(b'"at_ns": 20', b'"at_ns": 10'))
        with self.assertRaisesRegex(ValueError, "input/time order"): self.verify()
        files[2] = self.artifact.write(row["file"], original + b'{"at_ns":999,"command":"g\\n"}\n')
        with self.assertRaisesRegex(ValueError, "extra debugger input"): self.verify()

    def test_capture_must_enclose_all_four_resource_phases(self):
        self.artifact.report["armed_resource_baseline"]["at_ns"] = 55
        with self.assertRaisesRegex(ValueError, "does not enclose"): self.verify()

    def test_resource_samples_must_be_the_actual_cycle_records(self):
        self.artifact.report["samples"][1]["strict_sample"]["user_objects"] += 1
        with self.assertRaisesRegex(ValueError, "actual strict-cycle"): self.verify()

    def test_direct_samples_keep_the_same_process_birth(self):
        self.artifact.report["detached_resources"]["created_filetime"] += 1
        with self.assertRaisesRegex(ValueError, "resource point identity"): self.verify()

    def test_missing_or_reordered_resource_phases_refused(self):
        self.artifact.report["samples"][1:3] = list(reversed(self.artifact.report["samples"][1:3]))
        with self.assertRaisesRegex(ValueError, "phase/process/order"): self.verify()

    def test_owned_window_thread_and_process_must_match_inventories(self):
        self.artifact.report["process"]["main_tid"] = 0x999
        with self.assertRaisesRegex(ValueError, "main-window thread absent"): self.verify()

    def test_loaded_executable_range_must_match_retained_pe(self):
        row = self.artifact.report["captures"][2]
        self.mutate(row, "reply", lambda raw: raw.replace(f"{IMAGE[1]:x}".encode(), f"{IMAGE[1] + 0x1000:x}".encode()))
        with self.assertRaisesRegex(ValueError, "loaded Studio PE range"): self.verify()

    def test_same_address_reused_for_different_module_refused(self):
        row = self.artifact.report["captures"][2]
        self.mutate(row, "reply", lambda raw: raw.replace(b"combase (deferred)", b"unknown (deferred)"))
        with self.assertRaisesRegex(ValueError, "ambiguous module lifetime"): self.verify()

    def test_cleanup_failure_and_forced_process_exit_refused(self):
        self.artifact.report["process"]["exit_code"] = 97
        with self.assertRaisesRegex(ValueError, "normal exit differs"): self.verify()
        self.artifact.report["process"]["exit_code"] = 0
        self.artifact.report["cleanup_errors"] = ["debug event owner did not drain"]
        with self.assertRaisesRegex(ValueError, "incomplete/overstated"): self.verify()

    def test_debugger_frames_cannot_move_in_complete_stdout(self):
        self.artifact.report["captures"][2]["span"] = self.artifact.report["captures"][1]["span"]
        with self.assertRaisesRegex(ValueError, "capture gap/overlap"): self.verify()


class NativeBlockRefusals(unittest.TestCase):
    def test_system_caller_uses_retained_module_range_not_fixture_exe_or_symbol_name(self):
        rows = R.modules(inventory())
        result = R.parse_studio_entry(entry(), NONCE, 1, PID, {WORKER}, APIS, rows)
        self.assertEqual((result["caller"]["module"], result["caller"]["offset"]), ("combase", 0x1000))
        self.assertIn("lifetime at entry not proven", result["caller"]["basis"])
        self.assertEqual(result["stack_symbols"], "display only; no function attribution")

    def test_unretained_thread_or_caller_address_refused(self):
        for raw in (entry(tid=999), entry(caller=0xdead)):
            with self.assertRaises(ValueError):
                R.parse_studio_entry(raw, NONCE, 1, PID, {WORKER}, APIS, R.modules(inventory()))

    def test_unknown_stack_frame_cannot_be_skipped(self):
        raw = entry().replace(f"{IMAGE[0] + 0x1000:x}".encode(), b"dead")
        with self.assertRaisesRegex(ValueError, "outside retained loaded modules"):
            R.parse_studio_entry(raw, NONCE, 1, PID, {WORKER}, APIS, R.modules(inventory()))

    def test_entry_counter_and_complete_physical_lines_cannot_be_reconstructed(self):
        raw = entry()
        cases = (raw.replace(b"ENTRY 1 ", b"ENTRY 2 "), raw.replace(b"ENTRY_DONE 1", b"ENTRY_DONE 2"),
                 raw.rsplit(b"ENTRY_DONE", 1)[0], raw[:-2])
        for broken in cases:
            with self.subTest(raw=broken[-80:]), self.assertRaises(ValueError): R.entry_blocks(broken, NONCE)

    def test_entire_original_entry_span_and_only_that_span_is_returned(self):
        raw = b"preamble\r\n" + entry() + b"0:001> "
        blocks = R.entry_blocks(raw, NONCE)
        self.assertEqual(len(blocks), 1)
        value, (start, end) = blocks[0]
        self.assertEqual(value, raw[start:end]); self.assertEqual(value, entry())

    def test_loaded_inventory_cannot_include_unloaded_or_overlapping_modules(self):
        for raw in (inventory() + b"Unloaded modules:\r\n", inventory() + f"{USER:x} {USER + 500:x} alias\r\n".encode()):
            with self.assertRaises(ValueError): R.modules(raw)

    def test_documented_thread_formats_preserve_pid_tid_and_refuse_frozen_threads(self):
        old = f"# 0 id: {PID:x}.{WORKER:x} Suspend: 0 Teb 7ffde000 Unfrozen\r\n".encode()
        self.assertEqual(R.threads(old, PID), [WORKER])
        for raw in (old.replace(b"Unfrozen", b"Frozen"), old.replace(b"42.", b"99.")):
            with self.assertRaises(ValueError): R.threads(raw, PID)


class ModuleTableRefusals(unittest.TestCase):
    def test_actual_retained_cdb_tables_exclude_startup_disassembly(self):
        root = R.ROOT / ("rust/progress/studio-3187-20261228-c29-user-boundary/"
            "native-52315994154/artifact/proof/window/diagnostic-export/user-entry-window")
        attach = (root / "01-attach.raw").read_bytes()
        detach = (root / "03-detach.raw").read_bytes()
        self.assertEqual(R.digest(attach), "bf07b2c7dced268dfb5a2252a2c575d9084bcc73cfc4b40d53801f0cd1608fb3")
        self.assertEqual(R.digest(detach), "ac948fe5bb2fd650850264b52ab2d275bca8ef96d659fc21bfc6cbe81e0072ec")
        self.assertIn(b"00007ff9`278c3f30 cc              int     3", attach)
        before, after = R.modules(attach), R.modules(detach)
        self.assertEqual(len(before), 46)
        self.assertEqual(before, after)
        self.assertEqual([row for row in before if row["module"] == "pianino_neon"],
            [dict(start=0x7ff69aea0000, end=0x7ff69bbe8000, module="pianino_neon")])
        # This parser regression neither changes the old raw nor promotes
        # that run's original failed reader or failed strict resource screen.

    def test_pre_table_break_disassembly_is_not_a_module(self):
        disassembly = b"ntdll!DbgBreakPoint:\r\n00007ff9`278c3f30 cc              int     3\r\n"
        self.assertEqual(R.modules(disassembly + inventory()), R.modules(inventory()))

    def test_missing_or_duplicate_actual_table_header_refused(self):
        raw = inventory()
        for broken in (raw.split(b"\r\n", 1)[1], raw + raw.split(b"\r\n", 1)[0] + b"\r\n"):
            with self.subTest(broken=broken[:70]), self.assertRaisesRegex(ValueError, "table header"):
                R.modules(broken)

    def test_partial_or_foreign_row_cannot_truncate_a_loaded_table(self):
        row = f"{COM:x} {COM + 0x100000:x} combase (deferred)".encode()
        for replacement in (f"{COM:x} combase (deferred)".encode(), b"unexpected diagnostic output"):
            with self.subTest(replacement=replacement), self.assertRaisesRegex(ValueError, "malformed loaded module"):
                R.modules(inventory().replace(row, replacement))

    def test_table_must_end_at_the_observed_thread_boundary(self):
        with self.assertRaisesRegex(ValueError, "lacks thread boundary"):
            R.modules(inventory().split(b". 0 Id:", 1)[0])

    def test_invalid_or_out_of_table_module_row_cannot_be_ignored(self):
        raw = inventory()
        with self.assertRaisesRegex(ValueError, "bounded loaded module range"):
            R.modules(raw.replace(f"{USER + 0x100000:x}".encode(), b"cc"))
        with self.assertRaisesRegex(ValueError, "outside its table"):
            R.modules(raw + f"{USER:x} {USER + 500:x} alias\r\n".encode())


class InputPreservation(unittest.TestCase):
    def test_existing_output_cannot_redirect_or_replace_prior_evidence(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); artifact = root / "artifact"; artifact.mkdir()
            proof = root / "proof"; proof.mkdir(); victim = root / "prior-evidence.json"
            victim.write_bytes(b"original retained evidence\n")
            (proof / "matrix-sources.json").symlink_to(victim)
            # Exercise the actual output entry point. The source checker is
            # unrelated to the existing-output ownership refusal.
            with mock.patch.object(I, "source_contract", return_value=None):
                with self.assertRaisesRegex(ValueError, "fresh unlinked root"):
                    I.prepare(artifact, proof, COMMIT)
            self.assertEqual(victim.read_bytes(), b"original retained evidence\n")
            self.assertFalse((proof / "bin").exists())

    def test_source_inventory_cannot_be_replaced_by_only_matching_ui_sources(self):
        pin = I.json_value(I.PIN.read_bytes())
        with self.assertRaisesRegex(ValueError, "source inventory differs"):
            I.source_contract({"crates/neon/src/win.rs":"0" * 64}, pin, COMMIT)


if __name__ == "__main__":
    unittest.main()
