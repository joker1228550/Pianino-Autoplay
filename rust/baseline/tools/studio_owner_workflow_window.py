#!/usr/bin/env python3
"""Real native first-use workflow, isolated music and audio fixtures, no game input."""
import json
from pathlib import Path
import re
import struct
import sys
import time
import traceback
from hashlib import sha256

from accessibility_window import Client
from accessibility_receipt import tree, require
from browser_window import Win32
from desktop_settings_window import Proof as NativeProof

STUDIO = ("studio.performance", "studio.game", "studio.assist", "studio.music",
          "studio.source", "studio.versions", "studio.new", "studio.play")
MODES = ("p09.mode", "p09.mode-manual", "p09.mode-chords")
SETUP = ("p09.attach", *MODES, "p09.vocal", "p09.monitor", "p09.refresh",
         "p09.cable-test", "p09.target", "p09.live", "p09.save-track", "p09.save-profile")

class Proof(NativeProof):
    def __init__(self, exe, bank, midi, output, commit, route):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        self.output = Path(output).resolve()
        self.output.mkdir(parents=True, exist_ok=False)
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact source commit required")
        self.ui, self.process, self.hwnd = Win32(), None, None
        self.client = None
        self.waiting_for, self.expected = "initialization", {}
        self.started = time.monotonic()
        require(route in ("assist", "performance", "pickers", "collections", "vocal-library"), "unknown owner route")
        self.route = route
        self.evidence = dict(schema="pianino.owner-workflow.native.v2", commit=commit, route=route,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            physical_input=False, physical_sound=False, physical_game=False,
            user_acceptance=False, passed=False, clean_exits=0,
            captures=[], observations=[], commands=[], files=[])

    def call(self, step, op, **args):
        self.waiting_for = step
        return self.client.call(step, op, **args)

    def read(self, step):
        # A scene publication can retire an element during a cross-process
        # snapshot. Retry only this read-only transient HRESULT, never an
        # invocation, hit-test or any other failure. All attempts remain in
        # the original transcript and the final snapshot is checked as before.
        for attempt in range(3):
            response = self.call(step, "snapshot", allow_error=True)
            if response.get("ok") is True:
                if getattr(self, "assist_native", False):
                    from assist_owner_receipt import native_tree
                    return native_tree(response["result"], self.process.pid)
                return tree(response["result"], self.process.pid)
            require(response.get("error") == "System.Windows.Automation.ElementNotAvailableException"
                    and response.get("hresult") == -2147220991,
                    f"UIA {step}: {response}")
            if attempt < 2:
                time.sleep(.15)
        raise AssertionError(f"UIA {step}: element unavailable after three read-only snapshots")

    def until(self, step, predicate, seconds=20):
        self.waiting_for = step
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            require(self.process.poll() is None, "owned Studio exited: " + step)
            rows = self.read(step)
            if predicate(rows):
                return rows
            time.sleep(.15)
        status = rows.get("screen.status", {}).get("name") if "rows" in locals() else None
        raise AssertionError(f"missing native destination: {step}; status={status!r}")

    def invoke(self, name, step=None):
        self.call(step or name, "invoke", id=name)

    def check_visible(self, step, nodes, ids):
        selected = []
        for name in ids:
            require(name in nodes, "missing visible action: " + name)
            node = nodes[name]
            require(node["enabled"] and not node["offscreen"] and 10000 in node["patterns"],
                    "unavailable primary action: " + name)
            x, y, w, h = node["bounds"]
            require(w > 0 and h > 0, "empty action geometry: " + name)
            for prev in selected:
                px, py, pw, ph = nodes[prev]["bounds"]
                require(x + w <= px or px + pw <= x or y + h <= py or py + ph <= y,
                        "overlapping primary actions: " + name + " " + prev)
            point = self.call(step + ".point." + name, "point", x=x+w/2, y=y+h/2)
            require(point["result"]["automation_id"] == name, "native hit differs: " + name)
            selected.append(name)
        self.evidence["observations"].append(dict(step=step,
            actions=[dict(id=name, name=nodes[name]["name"], bounds=nodes[name]["bounds"]) for name in ids]))

    def idle(self, step):
        require(self.metric(0) == self.metric(43) == 0 and self.sound(141) in (-1, 0),
                "navigation started playback or game input: " + step)

    def assist_choices(self, step, refusal=None):
        # The ordinary Assist action now prepares a native, owner-modal choice.
        # Keep the old source refusals and test the actual disabled Start, then
        # accept a valid plan with the same visible native button as the user.
        from assist_owner_window import AssistPanel
        from assist_owner_receipt import PANEL_CLASS
        self.wait(lambda: len(self.ui.find(self.process, PANEL_CLASS)) == 1, step, 20)
        hwnd = self.ui.find(self.process, PANEL_CLASS)[0]
        panel = AssistPanel(self.process, hwnd, self.hwnd)
        panel.geometry()
        self.call(step + " bind native choices", "bind-native-settings", pid=self.process.pid, hwnd=int(hwnd))
        self.assist_native = True
        rows = self.until(step + " choices", lambda n: "1006" in n and "1007" in n and "1005" in n)
        require(rows["1006"]["enabled"] == (refusal is None)
                and (refusal is None or refusal in rows["1005"]["name"]), "Assist plan refusal differs")
        self.idle(step + " preparation")
        self.evidence["observations"].append(dict(step=step, native_panel=int(hwnd),
            owner=int(self.hwnd), preview=rows["1004"]["name"], status=rows["1005"]["name"],
            start_enabled=rows["1006"]["enabled"], command=len(self.evidence["commands"])))
        self.evidence["captures"].append(panel.capture(self.output / (step + "-native.png")))
        self.invoke("1006" if refusal is None else "1007", step + " accept" if refusal is None else step + " cancel")
        self.wait(lambda: not self.ui.find(self.process, PANEL_CLASS), step + " closed", 20)
        self.call(step + " rebind Studio", "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        self.assist_native = False

    def run(self):
        work = self.output.parent / "owner-fixture"
        work.mkdir()
        music = work / "Music"
        music.mkdir()
        song = music / "Owner etude.mid"
        source = self.midi.read_bytes()
        song.write_bytes(source)
        # Keep the original wide-range fixture and its refusal in the real
        # workflow; add a second, separately pinned playable MIDI for Assist.
        unpartitioned_song = music / "Owner unpartitioned.mid"
        unpartitioned = self.midi.with_name("t10-wide.mid").read_bytes()
        unpartitioned_song.write_bytes(unpartitioned)
        assist_song = music / "Owner playable.mid"
        playable = bytes.fromhex(self.midi.with_name("owner-assist-chords.hex").read_text(encoding="ascii"))
        assist_song.write_bytes(playable)
        self.evidence["assist_midi_sha256"] = sha256(playable).hexdigest()
        self.evidence["unpartitioned_midi_sha256"] = sha256(unpartitioned).hexdigest()
        index = bytearray(b"PNMUSIC1" + struct.pack("<QII", 44, 3, 0))
        for ident, title, path, data in ((41, "Owner etude", song, source),
                                        (42, "Owner unpartitioned", unpartitioned_song, unpartitioned),
                                        (43, "Owner playable", assist_song, playable)):
            index.extend(struct.pack("<QB", ident, 0) + sha256(data).digest())
            for value in (title, str(path)):
                encoded = value.encode("utf-8")
                index.extend(struct.pack("<I", len(encoded)) + encoded)
        (music / "music.pnlib").write_bytes(index + sha256(index).digest())
        vocal = work / "Owner vocal.mp3"
        original_vocal = (self.midi.parent / "p09" / "synthetic.mp3").read_bytes()
        vocal.write_bytes(original_vocal)
        self.evidence["vocal_mp3_sha256"] = sha256(original_vocal).hexdigest()
        self.extra_environment = {"PIANINO_P09_VOCAL": str(vocal)}
        if self.route == "pickers":
            self.extra_environment["PIANINO_P09_EXPLICIT_PICKER"] = "1"
        profile = work / "LocalAppData/PianinoStudio/NeonPreview/desktop-settings.v1"
        self.launch(work, profile, song=False)
        self.client = Client(self.output, self.evidence, startup_timeout=45, command_limit=8192)
        self.call("bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.invoke("home.music", "open visible playlist")
        self.until("library", lambda rows: "library.song.41" in rows)
        self.invoke("library.song.41", "open visible song")
        rows = self.until("studio", lambda rows: all(k in rows for k in STUDIO) and self.metric(286) == 41)
        self.check_visible("studio-880", rows, STUDIO)
        self.idle("studio")
        self.capture("studio-880.png")
        self.resize(1280,720)
        self.check_visible("studio-1280", self.read("wide studio"), STUDIO)
        self.capture("studio-1280.png")
        self.resize()
        if self.route == "assist":
            self.invoke("studio.assist", "wide source range refusal")
            self.until("wide source kept", lambda rows: self.metric(981) == 0
                       and self.metric(286) == 41
                       and "вне C2–C7" in rows.get("screen.status", {}).get("name", ""))
            require(song.read_bytes() == source, "range refusal rewrote MIDI")
            self.idle("wide source kept")
            self.capture("assist-range-refusal-880.png")
            self.invoke("studio.music", "open playlist for playable Assist source")
            self.until("second library row", lambda rows: "library.song.42" in rows)
            self.invoke("library.song.42", "open prior split-refusal song")
            self.until("playable studio", lambda rows: "studio.assist" in rows and self.metric(286) == 42)
            self.invoke("studio.assist", "unpartitioned source refusal")
            self.assist_choices("assist-split-refusal", "партии игрока и сопровождения")
            self.until("unpartitioned source kept", lambda rows: self.metric(981) == 0
                       and self.metric(286) == 42 and "studio.assist" in rows)
            require(unpartitioned_song.read_bytes() == unpartitioned, "split refusal rewrote MIDI")
            self.idle("unpartitioned source")
            self.capture("assist-split-refusal-880.png")
            self.invoke("studio.music", "open validated chord fixture")
            self.until("third library row", lambda rows: "library.song.43" in rows)
            self.invoke("library.song.43", "open separately validated chord song")
            self.until("chord studio", lambda rows: "studio.assist" in rows and self.metric(286) == 43)
            self.invoke("studio.assist", "enter local Assist from visible button")
            self.assist_choices("assist-valid-plan")
            self.until("accepted Assist starts", lambda rows: self.metric(981) == 1
                       and self.ui.text(self.hwnd).split(" | ")[-1].strip() == "Playing"
                       and "studio.stop" in rows)
            self.invoke("studio.stop", "stop selected local Assist")
            self.until("selected Assist stopped", lambda rows:
                       self.ui.text(self.hwnd).split(" | ")[-1].strip() == "Stopped"
                       and self.metric(29) == 1 and self.metric(9) == 2)
            rows = self.until("assist", lambda rows: self.metric(981) == 1 and "studio.assist" in rows)
            require(rows["studio.assist"]["name"] == "Выйти из Assist", "local Assist exit missing")
            self.capture("local-assist-880.png")
            self.invoke("studio.assist", "exit local Assist")
            self.until("return studio", lambda rows: self.metric(981) == 0 and "studio.performance" in rows)
            require(assist_song.read_bytes() == playable, "Assist rewrote playable source")
        elif self.route == "collections":
            self.invoke("studio.music")
            self.until("library", lambda rows: "library.action.sets" in rows)
            self.until("initial manual ordering", lambda rows:
                       rows.get("library.sort", {}).get("toggle") == 0
                       and 10015 in rows["library.sort"]["patterns"])
            self.call("alphabetical display before saving repertoire", "toggle", id="library.sort")
            self.until("actual shown order", lambda rows:
                       rows.get("library.sort", {}).get("toggle") == 1
                       and all(k in rows for k in ("library.song.41", "library.song.43", "library.song.42"))
                       and rows["library.song.41"]["bounds"][1] < rows["library.song.43"]["bounds"][1]
                       < rows["library.song.42"]["bounds"][1])
            self.invoke("library.action.sets")
            rows = self.until("empty collections", lambda rows: "library.set.create" in rows)
            require("library.song.41" not in rows and not rows["library.set.delete"]["enabled"],
                    "underlying library or empty delete exposed")
            self.check_visible("empty collection actions", rows,
                               ("library.set.create", "library.set.save", "library.set.back"))
            original = (music / "music.pnlib").read_bytes()
            # Ordinary client messages exercise the same native controls
            # without replacing the existing actual UIA proof.
            self.click(566, 94)  # disabled Delete, no collections
            require(self.metric(242) == 0 and self.metric(247) == 0
                    and (music / "music.pnlib").read_bytes() == original,
                    "disabled native delete mutated state")
            self.invoke("library.set.create")
            editor = self.until("collection editor", lambda rows: "library.set.name" in rows)
            require(not editor["library.set.create"]["enabled"], "empty create enabled")
            self.click(230, self.size[1] - 48)  # disabled empty-name save
            require(self.metric(241) == 1 and self.metric(247) == 0
                    and (music / "music.pnlib").read_bytes() == original,
                    "disabled native save mutated draft or index")
            self.key(9)
            self.until("tab to enabled back", lambda rows:
                       rows.get("library.set.back", {}).get("focused") is True)
            self.key(9)
            self.until("tab skips disabled save", lambda rows:
                       rows.get("library.set.name", {}).get("focused") is True)
            self.call("name draft", "set-value", id="library.set.name", text="Отмена")
            self.invoke("library.set.back")
            self.until("cancel name", lambda rows: "library.set.name" not in rows)
            require((music / "music.pnlib").read_bytes() == original, "cancel changed index")
            self.invoke("library.set.save", "save all shown songs")
            self.until("save editor", lambda rows: "library.set.name" in rows)
            invalid = self.call("refuse long name", "set-value", allow_error=True,
                                id="library.set.name", text="A"*65)
            require(invalid.get("ok") is False, "overlong name accepted")
            self.call("set collection title", "set-value", id="library.set.name", text="Весь репертуар")
            self.until("save enabled", lambda rows: rows.get("library.set.save", {}).get("enabled") is True)
            self.invoke("library.set.save")
            first = self.until("created full collection", lambda rows: "library.set.row.1" in rows)
            require("Весь репертуар" in first["library.set.row.1"]["name"]
                    and first["library.set.row.1"]["name"].endswith("3"), "wrong saved membership")
            self.capture("collections-full-880.png")
            self.invoke("library.set.create")
            self.until("new editor", lambda rows: "library.set.name" in rows)
            self.call("empty collection title", "set-value", id="library.set.name", text="Вторая")
            self.until("create enabled", lambda rows: rows.get("library.set.create", {}).get("enabled") is True)
            self.invoke("library.set.create")
            self.until("created second", lambda rows: "library.set.row.2" in rows and self.metric(243)==1)
            self.call("focus without selection", "focus", id="library.set.row.1")
            self.until("row focus without destination change", lambda rows:
                       rows.get("library.set.row.1", {}).get("focused") is True and self.metric(243)==1)
            self.invoke("library.set.row.1")
            self.until("first destination selected", lambda rows: self.metric(243)==0
                       and rows.get("library.set.row.1", {}).get("help")=="Выбранная подборка")
            self.invoke("library.set.open")
            self.until("first collection filter", lambda rows: self.metric(245) == 1 and "library.song.41" in rows)
            self.until("alphabetical ordering retained", lambda rows:
                       rows.get("library.sort", {}).get("toggle") == 1)
            self.call("disable alphabetical display in saved collection", "toggle", id="library.sort")
            self.until("saved order without sorting", lambda rows:
                       rows.get("library.sort", {}).get("toggle") == 0
                       and all(k in rows for k in ("library.song.41", "library.song.43", "library.song.42"))
                       and rows["library.song.41"]["bounds"][1] < rows["library.song.43"]["bounds"][1]
                       < rows["library.song.42"]["bounds"][1])
            self.call("mark exact song", "select", id="library.song.41")
            self.until("one marked", lambda rows: self.metric(193) == 1)
            self.invoke("library.action.sets")
            self.until("destination selection", lambda rows: "library.set.row.2" in rows)
            self.invoke("library.set.row.2")
            dest = self.until("move ready", lambda rows: rows.get("library.set.move", {}).get("enabled") is True)
            self.check_visible("collection move", dest, ("library.set.move", "library.set.open", "library.set.back"))
            self.invoke("library.set.move")
            moved = self.until("moved exactly one", lambda rows: rows.get("library.set.row.1", {}).get("name","").endswith("2")
                               and rows.get("library.set.row.2", {}).get("name","").endswith("1"))
            require(moved["library.set.restore"]["enabled"], "move undo unavailable")
            self.invoke("library.set.restore")
            self.until("undo move", lambda rows: rows.get("library.set.row.1", {}).get("name","").endswith("3")
                       and rows.get("library.set.row.2", {}).get("name","").endswith("0"))
            self.invoke("library.set.row.2")
            self.until("delete destination selected", lambda rows: self.metric(243)==1)
            self.call("keep old delete", "keep", id="library.set.delete", key="old-delete")
            self.invoke("library.set.delete", "request explicit confirmation")
            self.until("confirmation", lambda rows: rows.get("library.set.delete", {}).get("name") == "Удалить?")
            self.invoke("library.set.row.1", "change destination cancels confirmation")
            self.until("no confirmation", lambda rows: self.metric(243)==0
                       and rows.get("library.set.delete", {}).get("name") == "Удалить")
            stale = self.call("refuse stale delete", "retained-invoke", allow_error=True, key="old-delete")
            require(stale.get("ok") is False and stale.get("hresult") == -2147220991, "stale delete authorized")
            require(self.metric(242) == 2, "stale delete removed collection")
            self.invoke("library.set.row.2")
            self.until("second delete destination selected", lambda rows: self.metric(243)==1)
            self.invoke("library.set.delete")
            self.until("second confirmation", lambda rows: rows.get("library.set.delete", {}).get("name") == "Удалить?")
            self.invoke("library.set.delete")
            self.until("only first remains", lambda rows: self.metric(242) == 1 and "library.set.row.2" not in rows)
            self.invoke("library.set.back")
            self.until("back to library", lambda rows: "library.action.sets" in rows and self.metric(192) == 3)
            self.retain(music / "music.pnlib", "collections-final.pnlib")
            self.idle("collections complete")
            self.evidence["collections_accessibility_verified"] = True
        elif self.route == "vocal-library":
            self.invoke("studio.performance", "open vocal settings")
            self.until("vocal settings", lambda rows: "p09.attach" in rows)
            self.invoke("p09.attach")
            self.until("initial attachment", lambda rows: self.sound(130) == 1
                       and self.sound(131) > 0 and self.sound(140) == 0)
            self.invoke("p09.offset-up")
            self.until("per-song offset", lambda rows: self.sound(133) == 100)
            self.invoke("p09.save-track")
            self.until("first binding saved", lambda rows: self.sound(138) == 0)
            records = list(music.rglob("*.pnv"))
            require(len(records) == 1, "one real saved binding required")
            record = records[0]
            original = record.read_bytes()
            require(original[:8] == b"PNVOCAL1" and sha256(original[:-32]).digest() == original[-32:],
                    "invalid saved binding")
            # Seven isolated, checksummed metadata records, each with real
            # audio bytes. Equal basenames are deliberately different paths.
            for i in range(7):
                folder = work / f"Vocal-{i}"
                folder.mkdir()
                path = folder / "Same.mp3"
                path.write_bytes(original_vocal)
                digest = sha256(f"fixture-song-{i}".encode()).digest()
                body = (original[:8] + struct.pack("<Q", 100+i) + digest + original[48:98]
                        + struct.pack("<I", len(str(path).encode())) + str(path).encode())
                name = f"{100+i:016x}-{digest.hex()}.pnv"
                (record.parent / name).write_bytes(body + sha256(body).digest())
            self.invoke("p09.tracks")
            page = self.until("actual vocal catalog", lambda rows: self.sound(145) == 8
                              and self.sound(140) == 0 and "p09.track-choose" in rows)
            self.check_visible("vocal-library", page, ("p09.track-choose", "p09.track-use", "p09.track-refresh"))
            self.call("retain original bind", "keep", id="p09.track-use", key="old-track-bind")
            self.invoke("p09.track-choose")
            first = self.until("first vocal page", lambda rows: "p09.picker.row.0" in rows)
            require(first["p09.picker.count"]["name"] == "1–6 из 8", "first page count")
            self.call("retain old vocal row", "keep", id="p09.picker.row.0", key="old-vocal-row")
            self.invoke("p09.picker.next")
            second = self.until("second vocal page", lambda rows: "p09.picker.row.7" in rows)
            require(second["p09.picker.count"]["name"] == "7–8 из 8", "second page count")
            self.capture("vocal-list-880.png")
            stale = self.call("reject stale vocal row", "retained-invoke", allow_error=True, key="old-vocal-row")
            require(stale.get("ok") is False and stale.get("hresult") == -2147220991,
                    "old vocal row authorized")
            self.invoke("p09.picker.cancel")
            self.until("cancel preserves cursor", lambda rows: "p09.track-use" in rows and self.sound(154) == 0)
            require(record.read_bytes() == original and self.sound(138) == 0, "cancel changed saved attachment")
            self.invoke("p09.track-choose")
            self.until("vocal picker reopened", lambda rows: "p09.picker.row.0" in rows)
            self.invoke("p09.picker.next")
            self.until("second vocal page reopened", lambda rows: "p09.picker.row.7" in rows)
            self.invoke("p09.picker.row.7")
            selected = self.until("select without binding", lambda rows: self.sound(154) == 7
                                  and "p09.track-use" in rows)
            require("Same.mp3" in selected["p09.track-use"]["help"], "wrong catalog selection")
            require(record.read_bytes() == original and self.sound(138) == 0, "selection changed binding")
            stale = self.call("reject old bind", "retained-invoke", allow_error=True, key="old-track-bind")
            require(stale.get("ok") is False and stale.get("hresult") == -2147220991,
                    "old bind authorized different vocal")
            self.invoke("p09.track-use", "explicit verified attachment")
            self.until("selected vocal verified", lambda rows: "p09.save-track" in rows
                       and self.sound(140) == 0 and self.sound(138) == 1)
            require(self.sound(133) == 100 and self.sound(132) == 0, "target settings changed")
            require(record.read_bytes() == original, "draft changed saved record")
            self.invoke("p09.save-track")
            self.until("new attachment saved", lambda rows: self.sound(138) == 0)
            saved = record.read_bytes()
            length = struct.unpack_from("<I", saved, 98)[0]
            chosen = Path(saved[102:102+length].decode())
            require(chosen.name == "Same.mp3" and chosen.read_bytes() == original_vocal
                    and saved[88:98] == original[88:98]
                    and sha256(saved[:-32]).digest() == saved[-32:], "saved vocal identity or settings differ")
            self.retain(record, "vocal-library-saved.pnv")
            self.idle("vocal library")
            self.evidence["vocal_library_picker_verified"] = True
        elif self.route == "pickers":
            self.invoke("studio.performance", "open explicit selector fixture")
            setup = self.until("settings", lambda rows: "p09.vocal" in rows)
            initial_voice = self.sound(152)
            self.invoke("p09.vocal", "one click enumerates and opens picker")
            choices = self.until("first output page", lambda rows: "p09.picker.row.0" in rows)
            require("p09.vocal" not in choices and choices["p09.picker.row.0"]["name"] == "✓ Не выбран",
                    "picker did not replace underlying settings")
            self.check_visible("output choices", choices, ("p09.picker.row.0", "p09.picker.row.1",
                               "p09.picker.next", "p09.picker.cancel"))
            self.capture("output-picker-880.png")
            self.call("keep first output", "keep", id="p09.picker.row.1", key="old-output-row")
            self.invoke("p09.picker.next")
            second = self.until("second output page", lambda rows: "p09.picker.row.6" in rows)
            require("p09.picker.row.1" not in second and second["p09.picker.row.6"]["name"] == "Fixture output 5",
                    "output page identity differs")
            stale = self.call("refuse previous page", "retained-invoke", allow_error=True, key="old-output-row")
            require(stale.get("ok") is False and stale.get("hresult") == -2147220991,
                    "old output row remained authorized")
            self.invoke("p09.picker.previous")
            first_again = self.until("return to first output page", lambda rows: "p09.picker.row.1" in rows)
            require(first_again["p09.picker.count"]["name"] == "1–6 из 11", "picker page label differs")
            stale = self.call("refuse old row after returning", "retained-invoke", allow_error=True, key="old-output-row")
            require(stale.get("ok") is False and stale.get("hresult") == -2147220991,
                    "old output authority revived")
            self.invoke("p09.picker.next")
            self.until("return to second output page", lambda rows: "p09.picker.row.6" in rows)
            self.invoke("p09.picker.row.6", "choose output from second page")
            selected = self.until("output selected", lambda rows: "p09.vocal" in rows)
            require("Fixture output 5" in selected["p09.vocal"]["name"], "wrong primary output")
            self.invoke("p09.monitor")
            self.until("monitor choices", lambda rows: "p09.picker.row.0" in rows)
            self.invoke("p09.picker.row.1")
            self.until("monitor selected", lambda rows: "Fixture output 0" in rows.get("p09.monitor", {}).get("name", ""))
            self.invoke("p09.voice")
            voice = self.until("voice choices", lambda rows: "p09.picker.row.0" in rows)
            require(all(not re.fullmatch(r"\s*✓?\s*[A-Z0-9]", n["name"])
                        for k, n in voice.items() if k.startswith("p09.picker.row.")), "forbidden voice key")
            self.capture("voice-picker-880.png")
            self.invoke("p09.picker.cancel")
            self.until("cancelled voice", lambda rows: "p09.voice" in rows)
            require(self.sound(152) == initial_voice, "cancelled voice mutated settings")
            self.invoke("p09.voice")
            voice = self.until("voice reopened", lambda rows: "p09.picker.row.0" in rows)
            different = next(k for k, n in voice.items() if k.startswith("p09.picker.row.") and not n["name"].startswith("✓"))
            self.call("focus voice choice", "focus", id=different)
            self.until("focused voice choice", lambda rows: rows.get(different, {}).get("focused") is True)
            self.key(13)
            self.until("voice changed", lambda rows: "p09.voice" in rows and self.sound(152) != initial_voice)
            self.invoke("p09.target", "open non-capability target fixture")
            targets = self.until("target choices", lambda rows: "p09.picker.row.0" in rows)
            require(targets["p09.picker.title"]["name"] == "Игровое окно"
                    and "p09.target" not in targets, "target selector not accessible")
            self.capture("target-picker-880.png")
            self.invoke("p09.picker.cancel")
            self.until("cancel target", lambda rows: "p09.target" in rows)
            require(self.sound(153) == 0, "cancel selected a target")
            self.invoke("p09.live")
            self.until("live page", lambda rows: "p09.arm" in rows)
            self.invoke("p09.target")
            self.until("live target list", lambda rows: "p09.picker.row.0" in rows)
            self.invoke("p09.picker.row.0")
            self.until("target fixture refused", lambda rows: "p09.arm" in rows and self.sound(142) == 1)
            require(self.sound(153) == 0 and self.sound(141) == 0, "fixture created game authority")
            self.invoke("p09.back")
            self.until("return from live", lambda rows: "p09.save-profile" in rows)
            self.invoke("p09.save-profile")
            self.until("profile committed", lambda rows: self.sound(139) == 0)
            record = music / "P09" / "acapella.v1"
            saved = record.read_bytes()
            require(b"ci-output-5" in saved and b"ci-output-0" in saved, "saved route identity differs")
            self.retain(record, "picker-profile.v1")
            self.invoke("p09.cable-test", "fixture must not open a device")
            self.until("blocked physical output", lambda rows: self.sound(142) == 1)
            self.idle("picker route")
            self.invoke("p09.back")
            self.until("closed picker settings", lambda rows: "game.acapella" in rows)
            self.invoke("game.acapella")
            restored = self.until("reopened profile", lambda rows: "p09.vocal" in rows and self.sound(139) == 0)
            require(record.read_bytes() == saved and self.sound(152) != initial_voice, "saved picker profile lost")
            self.evidence["explicit_picker_verified"] = True
        else:
            self.invoke("studio.game", "separate Majestic adaptation")
            review = self.until("adaptation", lambda rows: "game.acapella" in rows and self.sound(100) == 1)
            self.check_visible("adaptation-880", review,
                ("game.acapella", "game.inspect", "game.steps", "game.policy",
                 "game.before", "game.after", "game.back"))
            self.idle("adaptation")
            self.capture("adaptation-880.png")
            self.call("retain review", "keep", id="game.inspect", key="old-review")
            self.invoke("game.inspect", "open actual change inspection")
            changes = self.until("changes", lambda rows: self.sound(119) == 1
                                 and "game.changes.source" in rows)
            self.check_visible("changes-880", changes,
                ("game.changes.back", "game.changes.source", "game.changes.up",
                 "game.changes.down"))
            self.capture("adaptation-changes-880.png")
            self.invoke("game.changes.back", "return from change inspection")
            self.until("review again", lambda rows: self.sound(119) == 0 and "game.inspect" in rows)
            stale = self.call("refuse stale review action", "retained-invoke",
                              allow_error=True, key="old-review")
            require(stale.get("ok") is False and stale.get("hresult") == -2147220991,
                    "retained review action remained authorized")
            require(self.sound(119) == 0, "stale action reopened inspection")
            self.call("focus review back", "focus", id="game.back")
            self.until("back focused", lambda rows: rows.get("game.back", {}).get("focused") is True)
            self.key(13)
            self.until("return after adaptation", lambda rows: "studio.performance" in rows)
            self.evidence["review_accessibility_verified"] = True
            self.invoke("studio.performance", "direct setup without F9")
            rows = self.until("setup", lambda rows: self.sound(129) == 0 and all(k in rows for k in SETUP))
            self.check_visible("setup-880", rows, SETUP)
            self.idle("setup")
            self.capture("setup-880.png")
            self.resize(1280,720)
            self.check_visible("setup-1280", self.read("wide setup"), SETUP)
            self.capture("setup-1280.png")
            self.resize()
            for mode in (MODES[1], MODES[2], MODES[0], MODES[0]):
                self.invoke(mode, "explicit mode " + mode)
                rows = self.until("mode selected", lambda rows: mode in rows and rows[mode]["name"].startswith("✓"))
                require(sum(rows[k]["name"].startswith("✓") for k in MODES) == 1, "ambiguous mode")
                self.idle("mode")
            self.invoke("p09.attach", "attach audio from real GUI action")
            self.until("vocal analysis", lambda rows: self.sound(130) == 1 and self.sound(131) > 0
                       and self.sound(140) == 0)
            self.idle("attachment")
            require(self.sound(132) == 0, "attachment activated without an explicit action")
            self.invoke("p09.enabled", "explicitly enable attached MP3")
            self.until("enabled draft", lambda rows: self.sound(132) == 1 and self.sound(138) == 1)
            self.invoke("p09.offset-up", "save positive vocal offset")
            self.until("positive offset", lambda rows: self.sound(133) == 100)
            self.invoke("p09.volume-down", "save per-song volume")
            self.invoke("p09.mode-chords", "save explicit chord mode")
            self.invoke("p09.save-track")
            self.invoke("p09.save-profile")
            self.until("saved", lambda rows: self.sound(138) == self.sound(139) == 0)
            saved = list(music.rglob("*.pnv"))
            require(len(saved) == 1, "one persistent vocal binding required")
            self.retain(saved[0], "saved-vocal.pnv")
            profile_record = music / "P09" / "acapella.v1"
            self.retain(profile_record, "saved-profile.v1")
            binding_bytes = saved[0].read_bytes()
            profile_bytes = profile_record.read_bytes()
            require(binding_bytes[:8] == b"PNVOCAL1"
                    and sha256(binding_bytes[:-32]).digest() == binding_bytes[-32:]
                    and binding_bytes[88] == 95
                    and struct.unpack_from("<q", binding_bytes, 89)[0] == 100,
                    "saved MP3 settings differ")
            self.capture("setup-attached-880.png")
            self.invoke("p09.target", "CI game selection safety")
            self.until("target refusal", lambda rows: self.sound(142) == 1 and self.sound(153) == 0)
            self.invoke("p09.cable-test", "CI physical cable test safety")
            self.until("cable refusal", lambda rows: self.sound(142) == 1 and self.sound(141) == 0)
            self.idle("physical guards")
            self.invoke("p09.live", "visible launch")
            live = self.until("launch", lambda rows: self.sound(129) == 2 and all(k in rows for k in
                       ("p09.target", "p09.arm", "p09.arm-midi", "p09.back")))
            for ident, start in (("vocal", "С вокалом"), ("midi", "Только MIDI")):
                node = live["p09.preflight." + ident]
                require(node["name"].startswith(start + " · старт ")
                        and "выберите игровое окно" in node["name"].lower()
                        and not node["offscreen"], "wrong independent preflight: " + ident)
            checklist = live["p09.preflight.settings"]
            require(all(part in checklist["name"] for part in
                        ("MP3: включён", "Профиль: сохранён", "Выход: не выбран", "Микр.:"))
                    and not checklist["offscreen"], "untruthful saved-settings preflight")
            self.evidence["separate_preflight_verified"] = True
            for ident, value in (("mic", "Отпущен"), ("midi", "Ожидание"),
                                 ("vocal", "Ожидание"), ("audio", "Не выбран"),
                                 ("sync", "Не начато")):
                node = live["p09.indicator." + ident]
                require(node["name"].endswith(": " + value) and not node["offscreen"],
                        "untruthful initial live indicator: " + ident)
            self.evidence["idle_indicators_verified"] = True
            self.idle("launch")
            self.capture("launch-880.png")
            self.invoke("p09.back", "return settings")
            self.until("settings returned", lambda rows: self.sound(129) == 0)
            self.invoke("p09.back", "discard panel object after saved changes")
            self.until("adaptation returned", lambda rows: self.sound(129) == -1
                       and "game.acapella" in rows)
            self.invoke("game.acapella", "reopen saved MP3 settings")
            restored = self.until("settings reloaded", lambda rows: self.sound(129) == 0
                                  and self.sound(130) == self.sound(132) == 1
                                  and self.sound(133) == 100
                                  and self.sound(138) == self.sound(139) == 0)
            require(restored["p09.mode-chords"]["name"].startswith("✓")
                    and saved[0].read_bytes() == binding_bytes
                    and profile_record.read_bytes() == profile_bytes,
                    "panel reopen changed saved settings")
            self.idle("reloaded")
            self.capture("setup-reloaded-880.png")
            self.evidence["persistent_mp3_settings_verified"] = True
        require(song.read_bytes() == source and assist_song.read_bytes() == playable
                and unpartitioned_song.read_bytes() == unpartitioned
                and vocal.read_bytes() == original_vocal,
                "navigation rewrote a source")
        self.client.finish()
        self.client = None
        self.close()
        self.evidence["passed"] = True

if __name__ == "__main__":
    proof = Proof(*sys.argv[1:])
    try:
        proof.run()
    except BaseException:
        proof.evidence["failure"] = traceback.format_exc()
        if proof.process is not None and proof.process.poll() is None:
            try:
                proof.capture("failure.png")
            except BaseException:
                pass
        raise
    finally:
        if proof.client is not None:
            proof.client.cleanup()
        if proof.process is not None and proof.process.poll() is None:
            proof.process.kill()
            proof.process.wait(timeout=10)
        (proof.output / "owner-workflow.json").write_text(
            json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
