"""Post-exit matching-PDB lookup using borrowed same-process image handles.

The collector owns and closes every image handle. This module never reopens an
image path, transfers a handle, starts a child, or executes an image. The outer
worker Job supplies the hard deadline; the original cache limits also apply.
Sampled RVA correspondence, including the explicitly observed EXE ImageBase
variant, is not full image or allocation-generation identity. A matching public
symbol is not automatically a calling function.
"""
import ctypes as C
import os
from pathlib import Path, PureWindowsPath
import re
import stat
import sys
import threading
import time

ROOT = Path(__file__).resolve().parents[3]
for folder in ("t34_htrace", "t34_symbols"):
    sys.path.insert(0, str(ROOT / "rust/progress" / folder))

import resolve as legacy
import symbol_receipt as contract
from binding import EXE_SHA
from disk_identity import MAX_FILES, local_path, same, snapshot_valid, validate_correspondence

SCHEMA = "pianino.t34-owned-image.symbols.v1"
MANIFEST = "pianino.t34-owned-image.manifest.v1"
FILE_SCHEMA = "pianino.t34-owned-image.file.v1"
SHA = re.compile(r"[0-9a-f]{64}")
COMMIT = re.compile(r"[0-9a-f]{40}")
PHASE_KEYS = ("resources_completed_ns", "terminal_identity_ns", "qd_completed_ns",
              "target_exit_ns", "resolver_begin_ns")
PRIVATE_PDB_REASON = "private-pdb-not-provided"


def need(value, message):
    if not value:
        raise ValueError(message)


def identity_record(value, maximum=1 << 30):
    need(type(value) is dict and set(value) == {"bytes", "sha256"}
         and contract.integer(value["bytes"], 1, maximum) and type(value["sha256"]) is str
         and SHA.fullmatch(value["sha256"]), "Retained identity record differs")


def digest(value):
    return contract.digest(contract.canonical(value))


def validate_manifest(value, *, live=False):
    keys = {"schema", "proof_commit", "product_commit", "run_id", "run_attempt", "pid", "capture_nonce",
            "exe_sha256", "worker_pid", "supervisor_pid", "job", "resource_samples_complete",
            "resource_sample_count", "normal_detach", "target_exit_code", "client_exited", "phase_timestamps",
            "requests", "images", "references", "capture_refs", "source", "invocation", "owned_target_image"}
    need(type(value) is dict and set(value) == keys and value["schema"] == MANIFEST,
         "Complete owned-image manifest required")
    for key in ("proof_commit", "product_commit"):
        need(type(value[key]) is str and COMMIT.fullmatch(value[key]), "Manifest commit differs")
    for key in ("run_id", "run_attempt"):
        need(contract.integer(value[key], 1, (1 << 63) - 1), "Manifest run integer differs")
    for key in ("pid", "worker_pid", "supervisor_pid"):
        need(contract.integer(value[key], 1, 0xffffffff), "Manifest process integer differs")
    need(len({value[k] for k in ("pid", "worker_pid", "supervisor_pid")}) == 3,
         "Target, worker and supervisor must differ")
    need(type(value["capture_nonce"]) is str and re.fullmatch(r"[0-9a-f]{32}", value["capture_nonce"])
         and type(value["exe_sha256"]) is str and value["exe_sha256"] == EXE_SHA, "Fresh capture identity absent")
    target = value["owned_target_image"]
    need(type(target) is dict and set(target) == {"path", "sha256"}
         and type(target["path"]) is str and 0 < len(target["path"]) <= 4096
         and not any(ord(c) < 32 for c in target["path"]) and PureWindowsPath(target["path"]).is_absolute()
         and PureWindowsPath(target["path"]).name.casefold() == "pianino-neon.exe"
         and type(target["sha256"]) is str and target["sha256"] == EXE_SHA,
         "Exact retained owned target image required")
    local_path(target["path"])
    need(same(value["job"], dict(assigned_before_start=True, kill_on_close=True))
         and value["resource_samples_complete"] is True and type(value["resource_sample_count"]) is int
         and value["resource_sample_count"] == 50 and value["normal_detach"] is True
         and type(value["target_exit_code"]) is int and value["target_exit_code"] == 0
         and value["client_exited"] is True, "Resource samples/detach/normal exit incomplete")
    times = value["phase_timestamps"]
    # Consecutive real Windows clock readings can share one tick. The collector
    # source and hash-bound lifecycle JSONL retain strict event ordinals; do not
    # manufacture elapsed time or reject their otherwise valid causal order.
    need(type(times) is dict and set(times) == set(PHASE_KEYS)
         and all(contract.integer(times[k], 1, (1 << 63) - 1) for k in PHASE_KEYS)
         and all(times[a] <= times[b] for a, b in zip(PHASE_KEYS, PHASE_KEYS[1:])),
         "Resource, identity, qd, exit and resolver ordering differs")
    need(same(value["invocation"], dict(adapter="module_capture.workload-subclass", worker_job_added=True,
                                      zero_instrumentation_influence_claimed=False)), "Capture adapter scope differs")
    source = value["source"]
    need(type(source) is dict and source.get("schema") == "pianino.t34-owned-image.source.v1"
         and source.get("commit") == value["proof_commit"], "Manifest source closure differs")
    rows = contract.requests(value["requests"])
    images = value["images"]
    need(type(images) is list and len(images) == len(rows) <= MAX_FILES, "Complete bounded leased-image set required")
    for request, image in zip(rows, images, strict=True):
        validate_image_record(request, image, target)
    refs = value["references"]
    need(type(refs) is list and 0 < len(refs) <= contract.MAX_REFERENCES, "Bounded actual Event references required")
    by_id = {r["id"]: r for r in rows}
    observed = {r["id"]: set() for r in rows}
    for ref in refs:
        need(type(ref) is dict and set(ref) == {"request_id", "pc", "phase", "ordinal", "frame_sha256",
                                               "handle_slot", "allocation_context"}
             and type(ref["request_id"]) is str and ref["request_id"] in by_id
             and contract.integer(ref["pc"], 1, (1 << 64) - 1)
             and ref["pc"] in by_id[ref["request_id"]]["pcs"]
             and contract.integer(ref["handle_slot"], 1, (1 << 64) - 1)
             and contract.integer(ref["ordinal"], 1, 99) and type(ref["phase"]) is str
             and re.fullmatch(r"[a-z0-9_]+", ref["phase"])
             and type(ref["frame_sha256"]) is str and SHA.fullmatch(ref["frame_sha256"]),
             "Actual Event reference differs")
        context = ref["allocation_context"]
        need(type(context) is dict and set(context) == {"thread_id", "process_id"}
             and contract.integer(context["thread_id"], 1, 0xffffffff)
             and type(context["process_id"]) is int and context["process_id"] == value["pid"],
             "Event allocation process differs")
        observed[ref["request_id"]].add(ref["pc"])
    need(all(sorted(observed[r["id"]]) == r["pcs"] for r in rows), "PC without actual Event evidence")
    capture = value["capture_refs"]
    need(type(capture) is dict and set(capture) == {"frames", "module_index", "arm", "capture_result",
                                                  "terminal_frame", "terminal_sidecar", "lifecycle"},
         "Capture evidence closure differs")
    for key in ("frames", "module_index", "arm", "capture_result", "terminal_sidecar", "lifecycle"):
        identity_record(capture[key], 64 << 20)
    terminal = capture["terminal_frame"]
    need(type(terminal) is dict and set(terminal) == {"ordinal", "phase", "file", "bytes", "sha256"}
         and contract.integer(terminal["ordinal"], 1, 99) and terminal["phase"] == "detach"
         and type(terminal["file"]) is str and re.fullmatch(r"[A-Za-z0-9_.-]{1,180}", terminal["file"]),
         "Fresh terminal frame differs")
    identity_record({k: terminal[k] for k in ("bytes", "sha256")}, 64 << 20)
    need(len(contract.canonical(value)) <= contract.MAX_OUTPUT_BYTES, "Manifest byte bound")
    if live:
        need(threading.current_thread() is threading.main_thread(), "DbgHelp requires the sole worker thread")
        need(os.getpid() == value["worker_pid"] and os.getppid() == value["supervisor_pid"],
             "Image leases cannot move to another process")
        for key, env in (("run_id", "GITHUB_RUN_ID"), ("run_attempt", "GITHUB_RUN_ATTEMPT")):
            raw = os.environ.get(env, "")
            need(re.fullmatch(r"[1-9][0-9]*", raw) is not None and int(raw) == value[key], "Fresh CI run differs")
        need(os.environ.get("GITHUB_SHA") == value["proof_commit"], "Fresh CI source differs")
        need(time.monotonic_ns() >= times["resolver_begin_ns"], "Resolver timestamp lies in the future")
    return rows


def validate_image_record(request, value, target):
    keys = {"schema", "status", "request_id", "module", "file", "file_sha256", "mapped_path_nt", "disk_metadata",
            "section_table_sha256", "correspondence", "read_only", "share_write", "share_delete", "handle_inheritable",
            "same_held_handle_required", "leaf_reparse_refused", "all_ancestor_reparse_absence_proven",
            "full_mapped_image_byte_match", "mapped_backing_file_id_proven", "allocation_time_module_generation_proven",
            "image_file_copied", "image_role", "imagebase_observation"}
    need(type(value) is dict and set(value) == keys and value["schema"] == FILE_SCHEMA
         and value["status"] == "observed" and value["request_id"] == request["id"], "Held image record differs")
    module = value["module"]
    need(type(module) is dict and module.get("status") == "observed" and type(module.get("path")) is str
         and 0 < len(module["path"]) <= 4096 and "\0" not in module["path"]
         and type(module.get("base")) is type(module.get("size")) is int
         and module["base"] == request["base"] and module["size"] == request["size"]
         and module["codeview"]["status"] == "rsds"
         and same({k: module["codeview"][k] for k in ("guid", "age", "pdb_name")}, request["pdb"]),
         "Captured request and leased image differ")
    snapshot_valid(value["file"])
    need(type(value["file_sha256"]) is str and SHA.fullmatch(value["file_sha256"])
         and type(value["section_table_sha256"]) is str and SHA.fullmatch(value["section_table_sha256"])
         and type(value["mapped_path_nt"]) is str
         and value["mapped_path_nt"].casefold() == value["file"]["final_path_nt"].casefold(),
         "Disk and fresh mapped metadata correspondence differs")
    need(all(value[k] is True for k in
         ("read_only", "same_held_handle_required", "leaf_reparse_refused")) and all(value[k] is False for k in
         ("share_write", "share_delete", "handle_inheritable", "all_ancestor_reparse_absence_proven",
          "full_mapped_image_byte_match", "mapped_backing_file_id_proven", "allocation_time_module_generation_proven",
          "image_file_copied")), "Image correspondence scope or handle contract differs")
    # The role is derived from the single captured target path and full file
    # hash. A marker alone cannot convert a system DLL into a private image.
    if module["path"].casefold() == target["path"].casefold():
        need(value["image_role"] == "pinned-target-exe" and value["file_sha256"] == target["sha256"] == EXE_SHA,
             "Pinned target image path/hash/role differs")
    else:
        need(value["image_role"] == "system-dll" and PureWindowsPath(module["path"]).suffix.casefold() == ".dll"
             and value["file_sha256"] != EXE_SHA, "Only system DLLs or the exact retained target image are allowed")
    validate_correspondence(value, module)


def validate_leases(held_images, manifest):
    need(type(held_images) is tuple and len(held_images) == len(manifest["images"]), "Full same-process image leases required")
    handles = set()
    for held, image in zip(held_images, manifest["images"], strict=True):
        need(type(held.handle) is int and 0 < held.handle < (1 << 64) - 1 and held.handle not in handles
             and held.closed is False and type(held.path) is str and held.path == image["module"]["path"]
             and same(held.record, image), "Borrowed handle/path/record changed")
        handles.add(held.handle)
        recheck(held)


def recheck(held):
    expected = dict(file=held.record["file"], file_sha256=held.record["file_sha256"], same_held_handle=True)
    need(same(held.recheck(), expected), "Held image identity or bytes changed")


def failure(value, reasons=None):
    need(type(value) is dict and set(value) == {"status", "reason", "win32_error"}
         and value["status"] == "unavailable" and type(value["reason"]) is str
         and value["reason"] in contract.REASONS
         and contract.integer(value["win32_error"], 0, 0xffffffff)
         and (reasons is None or value["reason"] in reasons), "Unavailable observation differs")
    return value


class Deadline:
    """Cooperative deadline; the collector Job interrupts a blocked native call."""
    def __init__(self, start_ns):
        self.start_ns = start_ns

    def check(self):
        elapsed = time.monotonic_ns() - self.start_ns
        if not 0 <= elapsed <= contract.MAX_SECONDS * 1_000_000_000:
            raise contract.Unavailable("time-bound")
        return elapsed // 1_000_000


def fresh_cache(cache, output):
    info = cache.lstat()
    need(stat.S_ISDIR(info.st_mode) and not stat.S_ISLNK(info.st_mode)
         and not getattr(info, "st_file_attributes", 0) & 0x400 and not any(cache.iterdir()),
         "Fresh ordinary owned symbol cache required")
    root, retained = cache.resolve(strict=True), output.parent.resolve(strict=True)
    need(not root.is_relative_to(retained) and not retained.is_relative_to(root),
         "Disposable cache must be outside retained artifact tree")
    need(not output.exists() and not output.is_symlink(), "Lookup output already exists")


class ImageNative(legacy.Native):
    def __init__(self, cache, deadline):
        self.deadline = deadline
        deadline.check()
        try:
            super().__init__(cache)
            deadline.check()
        except BaseException:
            if getattr(self, "started", False):
                self.close()
            raise

    def find(self, request):
        self.deadline.check()
        value = super().find(request)
        self.deadline.check()
        return value

    def symbol(self, request, pc):
        self.deadline.check()
        value = super().symbol(request, pc)
        self.deadline.check()
        return value

    def local_pdb_search(self, path):
        self.deadline.check()
        need(path.parent.resolve(strict=True).is_relative_to(self.cache), "PDB search escaped owned cache")
        for name, args in (("SymSetSearchPathW", [C.c_void_p, C.c_wchar_p]),
                           ("SymGetSearchPathW", [C.c_void_p, C.c_wchar_p, legacy.U32])):
            function = getattr(self.dll, name)
            function.argtypes, function.restype = args, legacy.BOOL
        search = str(path.parent.resolve(strict=True))
        need(not any(c in search for c in "*;\r\n"), "Invalid local PDB directory")
        if not self.dll.SymSetSearchPathW(self.handle, search):
            raise contract.Unavailable("session-unavailable", C.get_last_error())
        found = C.create_unicode_buffer(32768)
        if (not self.dll.SymGetSearchPathW(self.handle, found, len(found))
                or any(c in found.value for c in "*;\r\n")
                or Path(found.value).resolve(strict=True) != path.parent.resolve(strict=True)):
            raise contract.Unavailable("session-unavailable", C.get_last_error())
        self.deadline.check()

    def load_image(self, held, request, pdb_path, file):
        self.local_pdb_search(pdb_path)
        recheck(held)
        trace = dict(schema="pianino.t34-owned-image.native-load.v1", held_hfile_supplied=True,
            image_name_source="same-held-module-path", data_argument="NULL", flags=0,
            returned_base=0, last_error_after_load=0, info_error=0, module_info=None, unload="not-needed")
        loaded = 0
        try:
            self.deadline.check()
            C.set_last_error(0)
            loaded = self.dll.SymLoadModuleExW(self.handle, C.c_void_p(held.handle), held.path, None,
                                              request["base"], request["size"], None, 0)
            trace["returned_base"], trace["last_error_after_load"] = loaded, C.get_last_error()
            trace["unload"] = "pending" if loaded else "not-needed"
            self.deadline.check()
            if loaded == request["base"]:
                info = legacy.ModuleInfo()
                info.SizeOfStruct = C.sizeof(info)
                C.set_last_error(0)
                if self.dll.SymGetModuleInfoW64(self.handle, request["base"], C.byref(info)):
                    value = dict(base=info.BaseOfImage, size=info.ImageSize, guid=legacy.guid(info.PdbSig70), age=info.PdbAge,
                                 sym_type=info.SymType, pdb_unmatched=bool(info.PdbUnmatched),
                                 dbg_unmatched=bool(info.DbgUnmatched), pdb_sha256=None)
                    observed = dict(module=value, image_names=legacy.image_names(info),
                        raw_bool_flags=dict(pdb_unmatched=info.PdbUnmatched, dbg_unmatched=info.DbgUnmatched),
                        pdb_binding=None)
                    trace["module_info"] = observed
                    self.deadline.check()
                    if info.SymType == 3:
                        try:
                            actual_path = Path(legacy.wide(info.LoadedPdbName))
                            if actual_path.resolve(strict=True) != pdb_path.resolve(strict=True):
                                raise contract.Unavailable("module-identity-mismatch")
                            actual = legacy.cached_file(actual_path, self.cache, request["pdb"]["pdb_name"])
                            if not same(actual, {k: file[k] for k in ("bytes", "sha256")}):
                                raise contract.Unavailable("module-identity-mismatch")
                            value["pdb_sha256"] = actual["sha256"]
                            observed["pdb_binding"] = dict(status="bound", file=file)
                        except contract.Unavailable as error:
                            observed["pdb_binding"] = contract.unavailable(error.reason, error.error)
                        except (OSError, UnicodeError) as error:
                            observed["pdb_binding"] = contract.unavailable("file-unavailable", getattr(error, "winerror", 0) or 0)
                else:
                    trace["info_error"] = C.get_last_error()
            self.deadline.check()
            admission = native_admission(request, file, trace, pending=True)
            if admission["status"] == "unavailable":
                raise contract.Unavailable(admission["reason"], admission["win32_error"])
            return trace["module_info"]["module"], trace
        except BaseException as error:
            if loaded and not self.dll.SymUnloadModule64(self.handle, loaded):
                raise contract.Unavailable("cleanup-unavailable", C.get_last_error()) from error
            trace["unload"] = "completed" if loaded else "not-needed"
            if isinstance(error, contract.Unavailable):
                error.image_trace = trace
            raise


def resolve_one(native, held, request):
    trace = None
    file = None
    try:
        path, file = native.find(request)
        module, trace = native.load_image(held, request, path, file)
        try:
            symbols = []
            for pc in request["pcs"]:
                try:
                    symbols.append(native.symbol(request, pc))
                except contract.Unavailable as error:
                    if error.reason in {"time-bound", "cache-bound", "cleanup-unavailable"}:
                        raise
                    symbols.append(contract.unavailable(error.reason, error.error, pc=pc))
            return dict(id=request["id"], status="matching-PDB", file=file, module=module,
                        symbols=symbols, native_load=trace)
        finally:
            native.unload(request)
            trace["unload"] = "completed"
    except contract.Unavailable as error:
        if error.reason in {"time-bound", "cache-bound", "cleanup-unavailable"}:
            raise
        trace = getattr(error, "image_trace", trace)
        if trace is not None:
            refusal = native_admission(request, file, trace)
            need(same(refusal, contract.unavailable(error.reason, error.error)), "Native refusal drift")
        return contract.unavailable(error.reason, error.error, id=request["id"], file=file, native_load=trace)
    except (OSError, UnicodeError) as error:
        # File errors after a load are caught and recorded in pdb_binding.
        # An unexpected later error must not erase a native call observation.
        need(trace is None, "Unexpected file error after native image admission")
        return contract.unavailable("file-unavailable", getattr(error, "winerror", 0) or 0,
                                    id=request["id"], file=file, native_load=None)
    finally:
        recheck(held)


def validate_native_trace(request, file, trace, *, pending=False):
    need(type(trace) is dict and set(trace) == {"schema", "held_hfile_supplied", "image_name_source", "data_argument",
         "flags", "returned_base", "last_error_after_load", "info_error", "module_info", "unload"}
         and trace["schema"] == "pianino.t34-owned-image.native-load.v1" and trace["held_hfile_supplied"] is True
         and trace["image_name_source"] == "same-held-module-path" and trace["data_argument"] == "NULL"
         and type(trace["flags"]) is int and trace["flags"] == 0
         and contract.integer(trace["returned_base"], 0, (1 << 64) - 1)
         and contract.integer(trace["last_error_after_load"], 0, 0xffffffff)
         and contract.integer(trace["info_error"], 0, 0xffffffff)
         and trace["unload"] == (("pending" if pending else "completed") if trace["returned_base"] else "not-needed"),
         "Native hFile load receipt differs")
    observed = trace["module_info"]
    if trace["returned_base"] != request["base"]:
        need(observed is None and trace["info_error"] == 0, "Failed native load invented ModuleInfo")
        return
    if observed is None:
        return
    need(trace["info_error"] == 0 and type(observed) is dict
         and set(observed) == {"module", "image_names", "raw_bool_flags", "pdb_binding"},
         "ModuleInfo after failed image load")
    module, names, flags = (observed[k] for k in ("module", "image_names", "raw_bool_flags"))
    need(type(module) is dict and set(module) == {"base", "size", "guid", "age", "sym_type",
         "pdb_unmatched", "dbg_unmatched", "pdb_sha256"}
         and contract.integer(module["base"], 0, (1 << 64) - 1)
         and all(contract.integer(module[k], 0, 0xffffffff) for k in ("size", "age", "sym_type"))
         and type(module["guid"]) is str and re.fullmatch(r"[0-9A-F]{8}(-[0-9A-F]{4}){3}-[0-9A-F]{12}", module["guid"])
         and type(module["pdb_unmatched"]) is bool and type(module["dbg_unmatched"]) is bool
         and (module["pdb_sha256"] is None or type(module["pdb_sha256"]) is str and SHA.fullmatch(module["pdb_sha256"])),
         "Native loaded module types differ")
    need(type(flags) is dict and set(flags) == {"pdb_unmatched", "dbg_unmatched"}
         and all(contract.integer(flags[k], -(1 << 31), (1 << 31) - 1) and bool(flags[k]) == module[k] for k in flags),
         "Native loaded BOOL differs")
    need(type(names) is dict and set(names) == {"module", "image", "loaded_image", "loaded_pdb"}
         and all(n is None or type(n) is str and contract.image_basename(n) == n for n in names.values()),
         "Native image name must be basename-only")
    binding = observed["pdb_binding"]
    if module["sym_type"] != 3:
        need(binding is None and module["pdb_sha256"] is None, "Non-PDB module invented PDB binding")
    elif type(binding) is dict and binding.get("status") == "bound":
        need(set(binding) == {"status", "file"} and same(binding["file"], file)
             and module["pdb_sha256"] == file["sha256"], "Loaded PDB hash or index differs")
    else:
        failure(binding, {"module-identity-mismatch", "file-outside-cache", "file-size-bound",
                          "file-format-unavailable", "file-unavailable"})
        need(module["pdb_sha256"] is None, "Refused PDB binding invented verified hash")


def native_admission(request, file, trace, *, pending=False):
    """One derivation shared by the producer and independent retained reader."""
    validate_native_trace(request, file, trace, pending=pending)
    if trace["returned_base"] != request["base"]:
        return contract.unavailable("module-load-unavailable", trace["last_error_after_load"])
    if trace["module_info"] is None:
        return contract.unavailable("module-info-unavailable", trace["info_error"])
    observed = trace["module_info"]
    module, binding = observed["module"], observed["pdb_binding"]
    if module["sym_type"] != 3:
        return contract.unavailable("symbol-type-unavailable")
    if binding["status"] == "unavailable":
        return binding
    try:
        contract.accept_module(request, file, module)
    except contract.Unavailable as error:
        return contract.unavailable(error.reason, error.error)
    return dict(status="accepted")


def private_pdb_result(request):
    """No private PDB is provided; never query Microsoft's server for this row.

This reason belongs only to the new owned-image schema. It does not extend the
old public-PDB reason set or bypass either legacy admission function.
"""
    status = dict(status="unavailable", reason=PRIVATE_PDB_REASON, win32_error=0)
    return dict(id=request["id"], **status, file=None, native_load=None, pdb_lookup_performed=False,
                symbols=[dict(pc=pc, **status) for pc in request["pcs"]])


def summary_for(manifest, modules):
    count = sum(len(r["pcs"]) for r in manifest["requests"])
    symbols = [symbol for row in modules for symbol in row.get("symbols", [])]
    matched = sum(symbol["status"] == "matching-PDB-symbol" for symbol in symbols)
    return dict(lookup_status="complete" if matched == count else "partial" if matched else "unavailable",
        requested_images=len(manifest["requests"]), requested_pcs=count,
        actual_event_pc_references=len(manifest["references"]),
        native_image_loads=sum(row["native_load"] is not None for row in modules),
        actual_pc_lookup_results=sum(len(row["symbols"]) for row in modules if row["status"] == "matching-PDB"),
        matching_pdb_modules=sum(row["status"] == "matching-PDB" for row in modules),
        matching_pdb_symbols=matched, unavailable_pcs=count - matched,
        function_extents_proven=sum(symbol.get("extent_proven", False) for symbol in symbols),
        private_pdb_images_unavailable=sum(image["image_role"] == "pinned-target-exe" for image in manifest["images"]),
        private_pdb_pcs_unavailable=sum(len(request["pcs"]) for request, image in
            zip(manifest["requests"], manifest["images"], strict=True) if image["image_role"] == "pinned-target-exe"),
        native_negative_identity_probes=0, native_identity_enforcement_proven=False,
        full_mapped_image_byte_match=False, mapped_backing_file_id_proven=False,
        allocation_time_module_generation_proven=False, ownership_proven=False, root_cause_proven=False,
        full_T34_accepted=False, diagnostic_only=True)


def validate_owned_result(manifest, value, sdk_abi):
    rows = validate_manifest(manifest)
    contract.sdk_abi(sdk_abi, ROOT)
    need(type(value) is dict and set(value) == {"schema", "manifest_sha256", "sdk_abi_sha256", "server", "options",
         "lookup_after_resource_samples_and_exit", "same_process_borrowed_handles", "image_reopened_by_resolver",
         "data_argument", "limits", "cooperative_elapsed_ms", "engine", "modules", "summary"}
         and value["schema"] == SCHEMA and value["manifest_sha256"] == digest(manifest)
         and value["sdk_abi_sha256"] == digest(sdk_abi) and value["server"] == contract.SERVER
         and type(value["options"]) is int and value["options"] == legacy.OPTIONS
         and value["lookup_after_resource_samples_and_exit"] is True
         and value["same_process_borrowed_handles"] is True and value["image_reopened_by_resolver"] is False
         and value["data_argument"] == "NULL", "Owned image lookup context differs")
    need(same(value["limits"], dict(cooperative_seconds=contract.MAX_SECONDS, external_owner_job_bound=True,
        cache_bytes=contract.MAX_CACHE_BYTES, cache_files=contract.MAX_CACHE_FILES, pdb_bytes=contract.MAX_PDB_BYTES))
        and contract.integer(value["cooperative_elapsed_ms"], 0, contract.MAX_SECONDS * 1000),
        "Owned image lookup bounds differ")
    modules, engine = value["modules"], value["engine"]
    need(type(modules) is list and len(modules) == len(rows) and type(engine) is dict,
         "Owned image lookup module count or engine differs")
    if engine["status"] == "unavailable":
        failure(engine, {"platform-unavailable", "sdk-unavailable", "session-unavailable"})
        need(same(modules, [private_pdb_result(request) if image["image_role"] == "pinned-target-exe"
            else dict(id=request["id"], file=None, native_load=None, **engine)
            for request, image in zip(rows, manifest["images"], strict=True)]),
             "Unavailable engine invented image symbols")
    elif engine["status"] == "not-requested":
        need(same(engine, dict(status="not-requested", reason=PRIVATE_PDB_REASON))
             and all(image["image_role"] == "pinned-target-exe" for image in manifest["images"]),
             "Public image request omitted its symbol engine")
    else:
        need(set(engine) == {"status", "sdk", "abi", "session_cleanup", "single_thread"}
             and engine["status"] == "completed" and engine["session_cleanup"] is True
             and engine["single_thread"] is True and same(engine["abi"], legacy.layouts()),
             "Image DbgHelp engine/ABI differs")
        contract.sdk_records(engine["sdk"])
    for request, row, image in zip(rows, modules, manifest["images"], strict=True):
        need(type(row) is dict and row["id"] == request["id"], "Image lookup request differs")
        if image["image_role"] == "pinned-target-exe":
            need(same(row, private_pdb_result(request)), "Private PDB absence/PC coverage invented a lookup")
            continue
        file, trace = row["file"], row["native_load"]
        if file is not None:
            contract.pdb_file(file)
            need(same({k: file[k] for k in ("guid", "age")}, {k: request["pdb"][k] for k in ("guid", "age")}),
                 "Indexed PDB differs from captured image")
        if trace is not None:
            need(file is not None, "Native image load lacks independent PDB index")
            admission = native_admission(request, file, trace)
        if row["status"] == "unavailable":
            need(set(row) == {"id", "status", "reason", "win32_error", "file", "native_load"},
                 "Unavailable image invented symbols")
            refusal = failure({k: row[k] for k in ("status", "reason", "win32_error")})
            if trace is not None:
                need(same(refusal, admission), "Unavailable reason/error differs from native observation")
            elif engine["status"] != "unavailable":
                allowed = {"session-unavailable", "file-unavailable"} if file is not None else {
                    "file-unavailable", "file-index-unavailable", "file-index-mismatch", "file-format-unavailable",
                    "file-outside-cache", "file-size-bound"}
                failure(refusal, allowed)
            continue
        need(set(row) == {"id", "status", "file", "module", "symbols", "native_load"}
             and row["status"] == "matching-PDB" and file is not None and trace is not None
             and trace["returned_base"] == request["base"] and trace["module_info"] is not None
             and same(row["module"], trace["module_info"]["module"])
             and same(admission, dict(status="accepted")), "Admitted image observation differs")
        contract.accept_module(request, file, row["module"])
        need(type(row["symbols"]) is list and len(row["symbols"]) == len(request["pcs"]), "Missing image PC lookup")
        for pc, symbol in zip(request["pcs"], row["symbols"], strict=True):
            need(type(symbol) is dict and type(symbol["pc"]) is int and symbol["pc"] == pc, "Image PC differs")
            if symbol["status"] == "unavailable":
                need(set(symbol) == {"pc", "status", "reason", "win32_error"}, "Unavailable image PC invented symbol")
                failure({k: symbol[k] for k in ("status", "reason", "win32_error")},
                        {"symbol-unavailable", "symbol-invalid", "export-or-virtual-symbol"})
            else:
                raw = {k: symbol[k] for k in ("name", "address", "mod_base", "size", "tag", "flags", "displacement")}
                need(same(symbol, contract.accept_symbol(request, pc, raw)), "Image symbol range/classification differs")
    summary = summary_for(manifest, modules)
    need(same(value["summary"], summary), "Owned image summary or claim differs")
    return summary


def resolve_owned_images(held_images, manifest, output, *, cache, sdk_abi):
    rows = validate_manifest(manifest, live=True)
    deadline = Deadline(manifest["phase_timestamps"]["resolver_begin_ns"])
    deadline.check()
    validate_leases(held_images, manifest)
    contract.sdk_abi(sdk_abi, ROOT)
    fresh_cache(cache, output)
    deadline.check()
    native = None
    try:
        if any(image["image_role"] == "system-dll" for image in manifest["images"]):
            native = ImageNative(cache, deadline)
        modules = []
        for held, request in zip(held_images, rows, strict=True):
            deadline.check()
            legacy.cache_usage(cache)
            if held.record["image_role"] == "pinned-target-exe":
                recheck(held)
                modules.append(private_pdb_result(request))
            else:
                need(native is not None, "Public image request lacks symbol engine")
                modules.append(resolve_one(native, held, request))
            deadline.check()
        legacy.cache_usage(cache)
        if native is not None:
            native.close()
            engine = dict(status="completed", sdk=native.sdk, abi=native.abi, session_cleanup=True, single_thread=True)
        else:
            engine = dict(status="not-requested", reason=PRIVATE_PDB_REASON)
    except contract.Unavailable as error:
        # An interrupted/unclean session must never publish its prior symbols.
        # The owning worker records that failure and closes all leased handles.
        if native is not None or error.reason not in {"platform-unavailable", "sdk-unavailable", "session-unavailable"}:
            raise
        modules = [private_pdb_result(request) if image["image_role"] == "pinned-target-exe"
            else contract.unavailable(error.reason, error.error, id=request["id"], file=None, native_load=None)
            for request, image in zip(rows, manifest["images"], strict=True)]
        engine = contract.unavailable(error.reason, error.error)
    finally:
        if native is not None:
            native.close()
    validate_leases(held_images, manifest)
    elapsed = deadline.check()
    result = dict(schema=SCHEMA, manifest_sha256=digest(manifest), sdk_abi_sha256=digest(sdk_abi), server=contract.SERVER,
        options=legacy.OPTIONS, lookup_after_resource_samples_and_exit=True, same_process_borrowed_handles=True,
        image_reopened_by_resolver=False, data_argument="NULL",
        limits=dict(cooperative_seconds=contract.MAX_SECONDS, external_owner_job_bound=True,
                    cache_bytes=contract.MAX_CACHE_BYTES, cache_files=contract.MAX_CACHE_FILES,
                    pdb_bytes=contract.MAX_PDB_BYTES), cooperative_elapsed_ms=elapsed, engine=engine, modules=modules)
    result["summary"] = summary_for(manifest, modules)
    validate_owned_result(manifest, result, sdk_abi)
    contract.write(output, result)
    return result
