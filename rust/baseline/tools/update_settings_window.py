#!/usr/bin/env python3
"""Owned native update preferences through settings search and real controls.

Usage: update_settings_window.py EXE BANK OUTPUTDIR COMMIT [--standalone]
Four isolated Studio processes exercise local preferences only. The actual
unconfigured channel cannot check, download, install or launch a manager.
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
import tempfile
import threading
import time

from accessibility_receipt import parse_json, require, tree
from accessibility_window import Client
from appearance_receipt import origin
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof
from draft_transfer_inputs import inventory as font_inventory
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
import recognition_window as native
from update_settings_receipt import (
    APPLY, CANCEL, CHECK, CI, CLASS, CONTROL_IDS, FILES, FLAGS, FRAMES, MAIN_KEYS,
    MODE, MODES, ROOT, SCHEMA, SIZE, STAGE_MAP, SUBDIR, UNKNOWN, digest, metrics,
    logfont_face, negative_controls, panel_contract, search_edit_ready, settings, sources, verify,
)

get_window = native.api("GetWindow", W.HWND, W.HWND, W.UINT)
control_id = native.api("GetDlgCtrlID", C.c_int, W.HWND)
draw_text = native.api("DrawTextW", C.c_int, W.HDC, W.LPCWSTR, C.c_int,
                       C.POINTER(W.RECT), W.UINT)


class Panel(native.Window):
    def __init__(self, proof, hwnd):
        self.proof, self.process, self.hwnd = proof, proof.process, hwnd
        self.layout_dpi, self.clicks = None, 0

    def geometry(self):
        self.proof.owned()
        ui, pid, client = self.proof.ui, W.DWORD(), W.RECT()
        require(ui.is_window(self.hwnd) and ui.pid(self.hwnd, C.byref(pid))
                and pid.value == self.process.pid and ui.visible(self.hwnd)
                and int(get_window(self.hwnd, 4) or 0) == int(self.proof.hwnd),
                "update panel is not an owned visible window")
        require(ui.get_client(self.hwnd, C.byref(client))
                and (client.right, client.bottom) == SIZE and ui.get_dpi(self.hwnd) == 96,
                "update actual client/DPI differs")
        return dict(client=list(SIZE), dpi=96)

    def control(self, ident):
        self.geometry()
        hwnd, pid = self.proof.ui.child(self.hwnd, ident), W.DWORD()
        require(hwnd and self.proof.ui.pid(hwnd, C.byref(pid))
                and pid.value == self.process.pid and control_id(hwnd) == ident,
                "update child ownership/identity differs: " + str(ident))
        return hwnd

    def metric(self, key):
        self.geometry()
        return self.proof.ui.message(self.hwnd, CI, key)

    def items(self):
        hwnd = self.control(MODE)
        require(self.message(hwnd, 0x146) == 3, "update combo item count")  # CB_GETCOUNT
        result = []
        for index in range(3):
            length = self.message(hwnd, 0x149, index)  # CB_GETLBTEXTLEN
            require(0 <= length <= 128, "update combo text bound")
            text = C.create_unicode_buffer(length + 1)
            require(self.message(hwnd, 0x148, index, C.addressof(text)) == length,
                    "update combo text readback")
            result.append(text.value)
        return result

    def read(self):
        ui, geometry, point = self.proof.ui, self.geometry(), W.POINT()
        require(native.client_to_screen(self.hwnd, C.byref(point)), "update client origin missing")
        children, hwnd = [], get_window(self.hwnd, 5)  # immediate children, not combo popup descendants
        while hwnd:
            require(len(children) < 32, "update native child inventory bound")
            children.append(control_id(hwnd))
            hwnd = get_window(hwnd, 2)
        require(sorted(children) == sorted(CONTROL_IDS), "update actual native child inventory")
        controls = {}
        for ident in CONTROL_IDS:
            hwnd, box, klass = self.control(ident), W.RECT(), C.create_unicode_buffer(128)
            require(ui.get_rect(hwnd, C.byref(box)) and ui.class_name(hwnd, klass, len(klass)),
                    "update native control disappeared")
            rect = [box.left - point.x, box.top - point.y, box.right - point.x, box.bottom - point.y]
            label = ui.text(hwnd)
            font = self.message(hwnd, 0x31)  # WM_GETFONT; read the real foreign HFONT
            logfont = C.create_string_buffer(92)
            require(font and native.get_object(font, 92, logfont) == 92,
                    "update native control font missing")
            local_font = native.create_font(logfont)
            require(local_font, "update exact read-back font recreation failed")
            dc = native.create_dc(None)
            if not dc:
                native.delete_object(local_font)
                raise ValueError("update measurement DC failed")
            old = native.select_object(dc, local_font)
            try:
                require(old, "update measurement font selection failed")
                if not label:
                    measured = [0, 0]
                elif ident == MODE or 1002 <= ident <= 1007:
                    size = W.SIZE()
                    require(native.text_extent(dc, label, len(label), C.byref(size)),
                            "update button/choice text measurement failed")
                    measured = [size.cx, size.cy]
                else:
                    size = W.RECT(0, 0, rect[2] - rect[0], 0)
                    require(draw_text(dc, label, len(label), C.byref(size), 0xC10),
                            "update wrapped text measurement failed")
                    measured = [size.right, size.bottom]
            finally:
                if old:
                    native.select_object(dc, old)
                native.delete_dc(dc)
                native.delete_object(local_font)
            controls[str(ident)] = dict(hwnd=int(hwnd), pid=self.process.pid, **{"class": klass.value},
                visible=bool(ui.visible(hwnd)), enabled=bool(ui.enabled(hwnd)), text=label,
                rect=rect, measured=measured, font=dict(height=struct.unpack_from("<i", logfont.raw)[0],
                face=logfont_face(logfont.raw)))
        klass = C.create_unicode_buffer(128)
        require(ui.class_name(self.hwnd, klass, len(klass)), "update panel class missing")
        return dict(hwnd=int(self.hwnd), pid=self.process.pid,
            owner_hwnd=int(get_window(self.hwnd, 4) or 0), **{"class": klass.value},
            caption=ui.text(self.hwnd), visible=bool(ui.visible(self.hwnd)), **geometry,
            values={str(k): self.metric(k) for k in range(1, 13)}, controls=controls,
            child_inventory=sorted(children), combo_items=self.items(),
            combo_selection=self.message(self.control(MODE), 0x147))


class Proof(NativeProof):
    def __init__(self, exe, bank, output, commit, *, standalone=False):
        self.exe, self.bank = (Path(p).resolve(strict=True) for p in (exe, bank))
        parent = Path(output).resolve(strict=True)
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "update exact source commit required")
        self.output = parent / SUBDIR
        self.output.mkdir()
        self.ui, self.process, self.hwnd, self.client, self.panel = Win32(), None, None, None, None
        self.handles = []  # keep exited process objects alive until all restarts finish; no PID reuse
        self.waiting_for, self.expected, self.started = "initialization", {}, time.monotonic()
        self.evidence = dict(schema=SCHEMA, commit=commit, passed=False, cleanup_errors=[],
            exe_sha256=digest(self.exe.read_bytes()), bank_sha256=digest(self.bank.read_bytes()),
            clean_exits=0, processes=[], process_exits=[], commands=[], native_actions=[],
            observations=[], captures=[], source_files=[], files=[], openings=[], closings=[], external_writes=[],
            main_window_bound=not standalone, origin="focused-inputs" if standalone else "main-window",
            **dict.fromkeys(FLAGS, False))
        if standalone:
            raw = (parent.parent / "inputs.json").read_bytes()
            inputs = parse_json(raw)
            self.evidence["worker_sha256"] = digest(self.exe.with_name("pianino-profile.exe").read_bytes())
            require(font_inventory(self.exe.parent / "fonts") == inputs.get("fonts")
                    and digest((self.exe.parent / "WebView2Loader.dll").read_bytes()) == inputs.get("loader_sha256"),
                    "update focused assets differ")
            name, key = "focused-inputs.json", "focused_inputs"
        else:
            raw = (parent / "window-check.json").read_bytes()
            name, key = "parent-window-check.json", "parent_proof"
        path = self.output / name
        path.write_bytes(raw)
        self.evidence[key] = self.file_row(path)
        origin(self.output, self.evidence, self.exe, self.bank, commit)
        names = sources()
        stream = subprocess.check_output(["git", "cat-file", "--batch"],
            input="".join(f"{commit}:{name}\n" for name in names).encode(), cwd=ROOT)
        cursor = 0
        for name in names:
            end = stream.index(b"\n", cursor)
            header = stream[cursor:end].split()
            require(len(header) == 3 and header[1] == b"blob", "uncommitted update source: " + name)
            size = int(header[2])
            cursor = end + 1
            raw = stream[cursor:cursor + size]
            cursor += size + 1
            require(raw == (ROOT / name).read_bytes(), "uncommitted update source: " + name)
            self.evidence["source_files"].append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
        require(cursor == len(stream), "update source stream bound")

    @staticmethod
    def file_row(path):
        raw = path.read_bytes()
        return dict(file=path.name, bytes=len(raw), sha256=digest(raw))

    def owned(self):
        require(self.process is not None and self.process.poll() is None and self.hwnd,
                "update Studio process exited")
        pid, klass = W.DWORD(), C.create_unicode_buffer(128)
        require(self.ui.is_window(self.hwnd) and self.ui.pid(self.hwnd, C.byref(pid))
                and pid.value == self.process.pid and self.ui.class_name(self.hwnd, klass, len(klass))
                and klass.value == MAIN_CLASS and self.ui.process_id(self.handles[-1]) == self.process.pid,
                "update Studio process/window ownership changed")
        require(time.monotonic() - self.started < 180, "update proof exceeded bounded duration")

    def read_profile(self):
        if not self.profile.exists():
            return dict(exists=False, bytes=0, sha256=None, hex=None)
        require(self.profile.is_file() and not self.profile.is_symlink() and self.profile.stat().st_size <= 64,
                "update preference became an unexpected file")
        raw = self.profile.read_bytes()
        return dict(exists=True, bytes=len(raw), sha256=digest(raw), hex=raw.hex())

    def writing_exists(self):
        return self.profile.with_name(self.profile.name + ".writing").exists()

    def retain(self, name):
        require(name in FILES and self.profile.is_file() and self.profile.stat().st_size <= 64,
                "update preference retention bound")
        path = self.output / name
        with path.open("xb") as file:
            file.write(self.profile.read_bytes())
        self.evidence["files"].append(self.file_row(path))

    def call(self, label, op, **args):
        self.owned()
        self.waiting_for = label
        return self.client.call(label, op, **args)

    def launch(self, label):
        require(self.process is None, "update previous process not closed")
        self.label = label
        local = self.work / "LocalAppData"
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(local), APPDATA=str(self.work / "Roaming"),
            PIANINO_UPDATES_PROFILE=str(self.profile), PIANINO_LIBRARY_DIR=str(self.work / "Music"),
            PIANINO_RECOVERY_DIR=str(self.work / "Versions"), PIANINO_OFFLINE_METADATA="1",
            PIANINO_DIRECT_CLIENT_FRAME=str(self.work / "direct.bgra"),
            PIANINO_CLIENT_FRAME=str(self.work / "submitted.bgra"))
        argv = [str(self.exe), "--ci", "--extended-keys", str(self.bank)]
        self.process = subprocess.Popen(argv, cwd=self.exe.parent, env=env,
                                        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        handle = self.ui.open_process(0x00101000, False, self.process.pid)
        require(handle, "update cannot retain the launched process")
        self.handles.append(handle)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "update empty Studio window", 25)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "update ambiguous Studio window")
        self.hwnd = windows[0]
        self.wait(lambda: self.metric(315) == 1 and self.metric(0) == 0 and self.metric(43) == 0,
                  "update empty Home startup", 15)
        self.resize()
        self.ui.foreground(self.hwnd)
        self.owned()
        image, count = C.create_unicode_buffer(32768), W.DWORD(32768)
        require(self.ui.process_image(handle, 0, image, C.byref(count))
                and Path(image.value).resolve(strict=True) == self.exe, "update launched image path differs")
        self.evidence["processes"].append(dict(label=label, pid=self.process.pid, hwnd=int(self.hwnd), ci=True,
            window_pid=self.process.pid, process_handle_pid=int(self.ui.process_id(handle)), window_class=MAIN_CLASS,
            image_path=image.value, image_sha256=digest(Path(image.value).read_bytes()), argv=argv,
            cwd=str(self.exe.parent), bank_path=str(self.bank), profile_path=str(self.profile), local_app_data=str(local)))
        if self.client is None:
            # Bootstrap compiles the managed probe; keep actual UIA calls at 12s.
            self.client = Client(self.output, self.evidence, startup_timeout=45)
        self.call(label + "_bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.call(label + "_controls", "invoke", id="home.controls")
        self.wait(lambda: self.metric(120) == 1, "update ordinary settings opened")

    def open_panel(self, label):
        require(self.panel is None and not self.ui.find(self.process, CLASS), "update page already open")
        self.call(label + "_find", "invoke", id="controls.find")
        # Invoke posts the owner action. Opening Find changes its provider
        # from Button/Invoke to Edit/Value, retiring the former generation.
        # Observe the new editable element before the one SetValue call;
        # never retry a mutation which may already have reached the owner.
        for attempt in range(SNAPSHOT_ATTEMPTS):
            response = self.call(f"{label}_find_snapshot_{attempt}", "snapshot", allow_error=True)
            if snapshot_reply(response) and search_edit_ready(tree(response["result"], self.process.pid)):
                break
            time.sleep(.025)
        else:
            raise ValueError("update settings search did not expose its editable provider")
        editable = len(self.evidence["commands"])
        self.call(label + "_query", "set-value", id="controls.find", text="обновления")
        set_value = len(self.evidence["commands"])
        expected = {132: 0, 133: 1, 135: 1, 136: 1, 137: 7, 139: 0}
        self.wait(lambda: all(self.metric(k) == v for k, v in expected.items()), "update unique search result")
        for attempt in range(SNAPSHOT_ATTEMPTS):
            response = self.call(f"{label}_search_snapshot_{attempt}", "snapshot", allow_error=True)
            if snapshot_reply(response):
                nodes = tree(response["result"], self.process.pid)
                item = nodes.get("controls.open-updates", {})
                if (nodes.get("controls.find", {}).get("value") == "обновления"
                        and item.get("name") == "Обновления" and item.get("enabled")
                        and not item.get("offscreen")):
                    break
            time.sleep(.025)
        else:
            raise ValueError("update real settings-search result did not settle")
        query = len(self.evidence["commands"])
        values = {str(k): self.metric(k) for k in expected}
        self.call(label + "_open", "invoke", id="controls.open-updates")
        invoked = len(self.evidence["commands"])
        self.wait(lambda: bool(self.ui.find(self.process, CLASS)), "update native page opened")
        windows = self.ui.find(self.process, CLASS)
        require(len(windows) == 1, "update ambiguous native page")
        self.panel = Panel(self, windows[0])
        self.opening = dict(label=label, process=self.label, panel_hwnd=int(windows[0]),
                            editable_command=editable, set_value_command=set_value,
                            query_command=query, invoke_command=invoked, search_values=values)
        self.evidence["openings"].append(self.opening)
        self.panel.geometry()

    def observe(self, step):
        stage = STAGE_MAP[step]
        expected = metrics(stage)
        self.wait(lambda: all(self.panel.metric(int(k)) == v for k, v in expected.items()),
                  step, expected=expected)
        panel = self.panel.read()
        row = dict(step=step, opening=self.opening["label"], process=self.label,
            native_actions=len(self.evidence["native_actions"]), disk=self.read_profile(),
            writing_exists=self.writing_exists(), main_values={str(k): self.metric(k) for k in MAIN_KEYS}, panel=panel)
        self.evidence["observations"].append(row)
        panel_contract(panel, stage, self.opening, self.evidence["processes"][-1])
        require(row["main_values"] == {"0": 0, "43": 0, "120": 1, "133": 0, "139": 0, "315": 1},
                "update page changed the inactive Home document")
        return row

    def action(self, label, ident, target=None, *, disabled=False):
        panel, ui = self.panel, self.ui
        panel.geometry()
        hwnd = panel.control(ident)
        enabled = bool(ui.enabled(hwnd))
        require(enabled is not disabled, "update action availability differs")
        action = dict(ordinal=len(self.evidence["native_actions"]) + 1, label=label,
            opening=self.opening["label"], pid=self.process.pid, panel_hwnd=int(panel.hwnd),
            control_id=ident, control_hwnd=int(hwnd), physical=False, enabled=enabled)
        if target is not None:
            before = ui.message(hwnd, 0x147)
            require(ident == MODE and type(target) is int and abs(before - target) == 1,
                    "update keyboard choice is not one native arrow")
            key = 0x28 if target > before else 0x26
            action.update(message="WM_KEYDOWN/WM_KEYUP", key=key, before=before)
            self.evidence["native_actions"].append(action)
            # The real ComboBox procedure emits CBN_SELCHANGE itself.
            ui.message(hwnd, 0x100, key, 1)
            ui.message(hwnd, 0x101, key, 1 | (1 << 30) | (1 << 31))
            action.update(after=ui.message(hwnd, 0x147), draft_after=panel.metric(3))
            require(action["after"] == target and action["draft_after"] == target,
                    "update combo keyboard path did not change the draft")
        else:
            action["message"] = "BM_CLICK"
            self.evidence["native_actions"].append(action)
            ui.message(hwnd, 0x00F5)  # the actual owned button, including one disabled negative control

    def shot(self, name):
        require(name in FRAMES and self.evidence["observations"][-1]["step"] == FRAMES[name],
                "update capture step differs")
        self.ui.foreground(self.panel.hwnd)
        self.wait(lambda: self.ui.get_foreground() == self.panel.hwnd, "update foreground capture", 3)
        before = self.panel.read()
        require(before == self.evidence["observations"][-1]["panel"], "update page changed before capture")
        watchdog = threading.Timer(8, lambda: self.process.kill() if self.process.poll() is None else None)
        watchdog.daemon = True
        watchdog.start()
        try:
            capture = self.panel.capture(self.output / name)
        finally:
            watchdog.cancel()
        same = self.panel.read() == before
        foreground = self.ui.get_foreground() == self.panel.hwnd
        require(same and foreground, "update page ownership/state changed during capture")
        capture.update(bytes=(self.output / name).stat().st_size, step=FRAMES[name], pid=self.process.pid,
            hwnd=int(self.panel.hwnd), capture="PrintWindow/owned native update settings dialog",
            foreground=foreground, same_owner_capture=same)
        self.evidence["captures"].append(capture)

    def close_panel(self, label):
        hwnd = int(self.panel.hwnd)
        self.action(label, CANCEL)
        self.wait(lambda: not self.ui.is_window(hwnd) and not self.ui.find(self.process, CLASS), "update Cancel closed page")
        self.evidence["closings"].append(dict(opening=self.opening["label"], panel_hwnd=hwnd, closed=True,
            disk=self.read_profile(), writing_exists=self.writing_exists()))
        self.panel = None

    def close(self):
        self.owned()
        require(self.panel is None, "update panel must close through its own Cancel")
        row = dict(label=self.label, pid=self.process.pid, hwnd=int(self.hwnd))
        require(self.ui.post(self.hwnd, 0x10, 0, 0), "update owned Studio close failed")
        row["code"] = self.process.wait(timeout=10)
        require(row["code"] == 0, "update Studio did not exit cleanly")
        self.evidence["process_exits"].append(row)
        self.evidence["clean_exits"] += 1
        self.process, self.hwnd = None, None

    def external_write(self, label, value):
        before = self.read_profile()
        raw = UNKNOWN if value == "unknown" else settings(value)
        self.profile.write_bytes(raw)
        self.evidence["external_writes"].append(dict(label=label,
            after_step=self.evidence["observations"][-1]["step"], before=before, after=self.read_profile()))

    def run(self, work):
        self.work = work.resolve(strict=True)
        self.profile = self.work / "LocalAppData/PianinoStudio/NeonPreview/update-settings.v1"
        self.profile.parent.mkdir(parents=True)
        self.launch("first")
        self.open_panel("initial")
        self.observe("initial_open"); self.shot("updates-initial.png")
        self.action("select_auto", MODE, 0); self.observe("auto_draft")
        self.action("apply_auto", APPLY); self.observe("auto_saved"); self.retain("auto-saved.v1")
        self.action("select_cancelled_notify", MODE, 1); self.observe("cancel_draft")
        self.close_panel("cancel_auto_draft"); self.retain("auto-cancelled.v1"); self.close()

        self.launch("auto_restart"); self.open_panel("auto_restart")
        self.observe("auto_restart"); self.retain("auto-restarted.v1")
        self.action("select_notify", MODE, 1); self.observe("notify_draft")
        self.action("apply_notify", APPLY); self.observe("notify_saved")
        self.shot("updates-notify-saved.png"); self.retain("notify-saved.v1")
        self.close_panel("close_notify"); self.close()

        self.launch("notify_restart"); self.open_panel("notify_restart")
        self.observe("notify_restart"); self.retain("notify-restarted.v1")
        self.action("select_off", MODE, 2); self.observe("off_draft")
        self.action("apply_off", APPLY); self.observe("off_saved"); self.retain("off-saved.v1")
        self.action("manual_off", CHECK); self.observe("off_manual")
        self.shot("updates-off-manual.png"); self.retain("off-checked.v1")
        self.close_panel("close_off"); self.close()

        self.launch("off_restart"); self.open_panel("off_restart")
        self.observe("off_restart"); self.retain("off-restarted.v1")
        self.external_write("competing_writer", 0); self.retain("competing-before.v1")
        self.action("select_stale_notify", MODE, 1); self.observe("conflict_draft")
        self.action("apply_stale", APPLY); self.observe("conflict_refused")
        self.shot("updates-source-conflict.png"); self.retain("competing-after.v1")
        self.close_panel("close_conflict")
        self.external_write("unknown_writer", "unknown"); self.retain("unknown-before.v1")
        self.open_panel("unknown"); self.observe("unknown_open"); self.shot("updates-unknown.png")
        self.action("disabled_unknown_apply", APPLY, disabled=True); self.observe("unknown_apply_refused")
        self.close_panel("close_unknown"); self.close()
        # The final unknown bytes must also survive ordinary Studio shutdown.
        self.retain("unknown-after.v1")
        self.client.finish()
        self.client = None
        self.evidence["passed"] = True

    def failure_state(self):
        result = dict(step=self.waiting_for, expected=self.expected,
                      child_exit=self.process.poll() if self.process else None)
        try:
            if hasattr(self, "profile"):
                result.update(disk=self.read_profile(), writing_exists=self.writing_exists())
            if self.process is not None and self.process.poll() is None and self.hwnd:
                result["main_values"] = {str(k): self.metric(k) for k in MAIN_KEYS}
                if self.panel is not None:
                    result["panel_values"] = {str(k): self.panel.metric(k) for k in range(1, 13)}
        except Exception as error:
            result["readback_error"] = f"{type(error).__name__}: {error}"
        return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "commit"):
        parser.add_argument(name)
    parser.add_argument("--standalone", action="store_true")
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit, standalone=args.standalone)
    with tempfile.TemporaryDirectory(prefix="pianino-update-settings-") as directory:
        try:
            proof.run(Path(directory))
        except BaseException as error:
            proof.evidence["passed"] = False
            proof.evidence["failure"] = f"{type(error).__name__}: {error}"
            proof.evidence["failure_state"] = proof.failure_state()
            raise
        finally:
            if proof.client is not None:
                try:
                    proof.client.cleanup()
                except Exception as error:
                    proof.evidence["cleanup_errors"].append(f"client: {type(error).__name__}: {error}")
            if proof.process is not None and proof.process.poll() is None:
                try:
                    proof.process.kill()
                    proof.process.wait(timeout=10)
                except Exception as error:
                    proof.evidence["cleanup_errors"].append(f"process: {type(error).__name__}: {error}")
            for handle in proof.handles:
                if not proof.ui.close_handle(handle):
                    proof.evidence["cleanup_errors"].append("process handle close failed")
            proof.evidence["duration_ms"] = round((time.monotonic() - proof.started) * 1000)
            (proof.output / "check.json").write_text(
                json.dumps(proof.evidence, ensure_ascii=False, indent=2, allow_nan=False) + "\n", encoding="utf-8")
    result = verify(proof.output, proof.exe, proof.bank, args.commit, require_main_window=not args.standalone)
    result["negative_controls"] = negative_controls(proof.output, proof.exe, proof.bank, args.commit)
    (proof.output / "readback.json").write_text(
        json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False) + "\n", encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False, allow_nan=False))


if __name__ == "__main__":
    main()
