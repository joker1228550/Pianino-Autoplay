"""Synthetic file/ctypes controls, never a native symbol or target-app claim.

The real resolver, inherited PDB indexing/symbol code and old admission guards
run against a fake Win32 backend. Only generated PE/MSF-shaped fixture bytes
are used. No DLL is opened by Win32 and no symbol server is contacted.
"""
from contextlib import ExitStack
import copy
import ctypes as C
import hashlib
import os
from pathlib import Path
import stat
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest.mock import patch
import uuid

import image_resolver as r
from test_disk_identity import Files, TARGET_PATH, disk_fixture, imagebase_fixture
from test_symbols import abi_fixture, set_wide

d, old, contract = r.sys.modules["disk_identity"], r.legacy, r.contract


def manifest(held):
    module = held.record["module"]
    request = dict(base=module["base"], size=module["size"],
        pdb={k: module["codeview"][k] for k in ("guid", "age", "pdb_name")}, pcs=[module["base"] + 0x30])
    request["id"] = contract.request_id(request)
    target = next(pid for pid in (600, 601, 602) if pid not in (os.getpid(), os.getppid()))
    now = time.monotonic_ns()
    identity = dict(bytes=32, sha256="a" * 64)
    return dict(schema=r.MANIFEST, proof_commit="1" * 40, product_commit="2" * 40,
        run_id=101, run_attempt=1, pid=target, capture_nonce="b" * 32, exe_sha256=r.EXE_SHA,
        owned_target_image=dict(path=held.api.application_path, sha256=r.EXE_SHA),
        worker_pid=os.getpid(), supervisor_pid=os.getppid(),
        job=dict(assigned_before_start=True, kill_on_close=True), resource_samples_complete=True,
        resource_sample_count=50, normal_detach=True, target_exit_code=0, client_exited=True,
        phase_timestamps={key: now - 100 + i for i, key in enumerate(r.PHASE_KEYS)},
        requests=[request], images=[copy.deepcopy(held.record)],
        references=[dict(request_id=request["id"], pc=request["pcs"][0], phase="attached", ordinal=1,
            frame_sha256="d" * 64, handle_slot=20, allocation_context=dict(thread_id=44, process_id=target))],
        capture_refs={**{k: identity.copy() for k in
            ("frames", "module_index", "arm", "capture_result", "terminal_sidecar", "lifecycle")},
            "terminal_frame": dict(ordinal=12, phase="detach", file="12-detach.txt", **identity)},
        source=dict(schema="pianino.t34-owned-image.source.v1", commit="1" * 40),
        invocation=dict(adapter="module_capture.workload-subclass", worker_job_added=True,
                        zero_instrumentation_influence_claimed=False))


class Function:
    """Callable ctypes stand-in retaining .argtypes/.restype assignments."""
    def __init__(self, callback):
        self.callback = callback

    def __call__(self, *args):
        return self.callback(*args)


class DbgHelp:
    def __init__(self, fixture, policy):
        self.fixture, self.policy = fixture, policy
        self.calls, self.loads, self.unloads, self.lookups = [], [], [], []
        self.error = 0
        self.search = None
        for name in ("SymSetOptions", "SymInitializeW", "SymCleanup", "SymFindFileInPathW",
                     "SymSrvGetFileIndexInfoW", "SymLoadModuleExW", "SymGetModuleInfoW64", "SymFromAddrW",
                     "SymUnloadModule64", "SymSetSearchPathW", "SymGetSearchPathW"):
            setattr(self, name, Function(getattr(self, "call_" + name)))

    def after(self, name):
        callback = self.policy.get("after_" + name)
        if callback:
            callback(self.fixture)

    def call_SymSetOptions(self, flags):
        return flags

    def call_SymInitializeW(self, handle, path, invade):
        return 1

    def call_SymCleanup(self, handle):
        self.calls.append("cleanup")
        self.after("cleanup")
        self.error = 6
        return int(not self.policy.get("cleanup_fails", False))

    def call_SymFindFileInPathW(self, handle, search, name, key, age, unused, flags, found, callback, context):
        self.calls.append("find")
        self.find_identity = (old.guid(key._obj), age, name, search, flags)
        found.value = str(self.fixture.pdb)
        self.after("find")
        self.error = 2
        return int(not self.policy.get("find_fails", False))

    def call_SymSrvGetFileIndexInfoW(self, path, value, flags):
        self.calls.append("index")
        index = value._obj
        identity = self.fixture.request["pdb"]
        index.guid = old.GUID.from_buffer_copy(uuid.UUID(self.policy.get("index_guid", identity["guid"])).bytes_le)
        index.age = self.policy.get("index_age", identity["age"])
        self.error = 13
        return int(not self.policy.get("index_fails", False))

    def call_SymSetSearchPathW(self, handle, search):
        self.calls.append("local-search")
        self.search = search
        self.error = 5
        return int(not self.policy.get("search_fails", False))

    def call_SymGetSearchPathW(self, handle, buffer, count):
        buffer.value = self.policy.get("reported_search", self.search)
        return 1

    def call_SymLoadModuleExW(self, handle, file, image, name, base, size, data, flags):
        self.calls.append("load")
        self.loads.append(dict(file=file, image=image, name=name, base=base, size=size, data=data, flags=flags))
        self.after("load")
        self.error = self.policy.get("load_error", 487)
        return self.policy.get("load_return", base)

    def call_SymGetModuleInfoW64(self, handle, base, value):
        self.calls.append("info")
        info, request = value._obj, self.fixture.request
        info.BaseOfImage = self.policy.get("base", request["base"])
        info.ImageSize = self.policy.get("size", request["size"])
        info.SymType = self.policy.get("sym_type", 3)
        info.PdbSig70 = old.GUID.from_buffer_copy(uuid.UUID(self.policy.get("guid", request["pdb"]["guid"])).bytes_le)
        info.PdbAge = self.policy.get("age", request["pdb"]["age"])
        info.PdbUnmatched = self.policy.get("pdb_unmatched", 0)
        info.DbgUnmatched = self.policy.get("dbg_unmatched", 0)
        set_wide(info, "LoadedPdbName", str(self.policy.get("loaded_pdb", self.fixture.pdb)))
        set_wide(info, "ModuleName", "system")
        set_wide(info, "ImageName", self.fixture.held.path)
        set_wide(info, "LoadedImageName", self.fixture.held.path)
        self.after("info")
        self.error = 126
        return int(not self.policy.get("info_fails", False))

    def call_SymFromAddrW(self, handle, pc, displacement, pointer):
        self.calls.append("symbol")
        self.lookups.append(pc)
        info = pointer.contents
        name = "SyntheticFunction"
        info.ModBase = self.policy.get("symbol_base", self.fixture.request["base"])
        info.Address = pc - 0x10
        info.Size = self.policy.get("symbol_size", 0x20)
        info.Tag = self.policy.get("symbol_tag", 5)
        info.Flags = self.policy.get("symbol_flags", 0x800)
        info.NameLen = len(name)
        C.memmove(C.addressof(info) + old.SymbolInfo.Name.offset, name.encode("utf-16-le"), len(name) * 2)
        displacement._obj.value = 0x10
        self.after("symbol")
        self.error = 127
        return int(not self.policy.get("symbol_fails", False))

    def call_SymUnloadModule64(self, handle, base):
        self.calls.append("unload")
        self.unloads.append(base)
        self.error = 6
        return int(not self.policy.get("unload_fails", False))


class Fixture:
    def __init__(self, **policy):
        self.private_target = policy.pop("private_target", None)
        self.observed_imagebase = policy.pop("observed_imagebase", False)
        self.policy = policy
        self.stack = ExitStack()

    def __enter__(self):
        self.root = Path(self.stack.enter_context(tempfile.TemporaryDirectory(prefix="pianino-image-fixture-")))
        self.output = self.root / "retained" / "image-symbols.json"
        self.output.parent.mkdir()
        self.cache = self.root / "cache"
        self.cache.mkdir()
        raw, module = imagebase_fixture() if self.observed_imagebase else disk_fixture()
        if self.private_target:
            pinned = hashlib.sha256(raw).hexdigest()
            self.stack.enter_context(patch.object(d, "EXE_SHA", pinned))
            self.stack.enter_context(patch.object(r, "EXE_SHA", pinned))
            module["path"] = TARGET_PATH
        self.files = Files(raw)
        if self.private_target:
            self.files.data["final_path_nt"] = "\\Device\\HarddiskVolume4\\retained\\bin\\pianino-neon.exe"
            self.files.mapped = lambda _: self.files.data["final_path_nt"]
        self.held = d.hold_image(self.files, module, lambda: None, d.Budget())
        self.stack.callback(self.held.close)
        self.held_images = (self.held,)
        self.manifest = manifest(self.held)
        self.request = self.manifest["requests"][0]
        if self.private_target:
            self.request["pcs"].append(self.request["pcs"][0] + 1)
            self.manifest["references"].append(dict(self.manifest["references"][0], pc=self.request["pcs"][1]))
        if self.private_target == "mixed":
            raw, module = disk_fixture()
            # Give this independent synthetic DLL a different real RSDS age.
            raw[0x514:0x518] = (2).to_bytes(4, "little")
            module.update(d.FilePe(lambda offset, count: bytes(raw[offset:offset + count]), len(raw)).metadata())
            module["base"] += 0x20000
            self.system_files = Files(raw)
            self.system_files.data["file_id"] = "02" * 16
            def open_system(path):
                self.system_files.opened.append(path)
                return 78
            self.system_files.open = open_system
            self.system_held = d.hold_image(self.system_files, module, lambda: None, d.Budget())
            self.stack.callback(self.system_held.close)
            public = manifest(self.system_held)
            for key in ("requests", "images", "references"):
                self.manifest[key].extend(public[key])
            self.held_images += (self.system_held,)
            self.request = public["requests"][0]
        self.abi = abi_fixture()
        self.dll = DbgHelp(self, self.policy)
        self.stack.enter_context(patch.object(C, "get_last_error", lambda: self.dll.error, create=True))
        self.stack.enter_context(patch.object(C, "set_last_error", lambda value: setattr(self.dll, "error", value), create=True))
        self.stack.enter_context(patch.dict(os.environ, GITHUB_SHA=self.manifest["proof_commit"],
            GITHUB_RUN_ID=str(self.manifest["run_id"]), GITHUB_RUN_ATTEMPT=str(self.manifest["run_attempt"])))
        self.factory = self.stack.enter_context(patch.object(r, "ImageNative", side_effect=self.native))
        return self

    def native(self, cache, deadline):
        self.pdb = cache / "index" / self.request["pdb"]["pdb_name"]
        self.pdb.parent.mkdir()
        self.pdb.write_bytes(old.MSF7 + bytes(32))
        native = object.__new__(IMAGE_NATIVE)
        native.cache, native.deadline = cache.resolve(strict=True), deadline
        native.handle, native.started = C.c_void_p(0x54333401), True
        native.search = "srv*" + str(native.cache) + "*" + contract.SERVER
        native.sdk = {name: dict(bytes=1000, sha256="f" * 64) for name in ("dbghelp.dll", "symsrv.dll")}
        native.abi, native.dll = old.layouts(), self.dll
        native._bind()
        self.instance = native
        return native

    def run(self):
        self.result = r.resolve_owned_images(self.held_images, self.manifest, self.output, cache=self.cache, sdk_abi=self.abi)
        return self.result

    def __exit__(self, *exc):
        return self.stack.__exit__(*exc)


IMAGE_NATIVE = r.ImageNative


class Preconditions(unittest.TestCase):
    def test_context_and_boolean_integer_substitutions_refused_before_native(self):
        paths = (("worker_pid",), ("supervisor_pid",), ("pid",), ("run_id",), ("run_attempt",),
                 ("target_exit_code",), ("resource_sample_count",), ("requests", 0, "base"),
                 ("requests", 0, "size"), ("references", 0, "handle_slot"),
                 ("references", 0, "allocation_context", "process_id"))
        for path in paths:
            with self.subTest(path=path), Fixture() as f:
                target = f.manifest
                for key in path[:-1]: target = target[key]
                target[path[-1]] = False if path[-1] == "target_exit_code" else True
                with self.assertRaises(ValueError): f.run()
                f.factory.assert_not_called()

    def test_incomplete_resource_exit_job_and_timing_refused_before_native(self):
        changes = (("resource_samples_complete", False), ("resource_sample_count", 49),
            ("normal_detach", False), ("target_exit_code", 1), ("client_exited", False),
            ("job", dict(assigned_before_start=True, kill_on_close=False)))
        for key, value in changes:
            with self.subTest(key=key), Fixture() as f:
                f.manifest[key] = value
                with self.assertRaises(ValueError): f.run()
                f.factory.assert_not_called()
        with Fixture() as f:
            f.manifest["phase_timestamps"]["qd_completed_ns"] = f.manifest["phase_timestamps"]["target_exit_ns"] + 1
            with self.assertRaises(ValueError): f.run()
            f.factory.assert_not_called()

    def test_equal_raw_phase_ticks_are_preserved_through_fake_lookup(self):
        with Fixture() as f:
            tick = f.manifest["phase_timestamps"]["resolver_begin_ns"]
            f.manifest["phase_timestamps"] = dict.fromkeys(r.PHASE_KEYS, tick)
            before = copy.deepcopy(f.manifest["phase_timestamps"])
            value = f.run()
            self.assertEqual(f.manifest["phase_timestamps"], before)
            self.assertEqual(value["manifest_sha256"], r.digest(f.manifest))
            self.assertEqual(value["summary"]["matching_pdb_symbols"], 1)
            self.assertFalse(value["summary"]["native_identity_enforcement_proven"])

    def test_backwards_raw_phase_ticks_refused_before_native(self):
        for earlier, later in zip(r.PHASE_KEYS, r.PHASE_KEYS[1:]):
            with self.subTest(boundary=(earlier, later)), Fixture() as f:
                f.manifest["phase_timestamps"][later] = f.manifest["phase_timestamps"][earlier] - 1
                with self.assertRaises(ValueError): f.run()
                f.factory.assert_not_called()

    def test_other_process_thread_run_or_commit_cannot_reuse_handle(self):
        for field, value in (("GITHUB_RUN_ID", "102"), ("GITHUB_RUN_ATTEMPT", "2"), ("GITHUB_SHA", "f" * 40)):
            with self.subTest(field=field), Fixture() as f, patch.dict(os.environ, {field: value}):
                with self.assertRaises(ValueError): f.run()
                f.factory.assert_not_called()
        for name in ("getpid", "getppid"):
            with self.subTest(name=name), Fixture() as f, patch.object(os, name, return_value=999999):
                with self.assertRaises(ValueError): f.run()
                f.factory.assert_not_called()
        with Fixture() as f, patch.object(r.threading, "current_thread", return_value=object()):
            with self.assertRaises(ValueError): f.run()
            f.factory.assert_not_called()

    def test_missing_lifecycle_or_stale_request_record_refused(self):
        for mode in ("lifecycle", "record", "reference", "nonce", "source"):
            with self.subTest(mode=mode), Fixture() as f:
                if mode == "lifecycle": del f.manifest["capture_refs"]["lifecycle"]
                elif mode == "record": f.manifest["images"][0]["request_id"] = "0" * 64
                elif mode == "reference": f.manifest["references"][0]["request_id"] = "0" * 64
                elif mode == "nonce": f.manifest["capture_nonce"] += "00"
                else: f.manifest["source"]["commit"] = "0" * 40
                with self.assertRaises(ValueError): f.run()
                f.factory.assert_not_called()

    def test_initial_file_bytes_or_lease_path_change_refused_before_native(self):
        for mode in ("bytes", "path", "closed", "handle", "record"):
            with self.subTest(mode=mode), Fixture() as f:
                if mode == "bytes": f.files.raw[0x900] ^= 1
                elif mode == "path": f.held.path = "C:\\Windows\\System32\\other.dll"
                elif mode == "closed": f.held.close()
                elif mode == "handle": f.held.handle = True
                else: f.held.record["file_sha256"] = "0" * 64
                with self.assertRaises(ValueError): f.run()
                f.factory.assert_not_called()

    def test_duplicate_handles_and_wrong_recheck_scope_refused(self):
        with Fixture() as f:
            with self.assertRaises(ValueError):
                r.validate_leases((f.held, f.held), dict(images=[f.held.record, f.held.record]))
            original = f.held.recheck()
            for value in (dict(original, same_held_handle=1), dict(original, file_sha256="0" * 64)):
                with patch.object(f.held, "recheck", return_value=value):
                    with self.assertRaises(ValueError): f.run()
            f.factory.assert_not_called()

    def test_invalid_installed_sdk_probe_refused_before_native(self):
        for mode in ("source", "layout", "exit"):
            with self.subTest(mode=mode), Fixture() as f:
                if mode == "source": f.abi["source"]["sha256"] = "0" * 64
                elif mode == "layout": f.abi["values"]["IMAGEHLP_MODULEW64.sizeof"] -= 8
                else: f.abi["process_exit"] = False
                with self.assertRaises(ValueError): f.run()
                f.factory.assert_not_called()

    def test_cache_in_artifacts_nonempty_reparse_and_existing_output_refused(self):
        for mode in ("inside", "nonempty", "reparse", "output"):
            with self.subTest(mode=mode), Fixture() as f, ExitStack() as stack:
                if mode == "inside":
                    f.cache = f.output.parent / "cache"; f.cache.mkdir()
                elif mode == "nonempty": (f.cache / "extra").write_bytes(b"fixture")
                elif mode == "output": f.output.write_bytes(b"previous result")
                else:
                    original = Path.lstat
                    stack.enter_context(patch.object(Path, "lstat", lambda path: SimpleNamespace(
                        st_mode=stat.S_IFDIR, st_file_attributes=0x400) if path == f.cache else original(path)))
                with self.assertRaises(ValueError): f.run()
                f.factory.assert_not_called()


class NativeRoute(unittest.TestCase):
    def test_actual_route_calls_real_guards_with_exact_borrowed_handle_and_null_data(self):
        with Fixture() as f, patch.object(contract, "accept_module", wraps=contract.accept_module) as module_guard, \
                patch.object(contract, "accept_symbol", wraps=contract.accept_symbol) as symbol_guard:
            value = f.run()
            load = f.dll.loads[0]
            self.assertIs(type(load["file"]), C.c_void_p)
            self.assertEqual(load["file"].value, f.held.handle)
            self.assertEqual(load["image"], f.held.path)
            self.assertEqual((load["base"], load["size"]), (f.request["base"], f.request["size"]))
            self.assertIsNone(load["data"]); self.assertIsNone(load["name"])
            self.assertEqual(load["flags"], 0)
            self.assertLess(f.dll.calls.index("index"), f.dll.calls.index("load"))
            self.assertEqual(f.dll.search, str(f.pdb.parent.resolve()))
            self.assertEqual(f.dll.find_identity, (f.request["pdb"]["guid"], f.request["pdb"]["age"],
                f.request["pdb"]["pdb_name"], f.instance.search, 8))
            self.assertGreater(module_guard.call_count, 0); self.assertGreater(symbol_guard.call_count, 0)
            self.assertEqual(f.dll.unloads, [f.request["base"]])
            self.assertEqual(f.dll.calls.count("cleanup"), 1)
            self.assertEqual(value["summary"]["matching_pdb_symbols"], 1)
            self.assertEqual(value["summary"]["native_image_loads"], 1)
            self.assertEqual(contract.read(f.output), value)
            self.assertEqual(f.files.opened, [f.held.path]); self.assertEqual(f.files.closed, [])
            self.assertEqual({handle for handle, _, _ in f.files.reads}, {f.held.handle})
            self.assertFalse(f.held.closed)
            self.assertIs(value["summary"]["native_identity_enforcement_proven"], False)
            self.assertEqual(value["summary"]["native_negative_identity_probes"], 0)

    def test_wrong_independent_pdb_index_never_reaches_image_load(self):
        for policy in ({"index_age": 99}, {"index_guid": "11111111-2222-3333-4444-555555555555"},
                       {"index_fails": True}, {"find_fails": True}):
            with self.subTest(policy=policy), Fixture(**policy) as f:
                row = f.run()["modules"][0]
                self.assertEqual(row["status"], "unavailable")
                self.assertEqual(f.dll.loads, []); self.assertEqual(f.dll.lookups, [])
                self.assertIsNone(row["native_load"])

    def test_wrong_loaded_identity_type_or_flags_never_queries_pc(self):
        cases = (({"age": 99}, "module-identity-mismatch"),
                 ({"guid": "11111111-2222-3333-4444-555555555555"}, "module-identity-mismatch"),
                 ({"base": 1}, "module-identity-mismatch"), ({"size": 1}, "module-identity-mismatch"),
                 ({"sym_type": 2}, "symbol-type-unavailable"),
                 ({"pdb_unmatched": 1}, "unmatched-symbols"), ({"dbg_unmatched": -1}, "unmatched-symbols"))
        for policy, reason in cases:
            with self.subTest(policy=policy), Fixture(**policy) as f:
                row = f.run()["modules"][0]
                self.assertEqual(row["reason"], reason)
                self.assertEqual(f.dll.lookups, [])
                self.assertEqual(f.dll.unloads, [f.request["base"]])
                self.assertEqual(row["native_load"]["unload"], "completed")

    def test_failed_native_load_and_info_keep_exact_error_and_unload(self):
        cases = ((dict(load_return=0, load_error=5), "module-load-unavailable", 5),
                 (dict(load_return=16, load_error=6), "module-load-unavailable", 6),
                 (dict(info_fails=True), "module-info-unavailable", 126))
        for policy, reason, error in cases:
            with self.subTest(policy=policy), Fixture(**policy) as f:
                row = f.run()["modules"][0]
                self.assertEqual((row["reason"], row["win32_error"]), (reason, error))
                returned = policy.get("load_return", f.request["base"])
                self.assertEqual(f.dll.unloads, [returned] if returned else [])
                self.assertIsNone(row["native_load"]["module_info"])
                self.assertEqual(f.dll.lookups, [])

    def test_loaded_pdb_path_format_or_hash_change_keeps_native_trace(self):
        cases = ((dict(loaded_pdb="definitely-missing-fixture.pdb"), "file-unavailable"),
                 (dict(after_info=lambda f: f.pdb.write_bytes(b"invalid" * 10)), "file-format-unavailable"),
                 (dict(after_info=lambda f: f.pdb.write_bytes(old.MSF7 + bytes([1]) * 32)), "module-identity-mismatch"))
        for policy, reason in cases:
            with self.subTest(reason=reason), Fixture(**policy) as f:
                row = f.run()["modules"][0]
                self.assertEqual(row["reason"], reason)
                self.assertIsNotNone(row["native_load"])
                self.assertEqual(row["native_load"]["module_info"]["pdb_binding"]["reason"], reason)
                self.assertIsNone(row["native_load"]["module_info"]["module"]["pdb_sha256"])
                self.assertEqual(f.dll.lookups, [])

    def test_local_search_refusal_does_not_count_an_image_load(self):
        with Fixture(search_fails=True) as f:
            row = f.run()["modules"][0]
            self.assertEqual(row["reason"], "session-unavailable")
            self.assertIsNotNone(row["file"]); self.assertIsNone(row["native_load"])
            self.assertEqual(f.dll.loads, [])

    def test_public_label_is_not_function_extent_or_ownership(self):
        with Fixture(symbol_size=0, symbol_tag=10) as f:
            value = f.run()
            self.assertEqual(value["summary"]["matching_pdb_symbols"], 1)
            self.assertEqual(value["summary"]["function_extents_proven"], 0)
            for key in ("ownership_proven", "root_cause_proven", "full_T34_accepted", "full_mapped_image_byte_match",
                        "mapped_backing_file_id_proven", "allocation_time_module_generation_proven"):
                self.assertIs(value["summary"][key], False)

    def test_export_virtual_outside_module_and_failed_symbol_are_unavailable(self):
        for policy in ({"symbol_flags": 0x200}, {"symbol_flags": 0x1000}, {"symbol_base": 1}, {"symbol_fails": True}):
            with self.subTest(policy=policy), Fixture(**policy) as f:
                value = f.run()
                self.assertEqual(value["modules"][0]["status"], "matching-PDB")
                self.assertEqual(value["modules"][0]["symbols"][0]["status"], "unavailable")
                self.assertEqual(value["summary"]["matching_pdb_symbols"], 0)
                self.assertEqual(f.dll.unloads, [f.request["base"]])

    def test_late_lease_change_prevents_any_retained_accepted_result(self):
        for stage in ("load", "cleanup"):
            with self.subTest(stage=stage), Fixture(**{"after_" + stage: lambda f: f.files.raw.__setitem__(0x900, 7)}) as f:
                with self.assertRaises(ValueError): f.run()
                self.assertFalse(f.output.exists())
                self.assertEqual(f.dll.unloads, [f.request["base"]])
                self.assertEqual(f.dll.calls.count("cleanup"), 1)
                self.assertFalse(f.held.closed)

    def test_unload_or_cleanup_failure_cannot_publish_prior_symbols(self):
        for key in ("unload_fails", "cleanup_fails"):
            with self.subTest(key=key), Fixture(**{key: True}) as f:
                with self.assertRaisesRegex(contract.Unavailable, "cleanup-unavailable"): f.run()
                self.assertFalse(f.output.exists())
                self.assertEqual(f.dll.calls.count("cleanup"), 1)
                self.assertFalse(f.held.closed)

    def test_deadline_before_native_and_after_blocking_call_prevents_publication(self):
        with Fixture() as f, patch.object(r.time, "monotonic_ns", return_value=
                f.manifest["phase_timestamps"]["resolver_begin_ns"] + 301_000_000_000):
            with self.assertRaisesRegex(contract.Unavailable, "time-bound"): f.run()
            f.factory.assert_not_called()
        for stage in ("find", "load", "symbol", "cleanup"):
            with self.subTest(stage=stage), Fixture() as f:
                clock = [time.monotonic_ns()]
                f.policy["after_" + stage] = lambda _: clock.__setitem__(0, clock[0] + 301_000_000_000)
                with patch.object(r.time, "monotonic_ns", side_effect=lambda: clock[0]):
                    with self.assertRaisesRegex(contract.Unavailable, "time-bound"): f.run()
                self.assertFalse(f.output.exists())
                if stage == "find": self.assertEqual(f.dll.loads, [])
                else: self.assertEqual(f.dll.unloads, [f.request["base"]])
                self.assertEqual(f.dll.calls.count("cleanup"), 1)

    def test_cache_bound_after_lookup_cannot_publish_symbols(self):
        with Fixture() as f, patch.object(old, "cache_usage", side_effect=[dict(bytes=0, files=0),
                contract.Unavailable("cache-bound")]):
            with self.assertRaisesRegex(contract.Unavailable, "cache-bound"): f.run()
            self.assertFalse(f.output.exists())
            self.assertEqual(f.dll.calls.count("cleanup"), 1)

    def test_platform_unavailable_has_no_native_calls_or_false_positive(self):
        with Fixture() as f:
            f.factory.side_effect = contract.Unavailable("platform-unavailable")
            value = f.run()
            self.assertEqual(value["summary"]["lookup_status"], "unavailable")
            self.assertEqual(value["summary"]["native_image_loads"], 0)
            self.assertEqual(f.dll.calls, [])


class PrivatePdb(unittest.TestCase):
    def test_observed_exe_imagebase_variant_keeps_distinct_hashes_and_private_scope(self):
        with Fixture(private_target="mixed", observed_imagebase=True) as f:
            record = f.held.record
            observation = record["imagebase_observation"]
            self.assertEqual(record["correspondence"], "sampled-rva-except-observed-exe-imagebase")
            self.assertNotEqual(record["disk_metadata"]["metadata_sha256"], record["module"]["metadata_sha256"])
            self.assertEqual(observation["reconstructed_metadata"]["metadata_sha256"], record["module"]["metadata_sha256"])
            self.assertEqual(observation["owned_paused_reads"], 2)
            self.assertEqual(observation["mapped_bytes_le"], [record["module"]["base"].to_bytes(8, "little").hex()] * 2)
            value = f.run()
            self.assertEqual(hashlib.sha256(f.files.raw).hexdigest(), record["file_sha256"])
            self.assertEqual(value["modules"][0]["reason"], r.PRIVATE_PDB_REASON)
            self.assertIsNone(value["modules"][0]["native_load"])
            self.assertEqual(value["modules"][1]["status"], "matching-PDB")
            self.assertEqual(f.dll.calls.count("find"), 1)

    def test_exe_imagebase_missing_changed_or_invented_observation_refused(self):
        for mode in ("missing", "mapped_read", "preferred", "reconstructed", "width", "scope"):
            with self.subTest(mode=mode), Fixture(private_target="only", observed_imagebase=True) as f:
                record = f.manifest["images"][0]
                observation = record["imagebase_observation"]
                if mode == "missing": record["imagebase_observation"] = None
                elif mode == "mapped_read": observation["mapped_bytes_le"][1] = "0" * 16
                elif mode == "preferred": observation["disk_preferred_base"] += 65536
                elif mode == "reconstructed": observation["reconstructed_metadata"]["metadata_sha256"] = "0" * 64
                elif mode == "width": observation["field_bytes"] = 8.0
                else: record["correspondence"] = "exact-sampled-rva-bytes"
                with self.assertRaises(ValueError): f.run()
                f.factory.assert_not_called()

    def test_system_dll_cannot_use_the_exe_imagebase_variant(self):
        with Fixture() as f:
            f.manifest["images"][0]["correspondence"] = "sampled-rva-except-observed-exe-imagebase"
            with self.assertRaises(ValueError): f.run()
            f.factory.assert_not_called()

    def test_private_only_never_initializes_native_or_queries_symbol_server(self):
        with Fixture(private_target="only") as f:
            value = f.run()
            self.assertEqual(value["engine"], dict(status="not-requested", reason=r.PRIVATE_PDB_REASON))
            f.factory.assert_not_called()
            self.assertEqual(f.dll.calls, [])
            row = value["modules"][0]
            self.assertEqual(row, r.private_pdb_result(f.request))
            self.assertFalse(row["pdb_lookup_performed"])
            self.assertEqual([item["pc"] for item in row["symbols"]], f.request["pcs"])
            self.assertEqual(value["summary"]["requested_pcs"], 2)
            self.assertEqual(value["summary"]["private_pdb_pcs_unavailable"], 2)
            self.assertEqual(value["summary"]["unavailable_pcs"], 2)
            self.assertEqual(value["summary"]["native_image_loads"], 0)
            self.assertEqual(value["summary"]["actual_pc_lookup_results"], 0)
            self.assertNotIn(r.PRIVATE_PDB_REASON, contract.REASONS)
            self.assertFalse(f.held.closed)

    def test_private_first_does_not_block_public_system_lookup_or_drop_denominator(self):
        with Fixture(private_target="mixed") as f:
            value = f.run()
            private, public = value["modules"]
            self.assertEqual(private["reason"], r.PRIVATE_PDB_REASON)
            self.assertIsNone(private["file"]); self.assertIsNone(private["native_load"])
            self.assertEqual(public["status"], "matching-PDB")
            self.assertEqual(f.dll.calls.count("find"), 1)
            self.assertEqual(f.dll.find_identity[1], f.request["pdb"]["age"])
            self.assertNotEqual(f.request["pdb"]["age"], f.manifest["requests"][0]["pdb"]["age"])
            self.assertEqual([load["file"].value for load in f.dll.loads], [f.system_held.handle])
            self.assertEqual([load["base"] for load in f.dll.loads], [f.request["base"]])
            self.assertEqual(f.dll.lookups, f.request["pcs"])
            self.assertEqual(value["summary"]["requested_images"], 2)
            self.assertEqual(value["summary"]["requested_pcs"], 3)
            self.assertEqual(value["summary"]["matching_pdb_symbols"], 1)
            self.assertEqual(value["summary"]["unavailable_pcs"], 2)
            self.assertEqual(value["summary"]["actual_event_pc_references"], 3)
            self.assertEqual(value["summary"]["actual_pc_lookup_results"], 1)
            self.assertEqual(value["summary"]["lookup_status"], "partial")
            self.assertEqual(f.system_files.closed, [])

    def test_private_absence_survives_unavailable_public_engine(self):
        with Fixture(private_target="mixed") as f:
            f.factory.side_effect = contract.Unavailable("sdk-unavailable")
            value = f.run()
            self.assertEqual(value["modules"][0]["reason"], r.PRIVATE_PDB_REASON)
            self.assertEqual(value["modules"][1]["reason"], "sdk-unavailable")
            self.assertEqual(value["summary"]["requested_pcs"], 3)
            self.assertEqual(value["summary"]["unavailable_pcs"], 3)
            self.assertEqual(value["summary"]["private_pdb_pcs_unavailable"], 2)
            self.assertEqual(f.dll.calls, [])

    def test_forged_private_marker_and_target_path_hash_or_role_relabel_refused(self):
        with Fixture() as f:
            f.held.record["image_role"] = f.manifest["images"][0]["image_role"] = "pinned-target-exe"
            with self.assertRaises(ValueError): f.run()
            f.factory.assert_not_called()
        for mode in ("role", "path", "target_hash", "file_hash", "capture_hash"):
            with self.subTest(mode=mode), Fixture(private_target="only") as f:
                if mode == "role":
                    f.held.record["image_role"] = f.manifest["images"][0]["image_role"] = "system-dll"
                elif mode == "path":
                    f.manifest["owned_target_image"]["path"] = "D:\\other\\pianino-neon.exe"
                    # An attacker also relabeling the actual EXE as a system
                    # module must not avoid the exact owned-target path check.
                    f.held.record["image_role"] = f.manifest["images"][0]["image_role"] = "system-dll"
                elif mode == "target_hash": f.manifest["owned_target_image"]["sha256"] = "0" * 64
                elif mode == "capture_hash": f.manifest["exe_sha256"] = "0" * 64
                else: f.held.record["file_sha256"] = f.manifest["images"][0]["file_sha256"] = "0" * 64
                with self.assertRaises(ValueError): f.run()
                f.factory.assert_not_called()

    def test_target_path_grammar_remains_local_canonical_not_generic_exe_scope(self):
        for path in ("\\\\host\\share\\pianino-neon.exe", "D:\\retained\\..\\bin\\pianino-neon.exe",
                     "D:/retained/bin/pianino-neon.exe", "D:\\retained\\bin\\other.exe"):
            with self.subTest(path=path), Fixture() as f:
                f.manifest["owned_target_image"]["path"] = path
                with self.assertRaises(ValueError): f.run()
                f.factory.assert_not_called()

    def test_private_receipt_cannot_invent_trace_search_or_lose_pc(self):
        with Fixture(private_target="only") as f:
            original = f.run()
            for mode in ("trace", "file", "search", "bool_alias", "pc", "drop", "reason"):
                with self.subTest(mode=mode):
                    value = copy.deepcopy(original); row = value["modules"][0]
                    if mode == "trace": row["native_load"] = dict(status="invented")
                    elif mode == "file": row["file"] = dict(sha256="a" * 64)
                    elif mode == "search": row["pdb_lookup_performed"] = True
                    elif mode == "bool_alias": row["pdb_lookup_performed"] = 0
                    elif mode == "pc": row["symbols"][0]["pc"] = True
                    elif mode == "drop": row["symbols"].pop()
                    else: row["reason"] = "file-unavailable"
                    with self.assertRaises(ValueError): r.validate_owned_result(f.manifest, value, f.abi)

    def test_private_lease_rechecked_before_publication_even_without_native(self):
        original = r.private_pdb_result
        with Fixture(private_target="only") as f:
            def changed(request):
                value = original(request)
                f.files.raw[0x900] ^= 1
                return value
            with patch.object(r, "private_pdb_result", side_effect=changed):
                with self.assertRaises(ValueError): f.run()
            self.assertFalse(f.output.exists())
            f.factory.assert_not_called()

    def test_private_module_cannot_be_removed_from_result_denominator(self):
        with Fixture(private_target="mixed") as f:
            value = f.run()
            value["modules"].pop(0)
            value["summary"] = r.summary_for(f.manifest, value["modules"])
            with self.assertRaises(ValueError): r.validate_owned_result(f.manifest, value, f.abi)

    def test_private_reason_cannot_suppress_a_system_dll_lookup(self):
        with Fixture() as f:
            value = f.run()
            value["modules"][0] = r.private_pdb_result(f.request)
            value["summary"] = r.summary_for(f.manifest, value["modules"])
            with self.assertRaises(ValueError): r.validate_owned_result(f.manifest, value, f.abi)


class RetainedReader(unittest.TestCase):
    def test_unavailable_reason_error_cannot_be_changed_independently_of_native_observation(self):
        with Fixture(pdb_unmatched=1) as f:
            value = f.run()
            for field, replacement in (("reason", "module-identity-mismatch"), ("win32_error", 5)):
                changed = copy.deepcopy(value); changed["modules"][0][field] = replacement
                with self.assertRaises(ValueError): r.validate_owned_result(f.manifest, changed, f.abi)
            changed = copy.deepcopy(value)
            info = changed["modules"][0]["native_load"]["module_info"]
            info["module"]["pdb_unmatched"] = False
            info["raw_bool_flags"]["pdb_unmatched"] = 0
            with self.assertRaises(ValueError): r.validate_owned_result(f.manifest, changed, f.abi)

    def test_failed_load_info_and_binding_error_are_canonically_bound(self):
        for policy in (dict(load_return=0), dict(info_fails=True), dict(loaded_pdb="missing-fixture.pdb")):
            with self.subTest(policy=policy), Fixture(**policy) as f:
                value = f.run()
                value["modules"][0]["win32_error"] ^= 1
                with self.assertRaises(ValueError): r.validate_owned_result(f.manifest, value, f.abi)

    def test_missing_trace_unload_or_binding_cannot_admit_module(self):
        for mode in ("trace", "unload", "binding", "flags", "hash"):
            with self.subTest(mode=mode), Fixture() as f:
                value = f.run(); row = value["modules"][0]
                if mode == "trace": row["native_load"] = None
                elif mode == "unload": row["native_load"]["unload"] = "pending"
                elif mode == "binding": row["native_load"]["module_info"]["pdb_binding"] = None
                elif mode == "flags":
                    row["module"]["pdb_unmatched"] = True
                    row["native_load"]["module_info"]["raw_bool_flags"]["pdb_unmatched"] = 1
                else: row["native_load"]["module_info"]["pdb_binding"]["file"]["sha256"] = "0" * 64
                with self.assertRaises(ValueError): r.validate_owned_result(f.manifest, value, f.abi)

    def test_numeric_types_cannot_substitute_bool_in_exact_native_fields(self):
        paths = (("options",), ("cooperative_elapsed_ms",), ("engine", "abi", "guid"),
                 ("modules", 0, "file", "age"), ("modules", 0, "native_load", "flags"),
                 ("modules", 0, "native_load", "returned_base"), ("modules", 0, "native_load", "info_error"),
                 ("modules", 0, "native_load", "module_info", "module", "sym_type"),
                 ("modules", 0, "native_load", "module_info", "module", "pdb_unmatched"),
                 ("modules", 0, "native_load", "module_info", "raw_bool_flags", "pdb_unmatched"))
        with Fixture() as f:
            original = f.run()
            for path in paths:
                with self.subTest(path=path):
                    value = copy.deepcopy(original); target = value
                    for key in path[:-1]: target = target[key]
                    target[path[-1]] = 0 if type(target[path[-1]]) is bool else float(target[path[-1]])
                    with self.assertRaises(ValueError): r.validate_owned_result(f.manifest, value, f.abi)

    def test_claims_engine_or_summary_cannot_promote_symbol_lookup(self):
        with Fixture() as f:
            original = f.run()
            for key in ("ownership_proven", "native_identity_enforcement_proven", "root_cause_proven",
                        "full_T34_accepted", "full_mapped_image_byte_match", "native_negative_identity_probes"):
                value = copy.deepcopy(original); value["summary"][key] = True
                with self.assertRaises(ValueError): r.validate_owned_result(f.manifest, value, f.abi)
            value = copy.deepcopy(original); value["engine"] = contract.unavailable("platform-unavailable")
            with self.assertRaises(ValueError): r.validate_owned_result(f.manifest, value, f.abi)
            value = copy.deepcopy(original); value["summary"]["matching_pdb_symbols"] = True
            with self.assertRaises(ValueError): r.validate_owned_result(f.manifest, value, f.abi)

    def test_native_trace_cannot_be_invented_for_failed_preload_search(self):
        with Fixture(search_fails=True) as f:
            value = f.run()
            value["modules"][0]["reason"] = "unmatched-symbols"
            with self.assertRaises(ValueError): r.validate_owned_result(f.manifest, value, f.abi)


if __name__ == "__main__":
    unittest.main()
