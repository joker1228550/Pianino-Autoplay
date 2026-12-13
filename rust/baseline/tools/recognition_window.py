"""Drive the owned Win32 recognition window through its actual child controls.

No mock worker, injected internal state, keyboard hook or extra inference.
The fixture caller independently inspects all durable bytes and receipts.
"""
import ctypes as C
from ctypes import wintypes as W
import subprocess
import time

U = C.WinDLL("user32", use_last_error=True)
P = C.c_size_t
I = C.c_ssize_t
ENUM = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)


def api(name, restype, *args):
    fn = getattr(U, name)
    fn.restype = restype
    fn.argtypes = args
    return fn


enum_windows = api("EnumWindows", W.BOOL, ENUM, W.LPARAM)
window_pid = api("GetWindowThreadProcessId", W.DWORD, W.HWND, C.POINTER(W.DWORD))
class_name = api("GetClassNameW", C.c_int, W.HWND, W.LPWSTR, C.c_int)
child = api("GetDlgItem", W.HWND, W.HWND, C.c_int)
is_enabled = api("IsWindowEnabled", W.BOOL, W.HWND)
is_visible = api("IsWindowVisible", W.BOOL, W.HWND)
send = api("SendMessageTimeoutW", P, W.HWND, W.UINT, P, I, W.UINT,
           W.UINT, C.POINTER(P))
post = api("PostMessageW", W.BOOL, W.HWND, W.UINT, P, I)

get_rect = api("GetWindowRect", W.BOOL, W.HWND, C.POINTER(W.RECT))
get_client = api("GetClientRect", W.BOOL, W.HWND, C.POINTER(W.RECT))
client_to_screen = api("ClientToScreen", W.BOOL, W.HWND, C.POINTER(W.POINT))
get_dpi = api("GetDpiForWindow", W.UINT, W.HWND)
set_dpi = api("SetThreadDpiAwarenessContext", W.HANDLE, W.HANDLE)

ROOT, CONNECT, INIT, MODEL, WAV, PLAN, ADD, LIST = range(101, 109)
REFRESH, RUN, CANCEL, RECOVER, RETRY, VERIFY, OUTPUT, EXPORT, STATUS, DETAIL, PROGRESS = range(109, 120)


def check(condition, message):
    if not condition:
        raise AssertionError(message)


class Window:
    def __init__(self, exe):
        check(set_dpi(C.c_void_p(-4)), "Cannot use physical pixel coordinates")
        self.process = subprocess.Popen([str(exe), "--recognition-queue"])
        self.hwnd = None
        self.clicks = 0
        try:
            self.wait(self.locate, "recognition window creation", 15)
        except BaseException:
            self.abort()
            raise

    def locate(self):
        found = []

        @ENUM
        def inspect(hwnd, _):
            pid = W.DWORD()
            window_pid(hwnd, C.byref(pid))
            if pid.value == self.process.pid and is_visible(hwnd):
                name = C.create_unicode_buffer(128)
                class_name(hwnd, name, len(name))
                if name.value == "Pianino.Neon.Recognition.M1":
                    found.append(hwnd)
            return True

        enum_windows(inspect, 0)
        if found:
            self.hwnd = found[0]
            return all(child(self.hwnd, i) for i in range(101, 120))
        return False

    def message(self, hwnd, msg, wp=0, lp=0):
        result = P()
        ok = send(hwnd, msg, wp, lp, 0x0002, 3000, C.byref(result))
        check(ok, f"Window message {msg:#x} timed out")
        return I(result.value).value

    def control(self, id):
        hwnd = child(self.hwnd, id)
        check(hwnd, f"Missing control {id}")
        return hwnd

    def text(self, id):
        hwnd = self.control(id)
        buf = C.create_unicode_buffer(32768)
        self.message(hwnd, 0x000D, len(buf), C.addressof(buf))
        return buf.value

    def set(self, id, value):
        buf = C.create_unicode_buffer(str(value))
        check(self.message(self.control(id), 0x000C, 0, C.addressof(buf)),
              f"Cannot set control {id}")

    def enabled(self, id):
        return bool(is_enabled(self.control(id)))

    def row(self, index=0):
        hwnd = self.control(LIST)
        n = self.message(hwnd, 0x018B)  # LB_GETCOUNT
        if n <= index:
            return ""
        length = self.message(hwnd, 0x018A, index)
        check(0 <= length <= 2048, "Invalid list item length")
        buf = C.create_unicode_buffer(length + 1)
        self.message(hwnd, 0x0189, index, C.addressof(buf))
        return buf.value

    def wait(self, predicate, description, seconds=15):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            check(self.process.poll() is None, f"Window exited: {description}")
            if predicate():
                return
            time.sleep(.05)
        detail = self.text(STATUS) if self.hwnd and child(self.hwnd, STATUS) else ""
        raise AssertionError(f"{description}: {detail}")

    def click(self, id):
        self.wait(lambda: self.enabled(id), f"button {id} enabled")
        # BM_CLICK exercises the real push-button notification and owner route.
        self.message(self.control(id), 0x00F5)
        self.clicks += 1

    def expect_row(self, id, attempt, status, seconds=15):
        prefix = f"{id}  |  №{attempt}  |  "
        self.wait(lambda: self.row() == prefix + status,
                  f"attempt {attempt}: {status}", seconds)

    def geometry(self):
        client = W.RECT()
        origin = W.POINT()
        check(get_client(self.hwnd, C.byref(client)), "Missing client geometry")
        check(client_to_screen(self.hwnd, C.byref(origin)), "Missing client origin")
        rects = []
        for id in list(range(101, 120)) + list(range(201, 206)):
            rect = W.RECT()
            check(get_rect(self.control(id), C.byref(rect)), f"Missing rectangle {id}")
            x, y = rect.left - origin.x, rect.top - origin.y
            r, b = rect.right - origin.x, rect.bottom - origin.y
            check(0 <= x < r <= client.right and 0 <= y < b <= client.bottom,
                  f"Control {id} outside client: {(x, y, r, b)}")
            for prev, a, c, d, e in rects:
                check(max(x, a) >= min(r, d) or max(y, c) >= min(b, e),
                      f"Overlapping controls {prev}, {id}")
            rects.append((id, x, y, r, b))
        dpi = get_dpi(self.hwnd)
        check(dpi > 0 and client.right == 764 * dpi // 96
              and client.bottom == 570 * dpi // 96,
              "Unexpected DPI-aware client area")
        return {"dpi": dpi, "client": [client.right, client.bottom],
                "controls": len(rects), "overlaps": 0}

    def abort(self):
        if self.process.poll() is None:
            self.process.kill()
            self.process.wait(timeout=5)

    def close(self):
        if self.process.poll() is None:
            post(self.hwnd, 0x0010, 0, 0)
            self.process.wait(timeout=8)
        check(self.process.returncode == 0, "Recognition window did not close cleanly")

    def __enter__(self):
        return self

    def __exit__(self, typ, value, trace):
        if typ is not None:
            self.abort()
        else:
            try:
                self.close()
            finally:
                self.abort()
        return False
