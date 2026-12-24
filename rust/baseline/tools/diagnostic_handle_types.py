"""CI-only numeric owned-process handle histogram.

The snapshot is an optional Windows diagnostic, not production code. It
queries only the retained Studio process handle. Never duplicates handles,
opens foreign processes, reads object names/addresses or retains raw entries.
The strict GetProcessHandleCount gate remains independent and mandatory.
"""
import ctypes as C
from collections import Counter
from ctypes import wintypes as W

MAX_BYTES = 2 * 1024 * 1024
MAX_HANDLES = 16384

class Entry(C.Structure):
    _fields_ = [("handle", C.c_size_t), ("handle_count", C.c_size_t),
                ("pointer_count", C.c_size_t), ("access", W.DWORD),
                ("type_index", W.DWORD), ("attributes", W.DWORD), ("reserved", W.DWORD)]

class OwnedHandleTypes:
    def __init__(self, handle, tracker=None):
        self.handle = handle
        self.tracker = tracker
        self.cohort = None
        self.query = C.WinDLL("ntdll").NtQueryInformationProcess
        self.query.argtypes = [W.HANDLE, W.DWORD, C.c_void_p, W.DWORD, C.POINTER(W.DWORD)]
        self.query.restype = C.c_int32

    def sample(self):
        self.cohort = None
        return self._sample()

    def _sample(self, known=None):
        # ProcessHandleInformation (51) is a diagnostic-only NT query.
        # Explicitly retain unavailable status if unsupported on the runner.
        size = 32768
        while size <= MAX_BYTES:
            data = C.create_string_buffer(size)
            needed = W.DWORD()
            status = self.query(self.handle, 51, data, size, C.byref(needed))
            if status == 0:
                prefix = 2 * C.sizeof(C.c_size_t)
                count = C.c_size_t.from_buffer(data).value
                end = prefix + count * C.sizeof(Entry)
                if not 0 < count <= MAX_HANDLES or end > size or needed.value > size:
                    return dict(status="invalid-snapshot")
                values = Counter()
                calibrated = {}
                signatures = [] if self.tracker is not None and known is None else None
                for i in range(count):
                    item = Entry.from_buffer(data, prefix + i * C.sizeof(Entry))
                    if not 0 < item.type_index <= 65535:
                        return dict(status="invalid-snapshot")
                    values[str(item.type_index)] += 1
                    if signatures is not None:
                        signatures.append((item.handle, item.type_index, item.access, item.attributes))
                    if known is not None and item.handle in known:
                        calibrated[known[item.handle]] = int(item.type_index)
                if known is not None:
                    if len(calibrated) != len(known) or len(set(calibrated.values())) != len(known):
                        return dict(status="invalid-calibration")
                    return dict(status="observed", types=calibrated)
                if signatures is not None:
                    self.cohort = self.tracker.observe(signatures)
                return dict(status="observed", count=count,
                            by_type=dict(sorted(values.items(), key=lambda row:int(row[0]))))
            if status & 0xffffffff not in (0xc0000004, 0xc0000023, 0x80000005):
                return dict(status="unavailable", ntstatus=f"{status & 0xffffffff:08x}")
            size = max(size * 2, needed.value)
        return dict(status="bounded-refusal")


def calibrate_known_types():
    """Map numeric type indexes using only the observer's own known objects.

    No target handle is duplicated, no kernel address/object name is read,
    and no handle value leaves this function. The mapping belongs only to
    this Windows runner/boot; unclassified types remain numeric.
    """
    import msvcrt
    import tempfile

    kernel = C.WinDLL("kernel32", use_last_error=True)
    owned = []
    known = {}

    def api(name, args, result=W.HANDLE):
        function = getattr(kernel, name)
        function.argtypes = args
        function.restype = result
        return function

    def add(label, value):
        if not value or value == C.c_void_p(-1).value:
            raise OSError(C.get_last_error(), "Cannot calibrate " + label)
        owned.append(value)
        known[int(value)] = label
        return value

    close = api("CloseHandle", [W.HANDLE], W.BOOL)
    try:
        pid = api("GetCurrentProcessId", [], W.DWORD)()
        tid = api("GetCurrentThreadId", [], W.DWORD)()
        process = add("Process", api("OpenProcess", [W.DWORD, W.BOOL, W.DWORD])(0x400, False, pid))
        add("Thread", api("OpenThread", [W.DWORD, W.BOOL, W.DWORD])(0x40, False, tid))
        add("Event", api("CreateEventW", [C.c_void_p, W.BOOL, W.BOOL, W.LPCWSTR])(None, False, False, None))
        add("Mutant", api("CreateMutexW", [C.c_void_p, W.BOOL, W.LPCWSTR])(None, False, None))
        add("Semaphore", api("CreateSemaphoreW", [C.c_void_p, W.LONG, W.LONG, W.LPCWSTR])(None, 0, 1, None))
        add("Timer", api("CreateWaitableTimerW", [C.c_void_p, W.BOOL, W.LPCWSTR])(None, False, None))
        add("Section", api("CreateFileMappingW", [W.HANDLE, C.c_void_p, W.DWORD, W.DWORD,
                                                  W.DWORD, W.LPCWSTR])(C.c_void_p(-1), None, 4, 0, 4096, None))
        add("IoCompletion", api("CreateIoCompletionPort", [W.HANDLE, W.HANDLE, C.c_size_t,
                                                          W.DWORD])(C.c_void_p(-1), None, 0, 1))
        add("Job", api("CreateJobObjectW", [C.c_void_p, W.LPCWSTR])(None, None))
        with tempfile.TemporaryFile() as file:
            known[int(msvcrt.get_osfhandle(file.fileno()))] = "File"
            return OwnedHandleTypes(process)._sample(known)
    finally:
        for handle in reversed(owned):
            close(handle)
