#!/usr/bin/env python3
"""Native P02 category visibility. No audio, scorer or source mutation is run.

Usage: score_parts_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
Owned checkbox clicks and keyboard messages are software input, not physical
hardware evidence. Retained images are the actual owned destination raster.
"""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from r2_personal_assist_window import Proof as PersonalProof
from score_fragment_receipt import button, library_song, owned_surface, stale_refusal
from score_parts_receipt import (CAPTURES, FLAGS, HUMAN, PROGRAM, PROCESS, SCHEMA,
    part_surface, source_binding)


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.nodes = {}
        self.deadline = self.started+240
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit), pointer=[], **dict.fromkeys(FLAGS, False))

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline-time.monotonic()
        require(remaining > 0, "P02 visibility exceeded its 240 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic()+12 < self.deadline, "P02 UIA call cannot fit deadline")
        return super().call(label, op, **args)

    def observe(self, step, *, check=None, phase="Ready"):
        require(phase == "Ready", "P02 visibility never starts a take")
        self.nodes = super().observe(step, check=check, phase=phase)
        if self.kind == "studio": owned_surface(self.nodes, dict(pid=self.process.pid, hwnd=int(self.hwnd)))
        self.evidence["observations"][-1]["parts"] = dict(shown=[self.review(28), self.review(29)],
            owner=self.review(27), active=self.review(17),
            assigned=[self.ui.message(self.hwnd, 0x816a, 26, i) for i in range(9)] if self.metric(981) else None)
        return self.nodes

    def invoke(self, label, identity):
        if identity in ("library.song.43", "library.song.44"): library_song(self.nodes, identity)
        else: button(self.nodes, identity)
        self.owned()
        self.call(label, "invoke", id=identity)

    def parts(self, step, shown):
        def ready(nodes):
            try:
                assigned = [self.ui.message(self.hwnd, 0x816a, 26, i) for i in range(9)]
                part_surface(nodes, shown, assigned)
                return [self.review(28), self.review(29)] == list(shown)
            except ValueError:
                return False
        return self.observe(step, check=ready)

    def toggle(self, label, identity):
        row = self.evidence["observations"][-1]
        part_surface(self.nodes, row["parts"]["shown"], row["parts"]["assigned"])
        require(identity in (HUMAN, PROGRAM), "P02 known checkbox")
        self.call(label, "toggle", id=identity)

    def press(self, label, key):
        self.owned()
        self.key(key)
        self.evidence["owned_keys"].append(dict(label=label, key=key, process=PROCESS,
            pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]), physical=False,
            messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]))

    def click_part(self, label, identity):
        self.owned()
        row = self.evidence["observations"][-1]
        part_surface(self.nodes, row["parts"]["shown"], row["parts"]["assigned"])
        rx, ry, _, _ = self.nodes["pianino.studio"]["bounds"]
        x, y, width, height = self.nodes[identity]["bounds"]
        point = [int(x-rx+width//2), int(y-ry+height//2)]
        self.click(*point)
        self.evidence["pointer"].append(dict(label=label, id=identity, point=point,
            pid=self.process.pid, hwnd=int(self.hwnd), command=row["command"], physical=False,
            messages=[[0x200, 0], [0x201, 1], [0x202, 0]]))

    def shot(self, name):
        step, width, height = CAPTURES[name]
        row = self.evidence["observations"][-1]
        require(row["step"] == step and self.size == (width, height), "P02 capture boundary")
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output/name).stat().st_size,
            step=step, command=row["command"], process=PROCESS, pid=self.process.pid, hwnd=int(self.hwnd),
            capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def run(self):
        self.launch(PROCESS)
        self.load_library()
        self.invoke("setup", "studio.mode.semi")
        self.bind_panel("panel-bind")
        self.choose("level", 1001, 1)
        self.choose("speed", 1003, 1)
        self.choices("choices", 1, 1, 1)
        self.panel_close("prepare", 1006)
        self.parts("prepared", (1, 1)); self.shot("score-parts-both-880x520.png")
        self.toggle("hide-program", PROGRAM)
        self.parts("human-only", (1, 0)); self.shot("score-parts-human-880x520.png")
        self.call("focus-human", "focus", id=HUMAN)
        self.parts("human-focused", (1, 0))
        self.press("hide-human-space", 32)
        self.parts("both-hidden", (0, 0)); self.shot("score-parts-hidden-880x520.png")
        self.press("restore-human-enter", 13)
        self.parts("keyboard-restored", (1, 0))
        self.click_part("restore-program-click", PROGRAM)
        self.parts("pointer-restored", (1, 1))
        self.toggle("hide-human", HUMAN)
        self.parts("program-only", (0, 1)); self.shot("score-parts-program-880x520.png")
        self.resize(1366, 768)
        self.parts("program-wide", (0, 1)); self.shot("score-parts-program-1366x768.png")
        self.invoke("learn", "studio.learn.fragment")
        self.observe("learning", check=lambda n: n.get("learning.tab.exercises", {}).get("selected") is True)
        self.invoke("back", "learning.back")
        self.parts("returned", (0, 1))
        self.call("keep-old-take", "keep", id=HUMAN, key="old-take")
        self.invoke("replacement-setup", "studio.skill.setup")
        self.bind_panel("replacement-bind")
        self.choose("replacement-speed", 1003, 2)
        self.choices("replacement-choices", 1, 1, 2)
        self.panel_close("replacement-prepare", 1006)
        self.parts("replacement-prepared", (1, 1))
        stale_refusal(self.call("stale-take", "retained-toggle", key="old-take", allow_error=True))
        self.parts("stale-take-refused", (1, 1))
        self.toggle("hide-new-program", PROGRAM)
        self.parts("new-human-only", (1, 0))
        self.call("keep-old-source", "keep", id=PROGRAM, key="old-source")
        self.invoke("source-more", "workspace.more")
        self.observe("source-menu", check=lambda n: n.get("studio.music", {}).get("enabled") is True)
        self.invoke("source-library", "studio.music")
        self.observe("source-library", check=lambda n: "library.song.44" in n)
        self.invoke("open-variant", "library.song.44")
        self.parts("replaced-source", (1, 1))
        stale_refusal(self.call("stale-source", "retained-toggle", key="old-source", allow_error=True))
        self.parts("stale-source-refused", (1, 1))
        self.invoke("reopen-more", "workspace.more")
        self.observe("reopen-menu", check=lambda n: n.get("studio.music", {}).get("enabled") is True)
        self.invoke("reopen-library", "studio.music")
        self.observe("reopen-library", check=lambda n: "library.song.43" in n)
        self.invoke("reopen-original", "library.song.43")
        self.parts("reopened", (1, 1))
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json"), (self.preference, "preferences-after.bin")):
            self.retain(path, name)
        self.close()
        self.client.finish()
        self.evidence["execution_completed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output"): parser.add_argument(name, type=Path)
    parser.add_argument("commit")
    parser.add_argument("inputs", type=Path)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit, args.inputs)
    try: proof.run()
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error), waiting_for=proof.waiting_for,
            traceback=traceback.format_exc(), child_exit=proof.process.poll() if proof.process is not None else None)
        raise
    finally: proof.cleanup()


if __name__ == "__main__": main()
