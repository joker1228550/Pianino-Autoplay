#!/usr/bin/env python3
"""Native opt-in Workspace readback; never exercise physical game/audio.
The real application, UIA provider and WM_PRINTCLIENT are tested together.
This is a diagnostic of first-use routes, not acceptance of all eleven pages.
"""
import argparse
import ctypes as C
from hashlib import sha256
import json
from pathlib import Path
import tempfile
import time

from accessibility_fixture import files as library_fixture
from accessibility_window import Client
from desktop_settings_window import Proof as NativeProof
from browser_window import Win32
from browser_receipt import png_bytes
from accessibility_receipt import require, tree

PAGES = ("studio", "music", "midi", "notes", "import", "recognition",
         "preview", "training", "overlay", "settings", "help")
ACTIONS = ("auto", "assist", "window", "vocal", "register-current", "manual", "chords", "play-game",
           "output", "voice", "cable-test")
MODES = ("mode-auto", "mode-manual", "mode-chords")


class Proof(NativeProof):
    def __init__(self, exe, bank, midi, output, commit):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        self.output = Path(output).resolve()
        self.output.mkdir(parents=True, exist_ok=True)
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.waiting_for, self.expected = "initialization", {}
        self.started = time.monotonic()
        self.evidence = dict(schema="pianino.workspace.native.v1", commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            passed=False, clean_exits=0, commands=[], observations=[], captures=[],
            physical_game=False, physical_audio=False, complete_ui_acceptance=False)
        self.extra_environment = {"PIANINO_WORKSPACE_PREVIEW": "1",
                                  "PIANINO_CATALOG_OFFLINE": "1"}

    def snapshot(self, why, condition, transport_phase=None):
        latest = None
        def ready():
            nonlocal latest
            result = self.client.call(why, "snapshot", allow_error=True)
            if result.get("ok") is not True:
                return False
            latest = tree(result["result"], self.process.pid)
            return condition(latest)
        try:
            self.wait(ready, why, seconds=15)
        except BaseException:
            # Keep actual last native tree, including disabled controls and
            # reasons. Never replace a failed observation with a fixture.
            self.evidence["last_native_tree"] = latest
            raise
        frame, audition, phase = self.metric(0), self.metric(43), self.metric(979)
        require(audition == 0, "navigation unexpectedly started an audition")
        if transport_phase is None:
            require(frame == 0, "navigation unexpectedly started local playback")
        else:
            require(phase == transport_phase and 0 <= frame <= self.metric(316),
                    "explicit transport observation has unexpected phase or clock")
        self.evidence["observations"].append(dict(step=why,
            navigation={p: latest["workspace."+p]["help"] for p in PAGES
                        if "workspace."+p in latest}, frame=frame, audition=audition,
            phase=phase, run_id=self.metric(741)))
        return latest

    def invoke(self, ident):
        self.client.call("invoke " + ident, "invoke", id=ident)

    def game(self, key):
        return self.ui.message(self.hwnd, 0x8153, key)

    def fixture_clipboard(self, text):
        # Only the isolated Windows CI desktop: no host/user clipboard.
        user = C.WinDLL("user32", use_last_error=True)
        kernel = C.WinDLL("kernel32", use_last_error=True)
        user.OpenClipboard.argtypes = [C.c_void_p]
        user.SetClipboardData.argtypes = [C.c_uint, C.c_void_p]
        user.SetClipboardData.restype = C.c_void_p
        kernel.GlobalAlloc.argtypes = [C.c_uint, C.c_size_t]
        kernel.GlobalAlloc.restype = C.c_void_p
        for name in ("GlobalLock", "GlobalUnlock", "GlobalFree"):
            getattr(kernel, name).argtypes = [C.c_void_p]
        kernel.GlobalLock.restype = C.c_void_p
        kernel.GlobalFree.restype = C.c_void_p
        data = text.encode("utf-16-le") + b"\x00\x00"
        block = kernel.GlobalAlloc(0x42, len(data))
        require(block, "fixture clipboard allocation failed")
        try:
            ptr = kernel.GlobalLock(block)
            require(ptr, "fixture clipboard lock failed")
            C.memmove(ptr, data, len(data))
            kernel.GlobalUnlock(block)
            self.wait(lambda: user.OpenClipboard(self.hwnd), "open fixture clipboard", seconds=3)
            try:
                require(user.EmptyClipboard(), "fixture clipboard clear failed")
                require(user.SetClipboardData(13, block), "fixture clipboard write failed")
                block = None
            finally:
                user.CloseClipboard()
        finally:
            if block:
                kernel.GlobalFree(block)

    def clean_import(self, work):
        drop = work / "drop"
        drop.mkdir(parents=True)
        valid = drop / "Этюд 🎵.mid"
        invalid = drop / "Ошибка.mid"
        original = self.midi.read_bytes()
        valid.write_bytes(original)
        invalid.write_bytes(b"not a MIDI file")
        self.extra_environment["PIANINO_DROP_DIR"] = str(drop)
        self.extra_environment["PIANINO_PAUSE_LOCAL_LOAD"] = valid.name
        vocal_fixture = Path(__file__).resolve().parents[2] / "fixtures/p09/synthetic.mp3"
        self.extra_environment["PIANINO_P09_VOCAL"] = str(vocal_fixture)
        vocal_before = vocal_fixture.read_bytes()
        profile = work / "LocalAppData/PianinoStudio/NeonPreview/desktop-settings.v1"
        self.launch(work, profile, song=False)
        self.resize(880, 520)
        self.ui.foreground(self.hwnd)
        self.client.call("bind clean Home", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.snapshot("clean Home exposes import", lambda n:
            self.metric(315) == 1 and n.get("workspace.import", {}).get("enabled"))
        self.capture("workspace-clean-home.png")
        self.invoke("workspace.import")
        self.snapshot("clean import opens", lambda n:
            n.get("workspace.import.midi", {}).get("enabled"))
        self.ui.message(self.hwnd, 0x8157, 3)
        self.snapshot("invalid MIDI returns to import", lambda n:
            self.metric(694) == 1 and self.metric(697) == 3 and
            self.metric(691) == 0 and self.metric(315) == 1 and
            n.get("workspace.import.midi", {}).get("enabled"))
        self.capture("workspace-import-error.png")
        self.ui.message(self.hwnd, 0x8157, 1)
        self.wait(lambda: self.ui.message(self.hwnd, 0x8152, 691, 1) == 1,
                  "actual decoder held", 15)
        self.key(27)
        self.snapshot("cancelled import returns without publishing", lambda n:
            self.metric(693) == 1 and self.metric(697) == 2 and
            self.metric(691) == 0 and self.metric(315) == 1 and
            n.get("workspace.import.midi", {}).get("enabled"))
        self.ui.message(self.hwnd, 0x8157, 1)
        self.wait(lambda: self.ui.message(self.hwnd, 0x8152, 691, 1) == 1,
                  "retry decoder held", 15)
        self.ui.message(self.hwnd, 0x8152, 690, 1)
        self.snapshot("retry publishes actual MIDI to Studio", lambda n:
            self.metric(692) == 1 and self.metric(697) == 1 and
            self.metric(691) == 0 and self.metric(315) == 0 and
            n.get("workspace.vocal", {}).get("enabled") and
            "workspace.import.midi" not in n)
        self.capture("workspace-import-retry.png")
        self.snapshot("loose MIDI offers explicit library registration", lambda n:
            n.get("workspace.register-current", {}).get("enabled") and
            self.metric(286) == 0 and "workspace.vocal-file" not in n)
        # The same file was already decoded. A different valid edition on disk
        # must not be registered as that open composition.
        replacement = bytes.fromhex("4d546864000000060000000100604d54726b0000000c00903c5060803c0000ff2f00")
        valid.write_bytes(replacement)
        self.invoke("workspace.register-current")
        self.snapshot("changed disk source refuses current registration", lambda n:
            self.metric(793) == 0 and self.metric(286) == 0 and
            "Файл или открытая редакция изменились" in n.get("studio.compact", {}).get("help", ""))
        valid.write_bytes(original)
        self.invoke("workspace.register-current")
        self.snapshot("same exact MIDI now admits vocal file route", lambda n:
            self.metric(286) > 0 and self.metric(791) == 1 and
            n.get("workspace.vocal-file", {}).get("enabled") and
            "workspace.register-current" not in n)
        require(self.metric(0) == 0 and self.metric(979) == 0 and self.game(141) == -1,
                "registration started playback or game input")
        self.capture("workspace-registered-current.png")
        registered_id = self.metric(286)
        self.invoke("workspace.vocal-file")
        self.snapshot("registered loose MIDI opens the real MP3 attachment", lambda n:
            self.game(130) == 1 and self.game(131) > 0 and self.game(140) == 0 and
            n.get("p09.save-track", {}).get("enabled"))
        require(self.game(132) == 0, "registration enabled the attached vocal implicitly")
        self.invoke("p09.enabled")
        self.wait(lambda: self.game(132) == 1, "explicit enable after registration")
        self.invoke("p09.save-track")
        self.wait(lambda: self.game(138) == 0, "saved binding after registration")
        self.invoke("p09.back")
        self.wait(lambda: self.game(129) == -1, "close registered MIDI settings")
        self.key(27)
        self.snapshot("registered edition reads its saved vocal", lambda n:
            self.metric(286) == registered_id and
            "Акапелла: Включена" in n.get("workspace.vocal", {}).get("help", "") and
            vocal_fixture.name in n.get("workspace.vocal-file", {}).get("help", ""))
        require(len(list((work / "Music/P09/vocals.v1").glob("*.pnv"))) == 1,
                "registration did not save exactly one vocal binding")
        require(self.metric(0) == 0 and self.metric(979) == 0 and self.game(141) != 1
                and self.game(153) != 1, "vocal setup started playback or game input")
        self.capture("workspace-registered-vocal.png")
        require(valid.read_bytes() == original and invalid.read_bytes() == b"not a MIDI file"
                and vocal_fixture.read_bytes() == vocal_before, "import altered input files")
        self.extra_environment.pop("PIANINO_P09_VOCAL")
        self.close()
        self.extra_environment.pop("PIANINO_DROP_DIR")
        self.extra_environment.pop("PIANINO_PAUSE_LOCAL_LOAD")

    def octave_import(self, work):
        drop = work / "drop"
        drop.mkdir(parents=True)
        midi = (b"MThd\0\0\0\x06\0\0\0\x01\0\x60"
                b"MTrk\0\0\0\x0c\0\x90\x3c\x50\x60\x80\x3c\0\0\xff\x2f\0")
        source = drop / "Этюд 🎵.mid"
        source.write_bytes(midi)
        settings = work / "midi-import-settings.v1"
        settings.write_bytes(b"PNMIMP1\0\0\x02")
        self.extra_environment["PIANINO_DROP_DIR"] = str(drop)
        self.extra_environment["PIANINO_MIDI_IMPORT_PROFILE"] = str(settings)
        profile = work / "LocalAppData/PianinoStudio/NeonPreview/desktop-settings.v1"
        self.launch(work, profile, song=False)
        self.resize(1440, 810)
        self.ui.foreground(self.hwnd)
        self.client.call("bind octave import", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.invoke("workspace.import")
        self.snapshot("octave import ready", lambda n:
            n.get("workspace.import.midi", {}).get("enabled"))
        self.ui.message(self.hwnd, 0x8157, 1)
        self.snapshot("actual minus-one octave and saved-party guard", lambda n:
            self.metric(692) == 1 and self.metric(697) == 1 and
            self.metric(71) == 48 and self.metric(74) == 1 and
            "−1 октава" in n.get("screen.status", {}).get("name", "") and
            "Сохраните" in n.get("workspace.vocal", {}).get("help", "") and
            n.get("workspace.vocal", {}).get("enabled") is False)
        self.capture("workspace-octave-minus-one.png")
        self.key(0x45)
        self.wait(lambda: self.metric(30) == 1, "open actual note editor")
        self.key(0x5a)
        self.wait(lambda: self.metric(71) == 60 and self.metric(74) == 0 and
                  self.metric(38) == 0, "undo actual import without altering MIDI")
        self.key(27)
        self.snapshot("undo restores zero and direct game configuration", lambda n:
            "Без переноса" in n.get("screen.status", {}).get("name", "") and
            n.get("workspace.vocal", {}).get("enabled"))
        # Redo the real edit and save from the visible first-level Studio.
        self.invoke("studio.source")
        self.wait(lambda: self.metric(30) == 1, "direct notes route")
        self.key(0x59)
        self.wait(lambda: self.metric(71) == 48 and self.metric(74) == 1, "redo octave")
        self.key(27)
        self.snapshot("direct save is available with dirty octave", lambda n:
            n.get("studio.save", {}).get("enabled") and
            n.get("workspace.vocal", {}).get("enabled") is False)
        target = source.with_suffix(".pianino")
        target.write_bytes(b"occupied project")
        self.client.call("invoke occupied direct save", "invoke", id="studio.save", allow_error=True)
        self.snapshot("occupied project refuses direct save", lambda n:
            "уже существует" in n.get("screen.status", {}).get("name", "") and
            n.get("studio.save", {}).get("enabled") and
            n.get("workspace.vocal", {}).get("enabled") is False)
        require(target.read_bytes() == b"occupied project", "direct save overwrote another project")
        target.unlink()
        self.invoke("studio.save")
        self.snapshot("direct save retains actual octave and enables game setup", lambda n:
            target.is_file() and self.metric(71) == 48 and
            n.get("studio.save", {}).get("enabled") is False and
            n.get("workspace.vocal", {}).get("enabled"))
        saved = target.read_bytes()
        self.snapshot("saved arrangement can be registered without reopening", lambda n:
            n.get("workspace.register-current", {}).get("enabled") and self.metric(286) == 0)
        self.invoke("workspace.register-current")
        self.snapshot("saved project gets exact library identity, not the original MIDI", lambda n:
            self.metric(286) > 0 and self.metric(791) == 1 and
            self.metric(71) == 48 and n.get("workspace.vocal-file", {}).get("enabled"))
        registered_id = self.metric(286)
        index = work / "Music/music.pnlib"
        registered = index.read_bytes()
        require(sha256(saved).digest() in registered and sha256(midi).digest() not in registered,
                "library identity is not the entire saved project")
        self.capture("workspace-registered-saved-octave.png")
        require(target.read_bytes() == saved and source.read_bytes() == midi and
                settings.read_bytes() == b"PNMIMP1\0\0\x02",
                "saved project registration modified input or settings")
        self.close()
        original_midi = self.midi
        self.midi = target
        try:
            self.launch(work, profile)
        finally:
            self.midi = original_midi
        self.resize(1440, 810)
        self.ui.foreground(self.hwnd)
        self.client.call("bind saved octave", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.snapshot("reopen actual saved project without applying defaults twice", lambda n:
            self.metric(71) == 48 and self.metric(74) == 1 and
            n.get("studio.save", {}).get("enabled") is False and
            n.get("workspace.vocal", {}).get("enabled"))
        require(target.read_bytes() == saved and source.read_bytes() == midi,
                "reopen modified saved arrangement or source")
        self.invoke("workspace.register-current")
        self.snapshot("reopened saved project reuses its exact registered ID", lambda n:
            self.metric(286) == registered_id and self.metric(791) == 1 and
            self.metric(71) == 48 and n.get("workspace.vocal-file", {}).get("enabled"))
        require(index.read_bytes() == registered and target.read_bytes() == saved and
                source.read_bytes() == midi, "repeat registration rewrote an unchanged edition")
        self.close()
        self.extra_environment.pop("PIANINO_DROP_DIR")
        self.extra_environment.pop("PIANINO_MIDI_IMPORT_PROFILE")

    def cover_pixels(self, tree, expected, label):
        self.capture(label + ".png")
        root = tree["pianino.studio"]["bounds"]
        x, y, width, height = tree["studio.cover"]["bounds"]
        cx = int(x - root[0] + width / 2)
        cy = int(y - root[1] + height / 2)
        frame = (self.work / "direct.bgra").read_bytes()
        require(0 <= cx < self.size[0] and 0 <= cy < self.size[1],
                "cover sample is outside actual client")
        at = (cy * self.size[0] + cx) * 4
        rgb = tuple(frame[at:at+3][::-1])
        if expected is None:
            require(rgb != (229, 78, 45), "previous song cover leaked into hidden cover")
        else:
            require(all(abs(a-b) <= 2 for a, b in zip(rgb, expected)),
                    "actual cover pixels do not match the saved PNG: " + str(rgb))
        self.evidence.setdefault("cover_pixels", []).append(dict(step=label, rgb=rgb))

    def run(self, work):
        # This expanded suite now contains many more real owner actions.
        # Use the already supported finite managed-client budget, not an
        # unbounded retry or a longer deadline for any individual command.
        self.client = Client(self.output, self.evidence, startup_timeout=45, command_limit=8192)
        self.clean_import(work / "clean")
        self.octave_import(work / "octave")
        fixtures = library_fixture(workspace=True)
        for relative, data in fixtures.items():
            path = work / "Music" / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        songs = [data for relative, data in fixtures.items() if relative.endswith(".mid")]
        cover_dir = work / "Music/pn-covers"
        cover_dir.mkdir()
        covers = {}
        for ident, mode in ((1, 1), (2, 2)):
            digest = sha256(songs[ident-1]).digest()
            body = b"PNCOVER1" + ident.to_bytes(8, "little") + digest + bytes((mode,))
            if mode == 1:
                body += png_bytes(32, 32, bytes((229, 78, 45)) * (32 * 32))
            path = cover_dir / (str(ident) + "-" + digest.hex() + ".pncover")
            covers[path] = body + sha256(body).digest()
            path.write_bytes(covers[path])
        index = work / "Music/music.pnlib"
        original = index.read_bytes()
        midi_before = self.midi.read_bytes()
        profile = work / "LocalAppData/PianinoStudio/NeonPreview/desktop-settings.v1"
        vocal_fixture = Path(__file__).resolve().parents[2] / "fixtures/p09/synthetic.mp3"
        self.extra_environment["PIANINO_P09_VOCAL"] = str(vocal_fixture)
        vocal_before = vocal_fixture.read_bytes()
        self.launch(work, profile)
        self.resize(1440, 810)
        self.ui.foreground(self.hwnd)
        self.client.call("bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        studio = self.snapshot("wide studio with real sidebar count", lambda n:
            all("workspace."+p in n for p in PAGES + ACTIONS)
            and "48" in n["workspace.music"]["help"]
            and n["workspace.vocal"]["enabled"])
        # UIA hit test verifies the offset mapping on a real displayed control.
        for ident in ("workspace.midi", "workspace.vocal", "workspace.window"):
            x, y, w, h = studio[ident]["bounds"]
            require(w > 0 and h > 0, f"missing bounds: {ident}")
            result = self.client.call("hit " + ident, "point", x=x+w/2, y=y+h/2)
            require(result["result"]["automation_id"] == ident, "UIA hit target differs")
        # The persistent rail is one window-owned set of commands, not
        # eleven new COM providers on each central page change.
        rail_ids = {p: studio["workspace."+p]["runtime_id"] for p in PAGES}
        common_ids = ("studio.play", "studio.pause", "studio.stop", "studio.volume", "studio.seek")
        transport_ids = {p: studio[p]["runtime_id"] for p in common_ids}
        lifetime_before = {str(k): self.metric(k) for k in range(984, 990)}
        self.invoke("workspace.preview")
        preview = self.snapshot("first native Preview authority", lambda n:
            n.get("workspace.preview.sound", {}).get("enabled"))
        card_id = preview["workspace.preview.sound"]["runtime_id"]
        self.invoke("workspace.help")
        help_page = self.snapshot("native Help authority", lambda n:
            n.get("workspace.help.instructions", {}).get("enabled"))
        self.invoke("workspace.preview")
        again = self.snapshot("reopened native Preview authority", lambda n:
            n.get("workspace.preview.sound", {}).get("enabled"))
        require(again["workspace.preview.sound"]["runtime_id"] != card_id,
                "page-specific control retained a stale owner identity")
        self.invoke("workspace.studio")
        returned = self.snapshot("stable native rail returns to Studio", lambda n:
            n.get("workspace.vocal", {}).get("enabled"))
        for nodes in (preview, help_page, again, returned):
            require(all(nodes["workspace."+p]["runtime_id"] == rail_ids[p] for p in PAGES),
                    "persistent rail was replaced during a central page transition")
            require(all(nodes[p]["runtime_id"] == transport_ids[p] for p in common_ids),
                    "same ordinary player lost its common transport identity")
        require(preview["workspace.notifications"]["runtime_id"] ==
                help_page["workspace.notifications"]["runtime_id"] ==
                again["workspace.notifications"]["runtime_id"] and
                "workspace.notifications" not in returned,
                "common notification identity was replaced or leaked into an absent route")
        self.evidence["common_authority"] = dict(
            same_player_controls=len(common_ids), transitions=4, stable=True,
            notification_transitions=2, full_T34_accepted=False)
        self.evidence["rail_authority"] = dict(
            persistent_routes=len(rail_ids), transitions=4, stable_native_ids=True,
            card_retired=True, before=lifetime_before,
            after={str(k): self.metric(k) for k in range(984, 990)},
            full_T34_accepted=False)
        self.snapshot("unlinked Studio explains saved vocal and target state", lambda n:
            n["workspace.register-current"]["enabled"] and
            "workspace.vocal-file" not in n and
            "Вне библиотеки" in n["workspace.vocal"]["help"] and
            "не проверены" in n["workspace.play-game"]["help"] and
            "Микрофон:" in n["workspace.vocal"]["help"])
        self.snapshot("saved octave of visible unopened library item", lambda n:
            "Без переноса" in n.get("studio.compact.song.1", {}).get("help", ""))
        require(self.metric(286) == 0, "metadata scan opened a library song")
        self.capture("workspace-studio-1440.png")
        self.invoke("studio.keys")
        self.snapshot("actual keyboard view", lambda n: self.metric(1053) == 1 and
            "включены" in n["studio.keys"]["help"])
        self.capture("workspace-studio-keys.png")
        self.invoke("studio.source")
        self.snapshot("Notes returns from keyboard view without opening the editor", lambda n:
            self.metric(1053) == 0 and self.metric(30) == 0 and n["studio.wave"]["enabled"])
        self.invoke("studio.wave")
        wave = self.snapshot("measured PCM of current player", lambda n:
            self.metric(1053) == 2 and 1 <= self.metric(1054) <= 512 and
            self.metric(1055) == self.metric(316) and self.metric(1056) > 0 and
            "PCM" in n["studio.wave.result"]["help"])
        self.capture("workspace-studio-wave.png")
        require(self.metric(286) == 0, "waveform changed selected source")
        submitted, reused = self.metric(1057), self.metric(1058)
        envelope = tuple(self.metric(k) for k in (1054, 1055, 1056))
        require(submitted == 1 and reused == 0 and self.metric(1059) == 1,
                "first waveform did not measure exactly one source")
        # Use the actual UIA graph bounds in client pixels, not a mock geometry.
        root = wave["pianino.studio"]["bounds"]
        x, y, width, height = wave["studio.wave.result"]["bounds"]
        left, top = int(x - root[0]), int(y - root[1])
        cy = top + int(height / 2)
        duration, phase = self.metric(316), self.metric(979)
        require(width > 2 and height > 2 and duration > 1, "missing seekable graph")
        self.click(left + int(width) - 1, cy)
        self.wait(lambda: self.metric(0) == duration - 1, "graph right edge selects last frame")
        self.click(left + int(width / 2), cy)
        self.wait(lambda: abs(self.metric(0) - duration / 2) < duration * .02,
                  "graph midpoint selects source midpoint")
        self.click(left, cy)
        self.snapshot("wave seek preserves idle playback and source", lambda n:
            self.metric(0) == 0 and self.metric(979) == phase and self.metric(286) == 0 and
            self.metric(1053) == 2 and n.get("studio.seek", {}).get("focused"))
        self.invoke("studio.source")
        self.snapshot("Notes closes wave without replacing composition", lambda n:
            self.metric(1053) == 0 and "studio.wave.result" not in n and
            self.metric(1054) == 0 and self.metric(1059) == 1)
        for _ in range(3):
            self.invoke("studio.wave")
            self.snapshot("same exact source reuses completed PCM", lambda n:
                self.metric(1053) == 2 and
                tuple(self.metric(k) for k in (1054, 1055, 1056)) == envelope and
                self.metric(1057) == submitted and self.metric(1059) == 1)
            self.invoke("studio.keys")
            self.snapshot("keyboard view retains only the completed cache", lambda n:
                self.metric(1053) == 1 and self.metric(1054) == 0 and self.metric(1059) == 1)
        require(self.metric(1058) == reused + 3, "wave reopen did not reuse each completed envelope")
        self.invoke("studio.source")
        self.snapshot("notes return retains the exact cache", lambda n:
            self.metric(1053) == 0 and self.metric(1059) == 1)
        self.client.call("focus direct Notes", "focus", id="studio.source")
        self.snapshot("focus on direct score toolbar", lambda n:
            n.get("studio.source", {}).get("focused"))
        for control in ("studio.keys", "studio.wave", "studio.tracks"):
            self.key(9)
            self.snapshot("Tab moves to "+control, lambda n:
                n.get(control, {}).get("focused"))
        self.key(13)
        self.snapshot("Enter opens actual track mixer", lambda n: self.metric(64) == 1)
        self.capture("workspace-direct-tracks.png")
        self.key(27)
        self.key(27)
        self.snapshot("track cancel returns without modifying source", lambda n:
            n.get("studio.editor", {}).get("enabled") and self.metric(64) == 0)
        self.invoke("studio.editor")
        self.snapshot("direct editor opens real piano roll", lambda n:
            n.get("roll.surface", {}).get("enabled") and "roll.cancel" in n)
        self.capture("workspace-direct-editor.png")
        self.invoke("roll.cancel")
        self.snapshot("roll cancel returns to original note card", lambda n:
            "roll.surface" not in n and self.metric(30) == 2)
        self.key(27)
        self.wait(lambda: self.metric(30) == 1, "cancel untouched note draft")
        self.key(27)
        self.snapshot("editor cancel returns to same Studio", lambda n:
            n.get("studio.tracks", {}).get("enabled") and self.metric(286) == 0)
        self.client.call("focus native navigation", "focus", id="workspace.music")
        self.snapshot("real sidebar keyboard focus", lambda n: n["workspace.music"]["focused"])
        self.key(9)
        self.snapshot("Tab moves to the next enabled sidebar destination", lambda n:
            n["workspace.midi"]["focused"])
        self.key(13)
        self.snapshot("Enter invokes focused native sidebar destination", lambda n:
            not n["workspace.midi"]["enabled"] and n["workspace.studio"]["enabled"])
        self.invoke("workspace.studio")
        self.snapshot("return from keyboard navigation", lambda n:
            n.get("workspace.vocal", {}).get("enabled"))
        # No UIA SetFocus or hidden shortcut is required to enter the rail.
        self.key(9)
        self.snapshot("plain Tab enters ordinary Studio navigation", lambda n:
            n.get("workspace.music", {}).get("focused"))
        self.key(0x28)
        self.snapshot("Down moves to next enabled sidebar destination", lambda n:
            n.get("workspace.midi", {}).get("focused"))
        self.key(0x26)
        self.snapshot("Up returns to music without opening another page", lambda n:
            n.get("workspace.music", {}).get("focused") and "studio.compact" in n)
        self.capture("workspace-keyboard-navigation.png")
        self.key(13)
        self.snapshot("Enter opens the real Music section from plain Tab", lambda n:
            not n["workspace.music"]["enabled"] and n["workspace.studio"]["enabled"])
        self.invoke("workspace.studio")
        self.snapshot("plain keyboard route retains current edition", lambda n:
            n.get("workspace.vocal", {}).get("enabled") and self.metric(286) == 0)
        self.invoke("studio.compact.favorites")
        self.snapshot("empty real favorites filter", lambda n:
            n["studio.compact.favorites"]["help"] == "Активный фильтр" and
            not any(key.startswith("studio.compact.song.") for key in n))
        require(self.metric(791) == 0, "fixture has no favorite songs")
        self.invoke("studio.compact.all")
        self.snapshot("restore full list", lambda n:
            n["studio.compact.all"]["help"] == "Активный фильтр" and
            "studio.compact.song.1" in n)
        require(self.metric(791) == 48, "full fixture library restored")
        self.invoke("studio.compact.search")
        self.snapshot("direct search", lambda n: self.metric(795) == 1 and
            n.get("studio.compact.editor.value", {}).get("enabled"))
        self.client.call("enter exact search", "set-value",
                         id="studio.compact.editor.value", text="Прокрутка завершающая")
        self.invoke("studio.compact.editor.accept")
        self.snapshot("one real search result", lambda n:
            self.metric(791) == 1 and n.get("studio.compact.clear-search", {}).get("enabled"))
        self.snapshot("filtered offscreen song obtains its own verified saved octave", lambda n:
            "Без переноса" in n.get("studio.compact.song.48", {}).get("help", ""))
        require(self.metric(286) == 0, "filtered metadata scan changed the open MIDI")
        self.invoke("studio.compact.clear-search")
        self.snapshot("clear query restores all songs", lambda n:
            self.metric(791) == 48 and
            n.get("studio.compact.clear-search", {}).get("enabled") is False)
        self.invoke("workspace.music")
        self.snapshot("library section and direct return", lambda n:
            not n["workspace.music"]["enabled"] and n["workspace.studio"]["enabled"])
        self.capture("workspace-music.png")
        self.invoke("workspace.studio")
        self.snapshot("return from library without changing party", lambda n:
            n.get("workspace.vocal", {}).get("enabled"))
        self.invoke("workspace.preview")
        self.snapshot("preview hub has four actual routes", lambda n:
            all(n.get("workspace.preview."+p, {}).get("enabled") for p in
                ("sound", "midi-input", "audio-diagnostics", "back")))
        self.capture("workspace-preview-hub.png")
        self.key(9)
        self.snapshot("plain Tab reaches the sidebar from a tool landing", lambda n:
            n.get("workspace.studio", {}).get("focused") and
            n.get("workspace.preview.manual", {}).get("enabled"))
        self.key(13)
        self.snapshot("keyboard returns from Preview without starting audio", lambda n:
            n.get("workspace.vocal", {}).get("enabled") and self.metric(286) == 0)
        self.invoke("workspace.preview")
        self.snapshot("Preview retained after keyboard return", lambda n:
            n.get("workspace.preview.sound", {}).get("enabled"))
        # Real landing controls share their displayed geometry with pointer
        # routing and use the same current player as Studio.
        controls = self.snapshot("hub exposes current transport", lambda n:
            all(n.get("studio."+part, {}).get("enabled")
                for part in ("play", "seek", "volume")))
        volume_before = self.metric(717)
        root = controls["pianino.studio"]["bounds"]
        x, y, w, h = controls["studio.volume"]["bounds"]
        require(w > 2 and h > 2, "missing hub volume target")
        self.click(int(x - root[0] + w / 2), int(y - root[1] + h / 2))
        self.wait(lambda: 45 <= self.metric(717) <= 55, "hub pointer adjusts actual volume")
        self.client.call("restore real volume", "range", id="studio.volume", number=volume_before)
        self.snapshot("hub UIA volume uses same player", lambda n: self.metric(717) == volume_before)
        self.client.call("focus real hub seek", "focus", id="studio.seek")
        self.key(0x23)
        self.wait(lambda: self.metric(0) == self.metric(316) - 1,
                  "hub focused End selects last frame")
        self.key(0x24)
        self.snapshot("hub focused Home seeks without opening HUD", lambda n:
            self.metric(0) == 0 and self.metric(710) == 0 and
            n.get("studio.seek", {}).get("focused"))
        # The current player remains the only audio owner in safe tool hubs.
        self.invoke("studio.play")
        self.snapshot("local transport starts inside the native hub", lambda n:
            self.metric(979) == 2 and n.get("studio.pause", {}).get("enabled") and
            n.get("workspace.preview.midi-input", {}).get("enabled") is False and
            self.metric(0) > 0, transport_phase=2)
        run_id = self.metric(741)
        require(run_id > 0, "playing hub has no real player generation")
        self.invoke("workspace.help")
        self.snapshot("local playback survives navigation to help", lambda n:
            self.metric(979) == 2 and self.metric(741) == run_id and
            "workspace.help.instructions" in n and
            n.get("workspace.help.instructions", {}).get("enabled") is False and
            n.get("workspace.settings", {}).get("enabled") is False and
            "Остановите прослушивание" in n["workspace.help.instructions"]["help"],
            transport_phase=2)
        self.invoke("studio.pause")
        self.snapshot("pause remains available in another hub", lambda n:
            self.metric(979) == 3 and self.metric(741) == run_id and
            n.get("studio.pause", {}).get("enabled"), transport_phase=3)
        paused_frame = self.metric(0)
        for page, child in (("import", "midi"), ("recognition", "queue"),
                            ("training", "assist"), ("overlay", "edit"), ("help", "instructions")):
            self.invoke("workspace." + page)
            self.snapshot("paused transport retained in " + page, lambda n:
                self.metric(979) == 3 and self.metric(741) == run_id and
                self.metric(0) == paused_frame and
                n.get("studio.stop", {}).get("enabled") and
                n.get("workspace." + page + "." + child, {}).get("enabled") is False and
                n.get("workspace.notifications", {}).get("enabled"),
                transport_phase=3)
        self.invoke("workspace.notifications")
        notice = lambda key: self.ui.message(self.hwnd, 0x8162, key)
        self.wait(lambda: notice(6) == 1 and notice(2) != 0,
                  "real notification center opens over paused help")
        self.ui.message(notice(2), 0x10)
        self.wait(lambda: notice(6) == 0, "notification center closes")
        self.ui.foreground(self.hwnd)
        self.snapshot("notification center retains paused source and help", lambda n:
            self.metric(979) == 3 and self.metric(741) == run_id and
            self.metric(0) == paused_frame and "workspace.help.instructions" in n,
            transport_phase=3)
        self.key(27)
        self.snapshot("Escape returns to Studio without replacing paused player", lambda n:
            self.metric(979) == 3 and self.metric(741) == run_id and
            self.metric(0) == paused_frame and "studio.compact" in n, transport_phase=3)
        self.invoke("workspace.preview")
        self.snapshot("paused player is retained in Preview", lambda n:
            self.metric(979) == 3 and self.metric(741) == run_id and
            self.metric(0) == paused_frame and n.get("studio.stop", {}).get("enabled"),
            transport_phase=3)
        self.key(0x73)
        self.snapshot("configured Stop works inside a tool hub", lambda n:
            self.metric(979) == 4 and self.metric(0) == 0 and
            n.get("workspace.preview.midi-input", {}).get("enabled"))
        self.capture("workspace-preview-transport.png")
        bell = self.snapshot("idle hub exposes real notification bell", lambda n:
            n.get("workspace.notifications", {}).get("enabled"))
        root = bell["pianino.studio"]["bounds"]
        x, y, w, h = bell["workspace.notifications"]["bounds"]
        self.click(int(x - root[0] + w / 2), int(y - root[1] + h / 2))
        self.wait(lambda: notice(6) == 1, "pointer opens the same notification owner")
        self.ui.message(notice(2), 0x10)
        self.wait(lambda: notice(6) == 0, "pointer-opened center closes")
        self.ui.foreground(self.hwnd)
        self.snapshot("notification close returns to preview", lambda n:
            n.get("workspace.preview.midi-input", {}).get("enabled") and
            self.metric(979) == 4)
        self.invoke("workspace.preview.midi-input")
        self.wait(lambda: self.ui.message(self.hwnd, 0x8153, 60) == 1, "actual MIDI input setup")
        self.capture("workspace-midi-input.png")
        self.key(27)
        self.snapshot("MIDI input cancel returns without recording", lambda n:
            n.get("workspace.preview", {}).get("enabled"))
        self.invoke("workspace.preview")
        self.invoke("workspace.preview.sound")
        self.snapshot("sound section", lambda n:
            "sound.cancel" in n and "sound.variant-a" in n and "sound.export" in n)
        self.capture("workspace-preview.png")
        # Sound analysis may still own a worker. Its Back remains explicit
        # and the persistent Studio route must appear once work has settled.
        self.snapshot("idle preview allows direct Studio return", lambda n:
            n["workspace.studio"]["enabled"])
        self.invoke("workspace.studio")
        self.snapshot("return from preview", lambda n: n.get("workspace.vocal", {}).get("enabled"))
        self.resize(1280, 720)
        self.snapshot("1280 workspace reflow", lambda n: all("workspace."+p in n for p in PAGES+ACTIONS))
        self.capture("workspace-studio-1280.png")
        self.resize(880, 520)
        compact = self.snapshot("minimum supported workspace keeps navigation and game routes", lambda n:
            all("workspace."+p in n for p in PAGES+ACTIONS) and
            all("studio.compact."+p in n for p in ("all", "favorites", "search", "clear-search", "queue")))
        for ident in ("workspace.help", "workspace.play-game", "studio.compact.search",
                      "studio.compact.clear-search"):
            x, y, w, h = compact[ident]["bounds"]
            require(w > 0 and h > 0, "missing compact target")
            result = self.client.call("compact hit "+ident, "point", x=x+w/2, y=y+h/2)
            require(result["result"]["automation_id"] == ident, "compact hit target differs")
        self.capture("workspace-studio-880.png")
        self.invoke("workspace.import")
        self.snapshot("compact import remains reachable", lambda n:
            n.get("workspace.import.midi", {}).get("enabled"))
        self.capture("workspace-import-880.png")
        self.invoke("workspace.import.back")
        self.snapshot("compact import back", lambda n:
            n.get("workspace.vocal", {}).get("enabled"))
        self.resize(1440, 810)
        self.invoke("workspace.import")
        self.snapshot("native import landing with actual routes", lambda n:
            all("workspace.import."+name in n for name in
                ("midi","files","folder","notes","midi-catalog","paste-link","new","settings","profile","back")) and
            n["workspace.import.midi"]["enabled"] and
            not n["workspace.import.profile"]["enabled"])
        self.capture("workspace-import.png")
        identity = self.metric(286)
        try:
            self.fixture_clipboard("https://virtualpiano.net.evil.invalid/music-sheet/hello/")
            self.invoke("workspace.import.paste-link")
            self.snapshot("invalid pasted score stays in import", lambda n:
                n.get("workspace.import.paste-link", {}).get("enabled") and
                "Нужна ссылка на композицию" in n.get("screen.status", {}).get("name", ""))
            require(self.metric(286) == identity, "rejected URL changed song")
            for url, page in [
                ("https://virtualpiano.net/music-sheet/pianino-fixture/", "notes"),
                ("https://onlinesequencer.net/12345", "midi"),
            ]:
                self.fixture_clipboard(url)
                self.invoke("workspace.import.paste-link")
                self.snapshot("validated clipboard score route " + page, lambda n:
                    not n["workspace."+page]["enabled"] and
                    n["workspace.import"]["enabled"] and
                    "Переход проверен" in n.get("screen.status", {}).get("name", ""))
                require(self.metric(286) == identity, "pasted URL changed song")
                self.invoke("workspace.import")
                self.snapshot("return after link handoff", lambda n:
                    n.get("workspace.import.paste-link", {}).get("enabled"))
        finally:
            self.fixture_clipboard("")
        self.invoke("workspace.import.midi-catalog")
        self.snapshot("direct MIDI search route from import", lambda n:
            not n["workspace.midi"]["enabled"] and n["workspace.import"]["enabled"])
        self.invoke("workspace.import")
        self.snapshot("return from direct MIDI search", lambda n:
            n.get("workspace.import.notes", {}).get("enabled"))
        self.invoke("workspace.import.notes")
        self.snapshot("import notes opens existing note catalog", lambda n:
            not n["workspace.notes"]["enabled"] and n["workspace.import"]["enabled"])
        self.invoke("workspace.import")
        self.snapshot("return to native import landing", lambda n:
            n.get("workspace.import.midi", {}).get("enabled"))
        self.invoke("workspace.import.back")
        self.snapshot("cancel import landing leaves ordinary composition unchanged", lambda n:
            n.get("workspace.vocal", {}).get("enabled"))
        self.invoke("workspace.midi")
        self.snapshot("MIDI catalog route", lambda n:
            not n["workspace.midi"]["enabled"] and n["workspace.notes"]["enabled"])
        self.capture("workspace-midi.png")
        self.invoke("workspace.notes")
        self.snapshot("notes catalog route", lambda n:
            not n["workspace.notes"]["enabled"] and n["workspace.help"]["enabled"])
        self.capture("workspace-notes.png")
        self.invoke("workspace.help")
        self.snapshot("help hub exposes real destinations", lambda n:
            all(n.get("workspace.help."+p, {}).get("enabled") for p in
                ("instructions", "diagnostics", "sources", "back")))
        self.capture("workspace-help.png")
        self.invoke("workspace.help.instructions")
        self.wait(lambda: bool(self.ui.find(self.process, "Pianino.Neon.Help")), "real help window")
        dialog = self.ui.find(self.process, "Pianino.Neon.Help")[0]
        self.ui.message(dialog, 0x10)
        self.wait(lambda: not self.ui.find(self.process, "Pianino.Neon.Help"), "help window dismissed")
        self.ui.foreground(self.hwnd)
        self.snapshot("help owner returns to the same hub", lambda n:
            n.get("workspace.help.sources", {}).get("enabled"))
        self.invoke("workspace.help.sources")
        self.snapshot("sources route", lambda n:
            not n["workspace.help"]["enabled"] and n["workspace.studio"]["enabled"])
        self.capture("workspace-sources.png")
        self.invoke("workspace.studio")
        self.snapshot("return to the same composition", lambda n: n.get("workspace.vocal",{}).get("enabled"))
        self.invoke("workspace.training")
        self.snapshot("training hub has explicit local routes", lambda n:
            all(n.get("workspace.training."+p, {}).get("enabled") for p in
                ("assist", "calibration", "guide", "back")))
        self.capture("workspace-training-hub.png")
        self.invoke("workspace.training.calibration")
        self.wait(lambda: self.metric(50) != 0, "actual calibration owner")
        self.capture("workspace-training-calibration.png")
        self.key(27)
        self.snapshot("cancel calibration returns to unchanged Studio", lambda n:
            n.get("workspace.vocal", {}).get("enabled"))
        self.invoke("workspace.training")
        self.invoke("workspace.training.assist")
        self.snapshot("training Assist opens actual level choice", lambda n:
            n.get("workspace.assist.level.beginner", {}).get("enabled"))
        self.invoke("workspace.assist.cancel")
        self.snapshot("cancel Assist returns to Studio", lambda n:
            n.get("workspace.vocal", {}).get("enabled"))
        self.client.call("direct window picker refuses CI target", "invoke",
                         id="workspace.window", allow_error=True)
        self.snapshot("CI target selection has no preparation or input owner", lambda n:
            "автоматическом тесте" in n.get("screen.status", {}).get("name", "") and
            "Окно игры не выбрано" in n["workspace.window"]["help"] and
            self.game(129) == -1 and self.game(141) == -1)
        self.capture("workspace-target-no-game.png")
        self.invoke("workspace.play-game")
        self.snapshot("separate game readiness page", lambda n: "p09.target" in n and "p09.arm-midi" in n)
        require(self.game(129) == 2 and self.game(141) == 0 and self.game(153) == 0,
                "readiness route selected or armed an actual game")
        self.capture("workspace-target.png")
        self.invoke("p09.back")
        self.snapshot("target back to P09 settings", lambda n: all("p09."+p in n for p in MODES))
        self.invoke("p09.back")
        self.wait(lambda: self.game(129) == -1, "close P09")
        self.key(27)
        self.snapshot("return from preparation", lambda n: n.get("workspace.vocal",{}).get("enabled"))
        self.invoke("workspace.vocal")
        self.snapshot("direct vocal settings", lambda n:
            all("p09."+p in n for p in MODES+("target","cable-test","vocal","voice","attach")))
        self.capture("workspace-vocal.png")
        original_voice = self.game(152)
        for mode in ("mode-manual", "mode-chords", "mode-auto"):
            self.invoke("p09."+mode)
            self.snapshot("explicit "+mode, lambda n:
                "выбран" in n["p09."+mode]["name"] and
                all("выбран" not in n["p09."+other]["name"] for other in MODES if other != mode))
        require(self.game(141) == 0 and self.game(153) == 0, "mode selected or armed a game")
        self.invoke("p09.back")
        self.wait(lambda: self.game(129) == -1, "close settings")
        self.key(27)
        self.snapshot("studio after modes", lambda n: n.get("workspace.vocal",{}).get("enabled"))
        self.invoke("workspace.chords")
        self.snapshot("direct game chord draft is distinct from local Assist", lambda n:
            "выбран" in n.get("p09.mode-chords", {}).get("name", "") and
            "выбран" not in n["p09.mode-auto"]["name"] and self.game(139) == 1 and
            n.get("p09.save-profile", {}).get("enabled"))
        require(self.game(141) == 0 and self.game(153) == 0,
                "chord route armed a game without confirmation")
        self.capture("workspace-direct-chords.png")
        self.invoke("p09.back")
        self.wait(lambda: self.game(129) == -1, "cancel direct chord draft")
        self.key(27)
        self.snapshot("discarded chord draft returns to ordinary default", lambda n:
            "Автоматически" in n.get("workspace.chords", {}).get("help", "") and
            n["workspace.assist"]["enabled"] and self.metric(981) == 0)
        self.invoke("workspace.output")
        self.snapshot("direct output inventories existing endpoints without opening audio", lambda n:
            self.game(129) == 0 and self.game(140) == 0 and
            n.get("p09.vocal", {}).get("enabled") and
            (n["p09.vocal"]["help"].startswith("Выходов:") or
             (n["p09.vocal"]["help"].startswith("Не удалось обновить список выходов:") and
              self.game(142) == 1)))
        require(self.game(141) == 0 and self.game(146) == -1 and self.game(153) == 0,
                "output inventory started audio or input")
        self.capture("workspace-direct-output.png")
        self.invoke("p09.back")
        self.wait(lambda: self.game(129) == -1, "close output settings")
        self.key(27)
        self.snapshot("return from output inventory", lambda n: n.get("workspace.voice", {}).get("enabled"))
        self.invoke("workspace.voice")
        self.snapshot("direct voice command edits only the P09 draft", lambda n:
            self.game(129) == 0 and self.game(152) > 0 and self.game(152) != original_voice and
            n.get("p09.save-profile", {}).get("enabled"))
        require(self.game(141) == 0 and self.game(153) == 0, "voice picker armed an input owner")
        self.invoke("p09.back")
        self.wait(lambda: self.game(129) == -1, "cancel voice draft")
        self.key(27)
        self.snapshot("return from discarded voice draft", lambda n:
            n.get("workspace.cable-test", {}).get("enabled"))
        self.invoke("workspace.cable-test")
        self.snapshot("physical test is refused in CI and leaves audio and input unarmed", lambda n:
            self.game(129) == 0 and self.game(141) == 0 and self.game(146) == -1 and
            self.game(153) == 0 and "заблокирован в CI" in n.get("screen.status", {}).get("name", ""))
        require(self.game(152) == original_voice, "cancelled voice draft changed saved profile")
        self.invoke("p09.back")
        self.wait(lambda: self.game(129) == -1, "close test-output screen")
        self.key(27)
        self.snapshot("return from direct test", lambda n: n.get("workspace.assist", {}).get("enabled"))
        # No UIA SetFocus or Invoke: ordinary Tab/Enter must reach the
        # first-level mode strip and then the chosen difficulty.
        self.click(205, 68)
        for _ in range(40):
            self.key(9)
            result = self.client.call("keyboard-only mode traversal", "snapshot", allow_error=True)
            if result.get("ok") and tree(result["result"], self.process.pid).get("workspace.assist", {}).get("focused"):
                break
        else:
            raise AssertionError("ordinary Tab never reached Assist")
        self.key(13)
        self.snapshot("five explicit Assist levels", lambda n: all(
            "workspace.assist.level."+level in n
            for level in ("beginner","easy","medium","hard","expert")))
        self.capture("workspace-assist-levels.png")
        self.snapshot("keyboard focus follows opened difficulty chooser", lambda n:
            n.get("workspace.assist.level.beginner", {}).get("focused") and
            not n["studio.play"]["enabled"] and not n["studio.compact.search"]["enabled"])
        # This same session deliberately played and stopped in a tool hub.
        # Preserve the exact stopped generation, rather than demanding a
        # fresh Ready phase and accidentally rejecting an unchanged owner.
        modal_phase, modal_run = self.metric(979), self.metric(741)
        require(modal_phase == 4 and modal_run == run_id and self.metric(0) == 0,
                "Assist chooser must begin with the earlier stopped player")
        self.key(0x71)
        self.key(0x72)
        self.snapshot("Assist choice owns transport and list until explicit selection", lambda n:
            n.get("workspace.assist.level.beginner", {}).get("focused") and
            not n["studio.play"]["enabled"] and not n["studio.compact.search"]["enabled"] and
            self.metric(979) == modal_phase and self.metric(741) == modal_run and
            self.metric(0) == 0)
        self.key(9)
        self.snapshot("Tab stays within the actual difficulty choices", lambda n:
            n.get("workspace.assist.level.easy", {}).get("focused"))
        self.key(0x25)
        self.snapshot("left returns to first difficulty", lambda n:
            n.get("workspace.assist.level.beginner", {}).get("focused"))
        self.key(13)
        self.snapshot("mixed-range original enters local Assist", lambda n:
            all("workspace.assist."+a in n for a in ("lesson","test","exit")))
        require(self.metric(981) == 1 and self.metric(9) == 0,
                "mixed-range source did not enter real beginner training")
        self.capture("workspace-assist-mixed-range.png")
        self.invoke("workspace.assist.exit")
        self.snapshot("return from mixed-range Assist", lambda n:
            n.get("workspace.assist", {}).get("enabled"))
        require(self.metric(981) == 0 and self.metric(286) == 0,
                "mixed-range visit changed ordinary source identity")
        self.invoke("studio.compact.song.1")
        self.snapshot("open fully playable chord fixture from actual library", lambda n:
            "Прокрутка 001" in n.get("pianino.studio", {}).get("help", "") and
            n.get("workspace.assist", {}).get("enabled"))
        require(self.metric(286) == 1, "wrong library source selected")
        cover = self.snapshot("actual stored cover for the opened song", lambda n:
            n.get("studio.cover", {}).get("help") == "Сохранённая обложка")
        require(all(cover[p]["runtime_id"] != transport_ids[p] for p in common_ids),
                "a replacement player inherited stale transport tickets")
        self.cover_pixels(cover, (229, 78, 45), "workspace-actual-cover")
        require(self.metric(1059) == 0, "new source unexpectedly retained a PCM cache")
        no_cache = self.metric(1057)
        self.invoke("studio.play")
        self.snapshot("uncached PCM cannot start a second worker during listening", lambda n:
            self.metric(979) == 2 and self.metric(0) > 0 and
            not n.get("studio.wave", {}).get("enabled") and
            "первого измерения" in n["studio.wave"]["help"] and
            n.get("studio.keys", {}).get("enabled") and self.metric(1057) == no_cache,
            transport_phase=2)
        self.invoke("studio.stop")
        self.snapshot("first measurement becomes available after Stop", lambda n:
            self.metric(979) == 4 and self.metric(0) == 0 and
            n.get("studio.wave", {}).get("enabled") and self.metric(1057) == no_cache)
        self.invoke("studio.wave")
        self.snapshot("first library edition measures its own waveform", lambda n:
            self.metric(1053) == 2 and self.metric(1059) == 1 and
            self.metric(1055) == self.metric(316))
        before_switch = self.metric(1057)
        self.invoke("studio.compact.song.2")
        hidden = self.snapshot("next song keeps its hidden cover preference", lambda n:
            self.metric(286) == 2 and self.metric(1053) == 0 and
            self.metric(1054) == 0 and self.metric(1059) == 0 and "studio.wave.result" not in n and
            n.get("studio.cover", {}).get("help") == "Обложка скрыта")
        self.cover_pixels(hidden, None, "workspace-hidden-cover")
        self.invoke("studio.wave")
        self.snapshot("new edition measures a new waveform", lambda n:
            self.metric(1053) == 2 and self.metric(1059) == 1 and
            self.metric(1057) == before_switch + 1 and self.metric(1055) == self.metric(316))
        self.invoke("studio.source")
        self.snapshot("return from new waveform", lambda n: self.metric(1053) == 0)
        # Live presentation changes must never restart audio, reopen an
        # editor, or launch a new synthesis worker.
        cache_count = self.metric(1057)
        require(self.metric(316) >= 30 * 44100,
                "workspace live view fixture must contain at least 30 seconds of audio")
        self.invoke("studio.play")
        playing = self.snapshot("ordinary listening admits only safe score views", lambda n:
            self.metric(979) == 2 and self.metric(0) > 0 and
            all(n.get("studio."+k, {}).get("enabled") for k in ("source", "keys", "wave")) and
            all(not n.get("studio."+k, {}).get("enabled") for k in ("tracks", "editor", "game")),
            transport_phase=2)
        live_id = self.metric(741)
        self.invoke("studio.keys")
        self.snapshot("keyboard view retains actual playing generation", lambda n:
            self.metric(1053) == 1 and self.metric(741) == live_id and self.metric(286) == 2,
            transport_phase=2)
        self.invoke("studio.pause")
        self.snapshot("paused local clock before score changes", lambda n:
            self.metric(979) == 3 and self.metric(741) == live_id, transport_phase=3)
        live_frame = self.metric(0)
        self.invoke("studio.wave")
        self.snapshot("paused cached waveform has no new synthesis", lambda n:
            self.metric(1053) == 2 and self.metric(1057) == cache_count and
            self.metric(0) == live_frame and self.metric(741) == live_id,
            transport_phase=3)
        self.invoke("studio.source")
        self.snapshot("paused Notes returns to score, not editor", lambda n:
            self.metric(1053) == 0 and self.metric(30) == 0 and
            self.metric(0) == live_frame and self.metric(741) == live_id,
            transport_phase=3)
        self.invoke("studio.source")
        self.snapshot("already visible Notes cannot open editor during playback", lambda n:
            self.metric(1053) == 0 and self.metric(30) == 0 and
            self.metric(0) == live_frame and self.metric(741) == live_id,
            transport_phase=3)
        self.invoke("workspace.preview")
        self.snapshot("Preview exposes safe views while paused", lambda n:
            n.get("workspace.preview.wave", {}).get("enabled") and
            n.get("workspace.preview.keys", {}).get("enabled") and
            not n.get("workspace.preview.manual", {}).get("enabled") and
            not n.get("workspace.preview.tracks", {}).get("enabled"),
            transport_phase=3)
        self.invoke("workspace.preview.wave")
        self.snapshot("Preview opens cached waveform without replacing paused player", lambda n:
            self.metric(1053) == 2 and self.metric(1057) == cache_count and
            self.metric(0) == live_frame and self.metric(741) == live_id and self.metric(286) == 2,
            transport_phase=3)
        self.invoke("studio.stop")
        self.snapshot("stop remains available after live score transitions", lambda n:
            self.metric(979) == 4 and self.metric(0) == 0 and self.metric(741) == live_id)
        self.invoke("studio.compact.song.1")
        cover = self.snapshot("return to exact original cover", lambda n:
            self.metric(286) == 1 and
            n.get("studio.cover", {}).get("help") == "Сохранённая обложка")
        self.cover_pixels(cover, (229, 78, 45), "workspace-restored-cover")
        # Use the fully playable fixture (not the mixed-range demo). Entering
        # the explicit local manual route never opens game settings or output.
        self.invoke("workspace.preview")
        self.snapshot("Preview exposes real manual, keyboard, waveform and mixer routes", lambda n:
            all(n.get("workspace.preview."+part, {}).get("enabled")
                for part in ("manual", "keys", "wave", "tracks")))
        self.invoke("workspace.preview.keys")
        self.snapshot("Preview keyboard action opens real Studio keyboard", lambda n:
            self.metric(1053) == 1 and self.metric(286) == 1 and "studio.keys" in n)
        self.invoke("studio.source")
        self.snapshot("return to ordinary score", lambda n: self.metric(1053) == 0)
        self.invoke("workspace.preview")
        self.snapshot("manual preview retains the ordinary seek route", lambda n:
            n.get("studio.seek", {}).get("enabled"))
        self.client.call("retain ordinary cue", "range", id="studio.seek", number=0.5)
        self.wait(lambda: self.metric(0) == 22050 and self.metric(979) == 0,
                  "ordinary player cue before local manual visit")
        self.invoke("workspace.preview.manual")
        local = self.snapshot("original manual guide prepared without starting playback", lambda n:
            self.metric(140) == 0 and self.metric(141) > 0 and self.metric(979) == 0 and
            self.metric(286) == 1 and self.game(100) == 0 and
            n.get("manual.back", {}).get("enabled") and n.get("studio.play", {}).get("enabled"))
        require(local["studio.play"]["name"] == "Начать", "manual Start label differs")
        pitches = (48, 50, 52, 53, 55, 57, 59, 60)
        keys = (("8", 9), ("9", 10), ("0", 11), ("Q", 16),
                ("W", 17), ("E", 18), ("R", 19), ("T", 20))
        notes = {p: local["manual.note."+str(p)] for p in pitches}
        require(all(row["control_type"] == 50020 and not row["focusable"] and
                    row["name"].endswith("ожидается") and 10000 not in row["patterns"]
                    for row in notes.values()), "chord hints must be read-only physical-key instructions")
        self.capture("workspace-preview-manual-original.png")
        self.invoke("studio.play")
        self.wait(lambda: self.metric(979) == 2, "manual guide starts real local worker")
        self.ui.foreground(self.hwnd)
        def press(letter, scan):
            self.ui.message(self.hwnd, 0x100, ord(letter), 1 | (scan << 16))
            self.ui.message(self.hwnd, 0x101, ord(letter), 1 | (scan << 16) | (1 << 30) | (1 << 31))
        press(*keys[0])
        self.snapshot("first manual key acknowledged by actual chord hint", lambda n:
            self.metric(142) == 1 and self.metric(140) == 0 and
            n["manual.note.48"]["name"].endswith("сыграна") and
            n["manual.note.50"]["name"].endswith("ожидается"), transport_phase=2)
        self.invoke("studio.pause")
        self.wait(lambda: self.metric(979) == 3, "manual pause")
        press(*keys[1])
        require(self.metric(142) == 1, "paused manual guide accepted a note")
        self.invoke("studio.pause")
        self.wait(lambda: self.metric(979) == 2, "manual resume")
        for letter, scan in keys[1:]:
            press(letter, scan)
        next_step = self.snapshot("actual chord completes without replaying accepted note", lambda n:
            self.metric(140) == 1 and self.metric(142) == 8 and
            all(n["manual.note."+str(p)]["name"].endswith("ожидается") for p in pitches),
            transport_phase=2)
        require(all(next_step["manual.note."+str(p)]["runtime_id"] != notes[p]["runtime_id"]
                    for p in pitches), "previous-step hint retained stale identity")
        self.capture("workspace-preview-manual-next-chord.png")
        self.invoke("manual.back")
        self.snapshot("manual Back restores exact original cue and Preview", lambda n:
            self.metric(140) == -1 and self.metric(286) == 1 and self.game(100) == 0 and
            self.metric(0) == 22050 and n.get("workspace.preview.manual", {}).get("enabled"),
            transport_phase=0)
        self.client.call("restore original zero cue", "range", id="studio.seek", number=0)
        self.wait(lambda: self.metric(0) == 0, "ordinary cue reset after explicit user command")
        self.invoke("workspace.preview.back")
        self.snapshot("return to linked Studio from local manual", lambda n:
            self.metric(286) == 1 and n.get("workspace.vocal-file", {}).get("enabled"))
        self.snapshot("linked edition has no vocal binding yet", lambda n:
            "Акапелла: Не добавлена" in n["workspace.vocal"]["help"] and
            n["workspace.vocal-file"]["enabled"])
        self.invoke("workspace.vocal-file")
        self.snapshot("direct vocal file is actually decoded, not merely navigated", lambda n:
            self.game(130) == 1 and self.game(131) > 0 and self.game(140) == 0 and
            n.get("p09.save-track", {}).get("enabled"))
        require(self.game(132) == 0, "new vocal was enabled without explicit request")
        self.invoke("p09.enabled")
        self.wait(lambda: self.game(132) == 1, "explicitly enable the new vocal draft")
        self.invoke("p09.save-track")
        self.wait(lambda: self.game(138) == 0, "exact saved binding")
        self.snapshot("linked P09 settings available", lambda n:
            n.get("p09.mode-chords", {}).get("enabled"))
        self.invoke("p09.mode-chords")
        self.snapshot("chord mode selected before saving", lambda n:
            "выбран" in n["p09.mode-chords"]["name"])
        self.invoke("p09.save-profile")
        self.wait(lambda: (work / "Music/P09/acapella.v1").is_file(),
                  "real profile saved")
        self.invoke("p09.back")
        self.wait(lambda: self.game(129) == -1, "close saved settings")
        self.key(27)
        self.snapshot("Studio reloads saved chord mode, not default", lambda n:
            "Ручное · по аккордам" in n.get("workspace.manual", {}).get("help", "") and
            "Профиль сохранён" in n["workspace.manual"]["help"])
        require(self.game(141) != 1 and self.game(153) != 1,
                "saved profile readback armed game input")
        self.snapshot("Studio reads the saved enabled MP3", lambda n:
            "Акапелла: Включена" in n["workspace.vocal"]["help"] and
            vocal_fixture.name in n["workspace.vocal-file"]["help"])
        bindings = {p: p.read_bytes() for p in (work / "Music/P09/vocals.v1").glob("*.pnv")}
        require(len(bindings) == 1, "binding not saved exactly once")
        self.capture("workspace-saved-p09.png")
        self.invoke("workspace.manual")
        self.snapshot("manual entry preserves saved chord mode", lambda n:
            "выбран" in n.get("p09.mode-chords", {}).get("name", "") and self.game(139) == 0)
        self.invoke("p09.back")
        self.wait(lambda: self.game(129) == -1, "close unchanged manual settings")
        self.key(27)
        self.snapshot("return after manual mode", lambda n:
            n.get("workspace.vocal-file", {}).get("enabled"))
        self.invoke("studio.compact.song.2")
        self.snapshot("other edition does not inherit saved vocal", lambda n:
            self.metric(286) == 2 and "Акапелла: Не добавлена" in
            n.get("workspace.vocal", {}).get("help", ""))
        self.invoke("studio.compact.song.1")
        self.snapshot("exact original edition recovers its saved enabled vocal", lambda n:
            self.metric(286) == 1 and "Акапелла: Включена" in
            n.get("workspace.vocal", {}).get("help", "") and vocal_fixture.name in
            n["workspace.vocal-file"]["help"])
        require(vocal_fixture.read_bytes() == vocal_before and
                all(p.read_bytes() == raw for p, raw in bindings.items()),
                "readback or song switching rewrote source or binding")
        self.invoke("workspace.assist")
        self.snapshot("playable source difficulty options", lambda n:
            n.get("workspace.assist.level.beginner", {}).get("enabled"))
        self.invoke("workspace.assist.level.beginner")
        self.snapshot("real local Assist prepared without starting", lambda n:
            all("workspace.assist."+a in n for a in ("lesson","test","exit")))
        require(self.metric(981) == 1 and self.metric(9) == 0,
                "real beginner Assist owner or level missing")
        self.capture("workspace-assist.png")
        self.invoke("workspace.assist.exit")
        self.snapshot("return to ordinary composition", lambda n: n.get("workspace.assist",{}).get("enabled"))
        require(self.metric(981) == 0 and self.metric(286) == 1,
                "training owner retained or ordinary source changed after return")
        self.invoke("workspace.play-game")
        self.snapshot("separate game action opens explicit readiness", lambda n:
            "p09.target" in n and "p09.arm-midi" in n)
        require(self.game(141) == 0 and self.game(153) == 0,
                "game shortcut armed without confirmation")
        self.capture("workspace-play-game.png")
        self.invoke("p09.back")
        self.invoke("p09.back")
        self.wait(lambda: self.game(129) == -1, "close game readiness")
        self.key(27)
        self.snapshot("ordinary studio after game readiness", lambda n:
            n.get("workspace.play-game", {}).get("enabled"))
        self.invoke("workspace.overlay")
        self.snapshot("overlay hub offers edit and explicit visibility", lambda n:
            all(n.get("workspace.overlay."+a, {}).get("enabled") for a in
                ("edit", "toggle", "help", "back")) and self.metric(711) == 0)
        self.capture("workspace-overlay-hub.png")
        self.invoke("workspace.overlay.toggle")
        self.snapshot("overlay shown only on explicit command", lambda n:
            self.metric(711) == 1 and "включён" in n["workspace.overlay.toggle"]["help"])
        self.invoke("workspace.overlay.toggle")
        self.snapshot("overlay hidden without entering edit", lambda n:
            self.metric(710) == 0 and self.metric(711) == 0 and
            "выключен" in n["workspace.overlay.toggle"]["help"])
        self.invoke("workspace.overlay.edit")
        self.snapshot("HUD editor exposes monitor and reset", lambda n:
            all(n.get("hud."+key, {}).get("enabled") for key in ("monitor","reset-position","cancel")))
        require(self.metric(710) == 1 and self.metric(711) == 0, "HUD editor armed permanent display")
        self.capture("workspace-hud-editor.png")
        self.invoke("hud.right")
        self.snapshot("HUD adjustment", lambda n: n.get("hud.reset-position", {}).get("enabled"))
        self.invoke("hud.reset-position")
        self.snapshot("HUD reset", lambda n: self.metric(712) == 50 and self.metric(713) == 45)
        self.invoke("hud.cancel")
        self.snapshot("HUD cancelled", lambda n:
            self.metric(710) == 0 and self.metric(711) == 0 and n.get("workspace.overlay", {}).get("enabled"))
        require(not profile.exists(), "cancelled HUD wrote settings")
        self.invoke("workspace.recognition")
        self.snapshot("recognition hub opens without launching the queue", lambda n:
            all(n.get("workspace.recognition."+a, {}).get("enabled") for a in
                ("queue", "diagnostics", "help", "back")))
        require(not self.ui.find(self.process, "Pianino.Neon.Recognition.M1"),
                "visiting recognition started a child window")
        self.capture("workspace-recognition-hub.png")
        self.invoke("workspace.recognition.queue")
        self.wait(lambda: bool(self.ui.find(self.process, "Pianino.Neon.Recognition.M1")),
                  "actual recognition owner window", 15)
        child = self.ui.find(self.process, "Pianino.Neon.Recognition.M1")[0]
        self.ui.message(child, 0x10)
        self.wait(lambda: not self.ui.find(self.process, "Pianino.Neon.Recognition.M1"),
                  "recognition owner closes without inference")
        self.ui.foreground(self.hwnd)
        self.snapshot("recognition close returns to hub", lambda n:
            n.get("workspace.recognition.queue", {}).get("enabled") and self.metric(286) == 1)
        self.invoke("workspace.recognition.back")
        self.snapshot("return from recognition preserves current edition", lambda n:
            n.get("workspace.vocal-file", {}).get("enabled") and self.metric(286) == 1)
        self.invoke("workspace.settings")
        destinations = ("appearance", "preparation", "midi-import", "keyboard-timing",
                        "data", "playback", "updates", "diagnostics", "audio-diagnostics", "help")
        for size in ((1440, 810), (880, 520)):
            self.resize(*size)
            settings = self.snapshot(f"all ten settings routes at {size}", lambda n:
                all(n.get("controls.open-"+p, {}).get("enabled") and
                    n["controls.open-"+p].get("help") for p in destinations))
            for suffix in destinations:
                ident = "controls.open-" + suffix
                x, y, w, h = settings[ident]["bounds"]
                result = self.client.call("settings hit "+ident, "point", x=x+w/2, y=y+h/2)
                require(result["result"]["automation_id"] == ident, "wrong settings card hit: "+ident)
            self.capture(f"workspace-settings-{size[0]}.png")
        self.resize(1440, 810)
        self.invoke("controls.open-appearance")
        self.snapshot("native motion policy choices", lambda n:
            all("appearance.motion."+p in n for p in ("off", "minimal", "standard")))
        self.capture("workspace-motion-settings.png")
        self.invoke("appearance.motion.minimal")
        self.snapshot("minimal motion draft selected", lambda n:
            "Выбрано" in n.get("appearance.motion.minimal", {}).get("help", ""))
        self.invoke("appearance.save")
        self.snapshot("motion policy saved", lambda n: "controls.open-appearance" in n)
        motion_profile = profile.with_name("appearance-settings.v1")
        require(motion_profile.read_bytes() == bytes.fromhex("504e4150505232006401"), "wrong persisted minimal motion record")
        self.invoke("controls.open-appearance")
        self.snapshot("saved motion policy retained", lambda n:
            "Выбрано" in n.get("appearance.motion.minimal", {}).get("help", ""))
        self.invoke("appearance.motion.off")
        self.invoke("appearance.cancel")
        self.snapshot("cancel does not overwrite motion policy", lambda n: "controls.open-appearance" in n)
        require(motion_profile.read_bytes() == bytes.fromhex("504e4150505232006401"), "cancel changed persisted policy")
        self.invoke("workspace.studio")
        self.snapshot("ordinary Studio after settings", lambda n: n.get("workspace.play-game", {}).get("enabled"))
        self.close()
        require(index.read_bytes() == original and self.midi.read_bytes() == midi_before,
                "navigation modified protected library or MIDI")
        require(all(path.read_bytes() == raw for path, raw in covers.items()),
                "Studio cover read modified a saved cover choice")
        self.client.finish()
        require(len(self.evidence["commands"]) <= 1024, "Workspace proof exceeded its own command budget")
        self.evidence["passed"] = True


def main():
    p = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        p.add_argument(name)
    args = p.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
    with tempfile.TemporaryDirectory(prefix="pianino-workspace-") as tmp:
        try:
            proof.run(Path(tmp))
        except BaseException as error:
            proof.evidence["failure"] = f"{type(error).__name__}: {error}"
            proof.evidence["failure_state"] = proof.failure_state()
            raise
        finally:
            if proof.process is not None and proof.process.poll() is None:
                proof.process.kill()
                proof.process.wait(timeout=10)
            if proof.client is not None:
                proof.client.cleanup()
            proof.evidence["duration_ms"] = round((time.monotonic()-proof.started)*1000)
            (proof.output/"workspace-check.json").write_text(
                json.dumps(proof.evidence, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")


if __name__ == "__main__":
    main()
