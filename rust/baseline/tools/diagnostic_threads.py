"""Read-only, sample-scoped thread/GUI observations of one retained process.

No thread is suspended, messaged, injected, or retained between samples. A
missing thread is not an observed exit. A start PC's Toolhelp range and disk
image digest are observations, not proof of the loaded bytes or call cause.
"""
import ctypes as C
from ctypes import wintypes as W
import hashlib
import json
import os
from pathlib import Path
import time

MAX_ENUMERATED = 65536
MAX_THREADS = 512
MAX_MODULES = 512
MAX_IMAGE = 128 * 1024 * 1024
SCOPE = dict(thread_handles="query-and-synchronize; one sample only",
    thread_inventory="Toolhelp; owner PID filter before OpenThread",
    gui="GetGUIThreadInfo; exact live TID; no target messages",
    start_pc="NtQueryInformationThread class 9; dynamically resolved",
    modules="Toolhelp reported ranges plus disk image identity",
    suspend=False, inject=False, target_messages=False, uia=False,
    target_handle_duplication=False, loaded_image_bytes_verified=False)


def require(value, reason):
    if not value:
        raise ValueError(reason)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


class ThreadApi:
    def __init__(self):
        require(hasattr(C, "WinDLL") and C.sizeof(C.c_void_p) == 8, "thread observer requires Windows x64")
        self.kernel = C.WinDLL("kernel32", use_last_error=True)
        self.user = C.WinDLL("user32", use_last_error=True)
        self.ntdll = C.WinDLL("ntdll", use_last_error=True)
        self.images = {}
        self.opened_threads = self.closed_threads = 0

        class ThreadEntry(C.Structure):
            _fields_ = [(name, C.c_uint32) for name in ("size", "usage", "tid", "pid")] + [
                ("priority", C.c_int32), ("delta", C.c_int32), ("flags", C.c_uint32)]

        class ModuleEntry(C.Structure):
            _fields_ = [(name, C.c_uint32) for name in ("size", "id", "pid", "global_usage", "usage")] + [
                ("base", C.c_void_p), ("bytes", C.c_uint32), ("module", W.HANDLE),
                ("name", C.c_wchar * 256), ("path", C.c_wchar * 260)]

        class Gui(C.Structure):
            _fields_ = [("size", C.c_uint32), ("flags", C.c_uint32)] + [
                (name, W.HWND) for name in ("active", "focus", "capture", "menu", "move", "caret")] + [
                ("rect", C.c_int32 * 4)]

        require((C.sizeof(ThreadEntry), C.sizeof(ModuleEntry), C.sizeof(Gui)) == (28, 1080, 72),
                "thread observer native ABI differs")
        self.ThreadEntry, self.ModuleEntry, self.Gui = ThreadEntry, ModuleEntry, Gui

        def api(dll, name, result, *args):
            function = getattr(dll, name)
            function.restype, function.argtypes = result, args
            return function

        k, u, d = self.kernel, self.user, C.c_uint32
        self.snapshot = api(k, "CreateToolhelp32Snapshot", W.HANDLE, d, d)
        self.thread_first = api(k, "Thread32First", W.BOOL, W.HANDLE, C.POINTER(ThreadEntry))
        self.thread_next = api(k, "Thread32Next", W.BOOL, W.HANDLE, C.POINTER(ThreadEntry))
        self.module_first = api(k, "Module32FirstW", W.BOOL, W.HANDLE, C.POINTER(ModuleEntry))
        self.module_next = api(k, "Module32NextW", W.BOOL, W.HANDLE, C.POINTER(ModuleEntry))
        self.open_process = api(k, "OpenProcess", W.HANDLE, d, W.BOOL, d)
        self.open_thread_native = api(k, "OpenThread", W.HANDLE, d, W.BOOL, d)
        self.close_native = api(k, "CloseHandle", W.BOOL, W.HANDLE)
        self.process_id = api(k, "GetProcessId", d, W.HANDLE)
        self.thread_id = api(k, "GetThreadId", d, W.HANDLE)
        self.thread_pid = api(k, "GetProcessIdOfThread", d, W.HANDLE)
        self.wait = api(k, "WaitForSingleObject", d, W.HANDLE, d)
        pointers = [C.POINTER(C.c_uint64)] * 4
        self.thread_times = api(k, "GetThreadTimes", W.BOOL, W.HANDLE, *pointers)
        self.process_times = api(k, "GetProcessTimes", W.BOOL, W.HANDLE, *pointers)
        self.process_path = api(k, "QueryFullProcessImageNameW", W.BOOL, W.HANDLE, d,
                                W.LPWSTR, C.POINTER(d))
        self.handle_count = api(k, "GetProcessHandleCount", W.BOOL, W.HANDLE, C.POINTER(d))
        self.gui_count = api(u, "GetGuiResources", d, W.HANDLE, d)
        self.gui_info = api(u, "GetGUIThreadInfo", W.BOOL, d, C.POINTER(Gui))
        self.query_thread = api(self.ntdll, "NtQueryInformationThread", C.c_int32,
                               W.HANDLE, d, C.c_void_p, d, C.POINTER(d))

    def close(self, handle):
        require(bool(self.close_native(handle)), "owned native handle did not close")

    def signaled(self, handle):
        result = self.wait(handle, 0)
        require(result in (0, 258), "owned handle liveness query failed")
        return result == 0

    def times(self, handle, function):
        created, ended, kernel, user = (C.c_uint64() for _ in range(4))
        require(function(handle, C.byref(created), C.byref(ended), C.byref(kernel), C.byref(user)),
                "owned native creation identity unavailable")
        require(created.value > 0, "zero native creation identity")
        return created.value, ended.value

    def process_identity(self, handle):
        pid = self.process_id(handle)
        created, _ = self.times(handle, self.process_times)
        require(pid and not self.signaled(handle), "retained process exited")
        return dict(pid=int(pid), created_filetime=created)

    def process_image(self, handle):
        size, value = C.c_uint32(32768), C.create_unicode_buffer(32768)
        require(self.process_path(handle, 0, value, C.byref(size)) and 0 < size.value < 32768,
                "retained process image unavailable")
        return Path(value.value).resolve(strict=True)

    def process_counts(self, handle):
        count = C.c_uint32()
        require(self.handle_count(handle, C.byref(count)), "owned process handle count unavailable")
        result = dict(handles=count.value)
        for key, flag in (("gdi", 0), ("user_objects", 1)):
            C.set_last_error(0)
            value = int(self.gui_count(handle, flag))
            error = C.get_last_error()
            require(value != 0 or error == 0, "owned GUI count unavailable")
            result[key] = value
        return result

    def entries(self, flags, pid, structure, first, following, bound):
        handle = self.snapshot(flags, pid)
        require(handle and handle != C.c_void_p(-1).value, "Toolhelp snapshot unavailable")
        try:
            result = []
            row = structure()
            row.size = C.sizeof(row)
            C.set_last_error(0)
            present = first(handle, C.byref(row))
            count = 0
            while present:
                count += 1
                require(count <= bound and row.size >= C.sizeof(row), "Toolhelp entry bound/ABI")
                result.append(row)
                row = structure()
                row.size = C.sizeof(row)
                C.set_last_error(0)
                present = following(handle, C.byref(row))
            require(C.get_last_error() == 18, "Toolhelp enumeration did not finish normally")
            return result
        finally:
            self.close(handle)

    def threads(self):
        return [(int(row.pid), int(row.tid)) for row in self.entries(
            4, 0, self.ThreadEntry, self.thread_first, self.thread_next, MAX_ENUMERATED)]

    def modules(self, pid):
        result = []
        for row in self.entries(0x18, pid, self.ModuleEntry, self.module_first, self.module_next, MAX_MODULES):
            require(row.pid == pid and row.base and row.bytes > 0 and 0 < len(row.name) < 255
                    and 0 < len(row.path) < 259,
                    "module snapshot owner/range unavailable")
            result.append(dict(base=int(row.base), bytes=int(row.bytes), name=row.name, path=row.path))
        require(result and len({r["base"] for r in result}) == len(result), "empty/ambiguous module snapshot")
        return sorted(result, key=lambda row: row["base"])

    def open_thread(self, tid):
        # Query information is needed for the explicitly qualified NT start-PC
        # query. SYNCHRONIZE permits a zero-time, non-suspending liveness check.
        handle = self.open_thread_native(0x00100040, False, tid)
        require(handle, "owned thread OpenThread failed: " + str(C.get_last_error()))
        self.opened_threads += 1
        return handle

    def close_thread(self, handle):
        self.close(handle)
        self.closed_threads += 1

    def thread_identity(self, handle):
        tid, pid = int(self.thread_id(handle)), int(self.thread_pid(handle))
        created, ended = self.times(handle, self.thread_times)
        signaled = self.signaled(handle)
        require(tid > 0 and pid > 0, "thread handle identity unavailable")
        if signaled:
            # A thread may exit between the first times query and the wait.
            # The earlier live-thread exit FILETIME is undefined; read it
            # only after the retained object is observed signaled.
            confirmed_created, ended = self.times(handle, self.thread_times)
            require(confirmed_created == created and ended >= created,
                    "signaled thread lifetime query differs")
        return dict(tid=tid, pid=pid, created_filetime=created,
                    signaled=signaled, exit_filetime=ended if signaled else None)

    def start_address(self, handle):
        address, length = C.c_void_p(), C.c_uint32()
        status = int(self.query_thread(handle, 9, C.byref(address), C.sizeof(address), C.byref(length)))
        if status != 0 or length.value != C.sizeof(address) or not address.value:
            return dict(status="unavailable", ntstatus=status & 0xffffffff, returned_bytes=length.value)
        return dict(status="observed", pc=int(address.value))

    def gui(self, tid):
        require(tid > 0, "foreground GUI queries are outside the capture scope")
        info = self.Gui()
        info.size = C.sizeof(info)
        C.set_last_error(0)
        result = self.gui_info(tid, C.byref(info))
        error = C.get_last_error()
        if not result:
            # An absent input queue and a query failure are not interchangeable.
            return dict(status="unavailable", winerror=error)
        return dict(status="observed", flags=int(info.flags),
            windows={key: int(getattr(info, key) or 0) for key in ("active", "focus", "capture", "menu", "move", "caret")})

    def image(self, module, pc):
        path = Path(module["path"]).resolve(strict=True)
        before = path.stat()
        require(0 < before.st_size <= MAX_IMAGE, "observed module disk image bound")
        key = str(path), before.st_size, before.st_mtime_ns
        if key not in self.images:
            raw = path.read_bytes()
            after = path.stat()
            require((before.st_size, before.st_mtime_ns) == (after.st_size, after.st_mtime_ns)
                    and len(raw) == before.st_size, "module disk image changed during read")
            self.images[key] = digest(raw)
        return dict(status="observed", **module, rva=pc-module["base"],
                    image_sha256=self.images[key], image_bytes=before.st_size,
                    disk_identity_only=True)


def module_at(modules, pc):
    found = [row for row in modules if row["base"] <= pc < row["base"] + row["bytes"]]
    return found[0] if len(found) == 1 else None


class ThreadInventory:
    def __init__(self, api, pid):
        self.api, self.pid = api, pid

    def sample(self):
        api = self.api
        result, enumerated = [], 0
        began = time.perf_counter_ns()
        try:
            entries = api.threads()
            enumerated = len(entries)
            require(0 < enumerated <= MAX_ENUMERATED, "thread enumeration bound")
            # Filter before acquiring any thread handle or other metadata.
            tids = [tid for owner, tid in entries if owner == self.pid]
            require(0 < len(tids) <= MAX_THREADS and len(set(tids)) == len(tids)
                    and all(type(tid) is int and tid > 0 for tid in tids), "owned thread list bound/identity")
            modules_before = api.modules(self.pid)
            for tid in sorted(tids):
                require(time.perf_counter_ns() - began < 5_000_000_000, "thread snapshot deadline")
                handle = None
                try:
                    handle = api.open_thread(tid)
                    before = api.thread_identity(handle)
                    require(before["tid"] == tid and before["pid"] == self.pid and not before["signaled"],
                            "enumerated thread retired or owner changed before query")
                    start = api.start_address(handle)
                    gui = api.gui(tid)
                    after = api.thread_identity(handle)
                    require((after["tid"], after["pid"], after["created_filetime"]) ==
                            (tid, self.pid, before["created_filetime"]), "retained thread identity changed")
                    if after["signaled"]:
                        result.append(dict(status="retired_during_sample", tid=tid, pid=self.pid,
                            created_filetime=before["created_filetime"], exit_filetime=after["exit_filetime"]))
                    else:
                        result.append(dict(status="observed", tid=tid, pid=self.pid,
                            created_filetime=before["created_filetime"], start=start, gui=gui))
                except (ValueError, OSError) as error:
                    result.append(dict(status="unavailable", tid=tid, error=str(error)[:256]))
                finally:
                    if handle is not None:
                        api.close_thread(handle)
            modules_after = api.modules(self.pid)
            for row in result:
                if row["status"] != "observed":
                    continue
                start = row["start"]
                row["module"] = dict(status="unavailable", reason="start PC unavailable")
                if start["status"] == "observed":
                    before, after = (module_at(ms, start["pc"]) for ms in (modules_before, modules_after))
                    if before is None or before != after:
                        row["module"] = dict(status="unavailable", reason="module range changed or absent")
                    else:
                        try:
                            row["module"] = api.image(before, start["pc"])
                        except (ValueError, OSError) as error:
                            row["module"] = dict(status="unavailable", reason=str(error)[:256])
            require(api.opened_threads == api.closed_threads, "sample retained a thread handle")
            require(time.perf_counter_ns() - began < 5_000_000_000, "thread snapshot deadline")
            return dict(status="observed", enumerated=enumerated, threads=result,
                        opened_threads=api.opened_threads, closed_threads=api.closed_threads)
        except (ValueError, OSError) as error:
            return dict(status="unavailable", enumerated=enumerated, threads=[], error=str(error)[:256],
                        opened_threads=api.opened_threads, closed_threads=api.closed_threads)


class ThreadObserver:
    def __init__(self, pid, image, output, session):
        self.api = ThreadApi()
        self.pid, self.output, self.session = pid, Path(output), session
        self.image = Path(image).resolve(strict=True)
        own_handle = self.api.open_process(0x00101000, False, os.getpid())
        require(own_handle, "retain current observer process identity")
        try:
            require(self.api.process_identity(own_handle) == {key:session[key] for key in ("pid", "created_filetime")},
                    "observer session belongs to a different process generation")
        finally:
            self.api.close(own_handle)
        self.handle = self.api.open_process(0x00101400, False, pid)
        require(self.handle, "retain observed process handle")
        self.ordinal, self.closed = 0, False
        try:
            self.identity = self.api.process_identity(self.handle)
            require(self.identity["pid"] == pid and self.api.process_image(self.handle) == self.image,
                    "retained target process/image differs")
            self.identity.update(image_sha256=digest(self.image.read_bytes()))
            self.inventory = ThreadInventory(self.api, pid)
            self.stream = (self.output / "thread-samples.jsonl").open("xb")
        except BaseException:
            self.api.close(self.handle)
            self.handle = None
            raise

    def sample(self, phase, index, resources):
        require(not self.closed and self.ordinal < 1100, "thread sample lifetime/count bound")
        start = time.perf_counter_ns()
        expected = {key:self.identity[key] for key in ("pid", "created_filetime")}
        require(self.api.process_identity(self.handle) == expected, "target process identity changed")
        before = self.api.process_counts(self.handle)
        snapshot = self.inventory.sample()
        after = self.api.process_counts(self.handle)
        require(self.api.process_identity(self.handle) == expected, "target process exited during observation")
        self.ordinal += 1
        row = dict(ordinal=self.ordinal, phase=phase, index=index, pid=self.pid,
            process_created_filetime=self.identity["created_filetime"], start_ns=start,
            end_ns=time.perf_counter_ns(), resources=resources, counters_before=before,
            counters_after=after, snapshot=snapshot)
        self.stream.write((json.dumps(row, sort_keys=True, allow_nan=False) + "\n").encode("utf-8"))
        self.stream.flush()
        return row

    def finish(self):
        require(not self.closed, "thread observer closed twice")
        self.stream.close()
        self.api.close(self.handle)
        self.handle = None
        self.closed = True
        require(self.api.opened_threads == self.api.closed_threads, "thread observer handle cleanup incomplete")
        return dict(process=self.identity, session=self.session, scope=SCOPE, samples=self.ordinal,
            process_handle_closed=True, opened_threads=self.api.opened_threads,
            closed_threads=self.api.closed_threads, thread_handles_retained_between_samples=False)
