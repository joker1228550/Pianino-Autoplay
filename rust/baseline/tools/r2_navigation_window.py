#!/usr/bin/env python3
"""Bounded real R2 navigation, original nine-note fixture, no physical devices.

Every navigation uses native UIA or the owned window's ordinary mouse/key
route. Saved pixels are actual WM_PRINTCLIENT frames, never reconstructed UI.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import struct
import traceback

from accessibility_receipt import require
from accessibility_window import Client
from assist_owner_window import AssistPanel
from assist_owner_receipt import PANEL_CLASS
from attempt_review_receipt import fixture_bytes
from studio_owner_workflow_window import Proof as OwnerProof

NAV = tuple("navigation." + name for name in
            ("studio", "learning", "midi", "notes", "import", "recognition", "settings", "help"))
HEADER = ("studio.mode.automatic", "studio.mode.assisted", "studio.mode.manual",
          "studio.place.computer", "studio.place.game", "studio.learning", "studio.sound", "studio.mapping")


class Proof(OwnerProof):
    def run(self):
        self.evidence["schema"] = "pianino.r2-navigation.native.v1"
        self.evidence["scope"] = "header, persistent Studio/Home navigation, learning entry, manual return, game preparation"
        self.evidence["full_r2_accepted"] = False
        work = self.output / "work"
        music = work / "Music"
        music.mkdir(parents=True)
        self.midi = music / "Original nine-note exercise.mid"
        source = fixture_bytes()
        self.midi.write_bytes(source)
        self.evidence["fixture_sha256"] = sha256(source).hexdigest()
        index = bytearray(b"PNMUSIC1" + struct.pack("<QII", 44, 1, 0))
        index.extend(struct.pack("<QB", 43, 0) + sha256(source).digest())
        for value in ("Original nine-note exercise", str(self.midi)):
            encoded = value.encode("utf-8")
            index.extend(struct.pack("<I", len(encoded)) + encoded)
        (music / "music.pnlib").write_bytes(index + sha256(index).digest())
        self.launch(work, work / "desktop-settings.v1", song=False)
        self.client = Client(self.output, self.evidence, startup_timeout=45, command_limit=8192)
        self.call("bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        home = self.until("home-sections", lambda nodes: all(key in nodes for key in NAV))
        self.check_visible("home-sections", home, NAV)
        require(home[NAV[1]]["name"] == "Обучение", "learning is not second")
        self.capture("home-880.png")
        self.invoke("navigation.learning", "learning from empty Home")
        learning = self.until("standalone-learning", lambda nodes: "learning.step.0" in nodes)
        require("learning.step.7" in learning and not learning["learning.step.2"]["enabled"],
                "empty learning availability differs")
        if "Virtual Piano" in learning["learning.step.7"]["name"]:
            self.invoke("learning.step.7", "explicit Studio layout")
            self.until("Studio assessment unavailable", lambda nodes: not nodes["learning.step.0"]["enabled"])
        self.invoke("learning.step.7", "explicit Virtual Piano layout")
        self.until("Virtual assessment available", lambda nodes: nodes["learning.step.0"]["enabled"]
                   and "Virtual Piano" in nodes["learning.step.7"]["name"])
        self.idle("standalone learning")
        self.capture("learning-empty-880.png")
        self.invoke("learning.step.0", "standalone skill assessment")
        self.wait(lambda: self.metric(400) == 1, "actual skill assessment page")
        self.idle("assessment prepared")
        self.capture("assessment-empty-880.png")
        self.key(27)
        self.until("assessment return", lambda nodes: "home.music" in nodes)
        self.invoke("home.music", "open source library")
        self.until("source library", lambda nodes: "library.song.43" in nodes)
        self.invoke("library.song.43", "open original source")
        studio = self.until("source ready", lambda nodes: all(key in nodes for key in HEADER))
        self.check_visible("header-and-rail-880", studio, NAV + HEADER)
        require(studio["studio.mode.automatic"]["selected"]
                and studio["studio.place.computer"]["selected"], "default selections differ")
        self.idle("source ready")
        self.capture("header-880.png")
        # The opened source keeps the same labelled rail as Home. Verify its
        # actual keyboard and pointer routes without reopening the document.
        original_duration = self.metric(316)
        self.call("focus Studio learning rail", "focus", id="navigation.learning")
        self.key(13)
        self.until("rail keyboard opened learning", lambda nodes: "learning.step.6" in nodes)
        self.invoke("learning.step.6", "return after rail keyboard")
        studio = self.until("rail keyboard source return", lambda nodes: all(key in nodes for key in NAV + HEADER))
        x, y, w, h = studio["navigation.learning"]["bounds"]
        root = studio["pianino.studio"]["bounds"]
        self.click(round(x - root[0] + w / 2), round(y - root[1] + h / 2))
        self.until("rail pointer opened learning", lambda nodes: "learning.step.6" in nodes)
        self.invoke("learning.step.6", "return after rail pointer")
        studio = self.until("rail pointer source return", lambda nodes: all(key in nodes for key in NAV + HEADER))
        require(self.metric(286) == 43 and self.metric(316) == original_duration,
                "rail visit replaced the opened document")
        self.idle("persistent rail returned without playback")
        rail_right = max(studio[key]["bounds"][0] + studio[key]["bounds"][2] for key in NAV)
        for key in ("studio.play", "studio.pause", "studio.stop", "studio.seek", "studio.compact"):
            require(key in studio and studio[key]["bounds"][0] > rail_right,
                    "Studio workspace overlaps the navigation rail: " + key)
        self.evidence["observations"].append(dict(step="rail source and workspace preserved",
            duration=original_duration, library=43, rail_right=rail_right,
            controls={key: studio[key]["bounds"] for key in
                      ("studio.play", "studio.pause", "studio.stop", "studio.seek", "studio.compact")}))
        # Releasing a captured volume drag over navigation must reach the
        # transport cleanup. A rail/header hit must not swallow mouse-up.
        for destination in ("navigation.learning", "studio.learning"):
            studio = self.read("before captured drag " + destination)
            root = studio["pianino.studio"]["bounds"]
            volume = studio["studio.volume"]["range"][0]
            def point(key):
                x, y, width, height = studio[key]["bounds"]
                return round(x - root[0] + width / 2) | (round(y - root[1] + height / 2) << 16)
            self.ui.message(self.hwnd, 0x201, 1, point("studio.volume"))
            self.until("captured volume drag acquired " + destination, lambda nodes:
                       all(key in nodes and not nodes[key]["enabled"] for key in NAV)
                       and abs(nodes["studio.volume"]["range"][0] - 50) <= 1)
            self.ui.message(self.hwnd, 0x200, 1, point(destination))
            self.ui.message(self.hwnd, 0x202, 0, point(destination))
            self.until("captured drag released " + destination, lambda nodes:
                       all(nodes.get(key, {}).get("enabled") for key in NAV)
                       and "learning.step.0" not in nodes)
            require(self.metric(286) == 43 and self.metric(316) == original_duration,
                    "captured drag navigated away from its source")
            self.idle("captured drag " + destination)
            self.call("restore explicit volume " + destination, "range", id="studio.volume", number=volume)
        self.resize(1366, 768)
        self.until("opened Studio 1366", lambda nodes: all(key in nodes for key in NAV + HEADER))
        self.capture("studio-1366.png")
        self.resize(1920, 1080)
        # The native client may exceed the CI desktop. Global FromPoint is
        # already checked at 880; wide bounds and pixels remain the real app.
        wide = self.read("wide-header")
        origin = wide["pianino.studio"]["bounds"]
        right = origin[0]
        for key in HEADER:
            node = wide[key]
            x, y, width, height = node["bounds"]
            require(node["enabled"] and not node["offscreen"] and x >= right
                    and x + width <= origin[0] + origin[2] and width > 0 and height > 0,
                    "wide header bounds overlap or escape: " + key)
            right = x + width
        self.evidence["observations"].append(dict(step="header-1920",
            actions=[dict(id=key, name=wide[key]["name"], bounds=wide[key]["bounds"]) for key in HEADER]))
        self.capture("header-1920.png")
        self.resize()
        self.call("set source cue", "range", id="studio.seek", number=0.125)
        self.wait(lambda: self.metric(0) > 0, "source cue selected")
        source_frame, source_duration = self.metric(0), self.metric(316)
        self.call("focus manual choice", "focus", id="studio.mode.manual")
        self.key(13)
        self.until("manual ready", lambda nodes: "manual.back" in nodes and self.metric(140) == 0)
        self.idle("manual selection")
        self.capture("manual-880.png")
        self.invoke("manual.back", "restore source after manual")
        studio = self.until("source restored", lambda nodes: "studio.mode.manual" in nodes)
        require(self.metric(0) == source_frame and self.metric(316) == source_duration,
                "manual return changed the saved source cue or duration")
        self.evidence["observations"].append(dict(step="manual source restored",
            frame=source_frame, duration=source_duration, library=self.metric(286)))
        self.call("restore cue start", "range", id="studio.seek", number=0)
        self.idle("manual return")
        # A real mouse click follows the same guarded path as UIA and Enter.
        x, y, w, h = studio["studio.mode.manual"]["bounds"]
        root = studio["pianino.studio"]["bounds"]
        self.click(round(x - root[0] + w / 2), round(y - root[1] + h / 2))
        self.until("mouse manual ready", lambda nodes: "manual.back" in nodes)
        self.key(27)
        self.until("mouse return", lambda nodes: "studio.mode.assisted" in nodes)
        self.invoke("studio.mode.assisted", "prepare assisted choice")
        self.wait(lambda: len(self.ui.find(self.process, PANEL_CLASS)) == 1, "native Assist settings", 20)
        hwnd = self.ui.find(self.process, PANEL_CLASS)[0]
        panel = AssistPanel(self.process, hwnd, self.hwnd)
        panel.geometry()
        self.call("bind Assist settings", "bind-native-settings", pid=self.process.pid, hwnd=int(hwnd))
        self.assist_native = True
        self.until("actual Assist controls", lambda nodes: "1007" in nodes)
        self.idle("Assist selection does not start")
        self.evidence["captures"].append(panel.capture(self.output / "assist-choice.png"))
        self.invoke("1007", "cancel Assist selection")
        self.wait(lambda: not self.ui.find(self.process, PANEL_CLASS), "Assist settings closed", 20)
        self.call("rebind Studio", "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        self.assist_native = False
        self.until("cancel kept automatic", lambda nodes: nodes.get("studio.mode.automatic", {}).get("selected") is True)
        self.invoke("studio.learning", "learning from source")
        self.until("source learning", lambda nodes: "learning.step.0" in nodes)
        self.idle("source learning")
        self.capture("learning-source-880.png")
        self.invoke("learning.step.6", "return from learning")
        self.until("return from learning", lambda nodes: "studio.place.game" in nodes)
        self.invoke("studio.place.game", "independent game destination")
        self.until("game automatic", lambda nodes: nodes.get("p09.mode", {}).get("name", "").startswith("✓"))
        self.idle("game destination")
        self.capture("game-automatic-880.png")
        self.invoke("p09.back", "leave vocal setup")
        self.until("game draft", lambda nodes: "game.back" in nodes)
        self.invoke("game.back", "return from game preparation")
        game = self.until("game selection retained", lambda nodes: "studio.mode.manual" in nodes)
        require(game["studio.place.game"]["selected"]
                and game["studio.mode.assisted"]["enabled"], "ordinary fixed Game Assist is unavailable")
        self.invoke("studio.mode.manual", "manual game preparation")
        self.until("game manual", lambda nodes: nodes.get("p09.mode-manual", {}).get("name", "").startswith("✓"))
        self.idle("manual game destination")
        self.invoke("p09.back", "leave manual game setup")
        self.until("manual game draft", lambda nodes: "game.back" in nodes)
        self.invoke("game.back", "return manual game selection")
        self.until("manual game retained", lambda nodes: nodes.get("studio.mode.manual", {}).get("selected") is True)
        self.invoke("studio.place.computer", "preserve manual mode when changing destination")
        self.until("manual computer ready", lambda nodes: "manual.back" in nodes)
        self.idle("destination changed without playback")
        self.invoke("manual.back", "return to original source")
        self.until("final source", lambda nodes: nodes.get("studio.place.computer", {}).get("selected") is True)
        studio = self.read("prepare compact Assist toolbar")
        if "Virtual Piano" in studio["studio.mapping"]["name"]:
            self.invoke("studio.mapping", "select Studio for original Assist exercise")
        self.invoke("studio.mode.assisted", "open toolbar exercise choices")
        self.assist_choices("toolbar exercise")
        self.wait(lambda: self.metric(0) > 0, "explicit Assist Start reached its transport", 20)
        self.invoke("studio.stop", "stop toolbar exercise")
        studio = self.until("compact idle Assist toolbar", lambda nodes:
            nodes.get("studio.assist", {}).get("name") == "Выйти из Assist"
            and nodes["studio.assist"]["enabled"] and "studio.source" in nodes)
        self.check_visible("Assist exit and Notes remain separate", studio,
                           NAV + ("studio.assist", "studio.source"))
        self.capture("assist-toolbar-880.png")
        x, y, width, height = studio["studio.source"]["bounds"]
        root = studio["pianino.studio"]["bounds"]
        self.click(round(x - root[0] + width / 2), round(y - root[1] + height / 2))
        self.until("Notes pointer opened original source", lambda nodes: "source.notes" in nodes)
        self.key(27)
        studio = self.until("Notes returned to retained Assist", lambda nodes:
            nodes.get("studio.assist", {}).get("name") == "Выйти из Assist")
        x, y, width, height = studio["studio.assist"]["bounds"]
        root = studio["pianino.studio"]["bounds"]
        self.click(round(x - root[0] + width / 2), round(y - root[1] + height / 2))
        self.until("explicit Assist exit restored source", lambda nodes:
                   nodes.get("studio.mode.automatic", {}).get("selected") is True)
        require(self.midi.read_bytes() == source and self.metric(286) == 43,
                "navigation changed source or library identity")
        self.idle("final source")
        self.close()
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit, "assist")
    try:
        proof.run()
    except BaseException:
        proof.evidence["failure"] = traceback.format_exc()
        proof.evidence["failure_state"] = proof.failure_state()
        raise
    finally:
        if proof.process is not None and proof.process.poll() is None:
            try:
                proof.close()
            except BaseException:
                proof.process.kill()
                proof.process.wait(timeout=10)
        if proof.client is not None:
            proof.client.cleanup()
        (proof.output / "r2-navigation.json").write_text(
            json.dumps(proof.evidence, ensure_ascii=False, indent=2), encoding="utf-8")


if __name__ == "__main__":
    main()
