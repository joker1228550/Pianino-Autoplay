#!/usr/bin/env python3
"""Drive the ordinary Help route in isolated owned Windows processes.

UIA and ordinary mouse/key messages exercise the product handlers. Modifier
state is shared only with the owned GUI thread and restored in finally; there
is no SendInput, keyboard hook, physical audio, user profile or application state
injection. See the official AttachThreadInput/GetKeyboardState documentation.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import time

from accessibility_window import Client
from accessibility_receipt import require, tree
from shortcut_confirmation_receipt import clear_confirmation
from browser_window import Win32, MAIN_CLASS
import recognition_window as native
from help_receipt import (
    ROOT, SCHEMA, SUBDIR, CLASS, CI, IDS, BUTTONS, HOME, FLAGS, STEPS, PROTECTED,
    custom_bindings, delivered_readme, digest, row, sources, panel, accessible, verify,
    search_edit_ready, SEARCH_READY_LIMIT, STALE_READ, FIRST_SCORE, first_step_screen,
)

get_owner = native.api("GetWindow", W.HWND, W.HWND, W.UINT)
get_id = native.api("GetDlgCtrlID", C.c_int, W.HWND)
get_style = native.api("GetWindowLongW", C.c_long, W.HWND, C.c_int)
screen_to_client = native.api("ScreenToClient", W.BOOL, W.HWND, C.POINTER(W.POINT))
attach_input = native.api("AttachThreadInput", W.BOOL, W.DWORD, W.DWORD, W.BOOL)
get_keyboard = native.api("GetKeyboardState", W.BOOL, C.POINTER(C.c_ubyte))
set_keyboard = native.api("SetKeyboardState", W.BOOL, C.POINTER(C.c_ubyte))
get_thread = native.api("GetCurrentThreadId", W.DWORD, dll=C.WinDLL("kernel32"))
get_focus = native.api("GetFocus", W.HWND)


class Panel(native.Window):
    def __init__(self, proof, hwnd):
        self.proof, self.hwnd, self.process = proof, hwnd, proof.process
        self.layout_dpi, self.clicks = None, 0

    def metric(self, key):
        return self.message(self.hwnd, CI, key)

    def controls(self):
        self.proof.owned()
        client, origin = W.RECT(), W.POINT()
        require(native.get_client(self.hwnd, C.byref(client)) and native.client_to_screen(self.hwnd, C.byref(origin)), "Help client disappeared")
        require(native.get_dpi(self.hwnd) == 96, "Help CI needs actual 96 DPI")
        found, hwnd = [], get_owner(self.hwnd, 5)
        while hwnd:
            require(len(found) < 32, "Help native child count bound")
            found.append(get_id(hwnd)); hwnd = get_owner(hwnd, 2)
        require(sorted(found) == sorted(IDS), "Help native child set changed")
        result = {}
        for ident in IDS:
            hwnd, rect, pid = self.control(ident), W.RECT(), W.DWORD()
            require(native.window_pid(hwnd, C.byref(pid)) and pid.value == self.process.pid
                    and native.get_rect(hwnd, C.byref(rect)), "Help native control identity")
            font = self.message(hwnd, 0x31)
            logfont = C.create_string_buffer(92)
            require(font and native.get_object(font, len(logfont), logfont) == len(logfont), "Help native font unavailable")
            height, = struct.unpack_from("<i", logfont.raw)
            label = self.text(ident)
            value = dict(pid=pid.value, text=label, enabled=self.enabled(ident), visible=bool(native.is_visible(hwnd)),
                font_height=height, rect=[rect.left-origin.x, rect.top-origin.y, rect.right-origin.x, rect.bottom-origin.y])
            if ident in BUTTONS:
                local_font, dc = native.create_font(logfont), native.create_dc(None)
                require(local_font and dc, "Help native text measurement resources")
                old = native.select_object(dc, local_font)
                try:
                    size = W.SIZE()
                    require(native.text_extent(dc, label, len(label), C.byref(size)), "Help label measurement")
                    value["label_fits"] = size.cx + 8 <= rect.right - rect.left and size.cy <= rect.bottom - rect.top
                finally:
                    if old: native.select_object(dc, old)
                    native.delete_dc(dc); native.delete_object(local_font)
            if ident == 110: value["read_only"] = bool(get_style(hwnd, -16) & 0x800)
            result[str(ident)] = value
        return [client.right, client.bottom], result

    def geometry(self):
        size, _ = self.controls()
        return dict(client=size, dpi=96)


class Proof:
    def __init__(self, exe, bank, output, commit):
        self.exe, self.bank = (Path(p).resolve(strict=True) for p in (exe, bank))
        self.output = Path(output).resolve(strict=True) / SUBDIR
        self.output.mkdir()
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "Help exact source commit required")
        self.ui, self.process, self.main, self.panel = Win32(), None, None, None
        self.started, self.stage = time.monotonic(), "initialization"
        self.evidence = dict(schema=SCHEMA, commit=commit, passed=False, **dict.fromkeys(FLAGS, False),
            cleanup_errors=[], exe_sha256=digest(self.exe.read_bytes()), bank_sha256=digest(self.bank.read_bytes()),
            pids=[], clean_exits=[], source_files=[], observations=[], captures=[], commands=[], files={},
            keyboard=[], mouse=[], owner_restored=[], first_steps=[])
        for name in sources():
            raw = (ROOT / name).read_bytes()
            pinned = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT, timeout=10)
            require(raw == pinned, "Help uncommitted proof source: " + name)
            self.evidence["source_files"].append(row(name, raw))
        self.readme = self.exe.with_name("README_RU.txt")
        require(self.readme.is_file() and self.readme.read_bytes() == delivered_readme(), "Help owned packaged instruction required")
        self.keep("manual", self.readme.read_bytes())
        self.work = self.output / "profiles"
        self.work.mkdir()
        self.dropdir = self.work / "first-step-source"
        self.dropdir.mkdir()
        self.first_score = self.dropdir / "Этюд 🎵.mid"
        self.first_score.write_bytes(FIRST_SCORE)
        self.normal = self.work / "normal"
        for name, raw in PROTECTED.items():
            path = self.normal / name; path.parent.mkdir(parents=True, exist_ok=True); path.write_bytes(raw)
        self.evidence["protected_before"] = self.protected()
        self.client = Client(self.output, self.evidence, startup_timeout=45)

    def keep(self, key, raw):
        path = self.output / (key + ".bin")
        path.write_bytes(raw)
        self.evidence["files"][key] = row(path.name, raw)

    def protected(self):
        return {name: digest((self.normal / name).read_bytes()) for name in PROTECTED}

    def owned(self):
        require(time.monotonic() - self.started < 300, "Help native proof exceeded five-minute bound")
        require(self.process is not None and self.process.poll() is None and self.ui.find(self.process, MAIN_CLASS) == [self.main], "Help owned Studio process disappeared")

    def wait(self, condition, reason, seconds=12):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            self.owned()
            if condition(): return
            time.sleep(.025)
        detail = self.panel.text(115) if self.panel and self.ui.is_window(self.panel.hwnd) else ""
        raise ValueError("Help timeout: " + reason + ": " + detail)

    def metric(self, key):
        return self.ui.message(self.main, 0x8152, key)

    def call(self, label, op, **args):
        return self.client.call(label, op, **args)

    def bind_main(self, label):
        self.call(label, "bind", hwnd=int(self.main), pid=self.process.pid)

    def launch(self, work, kind):
        self.stage = kind
        self.profile = work / "PianinoStudio/NeonPreview"
        self.profile.mkdir(parents=True, exist_ok=True)
        self.preference = self.profile / "help-settings.v1"
        env = {k:v for k,v in os.environ.items() if not k.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work), PIANINO_HELP_PROFILE=str(self.preference), PIANINO_OFFLINE_METADATA="1",
                   PIANINO_LIBRARY_DIR=str(work / "Music"), PIANINO_RECOVERY_DIR=str(work / "Versions"),
                   PIANINO_DROP_DIR=str(self.dropdir))
        self.process = subprocess.Popen([str(self.exe), "--ci", str(self.bank)], cwd=self.exe.parent, env=env,
                                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            require(self.process.poll() is None, "Help Studio startup exited")
            windows = self.ui.find(self.process, MAIN_CLASS)
            if len(windows) == 1:
                self.main = windows[0]; break
            time.sleep(.025)
        else: raise ValueError("Help Studio startup timeout")
        self.evidence["pids"].append(self.process.pid)
        self.wait(lambda: self.metric(315) == 1, "Home ready")
        self.resize(self.main, 880, 520)
        self.bind_main(kind + "_bind")
        snapshot = self.call(kind + "_home", "snapshot")["result"]
        actions = [n["automation_id"] for n in snapshot["nodes"] if n["automation_id"].startswith("home.")]
        require(actions == list(HOME), "Help added/reordered permanent Home actions")
        self.evidence["home_actions"] = actions
        require(self.metric(0) == 0 and self.metric(43) == 0, "Help startup caused audio")

    def resize(self, hwnd, width, height):
        client, outer = W.RECT(), W.RECT()
        require(self.ui.get_client(hwnd, C.byref(client)) and self.ui.get_rect(hwnd, C.byref(outer)), "Help resize bounds")
        require(self.ui.set_pos(hwnd, 0, 20, 20, width + outer.right - outer.left - client.right,
                               height + outer.bottom - outer.top - client.bottom, 0x40), "Help resize failed")

    def mouse_help(self, label):
        node = self.call(label + "_node", "node", id="controls.open-help")["result"]
        x, y, width, height = node["bounds"]
        point = W.POINT(int(x + width / 2), int(y + height / 2))
        require(node["process_id"] == self.process.pid and node["enabled"] and not node["offscreen"]
                and screen_to_client(self.main, C.byref(point)), "Help real mouse target")
        position = point.x | (point.y << 16)
        self.ui.message(self.main, 0x200, 0, position)
        self.ui.message(self.main, 0x201, 1, position)
        self.ui.message(self.main, 0x202, 0, position)
        self.evidence["mouse"].append(dict(id="controls.open-help", pid=self.process.pid, inside=True,
            api="WM_LBUTTONDOWN/WM_LBUTTONUP", x=point.x, y=point.y))

    def locate_help(self, label):
        self.wait(lambda: len(self.ui.find(self.process, CLASS)) == 1, "Help owned window")
        self.panel = Panel(self, self.ui.find(self.process, CLASS)[0])
        self.wait(lambda: self.panel.metric(5) == 0 and (self.panel.metric(2) == 1 or self.panel.metric(6) == 1), "Help preference read")
        self.call(label + "_bind", "bind-native-settings", hwnd=int(self.panel.hwnd), pid=self.process.pid)

    def wait_search_edit(self, label):
        # Invoke returns after enqueue, not after the UI has replaced the
        # button provider with a new editable ValuePattern provider.
        self.wait(lambda: self.metric(120) == 1 and self.metric(133) == 1,
                  "owned search editor entered")
        deadline = time.monotonic() + 5
        for attempt in range(1, SEARCH_READY_LIMIT + 1):
            self.owned()
            require(time.monotonic() < deadline, "Help search UIA readiness deadline")
            response = self.client.call(f"{label}_ready_{attempt}", "node",
                                        id="controls.find", allow_error=True)
            if response.get("ok") is True:
                if search_edit_ready(response.get("result"), self.process.pid):
                    return
            else:
                require(response.get("error") == STALE_READ,
                        "Unexpected Help search readiness error")
            time.sleep(.05)
        raise ValueError("Help search did not publish an owned writable ValuePattern")

    def wait_clear_confirmation(self):
        deadline = time.monotonic() + 5
        for attempt in range(1, SEARCH_READY_LIMIT + 1):
            self.owned()
            require(time.monotonic() < deadline, "Help clear confirmation readiness deadline")
            response = self.client.call(f"clear_ready_{attempt}", "snapshot", allow_error=True)
            if response.get("ok") is True:
                nodes = tree(response["result"], self.process.pid)
                try:
                    clear_confirmation(nodes, 3, 73)
                    return
                except ValueError:
                    pass
            else:
                require(response.get("error") == STALE_READ, "Unexpected Help confirmation readiness error")
            time.sleep(.05)
        raise ValueError("Help did not publish the exact clear confirmation")

    def open_help(self, label, search=False, existing=False, control="home.controls"):
        self.bind_main(label + "_main")
        if not existing: self.call(label + "_controls", "invoke", id=control)
        self.wait(lambda: self.metric(120) == 1, "owned controls page entered")
        if search:
            self.call(label + "_find", "invoke", id="controls.find")
            self.wait_search_edit(label)
            self.call(label + "_query", "set-value", id="controls.find", text="первые шаги")
            self.wait(lambda: self.metric(135) == 1 and self.metric(137) == 10, "Help unique search destination")
            self.call(label + "_open", "invoke", id="controls.open-help")
        else: self.mouse_help(label)
        self.locate_help(label)

    def action(self, label, ident):
        self.call(label, "invoke", id=str(ident))

    def observe(self, step, capture=False):
        self.stage = step
        expected = STEPS[len(self.evidence["observations"])]
        self.wait(lambda: self.panel.metric(5) == 0 and self.panel.metric(1) == expected[2]
                  and self.panel.metric(3) == expected[3] and self.panel.metric(6) == expected[4]
                  and self.panel.metric(7) == int(step == "manual"), step)
        size, controls = self.panel.controls()
        snapshot = self.call(step + "_snapshot", "snapshot")["result"]
        value = dict(step=step, pid=self.process.pid, hwnd=int(self.panel.hwnd), **{"class":CLASS},
            owner=int(get_owner(self.panel.hwnd, 4)), owner_enabled=bool(self.ui.enabled(self.main)),
            metrics=[self.panel.metric(i) for i in range(12)], client=size, controls=controls,
            command=len(self.evidence["commands"]), dirty=self.metric(139) == 1)
        panel(value, expected, self.evidence["pids"])
        accessible(snapshot, controls, self.process.pid)
        self.evidence["observations"].append(value)
        require(self.metric(0) == 0 and self.metric(43) == 0, "Help unexpectedly started playback")
        if capture:
            path = self.output / (step + ".png")
            self.panel.capture(path)
            self.evidence["captures"].append(dict(step=step, client=size, image=row(path.name, path.read_bytes())))

    def close_help(self, label):
        hwnd = self.panel.hwnd
        self.action(label, 114)
        self.wait(lambda: not self.ui.is_window(hwnd) and self.ui.enabled(self.main), "Help close/focus return")
        self.evidence["owner_restored"].append(True)
        self.panel = None
        self.bind_main(label + "_owner")

    def first_step(self, name, ident):
        self.stage = "first-step-" + name
        self.open_help("first-step-" + name, control="workspace.controls" if ident == 106 else "home.controls")
        self.call(name + "_help_buttons", "snapshot")
        before, hwnd = len(self.evidence["commands"]), self.panel.hwnd
        self.action(name + "_first_step", ident)
        invoke = len(self.evidence["commands"])
        self.wait(lambda: not self.ui.is_window(hwnd) and self.ui.enabled(self.main), "first-step owner return")
        self.panel = None
        self.bind_main(name + "_destination")
        if ident == 106:
            self.wait(lambda: all(self.ui.message(self.main, 0x8153, key) == value for key, value in
                ((100, 1), (101, 1), (129, 0), (140, 0))), "first performance ordinary settings", 20)
        else:
            self.wait(lambda: self.metric(120) == 0, "first-step command editor closed")
        for attempt in range(16):
            snapshot = self.call(f"{name}_destination_{attempt}", "snapshot")["result"]
            try:
                first_step_screen(tree(snapshot, self.process.pid), name)
                break
            except ValueError:
                if attempt == 15: raise
                time.sleep(.05)
        item = dict(route=name, before=before, invoke=invoke, after=len(self.evidence["commands"]),
            owner_restored=bool(self.ui.enabled(self.main)), help_closed=not bool(self.ui.is_window(hwnd)),
            caption=self.ui.text(self.main), position=self.metric(0), audition=self.metric(43), home=self.metric(315), notes=self.metric(70))
        if ident == 106:
            item["game"] = {str(key): self.ui.message(self.main, 0x8153, key) for key in (100, 101, 106, 129, 140, 141)}
        self.evidence["first_steps"].append(item)

    def first_step_routes(self):
        self.bind_main("first_steps_owner")
        self.call("first_steps_close_controls", "invoke", id="controls.cancel")
        self.wait(lambda: self.metric(120) == 0, "first-step initial controls close")
        self.first_step("listening", 105)
        self.first_step("learning", 107)
        self.call("first_steps_learning_back", "invoke", id="learning.back")
        for attempt in range(16):
            nodes = tree(self.call(f"first_steps_home_return_{attempt}", "snapshot")["result"], self.process.pid)
            if nodes.get("home.open", {}).get("enabled") is True and "learning.assess" not in nodes:
                break
            require(attempt < 15, "first-step Learning did not return to Home")
            time.sleep(.05)
        self.evidence["first_step_home_return"] = len(self.evidence["commands"])
        before = digest(self.first_score.read_bytes())
        result = self.ui.message(self.main, 0x8157, 1)
        require(result == 1, "Help first-step ordinary document drop refused")
        self.wait(lambda: self.metric(315) == 0 and self.metric(70) == 1, "first-step one-note source loaded", 20)
        self.first_step("performance", 106)
        self.evidence["first_step_source"] = dict(before=before, after=digest(self.first_score.read_bytes()),
            message=0x8157, fixture=1, result=result, ordinary_dropfiles=True)

    def chord(self, step, key, confirmed, ctrl=False, shift=False, target=None, posted=False):
        self.owned()
        target = target or self.main
        pid = W.DWORD()
        thread = native.window_pid(target, C.byref(pid))
        require(pid.value == self.process.pid and thread, "Help keyboard target is not owned")
        current = get_thread()
        # GetKeyboardState creates the caller's USER message queue before attach.
        previous = (C.c_ubyte * 256)()
        require(get_keyboard(previous) and not any(previous[k] & 0x80 for k in (16,17,18,91,92)), "Help CI modifier state is not idle")
        event = dict(step=step, key=key, ctrl=ctrl, shift=shift, pid=self.process.pid,
            api="AttachThreadInput/SetKeyboardState/WM_KEYDOWN/WM_KEYUP", restored=False, detached=False, confirmed=False)
        require(attach_input(current, thread, True), "Help cannot attach to owned GUI thread")
        try:
            state = (C.c_ubyte * 256)(*previous)
            state[17], state[16] = (0x80 if ctrl else 0), (0x80 if shift else 0)
            require(set_keyboard(state), "Help cannot set owned modifier state")
            send = self.ui.post if posted else self.ui.message
            send(target, 0x100, key, 1)
            send(target, 0x101, key, 1 | (1 << 30) | (1 << 31))
            self.wait(confirmed, "Help keyboard " + step)
            event["confirmed"] = True
        finally:
            event["restored"] = bool(set_keyboard(previous))
            event["detached"] = bool(attach_input(current, thread, False))
            self.evidence["keyboard"].append(event)
        require(event["restored"] and event["detached"], "Help did not restore owned keyboard state")

    def close_main(self):
        require(self.panel is None, "Help must close before owned Studio")
        pid = self.process.pid
        self.ui.post(self.main, 0x10, 0, 0)
        require(self.process.wait(12) == 0, "Help Studio clean exit failed")
        self.evidence["clean_exits"].append(pid)
        self.process, self.main = None, None

    def run(self):
        try:
            self.launch(self.normal, "default")
            self.open_help("mouse")
            self.evidence["opening_wrote_file"] = self.preference.exists()
            self.observe("default_steps", True)
            for ident, step in ((102,"keys"),(103,"limits"),(104,"documents")):
                self.action(step, ident); self.observe(step)
            self.action("manual_read", 112); self.observe("manual", True)
            self.action("first", 101); self.action("hide", 111); self.observe("hidden")
            self.keep("hidden", self.preference.read_bytes())
            self.close_help("hidden_close")
            self.call("make_dirty", "invoke", id="controls.empty")
            self.wait_clear_confirmation()
            self.call("confirm_make_dirty", "invoke", id="controls.empty.confirm")
            self.wait(lambda:self.metric(139) == 1, "unsaved key draft")
            self.open_help("dirty", existing=True)
            self.action("dirty_keys", 102); self.observe("dirty_draft")
            self.close_help("dirty_close")
            self.evidence["draft_retained"] = self.metric(139) == 1
            self.call("cancel_draft", "invoke", id="controls.cancel")
            self.wait(lambda:self.metric(120) == 0, "cancel draft")
            self.evidence["shortcut_file_created"] = (self.profile / "shortcuts.v1").exists()
            self.chord("home_search", 0x4b, lambda:self.metric(120) == 1 and self.metric(133) == 1, ctrl=True)
            self.wait_search_edit("home_search")
            self.call("help_query", "set-value", id="controls.find", text="первые шаги")
            self.wait(lambda: self.metric(135) == 1 and self.metric(137) == 10,
                      "Help unique keyboard search destination")
            self.call("help_result", "invoke", id="controls.open-help")
            self.locate_help("diagnostics_help")
            before = sorted(str(p.relative_to(self.profile)) for p in self.profile.rglob("*") if p.is_file())
            self.action("open_diagnostics", 113)
            self.wait(lambda:len(self.ui.find(self.process,"Pianino.Neon.Diagnostics")) == 1, "Help diagnostics transition")
            diagnostic = self.ui.find(self.process,"Pianino.Neon.Diagnostics")[0]
            self.call("diagnostics_bind", "bind-native-settings", hwnd=int(diagnostic), pid=self.process.pid)
            self.call("diagnostics_close", "invoke", id="114")
            self.wait(lambda:not self.ui.is_window(diagnostic) and self.ui.enabled(self.main), "diagnostics close")
            after = sorted(str(p.relative_to(self.profile)) for p in self.profile.rglob("*") if p.is_file())
            self.evidence["diagnostics_route"] = dict(opened=True, same_process=True, owner_restored=True, file_created=before != after)
            self.panel = None
            self.first_step_routes()
            self.close_main()

            self.launch(self.normal, "hidden_restart")
            self.open_help("hidden_search", search=True); self.observe("hidden_restart")
            sentinel = self.preference.with_name(self.preference.name + ".writing")
            sentinel.write_bytes(b"owned competing writer")
            before = self.preference.read_bytes()
            self.action("restore_busy", 111); self.observe("busy_refused")
            self.evidence["busy_retained"] = self.preference.read_bytes() == before and sentinel.read_bytes() == b"owned competing writer"
            sentinel.unlink()
            self.action("restore", 111); self.observe("restored")
            self.keep("restored", self.preference.read_bytes())
            self.close_help("restored_close"); self.close_main()

            self.launch(self.normal, "restored_restart")
            self.open_help("restored_mouse")
            self.resize(self.panel.hwnd, 540, 440)
            self.observe("restored_restart", True)
            saved = self.readme.with_name("README_RU.help-proof-saved")
            require(not saved.exists(), "Help private README staging collision")
            self.readme.rename(saved)
            try:
                self.action("missing_manual", 112); self.observe("manual_missing")
            finally: saved.rename(self.readme)
            self.evidence["manual_restored"] = self.readme.read_bytes() == delivered_readme()
            self.close_help("missing_close"); self.close_main()

            custom = self.work / "custom"; profile = custom / "PianinoStudio/NeonPreview"; profile.mkdir(parents=True)
            (profile / "shortcuts.v1").write_bytes(custom_bindings())
            (profile / "appearance-settings.v1").write_bytes(b"PNAPPR1\0\x7d")
            self.keep("custom_keys", custom_bindings())
            self.launch(custom, "custom")
            self.chord("conflict_kept", 0x4b, lambda:self.ui.message(self.main,0x8162,6) == 1 and self.metric(120) == 0, ctrl=True)
            notice = self.ui.message(self.main, 0x8162, 2)
            self.ui.post(notice, 0x10, 0, 0)
            self.wait(lambda:self.ui.message(self.main,0x8162,6) == 0, "notification command closes normally")
            self.open_help("custom_mouse")
            self.resize(self.panel.hwnd, 540, 440)
            self.observe("custom_steps", True)
            self.action("custom_keys",102); self.observe("custom_keys")
            self.call("focus_first", "focus", id="101")
            self.chord("help_tab",9,lambda:int(get_focus() or 0) == int(self.panel.control(102)),target=self.panel.control(101),posted=True)
            self.chord("help_shift_tab",9,lambda:int(get_focus() or 0) == int(self.panel.control(101)),shift=True,target=self.panel.control(102),posted=True)
            self.chord("help_enter",13,lambda:self.panel.metric(1) == 0,target=self.panel.control(101),posted=True)
            self.call("focus_keys", "focus", id="102")
            self.chord("help_space",32,lambda:self.panel.metric(1) == 1,target=self.panel.control(102),posted=True)
            hwnd = self.panel.hwnd
            self.chord("help_escape",27,lambda:not self.ui.is_window(hwnd),target=self.panel.control(102),posted=True)
            self.evidence["owner_restored"].append(bool(self.ui.enabled(self.main)))
            self.panel = None
            self.evidence["custom_keys_retained"] = (profile / "shortcuts.v1").read_bytes() == custom_bindings()
            self.close_main()

            damaged = self.work / "damaged"; profile = damaged / "PianinoStudio/NeonPreview"; profile.mkdir(parents=True)
            corrupt = b"PNHELP9\0\x01"; (profile / "help-settings.v1").write_bytes(corrupt)
            self.keep("corrupt", corrupt)
            self.launch(damaged, "damaged"); self.open_help("corrupt_mouse")
            self.observe("corrupt_refused", True)
            self.evidence["corrupt_retained"] = self.preference.read_bytes() == corrupt
            self.close_help("corrupt_close"); self.close_main()
            self.evidence["protected_after"] = self.protected()
            self.client.finish()
            self.evidence["passed"] = True
            self.save()
            verify(self.output, self.exe, self.bank, self.evidence["commit"])
            print("HELP_NATIVE_PASS five real processes; first-step destinations, mouse, keyboard, applied keys, hints, documents and diagnostics")
        except BaseException as error:
            self.evidence["passed"] = False
            self.evidence["failure"] = dict(stage=self.stage, error=str(error))
            raise
        finally:
            if self.process and self.process.poll() is None:
                try:
                    if self.panel and self.ui.is_window(self.panel.hwnd): self.ui.post(self.panel.hwnd,0x10,0,0)
                    self.ui.post(self.main,0x10,0,0); self.process.wait(4)
                except BaseException:
                    self.process.kill(); self.process.wait(4)
                    self.evidence["cleanup_errors"].append("owned Studio required termination")
            if not self.client.log.closed: self.client.cleanup()
            self.save()

    def save(self):
        (self.output / "check.json").write_text(json.dumps(self.evidence,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe",type=Path); parser.add_argument("bank",type=Path)
    parser.add_argument("output",type=Path); parser.add_argument("commit")
    args = parser.parse_args()
    Proof(args.exe,args.bank,args.output,args.commit).run()
