#!/usr/bin/env python3
"""Bounded, opt-in PSS metadata for one verified Studio process.

No object names, foreign process inventory, stack/context, memory contents,
remote code, or target-handle duplication. The parent gives this observer its
own deadline and can terminate only this child. See diagnostic_object_census.md.
"""
import argparse
from collections import Counter
from contextlib import contextmanager
import ctypes as C
from hashlib import sha256
import json
from pathlib import Path
import re
import sys
import time

MAX_HANDLES = 4096
MAX_THREADS = 256
MAX_MODULES = 512
MAX_NAME_UNITS = 128
MAX_MODULE_UNITS = 260
MAX_HANDLE_BYTES = 2 * 1024 * 1024
MAX_RECORD_BYTES = 2 * 1024 * 1024
MAX_CAPTURE_NS = 2_000_000_000
CHILD_TIMEOUT_SECONDS = 5
# Type-specific information asks PSS to identify supported types. Only the
# documented ObjectType enum is used, and only with PSS_HANDLE_HAVE_TYPE.
# Optional TypeName/ObjectName pointers and the type-specific union are never
# read. HANDLE_NAME_INFORMATION, VA clone/space, contexts and traces are absent.
CAPTURE_FLAGS = 0x00000004 | 0x00000020 | 0x00000080
PSS_HANDLE_HAVE_TYPE = 0x01
PSS_OBJECT_TYPES = {0: None, 1: "Process", 2: "Thread", 3: "Mutant",
                    4: "Event", 5: "Section", 6: "Semaphore"}
BOUNDS = dict(handles=MAX_HANDLES, threads=MAX_THREADS, modules=MAX_MODULES,
              type_name_units=MAX_NAME_UNITS, module_name_units=MAX_MODULE_UNITS,
              handle_buffer_bytes=MAX_HANDLE_BYTES, record_bytes=MAX_RECORD_BYTES,
              capture_ns=MAX_CAPTURE_NS, child_timeout_seconds=CHILD_TIMEOUT_SECONDS)
REASONS = frozenset(("unsupported-platform", "api-unavailable", "open-process",
    "stale-process", "wrong-image", "stale-owner", "unsupported-architecture",
    "time-bound", "handle-bound", "handle-query", "handle-layout", "pss-capture",
    "pss-query", "pss-walk", "pss-marker", "pss-count", "type-name", "thread-bound",
    "foreign-thread", "thread-layout", "module-bound", "module-query", "module-layout",
    "module-changed", "cleanup-failed", "collector-timeout", "collector-exit",
    "collector-output", "collector-unavailable"))


def require(value, message):
    if not value:
        raise ValueError(message)


def integer(value, low=0, high=(1 << 64) - 1):
    return type(value) is int and low <= value <= high


def canonical(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True,
                      separators=(",", ":"), allow_nan=False).encode("utf-8")


def safe_name(value, limit):
    return (type(value) is str and 0 < len(value.encode("utf-16-le", "surrogatepass")) // 2 < limit
            and all(ord(c) >= 32 and c not in "\\/:\x7f" for c in value)
            and not any(0xd800 <= ord(c) <= 0xdfff for c in value))


class Refused(ValueError):
    def __init__(self, reason, code=None):
        require(reason in REASONS and (code is None or integer(code, 0, 0xffffffff)),
                "unknown census refusal")
        self.reason, self.code = reason, code
        super().__init__(reason)


def refusal(reason, code=None):
    Refused(reason, code)
    return dict(status="refused", reason=reason, code=code)


# Use fixed Windows-width types, including when parser controls run on Linux.
U16, U32, I32, U64, PTR = C.c_uint16, C.c_uint32, C.c_int32, C.c_uint64, C.c_void_p


class FileTime(C.Structure):
    _fields_ = [("low", U32), ("high", U32)]

    def value(self):
        return (self.high << 32) | self.low


class HandleEntry(C.Structure):
    _fields_ = [("handle", C.c_size_t), ("handle_count", C.c_size_t),
                ("pointer_count", C.c_size_t), ("access", U32),
                ("type_index", U32), ("attributes", U32), ("reserved", U32)]


class PssHandle(C.Structure):
    # The largest documented x64 type-specific union member (Thread) is
    # 48 bytes. The union is reserved here, never interpreted or retained.
    _fields_ = [("handle", PTR), ("flags", U32), ("object_type", U32),
        ("capture_time", FileTime), ("attributes", U32), ("access", U32),
        ("handle_count", U32), ("pointer_count", U32), ("paged", U32),
        ("nonpaged", U32), ("created", FileTime), ("type_length", U16),
        ("type_name", PTR), ("object_length", U16), ("object_name", PTR),
        ("type_specific", U64 * 6)]


class PssThread(C.Structure):
    _fields_ = [("exit_status", U32), ("teb", PTR), ("pid", U32), ("tid", U32),
        ("affinity", C.c_size_t), ("priority", I32), ("base_priority", I32),
        ("last_argument", PTR), ("last_syscall", U16), ("created", FileTime),
        ("exited", FileTime), ("kernel", FileTime), ("user", FileTime),
        ("start", PTR), ("captured", FileTime), ("flags", U32),
        ("suspended", U16), ("context_size", U16), ("context", PTR)]


class ThreadCount(C.Structure):
    _fields_ = [("count", U32), ("context_length", U32)]


class ModuleInfo(C.Structure):
    _fields_ = [("base", PTR), ("size", U32), ("entry", PTR)]


def parse_handle_buffer(raw, returned):
    """Interpret only the existing diagnostic ProcessHandleInformation ABI.

    It is not a public NT contract. Reject unsupported layouts; never infer
    type names from the numeric indices or follow any object pointer.
    """
    require(C.sizeof(PTR) == 8 and C.sizeof(HandleEntry) == 40,
            "handle-layout")
    require(type(raw) is bytes and 16 <= len(raw) <= MAX_HANDLE_BYTES
            and integer(returned, 16, len(raw)), "handle-layout")
    count = int.from_bytes(raw[:8], "little")
    end = 16 + count * C.sizeof(HandleEntry)
    require(0 < count <= MAX_HANDLES, "handle-bound")
    require(end <= returned, "handle-layout")
    rows = []
    for index in range(count):
        entry = HandleEntry.from_buffer_copy(raw, 16 + index * 40)
        require(entry.handle > 0 and 0 < entry.type_index <= 65535, "handle-layout")
        rows.append(dict(handle=entry.handle, type_index=entry.type_index))
    rows.sort(key=lambda row: row["handle"])
    require(len({row["handle"] for row in rows}) == len(rows), "handle-layout")
    return rows


def type_correspondence(before, pss, after):
    """Observed name/index correspondence, with an explicit non-atomic basis.

    A stable numeric handle value on both sides is necessary, not a kernel
    object identity proof. The report keeps the witnesses and this limitation.
    """
    a = {row["handle"]: row["type_index"] for row in before}
    b = {row["handle"]: row["type_index"] for row in after}
    names, witnesses = {}, Counter()
    for row in pss:
        handle, name = row["handle"], row["type_name"]
        if name is not None and handle in a and a[handle] == b.get(handle):
            index = a[handle]
            names.setdefault(index, set()).add(name)
            witnesses[index] += 1
    indexes = sorted(set(a.values()) | set(b.values()))
    return [dict(type_index=index,
                 name=next(iter(names[index])) if len(names.get(index, ())) == 1 else None,
                 witnesses=witnesses[index],
                 status=("observed-correspondence" if len(names.get(index, ())) == 1
                         else "conflicting-names" if len(names.get(index, ())) > 1 else "unknown"))
            for index in indexes]


def thread_modules(threads, modules):
    result = []
    for row in threads:
        start = row["start_address"]
        candidates = [m for m in modules if m["base"] <= start < m["base"] + m["size"]]
        require(len(candidates) <= 1, "module-layout")
        module = candidates[0] if candidates else None
        result.append(dict(**row, module_name=module["name"] if module else None,
            module_base=module["base"] if module else None,
            module_offset=start-module["base"] if module else None,
            module_status="matched-range" if module else "start-unavailable" if not start else "unmapped"))
    return result


def pss_handle_metadata(row):
    """Read documented scalar metadata, never optional name buffers.

    PSS_CAPTURE_HANDLE_NAME_INFORMATION is intentionally not requested. The
    returned name fields are not our evidence of type, even when nonzero.
    Unsupported objects remain unknown rather than being assigned an NT index
    table or a name obtained from an unavailable buffer.
    """
    if not row.handle or row.flags & ~0x0f:
        raise Refused("handle-layout")
    object_type = row.object_type if row.flags & PSS_HANDLE_HAVE_TYPE else None
    if object_type is not None and object_type not in PSS_OBJECT_TYPES:
        raise Refused("handle-layout")
    return dict(handle=row.handle, flags=row.flags, object_type=object_type,
                type_name=PSS_OBJECT_TYPES.get(object_type))


class Native:
    def __init__(self):
        if sys.platform != "win32" or C.sizeof(PTR) != 8:
            raise Refused("unsupported-platform")
        if C.sizeof(PssHandle) != 136 or C.sizeof(PssThread) != 120:
            raise Refused("unsupported-platform")
        kernel = C.WinDLL("kernel32", use_last_error=True)
        psapi = C.WinDLL("psapi", use_last_error=True)
        user = C.WinDLL("user32", use_last_error=True)
        nt = C.WinDLL("ntdll", use_last_error=True)

        def api(dll, name, result, *args):
            try:
                function = getattr(dll, name)
            except AttributeError as error:
                raise Refused("api-unavailable") from error
            function.restype, function.argtypes = result, args
            return function

        self.open = api(kernel, "OpenProcess", PTR, U32, I32, U32)
        self.close = api(kernel, "CloseHandle", I32, PTR)
        self.current = api(kernel, "GetCurrentProcess", PTR)
        self.pid = api(kernel, "GetProcessId", U32, PTR)
        self.wait = api(kernel, "WaitForSingleObject", U32, PTR, U32)
        self.times = api(kernel, "GetProcessTimes", I32, PTR, *([C.POINTER(FileTime)] * 4))
        self.image = api(kernel, "QueryFullProcessImageNameW", I32, PTR, U32, C.c_wchar_p, C.POINTER(U32))
        self.machine = api(kernel, "IsWow64Process2", I32, PTR, C.POINTER(U16), C.POINTER(U16))
        self.window_pid = api(user, "GetWindowThreadProcessId", U32, PTR, C.POINTER(U32))
        self.query_handles = api(nt, "NtQueryInformationProcess", I32, PTR, U32, PTR, U32, C.POINTER(U32))
        self.pss_capture = api(kernel, "PssCaptureSnapshot", U32, PTR, U32, U32, C.POINTER(PTR))
        self.pss_free = api(kernel, "PssFreeSnapshot", U32, PTR, PTR)
        self.pss_query = api(kernel, "PssQuerySnapshot", U32, PTR, U32, PTR, U32)
        self.marker_create = api(kernel, "PssWalkMarkerCreate", U32, PTR, C.POINTER(PTR))
        self.marker_free = api(kernel, "PssWalkMarkerFree", U32, PTR)
        self.pss_walk = api(kernel, "PssWalkSnapshot", U32, PTR, U32, PTR, PTR, U32)
        self.enum_modules = api(psapi, "EnumProcessModulesEx", I32, PTR, PTR, U32, C.POINTER(U32), U32)
        self.module_info = api(psapi, "GetModuleInformation", I32, PTR, PTR, C.POINTER(ModuleInfo), U32)
        self.module_name = api(psapi, "GetModuleBaseNameW", U32, PTR, PTR, C.c_wchar_p, U32)

    def identity(self, handle, expected, exe):
        if self.pid(handle) != expected["pid"] or self.wait(handle, 0) != 258:
            raise Refused("stale-process")
        times = [FileTime() for _ in range(4)]
        if not self.times(handle, *(C.byref(value) for value in times)) or times[0].value() != expected["created_100ns"]:
            raise Refused("stale-process")
        pid = U32()
        if not self.window_pid(expected["owner_hwnd"], C.byref(pid)) or pid.value != expected["pid"]:
            raise Refused("stale-owner")
        machine, native = U16(), U16()
        if not self.machine(handle, C.byref(machine), C.byref(native)) or (machine.value, native.value) != (0, 0x8664):
            raise Refused("unsupported-architecture")
        name, length = C.create_unicode_buffer(32768), U32(32768)
        if not self.image(handle, 0, name, C.byref(length)) or not 0 < length.value < 32768:
            raise Refused("wrong-image")
        if Path(name.value).resolve(strict=True) != exe:
            raise Refused("wrong-image")

    def handles(self, handle):
        data, needed = C.create_string_buffer(MAX_HANDLE_BYTES), U32()
        code = self.query_handles(handle, 51, data, len(data), C.byref(needed)) & 0xffffffff
        if code:
            return refusal("handle-bound" if code in (0xc0000004, 0xc0000023, 0x80000005) else "handle-query", code)
        try:
            rows = parse_handle_buffer(bytes(data), needed.value)
        except ValueError as error:
            return refusal(str(error))
        return dict(status="observed", rows=rows)

    def modules(self, handle, tick):
        values, needed = (PTR * MAX_MODULES)(), U32()
        if not self.enum_modules(handle, values, C.sizeof(values), C.byref(needed), 3):
            raise Refused("module-query", C.get_last_error())
        if needed.value > C.sizeof(values):
            raise Refused("module-bound")
        if needed.value == 0 or needed.value % C.sizeof(PTR):
            raise Refused("module-layout")
        rows = []
        for address in values[:needed.value // C.sizeof(PTR)]:
            tick()
            info, name = ModuleInfo(), C.create_unicode_buffer(MAX_MODULE_UNITS)
            if not address or not self.module_info(handle, address, C.byref(info), C.sizeof(info)):
                raise Refused("module-query", C.get_last_error())
            length = self.module_name(handle, address, name, len(name))
            if not 0 < length < len(name) - 1 or not safe_name(name.value, MAX_MODULE_UNITS):
                raise Refused("module-layout")
            if info.base != address or not info.size or address + info.size >= 1 << 64:
                raise Refused("module-layout")
            rows.append(dict(base=address, size=info.size, name=name.value))
        rows.sort(key=lambda row: row["base"])
        if any(a["base"] + a["size"] > b["base"] for a, b in zip(rows, rows[1:])):
            raise Refused("module-layout")
        return rows


@contextmanager
def owned_native(create, free, reason, cleanup):
    """One acquired local descriptor, exactly one release on every path."""
    value = PTR()
    code = create(C.byref(value))
    if code or not value.value:
        raise Refused(reason, int(code))
    try:
        yield value.value
    finally:
        code = free(value.value)
        if code:
            cleanup.append(dict(operation=reason, code=int(code)))


def pss_rows(api, handle, pid, tick, cleanup):
    with owned_native(lambda out: api.pss_capture(handle, CAPTURE_FLAGS, 0, out),
                      lambda value: api.pss_free(api.current(), value), "pss-capture", cleanup) as snapshot:
        count, threads = U32(), ThreadCount()
        for kind, target in ((4, count), (5, threads)):
            code = api.pss_query(snapshot, kind, C.byref(target), C.sizeof(target))
            if code:
                raise Refused("pss-query", int(code))
        if not 0 < count.value <= MAX_HANDLES:
            raise Refused("handle-bound")
        if not 0 < threads.count <= MAX_THREADS or threads.context_length:
            raise Refused("thread-bound")
        all_rows = []
        for kind, expected, shape in ((2, count.value, PssHandle), (3, threads.count, PssThread)):
            rows = []
            with owned_native(lambda out: api.marker_create(None, out), api.marker_free,
                              "pss-marker", cleanup) as marker:
                for index in range(expected + 1):
                    tick()
                    row = shape()
                    code = api.pss_walk(snapshot, kind, marker, C.byref(row), C.sizeof(row))
                    if code == 259 and index == expected:
                        break
                    if code or index == expected:
                        raise Refused("pss-count" if code == 259 or not code else "pss-walk", int(code))
                    if kind == 2:
                        rows.append(pss_handle_metadata(row))
                    else:
                        if row.pid != pid or not row.tid:
                            raise Refused("foreign-thread")
                        if row.flags not in (0, 1) or row.context_size or row.context:
                            raise Refused("thread-layout")
                        rows.append(dict(pid=row.pid, tid=row.tid, created_100ns=row.created.value(),
                            start_address=int(row.start or 0), terminated=bool(row.flags & 1)))
            key = "handle" if kind == 2 else "tid"
            rows.sort(key=lambda row: row[key])
            if len({row[key] for row in rows}) != expected:
                raise Refused("pss-count")
            all_rows.append(rows)
        return all_rows


def capture(expected, exe):
    started = time.monotonic_ns()
    cleanup = []

    def tick():
        if time.monotonic_ns() - started > MAX_CAPTURE_NS:
            raise Refused("time-bound")

    api, handle = None, None
    result = None
    try:
        api = Native()
        # PSS owns capture internals. No DuplicateHandle is called by this tool,
        # and no handle is inserted into, closed in, or inherited by Studio.
        handle = api.open(0x00100450, False, expected["pid"])
        if not handle:
            raise Refused("open-process", C.get_last_error())
        api.identity(handle, expected, exe)
        if exe.stat().st_size > 256 * 1024 * 1024 or sha256(exe.read_bytes()).hexdigest() != expected["exe_sha256"]:
            raise Refused("wrong-image")
        tick()
        before = api.handles(handle)
        try:
            modules_before = api.modules(handle, tick)
            modules = dict(status="observed", rows=modules_before)
        except Refused as error:
            if error.reason == "time-bound":
                raise
            modules = refusal(error.reason, error.code)
        handles, threads = pss_rows(api, handle, expected["pid"], tick, cleanup)
        after = api.handles(handle)
        if modules["status"] == "observed":
            try:
                if api.modules(handle, tick) != modules_before:
                    raise Refused("module-changed")
            except Refused as error:
                if error.reason == "time-bound":
                    raise
                modules = refusal(error.reason, error.code)
        api.identity(handle, expected, exe)
        tick()
        result = dict(status="observed", identity=expected, capture_flags=CAPTURE_FLAGS,
            pointer_bits=64, before=before, after=after, pss_handles=handles,
            threads=threads, modules=modules)
    except Refused as error:
        result = refusal(error.reason, error.code)
    except (OSError, ValueError):
        result = refusal("collector-unavailable")
    finally:
        if handle and not api.close(handle):
            cleanup.append(dict(operation="open-process", code=C.get_last_error()))
    if cleanup:
        return refusal("cleanup-failed", cleanup[0]["code"])
    if result["status"] == "observed":
        elapsed = time.monotonic_ns() - started
        if elapsed > MAX_CAPTURE_NS:
            return refusal("time-bound")
        result["capture_ns"] = elapsed
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pid", required=True, type=int)
    parser.add_argument("--created", required=True, type=int)
    parser.add_argument("--hwnd", required=True, type=int)
    parser.add_argument("--exe", required=True)
    parser.add_argument("--sha256", required=True)
    args = parser.parse_args()
    require(integer(args.pid, 1, 0xffffffff) and integer(args.created, 1)
            and integer(args.hwnd, 1) and re.fullmatch("[0-9a-f]{64}", args.sha256),
            "exact owned process identity required")
    identity = dict(pid=args.pid, created_100ns=args.created, owner_hwnd=args.hwnd,
                    exe_sha256=args.sha256)
    value = capture(identity, Path(args.exe).resolve(strict=True))
    raw = canonical(value)
    if len(raw) > MAX_RECORD_BYTES:
        raw = canonical(refusal("collector-output"))
    sys.stdout.buffer.write(raw + b"\n")
