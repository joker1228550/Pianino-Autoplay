"""Drive the actual native setup pages, retained launcher and owned Job recovery.

Two pinned Portable inputs, one synthetic nine-file profile, no physical I/O,
model, user playlist, network update, publisher authority or Release upload.
"""
import argparse
from collections import Counter
import json
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import time

import rust_candidate_trial as native
import rust_setup_receipt as proof


def wizard_type():
    sys.path.insert(0, str(proof.ROOT / "rust/baseline/tools"))
    import recognition_window as win
    C, W = win.C, win.W
    get_style = win.api("GetWindowLongPtrW", win.I, W.HWND, C.c_int)
    resize = win.api("SetWindowPos", W.BOOL, W.HWND, W.HWND, C.c_int, C.c_int, C.c_int, C.c_int, W.UINT)

    class GuiThread(C.Structure):
        _fields_ = [("size", W.DWORD), ("flags", W.DWORD), ("active", W.HWND), ("focus", W.HWND),
                    ("capture", W.HWND), ("menu", W.HWND), ("move", W.HWND), ("caret", W.HWND), ("rect", W.RECT)]

    gui_info = win.api("GetGUIThreadInfo", W.BOOL, W.DWORD, C.POINTER(GuiThread))

    class Wizard(win.Window):
        def __init__(self, executable, environment, root=None):
            proof.require(win.set_dpi(C.c_void_p(-4)), "cannot use physical wizard coordinates")
            self.executable, self.hwnd, self.clicks = executable.resolve(), None, 0
            args = [str(self.executable)] + (["--root", str(root)] if root else [])
            self.process = subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                            stderr=subprocess.DEVNULL, env=environment)
            self.wait(self.locate, "native setup window")

        def locate(self):
            found = []

            @win.ENUM
            def visit(hwnd, _):
                pid, name = W.DWORD(), C.create_unicode_buffer(128)
                win.window_pid(hwnd, C.byref(pid))
                win.class_name(hwnd, name, len(name))
                if pid.value == self.process.pid and win.is_visible(hwnd) and name.value == "PianinoNativeSetup1":
                    found.append(hwnd)
                return True

            win.enum_windows(visit, 0)
            proof.require(len(found) <= 1, "multiple wizard windows for one PID")
            if found:
                self.hwnd = found[0]
                return all(win.child(self.hwnd, i) for i in (101, 102, 103, 202, 203, 204, 205, 206, 207, 208, 209, 302))
            return False

        def wait(self, predicate, description, seconds=20):
            deadline = time.monotonic() + seconds
            while time.monotonic() < deadline:
                proof.require(self.process.poll() is None, "wizard exited: " + description)
                if predicate():
                    return
                time.sleep(.05)
            detail = self.text(302) if self.hwnd else ""
            raise ValueError(description + ": " + detail)

        def click(self, control):
            self.wait(lambda: self.enabled(control), "wizard button enabled " + str(control))
            proof.require(win.post(self.control(control), 0x00F5, 0, 0), "cannot post native button click")
            self.clicks += 1

        def dialog(self, title):
            found = []

            @win.ENUM
            def visit(hwnd, _):
                pid, name, text = W.DWORD(), C.create_unicode_buffer(128), C.create_unicode_buffer(256)
                win.window_pid(hwnd, C.byref(pid))
                win.class_name(hwnd, name, len(name))
                if pid.value == self.process.pid and win.is_visible(hwnd) and name.value == "#32770":
                    self.message(hwnd, 0xD, len(text), C.addressof(text))
                    if text.value == title:
                        found.append(hwnd)
                return True

            win.enum_windows(visit, 0)
            proof.require(len(found) <= 1, "ambiguous confirmation dialog")
            return found[0] if found else None

        def confirm(self, control, title, yes=True, inspect=None):
            self.click(control)
            self.wait(lambda: self.dialog(title) is not None, "explicit confirmation " + title)
            dialog = self.dialog(title)
            handled = bool(inspect(dialog)) if inspect else False
            if not handled:
                button = win.child(dialog, 6 if yes else 7)
                proof.require(button and win.is_enabled(button), "missing native confirmation choice")
                proof.require(win.post(button, 0x00F5, 0, 0), "cannot choose confirmation")
            self.wait(lambda: self.dialog(title) is None, "confirmation returned")

        def key(self, control, key, hwnd=None):
            handle = win.child(hwnd or self.hwnd, control)
            proof.require(handle and win.is_enabled(handle), "queued key target is disabled or absent")
            proof.require(win.post(handle, 0x100, key, 1) and win.post(handle, 0x101, key, 0xc0000001), "cannot queue native dialog key")

        def focused(self, control):
            pid, info = W.DWORD(), GuiThread()
            info.size = C.sizeof(info)
            thread = win.window_pid(self.hwnd, C.byref(pid))
            proof.require(pid.value == self.process.pid and gui_info(thread, C.byref(info)), "native focus owner differs")
            return info.focus == self.control(control)

        def resize_client(self, width, height):
            outer, client = W.RECT(), W.RECT()
            proof.require(win.get_rect(self.hwnd, C.byref(outer)) and win.get_client(self.hwnd, C.byref(client)), "wizard resize bounds missing")
            proof.require(resize(self.hwnd, None, 0, 0, width + outer.right - outer.left - client.right,
                                 height + outer.bottom - outer.top - client.bottom, 0x16), "wizard resize failed")
            def exact_size():
                proof.require(win.get_client(self.hwnd, C.byref(client)), "resized client missing")
                return [client.right, client.bottom] == [width, height]
            self.wait(exact_size, "exact resized native client")

        def geometry(self, hwnd=None, dialog=False):
            hwnd = hwnd or self.hwnd
            pid, origin, client, name = W.DWORD(), W.POINT(), W.RECT(), C.create_unicode_buffer(128)
            thread = win.window_pid(hwnd, C.byref(pid))
            proof.require(pid.value == self.process.pid and self.process.poll() is None, "geometry owner differs")
            proof.require(win.client_to_screen(hwnd, C.byref(origin)) and win.get_client(hwnd, C.byref(client)), "native geometry absent")
            win.class_name(hwnd, name, len(name))
            proof.exact(name.value, "#32770" if dialog else "PianinoNativeSetup1", "actual setup class")
            info = GuiThread(); info.size = C.sizeof(info)
            proof.require(gui_info(thread, C.byref(info)), "native dialog focus absent")
            rows = []
            for identity in ((6, 7) if dialog else proof.SETUP_CONTROL_IDS):
                child = win.child(hwnd, identity)
                proof.require(child, "missing native setup control")
                owned, rect, kind = W.DWORD(), W.RECT(), C.create_unicode_buffer(128)
                win.window_pid(child, C.byref(owned)); win.class_name(child, kind, len(kind))
                proof.require(owned.value == self.process.pid and win.get_rect(child, C.byref(rect)), "native child bounds/owner differ")
                style = get_style(child, -16)
                rows.append(dict(id=str(identity), hwnd=child, pid=owned.value, **{"class": kind.value},
                                 bounds=[rect.left-origin.x, rect.top-origin.y, rect.right-rect.left, rect.bottom-rect.top],
                                 enabled=bool(win.is_enabled(child)), focused=info.focus == child, style=style,
                                 button_state=self.message(child, 0xf2) if kind.value.lower() == "button" else None))
            result = dict(hwnd=hwnd, pid=pid.value, **{"class": name.value}, client=[client.right, client.bottom],
                          origin=[origin.x, origin.y], dpi=win.get_dpi(hwnd), controls=rows,
                          default_id=self.message(hwnd, 0x400) & 0xffff,
                          monitor_dpi_changed=False, os_high_contrast_changed=False)
            proof.setup_geometry(result, dialog)
            return result

        def plan(self, source=None):
            self.wait(lambda: self.enabled(202), "wizard is idle")
            if source is not None:
                self.set(101, source)
            self.click(202)
            self.wait(lambda: self.enabled(203) or "План не разрешён" in self.text(302), "reviewed plan", 35)
            proof.require(self.enabled(203), "plan was refused: " + self.text(302))

        def finish(self):
            self.wait(lambda: "Действие завершено" in self.text(302) or "Действие не завершено" in self.text(302), "wizard action completion", 35)
            proof.require("Действие завершено" in self.text(302), self.text(302))

        def close(self):
            proof.require(self.enabled(208), "cannot close wizard while its action is active")
            self.click(208)
            proof.require(self.process.wait(timeout=5) == 0, "wizard did not close cleanly")

        def capture(self, path, hwnd=None, dialog=False):
            hwnd = hwnd or self.hwnd
            pid = W.DWORD()
            win.window_pid(hwnd, C.byref(pid))
            proof.require(pid.value == self.process.pid and self.process.poll() is None, "capture owner differs")
            rect = W.RECT()
            proof.require(win.get_client(hwnd, C.byref(rect)) and win.get_dpi(hwnd) == 96 and not win.high_contrast(), "wizard DPI/Neon environment differs")
            width, height = rect.right, rect.bottom
            proof.require((200 if dialog else 640) <= width <= 1920 and (100 if dialog else 400) <= height <= 1080, "wizard does not fit capture")
            dc, bits = win.create_dc(None), C.c_void_p()
            proof.require(dc, "cannot allocate wizard capture DC")
            header = C.create_string_buffer(struct.pack("<IiiHHIIiiII", 40, width, -height, 1, 32, 0, width*height*4, 0, 0, 0, 0))
            bitmap = old = None
            try:
                bitmap = win.create_dib(dc, header, 0, C.byref(bits), None, 0)
                proof.require(bitmap and bits.value, "cannot allocate wizard DIB")
                old = win.select_object(dc, bitmap)
                proof.require(old and win.print_window(hwnd, dc, 3), "actual wizard PrintWindow failed")
                raw = C.string_at(bits, width*height*4)
                rgb = bytearray(width*height*3)
                rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
                data = win.png_bytes(width, height, rgb)
                # Retain the actual frame even if a new geometry/pixel gate
                # fails, so the uploaded failure can be diagnosed honestly.
                native.write_new(path, data)
                geometry = self.geometry(hwnd, dialog)
                pixels = proof.native_png(data, width, height, dialog=dialog)
                proof.neon_controls(rgb, width, height, geometry)
                return dict(file=path.name, bytes=len(data), sha256=proof.digest(data),
                            pid=self.process.pid, capture="PrintWindow-owned-client", geometry=geometry, **pixels)
            finally:
                if old: win.select_object(dc, old)
                if bitmap: win.delete_object(bitmap)
                win.delete_dc(dc)

    return Wizard


class SetupProof(native.NativeProof):
    def __init__(self, args):
        proof.require(sys.platform == "win32", "native setup proof needs actual Windows")
        self.args, self.output = args, args.output.resolve()
        self.work = self.output.with_name(self.output.name + "-work")
        proof.require(not self.output.exists() and not self.work.exists(), "proof directories must be new")
        self.output.mkdir(parents=True)
        self.work.mkdir()
        self.pin_document, self.packages = proof.inputs(args.pins, {"A": args.a_zip, "B": args.b_zip})
        self.pins = self.pin_document["slots"]
        self.signatures = proof.signatures(args.signatures, self.pin_document, self.packages, args.commit)
        shutil.copytree(args.signatures, self.output / "signatures")
        self.record = dict(proof.CLAIMS, passed=False, setup_commit=args.commit,
                           application_commits={s: self.pins[s]["commit"] for s in "AB"},
                           inputs={}, helpers={}, test_logs={}, observations=[], captures=[], wizard_captures=[],
                           states=[], trials=[], clean_exits=[], profile_inventories=[], ui=[], roots={}, source_manifest=[])
        self.record["pins"] = self.file("setup-inputs.json", args.pins.read_bytes())
        self.sources = {}
        for slot in "AB":
            row = self.file("inputs/portable-" + slot + ".zip", self.packages[slot].raw)
            self.record["inputs"][slot] = row
            self.sources[slot] = self.output / row["file"]
            envelope = next(r for r in self.signatures["envelopes"] if r["name"] == slot)
            for suffix, raw in ((".key", (args.signatures / "setup-public.bin").read_bytes()),
                                (".pnup4", proof.common.load_file(args.signatures, envelope["manifest"])),
                                (".sig", proof.common.load_file(args.signatures, envelope["signature"]))):
                native.write_new(Path(str(self.sources[slot]) + suffix), raw)
        self.profile = self.work / "Selected-Profile"
        for name, raw in proof.fixture_files().items():
            native.write_new(self.profile / name, raw)
        self.initial_profile = self.expected_profile = native.inventory(self.profile)
        self.Owned, self.View, self.sharing_denial = native.windows_api()
        self.Wizard = wizard_type()
        self.roots = {name: self.work / ("Studio-" + name) for name in ("main", "interrupted")}
        self.active_wizards, self.owned = [], []
        for key in ("ordinary", "internal"):
            self.record["helpers"][key] = self.file("helpers/setup-" + key + ".exe", getattr(args, key).read_bytes())
        self.record["compiler"] = self.file("helpers/rustc.txt", (args.helpers / "rustc.txt").read_bytes())
        self.record["compile"] = self.file("helpers/compile.json", (args.helpers / "compile.json").read_bytes())
        for name in ("current", "model", "ui", "archive", "job", "publication", "paths"):
            self.record["test_logs"][name] = self.file("helpers/" + name + ".log", (args.helpers / (name + ".log")).read_bytes())
        for name in proof.SOURCE_FILES:
            raw = (proof.ROOT / name).read_bytes()
            frozen = subprocess.check_output(["git", "show", args.commit + ":" + name], cwd=proof.ROOT)
            proof.exact(raw, frozen, "source modified after checkout: " + name)
            self.record["source_manifest"].append(dict(path=name, **self.file("source/" + name, raw)))
        self.save_profile("initial")
        from rust_setup_uia import Client
        self.record["accessibility"] = dict(commands=[], keyboard=[])
        self.record["appearance"] = []
        self.uia = Client(self.output, self.record["accessibility"])

    def wizard(self, root, ordinary=False, automatic=False):
        executable = root / "Pianino_Studio_Setup.exe" if automatic else self.args.ordinary if ordinary else self.args.internal
        view = self.Wizard(executable, self.env(), None if automatic else root)
        self.active_wizards.append(view)
        return view

    def ui(self, view, label, root, capture=None):
        row = dict(label=label, pid=view.process.pid, **{"class": "PianinoNativeSetup1"},
                   body=self.file("ui/" + label + ".txt", view.text(302).encode("utf-8")),
                   source=view.text(101), destination=view.text(102), profile=view.text(103),
                   apply_enabled=view.enabled(203), root_exists=root.exists(), clicks=view.clicks)
        self.record["ui"].append(row)
        if capture:
            image = self.appearance(view, label, capture) if hasattr(self, "uia") else view.capture(self.output / capture)
            self.record["wizard_captures"].append(dict(label=label, **image))

    def appearance(self, view, label, filename, dialog=None):
        hwnd = dialog or view.hwnd
        request = dict(hwnd=hwnd, pid=view.process.pid)
        if dialog:
            request["owner"] = view.hwnd
        self.uia.call(label + "_bind", "bind-dialog" if dialog else "bind", **request)
        focus = {"ordinary-refused": 202, "ordinary-compact": 101, "initial-plan": 203,
                 "plan-compact": 203, "confirmation": 7, "install-busy": 209, "after-rollback": 204}[label]
        self.uia.call(label + "_focus", "focus", id=str(focus))
        identities = [str(i) for i in ((6, 7) if dialog else proof.SETUP_CONTROL_IDS)]
        self.uia.call(label + "_snapshot", "snapshot", ids=identities)
        image = view.capture(self.output / filename, hwnd, bool(dialog))
        self.record["appearance"].append(dict(label=label, hwnd=hwnd, pid=view.process.pid,
                                              dialog=bool(dialog), focused_id=str(focus), image=image))
        return image

    def focus_probe(self, view, label, identity):
        self.uia.call(label + "_focus", "focus", id=str(identity))
        view.wait(lambda: view.focused(identity), "native focused target " + label)
        result = self.uia.call(label + "_node", "node", id=str(identity))["result"]
        proof.require(result["focused"] is True and result["enabled"] is True, "UIA focus state differs")

    def keyboard(self, view, label, identity, key, target=None, close=False, hwnd=None):
        after = len(self.record["accessibility"]["commands"])
        view.key(identity, key, hwnd)
        if target is not None:
            view.wait(lambda: view.focused(target), "queued dialog navigation " + label)
            result = self.uia.call(label + "_result", "node", id=str(target))["result"]
            proof.require(result["focused"] is True, "UIA did not observe queued navigation")
        elif close:
            proof.exact(view.process.wait(timeout=5), 0, "Escape closed the owned wizard")
        self.record["accessibility"]["keyboard"].append(dict(label=label, pid=view.process.pid,
            hwnd=hwnd or view.hwnd, id=str(identity), key=key, target=None if target is None else str(target),
            closed=close, after_command=after, exit_code=0 if close else None))

    def ordinary_ui(self, view):
        self.uia.call("ordinary_bind", "bind", hwnd=view.hwnd, pid=view.process.pid)
        geometry = view.geometry()
        self.record["accessibility"]["initial_geometry"] = geometry
        nodes = self.uia.call("ordinary_preflight", "snapshot", ids=list(proof.UIA_PREFLIGHT))["result"]
        proof.uia_preflight(nodes, geometry)
        self.uia.call("source_value", "set-value", id="101", value=str(self.sources["A"]))
        self.uia.call("profile_value", "set-value", id="103", value=str(self.profile))
        self.focus_probe(view, "source", 101)
        self.keyboard(view, "tab_source", 101, 9, target=201)
        self.focus_probe(view, "plan_tab", 202)
        self.keyboard(view, "tab_skips_disabled", 202, 9, target=206)
        self.focus_probe(view, "plan_space", 202)
        proof.require("Поля изменены" in view.text(302), "Space route lacks editable baseline")
        self.uia.call("space_baseline", "node", id="302")
        self.keyboard(view, "space_plan", 202, 32)
        view.wait(lambda: view.enabled(202) and "Доверенный издатель не задан" in view.text(302), "Space refusal")
        self.uia.call("space_refusal", "node", id="302")
        for label, action in (("enter", "keyboard"), ("invoke", "uia")):
            self.uia.call(label + "_clear", "set-value", id="101", value="")
            self.uia.call(label + "_restore", "set-value", id="101", value=str(self.sources["A"]))
            proof.require("Поля изменены" in view.text(302), "new default action lacks editable baseline")
            self.uia.call(label + "_baseline", "node", id="302")
            if action == "keyboard":
                self.focus_probe(view, "source_enter", 101)
                self.keyboard(view, "enter_plan", 101, 13)
            else:
                self.uia.call("invoke_plan", "invoke", id="202")
            view.wait(lambda: view.enabled(202) and "Доверенный издатель не задан" in view.text(302), label + " refusal")
            self.uia.call(label + "_refusal", "node", id="302")
        refusal = self.uia.call("disabled_apply", "invoke", id="203", allow_error=True)
        proof.require(refusal.get("ok") is False and refusal.get("error") == "System.Windows.Automation.ElementNotEnabledException", "disabled Apply did not refuse native Invoke")
        self.uia.call("disabled_apply_state", "node", id="203")

    def save_state(self, stage, root):
        super().save_state(stage, self.roots[root] / "state")

    def logs(self, root, mode):
        return set(self.roots[root].joinpath("logs").glob("*-" + mode + ".log"))

    def started(self, view, root, mode, before):
        result = []

        def found():
            paths = self.logs(root, mode) - before
            proof.require(len(paths) <= 1, "multiple helpers for one wizard action")
            if not paths:
                return False
            path = next(iter(paths))
            data = path.read_bytes()
            proof.require(len(data) <= 16384, "helper log exceeds bound")
            header = re.search(rb"\APNSETUP-COMMAND1 ([a-z-]+) ([1-9][0-9]*)\n", data)
            pid = re.search(rb"(?:\A|\n)STARTED ([1-9][0-9]*)\n", data)
            if not header or not pid:
                proof.require("Действие не завершено" not in view.text(302), view.text(302))
                return False
            proof.exact(header[1].decode(), mode, "actual helper mode")
            result.extend([path, int(header[2]), int(pid[1])])
            return True

        view.wait(found, "owned app start through wizard", 40)
        return result

    def trial(self, label, root, slot, mode, terminal, view, before):
        path, helper_pid, pid = self.started(view, root, mode, before)
        helper = self.Owned(helper_pid, view.executable)
        child = self.Owned(pid, self.roots[root] / "releases" / self.pins[slot]["portable_sha256"] / "Pianino_Studio.exe")
        self.owned.extend([helper, child])
        app = self.View(child)
        app.wait(app.locate, label + " real Studio")
        self.observe(label + "-home", app, slot)
        if label == "first-A" and hasattr(self, "uia"):
            self.appearance(view, "install-busy", "setup-install-busy.png")
        self.save_state(label + "-waiting", root)
        before_ready = path.read_bytes()
        proof.require(b"PNREADY1 " not in before_ready and b"ACCEPTED\n" not in before_ready,
                      "window creation alone acknowledged startup")
        ready = None
        manager_exit = None
        if terminal == "Interrupted":
            # Kill only the exact wizard we created; its outer Job, not the
            # controller, must terminate the helper and the application's Job.
            processes = (("manager", view.process), ("helper", helper), ("child", child))
            interruption = dict(label=label, wait_timeout_ms=5000,
                before=[dict(role=role, pid=process.pid, exit_code=process.poll())
                        for role, process in processes], after=[])
            self.record["interruption"] = interruption
            proof.require(all(row["exit_code"] is None for row in interruption["before"]),
                          "owned process exited before wizard interruption")
            view.process.kill()
            for role, process in processes:
                # A Job-close termination can report exit 0. Each retained
                # process handle must independently become signalled in time;
                # no short-circuit, PID reopen or controller child kill here.
                code = process.wait(timeout=interruption["wait_timeout_ms"] / 1000)
                interruption["after"].append(dict(role=role, pid=process.pid, exit_code=code))
            manager_exit = interruption["after"][0]["exit_code"]
        else:
            app.library()
            app.wait(lambda: app.metric(190) == 1 and app.metric(191) == 1, label + " actual library")
            self.observe(label + "-library", app, slot, "setup-updated-library.png" if label == "update-B" else None)
            if terminal == "Accepted":
                def accepted():
                    return b"ACCEPTED\n" in path.read_bytes()
                view.wait(accepted, "actual PNREADY1 accepted")
                frames = [line for line in path.read_bytes().splitlines(keepends=True) if line.startswith(b"PNREADY1 ")]
                proof.require(len(frames) == 1, "missing or duplicated real startup frame")
                ready = frames[0]
                parts = ready.decode("ascii").split()
                proof.common.ready_frame(ready, self.pins[slot]["portable_sha256"], child.pid, parts[3])
                self.save_state(label + "-ready", root)
            else:
                proof.require(b"PNREADY1 " not in path.read_bytes(), "ordinary launch synthesized Ready")
            app.close()
            proof.require(helper.wait(timeout=8) == 0, "wizard's helper failed")
            view.finish()
            self.record["clean_exits"].append(dict(label=label, slot=slot, pid=pid, code=0))
        raw = path.read_bytes()
        row = dict(label=label, root=root, slot=slot, mode=mode, terminal=terminal,
                   pid=pid, helper_pid=helper_pid, manager_pid=view.process.pid, manager_hwnd=int(view.hwnd),
                   manager_exit_code=manager_exit, helper_exit_code=helper.poll(), child_exit_code=child.poll(),
                   image_sha256=proof.digest(child.image.read_bytes()),
                   log=self.file("raw/" + label + ".log", raw))
        if ready is not None:
            row["ready"] = self.file("raw/" + label + ".ready", ready)
        self.record["trials"].append(row)
        self.save_state(label + "-finished", root)
        if terminal == "Interrupted":
            proof.terminated(row, self.record["interruption"])
        self.save_profile(label)
        child.dispose(); helper.dispose()

    def retained(self):
        shared = {}
        for name, root in self.roots.items():
            rows, retained_packages = {}, {}
            for slot in ("AB" if name == "main" else "A"):
                package = self.pins[slot]["portable_sha256"]
                folder = root / "releases" / package
                payload = self.packages[slot]
                actual = proof.common.retained_files(folder, payload.files, payload.schema)
                rows[slot] = []
                for filename in sorted(proof.common.payload_order(payload.files, payload.schema)):
                    raw = actual[filename]
                    key = slot, filename
                    if key not in shared:
                        shared[key] = self.file("retained/" + slot + "/" + filename, raw)
                    rows[slot].append(dict(path=filename, **shared[key]))
                source = root / "packages" / package / "portable.zip"
                proof.exact(source.read_bytes(), self.packages[slot].raw, "retained original Portable")
                retained_packages[slot] = [dict(path="portable.zip", **self.record["inputs"][slot])]
                for suffix in (".key", ".pnup4", ".sig"):
                    actual = Path(str(source) + suffix).read_bytes()
                    proof.exact(actual, Path(str(self.sources[slot]) + suffix).read_bytes(), "retained signature sidecar")
                    retained_packages[slot].append(dict(path="portable.zip" + suffix,
                        **self.file("retained-packages/" + name + "/" + slot + "/portable.zip" + suffix, actual)))
            paths = sorted((root / "logs").iterdir())
            proof.require(all(path.is_file() and not path.is_symlink()
                and re.fullmatch(r"[0-9]{8}-[a-z-]+\.(log|pnowner)", path.name)
                for path in paths), "unexpected member in native log directory")
            logs = [dict(path=path.name, **self.file("logs/" + name + "/" + path.name, path.read_bytes()))
                    for path in paths if path.suffix == ".log"]
            owner_traces = [dict(path=path.name,
                **self.file("owner-traces/" + name + "/" + path.name, path.read_bytes()))
                for path in paths if path.suffix == ".pnowner"]
            self.record["roots"][name] = dict(
                intent=self.file("roots/" + name + "/setup.intent", (root / "setup.intent").read_bytes()),
                identity=self.file("roots/" + name + "/setup.identity", (root / "setup.identity").read_bytes()),
                launcher=self.file("roots/" + name + "/Pianino_Studio_Setup.exe", (root / "Pianino_Studio_Setup.exe").read_bytes()),
                releases=rows, retained_packages=retained_packages, logs=logs, owner_traces=owner_traces)

    def run(self):
        rejected = self.work / "Unconfigured-Installation"
        ordinary = self.wizard(rejected, ordinary=True)
        self.ordinary_ui(ordinary)
        proof.require(not rejected.exists() and not ordinary.enabled(203), "ordinary test trust bypass")
        self.ui(ordinary, "ordinary-refused", rejected, "setup-unconfigured.png")
        ordinary.resize_client(840, 600)
        self.appearance(ordinary, "ordinary-compact", "setup-unconfigured-compact.png")
        proof.require(not rejected.exists(), "UIA/default actions created an unconfigured installation")
        proof.exact(native.inventory(self.profile), self.initial_profile, "UIA actions changed the selected profile")
        self.keyboard(ordinary, "escape_close", 101, 27, close=True)

        root = self.roots["main"]
        main = self.wizard(root)
        main.wait(lambda: main.enabled(202), "first wizard idle")
        main.set(103, self.profile)
        main.plan(self.sources["A"])
        self.ui(main, "initial-plan", root, "setup-initial-plan.png")
        initial_client = main.geometry()["client"]
        main.resize_client(840, 600)
        self.appearance(main, "plan-compact", "setup-plan-compact.png")
        # Restore the native size chosen for this runner's screen.
        main.resize_client(*initial_client)
        proof.require(not root.exists(), "planning created an installation")
        def inspect_confirmation(dialog):
            self.appearance(main, "confirmation", "setup-confirmation.png", dialog)
            self.keyboard(main, "enter_default_no", 7, 13, hwnd=dialog)
            return True
        main.confirm(203, "Подтверждение плана", yes=False, inspect=inspect_confirmation)
        self.ui(main, "confirmation-cancelled", root)
        proof.require(not root.exists(), "cancelled confirmation created an installation")
        main.set(103, self.work / "Different-Profile")
        proof.require(not main.enabled(203), "field edit retained stale plan")
        self.ui(main, "edited-plan-invalidated", root)
        main.set(103, self.profile)
        main.plan()
        before = self.logs("main", "first")
        main.confirm(203, "Подтверждение плана")
        self.trial("first-A", "main", "A", "first", "Accepted", main, before)
        main.close()

        before = self.logs("main", "launch-installed")
        launcher = self.wizard(root, automatic=True)
        self.trial("launcher-A", "main", "A", "launch-installed", "PreviouslyAccepted", launcher, before)
        launcher.close()

        main = self.wizard(root)
        main.plan(self.sources["B"])
        self.ui(main, "update-plan", root)
        before = self.logs("main", "install-first")
        main.confirm(203, "Подтверждение плана")
        self.trial("update-B", "main", "B", "install-first", "Accepted", main, before)
        state_before = {p.name: p.read_bytes() for p in (root / "state").iterdir() if p.name != "selection.lock"}
        main.confirm(205, "Подтверждение возврата", yes=False)
        proof.exact({p.name: p.read_bytes() for p in (root / "state").iterdir() if p.name != "selection.lock"}, state_before, "cancelled rollback changed durable state")
        self.ui(main, "rollback-cancelled", root)
        self.save_state("rollback-cancelled", "main")
        main.confirm(205, "Подтверждение возврата")
        main.wait(lambda: main.enabled(204) and not main.enabled(205), "explicit rollback completion")
        self.ui(main, "after-rollback", root)
        self.appearance(main, "after-rollback", "setup-after-rollback.png")
        self.save_state("after-rollback", "main")
        main.close()
        before = self.logs("main", "launch-installed")
        launcher = self.wizard(root, automatic=True)
        self.trial("rollback-A", "main", "A", "launch-installed", "PreviouslyAccepted", launcher, before)
        launcher.close()
        self.save_state("main-final", "main")

        root = self.roots["interrupted"]
        interrupted = self.wizard(root)
        interrupted.wait(lambda: interrupted.enabled(202), "interrupted wizard idle")
        interrupted.set(103, self.profile)
        interrupted.plan(self.sources["A"])
        before = self.logs("interrupted", "first")
        interrupted.confirm(203, "Подтверждение плана")
        self.trial("interrupted-A", "interrupted", "A", "first", "Interrupted", interrupted, before)
        recovered = self.wizard(root, automatic=True)
        recovered.wait(lambda: recovered.enabled(207), "retained interrupted installation")
        recovered.confirm(207, "Восстановление установки")
        recovered.finish()
        self.save_state("interrupted-recovered", "interrupted")
        self.ui(recovered, "interrupted-recovery", root)
        recovered.plan()
        self.ui(recovered, "retry-plan", root)
        before = self.logs("interrupted", "manual-retry")
        recovered.confirm(203, "Подтверждение плана")
        self.trial("retry-A", "interrupted", "A", "manual-retry", "Accepted", recovered, before)
        recovered.close()
        self.save_state("interrupted-final", "interrupted")
        self.retained()
        self.save_profile("final")
        self.uia.finish()

    def cleanup(self):
        errors = []
        if hasattr(self, "uia"):
            try: self.uia.cleanup()
            except BaseException as error: errors.append(str(error))
        for view in self.active_wizards:
            try:
                if view.process.poll() is None:
                    view.process.kill()
                    view.process.wait(timeout=5)
            except BaseException as error: errors.append(str(error))
        for owned in self.owned:
            if not owned.handle:
                continue
            try:
                if owned.poll() is None: owned.wait(timeout=5)
                owned.dispose()
            except BaseException as error:
                errors.append(str(error))
                try: owned.kill(); owned.wait(timeout=5); owned.dispose()
                except BaseException as cleanup: errors.append(str(cleanup))
        if errors:
            self.record["process_failures"] = errors
        return errors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("pins", "a-zip", "b-zip", "signatures", "ordinary", "internal", "helpers", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args()
    driver = SetupProof(args)
    try:
        driver.run()
        proof.require(not driver.cleanup(), "native setup cleanup failed")
        driver.record["passed"] = True
        path = driver.output / "rust-setup-native.json"
        native.write_json(path, driver.record)
        result = proof.verify(path, args.commit)
        native.write_json(driver.output / "setup-check.json", result)
        print(json.dumps(result, sort_keys=True))
    except BaseException as error:
        driver.cleanup()
        driver.record.update(passed=False, failure_type=type(error).__name__, failure=str(error))
        native.write_json(driver.output / "rust-setup-failed.json", driver.record)
        raise


if __name__ == "__main__":
    main()
