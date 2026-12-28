#!/usr/bin/env python3
"""Normal Home → library → Game Assist → real child/output → exact saved review.

Only the app's ordinary UIA actions and its nonactivating mouse transport are
used. There is no --ci, diagnostic action, helper fixture or synthetic human
keyboard input. The test's two visible windows receive and retain real output;
they are not alt:V or a physical-game acceptance environment.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
import os
from pathlib import Path
import struct
import subprocess
import threading
import time
import traceback

from accessibility_receipt import parse_json, require, tree
from accessibility_window import Client
from assist_owner_receipt import LEVELS, PANEL_CLASS
from attempt_review_receipt import fixture_bytes, ranking_bytes
from browser_window import MAIN_CLASS, Win32
from draft_transfer_inputs import inventory
from game_assist_live_receipt import (CASES, FLAGS, HISTORY_CLASS, SCHEMA, STRIP_CLASS,
    TITLE, activation_contract, clock_contract, history_contract, native_tree, receiver_contract, review_contract, source_binding, verify)
from game_assist_receipt import choice_contract
from midi_output_receipt import snapshot_reply


class Receiver:
    """The receiver's message pump cannot be starved by a blocking UIA call."""
    def __init__(self, ui):
        self.ui, self.hwnd, self.other, self.error = ui, None, None, None
        self.edges, self.other_edges, self.mouse = [], [], []
        self.lock, self.ready = threading.Lock(), threading.Event()
        self.thread = threading.Thread(target=self.run, name="owned-game-receiver", daemon=True)
        self.thread.start()
        require(self.ready.wait(10) and self.error is None and self.hwnd and self.other,
                "owned receiver initialization: " + str(self.error))

    def run(self):
        try:
            ui = self.ui
            PROC = C.WINFUNCTYPE(C.c_ssize_t, W.HWND, W.UINT, C.c_size_t, C.c_ssize_t)
            class Class(C.Structure):
                _fields_ = [("style", W.UINT), ("procedure", PROC), ("class_extra", C.c_int),
                    ("window_extra", C.c_int), ("instance", W.HINSTANCE), ("icon", W.HICON),
                    ("cursor", W.HANDLE), ("background", W.HBRUSH), ("menu", W.LPCWSTR), ("name", W.LPCWSTR)]
            class Message(C.Structure):
                _fields_ = [("hwnd", W.HWND), ("message", W.UINT), ("wp", C.c_size_t),
                    ("lp", C.c_ssize_t), ("time", W.DWORD), ("point", W.POINT), ("private", W.DWORD)]
            def api(name, result, *args, dll=None):
                function = getattr(dll or ui.user, name)
                function.restype, function.argtypes = result, args
                return function
            default = api("DefWindowProcW", C.c_ssize_t, W.HWND, W.UINT, C.c_size_t, C.c_ssize_t)
            destroy = api("DestroyWindow", W.BOOL, W.HWND)
            quit_thread = api("PostQuitMessage", None, C.c_int)
            @PROC
            def receive(hwnd, message, wp, lp):
                if message in (0x201, 0x202):
                    with self.lock:
                        if len(self.mouse) >= 4:
                            self.error = "receiver mouse event bound"
                        else:
                            self.mouse.append(dict(hwnd=int(hwnd), message=message,
                                point=[C.c_short(lp & 0xffff).value, C.c_short((lp >> 16) & 0xffff).value],
                                foreground=int(ui.get_foreground() or 0), at_ns=time.perf_counter_ns()))
                    return 0
                if message in (0x100, 0x101, 0x104, 0x105):
                    with self.lock:
                        rows = self.edges if hwnd == self.hwnd else self.other_edges
                        if len(rows) >= 128:
                            self.error = "receiver event bound"
                        else:
                            rows.append(dict(ordinal=len(rows) + 1, hwnd=int(hwnd), at_ns=time.perf_counter_ns(),
                                foreground=int(ui.get_foreground() or 0), scan=(lp >> 16) & 255,
                                down=message in (0x100, 0x104), extended=bool(lp & (1 << 24)),
                                repeat=message in (0x100, 0x104) and bool(lp & (1 << 30))))
                    return 0
                if message == 0x10:
                    destroy(hwnd)
                    return 0
                if message == 0x2 and hwnd == self.hwnd:
                    if self.other: destroy(self.other)
                    quit_thread(0)
                    return 0
                return default(hwnd, message, wp, lp)
            module = api("GetModuleHandleW", W.HMODULE, W.LPCWSTR, dll=ui.kernel)(None)
            register = api("RegisterClassW", W.ATOM, C.POINTER(Class))
            unregister = api("UnregisterClassW", W.BOOL, W.LPCWSTR, W.HINSTANCE)
            name = f"Pianino.Proof.GameReceiver.{os.getpid()}"
            klass = Class(0, receive, 0, 0, module, None, None, W.HBRUSH(6), None, name)
            require(register(C.byref(klass)), "receiver class registration")
            create = api("CreateWindowExW", W.HWND, W.DWORD, W.LPCWSTR, W.LPCWSTR, W.DWORD,
                         C.c_int, C.c_int, C.c_int, C.c_int, W.HWND, W.HMENU, W.HINSTANCE, C.c_void_p)
            self.other = create(0, name, "Pianino unrelated owned receiver", 0x10cf0000,
                                32, 32, 420, 240, None, None, module, None)
            self.hwnd = create(0, name, "alt:V Pianino owned live proof", 0x10cf0000,
                               60, 60, 860, 620, None, None, module, None)
            require(self.hwnd and self.other, "receiver window creation")
            self.ready.set()
            get = api("GetMessageW", C.c_int, C.POINTER(Message), W.HWND, W.UINT, W.UINT)
            dispatch = api("DispatchMessageW", C.c_ssize_t, C.POINTER(Message))
            translate = api("TranslateMessage", W.BOOL, C.POINTER(Message))
            message = Message()
            while get(C.byref(message), None, 0, 0) > 0:
                translate(C.byref(message)); dispatch(C.byref(message))
            unregister(name, module)
        except BaseException:
            self.error = traceback.format_exc()
            self.ready.set()

    def read(self):
        with self.lock:
            require(self.error is None, "receiver failed: " + str(self.error))
            return list(self.edges), list(self.other_edges)

    def reset(self):
        with self.lock:
            self.edges.clear(); self.other_edges.clear(); self.mouse.clear()

    def mouse_read(self):
        with self.lock:
            require(self.error is None, "receiver failed: " + str(self.error))
            return list(self.mouse)

    def close(self):
        if self.hwnd and self.ui.is_window(self.hwnd): self.ui.post(self.hwnd, 0x10, 0, 0)
        self.thread.join(timeout=5)
        require(not self.thread.is_alive() and self.error is None, "receiver did not close")


class Child:
    """Retain the actual app-created child's process object across PID reuse."""
    def __init__(self, proof):
        ui, owner = proof.ui, proof.process.pid
        class Entry(C.Structure):
            _fields_ = [("size", W.DWORD), ("usage", W.DWORD), ("pid", W.DWORD),
                ("heap", C.c_size_t), ("module", W.DWORD), ("threads", W.DWORD),
                ("parent", W.DWORD), ("priority", W.LONG), ("flags", W.DWORD), ("exe", W.WCHAR * 260)]
        create = ui.kernel.CreateToolhelp32Snapshot
        create.restype, create.argtypes = W.HANDLE, (W.DWORD, W.DWORD)
        first, next_entry = ui.kernel.Process32FirstW, ui.kernel.Process32NextW
        for fn in (first, next_entry): fn.restype, fn.argtypes = W.BOOL, (W.HANDLE, C.POINTER(Entry))
        snapshot = create(2, 0)
        require(snapshot and snapshot != C.c_void_p(-1).value, "child process inventory")
        candidates = []
        try:
            row = Entry(); row.size = C.sizeof(row)
            present = first(snapshot, C.byref(row))
            while present:
                if row.parent == owner and row.exe.casefold() == proof.exe.name.casefold(): candidates.append(row.pid)
                present = next_entry(snapshot, C.byref(row))
        finally:
            ui.close_handle(snapshot)
        require(len(candidates) == 1, "ordinary Prepare must create exactly one same-executable child")
        self.ui, self.handle = ui, ui.open_process(0x1000 | 0x100000 | 1, False, candidates[0])
        require(self.handle and ui.process_id(self.handle) == candidates[0], "retain actual helper process")
        path, size = C.create_unicode_buffer(32768), W.DWORD(32768)
        require(ui.process_image(self.handle, 0, path, C.byref(size))
                and Path(path.value).resolve() == proof.exe, "ordinary helper executable differs")
        times = ui.kernel.GetProcessTimes
        times.restype, times.argtypes = W.BOOL, (W.HANDLE, *([C.POINTER(W.FILETIME)] * 4))
        creation, ended, kernel, user = (W.FILETIME() for _ in range(4))
        require(times(self.handle, C.byref(creation), C.byref(ended), C.byref(kernel), C.byref(user)), "helper creation identity")
        self.row = dict(pid=candidates[0], parent_pid=owner, image=path.value,
            image_sha256=sha256(Path(path.value).read_bytes()).hexdigest(),
            created_filetime=(creation.dwHighDateTime << 32) | creation.dwLowDateTime,
            ready_wait=ui.wait_process(self.handle, 0))
        require(self.row["ready_wait"] == 258, "prepared helper already exited")

    def finished(self):
        return self.ui.wait_process(self.handle, 0) == 0

    def retain_exit(self):
        code = W.DWORD()
        get = self.ui.kernel.GetExitCodeProcess
        get.restype, get.argtypes = W.BOOL, (W.HANDLE, C.POINTER(W.DWORD))
        require(get(self.handle, C.byref(code)), "real helper exit code")
        self.row.update(final_wait=self.ui.wait_process(self.handle, 0), exit_code=code.value)
        return self.row

    def close(self):
        if self.handle:
            self.ui.close_handle(self.handle); self.handle = None


class Proof:
    def __init__(self, exe, bank, output, commit):
        self.exe, self.bank = (Path(path).resolve(strict=True) for path in (exe, bank))
        self.output = Path(output).resolve(); self.output.mkdir(parents=True, exist_ok=False)
        self.ui, self.process, self.hwnd, self.panel, self.client = Win32(), None, None, None, None
        self.receiver, self.child = None, None
        self.cursor_original = None
        self.kind, self.waiting_for = "studio", "initialization"
        self.evidence = dict(schema=SCHEMA, commit=commit, execution_completed=False, passed=False,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(), bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            source_files=source_binding(commit), commands=[], bindings=[], cases=[], files=[], cleanup_errors=[], **dict.fromkeys(FLAGS, False))
        # Older Python Windows runtimes expose coarse GetTickCount64 values
        # through monotonic_ns. Every compared observation below uses QPC;
        # deadline durations remain on their separate monotonic clock.
        clock = time.get_clock_info("perf_counter")
        self.evidence["timestamp_clock"] = dict(api="time.perf_counter_ns", implementation=clock.implementation,
            resolution_seconds=clock.resolution, monotonic=clock.monotonic, adjustable=clock.adjustable)
        clock_contract(self.evidence["timestamp_clock"])
        inputs = parse_json((self.output.parent / "inputs.json").read_bytes())
        require(all(inputs.get(key) == self.evidence[key] for key in ("commit", "exe_sha256", "bank_sha256"))
                and inputs.get("fonts") == inventory(self.exe.parent / "fonts")
                and inputs.get("loader_sha256") == sha256((self.exe.parent / "WebView2Loader.dll").read_bytes()).hexdigest(),
                "ordinary live candidate/asset identity differs from prepared inputs")
        self.evidence["inputs"] = self.retain(self.output.parent / "inputs.json", "inputs.json")

    def wait(self, predicate, label, seconds=20):
        self.waiting_for = label
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            if self.process is not None: require(self.process.poll() is None, "ordinary application exited: " + label)
            if predicate(): return
            time.sleep(.015)
        raise ValueError("ordinary live wait expired: " + label)

    def retain(self, path, name):
        data = path.read_bytes(); (self.output / name).write_bytes(data)
        return dict(file=name, bytes=len(data), sha256=sha256(data).hexdigest())

    def json_file(self, name, value):
        path = self.output / name
        path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        data = path.read_bytes()
        return dict(file=name, bytes=len(data), sha256=sha256(data).hexdigest())

    def call(self, label, op, **args):
        self.waiting_for = label
        return self.client.call(label, op, **args)

    def invoke(self, label, ident):
        self.call(label, "invoke", id=ident)

    def observe(self, label, check, seconds=20):
        deadline = time.monotonic() + seconds
        for attempt in range(256):
            require(self.process.poll() is None and time.monotonic() < deadline, "live snapshot deadline: " + label)
            response = self.call(f"{label}-snapshot-{attempt}", "snapshot", allow_error=True)
            if snapshot_reply(response):
                nodes = tree(response["result"], self.process.pid) if self.kind == "studio" else native_tree(response["result"], self.process.pid, self.kind)
                if check(nodes): return len(self.evidence["commands"]), nodes
            time.sleep(.035)
        raise ValueError("ordinary visible state did not settle: " + label)

    def bind(self, label, kind):
        if kind == "studio":
            self.panel = None
            self.call(label, "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        else:
            name = PANEL_CLASS if kind == "assist" else HISTORY_CLASS
            self.wait(lambda: len(self.ui.find(self.process, name)) == 1, label)
            self.panel = self.ui.find(self.process, name)[0]
            self.call(label, "bind-native-settings", pid=self.process.pid, hwnd=int(self.panel))
            owner = self.ui.user.GetWindow
            owner.restype, owner.argtypes = W.HWND, (W.HWND, W.UINT)
            row = dict(command=len(self.evidence["commands"]), kind=kind, hwnd=int(self.panel),
                       pid=self.process.pid, owner=int(owner(self.panel, 4) or 0),
                       parent_enabled=bool(self.ui.enabled(self.hwnd)), dpi=self.ui.get_dpi(self.panel))
            self.evidence["bindings"].append(row)
            require(row["owner"] == self.hwnd and not row["parent_enabled"] and row["dpi"] == 96,
                    "ordinary native modal ownership/DPI changed")
        self.kind = kind

    def launch(self):
        work = self.output / "work"
        self.profile = work / "Local" / "PianinoStudio" / "NeonPreview"
        self.music, self.practice = self.profile / "Music", self.profile / "Practice"
        self.music.mkdir(parents=True); (self.practice / "Records").mkdir(parents=True)
        self.midi = self.music / (TITLE + ".mid"); self.midi.write_bytes(fixture_bytes())
        index = bytearray(b"PNMUSIC1" + struct.pack("<QII", 44, 1, 0))
        index.extend(struct.pack("<QB", 43, 0) + sha256(self.midi.read_bytes()).digest())
        for value in (TITLE, str(self.midi)):
            data = value.encode("utf-8"); index.extend(struct.pack("<I", len(data)) + data)
        (self.music / "music.pnlib").write_bytes(index + sha256(index).digest())
        self.ranking = self.practice / "Records" / "neon-performance-results3187.json"
        self.backup = self.ranking.with_name(self.ranking.name + ".bak")
        for path in (self.ranking, self.backup): path.write_bytes(ranking_bytes())
        self.evidence["files"].extend((self.retain(self.midi, "source-before.mid"), self.retain(self.ranking, "ranking-before.bin")))
        env = {key: value for key, value in os.environ.items() if not key.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work / "Local"), APPDATA=str(work / "Roaming"))
        args = [str(self.exe), "--layout", "studio", str(self.bank)]
        self.stdout, self.stderr = ((self.output / name).open("xb") for name in ("studio.stdout", "studio.stderr"))
        self.process = subprocess.Popen(args, cwd=self.exe.parent, env=env, stdout=self.stdout, stderr=self.stderr)
        self.wait(lambda: len(self.ui.find(self.process, MAIN_CLASS)) == 1, "ordinary main window", 30)
        self.hwnd = self.ui.find(self.process, MAIN_CLASS)[0]
        self.ui.size(self.hwnd)
        self.evidence["process"] = dict(pid=self.process.pid, hwnd=int(self.hwnd), args=args, bank=str(self.bank),
            local_appdata=env["LOCALAPPDATA"], pianino_environment=sorted(key for key in env if key.upper().startswith("PIANINO_")))
        self.client = Client(self.output, self.evidence, startup_timeout=45, command_limit=8192)
        self.bind("bind-home", "studio")
        self.observe("home", lambda n: "home.music" in n)
        self.invoke("open-library", "home.music")
        self.observe("library", lambda n: "library.song.43" in n)
        self.invoke("open-source", "library.song.43")
        self.observe("studio", lambda n: n.get("studio.mapping", {}).get("enabled") is True)
        self.invoke("select-virtual", "studio.mapping")
        self.observe("virtual", lambda n: "Virtual Piano" in n.get("studio.mapping", {}).get("name", ""))
        self.invoke("select-game", "studio.place.game")
        self.observe("automatic-game-preparation", lambda n: "p09.back" in n)
        self.invoke("leave-vocal", "p09.back")
        self.observe("game-source", lambda n: "game.back" in n)
        self.invoke("leave-game-source", "game.back")
        self.observe("game-ready", lambda n: n.get("studio.place.game", {}).get("selected") is True
                     and n.get("studio.mode.assisted", {}).get("enabled") is True)
        self.receiver = Receiver(self.ui)
        self.evidence["target"] = dict(pid=os.getpid(), hwnd=int(self.receiver.hwnd), other_hwnd=int(self.receiver.other),
            label=f"alt:V Pianino owned live proof · PID {os.getpid()}",
            **{"class": f"Pianino.Proof.GameReceiver.{os.getpid()}"}, physical_game=False)

    def choose(self, label, ident, index):
        result = self.call(label, "select-index", id=str(ident), text="", number=index)
        return choice_contract(result["result"], str(ident), index, self.process.pid)

    def cursor_on(self, hwnd, point):
        get_cursor, set_cursor = self.ui.user.GetCursorPos, self.ui.user.SetCursorPos
        get_cursor.restype, get_cursor.argtypes = W.BOOL, (C.POINTER(W.POINT),)
        set_cursor.restype, set_cursor.argtypes = W.BOOL, (C.c_int, C.c_int)
        if self.cursor_original is None:
            current = W.POINT(); require(get_cursor(C.byref(current)), "original cursor position")
            self.cursor_original = (current.x, current.y)
        convert = self.ui.user.ClientToScreen
        convert.restype, convert.argtypes = W.BOOL, (W.HWND, C.POINTER(W.POINT))
        screen = W.POINT(*point)
        require(convert(hwnd, C.byref(screen)) and set_cursor(screen.x, screen.y), "owned window cursor position")
        actual = W.POINT()
        require(get_cursor(C.byref(actual)) and (actual.x, actual.y) == (screen.x, screen.y),
                "actual cursor differs from the owned client point")
        under_pointer = self.ui.user.WindowFromPoint
        under_pointer.restype, under_pointer.argtypes = W.HWND, (W.POINT,)
        return actual, int(under_pointer(actual) or 0)

    def activate_receiver(self, case, lease):
        # SetForegroundWindow did not activate the receiver on the real df6
        # desktop. One genuine mouse click in our own blank receiver
        # obtains normal activation; no foreground-lock or product bypass.
        hwnd, target = self.receiver.hwnd, self.evidence["target"]
        pid, name, rect = W.DWORD(), C.create_unicode_buffer(128), W.RECT()
        self.ui.pid(hwnd, C.byref(pid)); self.ui.class_name(hwnd, name, len(name))
        require(pid.value == os.getpid() == target["pid"] and name.value == target["class"]
                and self.ui.is_window(hwnd) and self.ui.visible(hwnd)
                and self.ui.get_client(hwnd, C.byref(rect)) and rect.left == rect.top == 0
                and rect.right >= 400 and rect.bottom >= 300, "activation target is not our owned receiver")
        row = dict(api="SendInput mouse down/up", hwnd=int(hwnd), pid=pid.value,
            **{"class": name.value}, client_rect=[rect.left, rect.top, rect.right, rect.bottom],
            point=[rect.right // 2, rect.bottom // 2], foreground_before=int(self.ui.get_foreground() or 0),
            placement_api="SetWindowPos", placement_flags=0x53,
            cursor_api="SetCursorPos/ClientToScreen/WindowFromPoint")
        case["activation"] = row
        require(not self.receiver.mouse_read() and row["foreground_before"] != hwnd,
                "receiver was already activated before the explicit owned click")
        # Raising this test-owned window without activation makes the verified
        # client point visible. Its normal z-order is restored before Start.
        row["raise_succeeded"] = bool(self.ui.set_pos(hwnd, C.c_void_p(-1), 0, 0, 0, 0, 0x53))
        require(row["raise_succeeded"], "owned receiver nonactivating raise")
        try:
            row["foreground_after_raise"] = int(self.ui.get_foreground() or 0)
            require(row["foreground_after_raise"] == row["foreground_before"],
                    "raising the owned receiver changed foreground before the click")
            screen, cursor = self.cursor_on(hwnd, row["point"])
            cursor_pid = W.DWORD(); self.ui.pid(cursor, C.byref(cursor_pid))
            row.update(screen_point=[screen.x, screen.y], cursor_hwnd=cursor, cursor_pid=cursor_pid.value)
            require(cursor == hwnd and cursor_pid.value == os.getpid(), "activation point is not inside the owned receiver")
            pressed = self.ui.user.GetAsyncKeyState
            pressed.restype, pressed.argtypes = C.c_short, (C.c_int,)
            row["left_button_down_before"] = bool(pressed(1) & 0x8000)
            require(not row["left_button_down_before"], "mouse button already held before receiver activation")
            class Mouse(C.Structure):
                _fields_ = [("dx", W.LONG), ("dy", W.LONG), ("data", W.DWORD),
                            ("flags", W.DWORD), ("time", W.DWORD), ("extra", C.c_size_t)]
            class Data(C.Union):
                _fields_ = [("mouse", Mouse)]
            class Input(C.Structure):
                _fields_ = [("kind", W.DWORD), ("data", Data)]
            send = self.ui.user.SendInput
            send.restype, send.argtypes = W.UINT, (W.UINT, C.POINTER(Input), C.c_int)
            inputs = (Input * 2)(*(Input(0, Data(Mouse(0, 0, 0, flag, 0, 0))) for flag in (2, 4)))
            row.update(input_size=C.sizeof(Input), input_types=[0, 0], mouse_flags=[2, 4],
                at_ns=time.perf_counter_ns())
            require(row["input_size"] == 40, "native x64 mouse input layout")
            row["foreground_before_input"] = int(self.ui.get_foreground() or 0)
            require(row["foreground_before_input"] == row["foreground_before"],
                    "owned receiver became foreground before the actual mouse pair")
            row["inserted"] = int(send(2, inputs, C.sizeof(Input)))
            if row["inserted"] == 1:
                # A partial pair is a failure, but must not leave our mouse
                # button held on the desktop while the child is cancelled.
                row["partial_release"] = int(send(1, C.byref(inputs[1]), C.sizeof(Input)))
            require(row["inserted"] == 2, "owned receiver mouse activation was not delivered as a complete pair")
            self.wait(lambda: self.ui.get_foreground() == hwnd and len(self.receiver.mouse_read()) == 2,
                      "selected receiver foreground", 5)
            row["received"] = self.receiver.mouse_read()
        finally:
            row["normal_z_order_restored"] = bool(self.ui.set_pos(hwnd, C.c_void_p(-2), 0, 0, 0, 0, 0x53))
            row["foreground_after"] = int(self.ui.get_foreground() or 0)
            row["observed_at_ns"] = time.perf_counter_ns()
        received, other = self.receiver.read()
        row.update(program_edges=len(received), other_edges=len(other),
                   lease_clean=not lease.exists() or lease.read_bytes() == b"PNP09S01C")
        activation_contract(row, target, case["before_start_foreground"], case["before_start_at_ns"])

    def click(self, command):
        self.wait(lambda: len(self.ui.find(self.process, STRIP_CLASS)) == 1, "ordinary live transport")
        strip = self.ui.find(self.process, STRIP_CLASS)[0]
        require(self.ui.get_foreground() == self.receiver.hwnd and self.ui.get_dpi(strip) == 96,
                "transport must retain selected owned foreground at 96 DPI")
        rect = W.RECT(); require(self.ui.get_client(strip, C.byref(rect)) and rect.right == 376 and rect.bottom >= 66,
                                 "ordinary transport geometry changed")
        # Fresh queued mouse messages go through the production hit-test,
        # painted-geometry ticket and down/up-age checks. No private action.
        time.sleep(.060)
        point = [135, 42] if command == "start" else [317, 42]
        screen, cursor = self.cursor_on(strip, point)
        # TrackMouseEvent in the production Down handler must see the actual
        # pointer inside the strip. A posted Down outside it can otherwise
        # enqueue WM_MOUSELEAVE and legitimately revoke the click ticket.
        require(cursor == strip and self.ui.get_foreground() == self.receiver.hwnd,
                "cursor is not over the explicitly owned nonactivating transport")
        lp = point[0] | (point[1] << 16)
        row = dict(command=command, api="PostMessageW mouse down/up", hwnd=int(strip), pid=self.process.pid,
            **{"class": STRIP_CLASS}, foreground=int(self.ui.get_foreground()), dpi=96, point=point,
            messages=[0x201, 0x202], at_ns=time.perf_counter_ns(), cursor_api="SetCursorPos/ClientToScreen/WindowFromPoint",
            cursor_hwnd=cursor, screen_point=[screen.x, screen.y])
        require(self.ui.post(strip, 0x201, 1, lp), "ordinary transport mouse down")
        require(self.ui.post(strip, 0x202, 0, lp), "ordinary transport mouse up")
        return row

    def attempt(self, label):
        self.receiver.reset()
        case = dict(label=label, observations={}, clicks=[]); self.evidence["cases"].append(case)
        self.ui.foreground(self.hwnd)
        self.wait(lambda: self.ui.get_foreground() == self.hwnd, "ordinary Studio foreground", 5)
        self.invoke(label + "-open-assist", "studio.mode.assisted")
        self.bind(label + "-bind-assist", "assist")
        self.observe(label + "-draft", lambda n: n.get("1001", {}).get("enabled") is True)
        self.choose(label + "-fixed-expert", 1001, 4)
        if label != CASES[0]: self.choose(label + "-adaptive", 1001, 5)
        # Refresh is a real button; explicitly selecting the only owned
        # alt:V-labelled entry is required on every attempt.
        self.observe(label + "-choices", lambda n: n["1001"]["selection_names"] == [LEVELS[4] if label == CASES[0] else "Адаптивный"])
        self.invoke(label + "-refresh", "1010")
        self.observe(label + "-targets", lambda n: n["1009"]["enabled"])
        items = self.choose(label + "-placeholder", 1009, 0)
        target = self.evidence["target"]["label"]
        require(items.count(target) == 1, "owned target absent or ambiguous")
        self.choose(label + "-target", 1009, items.index(target))
        ordinal, _ = self.observe(label + "-ready", lambda n: n["1009"]["selection_names"] == [target] and n["1006"]["enabled"])
        case["observations"]["ready"] = ordinal
        archives = set((self.practice / "AttemptReviews").glob("*.pnreview"))
        self.invoke(label + "-prepare", "1006")
        ordinal, _ = self.observe(label + "-awaiting-start", lambda n: "Перейдите в выбранное окно" in n["1005"]["name"])
        case["observations"]["awaiting-start"] = ordinal
        self.child = Child(self); case["child"] = self.child.row
        require(self.ui.get_foreground() != self.receiver.hwnd, "preparation should remain on its ordinary dialog")
        time.sleep(.120)
        received, other = self.receiver.read(); require(not received and not other, "Prepare produced game input")
        lease = self.music / "P09" / "active-session.p09"
        case.update(before_start_edges=len(received), before_start_foreground=int(self.ui.get_foreground() or 0),
                    before_start_at_ns=time.perf_counter_ns(),
                    before_start_clean=not lease.exists() or lease.read_bytes() == b"PNP09S01C")
        require(case["before_start_clean"], "Prepare acquired an output lease before Start")
        self.activate_receiver(case, lease)
        case["clicks"].append(self.click("start"))
        if label == CASES[2]:
            self.wait(lambda: len(self.receiver.read()[0]) >= 4, "two real accompaniment notes", 10)
            case["clicks"].append(self.click("stop"))
        self.wait(self.child.finished, "actual helper exited", 15)
        self.child.retain_exit()
        # The receiver has its own continuously running pump. Allow final
        # queued releases to arrive before retaining an immutable trace.
        time.sleep(.060)
        received, other = self.receiver.read()
        case["received"] = self.json_file(label + "-received.json", received)
        case["other_received"] = self.json_file(label + "-other-received.json", other)
        receiver_contract(received, self.evidence["target"], label)
        require(other == [], "program output reached unrelated owned receiver")
        case["lease"] = self.retain(lease, label + "-lease.p09")
        ordinal, _ = self.observe(label + "-saved", lambda n: n.get("1011", {}).get("enabled") is True
                                  and "Игровой разбор сохранён." in n["1005"]["name"])
        case["observations"]["saved"] = ordinal
        added = set((self.practice / "AttemptReviews").glob("*.pnreview")) - archives
        require(len(added) == 1, "ordinary attempt must publish exactly one new detailed review")
        archive = added.pop(); raw = archive.read_bytes(); detail = review_contract(raw, label)
        require(archive.name == f"{detail['id']:032x}.pnreview", "archive path identity")
        case.update(review=self.retain(archive, label + ".pnreview"), review_id=f"{detail['id']:032x}", plan_sha256=detail["plan_sha256"])
        self.invoke(label + "-open-review", "1011")
        self.bind(label + "-bind-history", "history")
        def exact_history(nodes):
            try: history_contract(nodes, detail); return True
            except ValueError: return False
        ordinal, _ = self.observe(label + "-history", exact_history)
        case["observations"]["history"] = ordinal
        case["review_after"] = self.retain(archive, label + "-after.pnreview")
        self.invoke(label + "-close-history", "1014")
        self.wait(lambda: not self.ui.find(self.process, HISTORY_CLASS) and self.ui.enabled(self.hwnd), "history closed")
        self.bind(label + "-bind-studio", "studio")
        self.observe(label + "-returned", lambda n: n.get("studio.mode.assisted", {}).get("enabled") is True)
        self.child.close(); self.child = None

    def run(self):
        self.launch()
        for label in CASES: self.attempt(label)
        self.client.finish(); self.client = None
        require(self.ui.post(self.hwnd, 0x10, 0, 0), "ordinary application close")
        self.evidence["process"]["exit_code"] = self.process.wait(timeout=20)
        require(self.evidence["process"]["exit_code"] == 0, "ordinary application exit")
        self.evidence["process"]["exit_at_ns"] = time.perf_counter_ns()
        # Shutdown is part of the protected-data boundary: no queued final
        # publication may escape the last retained comparison.
        self.evidence["files"].extend((self.retain(self.midi, "source-after.mid"),
            self.retain(self.ranking, "ranking-after.bin"), self.retain(self.backup, "ranking-backup-after.bin")))
        self.evidence["protected_after_exit_at_ns"] = time.perf_counter_ns()
        self.receiver.close(); self.receiver = None
        self.evidence.update(execution_completed=True, passed=True)

    def cleanup(self):
        # Keep the explicitly owned target available while requesting normal
        # cancellation; destroying it first would deny the helper its cleanup.
        try:
            if self.process is not None and self.process.poll() is None:
                # The transport is deliberately hidden while its target lacks
                # foreground. Closing the actual Assist dialog also cancels a
                # prepared child and defers destruction until its join.
                panels = self.ui.find(self.process, PANEL_CLASS)
                klass = PANEL_CLASS if panels else STRIP_CLASS
                for hwnd in panels or self.ui.find(self.process, STRIP_CLASS):
                    posted = bool(self.ui.post(hwnd, 0x10, 0, 0))
                    self.evidence.setdefault("cleanup_actions", []).append(dict(
                        hwnd=int(hwnd), pid=self.process.pid, **{"class": klass},
                        message=0x10, posted=posted, at_ns=time.perf_counter_ns()))
                    require(posted, "ordinary owned dialog cancellation")
                if self.child is not None:
                    self.ui.wait_process(self.child.handle, 3500)
                    if not self.child.finished():
                        self.evidence["cleanup_errors"].append("helper failed bounded cancellation; terminated owned process")
                        self.ui.terminate_process(self.child.handle, 97)
                        self.ui.wait_process(self.child.handle, 2000)
                if self.hwnd: self.ui.post(self.hwnd, 0x10, 0, 0)
                try: self.process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    self.process.kill(); self.process.wait(timeout=5)
        except BaseException as error:
            self.evidence["cleanup_errors"].append("native cleanup: " + str(error))
        if "failure" in self.evidence:
            try:
                if self.receiver is not None:
                    received, other = self.receiver.read()
                    self.json_file("failure-received.json", received)
                    self.json_file("failure-other-received.json", other)
                    self.json_file("failure-mouse-received.json", self.receiver.mouse_read())
                if self.child is not None and self.child.finished():
                    self.json_file("failure-child.json", self.child.retain_exit())
            except BaseException as error:
                self.evidence["cleanup_errors"].append("retaining failure observations: " + str(error))
        for resource in (self.child, self.receiver):
            if resource is not None:
                try: resource.close()
                except BaseException as error: self.evidence["cleanup_errors"].append(str(error))
        if self.cursor_original is not None:
            if not self.ui.user.SetCursorPos(*self.cursor_original):
                self.evidence["cleanup_errors"].append("original cursor position was not restored")
        if self.client is not None: self.client.cleanup()
        for name in ("stdout", "stderr"):
            if hasattr(self, name): getattr(self, name).close()
        self.json_file("check.json", self.evidence)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "commit"): parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit)
    try:
        proof.run()
    except BaseException:
        proof.evidence["failure"] = dict(waiting_for=proof.waiting_for, traceback=traceback.format_exc())
        raise
    finally:
        proof.cleanup()
    print(json.dumps(verify(args.output), ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
