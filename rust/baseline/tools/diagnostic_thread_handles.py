"""Bounded observations of Thread references held by one exact owned process.

Every query-only duplicate is closed inside its sample. Numeric source slots
are never object identities. The duplicate's identity is accepted only when
a second capture compares as the same kernel object; this says nothing about
continuous source-slot ownership between the two observations.
"""
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import time

from diagnostic_threads import ThreadApi, digest, require

MAX_BYTES = 2 * 1024 * 1024
MAX_HANDLES = 16384
MAX_THREAD_HANDLES = 512
DUPLICATE_ACCESS = 0x00100800  # SYNCHRONIZE | THREAD_QUERY_LIMITED_INFORMATION
SOURCE_PROCESS_ACCESS = 0x00101440  # SYNCHRONIZE, query, limited-query, DUP_HANDLE
SCOPE = dict(
    source_table="NtQueryInformationProcess class 51; exact retained process",
    duplicate_access=DUPLICATE_ACCESS, duplicate_options=0, duplicate_inherit=False,
    duplicate_destination="current observer process only",
    compare="KernelBase.CompareObjectHandles; two captured references",
    maximum_simultaneous_duplicates=2, target_handle_duplication=True,
    duplicates_retained_between_samples=False, source_slot_is_object_identity=False,
    continuous_source_slot_lifetime_proven=False, foreign_thread_metadata="owner PID only",
    source_close=False, suspend=False, inject=False, target_messages=False,
    uia=False, object_names=False, kernel_addresses=False, allocation_callsite=False)


class Entry(C.Structure):
    _fields_ = [(name, C.c_uint64) for name in ("handle", "handle_count", "pointer_count")] + [
        (name, C.c_uint32) for name in ("access", "type_index", "attributes", "reserved")]


def parse_table(raw, returned_bytes, thread_type):
    require(C.sizeof(Entry) == 40 and len(raw) >= 16, "owned handle table native ABI/header")
    count = int.from_bytes(raw[:8], "little")
    end = 16 + count * C.sizeof(Entry)
    require(0 < count <= MAX_HANDLES and end <= len(raw)
            and (returned_bytes == 0 or end <= returned_bytes <= len(raw)), "owned handle table bounds")
    require(type(thread_type) is int and 0 < thread_type <= 65535, "same-run Thread type unavailable")
    selected, seen = [], set()
    for index in range(count):
        row = Entry.from_buffer_copy(raw, 16 + index * C.sizeof(Entry))
        require(0 < row.handle < (1 << 63) and row.handle not in seen
                and 0 < row.type_index <= 65535, "invalid/duplicate source handle entry")
        seen.add(row.handle)
        if row.type_index == thread_type:
            selected.append(dict(source_handle=int(row.handle), enumerated_access=int(row.access),
                                 enumerated_attributes=int(row.attributes)))
    require(len(selected) <= MAX_THREAD_HANDLES, "owned Thread handle count bound")
    return dict(total_handles=count, thread_type_index=thread_type,
                entries=sorted(selected, key=lambda row: row["source_handle"]))


class ThreadHandleApi(ThreadApi):
    def __init__(self):
        super().__init__()
        self.kernelbase = C.WinDLL("kernelbase", use_last_error=True)
        self.duplicate_native = self.kernel.DuplicateHandle
        self.duplicate_native.argtypes = [W.HANDLE, W.HANDLE, W.HANDLE, C.POINTER(W.HANDLE),
                                           C.c_uint32, W.BOOL, C.c_uint32]
        self.duplicate_native.restype = W.BOOL
        self.current_process = self.kernel.GetCurrentProcess
        self.current_process.argtypes, self.current_process.restype = [], W.HANDLE
        self.compare_native = self.kernelbase.CompareObjectHandles
        self.compare_native.argtypes, self.compare_native.restype = [W.HANDLE, W.HANDLE], W.BOOL
        self.query_process = self.ntdll.NtQueryInformationProcess
        self.query_process.argtypes = [W.HANDLE, C.c_uint32, C.c_void_p, C.c_uint32,
                                      C.POINTER(C.c_uint32)]
        self.query_process.restype = C.c_int32
        self.acquired_duplicates = self.closed_duplicates = self.maximum_live_duplicates = 0

    def table(self, source_process, thread_type):
        size = 32768
        while size <= MAX_BYTES:
            raw, needed = C.create_string_buffer(size), C.c_uint32()
            status = int(self.query_process(source_process, 51, raw, size, C.byref(needed)))
            if status == 0:
                return parse_table(raw.raw, needed.value, thread_type)
            require(status & 0xffffffff in (0xc0000004, 0xc0000023, 0x80000005),
                    f"owned handle table unavailable: {status & 0xffffffff:08x}")
            size = max(size * 2, needed.value)
        raise ValueError("owned handle table byte bound")

    def duplicate(self, source_process, source_handle):
        require(type(source_handle) is int and 0 < source_handle < (1 << 63), "source slot bound")
        result = W.HANDLE()
        C.set_last_error(0)
        succeeded = self.duplicate_native(source_process, source_handle, self.current_process(),
            C.byref(result), DUPLICATE_ACCESS, False, 0)
        require(succeeded and result.value, "source Thread duplication unavailable: " + str(C.get_last_error()))
        self.acquired_duplicates += 1
        self.maximum_live_duplicates = max(self.maximum_live_duplicates,
                                           self.acquired_duplicates - self.closed_duplicates)
        return result.value

    def close_duplicate(self, handle):
        self.close(handle)
        self.closed_duplicates += 1

    def compare(self, first, second):
        C.set_last_error(0)
        same = bool(self.compare_native(first, second))
        return dict(same_object=same, winerror=int(C.get_last_error()))


def close_copies(api, handles):
    failures = []
    for handle in reversed(handles):
        try:
            api.close_duplicate(handle)
        except (ValueError, OSError) as error:
            failures.append(str(error))
    require(not failures, "duplicate cleanup failed: " + "; ".join(failures)[:220])


def same_identity(first, second):
    return all(first[key] == second[key] for key in ("pid", "tid", "created_filetime"))


class ThreadHandleInventory:
    def __init__(self, api, source_process, pid, thread_type):
        self.api, self.source_process, self.pid, self.thread_type = api, source_process, pid, thread_type

    def capture(self, entry):
        api, copies = self.api, []
        started = time.perf_counter_ns()
        row = dict(**entry, start_ns=started)
        try:
            first = api.duplicate(self.source_process, entry["source_handle"])
            copies.append(first)
            # The reference is owned by Studio; the referenced thread need
            # not belong to Studio. Do not query a foreign thread's GUI/TID.
            owner = int(api.thread_pid(first))
            require(owner > 0, "captured object is not an identifiable Thread")
            if owner == self.pid:
                before = api.thread_identity(first)
                require(before["pid"] == owner, "captured Thread owner differs")
                gui = None if before["signaled"] else api.gui(before["tid"])
            second = api.duplicate(self.source_process, entry["source_handle"])
            copies.append(second)
            comparison = api.compare(first, second)
            if not comparison["same_object"]:
                row.update(status="changed_or_unavailable", comparison=comparison,
                           reason="two source-slot captures did not prove the same kernel object")
            else:
                require(int(api.thread_pid(second)) == owner, "compared Thread owner changed")
                if owner == self.pid:
                    # Recheck after comparison as well: the retained object
                    # may signal while the source-slot copy is obtained.
                    after = api.thread_identity(first)
                    require(same_identity(before, after), "captured Thread generation changed")
                    lifetime = "exited" if before["signaled"] else "retired_during_capture" if after["signaled"] else "live"
                    require(not before["signaled"] or after["signaled"], "retained Thread became live again")
                    captured = dict(pid=owner, tid=after["tid"], created_filetime=after["created_filetime"],
                        lifetime=lifetime, exit_filetime=after["exit_filetime"] if after["signaled"] else None,
                        gui=gui if lifetime == "live" else None)
                else:
                    captured = dict(owner_pid=owner)
                row.update(status="own_thread" if owner == self.pid else "foreign_owner",
                           comparison=comparison, captured=captured)
        except (ValueError, OSError) as error:
            row.update(status="unavailable", error=str(error)[:256])
        finally:
            close_copies(api, copies)
        row["end_ns"] = time.perf_counter_ns()
        return row

    def sample(self):
        api = self.api
        began, rows = time.perf_counter_ns(), []
        try:
            before = api.table(self.source_process, self.thread_type)
            for entry in before["entries"]:
                require(time.perf_counter_ns() - began < 5_000_000_000, "Thread handle snapshot deadline")
                rows.append(self.capture(entry))
            after = api.table(self.source_process, self.thread_type)
            by_handle = {entry["source_handle"]:entry for entry in after["entries"]}
            for row in rows:
                observed = by_handle.get(row["source_handle"])
                row["source_slot_after"] = ("not_in_thread_table" if observed is None else "same_numeric_fields"
                    if all(observed[k] == row[k] for k in observed) else "changed_numeric_fields")
            require(api.acquired_duplicates == api.closed_duplicates, "sample retained a duplicate handle")
            require(time.perf_counter_ns() - began < 5_000_000_000, "Thread handle snapshot deadline")
            return dict(status="observed", table_before=before, table_after=after, references=rows,
                acquired_duplicates=api.acquired_duplicates, closed_duplicates=api.closed_duplicates)
        except (ValueError, OSError) as error:
            return dict(status="unavailable", references=[], error=str(error)[:256],
                acquired_duplicates=api.acquired_duplicates, closed_duplicates=api.closed_duplicates)


def compare_known_sources(api, source_process, first_source, second_source):
    """Native same/different controls; at most two observer copies coexist."""
    copies = []
    before = api.acquired_duplicates
    try:
        first = api.duplicate(source_process, first_source)
        copies.append(first)
        initial = api.thread_identity(first)
        duplicate = api.duplicate(source_process, first_source)
        copies.append(duplicate)
        repeated = api.thread_identity(duplicate)
        same = api.compare(first, duplicate)
        require(same["same_object"] and same_identity(initial, repeated), "same native Thread comparison failed")
        api.close_duplicate(duplicate)
        copies.pop()
        other = api.duplicate(source_process, second_source)
        copies.append(other)
        different_identity = api.thread_identity(other)
        different = api.compare(first, other)
        require(not different["same_object"] and not same_identity(initial, different_identity),
                "different native Thread comparison failed")
        result = dict(first_source=first_source, second_source=second_source,
            first=initial, repeated=repeated, different=different_identity,
            same=same, other=different)
    finally:
        close_copies(api, copies)
    result.update(acquired_duplicates=api.acquired_duplicates-before,
                  closed_duplicates=api.closed_duplicates-before)
    return result


class ThreadHandleObserver:
    def __init__(self, pid, image, output, session, thread_type):
        self.api, self.output, self.session = ThreadHandleApi(), Path(output), session
        self.pid, self.image, self.thread_type = pid, Path(image).resolve(strict=True), thread_type
        own = self.api.open_process(0x00101000, False, os.getpid())
        require(own, "retain thread-reference controller identity")
        try:
            require(self.api.process_identity(own) == {k:session[k] for k in ("pid", "created_filetime")},
                    "Thread reference controller generation differs")
        finally:
            self.api.close(own)
        self.handle = self.api.open_process(SOURCE_PROCESS_ACCESS, False, pid)
        require(self.handle, "retain exact source process for query-only duplication")
        self.closed, self.ordinal = False, 0
        try:
            self.identity = self.api.process_identity(self.handle)
            require(self.identity["pid"] == pid and self.api.process_image(self.handle) == self.image,
                    "source process image/identity differs")
            self.identity["image_sha256"] = digest(self.image.read_bytes())
            self.inventory = ThreadHandleInventory(self.api, self.handle, pid, thread_type)
            self.stream = (self.output / "thread-handle-samples.jsonl").open("xb")
        except BaseException:
            self.api.close(self.handle)
            self.handle = None
            raise

    def sample(self, phase, index, resources):
        require(not self.closed and self.ordinal < 1100, "Thread reference capture lifetime/count bound")
        started = time.perf_counter_ns()
        expected = {k:self.identity[k] for k in ("pid", "created_filetime")}
        require(self.api.process_identity(self.handle) == expected, "source process generation changed")
        before = self.api.process_counts(self.handle)
        snapshot = self.inventory.sample()
        after = self.api.process_counts(self.handle)
        require(self.api.process_identity(self.handle) == expected, "source process exited during reference capture")
        self.ordinal += 1
        row = dict(ordinal=self.ordinal, phase=phase, index=index, pid=self.pid,
            process_created_filetime=self.identity["created_filetime"], start_ns=started,
            end_ns=time.perf_counter_ns(), resources=resources, counters_before=before,
            counters_after=after, snapshot=snapshot)
        self.stream.write((json.dumps(row, sort_keys=True, allow_nan=False)+"\n").encode("utf-8"))
        self.stream.flush()
        return row

    def finish(self):
        require(not self.closed, "Thread reference observer closed twice")
        try:
            self.stream.close()
        finally:
            try:
                self.api.close(self.handle)
            finally:
                self.handle, self.closed = None, True
        require(self.api.acquired_duplicates == self.api.closed_duplicates,
                "Thread reference observer did not close all copies")
        return dict(process=self.identity, session=self.session, scope=SCOPE, samples=self.ordinal,
            thread_type_index=self.thread_type, process_handle_closed=True,
            acquired_duplicates=self.api.acquired_duplicates, closed_duplicates=self.api.closed_duplicates,
            maximum_simultaneous_duplicates=self.api.maximum_live_duplicates)
