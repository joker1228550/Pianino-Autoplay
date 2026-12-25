"""Offline refusal/ABI/supervisor controls; never contact a symbol server or app."""
import copy
import ctypes as C
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest
import uuid
from unittest.mock import patch
from types import SimpleNamespace

import resolve
import symbol_receipt as r


def request():
    value = dict(base=0x10000000, size=0x10000,
                 pdb=dict(guid="12345678-1234-5678-9ABC-123456789ABC", age=1, pdb_name="demo.pdb"),
                 pcs=[0x10000030])
    return dict(id=r.request_id(value), **value)


def file_index():
    return dict(guid=request()["pdb"]["guid"], age=1, bytes=64, sha256="a" * 64, format="MSF7")


def loaded():
    return dict(base=request()["base"], size=request()["size"], guid=request()["pdb"]["guid"], age=1,
                sym_type=3, pdb_unmatched=False, dbg_unmatched=False, pdb_sha256="a" * 64)


def symbol():
    return dict(name="FixtureFunction", address=0x10000020, mod_base=request()["base"],
                size=0x20, tag=5, flags=0x800, displacement=0x10)


def wanted():
    return dict(schema="pianino.t34-symbol-requests.v1", requests=[request()],
                references=[dict(status="requested", request_id=request()["id"], pc=request()["pcs"][0])])


def lookup():
    req = request()
    return dict(schema="pianino.t34-symbol-lookup.v2", requests_sha256=r.digest(r.canonical(wanted())),
                server=r.SERVER, invade_process=False, load_anything=False, app_executed=False, cache_deleted=True,
                limits=dict(seconds=r.MAX_SECONDS, cache_bytes=r.MAX_CACHE_BYTES,
                            cache_files=r.MAX_CACHE_FILES, pdb_bytes=r.MAX_PDB_BYTES),
                engine=dict(status="completed", sdk={name: dict(bytes=1000, sha256="f" * 64)
                    for name in ("dbghelp.dll", "symsrv.dll")}, abi=resolve.layouts(), options=resolve.OPTIONS,
                    session_cleanup=True, single_thread=True),
                monitor=dict(reason=None, exit_code=0, elapsed_ms=10, cache_peak_observed=dict(bytes=64, files=1)),
                modules=[dict(id=req["id"], status="matching-PDB", file=file_index(), module=loaded(),
                    symbols=[r.accept_symbol(req, req["pcs"][0], symbol())])])


def observed_rejection(pdb=True, dbg=False, **changes):
    module = dict(loaded(), pdb_unmatched=pdb, dbg_unmatched=dbg, **changes)
    return r.rejection_observation(request(), file_index(), module,
        dict(module="demo", image="demo.pdb", loaded_image="", loaded_pdb="demo.pdb"),
        dict(pdb_unmatched=int(pdb), dbg_unmatched=int(dbg)))


def rejected_lookup(observation):
    value = lookup()
    value["modules"] = [dict(r.unavailable("unmatched-symbols", id=request()["id"]), observation=observation)]
    return value


def set_wide(info, field, value):
    buffer = getattr(info, field)
    raw = value.encode("utf-16-le") + b"\0\0"
    if len(raw) > C.sizeof(buffer):
        raise ValueError("Fixture string exceeds ABI field")
    C.memmove(C.addressof(buffer), raw, len(raw))


def abi_fixture():
    return dict(schema="pianino.t34-installed-sdk-abi.v1", target="x64",
        source=r.record(r.ROOT / "rust/progress/t34_symbols/abi_native_sdk.c"),
        compiler=dict(name="cl.exe", bytes=64, sha256="c" * 64),
        header=dict(name="dbghelp.h", bytes=64, sha256="d" * 64),
        probe=dict(name="abi_native_sdk.exe", bytes=64, sha256="e" * 64),
        values=resolve.sdk_layouts(), process_exit=0, native_probe_executed=True,
        dbghelp_api_called=False, target_app_executed=False)


def baseline_fixture(file=None):
    return dict(proof_commit="1" * 40, proof_tree="2" * 40, run_id=1, job_id=2, artifact_id=3,
        artifact_bytes=1000, artifact_sha256="3" * 64, lookup_sha256="4" * 64, data_argument="NULL",
        sdk=lookup()["engine"]["sdk"], modules=[dict(id=request()["id"], file=file or file_index())])


class NativeFixture:
    """A synthetic ABI backend; these controls never fetch or open a real PDB."""
    def __init__(self, path, policy="honor"):
        self.path, self.policy = path, policy
        self.finds, self.loads, self.lookups, self.unloads = [], [], [], []
        self.current = None

    def SymFindFileInPathW(self, handle, search, name, key, age, unused, flags, found, callback, context):
        self.finds.append((resolve.guid(key._obj), age))
        found.value = str(self.path)
        return 1

    def SymSrvGetFileIndexInfoW(self, path, info, flags):
        info._obj.guid = resolve.GUID.from_buffer_copy(uuid.UUID(request()["pdb"]["guid"]).bytes_le)
        info._obj.age = request()["pdb"]["age"]
        return 1

    def SymLoadModuleExW(self, handle, file, path, name, base, size, data, flags):
        value = data._obj
        item = C.cast(value.data, C.POINTER(resolve.ModloadIdentity)).contents
        self.current = dict(guid=resolve.guid(item.PdbGuid), age=item.PdbAge)
        self.loads.append(dict(identity=self.current.copy(), base=base, size=size, flags=flags,
                               ssize=value.ssize, ssig=value.ssig, data_size=value.size, data_flags=value.flags))
        if self.policy == "zero-negative" and self.current != r.supplied_identity(request(), "correct"):
            return 0
        return base

    def SymGetModuleInfoW64(self, handle, base, info):
        value = info._obj
        value.BaseOfImage, value.ImageSize, value.SymType = request()["base"], request()["size"], 3
        value.PdbSig70 = resolve.GUID.from_buffer_copy(uuid.UUID(request()["pdb"]["guid"]).bytes_le)
        value.PdbAge = request()["pdb"]["age"]
        wrong = self.current != r.supplied_identity(request(), "correct")
        value.PdbUnmatched = int(self.policy == "inconclusive" or wrong and self.policy == "honor")
        set_wide(value, "ModuleName", "demo")
        set_wide(value, "ImageName", str(self.path))
        set_wide(value, "LoadedImageName", str(self.path))
        set_wide(value, "LoadedPdbName", str(self.path))
        return 1

    def SymFromAddrW(self, handle, pc, delta, info):
        self.lookups.append((self.current.copy(), pc))
        value = info.contents
        name = "FixtureFunction"
        value.Address, value.ModBase, value.Size = request()["base"] + 0x20, request()["base"], 0x20
        value.Tag, value.Flags, value.NameLen = 5, 0x800, len(name)
        delta._obj.value = 0x10
        C.memmove(C.addressof(value) + resolve.SymbolInfo.Name.offset, name.encode("utf-16-le"), len(name) * 2)
        return 1

    def SymUnloadModule64(self, handle, base):
        self.unloads.append(base)
        return 0 if self.policy == "cleanup-failure" else 1


def experiment_fixture(folder, policy="honor"):
    cache = Path(folder); path = cache / "demo.pdb"; path.write_bytes(resolve.MSF7 + bytes(32))
    native = resolve.ExpectedNative.__new__(resolve.ExpectedNative)
    native.handle, native.cache, native.search, native.dll = None, cache, "explicit-fixture", NativeFixture(path, policy)
    file = dict(file_index(), **r.record(path))
    baseline = baseline_fixture(file)
    with patch.object(resolve.C, "set_last_error", create=True), patch.object(resolve.C, "get_last_error", return_value=0, create=True):
        result, control = resolve.expected_module(native, request(), baseline["modules"][0])
    value = lookup(); value["schema"] = "pianino.t34-symbol-lookup.v3"; value["modules"] = [result]
    abi = abi_fixture()
    value["experiment"] = dict(schema="pianino.t34-modload-identity-experiment.v1",
        baseline_sha256=r.digest(r.canonical(baseline)), sdk_abi_sha256=r.digest(r.canonical(abi)),
        module_search_scope="owned-local-cache", controls=[control], observed_sdk=baseline["sdk"])
    return native, value, dict(null_data_baseline=baseline), abi


class Contracts(unittest.TestCase):
    def test_fixed_windows_layouts_and_guid_byte_order(self):
        self.assertEqual(C.sizeof(resolve.FileIndex), 1608)
        self.assertEqual(resolve.FileIndex.guid.offset, 1584)
        self.assertEqual(resolve.FileIndex.age.offset, 1604)
        self.assertEqual(C.sizeof(resolve.ModuleInfo), 3264)
        self.assertEqual(resolve.ModuleInfo.CVData.offset, 1640)
        self.assertEqual(resolve.ModuleInfo.PdbSig70.offset, 3204)
        self.assertEqual(resolve.ModuleInfo.PdbAge.offset, 3220)
        self.assertEqual(C.sizeof(resolve.SymbolInfo), 88)
        self.assertEqual(resolve.SymbolInfo.Name.offset, 84)
        raw = bytes.fromhex("78563412341278569abc123456789abc")
        self.assertEqual(resolve.guid(resolve.GUID.from_buffer_copy(raw)), request()["pdb"]["guid"])

    def test_positive_matching_pdb_is_not_ownership_or_t34_acceptance(self):
        result = r.validate_lookup(wanted(), lookup())
        self.assertEqual((result["matching_pdb_modules"], result["matching_pdb_symbols"], result["function_extents_proven"]),
                         (1, 1, 1))
        self.assertFalse(result["ownership_proven"])
        self.assertFalse(result["full_T34_accepted"])
        self.assertFalse(result["allocation_time_module_generation_proven"])

    def test_file_guid_or_age_mismatch_refused(self):
        for key, value in (("guid", "87654321-1234-5678-9ABC-123456789ABC"), ("age", 2), ("age", True), ("age", 1.0)):
            with self.subTest(key=key, value=value), self.assertRaises(r.Unavailable):
                r.accept_module(request(), dict(file_index(), **{key: value}), loaded())

    def test_loaded_identity_geometry_and_numeric_substitution_refused(self):
        changes = {"guid": "87654321-1234-5678-9ABC-123456789ABC", "age": 2, "base": 0x20000000,
                   "size": 2, "pdb_sha256": "b" * 64}
        for key, value in changes.items():
            with self.subTest(key=key), self.assertRaises(r.Unavailable):
                r.accept_module(request(), file_index(), dict(loaded(), **{key: value}))
        for key in ("age", "base", "size", "sym_type"):
            with self.subTest(float_key=key), self.assertRaises(r.Unavailable):
                r.accept_module(request(), file_index(), dict(loaded(), **{key: float(loaded()[key])}))
        with self.assertRaises(r.Unavailable):
            r.accept_module(request(), file_index(), dict(loaded(), age=True))

    def test_exports_deferred_dia_virtual_and_unmatched_are_unavailable(self):
        for kind in (0, 1, 2, 4, 5, 6, 7, 8):
            with self.subTest(kind=kind), self.assertRaises(r.Unavailable):
                r.accept_module(request(), file_index(), dict(loaded(), sym_type=kind))
        for key in ("pdb_unmatched", "dbg_unmatched"):
            for value in (True, 0, 0.0):
                with self.subTest(key=key, value=value), self.assertRaises(r.Unavailable):
                    r.accept_module(request(), file_index(), dict(loaded(), **{key: value}))

    def test_zero_size_public_label_and_large_displacement_never_prove_extent(self):
        for changes in (dict(size=0), dict(tag=10), dict(size=0x10), dict(size=0xfffffff0)):
            result = r.accept_symbol(request(), request()["pcs"][0], dict(symbol(), **changes))
            self.assertEqual(result["status"], "matching-PDB-symbol")
            self.assertFalse(result["extent_proven"])
        item = dict(symbol(), address=request()["base"], size=0, displacement=0x30)
        self.assertFalse(r.accept_symbol(request(), request()["pcs"][0], item)["extent_proven"])

    def test_symbol_export_flags_and_invalid_pc_or_address_refused(self):
        for changes in (dict(flags=0x200), dict(flags=0x400), dict(flags=0x1000), dict(mod_base=0),
                        dict(address=0x10000031), dict(address=0), dict(displacement=15), dict(name="x\ny"),
                        dict(name="x" * 513), dict(size=True), dict(mod_base=float(request()["base"]))):
            with self.subTest(changes=changes), self.assertRaises(r.Unavailable):
                r.accept_symbol(request(), request()["pcs"][0], dict(symbol(), **changes))
        with self.assertRaises(r.Unavailable):
            r.accept_symbol(request(), request()["base"] + request()["size"], symbol())

    def test_request_span_duplicate_guid_name_and_age_bounds(self):
        bad = [dict(request(), pcs=[request()["base"] + request()["size"]]),
               dict(request(), pcs=request()["pcs"] * 2), dict(request(), size=True)]
        for changes in (dict(age=True), dict(guid=request()["pdb"]["guid"].lower()), dict(pdb_name="../demo.pdb")):
            bad.append(dict(request(), pdb=dict(request()["pdb"], **changes)))
        for row in bad:
            with self.subTest(row=row), self.assertRaises(ValueError):
                r.requests([row])
        with self.assertRaises(ValueError):
            r.requests([request(), request()])

    def test_missing_engine_limits_monitor_or_sdk_refused(self):
        for key in ("engine", "monitor", "limits"):
            value = lookup(); del value[key]
            with self.subTest(key=key), self.assertRaises(ValueError):
                r.validate_lookup(wanted(), value)
        for changes in (dict(options=resolve.OPTIONS | 0x40), dict(options=float(resolve.OPTIONS)),
                        dict(sdk={}), dict(abi={}), dict(single_thread=False), dict(session_cleanup=False)):
            value = lookup(); value["engine"].update(changes)
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                r.validate_lookup(wanted(), value)

    def test_engine_unavailable_cannot_retain_matching_modules(self):
        value = lookup(); value["engine"] = r.unavailable("sdk-unavailable")
        with self.assertRaises(ValueError):
            r.validate_lookup(wanted(), value)
        value["modules"] = [r.unavailable("sdk-unavailable", id=request()["id"])]
        self.assertEqual(r.validate_lookup(wanted(), value)["unavailable_pcs"], 1)

    def test_timeout_cache_and_child_failure_are_all_unavailable(self):
        for reason in ("time-bound", "cache-bound", "child-unavailable"):
            value = lookup()
            value["monitor"].update(reason=reason, exit_code=-9)
            value["engine"] = r.unavailable(reason)
            value["modules"] = [r.unavailable(reason, id=request()["id"])]
            self.assertEqual(r.validate_lookup(wanted(), value)["matching_pdb_symbols"], 0)
            value["modules"][0]["reason"] = "file-unavailable"
            with self.assertRaises(ValueError):
                r.validate_lookup(wanted(), value)

    def test_missing_extra_pc_or_claim_drift_refused(self):
        for mutation in (lambda v: v["modules"].clear(), lambda v: v["modules"][0]["symbols"].clear(),
                         lambda v: v["modules"][0]["symbols"].append(v["modules"][0]["symbols"][0]),
                         lambda v: v["modules"][0]["symbols"][0].update(ownership_proven=True),
                         lambda v: v.update(requests_sha256="b" * 64), lambda v: v.update(cache_deleted=False)):
            value = lookup(); mutation(value)
            with self.assertRaises(ValueError):
                r.validate_lookup(wanted(), value)

    def test_duplicate_json_and_nonfinite_refused(self):
        for raw in (b'{"age":1,"age":2}', b'{"age":NaN}', b'{"age":Infinity}'):
            with self.assertRaises(ValueError):
                r.parse(raw)

    def test_environment_removes_inherited_symbol_paths_and_tokens(self):
        with patch.dict(os.environ, {"_NT_SYMBOL_PATH": "elsewhere", "_NT_ALT_SYMBOL_PATH": "x", "DBGHELP_LOG": "x",
                                     "SYMSRV_PROXY": "x", "PYTHONPATH": "x", "GH_TOKEN": "fixture"}):
            value = resolve.sanitized_environment()
            self.assertFalse(any(k.upper().startswith(("_NT_", "DBGHELP", "SYMSRV")) for k in value))
            self.assertNotIn("PYTHONPATH", value)
            self.assertNotIn("GH_TOKEN", value)
            self.assertEqual(value["PYTHONDONTWRITEBYTECODE"], "1")

    def test_cache_path_format_and_size_refusal(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); cache = root / "cache"; cache.mkdir()
            file = cache / "demo.pdb"; file.write_bytes(resolve.MSF7 + bytes(32))
            self.assertEqual(resolve.cached_file(file, cache, "demo.pdb")["bytes"], 64)
            other = root / "demo.pdb"; other.write_bytes(file.read_bytes())
            with self.assertRaises(r.Unavailable):
                resolve.cached_file(other, cache, "demo.pdb")
            file.write_bytes(b"Portable PDB" + bytes(40))
            with self.assertRaises(r.Unavailable):
                resolve.cached_file(file, cache, "demo.pdb")
            file.write_bytes(b"x")
            with self.assertRaises(r.Unavailable):
                resolve.cached_file(file, cache, "demo.pdb")

    def test_normalized_temp_prefix_accepts_ordinary_owned_cache(self):
        # Model the OS returning a canonical spelling for an ordinary temp
        # prefix. No symlink privilege or availability of 8.3 names is assumed.
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            original, canonical = root / "temp-alias/cache", root / "canonical/cache"
            for cache in (original, canonical):
                cache.mkdir(parents=True)
                (cache / "demo.pdb").write_bytes(resolve.MSF7 + bytes(32))
            before = Path.resolve
            mapping = {original: canonical, original / "demo.pdb": canonical / "demo.pdb"}
            def normalized(path, strict=False):
                return before(mapping.get(path, path), strict=strict)
            with patch.object(Path, "resolve", normalized):
                self.assertEqual(resolve.cached_file(original / "demo.pdb", original, "demo.pdb")["bytes"], 64)

    def test_reparse_inside_canonical_cache_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            cache = Path(folder); nested = cache / "nested"; nested.mkdir()
            file = nested / "demo.pdb"; file.write_bytes(resolve.MSF7 + bytes(32))
            original = Path.lstat
            def changed(path):
                value = original(path)
                if path == nested:
                    return SimpleNamespace(st_mode=value.st_mode, st_size=value.st_size, st_file_attributes=0x400)
                return value
            with patch.object(Path, "lstat", changed), self.assertRaisesRegex(r.Unavailable, "file-outside-cache"):
                resolve.cached_file(file, cache, "demo.pdb")

    def test_owned_cache_root_reparse_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            cache = Path(folder); file = cache / "demo.pdb"; file.write_bytes(resolve.MSF7 + bytes(32))
            original = Path.lstat
            def changed(path):
                value = original(path)
                if path == cache:
                    return SimpleNamespace(st_mode=value.st_mode, st_size=value.st_size, st_file_attributes=0x400)
                return value
            with patch.object(Path, "lstat", changed), self.assertRaisesRegex(r.Unavailable, "file-outside-cache"):
                resolve.cached_file(file, cache, "demo.pdb")

    def test_actual_bounded_child_timeout_and_cache_limit(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); cache = root / "cache"; cache.mkdir()
            command = [sys.executable, "-c", "import time; time.sleep(20)"]
            result = resolve.supervise(command, root, cache, timeout=0.05)
            self.assertEqual(result["reason"], "time-bound")
            self.assertLess(result["elapsed_ms"], 5000)
            (cache / "oversize").write_bytes(bytes(8193))
            with patch.object(resolve, "MAX_CACHE_BYTES", 8192):
                result = resolve.supervise(command, root, cache, timeout=1)
            self.assertEqual(result["reason"], "cache-bound")

    def test_actual_ctypes_file_index_mismatch_stops_before_load(self):
        with tempfile.TemporaryDirectory() as folder:
            cache = Path(folder); file = cache / "demo.pdb"; file.write_bytes(resolve.MSF7 + bytes(32))
            class Api:
                def SymFindFileInPathW(self, handle, search, name, key, age, unused, flags, found, callback, context):
                    self.args = (resolve.guid(key._obj), age, unused, flags)
                    found.value = str(file)
                    return 1

                def SymSrvGetFileIndexInfoW(self, path, info, flags):
                    info._obj.guid = resolve.GUID.from_buffer_copy(uuid.UUID(request()["pdb"]["guid"]).bytes_le)
                    info._obj.age = 2
                    return 1
            native = resolve.Native.__new__(resolve.Native)
            native.cache, native.handle, native.search, native.dll = cache, None, "fixture", Api()
            with self.assertRaisesRegex(r.Unavailable, "file-index-mismatch"):
                native.find(request())
            self.assertEqual(native.dll.args, (request()["pdb"]["guid"], 1, 0, 8))

    def test_symbol_server_offline_is_unavailable_without_fallback(self):
        class Api:
            def SymFindFileInPathW(self, *args): return 0
        native = resolve.Native.__new__(resolve.Native)
        native.handle, native.search, native.dll = None, "fixture", Api()
        with patch.object(resolve.C, "get_last_error", return_value=12029, create=True):
            with self.assertRaises(r.Unavailable) as caught:
                native.find(request())
        self.assertEqual((caught.exception.reason, caught.exception.error), ("file-unavailable", 12029))

    def test_actual_ctypes_direct_load_rejects_export_type_and_unloads(self):
        class Api:
            def SymLoadModuleExW(self, handle, file, path, name, base, size, data, flags):
                self.args = (base, size, flags)
                return base
            def SymGetModuleInfoW64(self, handle, base, info):
                info._obj.SymType = 4
                return 1
            def SymUnloadModule64(self, handle, base):
                self.unloaded = base
                return 1
        native = resolve.Native.__new__(resolve.Native)
        native.handle, native.dll = None, Api()
        with self.assertRaisesRegex(r.Unavailable, "symbol-type-unavailable"):
            native.load(Path("demo.pdb"), request(), file_index())
        self.assertEqual(native.dll.args, (request()["base"], request()["size"], 0))
        self.assertEqual(native.dll.unloaded, request()["base"])

    def test_module_cleanup_runs_after_pc_lookup_failure(self):
        class Backend:
            def find(self, req): return None, file_index()
            def load(self, path, req, file): return loaded()
            def symbol(self, req, pc): raise r.Unavailable("symbol-unavailable", 487)
            def unload(self, req): self.unloaded = True
        native = Backend()
        result = resolve.resolve_module(native, request())
        self.assertTrue(native.unloaded)
        self.assertEqual(result["symbols"][0], r.unavailable("symbol-unavailable", 487, pc=request()["pcs"][0]))

    def test_real_pins_and_terminal_producer_mutations(self):
        pin = r.pins(r.read(r.ROOT / r.PIN_FILE)); c = pin["capture"]
        value = dict(schema="pianino.t34-symbol-producer.v1", repository=pin["repository"],
            run=dict(id=c["run_id"], run_attempt=1, head_sha=c["commit"], tree_id=c["tree"],
                status="completed", conclusion="success", path=c["workflow_path"], repository=pin["repository"],
                head_repository=pin["repository"]),
            jobs=[dict(id=i, name=name, status="completed", conclusion="success")
                  for i, name in ((1, "controls"), (c["native_job_id"], "native"), (3, "readback"))],
            artifact=dict(id=c["artifact_id"], name=c["artifact_name"], size_in_bytes=c["artifact_bytes"],
                digest="sha256:" + c["artifact_sha256"], expired=False,
                workflow_run=dict(id=c["run_id"], head_sha=c["commit"])))
        r.producer(value, pin)
        for mutation in (lambda v: v["run"].update(status="in_progress"),
                         lambda v: v["run"].update(run_attempt=True),
                         lambda v: v["artifact"].update(id=float(c["artifact_id"])),
                         lambda v: v["artifact"]["workflow_run"].update(head_sha="0" * 40),
                         lambda v: v["jobs"][2].update(conclusion="skipped"),
                         lambda v: v["jobs"].append(v["jobs"][1])):
            changed = copy.deepcopy(value); mutation(changed)
            with self.assertRaises(ValueError):
                r.producer(changed, pin)

    def test_collect_uses_only_exact_same_checkpoint_event_pcs(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); sidecars = root / "module-identities"; sidecars.mkdir()
            req = request()
            mapped = dict(pc=req["pcs"][0], status="metadata-bound", module_base=req["base"], rva=0x30, pdb=req["pdb"])
            metadata = dict(status="complete", allocation_time_module_generation_proven=False,
                phases=[dict(phase="settled_50", event_records=[dict(stack=[mapped])])])
            module = dict(base=req["base"], size=req["size"], path=r"C:\Windows\System32\demo.dll",
                          status="observed", codeview=dict(status="rsds", **req["pdb"]))
            path = sidecars / "09-settled_50.json"
            r.write(path, dict(identity=dict(modules=[module])))
            index = dict(entries=[dict(ordinal=9, phase="settled_50", file=path.name, **r.record(path))])
            r.write(sidecars / "index.json", index)
            result = r.collect(metadata, root)
            self.assertEqual(result["requests"], [req])
            self.assertEqual(result["references"][0]["module"], "demo.dll")
            changed = copy.deepcopy(metadata)
            changed["phases"][0]["event_records"][0]["stack"][0]["pdb"]["age"] = 2
            with self.assertRaisesRegex(ValueError, "RSDS"):
                r.collect(changed, root)
            path.write_bytes(path.read_bytes() + b" ")
            with self.assertRaisesRegex(ValueError, "bytes changed"):
                r.collect(metadata, root)

    def test_missing_or_unavailable_metadata_never_requests_symbols(self):
        with tempfile.TemporaryDirectory() as folder:
            with self.assertRaises(ValueError):
                r.collect(dict(status="unavailable", allocation_time_module_generation_proven=False), Path(folder))
            for value in ([], [dict(request(), pcs=[])], [dict(request(), id="0" * 64)]):
                with self.assertRaises(ValueError):
                    r.requests(value)

    def test_unmatched_observation_keeps_each_flag_without_acceptance(self):
        for pdb, dbg, expected in ((True, False, "PdbUnmatched"), (False, True, "DbgUnmatched"),
                                   (True, True, "PdbUnmatched+DbgUnmatched")):
            observation = observed_rejection(pdb, dbg)
            result = r.validate_lookup(wanted(), rejected_lookup(observation))
            self.assertEqual(result["unmatched_subtypes"], {expected: 1})
            self.assertEqual((result["matching_pdb_symbols"], result["unavailable_pcs"], result["rejected_module_observations"]),
                             (0, 1, 1))
            self.assertEqual(observation["unmatched_subtype"], expected)
            self.assertFalse(observation["accepted"])
            self.assertFalse(observation["symbol_lookup_performed"])
            with self.assertRaisesRegex(r.Unavailable, "unmatched-symbols"):
                r.accept_module(request(), file_index(), observation["loaded_module"])

    def test_rejected_loaded_identity_differences_are_observed_not_promoted(self):
        observation = observed_rejection(guid="00000000-0000-0000-0000-000000000000", age=0,
                                          base=0, size=0, pdb_sha256="b" * 64)
        self.assertTrue(all(value is False for value in observation["loaded_comparisons"].values()))
        result = r.validate_lookup(wanted(), rejected_lookup(observation))
        self.assertEqual(result["lookup_status"], "unavailable")
        self.assertEqual(result["matching_pdb_modules"], 0)
        self.assertFalse(result["ownership_proven"])

    def test_unmatched_observation_missing_extra_or_claim_drift_refused(self):
        value = lookup(); value["modules"] = [r.unavailable("unmatched-symbols", id=request()["id"])]
        with self.assertRaises(ValueError):
            r.validate_lookup(wanted(), value)
        for mutation in (lambda v: v.update(accepted=True), lambda v: v.update(symbol_lookup_performed=True),
                         lambda v: v.update(unmatched_subtype="DbgUnmatched"),
                         lambda v: v["loaded_comparisons"].update(guid=False),
                         lambda v: v["image_names"].update(loaded_image=r"C:\private\demo.dll"),
                         lambda v: v.update(symbols=[]), lambda v: v.pop("raw_bool_flags")):
            observation = observed_rejection(); mutation(observation)
            with self.subTest(observation=observation), self.assertRaises(ValueError):
                r.validate_lookup(wanted(), rejected_lookup(observation))

    def test_rejection_raw_bool_and_numeric_types_are_strict(self):
        original = observed_rejection()
        for change in (("raw_bool_flags", "pdb_unmatched", True), ("raw_bool_flags", "pdb_unmatched", 0),
                       ("loaded_module", "age", 1.0), ("loaded_module", "base", True),
                       ("loaded_module", "sym_type", 4), ("file_index", "age", 2),
                       ("file_index", "bytes", 64.0)):
            observation = copy.deepcopy(original); observation[change[0]][change[1]] = change[2]
            with self.subTest(change=change), self.assertRaises(ValueError):
                r.validate_lookup(wanted(), rejected_lookup(observation))

    def test_rejected_derived_fields_preserve_json_boolean_types(self):
        for key in ("accepted", "symbol_lookup_performed", "ownership_proven"):
            observation = observed_rejection(); observation[key] = 0
            with self.subTest(key=key), self.assertRaises(ValueError):
                r.validate_lookup(wanted(), rejected_lookup(observation))
        for key in ("guid", "age", "base", "size", "pdb_sha256"):
            for number in (1, 1.0):
                observation = observed_rejection(); observation["loaded_comparisons"][key] = number
                with self.subTest(key=key, number=number), self.assertRaises(ValueError):
                    r.validate_lookup(wanted(), rejected_lookup(observation))

    def test_module_info_image_fields_are_basename_only(self):
        info = resolve.ModuleInfo()
        set_wide(info, "ModuleName", "demo")
        set_wide(info, "ImageName", r"C:\cache\GUID1\demo.pdb")
        set_wide(info, "LoadedPdbName", r"C:\private-folder\demo.pdb")
        self.assertEqual(resolve.image_names(info), dict(module="demo", image="demo.pdb", loaded_image="", loaded_pdb="demo.pdb"))
        set_wide(info, "LoadedImageName", "bad\nname.dll")
        self.assertIsNone(resolve.image_names(info)["loaded_image"])

    def test_actual_ctypes_unmatched_observation_saved_before_unload(self):
        with tempfile.TemporaryDirectory() as folder:
            cache = Path(folder); path = cache / "demo.pdb"; path.write_bytes(resolve.MSF7 + bytes(32))
            req = request()
            class Api:
                def SymLoadModuleExW(self, *args): return req["base"]
                def SymGetModuleInfoW64(self, handle, base, info):
                    value = info._obj
                    value.BaseOfImage, value.ImageSize, value.SymType = req["base"], req["size"], 3
                    value.PdbSig70 = resolve.GUID.from_buffer_copy(uuid.UUID(req["pdb"]["guid"]).bytes_le)
                    value.PdbAge, value.PdbUnmatched, value.DbgUnmatched = 1, 1, 0
                    set_wide(value, "ModuleName", "demo")
                    set_wide(value, "ImageName", str(path))
                    set_wide(value, "LoadedPdbName", str(path))
                    return 1
                def SymUnloadModule64(self, handle, base):
                    self.unloaded = base
                    return 1
            native = resolve.Native.__new__(resolve.Native)
            native.handle, native.dll, native.cache = None, Api(), cache
            file = dict(file_index(), **r.record(path))
            with self.assertRaisesRegex(r.Unavailable, "unmatched-symbols") as caught:
                native.load(path, req, file)
            self.assertEqual(native.dll.unloaded, req["base"])
            failure = resolve.module_failure(req, caught.exception)
            observed = failure["observation"]
            self.assertEqual(observed["file_index"], file)
            self.assertEqual(observed["raw_bool_flags"], dict(pdb_unmatched=1, dbg_unmatched=0))
            self.assertEqual(observed["image_names"]["loaded_pdb"], "demo.pdb")
            self.assertTrue(all(observed["loaded_comparisons"].values()))
            value = lookup(); value["modules"] = [failure]
            self.assertEqual(r.validate_lookup(wanted(), value)["matching_pdb_symbols"], 0)


class ExpectedIdentity(unittest.TestCase):
    def test_installed_sdk_contract_includes_exact_modload_structs_and_macro(self):
        value = abi_fixture(); r.sdk_abi(value)
        source = (r.ROOT / "rust/progress/t34_symbols/abi_native_sdk.c").read_text()
        emitted = re.findall(r'\\"([A-Za-z0-9_.]+)\\":', source)
        self.assertEqual(len(emitted), len(set(emitted)))
        self.assertEqual(set(emitted), set(resolve.sdk_layouts()))
        self.assertEqual((C.sizeof(resolve.ModloadData), C.sizeof(resolve.ModloadIdentity)), (24, 20))
        self.assertEqual([getattr(resolve.ModloadData, n).offset for n in ("ssize", "ssig", "data", "size", "flags")],
                         [0, 4, 8, 16, 20])
        self.assertEqual(resolve.ModloadIdentity.PdbAge.offset, 16)
        self.assertEqual(value["values"]["DBHHEADER_PDBGUID.constant"], 3)
        for key, bad in (("DBHHEADER_PDBGUID.constant", 2), ("MODLOAD_DATA.data.offset", 4),
                         ("IMAGEHLP_MODULEW64.PdbUnmatched.offset", 3228), ("WCHAR.sizeof", 4)):
            changed = copy.deepcopy(value); changed["values"][key] = bad
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "ABI mismatch"):
                r.sdk_abi(changed)

    def test_sdk_probe_claim_and_source_drift_refused(self):
        for mutate in (lambda v: v.update(native_probe_executed=1), lambda v: v.update(process_exit=True),
                       lambda v: v.update(dbghelp_api_called=True), lambda v: v.update(target_app_executed=True),
                       lambda v: v["source"].update(sha256="0" * 64),
                       lambda v: v["values"].update({"MODLOAD_DATA.sizeof": 24.0})):
            value = abi_fixture(); mutate(value)
            with self.assertRaises(ValueError):
                r.sdk_abi(value)

    def test_native_controls_change_only_data_and_precede_positive_pc_lookup(self):
        original = copy.deepcopy(request())
        with tempfile.TemporaryDirectory() as folder:
            native, value, pin, abi = experiment_fixture(folder)
            summary = r.validate_experiment(wanted(), value, pin, abi)
            self.assertEqual(native.dll.finds, [(original["pdb"]["guid"], original["pdb"]["age"])])
            self.assertEqual([v["identity"] for v in native.dll.loads],
                             [r.supplied_identity(original, n) for n in ("wrong-guid", "wrong-age", "correct")])
            self.assertTrue(all(v["base"] == original["base"] and v["size"] == original["size"] and
                (v["flags"], v["ssize"], v["ssig"], v["data_size"], v["data_flags"]) == (0, 24, 3, 20, 0)
                for v in native.dll.loads))
            self.assertEqual(native.dll.unloads, [original["base"]] * 3)
            self.assertEqual(native.dll.lookups, [(r.supplied_identity(original, "correct"), original["pcs"][0])])
            self.assertEqual(summary["api_experiment_status"], "positive-module-admitted")
            self.assertEqual((summary["native_negative_calls"], summary["native_negative_refusals"],
                              summary["matching_pdb_symbols"]), (2, 2, 1))
            self.assertFalse(summary["native_identity_enforcement_proven"])
            self.assertFalse(summary["full_T34_accepted"])
        self.assertEqual(request(), original)

    def test_native_wrong_data_acceptance_blocks_all_positive_symbol_calls(self):
        with tempfile.TemporaryDirectory() as folder:
            native, value, pin, abi = experiment_fixture(folder, "ignore")
            summary = r.validate_experiment(wanted(), value, pin, abi)
            self.assertEqual((len(native.dll.loads), len(native.dll.unloads)), (3, 3))
            self.assertEqual(native.dll.lookups, [])
            self.assertEqual(value["modules"][0]["reason"], "identity-control-accepted")
            self.assertEqual((summary["native_negative_unexpected_acceptances"], summary["matching_pdb_symbols"]), (2, 0))
            self.assertEqual(summary["api_experiment_status"], "blocked-negative-acceptance")

    def test_native_correct_identity_still_unmatched_is_inconclusive(self):
        with tempfile.TemporaryDirectory() as folder:
            native, value, pin, abi = experiment_fixture(folder, "inconclusive")
            summary = r.validate_experiment(wanted(), value, pin, abi)
            self.assertEqual(native.dll.lookups, [])
            self.assertEqual(summary["api_experiment_status"], "inconclusive")
            self.assertEqual(summary["positive_data_admissions"], 0)
            self.assertEqual(summary["unmatched_subtypes"], {"PdbUnmatched": 1})

    def test_final_refusal_is_bound_to_actual_positive_trial_flags_and_error(self):
        with tempfile.TemporaryDirectory() as folder:
            _, value, pin, abi = experiment_fixture(folder, "inconclusive")
            changed = copy.deepcopy(value)
            control = changed["experiment"]["controls"][0]
            old = changed["modules"][0]["observation"]
            other = dict(old["loaded_module"], pdb_unmatched=False, dbg_unmatched=True)
            changed["modules"][0]["observation"] = r.rejection_observation(request(), control["file"], other,
                old["image_names"], dict(pdb_unmatched=0, dbg_unmatched=1))
            with self.assertRaisesRegex(ValueError, "refusal observation"):
                r.validate_experiment(wanted(), changed, pin, abi)
            changed = copy.deepcopy(value); changed["modules"][0]["win32_error"] = 487
            with self.assertRaisesRegex(ValueError, "refusal observation"):
                r.validate_experiment(wanted(), changed, pin, abi)
        with tempfile.TemporaryDirectory() as folder:
            _, value, pin, abi = experiment_fixture(folder, "ignore")
            value["modules"][0]["win32_error"] = 487
            with self.assertRaisesRegex(ValueError, "refusal observation"):
                r.validate_experiment(wanted(), value, pin, abi)

    def test_native_load_refusal_has_no_invented_module_info(self):
        with tempfile.TemporaryDirectory() as folder:
            native, value, pin, abi = experiment_fixture(folder, "zero-negative")
            summary = r.validate_experiment(wanted(), value, pin, abi)
            self.assertEqual(native.dll.unloads, [request()["base"]])
            self.assertEqual(summary["native_negative_calls"], 2)
            for trial in value["experiment"]["controls"][0]["trials"][:2]:
                self.assertEqual(trial["load_return"], 0)
                self.assertIsNone(trial["observation"])
                self.assertEqual(trial["unload"], "not-needed")

    def test_negative_native_call_or_pc_claim_cannot_be_omitted_or_forged(self):
        with tempfile.TemporaryDirectory() as folder:
            _, value, pin, abi = experiment_fixture(folder)
            for mutate in (lambda t: t.update(native_load_called=False), lambda t: t.update(native_load_called=1),
                           lambda t: t.update(symbol_lookup_performed=True), lambda t: t.update(unload="not-needed"),
                           lambda t: t["data"].update(ssig=3.0), lambda t: t["supplied_identity"].update(age=3)):
                changed = copy.deepcopy(value); mutate(changed["experiment"]["controls"][0]["trials"][0])
                with self.assertRaises(ValueError):
                    r.validate_experiment(wanted(), changed, pin, abi)
            changed = copy.deepcopy(value); changed["experiment"]["controls"][0]["trials"].pop(0)
            with self.assertRaises(ValueError):
                r.validate_experiment(wanted(), changed, pin, abi)

    def test_trial_raw_types_derived_comparisons_and_guard_drift_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            _, value, pin, abi = experiment_fixture(folder)
            for mutate in (lambda t: t["observation"]["raw_bool_flags"].update(pdb_unmatched=True),
                           lambda t: t["observation"]["loaded_module"].update(age=1.0),
                           lambda t: t["observation"]["supplied_comparisons"].update(guid=0),
                           lambda t: t["observation"]["captured_comparisons"].update(guid=1),
                           lambda t: t["observation"]["image_names"].update(image="C:\\private\\demo.pdb"),
                           lambda t: t.update(admission=dict(status="accepted"))):
                changed = copy.deepcopy(value); mutate(changed["experiment"]["controls"][0]["trials"][0])
                with self.assertRaises(ValueError):
                    r.validate_experiment(wanted(), changed, pin, abi)

    def test_baseline_guid_age_hash_or_sdk_drift_never_same_input(self):
        with tempfile.TemporaryDirectory() as folder:
            _, value, pin, abi = experiment_fixture(folder)
            for mutate in (lambda p: p["modules"][0]["file"].update(age=2),
                           lambda p: p["modules"][0]["file"].update(sha256="b" * 64),
                           lambda p: p["sdk"]["dbghelp.dll"].update(sha256="0" * 64),
                           lambda p: p["modules"].append(p["modules"][0])):
                changed = copy.deepcopy(pin); mutate(changed["null_data_baseline"])
                with self.assertRaises(ValueError):
                    r.validate_experiment(wanted(), value, changed, abi)

    def test_unavailable_engine_cannot_invent_native_control_completion(self):
        with tempfile.TemporaryDirectory() as folder:
            _, value, pin, abi = experiment_fixture(folder, "inconclusive")
            value["engine"] = r.unavailable("platform-unavailable")
            value["modules"] = [r.unavailable("platform-unavailable", id=request()["id"])]
            with self.assertRaisesRegex(ValueError, "invented native controls"):
                r.validate_experiment(wanted(), value, pin, abi)
            value["experiment"]["controls"] = copy.deepcopy(value["modules"])
            value["experiment"]["observed_sdk"] = None
            summary = r.validate_experiment(wanted(), value, pin, abi)
            self.assertEqual(summary["native_negative_calls"], 0)
            self.assertEqual(summary["api_experiment_status"], "inconclusive")

    def test_sdk_drift_must_retain_actual_different_hashes(self):
        with tempfile.TemporaryDirectory() as folder:
            _, value, pin, abi = experiment_fixture(folder, "inconclusive")
            value["engine"] = r.unavailable("baseline-sdk-drift")
            value["modules"] = [r.unavailable("baseline-sdk-drift", id=request()["id"])]
            value["experiment"]["controls"] = copy.deepcopy(value["modules"])
            with self.assertRaisesRegex(ValueError, "lacks observed"):
                r.validate_experiment(wanted(), value, pin, abi)
            value["experiment"]["observed_sdk"] = copy.deepcopy(value["experiment"]["observed_sdk"])
            value["experiment"]["observed_sdk"]["dbghelp.dll"]["sha256"] = "d" * 64
            summary = r.validate_experiment(wanted(), value, pin, abi)
            self.assertEqual(summary["matching_pdb_symbols"], 0)
            self.assertEqual(summary["native_negative_calls"], 0)

    def test_child_sdk_drift_prevents_all_find_and_load_calls(self):
        reference = baseline_fixture()
        observed = copy.deepcopy(reference["sdk"]); observed["dbghelp.dll"]["sha256"] = "b" * 64
        class Backend:
            sdk = observed
            closed = False
            def find(self, req): raise AssertionError("SDK drift reached a PDB fetch")
            def load(self, *args): raise AssertionError("SDK drift reached native load")
            def close(self): self.closed = True
        native = Backend()
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); cache = root / "cache"; cache.mkdir(); output = root / "child.json"
            with patch.object(resolve, "ExpectedNative", return_value=native):
                resolve.expected_child(wanted(), reference, cache, output)
            value = r.read(output)
            self.assertEqual(value["engine"], r.unavailable("baseline-sdk-drift"))
            self.assertEqual(value["modules"], value["controls"])
            self.assertEqual(value["observed_sdk"], observed)
            self.assertTrue(native.closed)

    def test_native_module_search_is_owned_cache_only_and_failures_cleanup(self):
        class Function:
            def __init__(self, action): self.action = action
            def __call__(self, *args): return self.action(*args)
        with tempfile.TemporaryDirectory() as folder:
            cache = Path(folder).resolve()
            for extra in ("", ";C:\\elsewhere"):
                calls = []
                def initialize(native, folder):
                    native.cache, native.handle, native.started = folder, None, True
                    native.search = "srv*explicit-fixture*" + r.SERVER
                    def set_path(handle, value):
                        calls.append(("set", value)); return 1
                    def get_path(handle, buffer, length):
                        buffer.value = str(folder) + extra; return 1
                    def cleanup(handle):
                        calls.append(("cleanup",)); return 1
                    native.dll = SimpleNamespace(SymSetSearchPathW=Function(set_path),
                        SymGetSearchPathW=Function(get_path), SymCleanup=Function(cleanup))
                with patch.object(resolve.Native, "__init__", initialize), \
                        patch.object(resolve.C, "get_last_error", return_value=0, create=True):
                    if extra:
                        with self.assertRaisesRegex(r.Unavailable, "session-unavailable"):
                            resolve.ExpectedNative(cache)
                        self.assertEqual(calls[-1], ("cleanup",))
                    else:
                        native = resolve.ExpectedNative(cache)
                        self.assertEqual(calls, [("set", str(cache))])
                        self.assertEqual(native.search, "srv*explicit-fixture*" + r.SERVER)
                        native.close()

    def test_baseline_file_drift_refused_before_native_trials_not_counted_as_control(self):
        with tempfile.TemporaryDirectory() as folder:
            cache = Path(folder); path = cache / "demo.pdb"; path.write_bytes(resolve.MSF7 + bytes(32))
            native = resolve.ExpectedNative.__new__(resolve.ExpectedNative)
            native.handle, native.cache, native.search, native.dll = None, cache, "fixture", NativeFixture(path)
            with self.assertRaisesRegex(r.Unavailable, "baseline-pdb-drift"):
                resolve.expected_module(native, request(), baseline_fixture()["modules"][0])
            self.assertEqual(len(native.dll.finds), 1)
            self.assertEqual(native.dll.loads, [])
            self.assertEqual(native.dll.lookups, [])

    def test_native_unload_failure_stops_experiment(self):
        with tempfile.TemporaryDirectory() as folder:
            with self.assertRaisesRegex(r.Unavailable, "cleanup-unavailable"):
                experiment_fixture(folder, "cleanup-failure")

    def test_guid_age_control_mutations_are_valid_and_distinct_at_boundaries(self):
        for guid in ("00000000-0000-0000-0000-000000000001", "FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF"):
            for age in (1, 0xffffffff):
                req = request(); req["pdb"].update(guid=guid, age=age)
                g, a = r.supplied_identity(req, "wrong-guid"), r.supplied_identity(req, "wrong-age")
                self.assertNotEqual(g["guid"], guid); self.assertEqual(g["age"], age)
                self.assertNotEqual(a["age"], age); self.assertEqual(a["guid"], guid)
                self.assertTrue(r.identity(dict(g, pdb_name="demo.pdb")))
                self.assertTrue(r.identity(dict(a, pdb_name="demo.pdb")))


class SourceBinding(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        def git(*args):
            return subprocess.run(["git", "-C", str(self.root), *args], capture_output=True, check=True).stdout.decode().strip()
        self.git = git
        git("init", "-q"); git("config", "user.name", "Fixture"); git("config", "user.email", "fixture@example.invalid")
        git("config", "core.autocrlf", "false")
        (self.root / ".gitignore").write_text("shadow.py\n")
        (self.root / "old-source").write_text("bound source\n")
        git("add", "."); git("commit", "-qm", "capture fixture")
        self.pin = dict(capture=dict(commit=git("rev-parse", "HEAD"), tree=git("rev-parse", "HEAD^{tree}")))
        for name in r.FILES:
            file = self.root / name; file.parent.mkdir(parents=True, exist_ok=True); file.write_text("bound proof\n")
        git("add", "."); git("commit", "-qm", "proof fixture")
        self.head = git("rev-parse", "HEAD")

    def test_exact_source_positive(self):
        self.assertEqual(len(r.source_binding(self.root, self.pin, self.head)["files"]), 6)

    def test_staged_and_unstaged_drift_refused(self):
        file = self.root / r.FILES[2]; file.write_text("drift\n")
        with self.assertRaisesRegex(ValueError, "Dirty"):
            r.source_binding(self.root, self.pin, self.head)
        self.git("add", r.FILES[2])
        with self.assertRaisesRegex(ValueError, "Dirty"):
            r.source_binding(self.root, self.pin, self.head)

    def test_untracked_and_ignored_import_shadow_refused(self):
        file = self.root / "extra.py"; file.write_text("# fixture\n")
        with self.assertRaisesRegex(ValueError, "Untracked"):
            r.source_binding(self.root, self.pin, self.head)
        file.unlink()
        file = self.root / "rust/progress/t34_symbols/shadow.py"; file.write_text("# fixture\n")
        with self.assertRaisesRegex(ValueError, "Ignored"):
            r.source_binding(self.root, self.pin, self.head)

    def test_changed_capture_source_cannot_hide_in_new_head(self):
        (self.root / "old-source").write_text("changed capture\n")
        self.git("add", "."); self.git("commit", "-qm", "changed source fixture")
        with self.assertRaisesRegex(ValueError, "unexpected files"):
            r.source_binding(self.root, self.pin, self.git("rev-parse", "HEAD"))


if __name__ == "__main__":
    unittest.main()
