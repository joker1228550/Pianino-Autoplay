#!/usr/bin/env python3
"""Real native check boxes: UIA Toggle, queued Space/Tab and disabled refusal.

Only process-owned windows and an isolated profile are touched. No SendInput,
physical keyboard, game, audio endpoint or OS accessibility setting is used.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import time

from accessibility_window import Client
from browser_window import Win32
from browser_receipt import png_bytes, png_pixels, require
import recognition_window as native
from keyboard_timing_settings_window import Proof as TimingProof, MODE, NUMBERS
from native_checkboxes_receipt import (CONTROL_BOUNDS, CONTROL_FRAMES, PANEL_FRAMES, RECEIPT, ROOT,
    SCHEMA, SCALES, SOURCE_FILES, STATES, SUBDIR, checkbox_pixels, panel_region,
    rgb_bytes, flat_disabled, verify)

get_style = native.api("GetWindowLongPtrW", C.c_ssize_t, W.HWND, C.c_int)


class Proof(TimingProof):
    def __init__(self, exe, bank, midi, output, commit, render_scales):
        self.exe, self.bank, self.midi = (Path(value).resolve(strict=True) for value in (exe, bank, midi))
        parent = Path(output).resolve(strict=True)
        self.output = parent / SUBDIR
        require(not self.output.exists(), "native checkbox output already exists")
        self.output.mkdir()
        self.render_scales = Path(render_scales).resolve(strict=True)
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact checkbox source commit required")
        self.ui, self.process, self.hwnd, self.panel, self.client = Win32(), None, None, None, None
        self.waiting_for, self.expected = "initialization", {}
        self.started = time.monotonic()
        self.evidence = dict(schema=SCHEMA, commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            physical_input=False, physical_sound=False, physical_game=False,
            narrator_manual=False, os_high_contrast_changed=False, monitor_dpi_changed=False,
            passed=False, clean_exits=0, processes=[], process_exits=[], source_files=[],
            commands=[], observations=[], keyboard=[], captures=[], control_captures=[], render_scales=[])
        main = json.loads((parent / "window-check.json").read_bytes())
        require(all(main.get(key) == self.evidence[key] for key in
                    ("commit", "exe_sha256", "bank_sha256", "midi_sha256")), "checkbox/main build differs")
        for name in SOURCE_FILES:
            data = (ROOT / name).read_bytes()
            require(data == subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT),
                    "uncommitted checkbox source: " + name)
            self.evidence["source_files"].append(dict(file=name, sha256=sha256(data).hexdigest()))

    def call(self, label, op, **args):
        return self.client.call(label, op, **args)

    def bind(self, label):
        self.call(label, "bind-native-settings", hwnd=int(self.panel.hwnd), pid=self.process.pid)

    def focus(self, label, control=1001):
        self.call(label, "focus", id=str(control))

    def observe(self, step, checked, enabled=True, focus="1001"):
        control = self.panel.control(MODE)
        self.wait(lambda: self.panel.message(control, 0xF0) == checked
                  and self.panel.enabled(MODE) is enabled, step)
        node = self.call(step + "_checkbox", "node", id="1001")["result"]
        if focus is None:
            # The system Win32 UIA proxy can focus its target before raising
            # ElementNotEnabledException. Record that owned focus without
            # mistaking it for a successful Toggle or restoring it first.
            focus = "1001" if node["focused"] is True else "1012"
        focused = self.call(step + "_focus", "node", id=focus)["result"]
        require(node["toggle"] == checked and node["enabled"] is enabled
                and focused["focused"] is True and focused["automation_id"] == focus
                and focused["process_id"] == self.process.pid,
                "native checkbox UIA state differs: " + step)
        source = self.source_hash()
        require(source == self.evidence["midi_sha256"], "checkbox changed the source MIDI")
        self.evidence["observations"].append(dict(step=step, check=checked, enabled=enabled,
            focus_id=focus,
            style=get_style(control, -16), frame=self.metric(0), audition=self.metric(43),
            source_sha256=source, profile_sha256=sha256(self.profile.read_bytes()).hexdigest()
                if self.profile.exists() else None))

    def keyboard(self, step, key):
        control = self.panel.control(MODE)
        require(self.panel.enabled(MODE), "queued keyboard target is disabled")
        require(self.process.poll() is None and self.panel.control(MODE) == control,
                "queued keyboard target escaped the owned panel")
        for message, flags in ((0x100, 1), (0x101, 1 | (1 << 30) | (1 << 31))):
            require(self.ui.post(control, message, key, flags), "cannot post owned key message")
        self.evidence["keyboard"].append(dict(step=step, key=key, id=1001))
        # Enqueuing is not completion. Poll the actual UIA focus/check state
        # after the ordinary dialog message loop has processed these messages.

    def control_capture(self, name, panel_name):
        hwnd = self.panel.control(MODE)
        rect, box, origin, pid = W.RECT(), W.RECT(), W.POINT(), W.DWORD()
        require(native.window_pid(hwnd, C.byref(pid)) and pid.value == self.process.pid,
                "checkbox capture escaped the owned process")
        require(native.get_client(hwnd, C.byref(rect)) and native.get_rect(hwnd, C.byref(box))
                and native.client_to_screen(self.panel.hwnd, C.byref(origin)), "checkbox geometry unavailable")
        width, height = rect.right, rect.bottom
        bounds = (box.left - origin.x, box.top - origin.y, box.right - box.left, box.bottom - box.top)
        require((width, height) == (720, 28) and bounds == CONTROL_BOUNDS, "unexpected native checkbox bounds")
        panel = self.evidence["captures"][-1]
        require(panel["file"] == panel_name, "checkbox is not paired with the current panel capture")
        panel_png = (self.output / panel_name).read_bytes()
        require(sha256(panel_png).hexdigest() == panel["sha256"], "native panel capture changed")
        _, _, panel_rgb = png_pixels(panel_png, frame_size=(760, 600))
        dc = native.create_dc(None)
        require(dc, "checkbox capture DC failed")
        bits, bitmap, previous = C.c_void_p(), None, None
        try:
            header = C.create_string_buffer(struct.pack("<IiiHHIIiiII", 40, width, -height,
                1, 32, 0, width * height * 4, 0, 0, 0, 0))
            bitmap = native.create_dib(dc, header, 0, C.byref(bits), None, 0)
            require(bitmap and bits.value, "checkbox capture DIB failed")
            previous = native.select_object(dc, bitmap)
            require(previous, "checkbox capture bitmap selection failed")
            C.memset(bits, 0, width * height * 4)
            # PrintWindow supplies the supported cross-process print route.
            # Passing this Python-owned memory HDC in a raw WM_PRINTCLIENT
            # produced untouched zero buffers while the actual panel rendered.
            require(native.print_window(hwnd, dc, 1), "PrintWindow refused the native checkbox")
            raw = C.string_at(bits, width * height * 4)
            checkbox_pixels(raw, width, height, 40)
            rgb = rgb_bytes(raw)
            require(rgb == panel_region(panel_rgb, 760, 600, bounds),
                    "native checkbox print differs from the actual panel capture")
            png = png_bytes(width, height, rgb)
            self.evidence["control_captures"].append(dict(name=name, size=[width, height],
                dpi=native.get_dpi(hwnd), capture="PrintWindow(PW_CLIENTONLY)/native BUTTON",
                capture_flags=1, process_id=pid.value, control_id=MODE, bounds=list(bounds),
                panel_file=panel_name, panel_sha256=panel["sha256"],
                raw=self.retain_bytes(name + ".bgra", raw), png=self.retain_bytes(name + ".png", png)))
            if name.endswith("disabled"):
                flat_disabled(raw, width, height, 40)
        finally:
            if previous:
                native.select_object(dc, previous)
            if bitmap:
                native.delete_object(bitmap)
            native.delete_dc(dc)

    def retain_bytes(self, name, data):
        with (self.output / name).open("xb") as file:
            file.write(data)
        return dict(file=name, bytes=len(data), sha256=sha256(data).hexdigest())

    def scales(self):
        expected = {f"checkbox-{scale}-{state}.bgra" for scale in SCALES for state in STATES}
        require({path.name for path in self.render_scales.iterdir()} == expected,
                "native font-scale raster inventory differs")
        for scale in SCALES:
            width, height = 440 * scale // 96, 28 * scale // 96
            frames, pixels = [], []
            for state in STATES:
                name = f"checkbox-{scale}-{state}.bgra"
                raw = (self.render_scales / name).read_bytes()
                require(len(raw) == width * height * 4, "native font-scale raster length differs")
                frames.append(dict(state=state, **self.retain_bytes(name, raw)))
                pixels.append(raw)
            self.evidence["render_scales"].append(dict(font_scale=scale, monitor_dpi_changed=False,
                size=[width, height], frames=frames,
                sheet=self.retain_bytes(f"native-checkbox-scale-{scale}.png",
                    png_bytes(width, height * len(STATES), rgb_bytes(b"".join(pixels))))))

    def run(self, work):
        (work / "Music").mkdir()
        profile = work / "Profile" / "keyboard-timing-settings.v1"
        profile.parent.mkdir()
        self.source_copy = work / "owned.mid"
        self.source_copy.write_bytes(self.midi.read_bytes())
        self.launch(work, profile)
        self.open()
        self.client = Client(self.output, self.evidence)
        self.bind("bind_ready")
        self.focus("focus_initial_checkbox")
        self.observe("initial", 1)
        self.capture(PANEL_FRAMES[0])
        self.control_capture(CONTROL_FRAMES[0], PANEL_FRAMES[0])
        self.call("toggle_off", "toggle", id="1001")
        self.observe("uia_off", 0)
        self.capture(PANEL_FRAMES[1])
        self.control_capture(CONTROL_FRAMES[1], PANEL_FRAMES[1])
        self.keyboard("space_on", 32)
        self.wait(lambda: self.panel.message(self.panel.control(MODE), 0xF0) == 1,
                  "native Space toggles checkbox")
        self.observe("space_on", 1)
        require(all(not self.panel.enabled(ident) for ident in NUMBERS), "automatic mode left manual edits enabled")
        self.keyboard("tab_skips_disabled", 9)
        self.wait(lambda: self.call("poll_tab_disabled_" + str(len(self.evidence["commands"])),
                                   "node", id="1013")["result"]["focused"], "native Tab skips disabled edits")
        self.observe("tab_skips_disabled", 1, focus="1013")
        self.focus("focus_for_manual")
        self.call("toggle_manual", "toggle", id="1001")
        self.observe("uia_manual", 0)
        self.keyboard("tab_manual", 9)
        self.wait(lambda: self.call("poll_tab_manual_" + str(len(self.evidence["commands"])),
                                   "node", id="1002")["result"]["focused"], "native Tab enters manual edit")
        self.observe("tab_manual", 0, focus="1002")
        self.cancel()
        require(not profile.exists(), "checkbox draft unexpectedly saved settings")
        corrupt = b"future keyboard timing schema"
        profile.write_bytes(corrupt)
        self.open()
        self.bind("bind_corrupt")
        self.focus("focus_cancel", 1012)
        self.observe("corrupt", 0, enabled=False, focus="1012")
        response = self.call("disabled_toggle", "toggle", id="1001", allow_error=True)
        require(response.get("ok") is False
                and response.get("error") == "System.Windows.Automation.ElementNotEnabledException",
                "Windows did not reject Toggle on the disabled check box")
        self.observe("disabled_refused", 0, enabled=False, focus=None)
        require(profile.read_bytes() == corrupt, "disabled native toggle changed damaged settings")
        self.focus("restore_cancel_after_refusal", 1012)
        self.observe("disabled_focus_restored", 0, enabled=False, focus="1012")
        require(profile.read_bytes() == corrupt, "restoring focus changed damaged settings")
        self.evidence["corrupt_preserved"] = True
        self.capture(PANEL_FRAMES[2])
        self.control_capture(CONTROL_FRAMES[2], PANEL_FRAMES[2])
        self.cancel()
        profile.unlink()
        self.open()
        self.bind("bind_reopened")
        self.focus("focus_reopened_checkbox")
        self.observe("reopened", 1)
        self.cancel()
        require(not profile.exists() and self.source_copy.read_bytes() == self.midi.read_bytes(),
                "native checkbox route wrote settings or changed MIDI")
        self.evidence["settings_unwritten"] = True
        self.client.finish()
        self.client = None
        self.studio()
        self.close()
        self.scales()
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit", "render_scales"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit, args.render_scales)
    with tempfile.TemporaryDirectory(prefix="pianino-native-checkboxes-") as temporary:
        try:
            proof.run(Path(temporary))
        except BaseException as error:
            proof.evidence["failure"] = f"{type(error).__name__}: {error}"
            proof.evidence["failure_state"] = proof.failure_state()
            raise
        finally:
            if proof.client is not None:
                proof.client.cleanup()
            if proof.process is not None and proof.process.poll() is None:
                proof.process.kill()
                proof.process.wait(timeout=10)
            proof.evidence["duration_ms"] = round((time.monotonic() - proof.started) * 1000)
            (proof.output / RECEIPT).write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(verify(proof.output / RECEIPT, proof.exe, args.commit), ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
