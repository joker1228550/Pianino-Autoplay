#!/usr/bin/env python3
"""Small native HUD/audio-settings persistence proof; no physical input/audio.

Usage: python -B desktop_settings_window.py EXE BANK MIDI OUTPUTDIR COMMIT
Only owned --ci windows and an isolated profile are used. The ordinary GUI,
real storage codec, file refusal and process restart remain production paths.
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
from browser_receipt import png_bytes, require
from desktop_settings_receipt import SOURCE_FILES, verify


def decode(data):
    require(len(data) >= 23 and data[:8] == b"PNDESK4\0", "settings header differs")
    x, y, zoom, opacity, still, volume, length = struct.unpack_from("<6BH", data, 8)
    require(len(data) == 23 + length and data[16:23] == bytes([0,100,100,184,11,1,0]),
            "settings native defaults or payload length differ")
    return dict(hud=[x, y, zoom, opacity, still], volume=volume,
                endpoint=data[23:].decode("utf-8") or None)


class Proof:
    def __init__(self, exe, bank, midi, output, commit):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        self.output = Path(output).resolve(strict=True)
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact source commit required")
        self.ui, self.process, self.hwnd = Win32(), None, None
        self.waiting_for, self.expected = "initialization", {}
        self.started = time.monotonic()
        self.evidence = dict(schema="pianino.desktop-settings.native.v1", commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            physical_input=False, physical_sound=False, physical_game=False,
            fixture_device_only=True, passed=False, clean_exits=0,
            source_files=[], observations=[], captures=[], files=[])
        main = json.loads((self.output / "window-check.json").read_bytes())
        for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256"):
            require(main[key] == self.evidence[key], f"main proof {key} differs")
        repo = Path(__file__).resolve().parents[3]
        for name in SOURCE_FILES:
            data = (repo / name).read_bytes()
            pinned = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=repo)
            require(data == pinned, f"uncommitted proof source: {name}")
            self.evidence["source_files"].append(dict(file=name, sha256=sha256(data).hexdigest()))

    def wait(self, test, why, seconds=8, expected=None):
        self.waiting_for, self.expected = why, expected or {}
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            require(self.process is not None and self.process.poll() is None, f"child exited: {why}")
            if test():
                return
            time.sleep(.025)
        raise AssertionError(f"timeout: {why}")

    def metric(self, key, part=0):
        return self.ui.message(self.hwnd, 0x8152, key, part)

    def sound(self, key):
        return self.ui.message(self.hwnd, 0x8153, key)

    def key(self, key):
        self.ui.message(self.hwnd, 0x100, key, 1)
        self.ui.message(self.hwnd, 0x101, key, 1 | (1 << 30) | (1 << 31))

    def click(self, x, y):
        point = x | (y << 16)
        self.ui.message(self.hwnd, 0x200, 0, point)
        self.ui.message(self.hwnd, 0x201, 1, point)
        self.ui.message(self.hwnd, 0x202, 0, point)

    def resize(self, width=880, height=520):
        client, outer = W.RECT(), W.RECT()
        require(self.ui.get_client(self.hwnd, C.byref(client)) and self.ui.get_rect(self.hwnd, C.byref(outer)), "missing client")
        require(self.ui.set_pos(self.hwnd, 0, 20, 20,
            width + outer.right - outer.left - client.right,
            height + outer.bottom - outer.top - client.bottom, 0x40), "cannot size native window")
        def sized():
            value = W.RECT()
            return self.ui.get_client(self.hwnd, C.byref(value)) and (value.right, value.bottom) == (width, height)
        self.wait(sized, "native settings geometry")
        require(self.ui.get_dpi(self.hwnd) == 96, "native proof expects CI 96 DPI")
        self.size = (width, height)

    def launch(self, work, profile, song=True):
        env = {key: value for key, value in os.environ.items() if not key.startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work / "LocalAppData"), PIANINO_DESKTOP_PROFILE=str(profile),
            PIANINO_LIBRARY_DIR=str(work / "Music"), PIANINO_OFFLINE_METADATA="1",
            PIANINO_DIRECT_CLIENT_FRAME=str(work / "direct.bgra"),
            PIANINO_CLIENT_FRAME=str(work / "submitted.bgra"))
        env.update(getattr(self, "extra_environment", {}))
        args = [str(self.exe), "--ci", "--extended-keys", str(self.bank)]
        if song:
            args.append(str(self.midi))
        self.process = subprocess.Popen(args, cwd=self.exe.parent, env=env,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "settings window creation", 20)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous owned Studio window")
        self.hwnd = windows[0]
        if song:
            self.wait(lambda: self.metric(695) == 3 and self.metric(697) == 1 and not self.metric(690), "initial document", 20)
        else:
            self.wait(lambda: self.metric(315) == 1, "empty studio")
        self.resize()
        self.work = work

    def observe(self, step, expected):
        self.wait(lambda: all(self.metric(int(k)) == v for k, v in expected.items()), step, expected=expected)
        values = {str(k): self.metric(k) for k in range(710, 723)}
        require(self.metric(0) == 0 and self.metric(43) == 0, f"unexpected playback at {step}")
        self.evidence["observations"].append(dict(step=step, values=values,
            sound_open=self.sound(80), sound_phase=self.sound(85), frame=0, audition=0))

    def failure_state(self):
        state = dict(step=self.waiting_for, expected={str(k): v for k, v in self.expected.items()},
            child_exit_code=self.process.poll() if self.process else None)
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                state.update(values={str(k): self.metric(k) for k in range(710, 723)},
                    frame=self.metric(0), audition=self.metric(43),
                    sound_open=self.sound(80), sound_phase=self.sound(85))
            except Exception as error:
                state["readback_error"] = f"{type(error).__name__}: {error}"
        return state

    def capture(self, name):
        direct, submitted = self.work / "direct.bgra", self.work / "submitted.bgra"
        direct.unlink(missing_ok=True)
        submitted.unlink(missing_ok=True)
        require(self.ui.message(self.hwnd, 0x815a) == 1, "native destination capture refused")
        raw = direct.read_bytes()
        require(raw == submitted.read_bytes(), "native destination differs from submitted frame")
        width, height = self.size
        require(len(raw) == width * height * 4, "native raster length differs")
        rgb = bytearray(width * height * 3)
        rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        require(len(colors) >= 8 and sum(v for c, v in colors.items() if max(c) > 150) >= 100,
                "blank settings frame")
        data = png_bytes(width, height, rgb)
        target = self.output / name
        require(not target.exists(), "duplicate settings capture")
        target.write_bytes(data)
        self.evidence["captures"].append(dict(file=name, width=width, height=height, dpi=96,
            sha256=sha256(data).hexdigest(), colors=len(colors),
            capture="WM_PRINTCLIENT/owned destination; exact submitted bytes"))

    def retain(self, path, name):
        data = path.read_bytes()
        (self.output / name).write_bytes(data)
        self.evidence["files"].append(dict(file=name, bytes=len(data), sha256=sha256(data).hexdigest()))

    def close(self):
        self.ui.message(self.hwnd, 0x10)
        require(self.process.wait(timeout=10) == 0, "settings child exit failed")
        self.evidence["clean_exits"] += 1
        self.process, self.hwnd = None, None

    def output_picker(self):
        self.key(0x77)  # F8, established local Sound action.
        self.wait(lambda: self.sound(80) == 1 and self.sound(81) == 0 and self.sound(94) > 0, "sound comparison preparation", 20)
        self.click(475, self.size[1] - 50)
        self.wait(lambda: self.metric(722) >= 0, "actual output picker")

    def run(self, work):
        profile = work / "LocalAppData/PianinoStudio/NeonPreview/desktop-settings.v1"
        self.launch(work, profile)
        baseline = {710:0, 711:0, 712:50, 713:45, 714:100, 715:245, 716:0, 717:65, 718:0}
        self.observe("defaults_no_activation", baseline)
        require(not profile.exists(), "loading created settings")
        self.key(0x24)  # Home opens the existing HUD editor.
        self.key(0x27)
        self.key(0xbb)
        self.key(0x22)
        self.key(0x52)
        self.observe("hud_draft", {710:1, 712:55, 714:105, 715:235, 716:1})
        self.capture("desktop-hud-draft.png")
        self.key(27)
        self.observe("hud_cancel", baseline)
        require(not profile.exists(), "HUD Cancel wrote a profile")
        self.key(0x24)
        self.key(0x27)
        self.key(0x52)
        self.key(13)
        self.observe("hud_saved", {710:0, 711:0, 712:55, 716:1, 717:65})
        require(decode(profile.read_bytes()) == dict(hud=[55,45,100,245,1], volume=65, endpoint=None), "HUD bytes differ")
        hud_only = profile.read_bytes()
        self.output_picker()
        self.key(0x27)
        self.key(0x52)
        self.observe("picker_remember_draft", {720:1, 722:1, 717:65, 718:0})
        self.key(27)
        self.observe("picker_cancel", {720:0, 722:-1, 717:65, 718:0})
        self.key(27)
        require(profile.read_bytes() == hud_only, "picker Cancel wrote settings")
        self.output_picker()
        self.key(0x27)
        self.key(0x52)
        self.capture("desktop-output-remember.png")
        self.key(13)
        self.key(0x28)
        self.key(0x28)
        stage = profile.with_name(profile.name + ".writing")
        stage.write_bytes(b"retained writer")
        self.key(13)
        self.observe("audio_save_refused", {720:1, 721:1, 717:65, 718:0})
        require(self.sound(80) == 1 and profile.read_bytes() == hud_only and stage.read_bytes() == b"retained writer", "refusal changed state or another writer")
        # Only this test removes its own known sentinel; application recovery
        # does not claim to delete or recognize an abandoned writer.
        stage.unlink()
        self.key(13)
        self.observe("audio_saved", {717:55, 718:1, 711:0, 712:55, 716:1})
        require(self.sound(80) == 0, "Apply did not leave Sound")
        wanted = dict(hud=[55,45,100,245,1], volume=55, endpoint="fixture-a")
        require(decode(profile.read_bytes()) == wanted, "saved sections differ")
        self.retain(profile, "desktop-settings-saved.v1")
        saved = profile.read_bytes()
        self.close()
        self.launch(work, profile)
        self.observe("same_profile_restart", {710:0, 711:0, 712:55, 716:1, 717:55, 718:1})
        digest = b"".join(struct.pack("<I", self.metric(723, i) & 0xffffffff) for i in range(8))
        require(digest == sha256(b"fixture-a").digest(), "restored endpoint ID differs")
        require(profile.read_bytes() == saved, "restart rewrote settings")
        self.key(0x24)
        self.key(0x27)
        stage.write_bytes(b"hud writer")
        self.key(13)
        self.observe("hud_save_refused", {710:1, 712:60, 719:1, 717:55, 718:1})
        require(profile.read_bytes() == saved, "refused HUD save changed audio/settings")
        stage.unlink()
        self.key(27)
        self.observe("hud_error_cancel", {710:0, 712:55, 716:1, 717:55, 718:1, 719:0})
        self.close()
        fresh = work / "SecondProfile/desktop-settings.v1"
        self.launch(work / "SecondProfile", fresh)
        self.observe("separate_profile_defaults", baseline)
        require(not fresh.exists(), "new profile inherited remembered settings")
        self.close()
        missing_id = b"remembered-disconnected-endpoint"
        missing_bytes = saved[:14] + struct.pack("<H", len(missing_id)) + saved[16:23] + missing_id
        profile.write_bytes(missing_bytes)
        self.launch(work, profile)
        self.observe("missing_endpoint_preserved", {711:0, 717:55, 718:1, 712:55, 716:1})
        digest = b"".join(struct.pack("<I", self.metric(723, i) & 0xffffffff) for i in range(8))
        require(digest == sha256(missing_id).digest(), "missing endpoint fell back to default")
        self.output_picker()
        self.observe("missing_endpoint_visible", {722:3, 717:55, 718:1, 720:0})
        self.capture("desktop-output-disconnected.png")
        self.key(27)
        self.key(27)
        require(profile.read_bytes() == missing_bytes, "viewing unavailable device changed settings")
        self.retain(profile, "desktop-settings-disconnected.v1")
        self.close()
        profile.write_bytes(b"future settings schema")
        self.launch(work, profile, song=False)
        self.observe("corrupt_profile_visible", {710:0, 711:0, 717:65, 718:0, 719:1})
        self.capture("desktop-settings-invalid-profile.png")
        require(profile.read_bytes() == b"future settings schema", "corrupt profile overwritten")
        self.retain(profile, "desktop-settings-corrupt.v1")
        self.close()
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
    work = tempfile.TemporaryDirectory(prefix="pianino-desktop-settings-")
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
        (proof.output / "desktop-settings-check.json").write_text(
            json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        work.cleanup()
    verify(proof.output, proof.exe, args.commit)


if __name__ == "__main__":
    main()
