"""Read-only owned-window inventory and PID-scoped out-of-context WinEvents.

This observer never requests UIA, reads captions, injects a DLL, or sends a
message to Studio. HWND values describe observations, not object identities.
Only its own message thread receives WM_QUIT during cleanup.
"""
import ctypes as C
from ctypes import wintypes as W
import json
import threading
import time

MAX_ENUMERATED = 8192
MAX_WINDOWS = 256
MAX_EVENTS = 100_000
MAX_ACTIONS = 8192
CREATE, DESTROY = 0x8000, 0x8001
DRAIN_MESSAGE = 0x8030
CAPTURE_SCOPE = {
    "desktop": "EnumWindows and owned-root EnumChildWindows",
    "message_only": "FindWindowExW(HWND_MESSAGE) and owned-root EnumChildWindows",
    "events": "SetWinEventHook CREATE..DESTROY, exact PID, OUTOFCONTEXT",
    "captions": False,
    "uia": False,
    "target_messages": False,
    "target_handle_duplication": False,
}


class WindowsApi:
    def __init__(self):
        if C.sizeof(C.c_void_p) != 8:
            raise ValueError("window ownership observer requires the x64 runner")
        self.user = C.WinDLL("user32", use_last_error=True)
        self.kernel = C.WinDLL("kernel32", use_last_error=True)
        self.enum_callback = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
        self.event_callback = C.WINFUNCTYPE(None, W.HANDLE, W.DWORD, W.HWND,
                                          W.LONG, W.LONG, W.DWORD, W.DWORD)

        def bind(dll, name, result, *args):
            function = getattr(dll, name)
            function.restype, function.argtypes = result, list(args)
            return function

        self.enum_windows = bind(self.user, "EnumWindows", W.BOOL, self.enum_callback, W.LPARAM)
        self.enum_children = bind(self.user, "EnumChildWindows", W.BOOL,
                                  W.HWND, self.enum_callback, W.LPARAM)
        self.find_next_message = bind(self.user, "FindWindowExW", W.HWND,
                                      W.HWND, W.HWND, W.LPCWSTR, W.LPCWSTR)
        self.window_pid = bind(self.user, "GetWindowThreadProcessId", W.DWORD,
                               W.HWND, C.POINTER(W.DWORD))
        self.class_name = bind(self.user, "GetClassNameW", C.c_int,
                               W.HWND, W.LPWSTR, C.c_int)
        self.ancestor = bind(self.user, "GetAncestor", W.HWND, W.HWND, W.UINT)
        self.get_window = bind(self.user, "GetWindow", W.HWND, W.HWND, W.UINT)
        self.is_window = bind(self.user, "IsWindow", W.BOOL, W.HWND)
        self.visible = bind(self.user, "IsWindowVisible", W.BOOL, W.HWND)
        self.gui_resources = bind(self.user, "GetGuiResources", W.DWORD, W.HANDLE, W.DWORD)
        self.open_process = bind(self.kernel, "OpenProcess", W.HANDLE,
                                 W.DWORD, W.BOOL, W.DWORD)
        self.process_id = bind(self.kernel, "GetProcessId", W.DWORD, W.HANDLE)
        self.exit_code = bind(self.kernel, "GetExitCodeProcess", W.BOOL,
                              W.HANDLE, C.POINTER(W.DWORD))
        self.close_handle = bind(self.kernel, "CloseHandle", W.BOOL, W.HANDLE)
        self.current_thread = bind(self.kernel, "GetCurrentThreadId", W.DWORD)
        self.set_hook = bind(self.user, "SetWinEventHook", W.HANDLE,
                             W.DWORD, W.DWORD, W.HMODULE, self.event_callback,
                             W.DWORD, W.DWORD, W.DWORD)
        self.unhook = bind(self.user, "UnhookWinEvent", W.BOOL, W.HANDLE)
        self.peek = bind(self.user, "PeekMessageW", W.BOOL,
                         C.POINTER(W.MSG), W.HWND, W.UINT, W.UINT, W.UINT)
        self.get_message = bind(self.user, "GetMessageW", C.c_int,
                                C.POINTER(W.MSG), W.HWND, W.UINT, W.UINT)
        self.post_thread = bind(self.user, "PostThreadMessageW", W.BOOL,
                                W.DWORD, W.UINT, W.WPARAM, W.LPARAM)

    def ownership(self, hwnd):
        pid = W.DWORD()
        tid = self.window_pid(hwnd, C.byref(pid))
        return int(pid.value), int(tid)

    def metadata(self, hwnd, kind, pid, tid):
        name = C.create_unicode_buffer(256)
        length = self.class_name(hwnd, name, len(name))
        if not 0 < length < len(name) - 1:
            raise ValueError("class unavailable or beyond bound")
        result = dict(hwnd=int(hwnd), pid=pid, tid=tid, kind=kind,
                      class_name=name.value,
                      parent=int(self.ancestor(hwnd, 1) or 0),
                      owner=int(self.get_window(hwnd, 4) or 0),
                      visible=bool(self.visible(hwnd)))
        if self.ownership(hwnd) != (pid, tid) or not self.is_window(hwnd):
            raise ValueError("window retired or owner changed during read")
        return result

    def enumerate(self, callback):
        """Only PID reads precede the caller's filter; metadata follows it."""
        visited = 0
        failure = None

        def bounded(hwnd, kind):
            nonlocal visited, failure
            visited += 1
            if visited > MAX_ENUMERATED:
                failure = "enumeration bound"
                return False
            try:
                callback(int(hwnd), kind)
                return True
            except Exception as error:
                failure = str(error)
                return False

        roots = []

        @self.enum_callback
        def desktop(hwnd, _):
            if not bounded(hwnd, "desktop"):
                return False
            roots.append((int(hwnd), "desktop"))
            return True

        if not self.enum_windows(desktop, 0) and failure is None:
            failure = "EnumWindows failed"
        previous = None
        seen_messages = set()
        while failure is None:
            hwnd = self.find_next_message(W.HWND(-3), previous, None, None)
            if not hwnd:
                break
            hwnd = int(hwnd)
            if hwnd in seen_messages:
                failure = "message window enumeration repeated a handle"
                break
            seen_messages.add(hwnd)
            if not bounded(hwnd, "message"):
                break
            roots.append((hwnd, "message"))
            previous = hwnd
        for hwnd, kind in roots:
            if failure is not None:
                break
            # Only owned roots enter EnumChildWindows. Each returned
            # descendant is filtered again before class metadata is read;
            # a foreign child may exist below an owned root.
            if self.ownership(hwnd)[0] != callback.pid:
                continue

            @self.enum_callback
            def child(child_hwnd, _, kind=kind):
                return bounded(child_hwnd, kind)

            self.enum_children(hwnd, child, 0)  # API return value is unused.
        if failure:
            raise ValueError(failure)
        return visited


class Inventory:
    def __init__(self, api, pid):
        self.api, self.pid = api, pid

    def sample(self):
        windows = {}

        def observe(hwnd, kind):
            pid, tid = self.api.ownership(hwnd)
            if pid != self.pid:
                return
            if not tid:
                raise ValueError("owned window has no thread")
            if hwnd in windows:
                return
            if len(windows) >= MAX_WINDOWS:
                raise ValueError("owned window bound")
            windows[hwnd] = self.api.metadata(hwnd, kind, pid, tid)

        observe.pid = self.pid
        try:
            enumerated = self.api.enumerate(observe)
            # Verify the same HWND/TID scope again after enumeration. This
            # does not turn a recycled handle into a persistent identity.
            if any(self.api.ownership(hwnd) != (self.pid, row["tid"])
                   for hwnd, row in windows.items()):
                raise ValueError("window scope changed after enumeration")
            return dict(status="observed", windows=sorted(windows.values(), key=lambda row: row["hwnd"]),
                        enumerated=enumerated)
        except ValueError as error:
            return dict(status="unavailable", windows=[], error=str(error))


class WindowObserver:
    def __init__(self, pid, folder):
        self.pid = pid
        self.api = WindowsApi()
        self.origin = time.monotonic_ns()
        self.handle = self.api.open_process(0x00100400, False, pid)
        if not self.handle or self.api.process_id(self.handle) != pid:
            if self.handle:
                self.api.close_handle(self.handle)
            raise ValueError("owned window observer process handle absent")
        self.inventory = Inventory(self.api, pid)
        self.rows, self.actions = [], []
        self.events, self.event_count, self.overflow = [], 0, False
        self.event_lock = threading.Lock()
        self.events_file = None
        self.rows_file = None
        self.ready = threading.Event()
        self.stopping = threading.Event()
        self.drained = threading.Event()
        self.barrier_requested_us = None
        self.barrier_observed_us = None
        self.thread_id = None
        self.thread = None
        self.error = None
        self.final = None
        self.hook_installed = False
        self.hook_removed = False
        try:
            self.events_file = (folder / "window-events.jsonl").open("xb")
            self.rows_file = (folder / "window-samples.jsonl").open("xb")
            self.thread = threading.Thread(target=self._listen, daemon=True)
            self.thread.start()
            if not self.ready.wait(5) or not self.hook_installed:
                raise ValueError("PID-scoped window event observer failed to start")
        except BaseException:
            self.finish()
            raise

    def elapsed_us(self):
        return (time.monotonic_ns() - self.origin) // 1000

    def _listen(self):
        hook = None
        try:
            self.thread_id = int(self.api.current_thread())
            message = W.MSG()
            self.api.peek(C.byref(message), None, 0, 0, 0)

            @self.api.event_callback
            def callback(_, event, hwnd, object_id, child_id, tid, native_ms):
                if event not in (CREATE, DESTROY) or not hwnd or object_id != 0 or child_id != 0:
                    return
                # SetWinEventHook filters the originating process even for
                # destroyed HWNDs which can no longer answer PID queries.
                with self.event_lock:
                    if self.event_count >= MAX_EVENTS:
                        self.overflow = True
                        return
                    self.event_count += 1
                    self.events.append(dict(ordinal=self.event_count, pid=self.pid,
                        tid=int(tid), hwnd=int(hwnd), event=int(event), native_ms=int(native_ms),
                        observed_us=self.elapsed_us()))

            # OUTOFCONTEXT=0: no DLL or code enters the observed process.
            hook = self.api.set_hook(CREATE, DESTROY, None, callback, self.pid, 0, 0)
            if not hook:
                raise ValueError("SetWinEventHook failed")
            self.hook_installed = True
            self.ready.set()
            if not self.stopping.is_set():
                while True:
                    result = self.api.get_message(C.byref(message), None, 0, 0)
                    if result == 0:
                        break
                    if result < 0:
                        raise ValueError("observer GetMessage failed")
                    if message.message == DRAIN_MESSAGE:
                        # A private posted-message acknowledgement keeps
                        # the existing loop pumping queued internal events
                        # before cleanup. It is not a target/COM reset or
                        # proof that asynchronous delivery is exhaustive.
                        self.barrier_observed_us = self.elapsed_us()
                        self.drained.set()
        except BaseException as error:
            self.error = f"{type(error).__name__}: {error}"
        finally:
            if hook:
                self.hook_removed = bool(self.api.unhook(hook))
            self.ready.set()

    def _drain_events(self):
        with self.event_lock:
            records, self.events = self.events, []
        if self.events_file is not None:
            for row in records:
                self.events_file.write((json.dumps(row, sort_keys=True) + "\n").encode())
            self.events_file.flush()

    def sample(self, phase, index, resources):
        code = W.DWORD()
        if (self.api.process_id(self.handle) != self.pid or
                not self.api.exit_code(self.handle, C.byref(code)) or code.value != 259):
            raise ValueError("window inventory lost its retained live Studio process")
        started = self.elapsed_us()
        snapshot = self.inventory.sample()
        user_after = int(self.api.gui_resources(self.handle, 1))
        row = dict(ordinal=len(self.rows) + 1, phase=phase, index=index, pid=self.pid,
                   start_us=started, end_us=self.elapsed_us(), resources=resources,
                   user_objects_after=user_after, snapshot=snapshot)
        self.rows.append(row)
        self.rows_file.write((json.dumps(row, sort_keys=True) + "\n").encode())
        self.rows_file.flush()
        self._drain_events()

    def action(self, label, operation, start_us, succeeded):
        if len(self.actions) >= MAX_ACTIONS:
            raise ValueError("window observation action bound")
        self.actions.append(dict(ordinal=len(self.actions) + 1, label=label, operation=operation,
                                 start_us=start_us, end_us=self.elapsed_us(), succeeded=succeeded))

    def finish(self):
        if self.final is not None:
            return self.final
        if self.thread is not None and self.thread.is_alive() and self.hook_installed:
            self.barrier_requested_us = self.elapsed_us()
            if (not self.api.post_thread(self.thread_id, DRAIN_MESSAGE, 0, 0)
                    or not self.drained.wait(2)):
                self.error = "observer delivery barrier did not complete on its own thread"
        self.stopping.set()
        if self.thread is not None and self.thread.is_alive():
            if self.thread_id is not None and not self.api.post_thread(self.thread_id, 0x12, 0, 0):
                self.error = "observer WM_QUIT could not reach its own thread"
            self.thread.join(5)
        self._drain_events()
        for output in (self.events_file, self.rows_file):
            if output is not None:
                output.close()
        code = W.DWORD()
        observed_exit = bool(self.api.exit_code(self.handle, C.byref(code)))
        exit_code = int(code.value) if observed_exit else None
        self.api.close_handle(self.handle)
        self.final = dict(pid=self.pid, scope=CAPTURE_SCOPE, sample_count=len(self.rows),
                    event_count=self.event_count, event_overflow=self.overflow,
                    hook_installed=self.hook_installed, hook_removed=self.hook_removed,
                    observer_thread_stopped=self.thread is None or not self.thread.is_alive(),
                    barrier_requested_us=self.barrier_requested_us,
                    barrier_observed_us=self.barrier_observed_us,
                    observed_process_exit=exit_code, error=self.error, actions=self.actions)
        return self.final
