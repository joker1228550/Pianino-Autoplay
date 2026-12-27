#!/usr/bin/env python3
"""Explicit automatic/manual preparation intervals through ordinary native controls.

Usage: python -B keyboard_timing_settings_window.py EXE BANK MIDI OUTPUTDIR COMMIT --legacy-root SOURCE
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
from keyboard_timing_settings_receipt import (
    CHOSEN, COMPETING, CONTROLS, DEFAULT, DESKTOP, EXPECTED, EXPORT_NAME, EXPORT_SHA,
    FILES, FRAMES, LABELS, MAIN_EXPECTED, MAIN_KEYS, MAXIMUM, MODE, NUMBERS, ORACLE,
    PARTIAL, RESET, SAVE, CANCEL, IMPORT, SCHEMA, SOURCE_FILES, ZEROS,
    legacy_bytes, settings_bytes, verify, verify_oracle, strict_json,
)
from midi_import_settings_window import MainFrame, queued_main_click

CLASS = "Pianino.Neon.Keyboard.Timing.Settings"
STATUS, SOURCE = 1301, 1300
METRIC = 0x817c
draw_text = native.api("DrawTextW", C.c_int, W.HDC, W.LPCWSTR, C.c_int, C.POINTER(W.RECT), W.UINT)


class Panel(native.Window):
    def __init__(self, process, hwnd):
        self.process, self.hwnd, self.clicks = process, hwnd, 0
        self.layout_dpi = None

    def geometry(self):
        client, origin = W.RECT(), W.POINT()
        require(native.get_client(self.hwnd, C.byref(client))
                and native.client_to_screen(self.hwnd, C.byref(origin)), "missing panel geometry")
        require((client.right, client.bottom) == (760, 600)
                and native.get_dpi(self.hwnd) == 96, "unexpected preparation panel DPI/size")
        rects = []
        for ident in CONTROLS:
            control = self.control(ident)
            box = W.RECT()
            require(native.get_rect(control, C.byref(box)), f"missing control rectangle: {ident}")
            x, y, r, b = box.left - origin.x, box.top - origin.y, box.right - origin.x, box.bottom - origin.y
            require(0 <= x < r <= 760 and 0 <= y < b <= 600, f"preparation control outside client: {ident}")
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
                if ident in (MODE, *NUMBERS, IMPORT, SAVE, CANCEL, RESET):
                    size = W.SIZE()
                    require(native.text_extent(dc, label, len(label), C.byref(size)), "cannot measure preparation button")
                    padding = 24 if ident in (MODE,) else 8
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
        return dict(client=[760, 600], dpi=96, controls=len(rects), overlaps=0, labels_fitted=len(rects))


class Proof:
    def __init__(self, exe, bank, midi, output, commit, legacy_root):
        self.exe, self.bank, self.midi = (Path(value).resolve(strict=True) for value in (exe, bank, midi))
        self.output = Path(output).resolve(strict=True)
        self.legacy_root = Path(legacy_root).resolve(strict=True)
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact preparation source commit required")
        self.ui, self.process, self.hwnd, self.panel = Win32(), None, None, None
        self.waiting_for, self.expected = "initialization", {}
        self.started, self.retained = time.monotonic(), {}
        self.evidence = dict(schema=SCHEMA, commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            physical_input=False, physical_sound=False, physical_game=False,
            production_acceptance=False, full_legacy_timing_parity=False, passed=False, clean_exits=0,
            processes=[], process_exits=[], pointers=[],
            source_files=[], observations=[], main_observations=[], captures=[], files=[])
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

    click = queued_main_click

    def launch(self, work, profile):
        env = {key: value for key, value in os.environ.items() if not key.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work / "LocalAppData"), PIANINO_KEYBOARD_TIMING_PROFILE=str(profile),
            PIANINO_PREPARATION_PROFILE=str(profile.with_name("preparation-settings.v1")),
            PIANINO_DIRECT_CLIENT_FRAME=str(self.output / "keyboard-timing-owned-direct.bgra"),
            PIANINO_CLIENT_FRAME=str(self.output / "keyboard-timing-owned-submitted.bgra"),
            PIANINO_DESKTOP_PROFILE=str(profile.with_name("desktop-settings.v1")),
            PIANINO_LIBRARY_DIR=str(work / "Music"), PIANINO_OFFLINE_METADATA="1")
        self.process = subprocess.Popen([str(self.exe), "--ci", "--extended-keys", str(self.bank), str(self.source_copy)],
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
        self.panel = None
        self.profile = profile
        self.evidence["processes"].append(self.process.pid)

    def open(self):
        if not self.metric(120):
            self.click("shortcuts", 497, 106)
            self.wait(lambda: self.metric(120) == 1, "Управление")
        # Ordinary wheel navigation to the existing Данные group; no command
        # injection, no internal state setter and no external keyboard input.
        for _ in range(20):
            if self.metric(134) == 13:
                break
            self.ui.message(self.hwnd, 0x20A, (-120 & 0xFFFF) << 16)
        require(self.metric(134) == 13, "Данные group unavailable")
        self.click("keyboard-timing", 415, 401)
        self.wait(lambda: bool(self.ui.find(self.process, CLASS)), "Параметры подготовки")
        windows = self.ui.find(self.process, CLASS)
        require(len(windows) == 1, "ambiguous preparation panel")
        self.panel = Panel(self.process, windows[0])

    def cancel(self):
        self.panel.click(CANCEL)
        self.wait(lambda: not self.ui.find(self.process, CLASS), "Cancel closes preparation draft")
        self.panel = None

    def source_hash(self):
        return b"".join(struct.pack("<I", self.ui.message(self.hwnd, 0x8165, key) & 0xffffffff)
                        for key in range(48,56)).hex()

    def studio(self):
        if self.metric(120):
            self.key(27)
            self.wait(lambda: self.metric(120) == 0, "close shortcut editor")

    def fields(self, values):
        for ident, value in zip(NUMBERS, values):
            require(self.panel.enabled(ident), "manual timing edit is disabled")
            self.panel.set(ident, str(value))

    def observe(self, step):
        expected = next(values for name, values, _ in EXPECTED if name == step)
        metric = lambda key: self.panel.message(self.panel.hwnd, METRIC, key)
        self.wait(lambda: all(metric(key) == value for key, value in expected.items()), step, expected=expected)
        row = dict(step=step, values={str(key): metric(key) for key in range(1,19)},
            labels={str(key): self.panel.text(key) for key in LABELS},
            automatic_checked=self.panel.message(self.panel.control(MODE),0xf0) == 1,
            enabled={str(key): self.panel.enabled(key) for key in (MODE,*NUMBERS,IMPORT,SAVE,CANCEL,RESET)},
            profile_sha256=sha256(self.profile.read_bytes()).hexdigest() if self.profile.exists() else None,
            frame=self.metric(0), audition=self.metric(43))
        require(row["frame"] == row["audition"] == 0, "settings started playback")
        self.evidence["observations"].append(row)

    def observe_main(self, step):
        expected = dict(MAIN_EXPECTED)[step]
        self.wait(lambda: all(self.game(key) == value for key, value in expected.items()), step, expected=expected)
        row = dict(step=step, values={str(key): self.game(key) for key in MAIN_KEYS},
            source_sha256=self.source_hash(), frame=self.metric(0), audition=self.metric(43))
        require(row["frame"] == row["audition"] == 0, "preparation started playback")
        require(row["source_sha256"] == self.evidence["midi_sha256"], "preparation changed source MIDI")
        self.evidence["main_observations"].append(row)

    def capture(self, name, studio=False):
        if studio:
            frame = MainFrame(self.process,self.hwnd,self.output / "keyboard-timing-owned-direct.bgra",
                              self.output / "keyboard-timing-owned-submitted.bgra")
            geometry = frame.geometry()
            item = frame.capture(self.output / name)
            require(frame.geometry() == geometry, "Studio geometry changed during timing capture")
            item["geometry"] = geometry
        else:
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
        self.evidence["process_exits"].append(dict(pid=self.process.pid,code=self.process.returncode))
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
                result["panel_values"] = {str(key): self.panel.message(self.panel.hwnd, METRIC, key) for key in range(1, 19)}
                result["status"] = self.panel.text(STATUS)
        except BaseException as error:
            result["inspection_error"] = f"{type(error).__name__}: {error}"
        return result

    def run(self, work):
        oracle = self.output / ORACLE
        result = subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-File",
            str(Path(__file__).with_name("keyboard_timing_legacy.ps1")), "-Root", str(self.legacy_root),
            "-Output", str(oracle)], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=45)
        (self.output / "keyboard-timing-legacy-oracle.log").write_text(result.stdout + result.stderr, encoding="utf-8")
        require(result.returncode == 0, "pinned legacy timing initialization failed: " + result.stderr[-1500:])
        verify_oracle(strict_json(oracle.read_bytes()))
        self.evidence["legacy_oracle"] = dict(file=ORACLE,sha256=sha256(oracle.read_bytes()).hexdigest())
        profile = work / "FirstProfile" / "keyboard-timing-settings.v1"
        profile.parent.mkdir()
        self.source_copy = work / "TimingFixture.mid"
        self.source_copy.write_bytes(self.midi.read_bytes())
        legacy, desktop = profile.with_name("settings-review.v1"), profile.with_name("desktop-settings.v1")
        legacy.write_bytes(legacy_bytes()); desktop.write_bytes(DESKTOP)
        self.retain(legacy,"keyboard-timing-settings-legacy.v1")
        self.retain(desktop,"keyboard-timing-settings-desktop.v1")
        self.launch(work,profile)
        self.key(0x78); self.observe_main("initial_auto")
        self.key(13); self.observe_main("ready_before_settings")
        self.open(); self.observe("legacy_review"); self.capture("keyboard-timing-settings-review.png")
        self.panel.click(IMPORT); self.observe("legacy_draft"); self.cancel()
        require(not profile.exists() and legacy.read_bytes() == legacy_bytes(), "Cancel wrote timing settings")
        self.evidence["legacy_cancel_unchanged"] = True
        self.open(); self.observe("cancel_reopened"); self.panel.click(IMPORT)
        stage=profile.with_name(profile.name + ".writing"); stage.write_bytes(b"owned test writer")
        self.panel.click(SAVE); self.observe("save_refused")
        require(not profile.exists() and stage.read_bytes() == b"owned test writer", "save overwrote competing writer")
        stage.unlink(); self.panel.click(SAVE); self.observe("saved")
        self.capture("keyboard-timing-settings-saved.png"); self.retain(profile,"keyboard-timing-settings-saved.v1")
        self.panel.set(NUMBERS[0],"10001"); self.panel.click(SAVE); self.observe("invalid_input_refused")
        require(profile.read_bytes() == settings_bytes(*CHOSEN),"invalid numeric input was persisted")
        self.panel.click(RESET); self.observe("reset_draft"); self.cancel()
        require(profile.read_bytes() == settings_bytes(*CHOSEN), "Reset/Cancel changed saved timing")
        self.evidence["reset_cancel_unchanged"] = True
        self.open(); self.observe("reset_cancelled"); self.panel.click(IMPORT)
        legacy.write_bytes(legacy_bytes(changed=True)); self.panel.click(SAVE); self.observe("source_changed")
        require(profile.read_bytes() == settings_bytes(*CHOSEN),"changed legacy was silently accepted")
        self.evidence["source_changed_refused"] = True
        self.capture("keyboard-timing-settings-source-changed.png")
        self.retain(legacy,"keyboard-timing-settings-changed-legacy.v1"); self.cancel()
        self.observe_main("ready_after_settings"); self.studio(); self.key(0x78); self.observe_main("ready_reopened")
        self.key(0x52); self.wait(lambda: self.game(100) == self.game(106) == 0,"return to original source")
        self.key(0x78); self.observe_main("future_manual")
        self.capture("keyboard-timing-settings-manual.png",studio=True)
        self.key(0x53); self.wait(lambda: self.game(105) == 0x53,"review native MIDI copy")
        self.key(13); self.observe_main("manual_exported")
        copy=self.source_copy.with_suffix(".majestic.mid")
        data=copy.read_bytes()
        require(len(data) == 888 and sha256(data).hexdigest() == EXPORT_SHA,"manual prepared MIDI differs")
        (self.output / EXPORT_NAME).write_bytes(data)
        self.evidence["prepared_copy"] = dict(file=EXPORT_NAME,sha256=sha256(data).hexdigest())
        self.click("reliable",470,99); self.observe_main("manual_reliable")
        self.key(0x54); self.observe_main("manual_slower_refused")
        self.key(27); self.unchanged_desktop(desktop); self.close()

        self.launch(work,profile); self.key(0x78); self.observe_main("restart_manual"); self.key(27)
        self.open(); self.observe("same_profile_restart")
        self.fields(ZEROS[1]); self.panel.click(SAVE); self.observe("zero_saved")
        self.retain(profile,"keyboard-timing-settings-zero.v1"); self.cancel(); self.studio()
        self.key(0x78); self.observe_main("zero_preparation"); self.key(27)
        self.open(); self.fields(MAXIMUM[1]); self.panel.click(SAVE); self.observe("maximum_saved")
        self.retain(profile,"keyboard-timing-settings-maximum.v1"); self.cancel(); self.studio()
        self.key(0x78); self.observe_main("maximum_refused")
        self.capture("keyboard-timing-settings-overload.png",studio=True)
        self.key(13); self.observe_main("maximum_apply_refused")
        self.key(27); self.open(); self.panel.click(RESET); self.panel.click(SAVE); self.observe("automatic_reset_saved")
        self.retain(profile,"keyboard-timing-settings-reset.v1"); self.cancel(); self.studio()
        self.key(0x78); self.observe_main("automatic_after_reset"); self.key(27)
        self.unchanged_desktop(desktop); self.evidence["desktop_unchanged"] = True; self.close()

        fresh=work / "SecondProfile" / "keyboard-timing-settings.v1"; fresh.parent.mkdir()
        self.launch(work / "SecondProfile",fresh); self.observe_main("separate_profile")
        self.open(); self.observe("separate_profile_defaults")
        require(not fresh.exists(),"separate profile inherited timing defaults")
        self.evidence["profile_isolation"] = True
        self.panel.click(MODE); self.fields(CHOSEN[1]); fresh.write_bytes(settings_bytes(*COMPETING))
        self.panel.click(SAVE); self.observe("cas_refused")
        require(fresh.read_bytes() == settings_bytes(*COMPETING),"CAS changed competing bytes")
        self.evidence["cas_preserved_competing"] = True
        self.retain(fresh,"keyboard-timing-settings-competing.v1"); self.cancel()
        self.open(); self.panel.click(RESET); self.panel.click(SAVE); self.observe("reset_saved"); self.cancel()
        old=fresh.with_name("settings-review.v1"); old.write_bytes(legacy_bytes(partial=True))
        self.open(); self.panel.click(MODE); self.fields((41,9,7,14)); self.panel.click(IMPORT)
        self.observe("partial_import_keeps_typed"); self.panel.click(SAVE); self.observe("partial_saved")
        self.retain(fresh,"keyboard-timing-settings-partial.v1")
        self.retain(old,"keyboard-timing-settings-partial-legacy.v1"); self.cancel()
        fresh.write_bytes(FILES["keyboard-timing-settings-corrupt.v1"])
        self.open(); self.observe("corrupt_settings_visible")
        require(not self.panel.enabled(SAVE) and not self.panel.enabled(IMPORT),"corrupt timing file allowed replacement")
        self.capture("keyboard-timing-settings-corrupt.png")
        self.retain(fresh,"keyboard-timing-settings-corrupt.v1"); self.cancel(); self.studio()
        self.key(0x78); self.observe_main("corrupt_preparation_refused"); self.key(27); self.close()
        require(sha256(self.source_copy.read_bytes()).hexdigest() == self.evidence["midi_sha256"]
                and self.source_copy.read_bytes() == self.midi.read_bytes(),"timing changed source MIDI")
        self.evidence["source_midi_unchanged"] = True
        self.evidence["files"] = [self.retained[name] for name in FILES]
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    parser.add_argument("--legacy-root",required=True)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit, args.legacy_root)
    work = tempfile.TemporaryDirectory(prefix="pianino-keyboard-timing-settings-")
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
        (proof.output / "keyboard-timing-settings-check.json").write_text(
            json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        work.cleanup()
    verify(proof.output, proof.exe, args.commit)


if __name__ == "__main__":
    main()
