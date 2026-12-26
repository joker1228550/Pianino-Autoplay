#!/usr/bin/env python3
"""Owned current-EXE R2 navigation, preparation, UIA lifetime and raster proof.

Only repository fixtures, an isolated profile, real product UIA patterns and
owned keyboard messages are used. This is software evidence, not manual visual
acceptance or a physical keyboard, audio-device or game-input measurement.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import time

from accessibility_receipt import require, tree
from accessibility_window import Client
from browser_window import Win32
from desktop_settings_window import Proof as NativeProof

ROOT = Path(__file__).resolve().parents[3]
NAVIGATION = tuple("r2.nav." + key for key in (
    "studio", "learning", "midi-catalog", "notes-catalog", "import",
    "recognition", "settings", "help"))
MODES = tuple("r2.mode." + key for key in ("automatic", "assisted", "manual"))
DESTINATIONS = ("r2.destination.computer", "r2.destination.game")
TRANSPORT = ("studio.play", "studio.pause", "studio.stop", "studio.volume")
LEGACY = {"home.open", "home.new", "home.music", "studio.music", "studio.source",
          "studio.versions", "studio.new", "studio.controls", "studio.game",
          "studio.performance", "studio.assist", "studio.sound"}
SIZES = ((880, 520), (1366, 768), (1920, 1080))
SOURCES = (
    "rust/baseline/tools/r2_shell_window.py",
    "rust/baseline/tools/accessibility_client.cs",
    "rust/baseline/tools/accessibility_client.ps1",
    "rust/baseline/tools/accessibility_window.py",
    "rust/baseline/tools/desktop_settings_window.py",
    "rust/crates/neon/src/studio_shell.rs",
    "rust/crates/neon/src/win/r2.rs",
    "rust/crates/neon/src/canvas/r2.rs",
    "rust/crates/neon/src/win/accessibility/r2.rs",
    "rust/crates/neon/src/win/accessibility/scene.rs",
    "rust/crates/neon/src/win/accessibility/actions.rs",
    "rust/crates/neon/src/win/manual.rs",
    "rust/crates/neon/src/win/calibrate.rs",
    "rust/crates/neon/src/win/calibrate/exercise.rs",
    "rust/crates/neon/src/canvas/calibrate/skills.rs",
    "rust/crates/neon/src/win/piano_edit.rs",
    "rust/crates/neon/src/win/source.rs",
    "rust/crates/neon/src/win/notice_bridge.rs",
    "rust/crates/neon/src/notes/roll_edit.rs",
    "rust/fixtures/owner-assist-chords.hex",
)


class Proof(NativeProof):
    def __init__(self, exe, bank, midi, output, commit):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        self.output = Path(output).resolve() / "shell"
        self.output.mkdir(parents=True, exist_ok=False)
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact source commit required")
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.waiting_for, self.expected = "initialization", {}
        self.started = time.monotonic()
        self.evidence = dict(
            schema="pianino.r2-shell.native.v1", commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            supplied_midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            physical_input=False, physical_sound=False, physical_game=False,
            native_acceptance=False, narrator_manual=False, passed=False,
            clean_exits=0, commands=[], observations=[], captures=[], sources=[])
        for name in SOURCES:
            data = (ROOT / name).read_bytes()
            pinned = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT)
            require(data == pinned, "uncommitted R2 proof input: " + name)
            self.evidence["sources"].append(dict(file=name, sha256=sha256(data).hexdigest()))

    def call(self, label, operation, **arguments):
        self.waiting_for = label
        return self.client.call(label, operation, **arguments)

    def read(self, label):
        # Only a transient read may be retried. Never repeat an invocation.
        for attempt in range(3):
            response = self.call(label + f".read{attempt}", "snapshot", allow_error=True)
            if response.get("ok") is True:
                return tree(response["result"], self.process.pid)
            require(response.get("error") == "System.Windows.Automation.ElementNotAvailableException"
                    and response.get("hresult") == -2147220991,
                    f"unexpected UIA snapshot failure: {response}")
            if attempt < 2:
                time.sleep(.05)
        raise AssertionError("R2 snapshot remained unavailable: " + label)

    def until(self, label, predicate, seconds=12):
        latest = None
        def ready():
            nonlocal latest
            latest = self.read(label)
            return predicate(latest)
        self.wait(ready, label, seconds=seconds)
        return latest

    def invoke(self, identity, label=None):
        self.call(label or identity, "invoke", id=identity)

    def quiet(self, label, frame=None):
        values = {str(key): self.metric(key) for key in (0, 43, 316, 740, 741, 979, 981)}
        require(values["43"] == 0 and values["740"] == values["979"] == 0
                and values["741"] == 0,
                "preparation started audio or changed playback phase: " + label)
        if frame is not None:
            require(values["0"] == frame, "navigation changed source position: " + label)
        self.evidence["observations"].append(dict(step=label, values=values,
            command=len(self.evidence["commands"])))

    def contract(self, label, rows, loaded, learning=False):
        require(not LEGACY.intersection(rows), "hidden legacy targets in R2 tree: " + label)
        require(set(NAVIGATION).issubset(rows), "missing permanent navigation: " + label)
        require(set(TRANSPORT).issubset(rows) == loaded, "wrong transport visibility: " + label)
        require(set(MODES).issubset(rows) == (loaded and not learning), "wrong mode visibility: " + label)
        if loaded:
            require(rows["studio.play"]["name"] == "Начать", "transport paint/UIA label differs")
        if loaded and not learning:
            for group, choices in (("r2.modes", MODES), ("r2.destinations", DESTINATIONS)):
                require(rows[group]["selection_required"] and not rows[group]["multiple_selection"],
                        "R2 required single selection differs")
                require(len(rows[group]["selection"]) == 1, "R2 selected choice missing")
                for identity in choices:
                    node = rows[identity]
                    require(node["control_type"] == 50007 and 10010 in node["patterns"]
                            and node["selection_container"] == group,
                            "R2 mode/destination selection semantics differ")
        root = rows["pianino.studio"]["bounds"]
        targets = [(identity, node) for identity, node in rows.items()
                   if identity.startswith("r2.") and node["focusable"]]
        checked = []
        for identity, node in targets:
            x, y, width, height = node["bounds"]
            rx, ry, rw, rh = root
            require(width > 0 and height > 0 and not node["offscreen"]
                    and rx <= x and ry <= y and x + width <= rx + rw and y + height <= ry + rh,
                    "R2 action outside client: " + identity)
            for other, bounds in checked:
                ox, oy, ow, oh = bounds
                require(x + width <= ox or ox + ow <= x or y + height <= oy or oy + oh <= y,
                        "R2 primary actions overlap: " + identity + " " + other)
            checked.append((identity, node["bounds"]))
            # The larger WM_PRINTCLIENT rasters may extend beyond the CI
            # desktop. Global ElementFromPoint is checked at the fully visible
            # baseline size; shared client geometry is checked at every size.
            if node["enabled"] and self.size == SIZES[0]:
                result = self.call(label + ".point." + identity, "point", x=x + width / 2, y=y + height / 2)
                require(result["result"]["automation_id"] == identity,
                        "R2 painted rectangle and UIA hit differ: " + identity)
        self.evidence["observations"].append(dict(step=label, size=list(self.size),
            actions=[dict(id=identity, bounds=node["bounds"], enabled=node["enabled"])
                     for identity, node in targets], command=len(self.evidence["commands"])))

    def selected(self, identity, label):
        rows = self.until(label, lambda rows: rows.get(identity, {}).get("selected") is True)
        group = "r2.modes" if identity in MODES else "r2.destinations"
        require(rows[group]["selection"] == [identity], "selection did not replace the prior choice")
        return rows

    def stale(self, key, operation, label):
        response = self.call(label, operation, key=key, allow_error=True)
        require(response.get("ok") is False
                and response.get("error") == "System.Windows.Automation.ElementNotAvailableException"
                and response.get("hresult") == -2147220991,
                "retained R2 action remained callable: " + label)

    def bind(self):
        self.ui.foreground(self.hwnd)
        self.call("bind owned R2", "bind", hwnd=int(self.hwnd), pid=self.process.pid)

    def editor_visit(self, frame, duration, source):
        # Read actual document fields/history, not the pending roll preview.
        keys = (30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 47)
        before = {str(key): self.metric(key) for key in keys}
        require(before["30"] == 0 and before["42"] == 0, "editor requires the unedited source")
        self.invoke("r2.editor", "R2 Editor opens the actual source draft roll")
        rows = self.until("R2 roll visible", lambda rows: "roll.surface" in rows and "roll.cancel" in rows)
        require(not set(MODES).intersection(rows) and self.metric(30) == 2,
                "R2 Editor did not acquire the source-card draft")
        notes = {identity: node["name"] for identity, node in rows.items()
                 if identity.startswith("roll.note.")}
        require(notes and rows["roll.surface"]["enabled"] and not rows["roll.apply"]["enabled"],
                "actual selected source notes or unchanged roll state are missing")
        revision = self.ui.message(self.hwnd, 0x816b, 7)
        self.call("focus actual roll surface", "focus", id="roll.surface")
        self.key(0x26)  # One visible semitone preview, never Apply.
        changed = self.until("roll preview changed", lambda rows: rows["roll.apply"]["enabled"])
        preview_notes = {identity: node["name"] for identity, node in changed.items()
                         if identity.startswith("roll.note.")}
        require(preview_notes != notes and self.ui.message(self.hwnd, 0x816b, 7) == revision
                and self.metric(42) == 0 and self.midi.read_bytes() == source,
                "roll preview failed or mutated the source project")
        self.quiet("Editor preview preserves idle source player", frame)
        self.capture("editor-preview-880.png")
        self.invoke("roll.cancel", "cancel the actual pending roll preview")
        self.until("roll restored source card", lambda rows: "roll.surface" not in rows and self.metric(30) == 2)
        self.key(27)
        self.wait(lambda: self.metric(30) == 1, "cancel source card")
        self.key(27)
        self.until("Editor returns to R2", lambda rows: set(MODES).issubset(rows))
        after = {str(key): self.metric(key) for key in keys}
        require(after == before and self.metric(316) == duration and self.midi.read_bytes() == source,
                "Editor cancellation changed notes/history/source bytes or duration")
        self.quiet("Editor return preserves source seek", frame)
        self.evidence["observations"].append(dict(step="Editor preview cancelled and source restored",
            before=before, after=after, notes_before=notes, notes_preview=preview_notes,
            project_revision=revision, source_sha256=sha256(source).hexdigest(),
            command=len(self.evidence["commands"])))

    def assessment_visit(self, frame, duration, source, home=False):
        location = "empty home" if home else "loaded source"
        require(self.metric(315) == int(home) and self.metric(981) == 0 and self.metric(404) == -1,
                "bootstrap probe unexpectedly already has Practice or a selected Skill")
        rows = self.read(location + " assessment before any practice")
        require(rows["r2.learning.assess"]["enabled"],
                "first assessment still requires an existing practice or Skill")
        keys = (30, 31, 32, 33, 34, 35, 37, 38, 39, 40, 41, 42, 47)
        before = {str(key): self.metric(key) for key in keys}
        self.invoke("r2.learning.assess", "open first assessment from " + location)
        self.until(location + " independent assessment Ready", lambda rows:
            self.metric(400) == 1 and "studio.play" not in rows
            and not any(identity.startswith(("r2.", "home.")) for identity in rows))
        require(self.metric(981) == 0 and self.metric(401) == 0 and self.metric(404) == -1,
                "opening assessment created Practice, selected Skill or started the key test")
        self.quiet("assessment Ready does not start audio or the source", frame)
        self.capture("assessment-home-ready-880.png" if home else "assessment-ready-880.png")
        self.key(27)
        self.until("assessment cancelled to same R2 " + location, lambda rows:
            self.metric(400) == 0 and rows.get("r2.learning.assess", {}).get("enabled") is True)
        after = {str(key): self.metric(key) for key in keys}
        require(after == before and self.metric(315) == int(home)
                and self.metric(316) == duration and self.metric(981) == 0
                and self.metric(404) == -1 and self.midi.read_bytes() == source,
                "assessment navigation changed the document, practice or selected Skill")
        self.quiet("assessment Escape preserves source seek", frame)
        self.evidence["observations"].append(dict(step="first assessment opens without Practice and cancels",
            location=location, before=before, after=after, ready_page=1, closed_page=0, practice_before=0,
            practice_after=0, skill_before=-1, skill_after=-1, key_test_started=False,
            physical_assessment=False, source_sha256=sha256(source).hexdigest(),
            command=len(self.evidence["commands"])))

    def keyboard_tab_contract(self, frame):
        # Clear an earlier UIA focus ticket with an ordinary owned background
        # click. This checks the native Tab handler used without a UIA client.
        self.click(320, 65)
        expected = {"r2.notifications", "studio.play", "studio.volume", "studio.seek", "studio.compact.song.43"}
        visited, samples, bell = set(), [], False
        for step in range(64):
            self.key(9)
            rows = self.read(f"native Tab {step}")
            focused = [identity for identity, node in rows.items() if node["focused"]]
            visited.update(focused)
            samples.append(focused)
            if "r2.notifications" in focused and not bell:
                # Activate only the actually focused shared-geometry bell.
                # Never infer this action from a fixed Tab count or slot.
                self.key(13)
                self.wait(lambda: self.ui.message(self.hwnd, 0x8162, 6) == 1,
                          "Tab reaches and opens the actual notification bell")
                panel = self.ui.message(self.hwnd, 0x8162, 2)
                require(panel in self.ui.find(self.process, "Pianino.Neon.Notifications.Center"),
                        "keyboard bell escaped the owned notification centre")
                self.ui.message(panel, 0x10)
                self.wait(lambda: self.ui.message(self.hwnd, 0x8162, 6) == 0,
                          "owned notification centre closed")
                self.ui.foreground(self.hwnd)
                bell = True
                self.quiet("Tab bell navigation preserves source", frame)
            if expected <= visited and bell:
                break
        require(expected <= visited and bell,
                f"native Tab omitted R2 controls: missing={sorted(expected - visited)}, bell={bell}")
        self.quiet("Tab reaches transport and compact library without playing", frame)
        self.evidence["observations"].append(dict(step="native Tab reaches transport library bell",
            sequence=samples, targets=sorted(expected), bell_opened=bell,
            command=len(self.evidence["commands"])))

    def run(self, work):
        source = bytes.fromhex((ROOT / "rust/fixtures/owner-assist-chords.hex").read_text(encoding="ascii"))
        music = work / "Music"
        music.mkdir()
        self.midi = music / "R2 source phrase.mid"
        self.midi.write_bytes(source)
        index = bytearray(b"PNMUSIC1" + struct.pack("<QII", 44, 1, 0))
        index.extend(struct.pack("<QB", 43, 0) + sha256(source).digest())
        for value in ("R2 source phrase", str(self.midi)):
            encoded = value.encode("utf-8")
            index.extend(struct.pack("<I", len(encoded)) + encoded)
        (music / "music.pnlib").write_bytes(index + sha256(index).digest())
        self.evidence["midi_sha256"] = sha256(source).hexdigest()
        self.extra_environment = {"APPDATA": str(work / "Roaming"),
            "PIANINO_RECOVERY_DIR": str(work / "Versions"),
            "PIANINO_PRACTICE_DIR": str(work / "Practice")}
        profile = work / "LocalAppData/PianinoStudio/NeonPreview/desktop-settings.v1"
        self.launch(work, profile, song=False)
        self.client = Client(self.output, self.evidence, startup_timeout=45, command_limit=8192)
        self.bind()
        rows = self.until("empty R2", lambda rows: "r2.open" in rows)
        self.contract("empty-880", rows, loaded=False)
        self.capture("home-880.png")
        self.invoke("r2.nav.learning")
        rows = self.until("empty learning", lambda rows: "r2.learning.fragment" in rows)
        self.contract("empty-learning-880", rows, loaded=False)
        require(rows["r2.learning.assess"]["enabled"]
                and not rows["r2.learning.fragment"]["enabled"],
                "first assessment must be available before choosing a composition; fragment needs one")
        self.quiet("empty learning does not start", 0)
        self.capture("learning-empty-880.png")
        self.assessment_visit(self.metric(0), self.metric(316), source, home=True)
        self.close()

        self.launch(work, profile)
        self.bind()
        rows = self.until("source R2", lambda rows: set(MODES).issubset(rows))
        for width, height in SIZES:
            self.resize(width, height)
            rows = self.until(f"studio-{width}", lambda rows: set(MODES).issubset(rows))
            self.contract(f"studio-{width}", rows, loaded=True)
            self.capture(f"studio-{width}.png")
        self.resize(880, 520)
        rows = self.read("before prepare")
        require("studio.seek" in rows and rows["studio.seek"]["range"][2] > .1,
                "source must have a real seekable duration")
        self.call("cue without playback", "range", id="studio.seek", number=.1)
        self.wait(lambda: self.metric(0) == 4410, "source cue")
        frame, duration = self.metric(0), self.metric(316)
        self.assessment_visit(frame, duration, source)
        self.editor_visit(frame, duration, source)
        self.keyboard_tab_contract(frame)
        self.call("retain automatic mode", "keep", id=MODES[0], key="old-mode")
        for mode in MODES[1:]:
            self.call("select " + mode, "select", id=mode)
            self.selected(mode, "selected " + mode)
            self.quiet(mode + " preparation", frame)
        self.stale("old-mode", "retained-select", "mode revision rejects retained selection")
        self.call("destination game", "select", id=DESTINATIONS[1])
        self.selected(DESTINATIONS[1], "game destination prepared")
        self.quiet("destination does not start game", frame)
        self.call("destination computer", "select", id=DESTINATIONS[0])
        self.selected(DESTINATIONS[0], "computer destination prepared")
        self.call("retain source root navigation", "keep", id="r2.nav.learning", key="old-learning")
        self.invoke("r2.nav.learning")
        rows = self.until("learning keeps document", lambda rows: "r2.learning.fragment" in rows)
        self.contract("loaded-learning-880", rows, loaded=True, learning=True)
        self.quiet("learning keeps source position", frame)
        require(self.metric(316) == duration and self.metric(315) == 0, "learning replaced source document")
        self.capture("learning-880.png")
        self.stale("old-learning", "retained-invoke", "page revision rejects retained invocation")
        self.key(27)
        self.until("Escape returns to source", lambda rows: set(MODES).issubset(rows))
        self.call("focus automatic choice", "focus", id=MODES[0])
        self.until("automatic has focus", lambda rows: rows[MODES[0]]["focused"])
        self.key(32)
        self.selected(MODES[0], "keyboard uses the visible automatic choice")
        self.quiet("keyboard selection does not play", frame)
        self.call("select local manual", "select", id=MODES[2])
        self.selected(MODES[2], "manual selected")
        self.invoke("studio.play", "explicit Start opens source manual guide")
        self.wait(lambda: self.metric(143) == 12 and self.metric(142) == 0, "manual guide from actual 12-note source")
        self.quiet("manual visit does not start its player", 0)
        self.capture("manual-source-880.png")
        self.key(27)
        self.until("manual returns to R2 source", lambda rows: set(MODES).issubset(rows))
        self.quiet("manual restores original source player", frame)
        require(self.metric(316) == duration and self.midi.read_bytes() == source,
                "manual visit changed source duration or bytes")
        self.call("retain final root", "keep", id="pianino.studio", key="final-root")
        self.close()
        self.stale("final-root", "retained", "closed R2 root invalidated")
        self.client.finish()
        self.client = None
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    arguments = parser.parse_args()
    proof = Proof(arguments.exe, arguments.bank, arguments.midi, arguments.output, arguments.commit)
    with tempfile.TemporaryDirectory(prefix="pianino-r2-shell-") as directory:
        try:
            proof.run(Path(directory))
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
            (proof.output / "check.json").write_text(
                json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(dict(passed=proof.evidence["passed"], captures=len(proof.evidence["captures"]),
                         native_acceptance=False)))


if __name__ == "__main__":
    main()
