"""Read-only, bounded metadata for windows of one retained Studio process.

This optional observer does not drive Studio and never reads titles, sends
messages, opens or closes observed handles, or names kernel handle types.
Its enumerations are not an atomic census of windows or all USER objects.
"""
import ctypes as C
from ctypes import wintypes as W
import sys
import time

MAX_CANDIDATES = 4096
MAX_OWNED = 256
MAX_CLASS_CHARS = 256
MAX_CAPTURE_NS = 250_000_000
BOUNDS = dict(candidates=MAX_CANDIDATES, owned_windows=MAX_OWNED,
              class_buffer_chars=MAX_CLASS_CHARS, capture_ns=MAX_CAPTURE_NS)
REASONS = frozenset(("candidate-bound", "window-bound", "time-bound",
                    "stale-process", "stale-owner", "stale-window",
                    "changed-window", "class-unavailable", "class-truncated",
                    "enumeration-failed", "enumeration-repeated", "empty-owner"))


class Refused(ValueError):
    def __init__(self, reason):
        if reason not in REASONS:
            raise ValueError("unknown window observation refusal")
        self.reason = reason
        super().__init__(reason)


class NativeWindows:
    """Only read-only Win32 queries; the process handle is borrowed."""
    def __init__(self):
        if sys.platform != "win32":
            raise ValueError("owned window observation requires Windows")
        self.user = C.WinDLL("user32", use_last_error=True)
        self.kernel = C.WinDLL("kernel32", use_last_error=True)
        self.callback = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)

        def api(dll, name, result, *args):
            fn = getattr(dll, name)
            fn.restype, fn.argtypes = result, args
            return fn

        self._top = api(self.user, "EnumWindows", W.BOOL, self.callback, W.LPARAM)
        self._children = api(self.user, "EnumChildWindows", W.BOOL, W.HWND,
                             self.callback, W.LPARAM)
        self._message = api(self.user, "FindWindowExW", W.HWND, W.HWND,
                            W.HWND, W.LPCWSTR, W.LPCWSTR)
        self._identity = api(self.user, "GetWindowThreadProcessId", W.DWORD,
                             W.HWND, C.POINTER(W.DWORD))
        self._class = api(self.user, "GetClassNameW", C.c_int, W.HWND,
                          W.LPWSTR, C.c_int)
        self._visible = api(self.user, "IsWindowVisible", W.BOOL, W.HWND)
        self._parent = api(self.user, "GetAncestor", W.HWND, W.HWND, W.UINT)
        self._owner = api(self.user, "GetWindow", W.HWND, W.HWND, W.UINT)
        self._exists = api(self.user, "IsWindow", W.BOOL, W.HWND)
        self._process = api(self.kernel, "GetProcessId", W.DWORD, W.HANDLE)

    def process_id(self, handle):
        return int(self._process(handle))

    def identity(self, hwnd):
        pid = W.DWORD()
        tid = int(self._identity(hwnd, C.byref(pid)))
        return tid, int(pid.value) if tid else 0

    def exists(self, hwnd):
        return bool(self._exists(hwnd))

    def metadata(self, hwnd):
        name = C.create_unicode_buffer(MAX_CLASS_CHARS)
        length = self._class(hwnd, name, len(name))
        if length <= 0:
            raise Refused("class-unavailable")
        if length >= len(name) - 1:
            raise Refused("class-truncated")
        return dict(class_name=name.value, visible=bool(self._visible(hwnd)),
                    parent_hwnd=int(self._parent(hwnd, 1) or 0),
                    owner_hwnd=int(self._owner(hwnd, 4) or 0))

    def _enumerate(self, function, visit, parent=None):
        failures = []

        @self.callback
        def callback(hwnd, _):
            # Exceptions must not cross a ctypes callback boundary.
            try:
                visit(int(hwnd))
                return True
            except BaseException as error:
                failures.append(error)
                return False

        if parent is None:
            result = function(callback, 0)
        else:
            # EnumChildWindows' return value is explicitly unused by Win32.
            function(parent, callback, 0)
            result = True
        if failures:
            if isinstance(failures[0], Refused):
                raise failures[0]
            raise Refused("enumeration-failed") from failures[0]
        if not result:
            raise Refused("enumeration-failed")

    def top_windows(self, visit):
        self._enumerate(self._top, visit)

    def child_windows(self, parent, visit):
        self._enumerate(self._children, visit, parent)

    def next_message_window(self, after):
        C.set_last_error(0)
        # NULL class and title: do not query or compare any window title.
        hwnd = self._message(C.c_void_p(-3), after or None, None, None)
        if not hwnd and C.get_last_error():
            raise Refused("enumeration-failed")
        return int(hwnd or 0)


class OwnedWindows:
    def __init__(self, api, process_handle, pid, owner_hwnd, clock=time.monotonic_ns):
        if (type(process_handle) is not int or process_handle <= 0
                or type(pid) is not int or pid <= 0
                or type(owner_hwnd) is not int or owner_hwnd <= 0):
            raise ValueError("retained process and owner identity required")
        self.api, self.process_handle = api, process_handle
        self.pid, self.owner_hwnd, self.clock = pid, owner_hwnd, clock
        self.owner_tid = None

    def _guard(self):
        if self.api.process_id(self.process_handle) != self.pid:
            raise Refused("stale-process")
        tid, pid = self.api.identity(self.owner_hwnd)
        if not tid or pid != self.pid or not self.api.exists(self.owner_hwnd):
            raise Refused("stale-owner")
        if self.owner_tid is not None and tid != self.owner_tid:
            raise Refused("stale-owner")
        self.owner_tid = tid

    def sample(self):
        started = self.clock()
        candidates, rows, all_candidates = 0, {}, set()

        def bounded():
            if self.clock() - started > MAX_CAPTURE_NS:
                raise Refused("time-bound")

        def read(hwnd):
            bounded()
            tid, pid = self.api.identity(hwnd)
            if not tid or not self.api.exists(hwnd):
                raise Refused("stale-window")
            if pid != self.pid:
                return None
            metadata = self.api.metadata(hwnd)
            if self.api.identity(hwnd) != (tid, pid) or not self.api.exists(hwnd):
                raise Refused("changed-window")
            return dict(hwnd=hwnd, pid=pid, tid=tid, **metadata)

        def visit(hwnd):
            nonlocal candidates
            bounded()
            candidates += 1
            if candidates > MAX_CANDIDATES:
                raise Refused("candidate-bound")
            all_candidates.add(hwnd)
            row = read(hwnd)
            if row is not None:
                if hwnd in rows and rows[hwnd] != row:
                    raise Refused("changed-window")
                rows[hwnd] = row
                if len(rows) > MAX_OWNED:
                    raise Refused("window-bound")

        try:
            self._guard()
            roots, seen_roots = [], set()

            def root(hwnd):
                if hwnd in seen_roots:
                    raise Refused("enumeration-repeated")
                seen_roots.add(hwnd)
                roots.append(hwnd)
                visit(hwnd)

            self.api.top_windows(root)
            # Also inspect children of foreign roots, retaining metadata only
            # after the child's PID check (cross-process parenting exists).
            for hwnd in roots:
                bounded()
                self.api.child_windows(hwnd, visit)
            after, seen_messages = 0, set()
            while True:
                bounded()
                hwnd = self.api.next_message_window(after)
                if not hwnd:
                    break
                if hwnd in seen_messages:
                    raise Refused("enumeration-repeated")
                seen_messages.add(hwnd)
                visit(hwnd)
                self.api.child_windows(hwnd, visit)
                after = hwnd
            # Re-read every accepted row. Refuse an observed identity,
            # visibility, parent or class change; do not publish partial rows.
            for hwnd, previous in rows.items():
                if read(hwnd) != previous:
                    raise Refused("changed-window")
            self._guard()
            bounded()
            if self.owner_hwnd not in rows:
                raise Refused("empty-owner")
            result = dict(status="observed", windows=[rows[h] for h in sorted(rows)])
        except Refused as error:
            result = dict(status="refused", reason=error.reason, windows=[])
        finished = self.clock()
        if result["status"] == "observed" and finished - started > MAX_CAPTURE_NS:
            result = dict(status="refused", reason="time-bound", windows=[])
        return dict(**result, pid=self.pid, owner_hwnd=self.owner_hwnd,
                    started_ns=started, finished_ns=finished,
                    enumerated_candidates=candidates,
                    distinct_candidates=len(all_candidates))
