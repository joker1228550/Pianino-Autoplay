#!/usr/bin/env python3
"""Actual DISK_CACHE API proof in two isolated WebView2 profiles.

Usage: browser_cache_window.py EXE BANK MIDI OUTPUTDIR COMMIT
Uses the actual cache button and native confirmation, real loopback HTTP cache,
cookies, localStorage, CacheStorage and service-worker registration. No user
profile, live provider, runtime installation, cache filename or API substitute.
"""
import argparse
import struct
from hashlib import sha256
from pathlib import Path
import re
import subprocess
import tempfile
import time
from urllib.parse import parse_qs, urlsplit

import browser_window as browser
from browser_receipt import (
    COOKIE_OS, COOKIE_VP, LOADER_SHA256, OS_URL, VP_URL, html_bytes,
    json_bytes, require,
)
from browser_cache_receipt import CAPTURES, STAGES, PROTECTED, RESOURCE, WORKER, CONTROLS, validate_geometry, verify


class MonitorInfo(browser.C.Structure):
    _fields_ = [("size", browser.W.DWORD), ("monitor", browser.W.RECT),
                ("work", browser.W.RECT), ("flags", browser.W.DWORD)]


class CacheWin32(browser.Win32):
    """Capture the actual client only, with fixed presets that fit the monitor."""
    def __init__(self):
        super().__init__()
        self.monitor_from_window = self.user.MonitorFromWindow
        self.monitor_from_window.restype = browser.W.HANDLE
        self.monitor_from_window.argtypes = [browser.W.HWND, browser.W.DWORD]
        self.monitor_info = self.user.GetMonitorInfoW
        self.monitor_info.restype = browser.W.BOOL
        self.monitor_info.argtypes = [browser.W.HANDLE, browser.C.POINTER(MonitorInfo)]
        self.system_metric = self.user.GetSystemMetrics
        self.system_metric.restype = browser.C.c_int
        self.system_metric.argtypes = [browser.C.c_int]

    def desktop(self, hwnd):
        info = MonitorInfo()
        info.size = browser.C.sizeof(info)
        monitor = self.monitor_from_window(hwnd, 2)  # nearest monitor to this owned window
        require(monitor and self.monitor_info(monitor, browser.C.byref(info)), "native monitor work area unavailable")
        return ([info.work.left, info.work.top, info.work.right, info.work.bottom],
                [self.system_metric(59), self.system_metric(60)])  # SM_CXMAXTRACK / SM_CYMAXTRACK

    def size(self, hwnd):
        require(self.get_dpi(hwnd) == 96, "browser proof requires the CI 96-DPI desktop")
        client, outer = browser.W.RECT(), browser.W.RECT()
        require(self.get_client(hwnd, browser.C.byref(client)) and self.get_rect(hwnd, browser.C.byref(outer)),
                "browser client and outer dimensions unavailable")
        work, maximum = self.desktop(hwnd)
        width, height = browser.FRAME_SIZE
        outer_width = width + outer.right - outer.left - client.right
        outer_height = height + outer.bottom - outer.top - client.bottom
        require(outer_width <= min(work[2] - work[0], maximum[0])
                and outer_height <= min(work[3] - work[1], maximum[1]),
                f"fixed browser viewport {width}x{height} cannot fit work_area={work}, max_track={maximum}")
        left = work[0] + (work[2] - work[0] - outer_width) // 2
        top = work[1] + (work[3] - work[1] - outer_height) // 2
        require(self.set_pos(hwnd, 0, left, top, outer_width, outer_height, 0x0040), "browser resize failed")
        require(self.get_client(hwnd, browser.C.byref(client))
                and [client.left, client.top, client.right, client.bottom] == [0, 0, width, height],
                f"native browser refused exact client {width}x{height}: {[client.left, client.top, client.right, client.bottom]}")
        self.foreground(hwnd)


def page_bytes(path, cookie):
    site = "vp" if path == "/music-sheet/fixture/" else "os"
    # Observe the previous values BEFORE seeding anything. A destructive clear
    # cannot pass by simply recreating its localStorage/CacheStorage/worker.
    script = r"""<script>(async()=>{
      const site='SITE'; let local=0, dom=0, worker=0, failed=0;
      try {
        const key='pianino-native-cache-proof';
        local=+(localStorage.getItem(key)===site);
        if(!local) localStorage.setItem(key,site);
        const cache=await caches.open(key);
        dom=+!!(await cache.match('/protected-dom-cache'));
        if(!dom) await cache.put('/protected-dom-cache',new Response(site));
        const registrations=await navigator.serviceWorker.getRegistrations();
        worker=+registrations.some(r=>r.active&&r.active.scriptURL.endsWith('/probe-sw?site='+site));
        if(!worker) {
          await navigator.serviceWorker.register('/probe-sw?site='+site,{scope:'/'});
          await navigator.serviceWorker.ready;
        }
        const resource=await fetch('/probe-cache?site='+site,{cache:'default'});
        if(!resource.ok || (await resource.text()).length<1000) throw Error('cache');
      } catch (_) { failed=1; }
      await fetch('/probe-state?site='+site+'&page='+encodeURIComponent(location.pathname)+
        '&local='+local+'&dom='+dom+'&worker='+worker+'&failed='+failed,{cache:'no-store'});
    })();</script>""".replace("SITE", site)
    return html_bytes(path, cookie).replace(b"</body>", script.encode() + b"</body>")


class CacheServer(browser.FixtureServer):
    def respond(self, handler):
        parsed = urlsplit(handler.path)
        if parsed.path in ("/app/api/get_proto.php", "/favicon.ico"):
            return super().respond(handler)
        cookie = handler.headers.get("Cookie", "")
        body, status, content, policy = b"", 200, "text/html; charset=utf-8", "no-store"
        set_cookie = ""
        valid = len(handler.path) <= 512 and len(cookie) <= 128 and not parsed.scheme and not parsed.netloc
        if parsed.path in ("/318701", "/318702", "/318712", "/music-sheet/fixture/") and not parsed.query:
            set_cookie = COOKIE_VP if parsed.path.startswith("/music-sheet/") else COOKIE_OS
            valid = valid and cookie in ("", set_cookie)
            body = page_bytes(parsed.path, cookie) if valid else b""
        elif parsed.path in ("/probe-cache", "/probe-sw", "/probe-state"):
            query = parse_qs(parsed.query, keep_blank_values=True, strict_parsing=True)
            site = query.get("site", [""])[0]
            valid = valid and site in ("os", "vp") and all(len(values) == 1 for values in query.values())
            valid = valid and cookie == (COOKIE_OS if site == "os" else COOKIE_VP)
            if parsed.path == "/probe-cache":
                valid = valid and set(query) == {"site"}
                body, content, policy = RESOURCE, "text/plain", "public, max-age=3600, immutable"
            elif parsed.path == "/probe-sw":
                valid = valid and set(query) == {"site"}
                body, content = WORKER, "application/javascript"
            else:
                valid = valid and set(query) == {"site", "page", "local", "dom", "worker", "failed"}
                valid = valid and query.get("page", [""])[0] in ("/318701", "/318702", "/318712", "/music-sheet/fixture/")
                valid = valid and all(query.get(key, [""])[0] in ("0", "1") for key in ("local", "dom", "worker", "failed"))
                body, content = b"observed", "text/plain"
        else:
            valid = False
        with self.lock:
            if not valid or len(self.requests) >= 100:
                self.forbidden += 1
                status, body = 404, b"fixture route refused"
            self.requests.append(dict(ordinal=len(self.requests) + 1, path=handler.path,
                cookie=cookie, status=status, bytes=len(body), sha256=sha256(body).hexdigest(),
                capture_nonce_sha256="", location="", held=False))
        try:
            handler.send_response(status)
            handler.send_header("Content-Length", str(len(body)))
            handler.send_header("Content-Type", content)
            handler.send_header("Cache-Control", policy)
            handler.send_header("Connection", "close")
            if set_cookie:
                handler.send_header("Set-Cookie", set_cookie + "; Path=/; HttpOnly; SameSite=Lax; Max-Age=600")
            handler.end_headers()
            handler.wfile.write(body)
            handler.wfile.flush()
        except (BrokenPipeError, ConnectionResetError, OSError):
            pass
        finally:
            handler.close_connection = True

    def resources(self):
        with self.lock:
            return {site: sum(row["path"] == "/probe-cache?site=" + site for row in self.requests)
                    for site in ("os", "vp")}

    def states(self, site):
        with self.lock:
            result = []
            for row in self.requests:
                parsed = urlsplit(row["path"])
                if parsed.path == "/probe-state":
                    query = parse_qs(parsed.query)
                    if query["site"] == [site]:
                        result.append({key: values[0] for key, values in query.items()} | {"cookie": row["cookie"]})
            return result


class CacheProof(browser.NativeProof):
    """Reuse owned-window I/O; no previous acceptance receipt is synthesized."""
    def __init__(self, exe, bank, midi, output, commit):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        self.output = Path(output).resolve()
        self.output.mkdir(parents=True, exist_ok=False)
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact source commit required")
        self.commit, self.ui = commit, CacheWin32()
        self.client_to_screen = self.ui.user.ClientToScreen
        self.client_to_screen.restype = browser.W.BOOL
        self.client_to_screen.argtypes = [browser.W.HWND, browser.C.POINTER(browser.W.POINT)]
        self.started, self.deadline = time.monotonic(), time.monotonic() + 180
        self.process = self.main = self.browser = self.server = None
        self.current_stage = "initialization"
        loader = self.exe.with_name("WebView2Loader.dll")
        require(sha256(loader.read_bytes()).hexdigest() == LOADER_SHA256, "pinned loader differs")
        self.receipt = dict(schema="pianino.browser-cache.native.v2", commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(), loader_sha256=LOADER_SHA256,
            scope="selected-live-profile-disk-cache", data_kinds=256,
            file_count=None, freed_bytes=None, runtime_version="", fixture_origin="",
            snapshots=[], dialogs=[], captures=[], protected_before={}, protected_after={},
            clean_exits=[], process_ids=[], passed=False)

    def checkpoint(self, stage):
        self.current_stage = stage
        require(stage == STAGES[len(self.receipt["snapshots"])], "native stage order differs")
        metrics = [self.bmetric(i) for i in range(49)]
        site = "os" if metrics[14] == 1 else "vp"
        states = self.server.states(site)
        row = dict(stage=stage, pid=self.process.pid, hwnd=self.browser, metrics=metrics,
                   resources=self.server.resources(), state=states[-1] if states else None,
                   http_count=self.server.count())
        self.receipt["snapshots"].append(row)
        self.save()

    def open_browser(self, provider, failed=False):
        previous = browser.FRAME_SIZE
        try:
            browser.FRAME_SIZE = CAPTURES["cache-before-minimum.png"]
            return super().open_browser(provider, failed)
        finally:
            browser.FRAME_SIZE = previous

    def image(self, name, size):
        previous = browser.FRAME_SIZE
        try:
            browser.FRAME_SIZE = size
            data, method, pixels = self.ui.capture(self.browser, self.process, True)
        finally:
            browser.FRAME_SIZE = previous
        (self.output / name).write_bytes(data)
        self.receipt["captures"].append(dict(file=name, sha256=sha256(data).hexdigest(),
            bytes=len(data), size=list(size), method=method, pixels=pixels, geometry=self.geometry()))
        # Keep the actual frame and rectangles even when geometry validation
        # fails. Pixels alone previously accepted an obviously clipped row.
        self.save()
        validate_geometry(self.receipt["captures"][-1]["geometry"], size, self.process.pid, self.browser)

    def geometry(self):
        client, outer, origin = browser.W.RECT(), browser.W.RECT(), browser.W.POINT()
        require(self.ui.get_client(self.browser, browser.C.byref(client))
                and self.ui.get_rect(self.browser, browser.C.byref(outer))
                and self.client_to_screen(self.browser, browser.C.byref(origin)),
                "cannot observe current browser client coordinates")
        controls = []
        for control in CONTROLS:
            handle = self.ui.child(self.browser, control)
            require(handle and self.ui.is_window(handle), "native browser child absent")
            pid, rect = browser.W.DWORD(), browser.W.RECT()
            self.ui.pid(handle, browser.C.byref(pid))
            require(pid.value == self.process.pid and self.ui.get_rect(handle, browser.C.byref(rect)),
                    "native browser child ownership or rectangle unavailable")
            name = browser.C.create_unicode_buffer(128)
            require(self.ui.class_name(handle, name, len(name)), "native child class unavailable")
            controls.append(dict(id=control, hwnd=handle, text=self.ui.text(handle),
                **{"class": name.value.casefold()},
                rect=[rect.left - origin.x, rect.top - origin.y,
                      rect.right - origin.x, rect.bottom - origin.y],
                visible=bool(self.ui.visible(handle)), enabled=bool(self.ui.enabled(handle))))
        work, maximum = self.ui.desktop(self.browser)
        return dict(pid=self.process.pid, hwnd=self.browser, dpi=self.ui.get_dpi(self.browser),
            client=[client.left, client.top, client.right, client.bottom],
            window=[outer.left, outer.top, outer.right, outer.bottom], work_area=work,
            max_track=maximum, controls=controls)

    def state_after(self, site, count):
        self.wait(lambda: len(self.server.states(site)) > count, "site storage and HTTP probe", 15)
        row = self.server.states(site)[-1]
        require(row["failed"] == "0", "actual site storage/cache probe failed")
        return row

    def navigate_probe(self, url, site, provider):
        before = len(self.server.states(site))
        navigation = self.bmetric(7)
        self.ui.set_text(self.ui.child(self.browser, 200), url)
        self.action(8)
        self.wait(lambda: self.bmetric(7) != navigation, "new real navigation")
        self.ready(provider, seconds=15)
        return self.state_after(site, before)

    def dialog(self, stage, accept, close_guards=False):
        require(self.ui.enabled(self.ui.child(self.browser, 11)), "cache control unexpectedly disabled")
        self.current_stage = stage
        self.ui.post(self.browser, 0x111, 11, 0)
        def preview_ready():
            if self.ui.find(self.process, "#32770"):
                return len(self.ui.find(self.process, "#32770")) == 1
            if self.bmetric(4) and not self.bmetric(48):
                raise AssertionError("native cache preview refused: " + self.visible_status())
            return False
        self.wait(preview_ready, "native cache scope preview")
        dialog = self.ui.find(self.process, "#32770")[0]
        title = self.ui.text(dialog)
        preview = self.ui.text(self.ui.child(dialog, 65535))
        default = self.ui.message(dialog, 0x400) & 0xffff
        require("Очистка кэша" in title and "Online Sequencer" in preview, "wrong native confirmation")
        require("online-sequencer" in preview and "virtual-piano" not in preview, "preview names another profile")
        require(default == 2, "destructive confirmation does not default to Cancel")
        guard = False
        if close_guards:
            self.ui.message(self.browser, 0x10)
            self.ui.message(self.main, 0x10)
            guard = bool(self.ui.is_window(self.browser) and self.ui.is_window(self.main) and self.process.poll() is None)
            require(guard, "cache confirmation did not retain its owning windows")
        self.checkpoint(stage)
        self.receipt["dialogs"].append(dict(stage=stage, title=title, preview=preview,
            default_button=default, choice=1 if accept else 2, close_guard=guard))
        self.ui.post(dialog, 0x111, 1 if accept else 2, 0)
        self.wait(lambda: not self.ui.is_window(dialog) and self.bmetric(48) == 0, "native cache confirmation return")

    def visible_status(self):
        count = self.bmetric(49)
        require(type(count) is int and 0 <= count <= 1024, "bounded native status length")
        units = [self.bmetric(50 + index) for index in range(count)]
        require(all(0 <= unit <= 65535 for unit in units), "bounded native status units")
        return struct.pack("<" + "H" * count, *units).decode("utf-16-le")

    def close_owned(self):
        pid = self.process.pid
        handles = []
        for hwnd in self.ui.find(self.process, browser.BROWSER_CLASS):
            browser_pid = self.ui.message(hwnd, browser.BROWSER_METRIC, 38)
            handle = self.ui.open_process(0x100000, False, browser_pid)
            require(handle, "cannot observe owned browser process exit")
            handles.append(handle)
        self.ui.post(self.main, 0x10, 0, 0)
        require(self.process.wait(12) == 0, "Studio did not exit cleanly")
        for handle in handles:
            try:
                require(self.ui.wait_process(handle, 12000) == 0, "owned WebView process did not exit")
            finally:
                self.ui.close_handle(handle)
        self.receipt["clean_exits"].append(pid)
        self.process = self.main = self.browser = None

    def save(self):
        if self.server:
            (self.output / "http.json").write_bytes(json_bytes(self.server.receipt()))
        (self.output / "check.json").write_bytes(json_bytes(self.receipt))

    def run(self):
        with tempfile.TemporaryDirectory(prefix="pianino-browser-cache-", ignore_cleanup_errors=True) as temporary:
            work = Path(temporary).resolve()
            profile, library = work / "Profile", work / "Music"
            for directory in (profile, library, work / "LocalAppData"):
                directory.mkdir()
            for path, body in PROTECTED.items():
                target = work / path
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(body)
            inventory = lambda: {path: sha256((work / path).read_bytes()).hexdigest() for path in PROTECTED}
            self.receipt["protected_before"] = inventory()
            with CacheServer() as server:
                self.server = server
                self.receipt["fixture_origin"] = server.origin
                try:
                    self.launch(self.exe, "cache", work, profile, library)
                    self.receipt["process_ids"].append(self.process.pid)
                    os_window = self.open_browser(1)
                    self.state_after("os", 0)
                    self.receipt["runtime_version"] = ".".join(str(self.bmetric(i)) for i in range(16, 20))
                    self.checkpoint("os_seed")
                    self.navigate_probe("https://onlinesequencer.net/318702", "os", 1)
                    self.checkpoint("os_warm")
                    self.image("cache-before-minimum.png", CAPTURES["cache-before-minimum.png"])
                    vp_window = self.open_browser(2)
                    self.state_after("vp", 0)
                    self.checkpoint("vp_seed")
                    self.browser = os_window
                    self.dialog("cancel_preview", False, close_guards=True)
                    self.checkpoint("cancel_done")
                    before = len(server.states("os"))
                    self.ui.set_text(self.ui.child(self.browser, 200), "https://onlinesequencer.net/318712")
                    self.action(8)
                    self.wait(lambda: server.held_count() == 1 and self.bmetric(2) == 1, "real pending sequence read")
                    self.state_after("os", before)
                    self.checkpoint("busy_read")
                    require(not self.ui.enabled(self.ui.child(self.browser, 11)), "cache enabled during real read")
                    require(self.ui.message(self.browser, browser.BROWSER_ACTION, 11) == 0, "busy cache command was accepted")
                    require(not self.ui.find(self.process, "#32770"), "busy operation opened confirmation")
                    self.checkpoint("busy_refused")
                    server.release(0)
                    self.ready(1, seconds=15)
                    self.checkpoint("ready_after_busy")
                    self.dialog("clear_preview", True)
                    self.wait(lambda: self.bmetric(43) == 0 and self.bmetric(45) == 1, "real ClearBrowsingData completion", 30)
                    self.checkpoint("clear_done")
                    self.image("cache-completed.png", CAPTURES["cache-completed.png"])
                    self.image("cache-completed-minimum.png", CAPTURES["cache-completed-minimum.png"])
                    self.navigate_probe(OS_URL, "os", 1)
                    self.checkpoint("os_refetched")
                    self.browser = vp_window
                    self.navigate_probe(VP_URL, "vp", 2)
                    self.checkpoint("vp_preserved")
                    self.close_owned()
                    self.launch(self.exe, "cache-restart", work, profile, library)
                    self.receipt["process_ids"].append(self.process.pid)
                    before = len(server.states("os"))
                    self.open_browser(1)
                    self.state_after("os", before)
                    self.checkpoint("restart_os")
                    before = len(server.states("vp"))
                    self.open_browser(2)
                    self.state_after("vp", before)
                    self.checkpoint("restart_vp")
                    self.close_owned()
                    self.receipt["protected_after"] = inventory()
                    self.receipt["passed"] = True
                    self.save()
                    verify(self.output, self.exe, self.bank, self.midi, self.commit)
                    print("BROWSER_CACHE_NATIVE_PASS actual API, 14 snapshots, two clean exits")
                except BaseException as error:
                    self.receipt["passed"] = False
                    self.receipt["failure"] = dict(stage=self.current_stage, error=str(error))
                    if self.browser and self.process.poll() is None and self.ui.is_window(self.browser):
                        try:
                            self.receipt["failure"]["visible_status"] = self.visible_status()
                            self.receipt["failure"]["metrics"] = [self.bmetric(i) for i in range(49)]
                            self.image("cache-failure.png", CAPTURES["cache-completed.png"])
                        except BaseException as observation_error:
                            self.receipt["failure"]["observation_error"] = str(observation_error)
                    self.save()
                    raise
                finally:
                    server.release_all()
                    if self.process and self.process.poll() is None:
                        if self.main and self.ui.is_window(self.main):
                            self.ui.post(self.main, 0x10, 0, 0)
                        try:
                            self.process.wait(3)
                        except subprocess.TimeoutExpired:
                            self.process.kill()
                            self.process.wait(3)


def self_test():
    from urllib.request import Request, urlopen
    with CacheServer() as server:
        with urlopen(server.origin + "/318701", timeout=3) as response:
            require(b"localStorage" in response.read(), "cache fixture script absent")
        request = Request(server.origin + "/probe-cache?site=os", headers={"Cookie": COOKIE_OS})
        with urlopen(request, timeout=3) as response:
            require(response.read() == RESOURCE and "max-age=3600" in response.headers["Cache-Control"], "HTTP cache fixture differs")
        request = Request(server.origin + "/probe-state?site=os&page=%2F318701&local=0&dom=0&worker=0&failed=0", headers={"Cookie": COOKIE_OS})
        with urlopen(request, timeout=3) as response:
            require(response.status == 200, "state fixture failed")
        require(server.resources() == {"os": 1, "vp": 0} and len(server.states("os")) == 1, "cache fixture accounting differs")
    print("BROWSER_CACHE_FIXTURE_PASS server plumbing only; no native acceptance")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("args", nargs="*")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
    elif len(args.args) == 5:
        CacheProof(*args.args).run()
    else:
        parser.error("expected EXE BANK MIDI OUTPUTDIR COMMIT")
