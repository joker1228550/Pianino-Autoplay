"""Pure refusal and held-handle lifecycle controls; no simulated native PASS."""
import copy
import ctypes as C
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "rust/progress/t34_htrace"))
sys.path.insert(0, str(ROOT / "rust/progress/t34_symbols"))

import disk_identity as d
import disk_capture as capture
import disk_receipt as receipt
from test_module_identity import BASE, SIZE, fixture, parsed, sidecar_fixture, write_json


PATH = "C:\\Windows\\System32\\system.dll"
NT_PATH = "\\Device\\HarddiskVolume3\\Windows\\System32\\system.dll"
TARGET_PATH = "D:\\retained\\bin\\pianino-neon.exe"


def disk_fixture():
    memory = fixture()
    struct.pack_into("<H", memory, 0x86, 1)
    struct.pack_into("<IIII", memory, 0x188 + 8, 0x4000, 0x1000, 0x1000, 0x400)
    struct.pack_into("<I", memory, 0x1000 + 24, 0x500)
    disk = bytearray(memory[:0x400] + memory[0x1000:0x2000])
    module = {"base": BASE, "size": SIZE, "path": PATH, "status": "observed",
              "origin": "owned-paused-process-memory", "disk_file_sha256": None,
              "disk_file_correspondence": "not-proven", **parsed(memory)}
    return disk, module


def imagebase_fixture():
    raw, module = disk_fixture()
    struct.pack_into("<Q", raw, 0x98 + 24, 0x140000000)
    memory = bytearray(SIZE)
    memory[:0x400], memory[0x1000:0x2000] = raw[:0x400], raw[0x400:0x1400]
    struct.pack_into("<Q", memory, 0x98 + 24, BASE)
    module.update(parsed(memory), path=TARGET_PATH)
    return raw, module


def owned_sidecar_fixture(folder):
    sidecar_fixture(folder)
    index = receipt.read(folder / "module-identities/index.json")
    for entry in index["entries"]:
        path = folder / "module-identities" / entry["file"]
        side = receipt.read(path)
        identity = side["identity"]
        target = copy.deepcopy(identity["modules"][0])
        target.update(base=BASE + SIZE * 2, path=TARGET_PATH)
        identity["modules"].append(target)
        identity["module_count"] += 1
        identity["read_calls"] *= 2
        identity["read_bytes"] *= 2
        raw = write_json(path, side)
        entry.update(bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest())
    index["bytes"] = sum(entry["bytes"] for entry in index["entries"])
    write_json(folder / "module-identities/index.json", index)


class Files:
    windows = "C:\\Windows"
    def __init__(self, raw=None):
        self.application_path = TARGET_PATH
        self.application_sha256 = d.EXE_SHA
        self.raw = disk_fixture()[0] if raw is None else raw
        self.opened = []
        self.closed = []
        self.reads = []
        self.memory_reads = []
        self.snapshots = 0
        self.after_read = None
        self.data = dict(volume_serial="0" * 15 + "1", file_id="01" * 16,
            file_bytes=len(self.raw), allocation_bytes=8192, links=2, creation_time=1,
            last_write_time=2, change_time=3, attributes=32, reparse_tag=0, directory=False,
            delete_pending=False, file_type=1, inheritable=False, final_path_nt=NT_PATH)

    def open(self, path):
        self.opened.append(path)
        return 77

    def close(self, handle):
        self.closed.append(handle)

    def rewind(self, handle):
        pass

    def mapped(self, base):
        return NT_PATH

    def read_imagebase(self, base, rva):
        self.memory_reads.append((base + rva, 8))
        return struct.pack("<Q", BASE)

    def snapshot(self, handle):
        self.snapshots += 1
        return copy.deepcopy(self.data)

    def read(self, handle, offset, count):
        self.reads.append((handle, offset, count))
        result = bytes(self.raw[offset:offset + count])
        if self.after_read:
            self.after_read(self)
        return result


class DiskPe(unittest.TestCase):
    def test_real_rva_translation_and_exact_fragments(self):
        raw, module = disk_fixture()
        pe = d.FilePe(lambda offset, count: bytes(raw[offset:offset + count]), len(raw))
        self.assertEqual(pe.metadata(), {k: module[k] for k in
            ("pe", "debug_directory", "codeview", "metadata_sha256", "metadata_bytes")})
        self.assertEqual(pe.offset(0x1100, 32), 0x500)
        self.assertNotEqual(pe.offset(0x1100, 32), 0x1100)

    def test_same_metadata_different_code_is_not_full_image_equality(self):
        raw, module = disk_fixture()
        first = Files(raw)
        second = Files(bytearray(raw)); second.raw[0x900] ^= 0x7f
        a = d.hold_image(first, module, lambda: None, d.Budget())
        b = d.hold_image(second, module, lambda: None, d.Budget())
        self.assertEqual(a.record["disk_metadata"], b.record["disk_metadata"])
        self.assertNotEqual(a.record["file_sha256"], b.record["file_sha256"])
        self.assertIs(a.record["full_mapped_image_byte_match"], False)
        a.close(); b.close()

    def test_invalid_headers_and_file_pointer_refused(self):
        for offset, fmt, value in ((0, "<H", 0), (0x86, "<H", 97),
                                  (0x400 + 24, "<I", 0x600), (0x98 + 56, "<I", 0x1000)):
            with self.subTest(offset=offset):
                raw, _ = disk_fixture(); struct.pack_into(fmt, raw, offset, value)
                with self.assertRaises(ValueError):
                    d.FilePe(lambda pos, count: bytes(raw[pos:pos + count]), len(raw)).metadata()

    def test_zero_filled_tail_gap_and_straddling_headers_refused(self):
        raw, _ = disk_fixture()
        pe = d.FilePe(lambda pos, count: bytes(raw[pos:pos + count]), len(raw))
        for rva, size in ((0x2100, 1), (0x800, 8), (0x3ff, 2), (SIZE - 1, 2)):
            with self.subTest(rva=rva):
                with self.assertRaises(ValueError): pe.rva(rva, size)

    def test_overlapping_raw_or_virtual_sections_refused(self):
        for rva, pointer in ((0x1800, 0x1400), (0x3000, 0x800)):
            raw, _ = disk_fixture(); raw.extend(bytes(0x1000))
            struct.pack_into("<H", raw, 0x86, 2)
            struct.pack_into("<I", raw, 0x188 + 8, 0x1000)
            struct.pack_into("<IIII", raw, 0x188 + 40 + 8, 0x1000, rva, 0x1000, pointer)
            with self.assertRaises(ValueError):
                d.FilePe(lambda pos, count: bytes(raw[pos:pos + count]), len(raw))

    def test_short_read_and_bool_lengths_refused(self):
        raw, _ = disk_fixture()
        with self.assertRaises(ValueError): d.FilePe(lambda pos, count: bytes(raw[pos:pos + count - 1]), len(raw))
        with self.assertRaises(ValueError): d.FilePe(lambda pos, count: b"", True)


class HeldControls(unittest.TestCase):
    def test_exact_owned_exe_role_requires_full_hash_and_keeps_file_id_guard(self):
        raw, module = disk_fixture(); module["path"] = TARGET_PATH.upper()
        pinned = hashlib.sha256(raw).hexdigest()
        with patch.object(d, "EXE_SHA", pinned), patch.object(receipt, "EXE_SHA", pinned):
            api = Files(raw)
            api.data["final_path_nt"] = "\\Device\\HarddiskVolume4\\retained\\bin\\pianino-neon.exe"
            api.mapped = lambda _: api.data["final_path_nt"]
            held = d.hold_image(api, module, lambda: None, d.Budget())
            self.assertEqual(api.opened, [TARGET_PATH.upper()])
            self.assertEqual(held.record["image_role"], "pinned-target-exe")
            self.assertEqual(held.record["file_sha256"], pinned)
            receipt.validate_file(held.record, module, {"path": TARGET_PATH, "sha256": pinned})
            with self.assertRaises(ValueError):
                receipt.validate_file(held.record, module, {"path": "D:\\other\\pianino-neon.exe", "sha256": pinned})
            api.data["file_id"] = "02" * 16
            with self.assertRaisesRegex(ValueError, "identity/stats changed"): held.recheck()
            held.close()

    def test_bit_identical_other_path_and_application_directory_are_not_allowed(self):
        raw, module = disk_fixture()
        with patch.object(d, "EXE_SHA", hashlib.sha256(raw).hexdigest()):
            for path in ("D:\\other\\pianino-neon.exe", "D:\\retained\\bin\\other.exe",
                         "D:\\retained\\bin\\helper.dll", "C:\\Windows\\System32\\pianino-neon.exe"):
                api = Files(raw); module["path"] = path
                with self.assertRaises(ValueError): d.hold_image(api, module, lambda: None, d.Budget())
                self.assertEqual(api.opened, [])

    def test_owned_exe_metadata_match_cannot_replace_full_hash(self):
        raw, module = disk_fixture(); module["path"] = TARGET_PATH
        with patch.object(d, "EXE_SHA", hashlib.sha256(raw).hexdigest()):
            api = Files(bytearray(raw)); api.raw[0x900] ^= 1
            with self.assertRaisesRegex(ValueError, "EXE bytes differ"):
                d.hold_image(api, module, lambda: None, d.Budget())
            self.assertEqual(api.closed, [77])
            api = Files(raw); api.application_sha256 = "0" * 64
            with self.assertRaisesRegex(ValueError, "target identity differs"):
                d.hold_image(api, module, lambda: None, d.Budget())
            self.assertEqual(api.opened, [])

    def test_same_handle_held_across_rechecks_and_closed_once(self):
        api = Files(); module = disk_fixture()[1]
        held = d.hold_image(api, module, lambda: None, d.Budget())
        self.assertEqual(api.opened, [PATH]); self.assertEqual(api.closed, [])
        self.assertEqual(held.recheck(), {"file": held.record["file"],
            "file_sha256": held.record["file_sha256"], "same_held_handle": True})
        self.assertEqual({h for h, _, _ in api.reads}, {77})
        held.close(); held.close(); self.assertEqual(api.closed, [77])
        with self.assertRaisesRegex(ValueError, "already closed"): held.recheck()

    def test_owned_path_only_no_basename_fallback(self):
        for path in ("system.dll", "C:\\other\\system.dll", "C:\\Windows\\System32\\..\\system.dll",
                     "\\\\server\\System32\\system.dll", "C:\\Windows\\System32\\system.dll:stream",
                     "\\\\?\\GLOBALROOT\\Device\\x\\system.dll", "C:\\Windows\\System32\\system.dll "):
            with self.subTest(path=path):
                api = Files(); module = disk_fixture()[1]; module["path"] = path
                with self.assertRaises(ValueError): d.hold_image(api, module, lambda: None, d.Budget())
                self.assertEqual(api.opened, [])
        self.assertEqual(d.system_path("C:\\Windows\\WinSxS\\amd64_fixture\\system.dll", "C:\\Windows"),
                         "C:\\Windows\\WinSxS\\amd64_fixture\\system.dll")

    def test_leaf_reparse_type_directory_delete_and_inheritance_refused(self):
        for field, value in (("attributes", 0x400), ("reparse_tag", 0xa000000c),
                             ("file_type", 3), ("directory", True), ("delete_pending", True),
                             ("inheritable", True), ("file_bytes", True)):
            with self.subTest(field=field):
                api = Files(); api.data[field] = value
                with self.assertRaises(ValueError): d.hold_image(api, disk_fixture()[1], lambda: None, d.Budget())
                self.assertEqual(api.closed, [77])

    def test_changed_file_identity_or_content_refused(self):
        for action in (lambda a: a.data.update(file_id="02" * 16),
                       lambda a: a.data.update(last_write_time=99),
                       lambda a: a.raw.__setitem__(0x900, a.raw[0x900] ^ 1)):
            api = Files(); held = d.hold_image(api, disk_fixture()[1], lambda: None, d.Budget())
            action(api)
            with self.assertRaises(ValueError): held.recheck()
            held.close()

    def test_path_and_metadata_mismatch_close_before_return(self):
        for field in ("path", "metadata"):
            api = Files()
            if field == "path": api.data["final_path_nt"] += ".wrong"
            else: api.raw[0x500 + 20] ^= 1
            with self.assertRaises(ValueError): d.hold_image(api, disk_fixture()[1], lambda: None, d.Budget())
            self.assertEqual(api.closed, [77])

    def test_mid_read_stats_change_and_ownership_revocation_refused(self):
        api = Files(); api.after_read = lambda a: a.data.update(change_time=99)
        with self.assertRaises(ValueError): d.hold_image(api, disk_fixture()[1], lambda: None, d.Budget())
        self.assertEqual(api.closed, [77])
        api = Files(); calls = []
        def verify():
            calls.append(1)
            if len(calls) > 2: raise ValueError("owned PID lost")
        with self.assertRaisesRegex(ValueError, "owned PID lost"):
            d.hold_image(api, disk_fixture()[1], verify, d.Budget())
        self.assertEqual(api.closed, [77])

    def test_clock_and_total_byte_bounds(self):
        clock = [0.0]; budget = d.Budget(lambda: clock[0])
        clock[0] = 31
        with self.assertRaisesRegex(ValueError, "time bound"): budget.guard()
        budget = d.Budget()
        with self.assertRaisesRegex(ValueError, "read bound"): budget.guard(d.MAX_HASH_BYTES + 1)

    def test_native_open_arguments_are_noninheritable_read_only(self):
        api = object.__new__(d.NativeFiles); seen = []
        api.create = lambda *args: seen.append(args) or 77
        with patch.object(C, "get_last_error", return_value=0, create=True):
            self.assertEqual(api.open(PATH), 77)
        self.assertEqual(seen, [(PATH, 0x80000000, 1, None, 3, 0x00200000, None)])
        api.create = lambda *args: C.c_void_p(-1).value
        with patch.object(C, "get_last_error", return_value=32, create=True):
            with self.assertRaises(ValueError): api.open(PATH)


class ImageBaseControls(unittest.TestCase):
    def test_one_field_comparison_preserves_original_file_and_raw_metadata(self):
        raw, module = imagebase_fixture()
        original = bytes(raw)
        pe = d.FilePe(lambda offset, count: bytes(raw[offset:offset + count]), len(raw))
        disk = pe.metadata()
        self.assertEqual(pe.imagebase_rva, 0xb0)
        self.assertEqual(pe.preferred_base, 0x140000000)
        self.assertNotEqual(disk["metadata_sha256"], module["metadata_sha256"])
        self.assertEqual(pe.imagebase_comparison(BASE), {key: module[key] for key in d.METADATA_KEYS})
        self.assertEqual(bytes(raw), original)
        self.assertEqual(pe.metadata(), disk)

    def test_held_variant_requires_two_direct_reads_bracketed_by_paused_guard(self):
        raw, module = imagebase_fixture(); pinned = hashlib.sha256(raw).hexdigest()
        api = Files(raw); api.application_sha256 = pinned; calls = []
        original_read = api.read_imagebase
        def direct(base, rva):
            calls.append("direct")
            return original_read(base, rva)
        api.read_imagebase = direct
        with patch.object(d, "EXE_SHA", pinned), patch.object(receipt, "EXE_SHA", pinned):
            held = d.hold_image(api, module, lambda: calls.append("paused"), d.Budget())
            self.assertEqual(held.record["correspondence"], "sampled-rva-except-observed-exe-imagebase")
            self.assertEqual(api.memory_reads, [(BASE + 0xb0, 8)] * 2)
            for index, call in enumerate(calls):
                if call == "direct": self.assertEqual(calls[index - 1:index + 2], ["paused", "direct", "paused"])
            self.assertNotEqual(held.record["disk_metadata"]["metadata_sha256"], module["metadata_sha256"])
            receipt.validate_file(held.record, module, {"path": TARGET_PATH, "sha256": pinned})
            self.assertEqual(held.recheck()["file_sha256"], pinned)
            self.assertEqual(hashlib.sha256(raw).hexdigest(), pinned)
            held.close()

    def test_foreign_partial_changed_and_unavailable_direct_reads_refused(self):
        raw, module = imagebase_fixture()
        for readings in ([b""], [b"1234567"], [bytearray(struct.pack("<Q", BASE))],
                         [struct.pack("<Q", BASE + 65536)],
                         [struct.pack("<Q", BASE), struct.pack("<Q", 0x140000000)]):
            with self.subTest(readings=readings), patch.object(d, "EXE_SHA", hashlib.sha256(raw).hexdigest()):
                api = Files(raw); values = iter(readings)
                api.read_imagebase = lambda *_: next(values)
                with self.assertRaises(ValueError): d.hold_image(api, module, lambda: None, d.Budget())
                self.assertEqual(api.closed, [77])
        with patch.object(d, "EXE_SHA", hashlib.sha256(raw).hexdigest()):
            api = Files(raw)
            api.read_imagebase = lambda *_: (_ for _ in ()).throw(ValueError("owned RPM unavailable"))
            with self.assertRaisesRegex(ValueError, "RPM unavailable"):
                d.hold_image(api, module, lambda: None, d.Budget())
            self.assertEqual(api.closed, [77])

    def test_variant_never_applies_to_dll_or_to_a_second_changed_field(self):
        raw, original_module = imagebase_fixture()
        with patch.object(d, "EXE_SHA", hashlib.sha256(raw).hexdigest()):
            api = Files(raw); module = copy.deepcopy(original_module); module["path"] = PATH
            with self.assertRaisesRegex(ValueError, "disk and mapped metadata differ"):
                d.hold_image(api, module, lambda: None, d.Budget())
            self.assertEqual(api.memory_reads, [])
        for offset in (0xb0 - 1, 0xb0 + 8, 0x98 + 40):
            changed = bytearray(raw); changed[offset] ^= 1
            with self.subTest(offset=offset), patch.object(d, "EXE_SHA", hashlib.sha256(changed).hexdigest()):
                api = Files(changed)
                with self.assertRaisesRegex(ValueError, "one ImageBase field"):
                    d.hold_image(api, original_module, lambda: None, d.Budget())
                self.assertEqual(api.closed, [77])

    def test_retained_replay_rejects_supplied_offset_preferred_value_and_hash(self):
        raw, module = imagebase_fixture(); pinned = hashlib.sha256(raw).hexdigest()
        with tempfile.TemporaryDirectory() as name, patch.object(d, "EXE_SHA", pinned), patch.object(receipt, "EXE_SHA", pinned):
            retained = Path(name); (retained / "bin").mkdir()
            path = retained / "bin/pianino-neon.exe"; path.write_bytes(raw)
            held = d.hold_image(Files(raw), module, lambda: None, d.Budget())
            receipt.replay_target_file(held.record, retained)
            for mutate in (
                lambda o: o.update(field_rva=o["field_rva"] + 8, mapped_address=o["mapped_address"] + 8),
                lambda o: o.update(disk_preferred_base=0x150000000, disk_bytes_le=struct.pack("<Q", 0x150000000).hex()),
                lambda o: o["reconstructed_metadata"].update(metadata_sha256="0" * 64)):
                changed = copy.deepcopy(held.record); mutate(changed["imagebase_observation"])
                with self.assertRaises(ValueError): receipt.replay_target_file(changed, retained)
            different = bytearray(raw); different[0x900] ^= 1; path.write_bytes(different)
            with self.assertRaisesRegex(ValueError, "full bytes differ"):
                receipt.replay_target_file(held.record, retained)
            held.close()

    def test_typed_observations_and_exact_route_cannot_hide_adjustment(self):
        raw, module = imagebase_fixture()
        with patch.object(d, "EXE_SHA", hashlib.sha256(raw).hexdigest()):
            held = d.hold_image(Files(raw), module, lambda: None, d.Budget())
            for field in ("field_rva", "field_bytes", "disk_preferred_base", "mapped_address", "mapped_value", "owned_paused_reads"):
                bad = copy.deepcopy(held.record)
                bad["imagebase_observation"][field] = float(bad["imagebase_observation"][field])
                with self.subTest(field=field), self.assertRaises(ValueError): d.validate_correspondence(bad, module)
            for mutate in (lambda v: v.update(image_role="system-dll"),
                           lambda v: v.update(correspondence="exact-sampled-rva-bytes"),
                           lambda v: v.update(imagebase_observation=None),
                           lambda v: v["imagebase_observation"].update(extra_transformation=True)):
                bad = copy.deepcopy(held.record); mutate(bad)
                with self.assertRaises(ValueError): d.validate_correspondence(bad, module)
            held.close()
        held = d.hold_image(Files(), disk_fixture()[1], lambda: None, d.Budget())
        self.assertIsNone(held.record["imagebase_observation"])
        bad = copy.deepcopy(held.record); bad["imagebase_observation"] = {}
        with self.assertRaises(ValueError): d.validate_correspondence(bad, bad["module"])
        held.close()

    def test_native_adapter_uses_exact_address_eight_bytes_and_no_new_handle(self):
        api = object.__new__(d.NativeFiles); seen = []
        api.memory = SimpleNamespace(read=lambda *args: seen.append(args) or b"1" * 8)
        self.assertEqual(api.read_imagebase(BASE, 0xb0), b"1" * 8)
        self.assertEqual(seen, [(BASE + 0xb0, 8)])
        for base, rva in ((True, 0xb0), (BASE, True), (BASE, 1), ((1 << 63) - 1, 0xb0)):
            with self.assertRaises(ValueError): api.read_imagebase(base, rva)
        self.assertEqual(len(seen), 1)


class CaptureControls(unittest.TestCase):
    def test_raw_clock_equal_ticks_preserve_ordinals_and_backward_tick_refused(self):
        pool = capture.Pool()
        with patch.object(capture.time, "monotonic_ns", side_effect=(1900125000000, 1900125000000, 1900124999999)):
            pool.mark("first", {})
            pool.mark("second", {})
            with self.assertRaisesRegex(ValueError, "clock order"):
                pool.mark("third", {})
        self.assertEqual([row["ordinal"] for row in pool.events], [1, 2])
        self.assertEqual([row["monotonic_ns"] for row in pool.events], [1900125000000] * 2)

    def test_collection_never_starts_before_final_resource_boundary(self):
        pool = capture.Pool()
        with self.assertRaisesRegex(ValueError, "before final resource"):
            pool.collect(object())

    def test_pool_attempts_all_closes_after_one_cleanup_failure(self):
        seen = []
        class Held:
            def __init__(self, number): self.number = number
            def close(self):
                seen.append(self.number)
                if self.number == 2: raise ValueError("refusal")
        pool = capture.Pool(); pool.held = [Held(1), Held(2), Held(3)]
        with self.assertRaises(ValueError): pool.close()
        self.assertEqual(seen, [3, 2, 1])

    def test_unassigned_worker_cannot_receive_start_and_is_reaped(self):
        self.check_supervisor_cleanup(close_fails=False)

    def test_failed_job_close_still_attempts_owned_worker_cleanup(self):
        self.check_supervisor_cleanup(close_fails=True)

    def check_supervisor_cleanup(self, *, close_fails):
        observed = []
        class Job:
            def assign(self, process):
                observed.append("assign-refused")
                raise ValueError("assignment-refused")
            def close(self):
                observed.append("close-job")
                if close_fails: raise ValueError("close-refused")
        class Child:
            pid = 88
            def __init__(self):
                self.returncode = None
                self.stdin = SimpleNamespace(write=lambda _: observed.append("bootstrap"), close=lambda: None)
            def poll(self): return self.returncode
            def kill(self):
                observed.append("kill-worker")
                self.returncode = -1
            def wait(self, timeout):
                observed.append("reap-worker")
                return self.returncode
        with tempfile.TemporaryDirectory() as name:
            output = Path(name); (output / "sdk-abi.json").write_bytes(b"{}\n")
            args = SimpleNamespace(repo=ROOT, retained=output, output=output, commit="a" * 40)
            child = Child()
            with patch.object(capture, "source_guard", return_value={"fixture": True}), \
                 patch.object(capture, "context", return_value={"proof_commit": args.commit}), \
                 patch.object(capture, "os", SimpleNamespace(name="nt", getpid=lambda: 99)), \
                 patch.object(capture, "OwnedJob", Job), \
                 patch.object(capture.subprocess, "Popen", return_value=child):
                self.assertEqual(capture.supervise(args), 1)
            self.assertEqual(observed, ["assign-refused", "close-job", "kill-worker", "reap-worker"])
            result = receipt.read(output / "supervisor.json")
            self.assertEqual(result["status"], "failed")
            self.assertIs(result["assigned_before_start"], False)
            self.assertIs(result["job_closed"], not close_fails)
            self.assertIs(result["cache_deleted"], True)

    def test_plan_binds_actual_raw_pc_and_refuses_terminal_drift(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name); owned_sidecar_fixture(root)
            index = receipt.read(root / "module-identities/index.json")
            frames = receipt.read(root / "frames.json")
            frames["detached"] = index["detached"] = True
            write_json(root / "frames.json", frames); write_json(root / "module-identities/index.json", index)
            wanted = receipt.plan(root, detached=True)
            self.assertEqual(len(wanted["requests"]), 1)
            self.assertEqual(wanted["requests"][0]["pcs"], [BASE + 0x2000])
            self.assertEqual(wanted["references"][0]["allocation_context"]["process_id"], 77)
            self.assertEqual(wanted["owned_target_image"], {"path": TARGET_PATH, "sha256": d.EXE_SHA})
            self.assertNotIn(TARGET_PATH, [module["path"] for module in wanted["modules"]])
            entry = index["entries"][-1]; path = root / "module-identities" / entry["file"]
            side = receipt.read(path); side["identity"]["modules"][0]["pe"]["checksum"] += 1
            raw = write_json(path, side); entry.update(bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest())
            write_json(root / "module-identities/index.json", index)
            with self.assertRaisesRegex(ValueError, "terminal mapped"):
                receipt.plan(root, detached=True)

    def test_plan_refuses_missing_or_duplicate_target_in_full_terminal_map(self):
        for duplicate in (False, True):
            with self.subTest(duplicate=duplicate), tempfile.TemporaryDirectory() as name:
                root = Path(name)
                (owned_sidecar_fixture if duplicate else sidecar_fixture)(root)
                frames = receipt.read(root / "frames.json"); frames["detached"] = True
                write_json(root / "frames.json", frames)
                if duplicate:
                    index = receipt.read(root / "module-identities/index.json")
                    entry = index["entries"][-1]
                    path = root / "module-identities" / entry["file"]
                    side = receipt.read(path); identity = side["identity"]
                    second = copy.deepcopy(identity["modules"][-1]); second["base"] += SIZE * 2
                    identity["modules"].append(second); identity["module_count"] += 1
                    identity["read_calls"] += 10; identity["read_bytes"] += second["metadata_bytes"] * 2
                    raw = write_json(path, side)
                    entry.update(bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest())
                    write_json(root / "module-identities/index.json", index)
                with self.assertRaisesRegex(ValueError, "unique observed owned target"):
                    receipt.plan(root, detached=True)

    def test_metadata_claim_cannot_promote_full_mapped_bytes(self):
        api = Files(); module = disk_fixture()[1]
        held = d.hold_image(api, module, lambda: None, d.Budget())
        owned = {"path": TARGET_PATH, "sha256": d.EXE_SHA}
        receipt.validate_file(held.record, module, owned)
        for field in ("full_mapped_image_byte_match", "mapped_backing_file_id_proven",
                      "allocation_time_module_generation_proven", "share_delete"):
            value = copy.deepcopy(held.record); value[field] = True
            with self.assertRaises(ValueError): receipt.validate_file(value, module, owned)
        value = copy.deepcopy(held.record); value["image_role"] = "pinned-target-exe"
        value["file_sha256"] = d.EXE_SHA
        with self.assertRaises(ValueError): receipt.validate_file(value, module, owned)
        for path in ("D:\\retained\\System32\\system.dll", "C:\\Windows\\other\\System32\\system.dll"):
            value = copy.deepcopy(held.record); changed = copy.deepcopy(module)
            changed["path"] = path; value["module"] = changed
            with self.assertRaisesRegex(ValueError, "system DLL scope"):
                receipt.validate_file(value, changed, owned)
        held.close()

    def test_target_marker_substitution_and_role_relabel_are_not_admission(self):
        expected = {"path": TARGET_PATH, "sha256": d.EXE_SHA}
        receipt.validate_target_binding({"path": TARGET_PATH.upper(), "sha256": d.EXE_SHA}, expected)
        with self.assertRaisesRegex(ValueError, "full terminal module map"):
            receipt.validate_target_binding({"path": "D:\\other\\pianino-neon.exe", "sha256": d.EXE_SHA}, expected)
        raw, module = disk_fixture(); module["path"] = TARGET_PATH
        pinned = hashlib.sha256(raw).hexdigest()
        with patch.object(d, "EXE_SHA", pinned), patch.object(receipt, "EXE_SHA", pinned):
            held = d.hold_image(Files(raw), module, lambda: None, d.Budget())
            relabeled = copy.deepcopy(held.record); relabeled["image_role"] = "system-dll"
            with self.assertRaisesRegex(ValueError, "system DLL scope"):
                receipt.validate_file(relabeled, module, {"path": "D:\\other\\pianino-neon.exe", "sha256": pinned})
            held.close()


def lifecycle_fixture(output):
    debug = output / "capture/reuse/diagnostic-export/debugger"
    (debug / "module-identities").mkdir(parents=True)
    write_json(debug / "frames.json", {"fixture": "frames"})
    write_json(debug / "module-identities/index.json", {"fixture": "index"})
    write_json(output / "capture/result.json", {"fixture": "capture"})
    arm = {"checkpoints": [{"phase": "after_final_exit", "before": {}, "after": {}}]}
    write_json(debug.parent / "htrace-arm.json", arm)
    (debug.parent / "cycle-progress.jsonl").write_bytes(b'{"fixture":"cycles"}\n')
    raw, module = disk_fixture()
    held = d.hold_image(Files(raw), module, lambda: None, d.Budget())
    request = {"id": d.request_id(module), "base": BASE, "size": SIZE,
               "pdb": {k: module["codeview"][k] for k in ("guid", "age", "pdb_name")}, "pcs": [BASE + 0x2000]}
    expected = {"terminal_frame": {"ordinal": 12, "phase": "detach", "file": "12-detach.raw",
                "bytes": 7, "sha256": "a" * 64}, "terminal_sidecar": {"bytes": 5, "sha256": "b" * 64}}
    names = ("resources_completed_ns", "terminal_identity_ns", "qd_completed_ns", "target_exit_ns", "resolver_begin_ns")
    times = {name: (index + 1) * 100 for index, name in enumerate(names)}
    value = {"schema": receipt.SCHEMA, "proof_commit": "a" * 40, "product_commit": "b" * 40,
        "run_id": 1, "run_attempt": 1, "pid": 77, "capture_nonce": "c" * 32, "exe_sha256": d.EXE_SHA,
        "owned_target_image": {"path": TARGET_PATH, "sha256": d.EXE_SHA},
        "requests": [request], "references": [], "worker_pid": 88, "supervisor_pid": 99,
        "job": {"assigned_before_start": True, "kill_on_close": True}, "resource_samples_complete": True,
        "resource_sample_count": 50, "normal_detach": True, "target_exit_code": 0, "client_exited": True,
        "phase_timestamps": times, "source": {"fixture": True}, "images": [held.record],
        "invocation": {"adapter": "module_capture.workload-subclass", "worker_job_added": True,
                       "zero_instrumentation_influence_claimed": False}}
    supervisor = {key: value[key] for key in ("proof_commit", "product_commit", "run_id", "run_attempt",
                                             "worker_pid", "supervisor_pid", "source")}
    supervisor.update(status="complete", reason=None, exit_code=0, assigned_before_start=True,
        kill_on_close=True, job_closed=True, cache_deleted=True, job_membership_observed=True,
        job_limit_flags_observed=8192, zero_instrumentation_influence_claimed=False,
        capture_seconds_limit=720, resolve_seconds_limit=300, job_assigned_ns=10, bootstrap_sent_ns=20,
        schema="pianino.t34-owned-image.supervisor.v1", elapsed_ms=1)
    details = [{"cycle_count": 50, "checkpoints_sha256": receipt.digest(receipt.canonical(arm["checkpoints"])),
                "cycles_sha256": receipt.file_record(debug.parent / "cycle-progress.jsonl")["sha256"],
                "last_phase": "after_final_exit", "client_exited": True},
               {"available": True, **expected, "held_records_sha256": receipt.digest(receipt.canonical(value["images"]))},
               {"debugger_exit": 0, "detached": True}, {"target_exit_code": 0, "normal_detach": True},
               {"held_count": 1, "requests_sha256": receipt.digest(receipt.canonical([request]))}]
    rows = [{"ordinal": index, "event": name, "monotonic_ns": times[name], "worker_pid": 88,
             "supervisor_pid": 99, "target_pid": 77, "details": detail}
            for index, (name, detail) in enumerate(zip(names, details), 1)]
    (output / "owned-lifecycle.jsonl").write_bytes(b"".join(receipt.canonical(row) + b"\n" for row in rows))
    value["capture_refs"] = {"frames": receipt.file_record(debug / "frames.json"),
        "module_index": receipt.file_record(debug / "module-identities/index.json"),
        "arm": receipt.file_record(debug.parent / "htrace-arm.json"),
        "capture_result": receipt.file_record(output / "capture/result.json"), **expected,
        "lifecycle": receipt.file_record(output / "owned-lifecycle.jsonl")}
    held.close()
    return value, supervisor, expected


class LifecycleControls(unittest.TestCase):
    def test_same_tick_lifecycle_still_refuses_reordering_and_missing_events(self):
        with tempfile.TemporaryDirectory() as name:
            output = Path(name); manifest, supervisor, expected = lifecycle_fixture(output)
            moment = 1900125000000
            supervisor["job_assigned_ns"] = supervisor["bootstrap_sent_ns"] = moment
            manifest["phase_timestamps"] = dict.fromkeys(manifest["phase_timestamps"], moment)
            path = output / "owned-lifecycle.jsonl"
            rows = [json.loads(line) for line in path.read_bytes().splitlines()]
            for row in rows: row["monotonic_ns"] = moment
            def store(changed):
                path.write_bytes(b"".join(receipt.canonical(row) + b"\n" for row in changed))
                manifest["capture_refs"]["lifecycle"] = receipt.file_record(path)
            store(rows)
            receipt.lifecycle(output, manifest, supervisor, expected)
            reordered = copy.deepcopy(rows)
            reordered[0], reordered[1] = reordered[1], reordered[0]
            for index, row in enumerate(reordered, 1): row["ordinal"] = index
            store(reordered)
            with self.assertRaisesRegex(ValueError, "lifecycle observation"):
                receipt.lifecycle(output, manifest, supervisor, expected)
            store(rows[:-1])
            with self.assertRaisesRegex(ValueError, "observation count"):
                receipt.lifecycle(output, manifest, supervisor, expected)
            store(rows)
            supervisor["bootstrap_sent_ns"] = moment - 1
            with self.assertRaisesRegex(ValueError, "timestamp order"):
                receipt.lifecycle(output, manifest, supervisor, expected)

    def test_artifact_payload_scope_refuses_binary_and_extra_inputs(self):
        with tempfile.TemporaryDirectory() as name:
            output = Path(name)
            (output / "capture").mkdir()
            for name in ("sdk-abi.json", "worker.stdout.log", "worker.stderr.log", "owned-lifecycle.jsonl",
                         "owned-manifest.json", "image-symbols.json", "owned-result.json", "supervisor.json"):
                (output / name).write_bytes(b"{}\n")
            self.assertEqual(receipt.artifact_scope(output)["files"], 8)
            for name, contents in (("module.dll", b"content"), ("symbols.pdb", b"content"),
                                   ("renamed.raw", b"MZbinary"), ("renamed.json", b"Microsoft C/C++ MSF 7.00\r\n")):
                path = output / "capture" / name
                path.write_bytes(contents)
                with self.assertRaises(ValueError): receipt.artifact_scope(output)
                path.unlink()
            (output / "foreign.json").write_bytes(b"{}")
            with self.assertRaises(ValueError): receipt.artifact_scope(output)

    def test_actual_anchor_and_file_binding_then_changed_raw_refused(self):
        with tempfile.TemporaryDirectory() as name:
            output = Path(name)
            manifest, supervisor, expected = lifecycle_fixture(output)
            receipt.lifecycle(output, manifest, supervisor, expected)
            (output / "capture/result.json").write_bytes(b'{"different":true}\n')
            with self.assertRaisesRegex(ValueError, "capture file hashes"):
                receipt.lifecycle(output, manifest, supervisor, expected)

    def test_bool_int_alias_foreign_worker_and_missing_job_refused(self):
        with tempfile.TemporaryDirectory() as name:
            output = Path(name); base, sup, expected = lifecycle_fixture(output)
            mutations = [lambda m, s: m.update(target_exit_code=False),
                         lambda m, s: s.update(exit_code=False),
                         lambda m, s: s.update(run_id=True),
                         lambda m, s: m.update(worker_pid=123),
                         lambda m, s: s.update(job_membership_observed=False),
                         lambda m, s: s.update(job_closed=False),
                         lambda m, s: s.update(cache_deleted=False)]
            for mutate in mutations:
                manifest, supervisor = copy.deepcopy(base), copy.deepcopy(sup)
                mutate(manifest, supervisor)
                with self.assertRaises(ValueError): receipt.lifecycle(output, manifest, supervisor, expected)

    def test_early_resolver_and_rewritten_lifecycle_observation_refused(self):
        with tempfile.TemporaryDirectory() as name:
            output = Path(name); manifest, supervisor, expected = lifecycle_fixture(output)
            manifest["phase_timestamps"]["resolver_begin_ns"] = 300
            with self.assertRaisesRegex(ValueError, "timestamp order"):
                receipt.lifecycle(output, manifest, supervisor, expected)
            manifest["phase_timestamps"]["resolver_begin_ns"] = 500
            path = output / "owned-lifecycle.jsonl"
            rows = [json.loads(line) for line in path.read_bytes().splitlines()]
            rows[-1]["target_pid"] = 1
            path.write_bytes(b"".join(receipt.canonical(row) + b"\n" for row in rows))
            manifest["capture_refs"]["lifecycle"] = receipt.file_record(path)
            with self.assertRaisesRegex(ValueError, "lifecycle observation"):
                receipt.lifecycle(output, manifest, supervisor, expected)

    def test_duplicate_lifecycle_fields_are_not_last_writer_wins(self):
        with tempfile.TemporaryDirectory() as name:
            output = Path(name); manifest, supervisor, expected = lifecycle_fixture(output)
            path = output / "owned-lifecycle.jsonl"
            path.write_bytes(path.read_bytes().replace(b'{"details":', b'{"ordinal":999,"details":', 1))
            manifest["capture_refs"]["lifecycle"] = receipt.file_record(path)
            with self.assertRaises(ValueError): receipt.lifecycle(output, manifest, supervisor, expected)


class ProductSourceControls(unittest.TestCase):
    @staticmethod
    def git(repo, *args, data=None):
        return subprocess.run(["git", "-c", "core.autocrlf=false", "-c", "core.eol=lf",
            "-c", "protocol.file.allow=always", "-C", str(repo), *args], input=data,
            capture_output=True, check=True, timeout=30).stdout

    def fixture(self, root):
        repo = root / "origin"; repo.mkdir()
        self.git(repo, "init")
        self.git(repo, "config", "core.autocrlf", "false")
        self.git(repo, "config", "core.eol", "lf")
        name = "rust/crates/fixture/src/lib.rs"
        path = repo / name; path.parent.mkdir(parents=True)
        path.write_bytes(b"pub const RETAINED: u32 = 1;\n")
        self.git(repo, "add", "--", name)
        def commit(message):
            self.git(repo, "-c", "user.name=PianinoSourceControl", "-c", "user.email=fixture@invalid",
                     "-c", "commit.gpgsign=false", "commit", "--no-verify", "-m", message)
        commit("retained product")
        product = self.git(repo, "rev-parse", "HEAD").decode().strip()
        for index in (1, 2):
            (repo / "proof.txt").write_bytes(f"proof {index}\n".encode())
            self.git(repo, "add", "--", "proof.txt"); commit(f"proof {index}")
        return repo, product, (name,)

    def test_actual_shallow_git_refuses_then_full_history_binds_exact_bytes(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name); origin, product, names = self.fixture(root)
            shallow = root / "shallow"
            self.git(root, "clone", "--depth=2", origin.as_uri(), str(shallow))
            self.assertTrue((shallow / ".git/shallow").is_file())
            legacy = self.git(shallow, "cat-file", "--batch", data=f"{product}:{names[0]}\n".encode())
            self.assertEqual(legacy, f"{product}:{names[0]} missing\n".encode())
            with self.assertRaisesRegex(ValueError, "product commit object unavailable before native work"):
                receipt.committed_sources(shallow, product, names)
            self.git(shallow, "fetch", "--unshallow", "origin")
            rows = receipt.committed_sources(shallow, product, names)
            self.assertEqual(len(rows), 1)
            self.assertEqual(rows[0]["sha256"], hashlib.sha256((origin / names[0]).read_bytes()).hexdigest())
            self.assertEqual(rows[0]["git_blob"], self.git(origin, "rev-parse", product + ":" + names[0]).decode().strip())

    def test_present_commit_does_not_permit_missing_blob_or_changed_checkout(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name); repo, product, names = self.fixture(root)
            with self.assertRaisesRegex(ValueError, "product source absent"):
                receipt.committed_sources(repo, product, (*names, "missing.rs"))
            path = repo / names[0]
            path.write_bytes(path.read_bytes().replace(b"= 1", b"= 2"))
            with self.assertRaisesRegex(ValueError, "product checkout differs"):
                receipt.committed_sources(repo, product, names)
            tree = self.git(repo, "rev-parse", product + "^{tree}").decode().strip()
            with self.assertRaisesRegex(ValueError, "not a commit"):
                receipt.committed_sources(repo, tree, names)


if __name__ == "__main__":
    unittest.main()
