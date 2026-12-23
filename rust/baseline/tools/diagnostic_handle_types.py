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
    def __init__(self, handle):
        self.handle = handle
        self.query = C.WinDLL("ntdll").NtQueryInformationProcess
        self.query.argtypes = [W.HANDLE, W.DWORD, C.c_void_p, W.DWORD, C.POINTER(W.DWORD)]
        self.query.restype = C.c_int32

    def sample(self):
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
                for i in range(count):
                    item = Entry.from_buffer(data, prefix + i * C.sizeof(Entry))
                    if not 0 < item.type_index <= 65535:
                        return dict(status="invalid-snapshot")
                    values[str(item.type_index)] += 1
                return dict(status="observed", count=count,
                            by_type=dict(sorted(values.items(), key=lambda row:int(row[0]))))
            if status & 0xffffffff not in (0xc0000004, 0xc0000023, 0x80000005):
                return dict(status="unavailable", ntstatus=f"{status & 0xffffffff:08x}")
            size = max(size * 2, needed.value)
        return dict(status="bounded-refusal")
