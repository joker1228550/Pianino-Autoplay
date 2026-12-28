#!/usr/bin/env python3
"""Reviewed defaults for new local MIDI arrangements through native controls.

Usage: python -B midi_import_settings_window.py EXE BANK MIDI OUTPUTDIR COMMIT
Three owned Studio processes, isolated profiles, no physical playback or input.
"""
import argparse
from collections import Counter
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import time

from browser_window import MAIN_CLASS, Win32
from browser_receipt import require
import recognition_window as native
from studio_action_point import prepare_reference
from midi_import_settings_receipt import (
    DESKTOP, EXPECTED, FILES, FRAMES, MAIN_EXPECTED, MAIN_KEYS, MIDI, OVERFLOW, SCHEMA, SOURCE_FILES,
    legacy_bytes, settings_bytes, verify,
)

CLASS = "Pianino.Neon.Midi.Import.Settings"
MODE, OCTAVE, IMPORT, SAVE, CANCEL, RESET = range(1001, 1007)
CURRENT_MODE, CURRENT_OCTAVE, LEGACY_MODE, LEGACY_OCTAVE, STATUS, SOURCE = range(1011, 1017)
CONTROLS = tuple(range(201, 211)) + tuple(range(1001, 1007)) + tuple(range(1011, 1017))
draw_text = native.api("DrawTextW", C.c_int, W.HDC, W.LPCWSTR, C.c_int, C.POINTER(W.RECT), W.UINT)


def queued_main_click(self, action, x=None, y=None):
    """One ordinary pointer action for the identical MIDI/timing Studio owner."""
    require(self.process is not None and self.process.poll() is None
            and self.ui.find(self.process, MAIN_CLASS) == [self.hwnd]
            and self.evidence["processes"][-1:] == [self.process.pid],
            "settings pointer left its owned Studio")
    preparation = None
    target = {"shortcuts": "studio.controls", "library": "studio.music"}.get(action)
    if target is not None:
        require(x is None and y is None, "Studio action must use its current published bounds")
        (x, y), preparation = prepare_reference(int(self.hwnd), self.process.pid,
            target, self.output, self.evidence["schema"], len(self.evidence["pointers"]) + 1)
    pid, client, klass = W.DWORD(), W.RECT(), C.create_unicode_buffer(128)
    require(self.ui.is_window(self.hwnd) and self.ui.visible(self.hwnd) and self.ui.enabled(self.hwnd)
            and self.ui.pid(self.hwnd, C.byref(pid)) and pid.value == self.process.pid
            and self.ui.class_name(self.hwnd, klass, len(klass)) and klass.value == MAIN_CLASS
            and self.ui.get_client(self.hwnd, C.byref(client))
            and (client.right, client.bottom) == (880, 520) and self.ui.get_dpi(self.hwnd) == 96
            and 0 <= x < client.right and 0 <= y < client.bottom,
            "settings pointer owner or geometry changed")
    require(self.metric(0) == self.metric(43) == 0, "settings pointer reached active playback")
    point = x | (y << 16)
    row = dict(ordinal=len(self.evidence["pointers"]) + 1,
        launch=len(self.evidence["processes"]), action=action,
        pid=pid.value, hwnd=int(self.hwnd), **{"class":klass.value}, client=[880, 520], dpi=96,
        visible=True, enabled=True, frame=0, audition=0, point=[x, y],
        dispatch="PostMessageW", physical=False, messages=[])
    if preparation is not None:
        row["preparation"] = preparation
    self.evidence["pointers"].append(row)
    # A cancelled native HWND may disappear inside DestroyWindow before its
    # Panel is retired. Queued ordinary input returns through the outer pump;
    # a synchronous sent click could reenter that closing callback. This is
    # the same owner/geometry/activity contract for both settings proofs.
    # Send one pair, then observe the result without repeating the mutation.
    for message, flag in ((0x200, 0), (0x201, 1), (0x202, 0)):
        require(self.ui.post(self.hwnd, message, flag, point), "settings pointer was not queued")
        row["messages"].append(dict(message=message, wp=flag, lp=point, queued=True))


class Panel(native.Window):
    def __init__(self, process, hwnd):
        self.process, self.hwnd, self.clicks = process, hwnd, 0
        self.layout_dpi = None

    def geometry(self):
        client, origin = W.RECT(), W.POINT()
        require(native.get_client(self.hwnd, C.byref(client))
                and native.client_to_screen(self.hwnd, C.byref(origin)), "missing panel geometry")
        require((client.right, client.bottom) == (680, 490)
                and native.get_dpi(self.hwnd) == 96, "unexpected MIDI-import panel DPI/size")
        rects = []
        for ident in CONTROLS:
            control = self.control(ident)
            box = W.RECT()
            require(native.get_rect(control, C.byref(box)), f"missing control rectangle: {ident}")
            x, y, r, b = box.left - origin.x, box.top - origin.y, box.right - origin.x, box.bottom - origin.y
            require(0 <= x < r <= 680 and 0 <= y < b <= 490, f"MIDI-import control outside client: {ident}")
            for previous, a, c, d, e in rects:
                require(max(x, a) >= min(r, d) or max(y, c) >= min(b, e),
                        f"overlapping MIDI-import controls: {previous}/{ident}")
            rects.append((ident, x, y, r, b))
            font = self.message(control, 0x31)
            logfont = C.create_string_buffer(92)
            require(font and native.get_object(font, 92, logfont) == 92
                    and struct.unpack_from("<i", logfont.raw)[0] == -14, f"wrong MIDI-import font: {ident}")
            local_font = native.create_font(logfont)
            require(local_font, "cannot recreate MIDI-import font")
            dc = native.create_dc(None)
            if not dc:
                native.delete_object(local_font)
                raise AssertionError("cannot create MIDI-import measurement DC")
            old = native.select_object(dc, local_font)
            try:
                label = self.text(ident)
                require(old, "cannot select MIDI-import font")
                if ident in (MODE, OCTAVE, IMPORT, SAVE, CANCEL, RESET):
                    size = W.SIZE()
                    require(native.text_extent(dc, label, len(label), C.byref(size)), "cannot measure MIDI-import button")
                    padding = 24 if ident in (MODE, OCTAVE) else 8
                    require(size.cx <= r - x - padding and size.cy <= b - y,
                            f"clipped MIDI-import button {ident}: {label}")
                elif label:
                    measured = W.RECT(0, 0, r - x, 0)
                    # Native STATIC uses word wrapping. Measure the exact
                    # read-back text/font, including the current failure hint.
                    require(draw_text(dc, label, len(label), C.byref(measured), 0xC10)
                            and measured.right <= r - x and measured.bottom <= b - y,
                            f"clipped MIDI-import label {ident}: {label}, {measured.right}x{measured.bottom} in {r-x}x{b-y}")
            finally:
                if old:
                    native.select_object(dc, old)
                native.delete_dc(dc)
                native.delete_object(local_font)
        return dict(client=[680, 490], dpi=96, controls=len(rects), overlaps=0, labels_fitted=len(rects))


class MainFrame(Panel):
    def __init__(self, process, hwnd, direct_frame, submitted_frame):
        super().__init__(process, hwnd)
        self.direct_frame, self.submitted_frame = direct_frame, submitted_frame

    def geometry(self):
        client = W.RECT()
        owner = W.DWORD()
        require(native.window_pid(self.hwnd, C.byref(owner)) and owner.value == self.process.pid,
                "Studio capture left the owned process")
        require(native.get_client(self.hwnd, C.byref(client))
                and (client.right, client.bottom) == (880, 520) and native.get_dpi(self.hwnd) == 96,
                "unexpected Studio capture geometry")
        return dict(client=[880, 520], dpi=96)

    def capture(self, path):
        geometry = self.geometry()
        width, height = geometry["client"]
        require(native.foreground_window() == self.hwnd and native.is_visible(self.hwnd),
                "Studio capture is not visible in the foreground")
        self.direct_frame.unlink(missing_ok=True)
        self.submitted_frame.unlink(missing_ok=True)
        # Use Studio's existing owned-DIB WM_PRINTCLIENT route. A foreign
        # memory HDC and a native settings-panel palette do not describe this
        # custom canvas. Retain actual bytes before any raster assertion.
        captured = self.message(self.hwnd, 0x815a)
        retained = {}
        raw = submitted = None
        for label, source in (("direct", self.direct_frame), ("submitted", self.submitted_frame)):
            if source.is_file():
                data = source.read_bytes()
                diagnostic = path.with_suffix(f".{label}.bgra")
                with diagnostic.open("xb") as output:
                    output.write(data)
                retained[label] = dict(file=diagnostic.name, bytes=len(data), sha256=sha256(data).hexdigest())
                if label == "direct":
                    raw = data
                else:
                    submitted = data
        png = rgb = None
        if raw is not None and len(raw) == width * height * 4:
            rgb = bytearray(width * height * 3)
            rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
            png = native.png_bytes(width, height, rgb)
            with path.open("xb") as output:
                output.write(png)
        require(captured == 1, "owned Studio destination capture refused; retained diagnostic files")
        require(raw is not None and len(raw) == width * height * 4 and raw == submitted,
                "Studio destination differs from exact submitted bytes; retained diagnostic files")
        require(self.geometry() == geometry and native.foreground_window() == self.hwnd
                and native.is_visible(self.hwnd), "Studio changed ownership, size or visibility during capture")
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        require(len(colors) >= 16 and colors[(8, 9, 20)] > 1000,
                "blank or incorrect Studio raster; retained diagnostic PNG and BGRA")
        return dict(file=path.name, sha256=sha256(png).hexdigest(), width=width, height=height,
                    colors=len(colors), theme="neon", owner_pid=self.process.pid,
                    capture="WM_PRINTCLIENT/owned destination; exact submitted bytes",
                    matched_pixels=width * height, same_owner_capture=True, foreground=True, visible=True,
                    **retained)


class Proof:
    def __init__(self, exe, bank, midi, output, commit):
        self.exe, self.bank, self.midi = (Path(value).resolve(strict=True) for value in (exe, bank, midi))
        self.output = Path(output).resolve(strict=True)
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact MIDI-import source commit required")
        self.ui, self.process, self.hwnd, self.panel = Win32(), None, None, None
        self.waiting_for, self.expected = "initialization", {}
        self.started, self.retained = time.monotonic(), {}
        self.evidence = dict(schema=SCHEMA, commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            physical_input=False, physical_sound=False, physical_game=False,
            production_acceptance=False, full_legacy_adapter_parity=False, passed=False, clean_exits=0,
            processes=[], pointers=[], source_files=[], observations=[], main_observations=[], captures=[], files=[])
        main = json.loads((self.output / "window-check.json").read_bytes())
        for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256"):
            require(main[key] == self.evidence[key], f"main/MIDI-import proof {key} differs")
        repo = Path(__file__).resolve().parents[3]
        for name in SOURCE_FILES:
            data = (repo / name).read_bytes()
            require(data == subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=repo),
                    f"uncommitted MIDI-import source: {name}")
            self.evidence["source_files"].append(dict(file=name, sha256=sha256(data).hexdigest()))

    def wait(self, predicate, why, seconds=10, expected=None):
        self.waiting_for, self.expected = why, expected or {}
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            require(self.process is not None and self.process.poll() is None, f"Studio exited: {why}")
            if predicate():
                return
            time.sleep(.025)
        raise AssertionError(f"timeout: {why}")

    def metric(self, key):
        return self.ui.message(self.hwnd, 0x8152, key)

    def source_hash(self):
        return b"".join(struct.pack("<I", self.ui.message(self.hwnd, 0x8165, key) & 0xffffffff)
                        for key in range(48, 56)).hex()

    def key(self, key):
        self.ui.message(self.hwnd, 0x100, key, 1)
        self.ui.message(self.hwnd, 0x101, key, 1 | (1 << 30) | (1 << 31))

    click = queued_main_click

    def launch(self, work, profile, source, dropdir):
        self.direct_frame, self.submitted_frame = work / "midi-import-direct.bgra", work / "midi-import-submitted.bgra"
        env = {key: value for key, value in os.environ.items() if not key.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work / "LocalAppData"), PIANINO_MIDI_IMPORT_PROFILE=str(profile),
            PIANINO_DESKTOP_PROFILE=str(profile.with_name("desktop-settings.v1")),
            PIANINO_LIBRARY_DIR=str(work / "Music"), PIANINO_OFFLINE_METADATA="1",
            PIANINO_DIRECT_CLIENT_FRAME=str(self.direct_frame), PIANINO_CLIENT_FRAME=str(self.submitted_frame),
            PIANINO_DROP_DIR=str(dropdir), PIANINO_NEW_PROJECT=str(dropdir / "Этюд 🎵.pianino"),
            PIANINO_PAUSE_LOCAL_LOAD="Этюд 🎵.mid")
        self.process = subprocess.Popen([str(self.exe), "--ci", "--extended-keys", str(self.bank), str(source)],
            cwd=self.exe.parent, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "Studio creation", 20)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous owned Studio")
        self.hwnd = windows[0]
        self.evidence["processes"].append(self.process.pid)
        self.wait(lambda: self.metric(695) == 3 and self.metric(697) == 1 and not self.metric(690), "initial document", 20)
        client, outer = W.RECT(), W.RECT()
        require(self.ui.get_client(self.hwnd, C.byref(client))
                and self.ui.get_rect(self.hwnd, C.byref(outer)), "missing Studio client")
        require(self.ui.set_pos(self.hwnd, 0, 20, 20,
                880 + outer.right - outer.left - client.right,
                520 + outer.bottom - outer.top - client.bottom, 0x40), "cannot size owned Studio")
        self.wait(lambda: self.ui.get_client(self.hwnd, C.byref(client))
                  and (client.right, client.bottom) == (880, 520), "Studio geometry")
        require(self.ui.get_dpi(self.hwnd) == 96, "MIDI-import proof requires CI 96 DPI")
        self.panel = None

    def open(self):
        if not self.metric(120):
            self.click("shortcuts")
            self.wait(lambda: self.metric(120) == 1, "Управление")
        # Ordinary wheel navigation to the existing Данные group; no command
        # injection, no internal state setter and no external keyboard input.
        for _ in range(20):
            if self.metric(134) == 13:
                break
            self.ui.message(self.hwnd, 0x20A, (-120 & 0xFFFF) << 16)
        require(self.metric(134) == 13, "Данные group unavailable")
        self.click("midi-import", 415, 357)
        self.wait(lambda: bool(self.ui.find(self.process, CLASS)), "Импорт MIDI")
        windows = self.ui.find(self.process, CLASS)
        require(len(windows) == 1, "ambiguous MIDI-import panel")
        self.panel = Panel(self.process, windows[0])

    def cancel(self):
        self.panel.click(CANCEL)
        self.wait(lambda: not self.ui.find(self.process, CLASS), "Cancel closes MIDI-import draft")
        self.panel = None

    def observe(self, step):
        expected = dict(EXPECTED)[step]
        metric = lambda key: self.panel.message(self.panel.hwnd, 0x817b, key)
        self.wait(lambda: all(metric(key) == value for key, value in expected.items()), step, expected=expected)
        row = dict(step=step, values={str(key): metric(key) for key in range(1, 12)},
            labels={str(key): self.panel.text(key) for key in range(1011, 1017)},
            frame=self.metric(0), audition=self.metric(43))
        require(row["frame"] == row["audition"] == 0, "settings started playback")
        self.evidence["observations"].append(row)

    def observe_main(self, step):
        expected = dict(MAIN_EXPECTED)[step]
        self.wait(lambda: all(self.metric(key) == value for key, value in expected.items()), step, expected=expected)
        row = dict(step=step, values={str(key): self.metric(key) for key in MAIN_KEYS},
                   frame=self.metric(0), audition=self.metric(43), source_sha256=self.source_hash())
        require(row["frame"] == row["audition"] == 0, "MIDI import started playback")
        require(row["source_sha256"] == sha256(MIDI).hexdigest(), "live original MIDI changed")
        self.evidence["main_observations"].append(row)

    def capture(self, name, studio=False):
        if studio:
            self.ui.foreground(self.hwnd)
            self.wait(lambda: native.foreground_window() == self.hwnd and native.is_visible(self.hwnd),
                      "owned Studio capture foreground")
            target = MainFrame(self.process, self.hwnd, self.direct_frame, self.submitted_frame)
        else:
            target = self.panel
        geometry = target.geometry()
        item = target.capture(self.output / name)
        item["geometry"] = geometry
        self.evidence["captures"].append(item)

    def octave(self, value):
        require(self.panel.enabled(OCTAVE), "manual octave is disabled")
        for _ in range(7):
            current = self.panel.message(self.panel.hwnd, 0x817b, 4)
            if current == value:
                return
            key = 0x28 if current < value else 0x26
            self.panel.message(self.panel.control(OCTAVE), 0x100, key, 1)
            self.panel.message(self.panel.control(OCTAVE), 0x101, key, 1 | (1 << 30) | (1 << 31))
        require(self.panel.message(self.panel.hwnd, 0x817b, 4) == value, "native octave selection failed")

    def studio(self):
        require(self.panel is None, "close settings before leaving Управление")
        if self.metric(120):
            self.key(27)
            self.wait(lambda: not self.metric(120), "return to Studio")

    def drop(self, ident, *, failed=False, during_hold=None):
        before = self.metric(694 if failed else 692)
        require(self.ui.message(self.hwnd, 0x8157, ident) == 1, "owned HDROP was refused before read")
        if ident == 1 and not failed:
            self.wait(lambda: self.metric(690) == 1 and self.ui.message(self.hwnd, 0x8152, 691, 1) == 1,
                      "actual decoded MIDI held", 20)
            if during_hold:
                during_hold()
            self.ui.message(self.hwnd, 0x8152, 690, 1)
        self.wait(lambda: self.metric(690) == 0 and self.metric(691) == 0
                  and self.metric(694 if failed else 692) == before + 1
                  and self.metric(697) == (3 if failed else 1), "local import outcome", 20)

    def undo_import(self):
        self.key(0x45)
        self.wait(lambda: self.metric(30) == 1, "note card for Undo")
        self.key(0x5a)
        self.wait(lambda: self.metric(71) == 24 and self.metric(74) == 0 and self.metric(38) == 0,
                  "single import octave undone")
        self.key(27)
        self.wait(lambda: self.metric(30) == 0, "close note card")

    def retain(self, path, name):
        data = path.read_bytes()
        require(data == FILES[name], f"unexpected retained MIDI-import bytes: {name}")
        with (self.output / name).open("xb") as file:
            file.write(data)
        self.retained[name] = dict(file=name, sha256=sha256(data).hexdigest())

    def unchanged_desktop(self, path):
        require(path.read_bytes() == DESKTOP, "MIDI-import changed saved HUD/audio")
        require(all(self.metric(key) == value for key, value in
                {712:55, 713:45, 714:100, 715:245, 716:1, 717:55, 718:1}.items()),
                "MIDI-import changed live HUD/audio")

    def close(self):
        self.ui.post(self.hwnd, 0x10, 0, 0)
        self.process.wait(timeout=10)
        require(self.process.returncode == 0, "Studio did not close cleanly")
        self.evidence["clean_exits"] += 1
        self.hwnd, self.panel = None, None

    def failure_state(self):
        result = dict(waiting_for=self.waiting_for, expected=self.expected,
                      exit_code=None if self.process is None else self.process.poll())
        if self.process is None or self.process.poll() is not None:
            return result
        try:
            if self.hwnd:
                result["main_values"] = {str(key): self.metric(key) for key in MAIN_KEYS}
                result["studio_values"] = {str(key): self.metric(key) for key in (0, 43, 120, 134)}
                result["owner"] = dict(pid=self.process.pid, hwnd=int(self.hwnd),
                    enabled=bool(self.ui.enabled(self.hwnd)), visible=bool(self.ui.visible(self.hwnd)))
            if self.panel and self.ui.is_window(self.panel.hwnd):
                result["panel_values"] = {str(key): self.panel.message(self.panel.hwnd, 0x817b, key) for key in range(1, 12)}
                result["status"] = self.panel.text(STATUS)
        except BaseException as error:
            result["inspection_error"] = f"{type(error).__name__}: {error}"
        return result

    def run(self, work):
        dropdir = work / "MIDI"
        dropdir.mkdir()
        raw = dropdir / "Этюд 🎵.mid"
        raw.write_bytes(MIDI)
        start = dropdir / "start.mid"
        start.write_bytes(MIDI)
        overflow = dropdir / "Ошибка.mid"
        overflow.write_bytes(OVERFLOW)
        project = raw.with_suffix(".pianino")
        profile = work / "FirstProfile" / "midi-import-settings.v1"
        profile.parent.mkdir()
        legacy, desktop = profile.with_name("settings-review.v1"), profile.with_name("desktop-settings.v1")
        legacy.write_bytes(legacy_bytes())
        desktop.write_bytes(DESKTOP)
        self.retain(raw, "midi-import-settings-source.mid")
        self.retain(overflow, "midi-import-settings-overflow.mid")
        self.retain(legacy, "midi-import-settings-legacy.v1")
        self.retain(desktop, "midi-import-settings-desktop.v1")
        self.launch(work, profile, start, dropdir)
        first_pid = self.process.pid
        self.observe_main("before_settings")
        self.open()
        self.observe("legacy_review")
        self.capture("midi-import-settings-review.png")
        self.panel.click(IMPORT)
        self.observe("legacy_draft")
        self.cancel()
        require(not profile.exists() and legacy.read_bytes() == legacy_bytes(), "Cancel changed import defaults")
        self.evidence["legacy_cancel_unchanged"] = True
        self.open()
        self.observe("cancel_reopened")
        self.panel.click(IMPORT)
        stage = profile.with_name(profile.name + ".writing")
        stage.write_bytes(b"owned test writer")
        self.panel.click(SAVE)
        self.observe("save_refused")
        require(not profile.exists() and stage.read_bytes() == b"owned test writer", "refused save replaced writer")
        stage.unlink()
        self.panel.click(SAVE)
        self.observe("saved")
        self.capture("midi-import-settings-saved.png")
        self.retain(profile, "midi-import-settings-saved.v1")
        self.panel.click(RESET)
        self.observe("reset_draft")
        self.cancel()
        require(profile.read_bytes() == settings_bytes(False, 1), "Reset/Cancel changed saved defaults")
        self.evidence["reset_cancel_unchanged"] = True
        self.open()
        self.observe("reset_cancelled")
        self.panel.click(IMPORT)
        legacy.write_bytes(legacy_bytes(True, -2))
        self.panel.click(SAVE)
        self.observe("source_changed")
        require(profile.read_bytes() == settings_bytes(False, 1), "changed source was silently applied")
        self.evidence["source_changed_refused"] = True
        self.capture("midi-import-settings-source-changed.png")
        self.retain(legacy, "midi-import-settings-changed-legacy.v1")
        self.cancel()
        self.observe_main("after_settings")
        self.studio()
        self.drop(1)
        self.observe_main("next_import")
        self.key(0x45)
        self.wait(lambda: self.metric(30) == 1, "open imported note card")
        self.key(0x53)
        self.wait(lambda: project.is_file() and self.metric(37) == 1, "save imported arrangement")
        self.observe_main("arrangement_saved")
        self.key(27)
        self.retain(project, "midi-import-settings-arrangement.pianino")
        saved = project.read_bytes()
        self.open()
        self.octave(2)
        self.panel.click(SAVE)
        self.observe("second_manual_saved")
        self.retain(profile, "midi-import-settings-second.v1")
        require(self.metric(71) == 36 and self.metric(74) == 1, "Save changed open arrangement")
        self.cancel()
        self.studio()
        self.drop(5)
        self.observe_main("saved_project_unaffected")
        require(project.read_bytes() == saved, "opening a saved project rewrote it")
        self.unchanged_desktop(desktop)
        self.close()

        self.launch(work, profile, start, dropdir)
        require(first_pid != self.process.pid, "restart reused PID")
        self.evidence["restart_pid_changed"] = True
        self.observe_main("restart_new_raw")
        self.undo_import()
        self.open()
        self.observe("same_profile_restart")
        self.panel.click(MODE)
        require(not self.panel.enabled(OCTAVE), "automatic mode still edits manual offset")
        self.panel.click(SAVE)
        self.observe("automatic_saved")
        self.cancel()
        self.studio()
        self.drop(1, during_hold=lambda: profile.write_bytes(settings_bytes(False, 2)))
        self.observe_main("captured_automatic")
        require(profile.read_bytes() == settings_bytes(False, 2), "worker rewrote changed defaults")
        self.evidence["pending_defaults_captured"] = True
        self.undo_import()
        self.drop(1)
        self.observe_main("following_manual")
        self.undo_import()
        self.open()
        self.octave(3)
        self.panel.click(SAVE)
        self.observe("bounds_choice")
        self.cancel()
        self.studio()
        self.drop(3, failed=True)
        self.observe_main("out_of_range_refused")
        self.capture("midi-import-settings-bounds.png", studio=True)
        require(project.read_bytes() == saved and raw.read_bytes() == MIDI and overflow.read_bytes() == OVERFLOW,
                "refused import changed source or saved project")
        profile.write_bytes(FILES["midi-import-settings-corrupt.v1"])
        self.open()
        self.observe("corrupt_settings_visible")
        require(not self.panel.enabled(SAVE) and not self.panel.enabled(IMPORT), "corrupt profile allowed replacement")
        self.capture("midi-import-settings-corrupt.png")
        self.retain(profile, "midi-import-settings-corrupt.v1")
        self.cancel()
        self.studio()
        self.drop(1, failed=True)
        self.observe_main("damaged_profile_refused")
        self.unchanged_desktop(desktop)
        self.close()

        fresh = work / "SecondProfile" / "midi-import-settings.v1"
        fresh.parent.mkdir()
        self.launch(work / "SecondProfile", fresh, start, dropdir)
        self.observe_main("fresh_profile")
        self.open()
        self.observe("separate_profile_defaults")
        require(not fresh.exists(), "new profile inherited MIDI defaults")
        self.evidence["profile_isolation"] = True
        self.octave(1)
        self.observe("cas_draft")
        fresh.write_bytes(settings_bytes(False, -1))
        self.panel.click(SAVE)
        self.observe("cas_refused")
        self.retain(fresh, "midi-import-settings-competing.v1")
        self.evidence["cas_preserved_competing"] = True
        self.cancel()
        self.open()
        self.panel.click(RESET)
        self.panel.click(SAVE)
        self.observe("reset_saved")
        require(fresh.read_bytes() == settings_bytes(False, 0), "explicit reset did not save defaults")
        self.cancel()
        self.studio()
        self.close()
        require(project.read_bytes() == saved and desktop.read_bytes() == DESKTOP, "later settings changed another document/section")
        self.evidence["saved_arrangement_preserved"] = True
        self.evidence["desktop_unchanged"] = True
        require(raw.read_bytes() == start.read_bytes() == MIDI and overflow.read_bytes() == OVERFLOW
                and sha256(self.midi.read_bytes()).hexdigest() == self.evidence["midi_sha256"], "MIDI original changed")
        self.evidence["source_midi_unchanged"] = True
        self.evidence["files"] = [self.retained[name] for name in FILES]
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
    work = tempfile.TemporaryDirectory(prefix="pianino-midi-import-settings-")
    try:
        proof.run(Path(work.name))
    except BaseException as error:
        proof.evidence["failure"] = f"{type(error).__name__}: {error}"
        proof.evidence["failure_state"] = proof.failure_state()
        raise
    finally:
        if proof.process is not None and proof.process.poll() is None:
            proof.process.kill()
            proof.process.wait(timeout=10)
        proof.evidence["duration_ms"] = round((time.monotonic() - proof.started) * 1000)
        (proof.output / "midi-import-settings-check.json").write_text(
            json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        work.cleanup()
    verify(proof.output, proof.exe, args.commit)


if __name__ == "__main__":
    main()
