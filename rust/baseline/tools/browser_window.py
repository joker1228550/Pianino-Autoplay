#!/usr/bin/env python3
"""Exercise the actual owned WebView2 window with bounded loopback fixtures.

Usage: python -B browser_window.py EXE BANK MIDI OUTPUTDIR COMMIT
An installed Stable WebView2 runtime is required. No installation or skip path.
Only the launched process and its owned windows are controlled. No public sites,
audio devices, physical input, playlist or user profile is used.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time
from urllib.parse import parse_qs, urlsplit

from browser_receipt import (
    CAPTURE_METHODS, COOKIE_OS, COOKIE_VP, FILES, FOREIGN_URL, FRAME_SIZE, FRAMES,
    HTTP_ERRORS, LOADER_SHA256, MAIN_STAGES, OS_IDS, OS_URL, SEQUENCE,
    STAGES, VP_URL, fixed_files, html_bytes, json_bytes, pixel_evidence,
    png_bytes, require, strict_json, verify_native_receipt, words_digest,
)


MAIN_CLASS = "Pianino.Neon.Preview.M1"
BROWSER_CLASS = "Pianino.Neon.WebView2"
BROWSER_ACTION, BROWSER_METRIC = 0x8170, 0x8171
CATALOG_ACTION, CATALOG_METRIC, PRACTICE_METRIC = 0x8164, 0x8165, 0x8152


class WindowMessageError(ValueError):
    """A failed native send, with the actual Win32 error kept for its caller.

    SendMessageTimeout can also return zero without setting LastError. That is
    a generic failure, not evidence that a read can safely be retried.
    """
    def __init__(self, hwnd, message, wp, lp, error_code, timeout_ms):
        self.hwnd, self.message, self.wp, self.lp = int(hwnd), message, wp, lp
        self.error_code, self.timeout_ms = error_code, timeout_ms
        self.timed_out = error_code == 1460  # ERROR_TIMEOUT
        cause = "timed out" if self.timed_out else "failed"
        super().__init__(f"owned window message {cause}: {message:#x}; "
                         f"Win32={error_code}, limit={timeout_ms}ms")


class FixtureServer:
    """A private origin, fixed route table and at most two paused 46-byte reads."""
    def __init__(self):
        self.lock = threading.Lock()
        self.requests = []
        self.forbidden = 0
        self.holds = []
        self.stopping = threading.Event()
        owner = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"
            server_version = "PianinoFixture/1"
            sys_version = ""

            def log_message(self, *_):
                pass

            def do_GET(self):
                owner.respond(self)

            def do_POST(self):
                self.send_error(405)
                with owner.lock:
                    owner.forbidden += 1

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        self.server.block_on_close = False
        self.origin = f"http://127.0.0.1:{self.server.server_port}"
        self.thread = threading.Thread(target=self.server.serve_forever,
                                       kwargs={"poll_interval": .05}, daemon=True)

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *_):
        self.stopping.set()
        self.release_all()
        self.server.shutdown()  # server loop runs on the distinct thread above
        self.thread.join(2)
        self.server.server_close()

    def count(self):
        with self.lock:
            return len(self.requests)

    def held_count(self):
        with self.lock:
            return len(self.holds)

    def release(self, index):
        with self.lock:
            require(index < len(self.holds), "pending fixture request is absent")
            event = self.holds[index]
        event.set()

    def release_all(self):
        with self.lock:
            events = list(self.holds)
        for event in events:
            event.set()

    def receipt(self):
        with self.lock:
            return dict(schema="pianino.browser.http.v1", origin=self.origin,
                        requests=[dict(row) for row in self.requests],
                        forbidden_requests=self.forbidden)

    def respond(self, handler):
        path = handler.path
        cookie = handler.headers.get("Cookie", "")
        nonce = handler.headers.get("X-Pianino-Capture", "")
        parsed = urlsplit(path)
        body, status, location, set_cookie, hold = b"", 404, "", "", None
        valid = True
        if parsed.scheme or parsed.netloc or len(path) > 256 or len(cookie) > 128:
            valid = False
        elif path == "/favicon.ico":
            status = 204
        elif parsed.path == "/app/api/get_proto.php":
            try:
                query = parse_qs(parsed.query, strict_parsing=True)
                valid = (set(query) == {"v", "id", "r"} and query["v"] == ["2"]
                         and query["r"] == ["7"] and len(query["id"]) == 1
                         and query["id"][0].isdigit())
                number = int(query["id"][0]) if valid else 0
                valid = valid and number in (318701, 318702, 318707, 318708, 318712, 318713)
                valid = valid and re.fullmatch(r"[0-9a-f]{32}", nonce) is not None
                if valid:
                    body, status = SEQUENCE, 200
                    if number in (318707, 318708):
                        body, status = b"", 302
                        location = (FOREIGN_URL if number == 318707 else
                                    self.origin + "/app/api/get_proto.php?v=2&id=318709&r=7")
                    if number == 318712:
                        hold = threading.Event()
            except (ValueError, KeyError):
                valid = False
        elif path == "/music-sheet/fixture/":
            valid = cookie in ("", COOKIE_VP)
            if valid:
                body, status, set_cookie = html_bytes(path, cookie), 200, COOKIE_VP
        elif path in [f"/{n}" for n in OS_IDS]:
            valid = cookie in ("", COOKIE_OS)
            if valid:
                body, status, set_cookie = html_bytes(path, cookie), HTTP_ERRORS.get(int(path[1:]), 200), COOKIE_OS
        else:
            valid = False
        with self.lock:
            if not valid or len(self.requests) >= 100:
                self.forbidden += 1
                body, status, location, set_cookie, hold = b"fixture route refused", 404, "", "", None
            # Incidental browser favicons cannot establish material transport or
            # alter the exact no-network assertion for an offsite typed URL.
            if path != "/favicon.ico":
                self.requests.append(dict(
                    ordinal=len(self.requests) + 1, path=path, cookie=cookie,
                    status=status, bytes=len(body), sha256=sha256(body).hexdigest(),
                    capture_nonce_sha256=sha256(nonce.encode("ascii")).hexdigest() if nonce and nonce.isascii() else "",
                    location=location, held=hold is not None))
            if hold is not None:
                self.holds.append(hold)
        try:
            handler.send_response(status)
            handler.send_header("Content-Length", str(len(body)))
            handler.send_header("Content-Type", "application/octet-stream" if parsed.path == "/app/api/get_proto.php" else "text/html; charset=utf-8")
            handler.send_header("Cache-Control", "no-store")
            handler.send_header("Connection", "close")
            if set_cookie:
                handler.send_header("Set-Cookie", set_cookie + "; Path=/; HttpOnly; SameSite=Lax; Max-Age=600")
            if location:
                handler.send_header("Location", location)
            if status in (429, 503):
                handler.send_header("Retry-After", "1")
            handler.end_headers()
            if hold is not None:
                hold.wait(12)  # header is delivered; the tiny body stays pending
                if self.stopping.is_set():
                    return
            if body:
                handler.wfile.write(body)
                handler.wfile.flush()
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError, OSError):
            pass  # Stop / Close intentionally abort the held response stream.
        finally:
            handler.close_connection = True


class Win32:
    """Loaded only on Windows; Linux self-tests never imitate native evidence."""
    def __init__(self):
        require(sys.platform == "win32", "native browser proof requires Windows")
        self.user = C.WinDLL("user32", use_last_error=True)
        self.gdi = C.WinDLL("gdi32", use_last_error=True)
        self.kernel = C.WinDLL("kernel32", use_last_error=True)
        self.P, self.I = C.c_size_t, C.c_ssize_t
        self.ENUM = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)

        def api(name, result, *args, dll=None):
            fn = getattr(dll or self.user, name)
            fn.restype, fn.argtypes = result, args
            return fn

        self.enum = api("EnumWindows", W.BOOL, self.ENUM, W.LPARAM)
        self.pid = api("GetWindowThreadProcessId", W.DWORD, W.HWND, C.POINTER(W.DWORD))
        self.class_name = api("GetClassNameW", C.c_int, W.HWND, W.LPWSTR, C.c_int)
        self.visible = api("IsWindowVisible", W.BOOL, W.HWND)
        self.is_window = api("IsWindow", W.BOOL, W.HWND)
        self.child = api("GetDlgItem", W.HWND, W.HWND, C.c_int)
        self.send = api("SendMessageTimeoutW", self.P, W.HWND, W.UINT, self.P, self.I, W.UINT, W.UINT, C.POINTER(self.P))
        self.post = api("PostMessageW", W.BOOL, W.HWND, W.UINT, self.P, self.I)
        self.enabled = api("IsWindowEnabled", W.BOOL, W.HWND)
        self.open_process = api("OpenProcess", W.HANDLE, W.DWORD, W.BOOL, W.DWORD, dll=self.kernel)
        self.close_handle = api("CloseHandle", W.BOOL, W.HANDLE, dll=self.kernel)
        self.wait_process = api("WaitForSingleObject", W.DWORD, W.HANDLE, W.DWORD, dll=self.kernel)
        self.process_id = api("GetProcessId", W.DWORD, W.HANDLE, dll=self.kernel)
        self.process_image = api("QueryFullProcessImageNameW", W.BOOL, W.HANDLE, W.DWORD, W.LPWSTR, C.POINTER(W.DWORD), dll=self.kernel)
        self.terminate_process = api("TerminateProcess", W.BOOL, W.HANDLE, W.UINT, dll=self.kernel)
        self.get_client = api("GetClientRect", W.BOOL, W.HWND, C.POINTER(W.RECT))
        self.get_rect = api("GetWindowRect", W.BOOL, W.HWND, C.POINTER(W.RECT))
        self.set_pos = api("SetWindowPos", W.BOOL, W.HWND, W.HWND, C.c_int, C.c_int, C.c_int, C.c_int, W.UINT)
        self.foreground = api("SetForegroundWindow", W.BOOL, W.HWND)
        self.get_foreground = api("GetForegroundWindow", W.HWND)
        self.get_dpi = api("GetDpiForWindow", W.UINT, W.HWND)
        self.set_dpi = api("SetThreadDpiAwarenessContext", W.HANDLE, W.HANDLE)
        self.print_window = api("PrintWindow", W.BOOL, W.HWND, W.HDC, W.UINT)
        self.get_dc = api("GetDC", W.HDC, W.HWND)
        self.release_dc = api("ReleaseDC", C.c_int, W.HWND, W.HDC)
        self.create_dc = api("CreateCompatibleDC", W.HDC, W.HDC, dll=self.gdi)
        self.create_dib = api("CreateDIBSection", W.HANDLE, W.HDC, C.c_void_p, W.UINT, C.POINTER(C.c_void_p), W.HANDLE, W.DWORD, dll=self.gdi)
        self.select_object = api("SelectObject", W.HANDLE, W.HDC, W.HANDLE, dll=self.gdi)
        self.delete_object = api("DeleteObject", W.BOOL, W.HANDLE, dll=self.gdi)
        self.delete_dc = api("DeleteDC", W.BOOL, W.HDC, dll=self.gdi)
        self.bitblt = api("BitBlt", W.BOOL, W.HDC, C.c_int, C.c_int, C.c_int, C.c_int, W.HDC, C.c_int, C.c_int, W.DWORD, dll=self.gdi)
        require(self.set_dpi(C.c_void_p(-4)), "cannot use physical browser pixels")

    def find(self, process, name):
        found = []
        @self.ENUM
        def inspect(hwnd, _):
            pid = W.DWORD()
            self.pid(hwnd, C.byref(pid))
            if pid.value == process.pid and self.visible(hwnd):
                text = C.create_unicode_buffer(128)
                self.class_name(hwnd, text, len(text))
                if text.value == name:
                    found.append(hwnd)
            return True
        self.enum(inspect, 0)
        return found

    def message(self, hwnd, message, wp=0, lp=0, *, timeout_ms=1500):
        require(type(timeout_ms) is int and 1 <= timeout_ms <= 8000,
                "invalid bounded native message timeout")
        result = self.P()
        # The API need not set LastError on failure. Clear it before the one
        # native send; never classify a stale error as a transient timeout.
        C.set_last_error(0)
        if not self.send(hwnd, message, wp, lp, 0x2, timeout_ms, C.byref(result)):
            raise WindowMessageError(hwnd, message, wp, lp, C.get_last_error(), timeout_ms)
        return self.I(result.value).value

    def text(self, hwnd):
        buffer = C.create_unicode_buffer(4096)
        self.message(hwnd, 0x000D, len(buffer), C.addressof(buffer))
        return buffer.value

    def set_text(self, hwnd, text):
        buffer = C.create_unicode_buffer(text)
        require(self.message(hwnd, 0x000C, 0, C.addressof(buffer)), "browser address was not accepted")

    def size(self, hwnd):
        client, outer = W.RECT(), W.RECT()
        require(self.get_client(hwnd, C.byref(client)) and self.get_rect(hwnd, C.byref(outer)), "browser client size unavailable")
        width, height = FRAME_SIZE
        require(self.set_pos(hwnd, 0, 24, 24,
                             width + outer.right - outer.left - client.right,
                             height + outer.bottom - outer.top - client.bottom, 0x0040), "browser resize failed")
        self.foreground(hwnd)

    def capture(self, hwnd, process, viewport):
        self.size(hwnd)
        require(self.get_dpi(hwnd) == 96, "browser proof requires the CI 96-DPI desktop")
        width, height = FRAME_SIZE
        header = C.create_string_buffer(struct.pack("<IiiHHIIiiII", 40, width, -height, 1, 32, 0, width * height * 4, 0, 0, 0, 0))
        dc = self.create_dc(None)
        bits = C.c_void_p()
        bitmap = self.create_dib(dc, C.addressof(header), 0, C.byref(bits), None, 0)
        require(dc and bitmap and bits.value, "browser capture allocation failed")
        old = self.select_object(dc, bitmap)
        try:
            for attempt in range(4):
                time.sleep(.10)
                for method in CAPTURE_METHODS:
                    C.memset(bits, 0, width * height * 4)
                    if method == CAPTURE_METHODS[0]:
                        watchdog = threading.Timer(8, lambda: process.kill() if process.poll() is None else None)
                        watchdog.daemon = True
                        watchdog.start()
                        try:
                            ok = self.print_window(hwnd, dc, 3)
                        finally:
                            watchdog.cancel()
                    else:
                        # Chromium may use a separate composition surface that
                        # PrintWindow omits. This samples the visible owned
                        # client only; no desktop/global image or fake fill.
                        self.foreground(hwnd)
                        if self.get_foreground() != hwnd:
                            continue
                        source = self.get_dc(hwnd)
                        try:
                            ok = source and self.bitblt(dc, 0, 0, width, height, source, 0, 0, 0x00CC0020)
                        finally:
                            if source:
                                self.release_dc(hwnd, source)
                    if not ok:
                        continue
                    raw = C.string_at(bits, width * height * 4)
                    rgb = bytearray(width * height * 3)
                    rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
                    pixels = pixel_evidence(rgb, width, height)
                    enough = pixels["colors"] >= 4 and pixels["nonblack"] > pixels["sampled"] // 2
                    if viewport:
                        enough = enough and pixels["fixture_light"] > 200 and pixels["fixture_accent"] > 80
                    if enough:
                        return png_bytes(width, height, rgb), method, pixels
            raise AssertionError("actual Chromium fixture or native error text was absent from owned-client capture")
        finally:
            self.select_object(dc, old)
            self.delete_object(bitmap)
            self.delete_dc(dc)


class NativeProof:
    def __init__(self, exe, bank, midi, output, commit):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        self.output = Path(output).resolve(strict=True)
        self.commit = commit
        require(re.fullmatch(r"[0-9a-f]{40}", commit) is not None, "source commit must be exact")
        self.window_proof = strict_json((self.output / "window-check.json").read_bytes())
        self.loader = self.exe.parent / "WebView2Loader.dll"
        require(self.loader.is_file() and self.loader.stat().st_size <= 2 * 1024 * 1024, "pinned WebView2 loader is absent")
        self.loader_bytes = self.loader.read_bytes()
        require(sha256(self.loader_bytes).hexdigest() == LOADER_SHA256, "production WebView2 loader differs")
        self.started = time.monotonic()
        self.deadline = self.started + 200
        self.ui = Win32()
        self.process = None
        self.main = None
        self.browser = None
        self.current_stage = "initialization"
        self.server = None
        self.receipt = dict(
            schema="pianino.browser.native.v2", commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(), loader_sha256=LOADER_SHA256,
            installed_runtime_verified=False, runtime_auto_installed=False,
            live_provider_verified=False, physical_input=False, physical_sound=False,
            physical_game=False, physical_audio=False, clean_exits=0,
            library_unchanged=False, owned_browser_close_verified=False,
            canonical_urls=[OS_URL, VP_URL], fixture_origin="", runtime_version="",
            duration_ms=0, observations=[], main_observations=[], launches=[],
            profiles=["Browser/online-sequencer", "Browser/virtual-piano"], files=[], captures=[], passed=False,
            lifecycle=dict(schema="pianino.browser.lifecycle.v1", previous_main_pid=0,
                           previous_browser_pids=[], previous_browser_exited=False, restart_main_pid=0,
                           terminated_browser_pid=0, terminated_browser_exited=False,
                           observations=[], main_observations=[], captures=[]))
        self.browser_handles = {}
        for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256"):
            require(self.window_proof.get(key) == self.receipt[key], f"main window proof {key} differs")

    def wait(self, predicate, reason, seconds=8):
        deadline = min(self.deadline, time.monotonic() + seconds)
        while time.monotonic() < deadline:
            require(self.process is None or self.process.poll() is None, f"main process exited during {reason}")
            if predicate():
                return
            time.sleep(.04)
        detail = ""
        if self.browser and self.ui.is_window(self.browser):
            detail = f" metrics={[self.bmetric(i) for i in range(20)]} address={self.ui.text(self.ui.child(self.browser, 200))!r}"
        raise AssertionError(f"timeout during {reason}{detail}")

    def env(self, work, profile, library):
        environment = os.environ.copy()
        for key in list(environment):
            if key.startswith("WEBVIEW2_") or key.startswith("PIANINO_CATALOG_") or key.startswith("PIANINO_MATERIAL_") or key.startswith("PIANINO_BROWSER_"):
                environment.pop(key)
        environment.update(LOCALAPPDATA=str(work / "LocalAppData"),
                           PIANINO_CATALOG_PROFILE=str(profile), PIANINO_LIBRARY_DIR=str(library),
                           PIANINO_CATALOG_OFFLINE="1", PIANINO_OFFLINE_METADATA="1",
                           PIANINO_BROWSER_FIXTURE_ORIGIN=self.server.origin)
        return environment

    def launch(self, executable, kind, work, profile, library):
        self.current_stage = f"launch_{kind}"
        self.browser = None
        self.process = subprocess.Popen([str(executable), "--ci", str(self.bank), str(self.midi)],
                                        cwd=str(executable.parent), env=self.env(work, profile, library),
                                        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "main window creation", 20)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "unexpected main window count")
        self.main = windows[0]
        def document_ready():
            kind = self.ui.message(self.main, 0x8152, 695)
            terminal = self.ui.message(self.main, 0x8152, 697)
            if kind == 3 and terminal in (2, 3):
                raise AssertionError("explicit startup document was cancelled or failed")
            return (kind == 3 and terminal == 1
                    and self.ui.message(self.main, 0x8152, 690) == 0
                    and self.ui.message(self.main, 0x8152, 691) == 0)
        self.wait(document_ready, "explicit startup document installation", 20)
        self.ui.message(self.main, CATALOG_ACTION, 0)
        self.wait(lambda: self.cmetric(0) == 1, "catalog creation")
        if kind == "normal":
            self.main_snapshot("initial")

    def cmetric(self, metric):
        return self.ui.message(self.main, CATALOG_METRIC, metric)

    def bmetric(self, metric):
        return self.ui.message(self.browser, BROWSER_METRIC, metric)

    def action(self, number):
        self.ui.message(self.browser, BROWSER_ACTION, number)

    def open_browser(self, provider, failed=False):
        self.ui.message(self.main, CATALOG_ACTION, 50 if provider == 1 else 51)
        def located():
            for hwnd in self.ui.find(self.process, BROWSER_CLASS):
                if self.ui.message(hwnd, BROWSER_METRIC, 14) == provider:
                    self.browser = hwnd
                    return True
            return False
        self.wait(located, "owned browser creation", 12)
        self.ui.size(self.browser)
        if failed:
            self.wait(lambda: self.bmetric(0) == 2 and self.bmetric(4) == 1, "visible loader failure", 5)
        else:
            self.ready(provider, seconds=20)
        return self.browser

    def ready(self, provider=1, seconds=8):
        def settled():
            if self.bmetric(0) == 2:
                raise AssertionError("installed WebView2 runtime/host failed; native proof cannot be skipped")
            return (self.bmetric(0) == 1 and self.bmetric(1) == 0 and self.bmetric(2) == 0
                    and self.bmetric(3) == provider and self.bmetric(4) == 0)
        self.wait(settled, "captured browser material", seconds)

    def navigate(self, number, expect="ready"):
        before = self.bmetric(7)
        self.ui.set_text(self.ui.child(self.browser, 200), f"https://onlinesequencer.net/{number}")
        self.action(8)
        self.wait(lambda: self.bmetric(7) != before and self.bmetric(1) == 0, "browser navigation")
        if expect == "ready":
            self.ready()
        elif expect == "error":
            self.wait(lambda: self.bmetric(2) == 0 and self.bmetric(3) == 0 and self.bmetric(4) == 1, "visible browser rejection")

    def snapshot(self, stage):
        self.current_stage = stage
        expected = STAGES[len(self.receipt["observations"])][0]
        require(stage == expected, f"browser snapshot order differs: {stage}/{expected}")
        row = dict(stage=stage, metrics=[self.bmetric(i) for i in range(37)],
                   address=self.ui.text(self.ui.child(self.browser, 200)), title=self.ui.text(self.browser),
                   requests=self.server.count())
        self.receipt["observations"].append(row)
        if not self.receipt["runtime_version"] and row["metrics"][16] > 0:
            self.receipt["runtime_version"] = ".".join(str(n) for n in row["metrics"][16:20])
            self.receipt["installed_runtime_verified"] = True
        print(f"BROWSER_NATIVE {stage} phase={row['metrics'][0]} ready={row['metrics'][3]} http={row['metrics'][10]} parses={row['metrics'][36]}", flush=True)
        return row

    def main_snapshot(self, stage):
        require(stage == MAIN_STAGES[len(self.receipt["main_observations"])], "main browser snapshot order differs")
        self.receipt["main_observations"].append(self.main_row(stage))

    def main_row(self, stage):
        original_bytes = self.cmetric(38)
        return dict(
            stage=stage, notes=self.cmetric(34), bytes=self.cmetric(35),
            sha256=words_digest([self.cmetric(i) for i in range(48, 56)]),
            dirty=self.cmetric(36), position=self.cmetric(37),
            audio=self.ui.message(self.main, PRACTICE_METRIC, 43), save_count=self.cmetric(31),
            library_count=self.cmetric(27), material_open=self.cmetric(20), material_loading=self.cmetric(21),
            material_ready=self.cmetric(22), material_error=self.cmetric(23),
            native_notes=self.cmetric(24), keyboard_notes=self.cmetric(25), original_bytes=original_bytes,
            original_sha256=(words_digest([self.cmetric(i) for i in range(40, 48)]) if original_bytes >= 0 else None),
            provider=self.cmetric(79), item_id=self.cmetric(32), preview_position=self.cmetric(26))

    def frame(self, name):
        stage = FRAMES[name]
        self.current_stage = "capture_" + stage
        require(stage == self.receipt["observations"][-1]["stage"], "browser frame is not the observed state")
        data, method, pixels = self.ui.capture(self.browser, self.process, not stage.startswith("loader_"))
        (self.output / name).write_bytes(data)
        self.receipt["captures"].append(dict(file=name, stage=stage, method=method,
                                             width=FRAME_SIZE[0], height=FRAME_SIZE[1], dpi=96,
                                             sha256=sha256(data).hexdigest(), pixels=pixels))

    def transfer(self, provider):
        before = self.bmetric(11)
        self.action(6)
        self.wait(lambda: self.bmetric(11) == before + 1, "explicit browser transfer")
        self.wait(lambda: self.cmetric(21) == 0 and self.cmetric(22) == 1 and self.cmetric(79) == provider,
                  "material preparation from captured bytes")
        require(self.ui.is_window(self.browser) and self.process.poll() is None, "transfer closed browser/main")

    def close_browser(self):
        hwnd = self.browser
        require(self.ui.post(hwnd, 0x0010, 0, 0), "browser close could not be queued")
        self.wait(lambda: not self.ui.is_window(hwnd), "owned browser close", 6)
        require(self.process.poll() is None and self.ui.is_window(self.main) and self.cmetric(0) == 1,
                "browser close destroyed the main catalog")
        self.browser = None

    def close_process(self, kind, executable):
        for hwnd in self.ui.find(self.process, BROWSER_CLASS):
            self.browser = hwnd
            self.close_browser()
        require(self.process.poll() is None and self.ui.is_window(self.main), "main exited before explicit close")
        require(self.ui.post(self.main, 0x0010, 0, 0), "main close could not be queued")
        try:
            code = self.process.wait(10)
        except subprocess.TimeoutExpired:
            raise AssertionError("main did not close cleanly after browser test") from None
        require(code == 0, "main browser proof process failed")
        loader = executable.parent / "WebView2Loader.dll"
        self.receipt["launches"].append(dict(kind=kind, exe_sha256=sha256(executable.read_bytes()).hexdigest(),
                                             loader_sha256=sha256(loader.read_bytes()).hexdigest() if loader.exists() else None,
                                             exit_code=code, main_alive_after_browser_close=True, pid=self.process.pid))
        self.receipt["clean_exits"] += 1
        self.process = None

    def normal(self, work, profile, library):
        self.launch(self.exe, "normal", work, profile, library)
        self.receipt["lifecycle"]["previous_main_pid"] = self.process.pid
        self.open_browser(1)
        self.snapshot("os_ready")
        self.frame("browser-online-sequencer.png")
        before = self.bmetric(36)
        self.action(5)
        self.wait(lambda: self.bmetric(36) > before and self.bmetric(3) == 1 and self.bmetric(2) == 0, "explicit HTML recapture")
        self.snapshot("os_explicit_capture")
        self.action(7)
        self.snapshot("os_focused")
        self.navigate(318702)
        self.snapshot("os_second")
        for action, stage in ((1, "os_back"), (2, "os_forward"), (3, "os_reload")):
            before = self.bmetric(7)
            self.action(action)
            self.wait(lambda: self.bmetric(7) != before, stage)
            self.ready()
            self.snapshot(stage)
        self.transfer(1)
        self.snapshot("os_transfer")
        self.frame("browser-transferred.png")
        self.main_snapshot("after_os_transfer")
        for number, stage in ((318703, "os_challenge"), (318704, "os_403"),
                              (318705, "os_429"), (318706, "os_503")):
            self.navigate(number, "error")
            self.snapshot(stage)
            if number == 318703:
                self.frame("browser-challenge.png")
        before = self.bmetric(12)
        self.ui.set_text(self.ui.child(self.browser, 200), FOREIGN_URL)
        self.action(8)
        self.wait(lambda: self.bmetric(12) > before and self.bmetric(4) == 1, "typed offsite refusal")
        self.snapshot("os_offsite")
        for number, stage in ((318707, "os_api_offsite"), (318708, "os_api_cross_id"), (318710, "os_wrong_id")):
            self.navigate(number, "error")
            self.snapshot(stage)
        self.main_snapshot("after_rejections")
        self.navigate(318713)
        self.wait(lambda: self.bmetric(13) >= 1, "fixture page popup refusal")
        self.snapshot("os_popup")
        self.navigate(318712, "pending")
        self.wait(lambda: self.server.held_count() == 1 and self.bmetric(2) == 1, "first held browser sequence")
        self.snapshot("os_slow_pending")
        self.action(4)
        self.wait(lambda: self.bmetric(2) == 0 and self.bmetric(3) == 0 and self.bmetric(1) == 0, "browser Stop")
        self.server.release(0)
        time.sleep(.15)
        self.snapshot("os_stopped")
        self.navigate(318712, "pending")
        self.wait(lambda: self.server.held_count() == 2 and self.bmetric(2) == 1, "second held browser sequence")
        self.snapshot("os_close_pending")
        self.close_browser()
        self.server.release(1)
        time.sleep(.15)
        self.main_snapshot("after_pending_close")
        self.open_browser(2)
        self.keep_browser_process()
        self.snapshot("vp_ready")
        self.frame("browser-virtual-piano.png")
        self.transfer(2)
        self.snapshot("vp_transfer")
        self.main_snapshot("after_vp_transfer")
        self.close_browser()
        self.open_browser(1)
        self.snapshot("os_cookie_restored")
        self.keep_browser_process()
        self.close_browser()
        self.main_snapshot("final")
        for name in ("online-sequencer", "virtual-piano"):
            path = profile / "Browser" / name
            require(path.is_dir() and not path.is_symlink(), "actual private provider profile is absent")
        require(not list(library.rglob("*")), "browser proof wrote to the music library")
        self.receipt["library_unchanged"] = True
        self.receipt["owned_browser_close_verified"] = True
        self.close_process("normal", self.exe)
        for handle in self.browser_handles.values():
            self.wait(lambda: self.ui.wait_process(handle, 0) == 0, "previous browser process exit", 12)
        self.receipt["lifecycle"]["previous_browser_pids"] = list(self.browser_handles)
        self.receipt["lifecycle"]["previous_browser_exited"] = True
        self.release_browser_handles()

    def keep_browser_process(self, terminate=False):
        require(self.process is not None and self.server is not None
                and self.server.origin.startswith("http://127.0.0.1:")
                and self.ui.is_window(self.browser), "process observation requires the owned CI fixture")
        pid = self.bmetric(38)  # CoreWebView2::get_BrowserProcessId, never a process-name search.
        require(pid > 0 and pid != self.process.pid, "browser process identity is absent")
        access = 0x100000 | 0x1000 | (1 if terminate else 0)
        handle = self.ui.open_process(access, False, pid)
        require(handle, "owned browser process handle unavailable")
        image, length = C.create_unicode_buffer(32768), W.DWORD(32768)
        try:
            require(self.ui.process_id(handle) == pid and self.ui.wait_process(handle, 0) == 258
                    and self.ui.process_image(handle, 0, image, C.byref(length))
                    and Path(image.value).name.lower() == "msedgewebview2.exe",
                    "CoreWebView2 process identity could not be confirmed")
        except BaseException:
            self.ui.close_handle(handle)
            raise
        old = self.browser_handles.pop(pid, None)
        if old:
            self.ui.close_handle(old)
        self.browser_handles[pid] = handle
        return pid, handle

    def release_browser_handles(self):
        for handle in self.browser_handles.values():
            self.ui.close_handle(handle)
        self.browser_handles.clear()

    def lifecycle_snapshot(self, stage):
        self.current_stage = stage
        row = dict(stage=stage, metrics=[self.bmetric(i) for i in range(43)],
                   address=self.ui.text(self.ui.child(self.browser, 200)), title=self.ui.text(self.browser),
                   requests=self.server.count(), hwnd=int(self.browser),
                   retry_label=self.ui.text(self.ui.child(self.browser, 3)),
                   retry_enabled=bool(self.ui.enabled(self.ui.child(self.browser, 3))))
        self.receipt["lifecycle"]["observations"].append(row)
        print(f"BROWSER_LIFECYCLE {stage} phase={row['metrics'][0]} ready={row['metrics'][3]} "
              f"restarts={row['metrics'][37]} callbacks={row['metrics'][39]} stale={row['metrics'][40]} "
              f"process_failure={row['metrics'][41]}", flush=True)

    def lifecycle_frame(self, name, viewport):
        stage = self.receipt["lifecycle"]["observations"][-1]["stage"]
        data, method, pixels = self.ui.capture(self.browser, self.process, viewport)
        (self.output / name).write_bytes(data)
        self.receipt["lifecycle"]["captures"].append(dict(file=name, stage=stage, method=method,
                   width=FRAME_SIZE[0], height=FRAME_SIZE[1], dpi=96, sha256=sha256(data).hexdigest(), pixels=pixels))

    def lifecycle(self, work, profile, library):
        self.launch(self.exe, "restart", work, profile, library)
        proof = self.receipt["lifecycle"]
        proof["restart_main_pid"] = self.process.pid
        proof["main_observations"].append(self.main_row("restart_initial"))
        self.open_browser(1)
        self.lifecycle_snapshot("restart_os")
        hwnd = self.browser
        self.action(10)  # Real asynchronous Create, then the ordinary Stop in one UI turn.
        self.wait(lambda: self.bmetric(0) == 4 and self.bmetric(40) > 0,
                  "cancelled startup and discarded late native completion", 20)
        require(self.browser == hwnd and self.ui.is_window(hwnd), "startup Stop replaced the owned window")
        self.lifecycle_snapshot("startup_cancelled")
        self.lifecycle_frame("browser-startup-cancelled.png", False)
        self.action(3)  # The visible native Retry button.
        self.ready(seconds=20)
        self.lifecycle_snapshot("retry_ready")
        pid, handle = self.keep_browser_process(terminate=True)
        proof["terminated_browser_pid"] = pid
        require(self.ui.terminate_process(handle, 0x51), "owned fixture browser process could not be stopped")
        self.wait(lambda: self.ui.wait_process(handle, 0) == 0, "owned fixture browser process exit", 8)
        proof["terminated_browser_exited"] = True
        self.release_browser_handles()
        self.wait(lambda: self.bmetric(0) == 2 and self.bmetric(41) == 0
                  and self.bmetric(4) == 1, "real browser-process failure", 8)
        self.lifecycle_snapshot("process_failed")
        self.lifecycle_frame("browser-process-failed.png", False)
        self.action(3)
        self.ready(seconds=20)
        require(self.browser == hwnd and self.ui.is_window(hwnd), "Retry replaced the owned window")
        self.lifecycle_snapshot("recovered")
        self.lifecycle_frame("browser-recovered.png", True)
        proof["main_observations"].append(self.main_row("after_recovery"))
        self.close_browser()
        self.open_browser(2)
        self.lifecycle_snapshot("restart_vp")
        self.close_browser()
        proof["main_observations"].append(self.main_row("restart_final"))
        require(not list(library.rglob("*")), "lifecycle recovery wrote to the music library")
        self.close_process("restart", self.exe)

    def loader_failures(self, work, profile, library):
        for kind in ("missing", "tampered"):
            directory = work / ("loader-" + kind)
            directory.mkdir()
            executable = directory / self.exe.name
            shutil.copyfile(self.exe, executable)
            if kind == "tampered":
                corrupt = bytearray(self.loader_bytes)
                corrupt[-1] ^= 1
                (directory / "WebView2Loader.dll").write_bytes(corrupt)
            before = self.server.count()
            self.launch(executable, kind, work, profile, library)
            self.open_browser(1, failed=True)
            self.snapshot("loader_" + kind)
            self.frame("browser-loader-" + kind + ".png")
            self.close_browser()
            self.main_snapshot("loader_" + kind)
            require(self.server.count() == before, "failed loader attempted network navigation")
            self.close_process(kind, executable)

    def save_files(self):
        files = fixed_files()
        files["browser-http.json"] = json_bytes(self.server.receipt())
        self.receipt["files"] = []
        for name in FILES:
            data = files[name]
            (self.output / name).write_bytes(data)
            self.receipt["files"].append(dict(file=name, bytes=len(data), sha256=sha256(data).hexdigest()))

    def profile_diagnostics(self, profile):
        """Failure-only metadata for fixed files in our newly-created CI UDF.

        No cookie values, SQLite contents, cache bytes or external/user profile
        paths are read. Missing DB files can diagnose a runtime path failure.
        """
        rows = []
        for provider in ("online-sequencer", "virtual-piano"):
            provider_root = profile / "Browser" / provider
            for prefix in (Path("."), Path("EBWebView")):
                names = [prefix / "Local State", prefix / "Default" / "Preferences"]
                for folder in (prefix / "Default", prefix / "Default" / "Network"):
                    names.extend(folder / ("Cookies" + suffix) for suffix in ("", "-journal", "-wal", "-shm"))
                for name in names:
                    entry = dict(file=(Path("Browser") / provider / name).as_posix(),
                                 present=False, bytes=None, reparse=False, error=None)
                    try:
                        info = (provider_root / name).lstat()
                        entry.update(present=True, bytes=info.st_size,
                                     reparse=bool(getattr(info, "st_file_attributes", 0) & 0x400))
                    except FileNotFoundError:
                        pass
                    except OSError as error:
                        entry["error"] = type(error).__name__
                    rows.append(entry)
        data = dict(schema="pianino.browser.profile-diagnostic.v1",
                    scope="synthetic private CI profile; fixed-path metadata only",
                    stage=self.current_stage, runtime_version=self.receipt["runtime_version"],
                    files=rows, native_acceptance=False)
        (self.output / "browser-profile-diagnostic.json").write_bytes(json_bytes(data))

    def run(self):
        with tempfile.TemporaryDirectory(prefix="pianino-webview2-proof-", ignore_cleanup_errors=True) as temporary:
            work = Path(temporary).resolve()
            profile, library = work / "Profile", work / "Music"
            for directory in (profile, library, work / "LocalAppData"):
                directory.mkdir()
            with FixtureServer() as server:
                self.server = server
                self.receipt["fixture_origin"] = server.origin
                try:
                    self.normal(work, profile, library)
                    self.loader_failures(work, profile, library)
                    self.lifecycle(work, profile, library)
                    self.save_files()
                    self.receipt["duration_ms"] = round((time.monotonic() - self.started) * 1000)
                    self.receipt["passed"] = True
                    (self.output / "browser-check.json").write_bytes(json_bytes(self.receipt))
                    self.current_stage = "receipt_validation"
                    result = verify_native_receipt(self.window_proof, self.output)
                    print("BROWSER_NATIVE_PASS " + str(len(STAGES)) + " snapshots, " + str(len(FRAMES))
                          + " base windows; lifecycle " + str(result["lifecycle_snapshots"])
                          + " snapshots, 4 clean exits; installed WebView2 " + result["installed_runtime_version"], flush=True)
                except BaseException as error:
                    self.receipt["passed"] = False
                    self.receipt["failure"] = dict(stage=self.current_stage, error=str(error))
                    self.receipt["duration_ms"] = round((time.monotonic() - self.started) * 1000)
                    self.profile_diagnostics(profile)
                    if self.browser and self.process and self.process.poll() is None and self.ui.is_window(self.browser):
                        try:
                            data, method, _ = self.ui.capture(self.browser, self.process, False)
                            (self.output / "browser-failure.png").write_bytes(data)
                            self.receipt["failure"]["capture"] = method
                        except (ValueError, AssertionError, OSError):
                            pass
                    self.save_files()
                    (self.output / "browser-check.json").write_bytes(json_bytes(self.receipt))
                    print(f"BROWSER_NATIVE_FAIL {self.current_stage}: {error}", file=sys.stderr, flush=True)
                    raise
                finally:
                    server.release_all()
                    self.release_browser_handles()
                    if self.process and self.process.poll() is None:
                        if self.main and self.ui.is_window(self.main):
                            self.ui.post(self.main, 0x0010, 0, 0)
                        try:
                            self.process.wait(3)
                        except subprocess.TimeoutExpired:
                            self.process.kill()
                            self.process.wait(3)


def server_self_test():
    # This checks only the fixture plumbing; it produces no native receipt.
    from urllib.request import Request, urlopen
    with FixtureServer() as server:
        with urlopen(server.origin + "/318701", timeout=2) as response:
            require(response.status == 200 and response.read() == html_bytes("/318701", ""), "fixture HTML differs")
            require(COOKIE_OS in response.headers["Set-Cookie"], "fixture OS cookie absent")
        request = Request(server.origin + "/app/api/get_proto.php?v=2&id=318701&r=7",
                          headers={"Cookie": COOKIE_OS, "X-Pianino-Capture": "a" * 32})
        with urlopen(request, timeout=2) as response:
            require(response.read() == SEQUENCE, "fixture source bytes differ")
        with urlopen(server.origin + "/music-sheet/fixture/", timeout=2) as response:
            require(response.read() == html_bytes("/music-sheet/fixture/", ""), "fixture VP HTML differs")
        require(server.count() == 3 and server.receipt()["forbidden_requests"] == 0, "fixture request accounting differs")
    print("BROWSER_FIXTURE_SELF_TEST_PASS bounded loopback server only; no native acceptance")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("arguments", nargs="*")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        server_self_test()
        return
    if len(args.arguments) != 5:
        parser.error("expected EXE BANK MIDI OUTPUTDIR COMMIT")
    NativeProof(*args.arguments).run()


if __name__ == "__main__":
    main()
