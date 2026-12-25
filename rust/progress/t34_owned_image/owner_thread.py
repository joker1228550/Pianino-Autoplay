"""Read-only binding of one owned HWND to a continuously held owner thread.

The thread HANDLE belongs to this observer. It never opens Event handles,
sends target messages, calls UIA/COM, suspends a thread, or changes priority.
The caller creates this object before enabling htrace, samples while its own
debugger is paused, and closes it after normal detach (or on any failure).
"""
import copy
import ctypes as C
import json
import os
import re
import time

SCHEMA = "pianino.t34-owned-image.owner-thread.v1"
ACCESS = 0x00100000 | 0x0800  # SYNCHRONIZE | THREAD_QUERY_LIMITED_INFORMATION
WAIT_TIMEOUT = 258
FILETIME_UNIX_EPOCH = 116444736000000000
LIMITS = {"samples": 64, "report_bytes": 128 << 10, "frame_bytes": 8 << 20}
SCOPE = {"additional_target_messages": 0, "additional_uia_calls": 0,
         "apartment_observed": False, "cache_policy_proven": False,
         "event_ownership_proven": False, "root_cause_proven": False,
         "full_T34_accepted": False}
FRAME_KEYS = ("ordinal", "phase", "pid", "file", "bytes", "sha256")
SHA = re.compile(r"[0-9a-f]{64}")
NONCE = re.compile(r"[0-9a-f]{32}")
U32 = C.c_uint32
BOOL = C.c_int32
HANDLE = C.c_void_p


class FILETIME(C.Structure):
    _fields_ = [("low", U32), ("high", U32)]


def require(condition, message):
    if not condition:
        raise ValueError(message)


def integer(value, low, high, name):
    require(type(value) is int and low <= value <= high, name)
    return value


def same(left, right):
    if type(left) is not type(right):
        return False
    if isinstance(left, dict):
        return left.keys() == right.keys() and all(same(left[k], right[k]) for k in left)
    if isinstance(left, list):
        return len(left) == len(right) and all(same(a, b) for a, b in zip(left, right))
    return left == right


def error_record(operation, error):
    return {"operation": operation, "kind": type(error).__name__[:80],
            "message": str(error)[:512]}


def clock_now():
    return {"monotonic_ns": time.monotonic_ns(), "utc_ns": time.time_ns()}


def clock_valid(value):
    require(type(value) is dict and set(value) == {"monotonic_ns", "utc_ns"}, "owner clock fields")
    integer(value["monotonic_ns"], 0, (1 << 63) - 1, "owner monotonic clock type/bound")
    integer(value["utc_ns"], 0, (1 << 63) - 1, "owner UTC clock type/bound")


def frame_identity(frame):
    require(type(frame) is dict and all(k in frame for k in FRAME_KEYS), "owner frame fields")
    value = {k: frame[k] for k in FRAME_KEYS}
    integer(value["ordinal"], 1, LIMITS["samples"], "owner frame ordinal")
    integer(value["pid"], 1, 0xffffffff, "owner frame PID")
    integer(value["bytes"], 1, LIMITS["frame_bytes"], "owner frame byte bound")
    require(type(value["phase"]) is str and re.fullmatch(r"[a-z0-9_]{1,64}", value["phase"]),
            "owner frame phase")
    require(type(value["file"]) is str
            and value["file"] == f'{value["ordinal"]:02d}-{value["phase"]}.raw', "owner frame filename")
    require(type(value["sha256"]) is str and SHA.fullmatch(value["sha256"]), "owner frame hash")
    return value


class NativeThreadApi:
    """Fixed-width Win32 declarations, independent of host ctypes long size."""
    def __init__(self):
        require(os.name == "nt" and C.sizeof(HANDLE) == 8, "native x64 Windows thread observation unavailable")
        kernel = C.WinDLL("kernel32", use_last_error=True)
        user = C.WinDLL("user32", use_last_error=True)

        def bind(dll, name, args, result):
            fn = getattr(dll, name)
            fn.argtypes, fn.restype = args, result
            return fn

        pointer = C.POINTER(FILETIME)
        self._window = bind(user, "GetWindowThreadProcessId", [HANDLE, C.POINTER(U32)], U32)
        self._open = bind(kernel, "OpenThread", [U32, BOOL, U32], HANDLE)
        self._tid = bind(kernel, "GetThreadId", [HANDLE], U32)
        self._pid = bind(kernel, "GetProcessIdOfThread", [HANDLE], U32)
        self._thread_times = bind(kernel, "GetThreadTimes", [HANDLE, pointer, pointer, pointer, pointer], BOOL)
        self._process_times = bind(kernel, "GetProcessTimes", [HANDLE, pointer, pointer, pointer, pointer], BOOL)
        self._flags = bind(kernel, "GetHandleInformation", [HANDLE, C.POINTER(U32)], BOOL)
        self._wait = bind(kernel, "WaitForSingleObject", [HANDLE, U32], U32)
        self._close = bind(kernel, "CloseHandle", [HANDLE], BOOL)

    @staticmethod
    def checked(value, name):
        if not value:
            raise OSError(C.get_last_error(), name)
        return value

    def window(self, hwnd):
        pid = U32()
        tid = self.checked(self._window(hwnd, C.byref(pid)), "GetWindowThreadProcessId")
        return {"pid": int(pid.value), "tid": int(tid)}

    def open(self, tid):
        return self.checked(self._open(ACCESS, False, tid), "OpenThread")

    def creation(self, handle, function, name):
        created, exited, kernel, user = (FILETIME() for _ in range(4))
        self.checked(function(handle, C.byref(created), C.byref(exited), C.byref(kernel), C.byref(user)), name)
        # The exit time of a live thread is undefined; never use or serialize it.
        return int(created.low) | (int(created.high) << 32)

    def process_creation(self, handle):
        return self.creation(handle, self._process_times, "GetProcessTimes")

    def thread(self, handle):
        tid = self.checked(self._tid(handle), "GetThreadId")
        pid = self.checked(self._pid(handle), "GetProcessIdOfThread")
        created = self.creation(handle, self._thread_times, "GetThreadTimes")
        flags = U32()
        self.checked(self._flags(handle, C.byref(flags)), "GetHandleInformation")
        return {"tid": int(tid), "pid": int(pid), "creation_filetime": created,
                "handle_flags": int(flags.value)}

    def wait(self, handle):
        result = int(self._wait(handle, 0))
        if result == 0xffffffff:
            raise OSError(C.get_last_error(), "WaitForSingleObject(owner thread), result=0xffffffff")
        return result

    def close(self, handle):
        self.checked(self._close(handle), "CloseHandle(owner thread)")


class OwnerThreadError(ValueError):
    def __init__(self, message, report):
        super().__init__(message)
        self.report = copy.deepcopy(report)


OBSERVATION_KEYS = {"pid", "hwnd", "tid", "image_sha256", "process_creation_filetime",
                    "thread_creation_filetime", "handle_flags", "handle_inheritable",
                    "wait_before_result", "wait_result", "window_before", "window_after",
                    "started", "finished"}


def observation_valid(value, initial=None):
    require(type(value) is dict and set(value) == OBSERVATION_KEYS, "owner observation fields")
    integer(value["pid"], 1, 0xffffffff, "owner PID")
    integer(value["tid"], 1, 0xffffffff, "owner TID")
    integer(value["hwnd"], 1, (1 << 64) - 2, "owner HWND")
    require(type(value["image_sha256"]) is str and SHA.fullmatch(value["image_sha256"]), "owner image hash")
    for key in ("process_creation_filetime", "thread_creation_filetime"):
        integer(value[key], 1, (1 << 64) - 1, "owner creation FILETIME")
    require(type(value["handle_flags"]) is int and value["handle_flags"] == 0
            and value["handle_inheritable"] is False, "owner handle flags/inheritance")
    require(type(value["wait_before_result"]) is int and value["wait_before_result"] == WAIT_TIMEOUT
            and type(value["wait_result"]) is int and value["wait_result"] == WAIT_TIMEOUT,
            f'owner thread is not continuously observed live: {value["wait_before_result"]!r}, {value["wait_result"]!r}')
    expected_window = {"pid": value["pid"], "tid": value["tid"]}
    require(same(value["window_before"], expected_window) and same(value["window_after"], expected_window),
            "owner HWND PID/TID changed")
    clock_valid(value["started"])
    clock_valid(value["finished"])
    require(value["started"]["monotonic_ns"] <= value["finished"]["monotonic_ns"], "owner clock went backwards")
    # Creation FILETIMEs identify the same held objects. Realtime can be
    # adjusted between creation and observation, so do not infer chronology
    # from process/thread creation values or compare them with sampled UTC.
    if initial is not None:
        for key in ("pid", "hwnd", "tid", "image_sha256", "process_creation_filetime", "thread_creation_filetime"):
            require(same(value[key], initial[key]), "owner held identity changed: " + key)


class OwnerThread:
    def __init__(self, owned, owner_hwnd, *, api=None, clock=None):
        self.owned, self.hwnd = owned, owner_hwnd
        self.api, self.clock = api, clock or clock_now
        self._handle = None
        self._initial = None
        self._samples = []
        self._close = None
        self._error = None
        self._last_monotonic = None
        self._nonce = None
        try:
            integer(owner_hwnd, 1, (1 << 64) - 2, "owner HWND")
            integer(owned.process.pid, 1, 0xffffffff, "owned process PID")
            require(type(owned.image_sha256) is str and SHA.fullmatch(owned.image_sha256), "owned process image hash")
            owned.live()
            self.api = api if api is not None else NativeThreadApi()
            started = self._now()
            before = self.api.window(self.hwnd)
            require(type(before) is dict and set(before) == {"pid", "tid"}, "owner window fields")
            require(type(before["pid"]) is int and before["pid"] == owned.process.pid, "owner HWND foreign PID")
            integer(before["tid"], 1, 0xffffffff, "owner TID")
            opened = self.api.open(before["tid"])
            integer(opened, 1, (1 << 64) - 2, "invalid opened owner thread handle")
            self._handle = opened
            value = self._observe(started, before)
            observation_valid(value)
            value["opened_access"] = ACCESS
            self._initial = value
        except BaseException as error:
            self._failure("initial", error)
            try:
                self.close()
            except BaseException:
                pass  # The close record preserves its error alongside the first failure.
            raise OwnerThreadError(str(error)[:512], self.report()) from error

    @property
    def initial(self):
        return copy.deepcopy(self._initial)

    def _now(self):
        value = self.clock()
        clock_valid(value)
        require(self._last_monotonic is None or self._last_monotonic <= value["monotonic_ns"],
                "owner clock went backwards")
        self._last_monotonic = value["monotonic_ns"]
        return copy.deepcopy(value)

    def _failure(self, operation, error):
        if self._error is None:
            self._error = error_record(operation, error)

    def _observe(self, started, before):
        self.owned.live()
        wait_before = self.api.wait(self._handle)
        require(type(wait_before) is int and wait_before == WAIT_TIMEOUT,
                f"owner thread not live before query: wait_result={wait_before!r}")
        process_created = self.api.process_creation(self.owned.handle)
        thread = self.api.thread(self._handle)
        require(type(thread) is dict and set(thread) == {"tid", "pid", "creation_filetime", "handle_flags"},
                "owner thread query fields")
        after = self.api.window(self.hwnd)
        wait_after = self.api.wait(self._handle)
        self.owned.live()
        finished = self._now()
        return {"pid": thread["pid"], "hwnd": self.hwnd, "tid": thread["tid"],
                "image_sha256": self.owned.image_sha256,
                "process_creation_filetime": process_created, "thread_creation_filetime": thread["creation_filetime"],
                "handle_flags": thread["handle_flags"], "handle_inheritable": bool(thread["handle_flags"] & 1),
                "wait_before_result": wait_before, "wait_result": wait_after,
                "window_before": before, "window_after": after, "started": started, "finished": finished}

    def sample(self, frame, verify_paused, *, nonce):
        try:
            require(self._close is None and self._error is None and self._initial is not None,
                    "owner observation is closed or failed")
            require(len(self._samples) < LIMITS["samples"], "owner sample count bound")
            projected = frame_identity(frame)
            require(projected["ordinal"] == len(self._samples) + 1 and projected["pid"] == self.owned.process.pid,
                    "owner frame order/PID differs")
            require(type(nonce) is str and NONCE.fullmatch(nonce)
                    and (self._nonce is None or self._nonce == nonce), "owner debugger nonce differs")
            verify_paused()
            self.owned.live()
            started = self._now()
            before = self.api.window(self.hwnd)
            value = self._observe(started, before)
            observation_valid(value, self._initial)
            verify_paused()
            row = {"ordinal": len(self._samples) + 1, "nonce": nonce, "frame": projected, **value}
            self._nonce = nonce
            self._samples.append(row)
            require(len(json.dumps(self.report(), allow_nan=False).encode()) <= LIMITS["report_bytes"], "owner report byte bound")
            return copy.deepcopy(row)
        except BaseException as error:
            self._failure("sample", error)
            raise OwnerThreadError(str(error)[:512], self.report()) from error

    def close(self):
        if self._close is not None:
            if self._close["error"] is not None:
                raise OwnerThreadError(self._close["error"]["message"], self.report())
            return copy.deepcopy(self._close)
        started = finished = None
        close_error = None
        try:
            started = self._now()
        except BaseException as error:
            close_error = error_record("close-clock", error)
        handle, self._handle = self._handle, None
        success = handle is None
        try:
            if handle is not None:
                self.api.close(handle)
                success = True
        except BaseException as error:
            close_error = error_record("close-handle", error)
        try:
            finished = self._now()
        except BaseException as error:
            close_error = close_error or error_record("close-clock", error)
        self._close = {"attempted": handle is not None, "success": success,
                       "started": started, "finished": finished, "error": close_error}
        if close_error is not None:
            self._error = self._error or close_error
            raise OwnerThreadError(close_error["message"], self.report())
        return copy.deepcopy(self._close)

    def report(self):
        complete = (self._error is None and self._initial is not None and self._close is not None
                    and self._close["success"] is True and bool(self._samples)
                    and self._samples[-1]["frame"]["phase"] == "detach")
        return copy.deepcopy({"schema": SCHEMA, "status": "failed" if self._error is not None else
                              "complete" if complete else "incomplete", "initial": self._initial,
                              "samples": self._samples, "close": self._close, "error": self._error,
                              "limits": LIMITS, "scope": SCOPE})


def validate(report, *, pid, hwnd, image_sha256, nonce, frames):
    """Validate a closed observation against an independently bound frame list."""
    require(type(report) is dict and set(report) == {"schema", "status", "initial", "samples", "close", "error", "limits", "scope"},
            "owner report fields")
    require(report["schema"] == SCHEMA and report["status"] == "complete" and report["error"] is None,
            "owner observation incomplete or failed")
    require(same(report["limits"], LIMITS) and same(report["scope"], SCOPE), "owner scope/limits differ")
    require(len(json.dumps(report, allow_nan=False).encode()) <= LIMITS["report_bytes"], "owner report byte bound")
    integer(pid, 1, 0xffffffff, "expected owner PID")
    integer(hwnd, 1, (1 << 64) - 2, "expected owner HWND")
    require(type(image_sha256) is str and SHA.fullmatch(image_sha256), "expected owner image hash")
    require(type(nonce) is str and NONCE.fullmatch(nonce), "expected owner nonce")
    initial = report["initial"]
    require(type(initial) is dict and set(initial) == OBSERVATION_KEYS | {"opened_access"}, "owner initial fields")
    observation_valid({k: initial[k] for k in OBSERVATION_KEYS})
    require(type(initial["opened_access"]) is int and initial["opened_access"] == ACCESS, "owner requested access differs")
    require(initial["pid"] == pid and initial["hwnd"] == hwnd and initial["image_sha256"] == image_sha256,
            "owner initial binding differs")
    require(type(frames) is list and 1 <= len(frames) <= LIMITS["samples"], "expected owner frame count")
    expected = [frame_identity(x) for x in frames]
    require(expected[0]["phase"] == "attached" and expected[-1]["phase"] == "detach",
            "owner frame lifecycle incomplete")
    samples = report["samples"]
    require(type(samples) is list and len(samples) == len(expected), "owner sample count differs")
    previous = initial["finished"]["monotonic_ns"]
    for index, (row, frame) in enumerate(zip(samples, expected), 1):
        require(type(row) is dict and set(row) == OBSERVATION_KEYS | {"ordinal", "nonce", "frame"}, "owner sample fields")
        require(type(row["ordinal"]) is int and row["ordinal"] == frame["ordinal"] == index
                and frame["pid"] == pid and row["nonce"] == nonce and same(row["frame"], frame),
                "owner sample frame/nonce/order binding differs")
        observation_valid({k: row[k] for k in OBSERVATION_KEYS}, initial)
        require(previous <= row["started"]["monotonic_ns"], "owner sample clock went backwards")
        previous = row["finished"]["monotonic_ns"]
    closed = report["close"]
    require(type(closed) is dict and set(closed) == {"attempted", "success", "started", "finished", "error"}
            and closed["attempted"] is True and closed["success"] is True and closed["error"] is None,
            "owner handle cleanup incomplete")
    clock_valid(closed["started"])
    clock_valid(closed["finished"])
    require(previous <= closed["started"]["monotonic_ns"] <= closed["finished"]["monotonic_ns"],
            "owner handle closed before final observed frame")
    return {"status": "verified-owner-thread", "owner_pid": pid, "owner_hwnd": hwnd,
            "owner_tid": initial["tid"], "process_creation_filetime": initial["process_creation_filetime"],
            "thread_creation_filetime": initial["thread_creation_filetime"], "samples": len(samples),
            "held_thread_handle_closed": True, "owner_live_before_htrace_and_through_detach": True,
            **SCOPE}
