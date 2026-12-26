#!/usr/bin/env python3
"""Exercise S01 score selection and its exact, unstarted Learning handoff.

Usage: score_fragment_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
Uses only the existing original nine-note exercise. Pointer/key messages target
the observed owned HWND; they are software input, not physical hardware proof.
"""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from r2_personal_assist_window import Proof as PersonalProof
from score_fragment_receipt import (CAPTURES, CUE, FLAGS, FRAGMENT, PROCESS, SCHEMA,
    button, fragment_surface, learning_surface, library_song, owned_surface, pointer_target,
    source_binding, stale_refusal)


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started + 240
        self.nodes = {}
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit), pointer=[],
            **dict.fromkeys(FLAGS, False))
        self.retain(self.music / "music.pnlib", "library-before.pnlib")

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "score fragment exceeded its 240 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic() + 12 < self.deadline, "score fragment UIA call cannot fit deadline")
        return super().call(label, op, **args)

    def observe(self, step, *, check=None, phase="Ready", expected=None, fragment=None):
        require(phase == "Ready", "score fragment may never run transport")
        if expected:
            self.wait(lambda: all(self.metric(k) == v for k, v in expected.items()), step, 25, expected)
        if fragment is not None:
            self.wait(lambda: [self.review(k) for k in range(20, 25)] == list(fragment),
                      step + " source selection")
        self.nodes = super().observe(step, check=check, phase=phase)
        row = self.evidence["observations"][-1]
        if self.kind == "studio":
            owned_surface(self.nodes, dict(pid=self.process.pid, hwnd=int(self.hwnd)))
        row.update(fragment={str(k): self.review(k) for k in range(20, 25)},
            exercise={str(k): self.metric(k) for k in (12, 14, 15, 18)},
            take_active=self.review(17))
        return self.nodes

    def invoke(self, label, identity):
        if identity in ("library.song.43", "library.song.44"):
            library_song(self.nodes, identity)
        else:
            button(self.nodes, identity)
        self.owned()
        self.call(label, "invoke", id=identity)

    def pane(self, step, *, selected=None, preview=None, captured=False, speed=100, expected=None):
        selected = selected or (-1, -1)
        preview = preview or selected
        def ready(nodes):
            try:
                fragment_surface(nodes, preview, speed, enabled=not captured)
                return True
            except ValueError:
                return False
        return self.observe(step, check=ready, expected=expected,
            fragment=(*selected, int(captured), *preview))

    def learning(self, step, selected, prepared, expected=None):
        def ready(nodes):
            try:
                learning_surface(nodes, prepared)
                return True
            except ValueError:
                return False
        return self.observe(step, check=ready, expected=expected,
            fragment=(*selected, 0, *selected))

    def pointer(self, label, message, point, wp):
        self.owned()
        x, y = point
        require(-32768 <= x <= 32767 and -32768 <= y <= 32767, "score pointer coordinate bound")
        self.ui.message(self.hwnd, message, wp, (x & 0xffff) | ((y & 0xffff) << 16))
        self.evidence["pointer"].append(dict(label=label, message=message, point=[x, y], wp=wp,
            pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]), physical=False))

    def press(self, label, key):
        self.owned()
        self.key(key)
        self.evidence["owned_keys"].append(dict(label=label, key=key, process=PROCESS,
            pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]),
            physical=False, messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]))

    def drag(self, label, first, last, speed):
        row = self.evidence["observations"][-1]
        start, a = pointer_target(self.nodes, row, first, speed)
        stop, b = pointer_target(self.nodes, row, last, speed)
        self.pointer(label + "-down", 0x201, start, 1)
        self.wait(lambda: self.review(22) == 1, label + " native capture")
        self.pointer(label + "-move", 0x200, stop, 1)
        return stop, (min(a, b), max(a, b))

    def shot(self, name):
        row = self.evidence["observations"][-1]
        require(name in CAPTURES and row["step"] == CAPTURES[name] and self.size == (880, 520),
                "score fragment capture is not its expected compact view")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=row["step"], command=row["command"], process=PROCESS, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def run(self):
        self.launch(PROCESS)
        self.resize(1366, 768)
        self.load_library()
        self.call("cue-source", "range", id="studio.seek", number=1.25)
        self.pane("cued", expected={0: CUE, 981: 0})
        point, _ = pointer_target(self.nodes, self.evidence["observations"][-1], 10, 100)
        self.pointer("click-down", 0x201, point, 1)
        self.pane("click-down", captured=True)
        self.pointer("click-up", 0x202, point, 0)
        self.pane("click-focused")
        stop, automatic = self.drag("auto", 10, 25, 100)
        self.pane("auto-draft", preview=automatic, captured=True)
        self.pointer("auto-up", 0x202, stop, 0)
        self.pane("auto-selected", selected=automatic)
        _, cancelled = self.drag("escape", 20, 35, 100)
        self.pane("escape-draft", selected=automatic, preview=cancelled, captured=True)
        self.press("escape-draft", 27)
        self.pane("escape-cancelled", selected=automatic)
        self.invoke("learn-auto", "studio.learn.fragment")
        self.learning("auto-learning", automatic, False, {0: CUE, 981: 0})
        self.invoke("back-auto", "learning.back")
        self.pane("auto-returned", selected=automatic)
        self.invoke("learn-auto-again", "studio.learn.fragment")
        self.learning("auto-learning-again", automatic, False)
        self.invoke("assist-open", "learning.assist")
        self.bind_panel("assist-panel-bind")
        self.choose("assist-level", 1001, 1)
        self.choose("assist-speed", 1003, 1)
        self.choices("assist-choices", 1, 1, 1)
        self.panel_close("assist-prepare", 1006)
        self.learning("prepared-learning", automatic, True, {0: 0, 981: 1, 5: 70})
        self.invoke("prepared-back", "learning.back")
        self.pane("prepared-studio", selected=automatic, speed=70)
        self.call("cue-prepared", "range", id="studio.seek", number=1.25)
        self.pane("prepared-cued", selected=automatic, speed=70, expected={0: CUE})
        stop, selected = self.drag("reverse", 40, 20, 70)
        self.pane("reverse-draft", selected=automatic, preview=selected, captured=True, speed=70)
        self.pointer("reverse-up", 0x202, stop, 0)
        self.pane("reverse-selected", selected=selected, speed=70)
        self.resize()
        self.pane("reverse-compact", selected=selected, speed=70)
        self.shot("score-fragment-880x520.png")
        self.call("focus-keyboard", "focus", id=FRAGMENT)
        self.pane("keyboard-focused", selected=selected, speed=70)
        self.press("shift-range", 39)
        shifted = (selected[0] + 44100, selected[1] + 44100)
        self.pane("keyboard-shifted", selected=shifted, speed=70)
        self.press("learn-keyboard", 13)
        self.learning("keyboard-learning", shifted, True, {0: CUE, 981: 1, 5: 70})
        self.shot("score-fragment-learning-880x520.png")
        self.invoke("keyboard-back", "learning.back")
        self.pane("keyboard-returned", selected=shifted, speed=70)
        self.call("focus-clear", "focus", id=FRAGMENT)
        self.pane("clear-focused", selected=shifted, speed=70)
        self.press("clear-range", 27)
        self.pane("cleared", speed=70)
        self.press("create-range", 39)
        anchor = (CUE * 70 + 50) // 100
        created = (anchor + 44100, anchor + 88200)
        self.pane("keyboard-created", selected=created, speed=70)
        self.resize(1366, 768)
        self.pane("source-wide", selected=created, speed=70)
        self.call("keep-old-score", "keep", id=FRAGMENT, key="old-score")
        self.call("keep-old-learn", "keep", id="studio.learn.fragment", key="old-learn")
        self.invoke("open-more", "workspace.more")
        self.observe("source-menu", check=lambda nodes: "studio.music" in nodes)
        self.invoke("open-library", "studio.music")
        self.observe("source-library", check=lambda nodes: "library.song.44" in nodes)
        self.invoke("open-variant", "library.song.44")
        self.pane("replaced", speed=70, expected={0: 0, 981: 1, 5: 70, 286: 44})
        stale_refusal(self.call("stale-score", "retained", key="old-score", allow_error=True))
        stale_refusal(self.call("stale-learn", "retained-invoke", key="old-learn", allow_error=True))
        self.pane("stale-rejected", speed=70)
        self.invoke("reopen-more", "workspace.more")
        self.observe("reopen-menu", check=lambda nodes: "studio.music" in nodes)
        self.invoke("reopen-library", "studio.music")
        self.observe("reopen-library", check=lambda nodes: "library.song.43" in nodes)
        self.invoke("reopen-original", "library.song.43")
        self.pane("reopened", speed=70, expected={0: 0, 981: 1, 5: 70, 286: 43})
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                           (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json"),
                           (self.preference, "preferences-after.bin"),
                           (self.music / "music.pnlib", "library-after.pnlib")):
            self.retain(path, name)
        self.close()
        self.client.finish()
        require(time.monotonic() < self.deadline, "score fragment proof exceeded deadline")
        self.evidence["execution_completed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("commit")
    parser.add_argument("inputs", type=Path)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit, args.inputs)
    try:
        proof.run()
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error),
            waiting_for=proof.waiting_for, traceback=traceback.format_exc(),
            child_exit=proof.process.poll() if proof.process is not None else None)
        raise
    finally:
        proof.cleanup()


if __name__ == "__main__":
    main()
