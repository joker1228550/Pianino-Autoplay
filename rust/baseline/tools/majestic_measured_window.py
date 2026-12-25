#!/usr/bin/env python3
"""Exercise the actual default measured preparation, compatibility choice, and export/reopen."""
import json
from pathlib import Path
import sys
import time
import traceback

from accessibility_window import Client
from accessibility_receipt import require
from studio_owner_workflow_window import Proof, STUDIO
from majestic_measured_receipt import SCHEMA, fixture, decode, verify


class Measured(Proof):
    def __init__(self, exe, bank, midi, output, commit):
        super().__init__(exe, bank, midi, output, commit, "performance")
        self.route = "measured"
        self.evidence.update(schema=SCHEMA, route=self.route)

    def wait_measured(self, step, restored=0):
        rows = self.until(step, lambda r: self.sound(101) == self.sound(104) == self.sound(360) == 1
                          and "game.acoustic" in r and "game.sustain" in r)
        values = [self.sound(k) for k in (360, 103, 361, 362, 363)]
        require(values == [1, 3, 1, 1, 1000000] and self.sound(113) == restored
                and self.sound(102) == 100 and self.sound(106) == 0, "measured preparation: " + str(values))
        require("2 с" in rows["game.acoustic"]["name"] and "2 секунды" in rows["game.sustain"]["name"]
                and "game.tails" not in rows, "actual new profile not visible")
        self.idle(step)
        return rows, values

    def save_copy(self, path):
        self.invoke("game.save")
        self.until("explicit confirmation", lambda r: "game.confirm" in r)
        require(not path.exists(), "save occurred before confirmation")
        self.invoke("game.confirm")
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline and not path.exists():
            time.sleep(.05)
        require(path.is_file(), "separate MIDI missing")
        self.until("saved", lambda r: self.sound(110) == 1 and self.sound(106) == 0)
        return path.read_bytes()

    def run(self):
        work = self.output.parent / "measured-first"
        work.mkdir()
        (work / "Music").mkdir()
        source = work / "measured.mid"
        raw = fixture()
        source.write_bytes(raw)
        self.midi = source
        self.retain(source, "measured-source.mid")
        self.launch(work, work / "desktop-settings.v1")
        self.client = Client(self.output, self.evidence, startup_timeout=45, command_limit=8192)
        self.call("bind first", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.until("studio ready", lambda r: all(k in r for k in STUDIO))
        self.invoke("studio.game")
        rows, values = self.wait_measured("fresh default")
        self.evidence["measured_first"] = values
        self.check_visible("compact measured", rows, ("game.sustain", "game.policy", "game.tempo",
                                                     "game.apply", "game.save"))
        self.capture("majestic-measured-880.png")
        self.resize(1280, 720)
        self.check_visible("wide measured", self.read("wide measured"), ("game.sustain", "game.policy",
                           "game.tempo", "game.apply", "game.save"))
        self.capture("majestic-measured-1280.png")
        self.resize()
        self.invoke("game.sustain", "explicit legacy comparison")
        self.until("legacy", lambda r: self.sound(101) == 1 and self.sound(360) == 0)
        self.evidence["legacy"] = [self.sound(360), self.sound(103)]
        require(self.evidence["legacy"] == [0, 2], "legacy compatibility changed")
        self.capture("majestic-legacy-880.png")
        self.invoke("game.sustain", "return to measured")
        self.wait_measured("measured again")
        copy = source.with_suffix(".majestic.mid")
        value = self.save_copy(copy)
        decode(value, True)
        self.retain(copy, "measured-copy.mid")
        self.invoke("game.back")
        self.until("original studio", lambda r: "studio.game" in r and self.sound(111) == 3)
        require(source.read_bytes() == raw, "source changed")
        self.close()
        work = self.output.parent / "measured-second"
        work.mkdir()
        (work / "Music").mkdir()
        self.midi = copy
        self.launch(work, work / "desktop-settings.v1")
        self.call("bind restart", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.until("reopened studio", lambda r: "studio.game" in r)
        self.invoke("studio.game")
        _, values = self.wait_measured("reopened default", restored=3)
        self.evidence["measured_restored"] = values
        self.capture("majestic-measured-reopen-880.png")
        second = copy.with_suffix(".majestic.mid")
        require(self.save_copy(second) == value, "reopened MIDI changed")
        self.retain(second, "measured-copy-again.mid")
        require(copy.read_bytes() == value and source.read_bytes() == raw, "source was modified")
        self.client.finish()
        self.client = None
        self.close()
        self.evidence["passed"] = True


if __name__ == "__main__":
    proof = Measured(*sys.argv[1:])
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
    print(json.dumps(verify(proof.output, proof.evidence["commit"], proof.evidence["exe_sha256"]), sort_keys=True))
