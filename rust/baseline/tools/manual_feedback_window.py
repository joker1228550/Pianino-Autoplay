#!/usr/bin/env python3
"""Manual-feedback acceptance on the exact extracted Windows Portable.

Only fixture files, the application's owned window, and clocked local output.
The resulting frames are not proof of physical display DPI or in-game input.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
from pathlib import Path
import tempfile
import time
import zipfile

from browser_receipt import require
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as Desktop
from playback_repeat_receipt import MIDI_A, library_files, midi


LONG_MIDI = midi(
    (0, 144, 60, 90, 100, 128, 60, 0)
    + (100, 144, 64, 85, 100, 128, 64, 0) * 24
)


def seek_points(nodes, client_bounds):
    """Physical input positions within the observed 96-DPI seek control."""
    root, item = nodes["pianino.studio"], nodes.get("studio.seek", {})
    require(root.get("enabled") is True and root.get("offscreen") is False
            and root["bounds"] == client_bounds,
            "seek UIA root differs from its owned physical client")
    require(item.get("enabled") is True and item.get("offscreen") is False
            and item.get("focusable") is True and item.get("control_type") == 50015
            and item.get("parent") == "pianino.studio" and 10003 in item.get("patterns", [])
            and item.get("range_readonly") is False,
            "seek is not a current visible enabled range")
    left, top, width, height = client_bounds
    x, y, w, h = item["bounds"]
    require(all(float(value).is_integer() for value in (x, y, w, h))
            and w > 16 and h == 29 and left <= x < x + w <= left + width
            and top <= y < y + h <= top + height,
            "seek bounds escaped the 96-DPI owned client")
    # The accessible hit area includes eight pixels beyond each rail end.
    # Keep pointer/drag delivery; reading UIA must never perform the seek.
    start, span = int(x - left + 8), int(w - 16)
    return {name: [start + span // denominator, int(y - top + 14)]
            for name, denominator in (("half", 2), ("quarter", 4), ("eighth", 8))}


class Proof(Desktop):
    def __init__(self, exe, bank, score, output, commit, archive_digest):
        self.exe, self.bank, self.midi = exe, bank, score
        self.output = output
        self.ui, self.process, self.hwnd = Win32(), None, None
        self.started = time.monotonic()
        self.waiting_for, self.expected = "initialization", {}
        self.evidence = dict(
            schema="pianino.manual-feedback.native.v1", passed=False, commit=commit,
            portable_sha256=archive_digest, exe_sha256=sha256(exe.read_bytes()).hexdigest(),
            physical_audio=False, physical_game=False, physical_input=False,
            captures=[], files=[], observations=[], clean_exits=0,
        )

    def performance_metric(self, key):
        return self.ui.message(self.hwnd, 0x8153, key)

    def prepare_seek_points(self):
        from accessibility_receipt import tree
        from accessibility_window import Client
        from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply

        folder = self.output / "seek-pointer"
        folder.mkdir()
        evidence = dict(schema="pianino.manual-seek-pointer.preparation.v1", commands=[],
                        pid=self.process.pid, hwnd=int(self.hwnd), input_sent=False)
        self.evidence["seek_pointer"] = evidence
        to_screen = self.ui.user.ClientToScreen
        to_screen.argtypes, to_screen.restype = (W.HWND, C.POINTER(W.POINT)), W.BOOL

        def owned_bounds():
            rect, origin = W.RECT(), W.POINT()
            require(self.ui.find(self.process, MAIN_CLASS) == [self.hwnd]
                    and self.ui.visible(self.hwnd) and self.ui.enabled(self.hwnd)
                    and self.ui.get_dpi(self.hwnd) == 96
                    and self.ui.get_client(self.hwnd, C.byref(rect))
                    and to_screen(self.hwnd, C.byref(origin))
                    and (rect.right, rect.bottom) == self.size,
                    "seek preparation lost its owned visible 96-DPI window")
            return [origin.x, origin.y, rect.right, rect.bottom]

        owned_bounds()
        client = Client(folder, evidence, startup_timeout=30)
        try:
            client.call("bind seek", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
            for attempt in range(SNAPSHOT_ATTEMPTS):
                bounds = owned_bounds()
                response = client.call(f"seek bounds {attempt}", "snapshot", allow_error=True)
                if snapshot_reply(response):
                    nodes = tree(response["result"], self.process.pid)
                    if "studio.seek" in nodes:
                        evidence.update(points=seek_points(nodes, bounds), client_bounds=bounds,
                                        snapshot=response["result"], dpi=96)
                        break
                time.sleep(.025)
            else:
                raise ValueError("seek range was not published in a bounded native read")
            client.finish()
            require(owned_bounds() == bounds, "seek client moved during pointer preparation")
            evidence["passed"] = True
            return evidence["points"]
        finally:
            if client.process is not None and client.process.poll() is None:
                client.cleanup()

    def expect_performance(self, key, value, label):
        self.wait(lambda: self.performance_metric(key) == value, label)

    def release_fixture_load(self, ident):
        if ident == 1:
            self.wait(lambda: self.metric(691, 1) == 1, "owned song A decode barrier")
            self.metric(690, 1)

    def confirm_compact_library(self, work):
        w, h = self.size
        left = w - 32 - (210 if w < 1050 else 242)
        top = 199 if h < 680 else 220
        x, y = left + 36, top + 72
        require(self.metric(790) == 1 and self.metric(791) == 2,
                "compact library not visible with two fixture songs")
        expected = self.metric(794, 0)
        other = self.metric(794, 1)
        require({expected, other} == {1, 2}, "right-side list does not match fixture")
        self.click(x, y)
        require(self.metric(286) == 0, "single click unexpectedly switched the composition")
        self.key(0x71)
        self.wait(lambda: self.metric(979) == 2, "original MIDI playing before switch")
        self.double_click(x, y)
        self.release_fixture_load(expected)
        self.wait(lambda: self.metric(286) == expected and not self.metric(690),
                  "double click stops and switches the current composition")
        require(self.metric(979) == 0, "switch implicitly started the selected MIDI")
        self.double_click(x, y + 26)
        self.release_fixture_load(other)
        self.wait(lambda: self.metric(286) == other and not self.metric(690),
                  "double click opens a different fixture song")
        self.evidence["observations"].append(dict(step="right library switches songs", ids=[expected, other]))
        self.capture("compact-library")
        self.click(w - 55, top + 42)
        self.click(left + 50, top + 32)
        self.ui.message(self.hwnd, 0x102, ord("B"), 1)
        self.wait(lambda: self.metric(791) == 1 and self.metric(794, 0) == 2,
                  "compact music search filters matching titles")
        self.key(13)
        self.key(27)
        self.wait(lambda: self.metric(791) == 2, "Escape restores unfiltered compact list")
        require(self.metric(286) == other, "search switched the playing document")
        require((work / "Music/music.pnlib").is_file(), "compact list removed the library")
        self.click(x, y)
        self.key(0x23)
        require(self.metric(792) == other, "End did not select the last song")
        self.key(0x24)
        require(self.metric(792) == expected, "Home did not select the first song")
        self.key(0x5d)
        self.key(0x28)
        self.key(13)
        self.key(27)
        require(self.metric(792) == expected and self.metric(286) == other,
                "keyboard menu rename/cancel unexpectedly switched the song")
        self.click(w - 55, top + 42)
        self.click(w // 2, h - 117)
        require(self.metric(286) == other and self.metric(0) == 0,
                "dismissal leaked a click to the transport")
        self.evidence["observations"].append(dict(step="compact menu keyboard and click isolation"))
        self.confirm_compact_uia(work, expected, other)
        self.confirm_filtered_switch(work, expected, other)
        self.confirm_library_handoff(work, expected, other)

    def confirm_library_handoff(self, work, expected, other):
        """The full manager starts at the compact ID; its search is independent."""
        from accessibility_window import Client
        folder = self.output / "compact-library-handoff"
        folder.mkdir()
        evidence = dict(schema="pianino.compact-library-handoff.native.v1", commands=[],
                        observations=[], selected_song=other, original_song=other)
        self.evidence["compact_library_handoff"] = evidence
        client = Client(folder, evidence, startup_timeout=30)
        library = work / "Music/music.pnlib"
        before = library.read_bytes()
        try:
            client.call("bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
            client.call("compact menu", "invoke", id="studio.compact.more")
            self.wait(lambda: self.metric(797) == 1, "handoff compact menu")
            client.call("compact search", "invoke", id="studio.compact.search")
            self.wait(lambda: self.metric(795) == 1, "handoff compact search")
            client.call("filter B", "set-value", id="studio.compact.editor.value", text="B")
            self.wait(lambda: self.metric(791) == 1 and self.metric(792) == other,
                      "handoff second identity filtered")
            client.call("accept filter", "invoke", id="studio.compact.editor.accept")
            self.wait(lambda: self.metric(795) == 0, "handoff filter accepted")
            client.call("library menu", "invoke", id="studio.compact.more")
            self.wait(lambda: self.metric(797) == 1, "handoff library menu")
            client.call("open selected in full library", "invoke", id="studio.compact.library")
            self.wait(lambda: self.metric(190) == 1 and self.metric(192) == 2
                      and self.metric(194) == 1, "full library selects B by identity")
            selected = client.call("full selection", "node", id="library.list")["result"]
            search = client.call("full independent search", "node", id="library.search")["result"]
            require(selected["selection"] == [f"library.song.{other}"]
                    and search["value"] == "", "full library copied an ordinal or compact filter")
            client.call("full search A", "set-value", id="library.search", text="A")
            # The full manager searches names, tags and stored filenames;
            # both content-addressed fixture names contain this hex digit.
            # Compact search is title-only. Preserve that distinction and
            # require an unambiguous filename before asserting a single row.
            self.wait(lambda: self.metric(192) == 2 and self.metric(194) == 0,
                      "full library includes filename matches for A")
            source_query = sha256(MIDI_A).hexdigest() + ".mid"
            client.call("full search exact source A", "set-value", id="library.search", text=source_query)
            self.wait(lambda: self.metric(192) == 1 and self.metric(194) == 0,
                      "full library independent exact A filter")
            search = client.call("full exact query", "node", id="library.search")["result"]
            require(search["value"] == source_query, "full library query differs from the selected source")
            selected = client.call("full A selection", "node", id="library.list")["result"]
            require(selected["selection"] == [f"library.song.{expected}"],
                    "full library did not select its own A result")
            self.capture("compact-library-handoff.png")
            client.call("return to compact B", "invoke", id="library.action.back")
            self.wait(lambda: self.metric(790) == 1 and self.metric(791) == 1
                      and self.metric(792) == other and self.metric(794, 0) == other,
                      "return preserves compact B result and selection")
            returned = client.call("returned compact focus", "node", id=f"studio.compact.song.{other}")["result"]
            require(returned["focused"] is True,
                    "full library return lost the initiating compact keyboard focus")
            client.call("return menu", "invoke", id="studio.compact.more")
            self.wait(lambda: self.metric(797) == 1, "return search menu")
            client.call("inspect preserved query", "invoke", id="studio.compact.search")
            self.wait(lambda: self.metric(795) == 1, "preserved query editor")
            query = client.call("preserved B query", "node", id="studio.compact.editor.value")["result"]
            require(query["value"] == "B", "full manager replaced the accepted compact query")
            client.call("leave query unchanged", "invoke", id="studio.compact.editor.cancel")
            self.wait(lambda: self.metric(795) == 0, "preserved query editor closed")
            require(self.metric(286) == other and self.metric(979) == 0
                    and library.read_bytes() == before, "library handoff changed document, playback or index")
            evidence["observations"].append(dict(step="independent full and compact searches",
                compact_query="B", compact_selected=other, full_query=source_query, full_selected=expected,
                compact_focus_restored=True, retained_document=other, index_sha256=sha256(before).hexdigest()))
            self.key(27)
            self.wait(lambda: self.metric(791) == 2, "handoff idle Escape restores full compact list")
            self.key(0x24)
            self.wait(lambda: self.metric(792) == expected, "handoff keyboard Home restores A selection")
            require(self.metric(286) == other and self.metric(979) == 0
                    and library.read_bytes() == before, "returned keyboard navigation changed the source or index")
            evidence["passed"] = True
            client.finish()
        finally:
            if client.process is not None and client.process.poll() is None:
                client.cleanup()

    def confirm_filtered_switch(self, work, expected, other):
        """The actual deferred switch must keep the accepted list context."""
        from accessibility_window import Client
        folder = self.output / "compact-filtered-switch"
        folder.mkdir()
        evidence = dict(schema="pianino.compact-filtered-switch.native.v1", commands=[],
                        selected_song=expected, original_song=other, observations=[])
        self.evidence["compact_filtered_switch"] = evidence
        client = Client(folder, evidence, startup_timeout=30)
        library = work / "Music/music.pnlib"
        before = library.read_bytes()
        w, h = self.size
        x = w - 32 - (210 if w < 1050 else 242) + 36
        y = (199 if h < 680 else 220) + 72

        def filtered(label, current):
            require(self.metric(791) == 1 and self.metric(794, 0) == expected
                    and self.metric(792) == expected and self.metric(286) == current,
                    label + " changed the search, selected identity or document")
            require(library.read_bytes() == before, label + " changed the library index")
            evidence["observations"].append(dict(stage=label, rows=1, selected=expected,
                                                 document=current))

        try:
            client.call("bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
            client.call("menu", "invoke", id="studio.compact.more")
            self.wait(lambda: self.metric(797) == 1, "filtered switch menu")
            client.call("search", "invoke", id="studio.compact.search")
            self.wait(lambda: self.metric(795) == 1, "filtered switch search editor")
            client.call("filter A", "set-value", id="studio.compact.editor.value", text="A")
            self.wait(lambda: self.metric(791) == 1 and self.metric(794, 0) == expected,
                      "filtered switch exact A row")
            client.call("accept search", "invoke", id="studio.compact.editor.accept")
            self.wait(lambda: self.metric(795) == 0, "filtered switch accepted search")
            filtered("accepted search", other)
            self.key(0x71)
            self.wait(lambda: self.metric(979) == 2, "B playing before filtered switch")
            cancelled = self.metric(693)
            self.double_click(x, y)
            self.wait(lambda: self.metric(691, 1) == 1, "filtered A held after actual decode")
            filtered("deferred switch reaches decode", other)
            self.key(27)
            self.wait(lambda: self.metric(693) == cancelled + 1 and not self.metric(690)
                      and not self.metric(691), "cancelled filtered decode drains")
            filtered("cancelled decode", other)
            self.key(0x71)
            self.wait(lambda: self.metric(979) == 2, "B restarts before filtered retry")
            self.double_click(x, y)
            self.release_fixture_load(expected)
            self.wait(lambda: self.metric(286) == expected and not self.metric(690),
                      "filtered retry publishes exact A")
            filtered("completed deferred switch", expected)
            require(self.metric(979) == 0, "filtered switch started playback without Start")
            self.capture("compact-filtered-switch.png")
            self.key(27)
            self.wait(lambda: self.metric(791) == 2, "idle Escape explicitly clears filter")
            self.double_click(x, y + 26)
            self.release_fixture_load(other)
            self.wait(lambda: self.metric(286) == other and not self.metric(690),
                      "restore B after filtered switch proof")
            self.click(x, y)
            require(self.metric(792) == expected and library.read_bytes() == before,
                    "filtered switch restore changed selection or library")
            evidence["library_sha256"] = sha256(before).hexdigest()
            evidence["passed"] = True
            client.finish()
        finally:
            if client.process is not None and client.process.poll() is None:
                client.cleanup()

    def confirm_home_library_focus(self, work, profile):
        """Explicit Back restores Home; opening a song retires its old focus."""
        from accessibility_window import Client
        folder = self.output / "library-entry-focus"
        folder.mkdir()
        evidence = dict(schema="pianino.library-entry-focus.native.v1", commands=[], observations=[])
        self.evidence["library_entry_focus"] = evidence
        before = (work / "Music/music.pnlib").read_bytes()
        self.launch(work, profile, song=False)
        self.ui.foreground(self.hwnd)
        self.ui.message(self.hwnd, 0x07)
        evidence.update(pid=self.process.pid, hwnd=int(self.hwnd), index_sha256=sha256(before).hexdigest())
        client = Client(folder, evidence, startup_timeout=30)
        try:
            client.call("bind Home", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
            client.call("focus Home library", "focus", id="home.music")
            self.key(13)
            self.wait(lambda: self.metric(190) == 1 and self.metric(191) == 2,
                      "Home keyboard library entry")
            client.call("explicit Home return", "invoke", id="library.action.back")
            self.wait(lambda: self.metric(190) == 0 and self.metric(315) == 1,
                      "library returns to unchanged Home")
            returned = client.call("returned Home focus", "node", id="home.music")["result"]
            require(returned["focused"] is True, "library Back lost Home keyboard focus")
            self.capture("library-home-return.png")
            # No SetFocus/Select between Back and this Enter: the restored
            # product cursor itself must activate the same original entry.
            self.key(13)
            self.wait(lambda: self.metric(190) == 1, "returned Home Enter reopens library")
            client.call("select source A", "select", id="library.song.1")
            self.wait(lambda: self.metric(263) == 1, "Home library selects exact A")
            client.call("open source A", "invoke", id="library.action.open")
            self.release_fixture_load(1)
            self.wait(lambda: self.metric(190) == 0 and self.metric(286) == 1
                      and self.metric(315) == 0 and not self.metric(690),
                      "asynchronous library load publishes A")
            transport = client.call("new Studio does not inherit Home focus", "node", id="studio.stop")["result"]
            require(transport["focused"] is False and self.metric(979) == 0,
                    "asynchronous source replacement reused Home focus or started playback")
            require((work / "Music/music.pnlib").read_bytes() == before,
                    "library entry/return changed the saved index")
            self.capture("library-home-source.png")
            evidence["observations"].append(dict(home_focus_restored=True,
                keyboard_reentry=True, loaded_song=1, stale_home_focus_restored=False,
                playback_started=False, index_sha256=sha256(before).hexdigest()))
            client.finish()
            self.close()
            evidence["passed"] = True
        finally:
            if client.process is not None and client.process.poll() is None:
                client.cleanup()

    def confirm_compact_uia(self, work, expected, other):
        from accessibility_window import Client
        folder = self.output / "compact-uia"
        folder.mkdir()
        evidence = {"schema": "pianino.compact-uia.owner-barriers.v1", "commands": [],
                    "barriers": [], "pid": self.process.pid, "hwnd": int(self.hwnd),
                    "selected_song": expected, "loaded_song": other}
        self.evidence["compact_uia"] = evidence
        client = Client(folder, evidence, startup_timeout=30)

        def state():
            return (self.metric(795), self.metric(796), self.metric(797),
                    self.metric(792), self.metric(286))

        def invoke_transition(label, ident, editor, menu, changes_epoch=False, selected=None):
            # InvokePattern acknowledges queue admission, not a completed
            # navigation. Wait on the real owner, then resolve the new UIA
            # element exactly once. No action is repeated, no sleeps or
            # broad exception retry, no stale provider is substituted.
            before = state()
            client.call(label, "invoke", id=ident)
            def ready():
                now = state()
                return (now[0] == editor and now[2] == menu
                        and now[1] == before[1] + int(changes_epoch)
                        and (selected is None or now[3] == selected)
                        and now[4] == other)
            self.wait(ready, "UIA completed " + label)
            after = state()
            require(ready() and state() == after, "compact owner changed after barrier")
            evidence["barriers"].append(dict(label=label, command=len(evidence["commands"]),
                                            before=list(before), after=list(after)))
            return after

        try:
            client.call("bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
            before = (work / "Music/music.pnlib").read_bytes()
            current = client.call("first title", "node", id=f"studio.compact.song.{expected}")["result"]["name"]
            evidence["original_title"] = current
            evidence["library_before_sha256"] = sha256(before).hexdigest()
            client.call("retain transport", "keep", id="studio.play", key="old-play")
            client.call("precise seek", "range", id="studio.seek", number=0.125)
            self.assert_position("UIA fractional seek", 5513, 0, tolerance=2)
            endpoint = client.call("seek range", "node", id="studio.seek")["result"]["range"][2]
            client.call("seek exact end", "range", id="studio.seek", number=endpoint)
            self.assert_position("UIA exact end", self.metric(316) - 1, 0, tolerance=2)
            client.call("seek start", "range", id="studio.seek", number=0)
            self.assert_position("UIA zero", 0, 0)
            invoke_transition("menu", "studio.compact.more", 0, 1, selected=expected)
            refused = client.call("hidden transport", "retained-invoke", key="old-play", allow_error=True)
            require(refused["ok"] is False, "modal retained a hidden transport action")
            invoke_transition("search", "studio.compact.search", 1, 0, True, expected)
            client.call("retain search", "keep", id="studio.compact.editor.value", key="old-search")
            invalid = client.call("bad search", "set-value", id="studio.compact.editor.value", text="x" * 97, allow_error=True)
            require(invalid["ok"] is False, "oversized compact search accepted")
            client.call("search B", "set-value", id="studio.compact.editor.value", text="B")
            self.wait(lambda: self.metric(791) == 1 and self.metric(794, 0) == other, "UIA live filter")
            invoke_transition("apply", "studio.compact.editor.accept", 0, 0, True, other)
            self.key(27)
            self.wait(lambda: self.metric(791) == 2 and self.metric(795) == 0,
                      "UIA search cleared by Escape")
            client.call("choose A", "select", id=f"studio.compact.song.{expected}")
            self.wait(lambda: self.metric(792) == expected, "UIA selection A committed")
            invoke_transition("menu for rename", "studio.compact.more", 0, 1, selected=expected)
            invoke_transition("rename", "studio.compact.rename", 2, 0, True, expected)
            stale = client.call("retired search", "retained", key="old-search", allow_error=True)
            require(stale["ok"] is False, "retired search survived rename")
            client.call("new text", "set-value", id="studio.compact.editor.value", text="Временное имя 🎹")
            invoke_transition("cancel rename", "studio.compact.editor.cancel", 0, 0, True, expected)
            cancelled = (work / "Music/music.pnlib").read_bytes()
            require(cancelled == before, "cancelled rename changed library")
            evidence["library_after_cancel_sha256"] = sha256(cancelled).hexdigest()
            invoke_transition("rename menu again", "studio.compact.more", 0, 1, selected=expected)
            invoke_transition("rename again", "studio.compact.rename", 2, 0, True, expected)
            client.call("Unicode title", "set-value", id="studio.compact.editor.value", text="Проверка A 🎹")
            invoke_transition("save", "studio.compact.editor.accept", 0, 0, True, expected)
            name = client.call("saved title", "node", id=f"studio.compact.song.{expected}")["result"]["name"]
            require(name == "Проверка A 🎹", "UIA rename did not persist the complete title")
            evidence["saved_title"] = name
            invoke_transition("restore menu", "studio.compact.more", 0, 1, selected=expected)
            invoke_transition("restore original name", "studio.compact.rename", 2, 0, True, expected)
            client.call("original text", "set-value", id="studio.compact.editor.value", text=current)
            invoke_transition("restore", "studio.compact.editor.accept", 0, 0, True, expected)
            restored = client.call("restored title", "node", id=f"studio.compact.song.{expected}")["result"]["name"]
            require(restored == current, "original title not restored")
            evidence["restored_title"] = restored
            require(self.metric(286) == other and self.metric(792) == expected and self.metric(0) == 0,
                    "text editing changed playback or selected identity")
            evidence["final_state"] = list(state())
            client.finish()
        finally:
            if client.process is not None and client.process.poll() is None:
                client.cleanup()
        self.evidence["observations"].append(dict(step="compact real UIA text, precise seek and modal isolation"))

    def double_click(self, x, y):
        self.click(x, y)
        point = x | (y << 16)
        self.ui.message(self.hwnd, 0x203, 1, point)
        self.ui.message(self.hwnd, 0x202, 0, point)

    def drag(self, x1, x2, y):
        self.ui.message(self.hwnd, 0x201, 1, x1 | (y << 16))
        self.ui.message(self.hwnd, 0x200, 1, x2 | (y << 16))
        self.ui.message(self.hwnd, 0x202, 0, x2 | (y << 16))

    def confirm_acapella(self):
        # Direct path from compact menu to an asynchronously reviewed party.
        # The older F9 preparation route is still covered by the M0 suite.
        self.resize(880, 520)
        w, h = self.size
        top = 199 if h < 680 else 220
        step = max(15, min(20, (h - 164 - top - 42) // 6))
        chosen, current = self.metric(792), self.metric(286)
        require((chosen, current) == (1, 2), "fixture must select song A while B is open")
        def direct():
            self.click(w - 55, top + 42)
            self.click(w - 140, top + 24 + 5 * step + step // 2)
        x = w - 32 - 210 + 36
        y = top + 72
        before = self.metric(693)
        direct()
        self.wait(lambda: self.metric(691, 1) == 1, "direct P09 held after actual decode")
        self.key(27)
        self.wait(lambda: self.metric(693) == before + 1 and not self.metric(690)
                  and not self.metric(691), "cancelled direct P09 drains owned load")
        require(self.metric(286) == current and self.performance_metric(100) == 0,
                "cancelled direct navigation published a document or opened game preparation")
        # Ordinary retry of THE SAME song must not inherit the cancelled
        # one-shot intent. Then reselect B and explicitly request A again.
        self.double_click(x, y)
        self.release_fixture_load(chosen)
        self.wait(lambda: self.metric(286) == chosen and not self.metric(690),
                  "ordinary retry opens exactly cancelled song")
        require(self.performance_metric(100) == 0,
                "ordinary same-song retry replayed cancelled game navigation")
        self.double_click(x, y + 26)
        self.wait(lambda: self.metric(286) == current and not self.metric(690),
                  "return to B before explicit direct request")
        self.click(x, y)
        require(self.metric(792) == chosen, "reselect exact song A")
        self.evidence["observations"].append(dict(step="cancel direct P09 and ordinary same-song retry", kept=current, retried=chosen))
        direct()
        self.release_fixture_load(chosen)
        self.wait(lambda: self.metric(286) == chosen, "direct P09 opens exactly the selected song")
        self.expect_performance(100, 1, "open direct game preparation")
        self.expect_performance(101, 1, "game preparation ready")
        self.expect_performance(129, 0, "open acapella settings from compact menu")
        self.expect_performance(141, 0, "direct navigation did not arm input")
        self.click(100, 149)
        self.expect_performance(130, 1, "attach synthetic MP3 via visible button")
        self.expect_performance(140, 0, "synthetic MP3 scan complete")
        require(self.performance_metric(131) > 0, "MP3 returned no decoded frames")
        before_voice, before_start = (self.performance_metric(k) for k in (152, 137))
        # Exercise the same modeless selectors used in production. Only the
        # target inventory is synthetic: its rows carry no HWND or process
        # authority and cannot arm input. No legacy CI key cycling here.
        from accessibility_window import Client
        from accessibility_receipt import tree
        self.evidence["commands"] = []
        client = Client(self.output, self.evidence, startup_timeout=30)
        def scene(label, predicate):
            result = {}
            def ready():
                response = client.call(label, "snapshot", allow_error=True)
                if not response.get("ok"):
                    require(response.get("hresult") == -2147220991,
                            "Unexpected snapshot failure: " + str(response))
                    return False
                result.clear()
                result.update(tree(response["result"], self.process.pid))
                return predicate(result)
            self.wait(ready, label)
            return result

        def choices(title):
            return scene("actual picker: "+title, lambda nodes:
                         nodes.get("p09.picker.title", {}).get("name") == title
                         and any(k.startswith("p09.picker.row.") for k in nodes))

        def choose_key(title, metric, before):
            rows = choices(title)
            ident = next(k for k,n in rows.items() if k.startswith("p09.picker.row.")
                         and n["enabled"] and not n["name"].startswith("✓")
                         and n["name"] != "Нет")
            client.call("explicit key choice", "invoke", id=ident)
            self.wait(lambda: self.performance_metric(metric)>0 and self.performance_metric(metric)!=before,
                      "actual "+title+" changed")
            scene("settings returned", lambda nodes: "p09.attach" in nodes)

        try:
            client.call("bind P09", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
            self.click(510, 293)
            choose_key("Клавиша голосового чата", 152, before_voice)
            self.click(550, 374)
            choose_key("Клавиша старта", 137, before_start)
            voice, start = (self.performance_metric(k) for k in (152, 137))
            require(voice != start, "start and microphone share a physical key")
            self.click(200, 398)
            self.expect_performance(138, 0, "save MP3 binding")
            self.click(610, 405)
            self.expect_performance(139, 0, "save changed start and voice profile")
            self.capture("acapella-settings")
            # Target now opens the actual modeless selector, not Live.
            self.click(740, 374)
            rows = choices("Игровое окно")
            require("p09.target" not in rows and self.performance_metric(129) == 0,
                    "settings selector did not own the current page")
            self.expect_performance(153, 0, "no unapproved default game window")
            self.expect_performance(141, 0, "no input worker started by opening the selector")
            self.capture("acapella-window")
            client.call("cancel target selection", "invoke", id="p09.picker.cancel")
            scene("settings after target cancel", lambda nodes: "p09.target" in nodes)
            self.expect_performance(153, 0, "target cancel created no authority")
            self.click(756, 32)
            self.expect_performance(129, 2, "explicit launch page from Settings")
            self.evidence["observations"].append(dict(step="mp3 start voice and target", voice=voice, start=start))
            target = client.call("window selector", "node", id="p09.target")["result"]
            require(target["enabled"] and target["control_type"] == 50000, "game window selector inaccessible")
            arm = client.call("readiness", "node", id="p09.arm")["result"]
            require("окно" in arm["help"].lower(), "missing readiness reason for unset target")
            notes = client.call("MIDI-only arm", "node", id="p09.arm-midi")["result"]
            require(notes["control_type"] == 50000 and notes["enabled"], "MIDI-only button inaccessible")
            require("окно" in notes["help"].lower(), "MIDI-only readiness hides missing target")
            client.call("CI MIDI arm blocked", "invoke", id="p09.arm-midi", allow_error=True)
            self.expect_performance(141, 0, "MIDI-only arm cannot activate input in CI")
            self.expect_performance(153, 0, "MIDI-only arm cannot select an unapproved target")
            client.call("UIA target picker", "invoke", id="p09.target")
            choices("Игровое окно")
            client.call("refuse capability-free target", "invoke", id="p09.picker.row.0")
            scene("target refusal returned", lambda nodes: "p09.arm" in nodes and self.performance_metric(142)==1)
            require(self.performance_metric(153)==0 and self.performance_metric(141)==0,
                    "fixture target granted authority")
            client.call("retain target", "keep", id="p09.target", key="old-target")
            client.call("return settings", "invoke", id="p09.back")
            self.expect_performance(129, 0, "UIA returns to P09 settings")
            for ident in ("attach", "voice", "start-key", "mode", "vocal", "save-profile"):
                node = client.call("settings " + ident, "node", id="p09." + ident)["result"]
                require(node["control_type"] == 50000, "missing P09 action " + ident)
            stale = client.call("old page cannot invoke", "retained-invoke", allow_error=True, key="old-target")
            require(stale["ok"] is False and stale.get("hresult")==-2147220991, "stale P09 page retained an action")
            client.call("UIA choose target from settings", "invoke", id="p09.target")
            choices("Игровое окно")
            client.call("cancel settings picker", "invoke", id="p09.picker.cancel")
            scene("settings after UIA cancel", lambda nodes: "p09.live" in nodes)
            client.call("explicit UIA launch page", "invoke", id="p09.live")
            self.expect_performance(129, 2, "UIA navigates explicitly to launch page")
            self.expect_performance(141, 0, "UIA navigation did not arm input")
            self.evidence["modeless_selectors_verified"] = True
            client.finish()
        finally:
            if client.process is not None and client.process.poll() is None:
                client.cleanup()

    def assert_position(self, label, frame, phase, tolerance=1500):
        self.wait(lambda: self.metric(979) == phase and
                  abs(self.metric(0) - frame) <= tolerance, label)
        cursor = self.metric(0)
        self.evidence["observations"].append(dict(step=label, frame=cursor, phase=phase))
        return cursor

    def run(self, work):
        for relative, raw in library_files().items():
            dest = work / "Music" / relative
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(raw)
        profile = work / "LocalAppData/PianinoStudio/NeonPreview/desktop-settings.v1"
        self.extra_environment = {
            "PIANINO_P09_VOCAL": str(Path(__file__).resolve().parents[2] / "fixtures/p09/synthetic.mp3"),
            "PIANINO_P09_EXPLICIT_PICKER": "1",
            "PIANINO_PAUSE_LOCAL_LOAD": Path(next(name for name in library_files() if name.endswith(".mid"))).name,
        }
        self.launch(work, profile)
        self.ui.foreground(self.hwnd)
        self.ui.message(self.hwnd, 0x07)
        w, h = self.size
        duration = self.metric(316)
        require(duration > 441000, "fixture is too short for controlled playback")
        seek = self.prepare_seek_points()
        self.click(*seek["half"])
        self.assert_position("ready seek", duration // 2, 0)
        self.key(0x27)
        self.assert_position("keyboard seek", duration // 2 + 5 * 44100, 0)
        self.key(0x25)
        self.assert_position("keyboard seek back", duration // 2, 0)
        self.key(0x24)
        self.assert_position("Home seek", 0, 0)
        self.key(0x23)
        self.assert_position("End seek", duration - 1, 0)
        self.click(*seek["half"])
        self.assert_position("restore middle seek", duration // 2, 0)
        self.capture("ready-seek")
        self.key(0x71)
        self.wait(lambda: self.metric(979) == 2 and self.metric(0) > duration // 2 + 3000,
                  "play advances from cue")
        self.key(0x72)
        self.wait(lambda: self.metric(979) == 3, "paused before seek")
        self.drag(seek["half"][0], seek["quarter"][0], seek["half"][1])
        cursor = self.assert_position("paused seek", duration // 4, 3)
        time.sleep(0.35)
        require(self.metric(979) == 3 and self.metric(0) == cursor,
                "seek started a paused composition")
        self.key(0x72)
        self.wait(lambda: self.metric(979) == 2 and self.metric(0) > cursor + 3000,
                  "resume advances from the paused cue")
        self.click(*seek["eighth"])
        self.wait(lambda: self.metric(979) == 2 and duration // 9 < self.metric(0) < duration // 6,
                  "playing seek replaces the old position")
        self.key(0x73)
        self.wait(lambda: self.metric(979) == 4 and self.metric(0) == 0, "stop clears the cursor")
        self.confirm_compact_library(work)
        self.confirm_acapella()
        self.key(27)
        self.key(27)
        self.close()
        self.confirm_home_library_focus(work, profile)
        self.evidence["passed"] = True


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("archive", type=Path)
    ap.add_argument("output", type=Path)
    ap.add_argument("commit")
    ap.add_argument("--development-bank", type=Path, help="check a pre-package CI binary; never distribution evidence")
    args = ap.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(prefix="pn-manual-") as temp:
        work = Path(temp)
        if args.development_bank is not None:
            exe, bank = args.archive.resolve(strict=True), args.development_bank.resolve(strict=True)
            archive_digest = None
        else:
            archive_digest = sha256(args.archive.read_bytes()).hexdigest()
            app = work / "app"
            with zipfile.ZipFile(args.archive) as z:
                names = z.namelist()
                require(all(not Path(name).is_absolute() and "\\" not in name and ":" not in name
                            and ".." not in Path(name).parts for name in names), "unexpected archive path")
                z.extractall(app)
            meta = json.loads((app / "build.json").read_text(encoding="utf-8"))
            require(meta.get("commit") == args.commit, "archive commit differs from CI")
            exe, bank = app / "Pianino_Studio.exe", app / "bank.bin"
            require(sha256(exe.read_bytes()).hexdigest() == meta.get("exe_sha256"), "archive EXE changed")
        music = work / "manual-seek.mid"
        music.write_bytes(LONG_MIDI)
        proof = Proof(exe, bank, music, output, args.commit, archive_digest)
        try:
            proof.run(work)
        finally:
            if proof.process is not None:
                proof.evidence["last_step"] = proof.waiting_for
                if proof.process.poll() is None and proof.ui.find(proof.process, MAIN_CLASS):
                    proof.process.terminate()
                    proof.process.wait(timeout=10)
            (output / "check.json").write_text(
                json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
            )
    print("MANUAL_FEEDBACK_WINDOWS_PASS", archive_digest or "pre-package-only")


if __name__ == "__main__":
    main()
