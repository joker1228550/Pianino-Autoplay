"""Drive the owned Win32 recognition window through its actual child controls.

No mock worker, injected internal state, keyboard hook or extra inference.
The fixture caller independently inspects all durable bytes and receipts.
"""
import ctypes as C
from ctypes import wintypes as W
from collections import Counter
import hashlib
import os
import struct
import subprocess
import time
import zlib

U = C.WinDLL("user32", use_last_error=True)
G = C.WinDLL("gdi32", use_last_error=True)
P = C.c_size_t
I = C.c_ssize_t
ENUM = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)


def api(name, restype, *args, dll=U):
    fn = getattr(dll, name)
    fn.restype = restype
    fn.argtypes = args
    return fn


enum_windows = api("EnumWindows", W.BOOL, ENUM, W.LPARAM)
window_pid = api("GetWindowThreadProcessId", W.DWORD, W.HWND, C.POINTER(W.DWORD))
class_name = api("GetClassNameW", C.c_int, W.HWND, W.LPWSTR, C.c_int)
child = api("GetDlgItem", W.HWND, W.HWND, C.c_int)
is_enabled = api("IsWindowEnabled", W.BOOL, W.HWND)
is_visible = api("IsWindowVisible", W.BOOL, W.HWND)
foreground_window = api("GetForegroundWindow", W.HWND)
send = api("SendMessageTimeoutW", P, W.HWND, W.UINT, P, I, W.UINT,
           W.UINT, C.POINTER(P))
post = api("PostMessageW", W.BOOL, W.HWND, W.UINT, P, I)

get_rect = api("GetWindowRect", W.BOOL, W.HWND, C.POINTER(W.RECT))
get_client = api("GetClientRect", W.BOOL, W.HWND, C.POINTER(W.RECT))
client_to_screen = api("ClientToScreen", W.BOOL, W.HWND, C.POINTER(W.POINT))
get_dpi = api("GetDpiForWindow", W.UINT, W.HWND)
set_dpi = api("SetThreadDpiAwarenessContext", W.HANDLE, W.HANDLE)
print_window = api("PrintWindow", W.BOOL, W.HWND, W.HDC, W.UINT)
get_object = api("GetObjectW", C.c_int, W.HANDLE, C.c_int, C.c_void_p, dll=G)
create_font = api("CreateFontIndirectW", W.HANDLE, C.c_void_p, dll=G)
select_object = api("SelectObject", W.HANDLE, W.HDC, W.HANDLE, dll=G)
text_extent = api("GetTextExtentPoint32W", W.BOOL, W.HDC, W.LPCWSTR,
                  C.c_int, C.POINTER(W.SIZE), dll=G)
create_dc = api("CreateCompatibleDC", W.HDC, W.HDC, dll=G)
create_dib = api("CreateDIBSection", W.HANDLE, W.HDC, C.c_void_p, W.UINT,
                 C.POINTER(C.c_void_p), W.HANDLE, W.DWORD, dll=G)
delete_dc = api("DeleteDC", W.BOOL, W.HDC, dll=G)
delete_object = api("DeleteObject", W.BOOL, W.HANDLE, dll=G)
system_parameters = api("SystemParametersInfoW", W.BOOL, W.UINT, W.UINT, C.c_void_p, W.UINT)


class HighContrast(C.Structure):
    _fields_ = [("size", W.UINT), ("flags", W.DWORD), ("scheme", C.c_void_p)]


def high_contrast():
    info = HighContrast()
    info.size = C.sizeof(info)
    return not system_parameters(0x42, info.size, C.byref(info), 0) or bool(info.flags & 1)


def png_bytes(width, height, rgb):
    def chunk(kind, data):
        return (struct.pack(">I", len(data)) + kind + data +
                struct.pack(">I", zlib.crc32(kind + data) & 0xffffffff))

    stride = width * 3
    rows = b"".join(b"\0" + rgb[i:i + stride] for i in range(0, len(rgb), stride))
    return (b"\x89PNG\r\n\x1a\n" +
            chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)) +
            chunk(b"IDAT", zlib.compress(rows, 6)) + chunk(b"IEND", b""))

ROOT, CONNECT, INIT, MODEL, WAV, PLAN, ADD, LIST = range(101, 109)
REFRESH, RUN, CANCEL, RECOVER, RETRY, VERIFY, OUTPUT, EXPORT, STATUS, DETAIL, PROGRESS = range(109, 120)
CHECK_CACHE, SAVE_WINDOWS, RESUME, INIT_DETTATO = range(120, 124)
OPEN_STUDIO = 124
RANGE_START, RANGE_END = 125, 126
MODELS = 127
OPTIONS, LISTEN, STOP_LISTEN, ENGINE_HELP = 128, 129, 130, 131


def check(condition, message):
    if not condition:
        raise AssertionError(message)


class Window:
    def __init__(self, exe, layout_dpi=None):
        check(set_dpi(C.c_void_p(-4)), "Cannot use physical pixel coordinates")
        self.layout_dpi = layout_dpi
        args = [str(exe), "--recognition-queue"]
        if layout_dpi is not None:
            args += ["--ci", "--layout-dpi", str(layout_dpi)]
        self.process = subprocess.Popen(args)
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
            return all(child(self.hwnd, i) for i in range(101, 123))
        return False

    def message(self, hwnd, msg, wp=0, lp=0):
        result = P()
        ok = send(hwnd, msg, wp, lp, 0x0002, 3000, C.byref(result))
        check(ok, f"Window message {msg:#x} timed out")
        return I(result.value).value

    def studio_ready(self):
        """For Preview subclasses: HWND creation precedes explicit file loading."""
        if self.hwnd is None:
            return False
        # Older pinned executables return -1 for unknown metrics. Only the
        # explicit startup kind opts into this document-loading protocol.
        metric = lambda key: self.message(self.hwnd, 0x8152, key)
        if metric(695) == 3:
            if metric(690) or metric(691):
                return False
            check(metric(697) == 1, "explicit startup did not install its document")
        return True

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
        for id in list(range(101, 132)) + list(range(201, 209)):
            rect = W.RECT()
            check(get_rect(self.control(id), C.byref(rect)), f"Missing rectangle {id}")
            x, y = rect.left - origin.x, rect.top - origin.y
            r, b = rect.right - origin.x, rect.bottom - origin.y
            check(0 <= x < r <= client.right and 0 <= y < b <= client.bottom,
                  f"Control {id} outside client {(client.right, client.bottom)}: "
                  f"{(x, y, r, b)}, preview DPI={self.layout_dpi}, "
                  f"window DPI={get_dpi(self.hwnd)}")
            for prev, a, c, d, e in rects:
                check(max(x, a) >= min(r, d) or max(y, c) >= min(b, e),
                      f"Overlapping controls {prev}, {id}")
            rects.append((id, x, y, r, b))
        dpi = get_dpi(self.hwnd)
        candidates = [self.layout_dpi] if self.layout_dpi else range(1, dpi + 1)
        scales = [d for d in candidates
                  if client.right == 764 * d // 96 and client.bottom == 570 * d // 96]
        check(len(scales) == 1 and dpi > 0, "Unexpected DPI-aware client area")
        layout_dpi = scales[0]
        labels = {CONNECT, INIT, INIT_DETTATO, PLAN, ADD, REFRESH, RUN, CANCEL, RECOVER,
                  RETRY, VERIFY, EXPORT, OPEN_STUDIO, CHECK_CACHE, SAVE_WINDOWS, RESUME, MODELS,
                  OPTIONS, LISTEN, STOP_LISTEN, ENGINE_HELP,
                  201, 202, 203, 204, 205, 206, 207, 208}
        for id, x, y, r, b in rects:
            hwnd = self.control(id)
            font = self.message(hwnd, 0x31)  # WM_GETFONT
            logfont = C.create_string_buffer(92)  # LOGFONTW
            check(font and get_object(font, len(logfont), logfont) == len(logfont),
                  f"Missing scalable font {id}")
            height, = struct.unpack_from("<i", logfont.raw)
            check(height == -(14 * layout_dpi // 96), f"Wrong font scale for {id}")
            if id in labels:
                # A foreign process's HFONT can be queried but cannot
                # reliably be selected into our GDI DC. Recreate the
                # exact read-back LOGFONTW locally, not a guessed font.
                local_font = create_font(logfont)
                check(local_font, f"Cannot recreate measured font {id}")
                dc = create_dc(None)
                if not dc:
                    delete_object(local_font)
                    raise AssertionError(f"Cannot create measurement DC {id}")
                old = select_object(dc, local_font)
                try:
                    label = self.text(id)
                    size = W.SIZE()
                    check(old and text_extent(dc, label, len(label), C.byref(size)),
                          f"Cannot measure label {id}")
                    padding = 8 if id < 200 else 0
                    check(size.cx <= r - x - padding and size.cy <= b - y,
                          f"Clipped label {id}: {label}, text {(size.cx, size.cy)}, "
                          f"control {(r-x, b-y)}, layout DPI={layout_dpi}")
                finally:
                    if old:
                        select_object(dc, old)
                    delete_dc(dc)
                    delete_object(local_font)
        return {"dpi": dpi, "layout_dpi": layout_dpi, "client": [client.right, client.bottom],
                "controls": len(rects), "overlaps": 0, "labels_fitted": len(labels),
                "fonts_checked": len(rects), "preview_only": self.layout_dpi is not None}

    def capture(self, path):
        # Print only the owned HWND (including its actual native children).
        # No desktop screenshot, no synthetic drawing of the application.
        geo = self.geometry()
        width, height = geo["client"]
        dc = create_dc(None)
        check(dc, "Cannot allocate capture DC")
        bits = C.c_void_p()
        header = C.create_string_buffer(struct.pack("<IiiHHIIiiII", 40, width, -height, 1, 32,
                             0, width * height * 4, 0, 0, 0, 0))
        bitmap = None
        old = None
        try:
            bitmap = create_dib(dc, header, 0, C.byref(bits), None, 0)
            check(bitmap and bits.value, "Cannot allocate capture DIB")
            old = select_object(dc, bitmap)
            check(old, "Cannot select capture DIB")
            high = high_contrast()
            for flags in (3, 1):
                C.memset(bits, 0, width * height * 4)
                if not print_window(self.hwnd, dc, flags):
                    continue
                raw = C.string_at(bits, width * height * 4)
                rgb = bytearray(width * height * 3)
                rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
                colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
                if high:
                    valid = len(colors) >= 8
                else:
                    # Exact shared Neon background, surface, border and
                    # cyan text/edges must all occur in the captured window.
                    valid = (colors[(8, 9, 20)] > 1000 and
                             colors[(20, 22, 43)] > 1000 and
                             colors[(43, 48, 75)] > 30 and
                             colors[(68, 255, 223)] > 20 and len(colors) >= 16)
                if valid:
                    break
            else:
                raise AssertionError("Blank/clipped or wrong-theme native recognition frame")
            data = png_bytes(width, height, rgb)
            with path.open("xb") as file:
                file.write(data)
            return {"file": path.name, "sha256": hashlib.sha256(data).hexdigest(),
                    "width": width, "height": height, "colors": len(colors),
                    "theme": "system-high-contrast" if high else "neon",
                    "capture_flags": flags}
        finally:
            if old:
                select_object(dc, old)
            if bitmap:
                delete_object(bitmap)
            delete_dc(dc)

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


class HostedWindow(Window):
    """Open the ordinary Home command in one real Studio process/profile."""
    def __init__(self, exe, bank, profile, open_queue=True, model_channel_target=None, diagnostics_dir=None):
        check(set_dpi(C.c_void_p(-4)), "Cannot use physical pixel coordinates")
        self.layout_dpi = None
        self.hwnd = None
        self.main = None
        self.clicks = 0
        self.library = profile / "PianinoStudio" / "NeonPreview" / "Music"
        self.history = self.library.with_name("Versions")
        self.capture_root = profile.with_name(profile.name + "-capture")
        self.capture_root.mkdir(exist_ok=True)
        self.direct_frame = self.capture_root / "direct.bgra"
        self.submitted_frame = self.capture_root / "submitted.bgra"
        env = os.environ.copy()
        for key in list(env):
            if key.startswith("PIANINO_"):
                env.pop(key)
        env.update(LOCALAPPDATA=str(profile), PIANINO_OFFLINE_METADATA="1",
                   PIANINO_LIBRARY_DIR=str(self.library), PIANINO_RECOVERY_DIR=str(self.history),
                   PIANINO_DIRECT_CLIENT_FRAME=str(self.direct_frame),
                   PIANINO_CLIENT_FRAME=str(self.submitted_frame))
        if diagnostics_dir is not None:
            env["PIANINO_DIAGNOSTICS_DIR"] = str(diagnostics_dir)
        if model_channel_target is not None:
            env["PIANINO_MODEL_CHANNEL_TARGET"] = str(model_channel_target)
        if diagnostics_dir is not None:
            # Separate bounded test fixture logs; never inspect a user profile.
            # Redirection allows Rust's Windows-subsystem panic/exit output
            # to survive a lost diagnostic owner in the CI artifact.
            env["RUST_BACKTRACE"] = "1"
            stdout = diagnostics_dir.parent / "studio.stdout.log"
            stderr = diagnostics_dir.parent / "studio.stderr.log"
            with stdout.open("wb") as out, stderr.open("wb") as err:
                self.process = subprocess.Popen([str(exe), "--ci", "--extended-keys", str(bank)],
                                                env=env, stdout=out, stderr=err)
        else:
            self.process = subprocess.Popen([str(exe), "--ci", "--extended-keys", str(bank)], env=env)
        try:
            self.wait(self.locate_main, "ordinary Studio home", 15)
            self.wait(lambda: self.metric(315) == 1, "empty Studio home")
            if open_queue:
                self.open_queue()
        except BaseException:
            self.abort()
            raise

    def locate_main(self):
        found = []

        @ENUM
        def inspect(hwnd, _):
            pid = W.DWORD()
            window_pid(hwnd, C.byref(pid))
            name = C.create_unicode_buffer(128)
            class_name(hwnd, name, len(name))
            if pid.value == self.process.pid and is_visible(hwnd) and name.value == "Pianino.Neon.Preview.M1":
                found.append(hwnd)
            return True

        enum_windows(inspect, 0)
        if found:
            self.main = found[0]
            return True
        return False

    def metric(self, key):
        return self.message(self.main, 0x8152, key)

    def state(self):
        title = C.create_unicode_buffer(256)
        self.message(self.main, 0x000D, len(title), C.addressof(title))
        prefix = "Pianino Studio | M1 | "
        check(title.value.startswith(prefix), "Missing Studio transport state")
        return title.value[len(prefix):].strip()

    def source_hash(self):
        return b"".join(struct.pack("<I", self.message(self.main, 0x8165, 48 + i) & 0xffffffff)
                        for i in range(8)).hex()

    def tap(self, key):
        self.message(self.main, 0x100, key, 1)
        self.message(self.main, 0x101, key, (1 << 30) | (1 << 31) | 1)

    def logical_size(self):
        rect = W.RECT()
        check(get_client(self.main, C.byref(rect)), "Missing Studio client")
        dpi = get_dpi(self.main)
        return rect.right * 96 // dpi, rect.bottom * 96 // dpi

    def click_main(self, x, y):
        width, height = self.logical_size()
        check(0 <= x < width and 0 <= y < height, "Studio click outside client")
        dpi = get_dpi(self.main)
        point = ((y * dpi // 96) << 16) | (x * dpi // 96)
        self.message(self.main, 0x201, 1, point)
        self.message(self.main, 0x202, 0, point)

    def open_music(self, pointer_root):
        from studio_action_point import prepare
        target = "home.music" if self.metric(315) == 1 else "studio.music"
        ordinal = len(tuple(pointer_root.glob("*"))) + 1
        output = pointer_root / f"{ordinal:03d}-{target}"
        prepared = prepare(int(self.main), self.process.pid, target, output)
        # UIA supplies physical client pixels. Keep the ordinary mouse route,
        # without reapplying the logical-to-physical DPI conversion.
        x, y = prepared["point"]
        rect = W.RECT()
        check(get_client(self.main, C.byref(rect)) and 0 <= x < rect.right and 0 <= y < rect.bottom,
              "Current My music point escaped its owned client")
        self.message(self.main, 0x201, 1, (y << 16) | x)
        self.message(self.main, 0x202, 0, (y << 16) | x)
        self.wait(lambda: self.metric(190) == 1, "ordinary My music opened")

    def open_queue(self):
        rect = W.RECT()
        check(get_client(self.main, C.byref(rect)), "Missing Studio client")
        dpi = get_dpi(self.main)
        width, height = rect.right * 96 // dpi, rect.bottom * 96 // dpi
        span = min(width - 80, 720)
        x = ((width - span) // 2 + (span - 12) // 4) * dpi // 96
        y = (height // 2 - 4 + 126 + 18) * dpi // 96
        point = (y << 16) | x
        self.message(self.main, 0x201, 1, point)
        self.message(self.main, 0x202, 0, point)
        self.wait(self.locate, "hosted recognition window")
        pid = W.DWORD()
        window_pid(self.hwnd, C.byref(pid))
        check(pid.value == self.process.pid, "Recognition left the selected Studio process")

    def close_queue(self):
        if self.hwnd and is_visible(self.hwnd):
            hwnd = self.hwnd
            post(hwnd, 0x10, 0, 0)
            self.wait(lambda: not is_visible(hwnd), "hosted queue closed")
            self.hwnd = None
            check(self.process.poll() is None, "Hosted queue quit the Studio message pump")

    def capture_studio(self, path):
        rect = W.RECT()
        check(get_client(self.main, C.byref(rect)), "Missing result client")
        width, height = rect.right, rect.bottom
        check(400 <= width <= 4096 and 300 <= height <= 2160, "Invalid result frame")
        check(foreground_window() == self.main and is_visible(self.main),
              "Result client is not visible in the foreground")
        self.direct_frame.unlink(missing_ok=True)
        self.submitted_frame.unlink(missing_ok=True)
        # 0x815a creates a separate DIB in the window's own thread and invokes
        # its real WM_PRINTCLIENT handler. A runner-owned memory HDC is not a
        # reliable cross-process destination. Both outputs use create-new;
        # this is a one-shot capture command, never a polled readiness metric.
        check(self.message(self.main, 0x815a) == 1, "Owned result destination capture refused")
        after = W.RECT()
        check(get_client(self.main, C.byref(after))
              and (after.right, after.bottom) == (width, height), "Result client changed size during capture")
        raw = self.direct_frame.read_bytes()
        check(len(raw) == width * height * 4 and raw == self.submitted_frame.read_bytes(),
              "Owned result destination differs from the exact submitted frame")
        check(foreground_window() == self.main and is_visible(self.main),
              "Result client lost foreground visibility during capture")
        rgb = bytearray(width * height * 3)
        rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        check(len(colors) >= 16 and colors[(8, 9, 20)] > 1000, "Blank or incorrect result raster")
        data = png_bytes(width, height, rgb)
        with path.open("xb") as file:
            file.write(data)
        return dict(file=path.name, sha256=hashlib.sha256(data).hexdigest(), width=width,
                    height=height, colors=len(colors), theme="neon",
                    capture="WM_PRINTCLIENT/owned destination; exact submitted bytes",
                    matched_pixels=width * height, same_owner_capture=True, foreground=True, visible=True)

    def close(self):
        if self.process.poll() is None:
            self.close_queue()
            post(self.main, 0x10, 0, 0)
            self.process.wait(timeout=8)
        check(self.process.returncode == 0, "Hosted Studio did not close cleanly")
