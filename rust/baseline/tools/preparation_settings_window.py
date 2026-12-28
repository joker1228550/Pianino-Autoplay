#!/usr/bin/env python3
"""Explicit legacy/default preparation settings through ordinary native controls.

Usage: python -B preparation_settings_window.py EXE BANK MIDI OUTPUTDIR COMMIT
Three owned Studio processes, isolated profiles, no physical playback or input.
"""
import argparse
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
from preparation_settings_receipt import (
    DESKTOP, EXPECTED, FILES, FRAMES, MAIN_EXPECTED, SCHEMA, SOURCE_FILES,
    legacy_bytes, settings_bytes, verify,
)

CLASS = "Pianino.Neon.Preparation.Settings"
MODE, TEMPO, IMPORT, SAVE, CANCEL = range(1001, 1006)
CURRENT_MODE, CURRENT_TEMPO, LEGACY_MODE, LEGACY_TEMPO, STATUS, SOURCE = range(1011, 1017)
CONTROLS = tuple(range(201, 209)) + tuple(range(1001, 1006)) + tuple(range(1011, 1017))
MAIN_KEYS = (100, 101, 106, 108, 109, 111, 114, 115, 150)
draw_text = native.api("DrawTextW", C.c_int, W.HDC, W.LPCWSTR, C.c_int, C.POINTER(W.RECT), W.UINT)


class Panel(native.Window):
    def __init__(self, process, hwnd):
        self.process, self.hwnd, self.clicks = process, hwnd, 0
        self.layout_dpi = None

    def geometry(self):
        client, origin = W.RECT(), W.POINT()
        require(native.get_client(self.hwnd, C.byref(client))
                and native.client_to_screen(self.hwnd, C.byref(origin)), "missing panel geometry")
        require((client.right, client.bottom) == (680, 430)
                and native.get_dpi(self.hwnd) == 96, "unexpected preparation panel DPI/size")
        rects = []
        for ident in CONTROLS:
            control = self.control(ident)
            box = W.RECT()
            require(native.get_rect(control, C.byref(box)), f"missing control rectangle: {ident}")
            x, y, r, b = box.left - origin.x, box.top - origin.y, box.right - origin.x, box.bottom - origin.y
            require(0 <= x < r <= 680 and 0 <= y < b <= 430, f"preparation control outside client: {ident}")
            for previous, a, c, d, e in rects:
                require(max(x, a) >= min(r, d) or max(y, c) >= min(b, e),
                        f"overlapping preparation controls: {previous}/{ident}")
            rects.append((ident, x, y, r, b))
            font = self.message(control, 0x31)
            logfont = C.create_string_buffer(92)
            require(font and native.get_object(font, 92, logfont) == 92
                    and struct.unpack_from("<i", logfont.raw)[0] == -14, f"wrong preparation font: {ident}")
            local_font = native.create_font(logfont)
            require(local_font, "cannot recreate preparation font")
            dc = native.create_dc(None)
            if not dc:
                native.delete_object(local_font)
                raise AssertionError("cannot create preparation measurement DC")
            old = native.select_object(dc, local_font)
            try:
                label = self.text(ident)
                require(old, "cannot select preparation font")
                if ident in (MODE, TEMPO, IMPORT, SAVE, CANCEL):
                    size = W.SIZE()
                    require(native.text_extent(dc, label, len(label), C.byref(size)), "cannot measure preparation button")
                    padding = 24 if ident in (MODE, TEMPO) else 8
                    require(size.cx <= r - x - padding and size.cy <= b - y,
                            f"clipped preparation button {ident}: {label}")
                elif label:
                    measured = W.RECT(0, 0, r - x, 0)
                    # Native STATIC uses word wrapping. Measure the exact
                    # read-back text/font, including the current failure hint.
                    require(draw_text(dc, label, len(label), C.byref(measured), 0xC10)
                            and measured.right <= r - x and measured.bottom <= b - y,
                            f"clipped preparation label {ident}: {label}, {measured.right}x{measured.bottom} in {r-x}x{b-y}")
            finally:
                if old:
                    native.select_object(dc, old)
                native.delete_dc(dc)
                native.delete_object(local_font)
        return dict(client=[680, 430], dpi=96, controls=len(rects), overlaps=0, labels_fitted=len(rects))


class Proof:
    def __init__(self, exe, bank, midi, output, commit):
        self.exe, self.bank, self.midi = (Path(value).resolve(strict=True) for value in (exe, bank, midi))
        self.output = Path(output).resolve(strict=True)
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact preparation source commit required")
        self.ui, self.process, self.hwnd, self.panel = Win32(), None, None, None
        self.launch_count = 0
        self.waiting_for, self.expected = "initialization", {}
        self.started, self.retained = time.monotonic(), {}
        self.evidence = dict(schema=SCHEMA, commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            physical_input=False, physical_sound=False, physical_game=False,
            production_acceptance=False, passed=False, clean_exits=0,
            source_files=[], observations=[], main_observations=[], captures=[], files=[], pointers=[])
        main = json.loads((self.output / "window-check.json").read_bytes())
        for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256"):
            require(main[key] == self.evidence[key], f"main/preparation proof {key} differs")
        repo = Path(__file__).resolve().parents[3]
        for name in SOURCE_FILES:
            data = (repo / name).read_bytes()
            require(data == subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=repo),
                    f"uncommitted preparation source: {name}")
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

    def game(self, key):
        return self.ui.message(self.hwnd, 0x8153, key)

    def key(self, key):
        self.ui.message(self.hwnd, 0x100, key, 1)
        self.ui.message(self.hwnd, 0x101, key, 1 | (1 << 30) | (1 << 31))

    def click(self, action, x=None, y=None):
        require(self.process is not None and self.process.poll() is None
                and self.ui.find(self.process, MAIN_CLASS) == [self.hwnd],
                "preparation pointer left its owned Studio")
        preparation = None
        if action == "shortcuts":
            require(x is None and y is None, "Studio controls must use their current published bounds")
            (x, y), preparation = prepare_reference(int(self.hwnd), self.process.pid,
                "studio.controls", self.output, self.evidence["schema"], len(self.evidence["pointers"]) + 1)
        pid, client, klass = W.DWORD(), W.RECT(), C.create_unicode_buffer(128)
        require(self.ui.is_window(self.hwnd) and self.ui.visible(self.hwnd) and self.ui.enabled(self.hwnd)
                and self.ui.pid(self.hwnd, C.byref(pid)) and pid.value == self.process.pid
                and self.ui.class_name(self.hwnd, klass, len(klass)) and klass.value == MAIN_CLASS
                and self.ui.get_client(self.hwnd, C.byref(client))
                and (client.right, client.bottom) == (880, 520) and self.ui.get_dpi(self.hwnd) == 96
                and 0 <= x < client.right and 0 <= y < client.bottom,
                "preparation pointer owner or geometry changed")
        require(self.metric(0) == self.metric(43) == 0, "preparation pointer reached active playback")
        point = x | (y << 16)
        row = dict(ordinal=len(self.evidence["pointers"]) + 1, launch=self.launch_count, action=action,
            pid=pid.value, hwnd=int(self.hwnd), **{"class":klass.value}, client=[880, 520], dpi=96,
            visible=True, enabled=True, frame=0, audition=0, point=[x, y],
            dispatch="PostMessageW", physical=False, messages=[])
        if preparation is not None:
            row["preparation"] = preparation
        self.evidence["pointers"].append(row)
        # The preceding native HWND can disappear inside DestroyWindow before
        # its Panel is retired. Queued ordinary input returns through the outer
        # pump; a synchronous sent click could reenter that closing callback.
        # Send exactly one pair, then observe its result without mutation retry.
        for message, flag in ((0x200, 0), (0x201, 1), (0x202, 0)):
            require(self.ui.post(self.hwnd, message, flag, point), "preparation pointer was not queued")
            row["messages"].append(dict(message=message, wp=flag, lp=point, queued=True))

    def launch(self, work, profile):
        env = {key: value for key, value in os.environ.items() if not key.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work / "LocalAppData"), PIANINO_PREPARATION_PROFILE=str(profile),
            PIANINO_DESKTOP_PROFILE=str(profile.with_name("desktop-settings.v1")),
            PIANINO_LIBRARY_DIR=str(work / "Music"), PIANINO_OFFLINE_METADATA="1")
        self.process = subprocess.Popen([str(self.exe), "--ci", "--extended-keys", str(self.bank), str(self.midi)],
            cwd=self.exe.parent, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "Studio creation", 20)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous owned Studio")
        self.hwnd = windows[0]
        self.wait(lambda: self.metric(695) == 3 and self.metric(697) == 1 and not self.metric(690), "initial document", 20)
        client, outer = W.RECT(), W.RECT()
        require(self.ui.get_client(self.hwnd, C.byref(client))
                and self.ui.get_rect(self.hwnd, C.byref(outer)), "missing Studio client")
        require(self.ui.set_pos(self.hwnd, 0, 20, 20,
                880 + outer.right - outer.left - client.right,
                520 + outer.bottom - outer.top - client.bottom, 0x40), "cannot size owned Studio")
        self.wait(lambda: self.ui.get_client(self.hwnd, C.byref(client))
                  and (client.right, client.bottom) == (880, 520), "Studio geometry")
        require(self.ui.get_dpi(self.hwnd) == 96, "preparation proof requires CI 96 DPI")
        self.launch_count += 1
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
        self.click("preparation", 415, 313)
        self.wait(lambda: bool(self.ui.find(self.process, CLASS)), "Параметры подготовки")
        windows = self.ui.find(self.process, CLASS)
        require(len(windows) == 1, "ambiguous preparation panel")
        self.panel = Panel(self.process, windows[0])

    def cancel(self):
        self.panel.click(CANCEL)
        self.wait(lambda: not self.ui.find(self.process, CLASS), "Cancel closes preparation draft")
        self.panel = None

    def observe(self, step):
        expected = dict(EXPECTED)[step]
        metric = lambda key: self.panel.message(self.panel.hwnd, 0x8179, key)
        self.wait(lambda: all(metric(key) == value for key, value in expected.items()), step, expected=expected)
        row = dict(step=step, values={str(key): metric(key) for key in range(1, 12)},
            labels={str(key): self.panel.text(key) for key in range(1011, 1017)},
            frame=self.metric(0), audition=self.metric(43))
        require(row["frame"] == row["audition"] == 0, "settings started playback")
        self.evidence["observations"].append(row)

    def observe_main(self, step):
        expected = dict(MAIN_EXPECTED)[step]
        self.wait(lambda: all(self.game(key) == value for key, value in expected.items()), step, expected=expected)
        row = dict(step=step, values={str(key): self.game(key) for key in MAIN_KEYS},
            frame=self.metric(0), audition=self.metric(43))
        require(row["frame"] == row["audition"] == 0, "preparation started playback")
        self.evidence["main_observations"].append(row)

    def capture(self, name):
        geometry = self.panel.geometry()
        item = self.panel.capture(self.output / name)
        item["geometry"] = geometry
        self.evidence["captures"].append(item)

    def retain(self, path, name):
        data = path.read_bytes()
        require(data == FILES[name], f"unexpected retained preparation bytes: {name}")
        with (self.output / name).open("xb") as file:
            file.write(data)
        self.retained[name] = dict(file=name, sha256=sha256(data).hexdigest())

    def unchanged_desktop(self, path):
        require(path.read_bytes() == DESKTOP, "preparation changed saved HUD/audio")
        require(all(self.metric(key) == value for key, value in
                {712:55, 713:45, 714:100, 715:245, 716:1, 717:55, 718:1}.items()),
                "preparation changed live HUD/audio")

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
                result["main_values"] = {str(key): self.game(key) for key in MAIN_KEYS}
                result["studio_values"] = {str(key): self.metric(key) for key in (0, 43, 120, 134)}
                result["owner"] = dict(pid=self.process.pid, hwnd=int(self.hwnd),
                    enabled=bool(self.ui.enabled(self.hwnd)), visible=bool(self.ui.visible(self.hwnd)))
            if self.panel and self.ui.is_window(self.panel.hwnd):
                result["panel_values"] = {str(key): self.panel.message(self.panel.hwnd, 0x8179, key) for key in range(1, 12)}
                result["status"] = self.panel.text(STATUS)
        except BaseException as error:
            result["inspection_error"] = f"{type(error).__name__}: {error}"
        return result

    def run(self, work):
        profile = work / "FirstProfile" / "preparation-settings.v1"
        profile.parent.mkdir()
        legacy, desktop = profile.with_name("settings-review.v1"), profile.with_name("desktop-settings.v1")
        legacy.write_bytes(legacy_bytes())
        desktop.write_bytes(DESKTOP)
        self.retain(legacy, "preparation-settings-legacy.v1")
        self.retain(desktop, "preparation-settings-desktop.v1")
        self.launch(work, profile)
        first_pid = self.process.pid
        self.key(0x78)
        self.wait(lambda: self.game(101) == 1 and self.game(104) == 1, "initial preparation", 20)
        require(self.game(102) == 100 and self.game(115) == 0, "fixture baseline preparation differs")
        self.key(13)
        self.observe_main("ready_before_settings")
        self.open()
        self.observe("legacy_review")
        self.capture(FRAMES[0])
        self.panel.click(IMPORT)
        self.observe("legacy_draft")
        self.cancel()
        require(not profile.exists() and legacy.read_bytes() == legacy_bytes(), "Cancel wrote preparation/legacy data")
        self.evidence["legacy_cancel_unchanged"] = True
        self.open()
        self.observe("cancel_reopened")
        self.panel.click(IMPORT)
        stage = profile.with_name(profile.name + ".writing")
        stage.write_bytes(b"owned test writer")
        self.panel.click(SAVE)
        self.observe("save_refused")
        require(not profile.exists() and stage.read_bytes() == b"owned test writer", "refused save replaced another writer")
        # The fixture removes only its own writer; no production crash-recovery claim.
        stage.unlink()
        self.panel.click(SAVE)
        self.observe("saved")
        self.capture(FRAMES[1])
        self.retain(profile, "preparation-settings-saved.v1")
        self.unchanged_desktop(desktop)
        self.cancel()
        self.open()
        self.observe("source_review")
        self.panel.click(IMPORT)
        self.observe("source_draft")
        legacy.write_bytes(legacy_bytes(False, False))
        self.panel.click(SAVE)
        self.observe("source_changed")
        require(profile.read_bytes() == settings_bytes(True, True), "changed-source refusal wrote settings")
        self.capture(FRAMES[2])
        self.retain(legacy, "preparation-settings-changed-legacy.v1")
        self.cancel()
        self.observe_main("ready_after_settings")
        self.key(27)
        self.key(0x78)
        self.observe_main("ready_reopened")
        self.key(0x52)
        self.wait(lambda: self.game(100) == self.game(106) == 0, "return to original party")
        self.key(0x78)
        self.observe_main("future_after_reset")
        self.key(27)
        self.unchanged_desktop(desktop)
        self.close()
        self.launch(work, profile)
        require(first_pid != self.process.pid, "restart reused PID")
        self.evidence["restart_pid_changed"] = True
        self.observe_main("restart_before_preparation")
        self.key(0x78)
        self.observe_main("restart_preparation")
        self.key(27)
        self.open()
        self.observe("same_profile_restart")
        self.panel.click(MODE)
        self.observe("cas_draft")
        profile.write_bytes(settings_bytes(False, False))
        self.panel.click(SAVE)
        self.observe("cas_refused")
        self.retain(profile, "preparation-settings-competing.v1")
        self.evidence["cas_preserved_competing"] = True
        self.cancel()
        self.open()
        self.panel.click(MODE)
        self.panel.click(TEMPO)
        self.panel.click(SAVE)
        self.observe("restored_explicit")
        require(profile.read_bytes() == settings_bytes(True, True), "explicit manual save differs")
        self.cancel()
        self.key(27)
        self.unchanged_desktop(desktop)
        self.evidence["desktop_unchanged"] = True
        self.close()
        fresh = work / "SecondProfile" / "preparation-settings.v1"
        fresh.parent.mkdir()
        self.launch(work / "SecondProfile", fresh)
        self.observe_main("separate_profile")
        self.open()
        self.observe("separate_profile_defaults")
        self.cancel()
        require(not fresh.exists(), "new profile inherited preparation values")
        fresh.write_bytes(FILES["preparation-settings-corrupt.v1"])
        self.open()
        self.observe("corrupt_settings_visible")
        require(not self.panel.enabled(SAVE) and not self.panel.enabled(IMPORT), "corrupt settings allowed replacement")
        self.capture(FRAMES[3])
        self.retain(fresh, "preparation-settings-corrupt.v1")
        self.cancel()
        self.key(27)
        self.key(0x78)
        self.observe_main("corrupt_preparation_refused")
        self.key(27)
        fresh.unlink()
        old = fresh.with_name("settings-review.v1")
        old.write_bytes(FILES["preparation-settings-corrupt-legacy.v1"])
        self.open()
        self.observe("corrupt_legacy_visible")
        require(not self.panel.enabled(IMPORT) and self.panel.enabled(SAVE), "invalid legacy disabled manual draft")
        self.retain(old, "preparation-settings-corrupt-legacy.v1")
        self.cancel()
        self.key(27)
        self.close()
        require(sha256(self.midi.read_bytes()).hexdigest() == self.evidence["midi_sha256"], "preparation changed source MIDI")
        self.evidence["source_midi_unchanged"] = True
        self.evidence["files"] = [self.retained[name] for name in FILES]
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
    work = tempfile.TemporaryDirectory(prefix="pianino-preparation-settings-")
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
        (proof.output / "preparation-settings-check.json").write_text(
            json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        work.cleanup()
    verify(proof.output, proof.exe, args.commit)


if __name__ == "__main__":
    main()
