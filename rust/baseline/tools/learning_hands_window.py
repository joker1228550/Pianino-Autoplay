#!/usr/bin/env python3
"""Native P03 per-note hand assignment, with an untouched unstarted source.

Usage: learning_hands_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
UIA uses the ordinary controls. Owned Up/Down/Space/Enter messages are explicitly
software input; no physical keyboard, MIDI input or audio quality is claimed.
"""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from r2_personal_assist_window import Proof as PersonalProof
from learning_hands_receipt import (BASE_HANDS, CAPTURES, FLAGS, FLIP, NEXT, PREVIOUS,
    PROCESS, SCHEMA, DRAFT_SETTINGS, button, exercise_surface, settings_surface, source_binding)
from score_fragment_receipt import library_song, owned_surface, stale_refusal


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.nodes = {}
        self.deadline = self.started + 240
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit), **dict.fromkeys(FLAGS, False))

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline-time.monotonic()
        require(remaining > 0, "P03 hands exceeded its 240 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic()+12 < self.deadline, "P03 hands UIA call cannot fit deadline")
        return super().call(label, op, **args)

    def observe(self, step, *, check=None, phase="Ready"):
        require(phase == "Ready", "P03 hand selection must remain unstarted")
        self.nodes = super().observe(step, check=check, phase=phase)
        row = self.evidence["observations"][-1]
        if self.kind == "studio": owned_surface(self.nodes, dict(pid=self.process.pid, hwnd=int(self.hwnd)))
        row["notes"] = dict(selected=self.review(25), owner=self.review(27), active=self.review(17),
            desk=self.metric(12), range=[self.metric(14), self.metric(15)], part=self.metric(17),
            speed=self.metric(18), target=self.metric(19), count_in=self.metric(23),
            hands=[self.metric(24, i) for i in range(9)] if self.metric(12) else None,
            assigned=[self.ui.message(self.hwnd, 0x816a, 26, i) for i in range(9)] if self.metric(981) else None)
        return self.nodes

    def invoke(self, label, identity):
        if identity == "library.song.43": library_song(self.nodes, identity)
        else: button(self.nodes, identity)
        self.owned()
        self.call(label, "invoke", id=identity)

    def exercise(self, step, selected, hands, count=9):
        def ready(nodes):
            try:
                exercise_surface(nodes, selected, hands, count)
                settings_surface(nodes, *DRAFT_SETTINGS[step])
                return self.review(25) == selected
            except ValueError:
                return False
        return self.observe(step, check=ready)

    def press(self, label, key):
        self.owned()
        self.key(key)
        self.evidence["owned_keys"].append(dict(label=label, key=key, process=PROCESS,
            pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]), physical=False,
            messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]))

    def shot(self, name):
        row = self.evidence["observations"][-1]
        step, width, height = CAPTURES[name]
        require(row["step"] == step and self.size == (width, height), "P03 hands capture boundary")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output/name).stat().st_size,
            step=step, command=row["command"], process=PROCESS, pid=self.process.pid, hwnd=int(self.hwnd),
            capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def run(self):
        self.launch(PROCESS)
        self.load_library()
        self.invoke("learn", "studio.learn.fragment")
        self.observe("unprepared", check=lambda n: n.get("learning.assist", {}).get("enabled") is True)
        self.invoke("setup", "learning.assist")
        self.bind_panel("panel-bind")
        self.choose("level", 1001, 1)
        self.choose("speed", 1003, 1)
        self.choices("choices", 1, 1, 1)
        self.panel_close("prepare", 1006)
        self.exercise("prepared", 0, BASE_HANDS, count=7)
        self.invoke("whole", "learning.exercise.whole")
        self.exercise("whole", 0, BASE_HANDS)
        self.invoke("next", NEXT)
        self.exercise("second", 1, BASE_HANDS)
        self.invoke("previous", PREVIOUS)
        self.exercise("first-returned", 0, BASE_HANDS)
        self.invoke("next-again", NEXT)
        self.exercise("second-again", 1, BASE_HANDS)
        self.invoke("flip-note", FLIP)
        first = BASE_HANDS.copy(); first[1] = 0
        self.exercise("flipped", 1, first)
        self.shot("learning-hands-880x520.png")
        self.call("focus-note", "focus", id=FLIP)
        self.exercise("focused", 1, first)
        self.press("note-down", 40)
        self.exercise("keyboard-next", 2, first)
        self.press("note-space", 32)
        second = first.copy(); second[2] = 0
        self.exercise("keyboard-flipped", 2, second)
        self.press("note-up", 38)
        self.exercise("keyboard-previous", 1, second)
        self.press("note-enter", 13)
        final = BASE_HANDS.copy(); final[2] = 0
        self.exercise("keyboard-restored", 1, final)
        for index in range(2, 9): self.press("last-note-"+str(index), 40)
        self.exercise("last-note", 8, final)
        self.invoke("profile", "learning.tab.profile")
        self.observe("profile", check=lambda n: n.get("learning.tab.profile", {}).get("selected") is True)
        self.invoke("exercises", "learning.tab.exercises")
        self.exercise("returned-exercise", 8, final)
        self.resize(1366, 768)
        self.exercise("wide-note", 8, final)
        self.shot("learning-hands-1366x768.png")
        self.invoke("draft-speed", "learning.exercise.speed")
        self.exercise("draft-tempo", 8, final)
        self.invoke("draft-target", "learning.exercise.target")
        self.exercise("draft-target", 8, final)
        self.invoke("draft-count", "learning.exercise.count")
        self.exercise("draft-complete", 8, final)
        self.call("focus-draft", "focus", id=FLIP)
        self.exercise("draft-focused", 8, final)
        self.call("keep-settings-hand", "keep", id=FLIP, key="settings-hand")
        self.invoke("navigate-settings", "navigation.settings")
        self.observe("settings-away", check=lambda n: "settings.appearance" in n and FLIP not in n)
        self.invoke("settings-learning", "navigation.learning")
        self.exercise("settings-returned", 8, final)
        stale_refusal(self.call("stale-settings-hand", "retained-invoke", key="settings-hand", allow_error=True))
        self.exercise("settings-stale-refused", 8, final)
        self.call("keep-studio-hand", "keep", id=FLIP, key="studio-hand")
        self.invoke("navigate-studio", "navigation.studio")
        self.observe("studio-away", check=lambda n: n.get("studio.mode.semi", {}).get("selected") is True)
        self.invoke("studio-learning", "navigation.learning")
        self.exercise("studio-returned", 8, final)
        stale_refusal(self.call("stale-studio-hand", "retained-invoke", key="studio-hand", allow_error=True))
        self.exercise("studio-stale-refused", 8, final)
        self.call("keep-back-hand", "keep", id=FLIP, key="back-hand")
        self.invoke("back", "learning.back")
        self.observe("source-returned", check=lambda n: n.get("studio.mode.semi", {}).get("selected") is True)
        self.invoke("reopen", "studio.learn.fragment")
        self.exercise("reopened", 8, final)
        stale_refusal(self.call("stale-back-hand", "retained-invoke", key="back-hand", allow_error=True))
        self.exercise("back-stale-refused", 8, final)
        self.call("keep-escape-hand", "keep", id=FLIP, key="escape-hand")
        self.exercise("escape-ready", 8, final)
        self.press("leave-escape", 27)
        self.observe("escape-away", check=lambda n: n.get("studio.mode.semi", {}).get("selected") is True)
        self.invoke("escape-learning", "studio.learn.fragment")
        self.exercise("escape-returned", 8, final)
        stale_refusal(self.call("stale-escape-hand", "retained-invoke", key="escape-hand", allow_error=True))
        self.exercise("escape-stale-refused", 8, final)
        self.call("keep-old-hand", "keep", id=FLIP, key="old-hand")
        self.invoke("replacement-setup", "learning.assist")
        self.bind_panel("replacement-bind")
        self.choose("replacement-speed", 1003, 2)
        self.choices("replacement-choices", 1, 1, 2)
        self.panel_close("replacement-prepare", 1006)
        self.exercise("replacement-prepared", 0, BASE_HANDS, count=7)
        stale_refusal(self.call("stale-hand", "retained-invoke", key="old-hand", allow_error=True))
        self.exercise("stale-refused", 0, BASE_HANDS, count=7)
        self.invoke("final-back", "learning.back")
        self.observe("source-final", check=lambda n: n.get("studio.mode.semi", {}).get("selected") is True)
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                           (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json"),
                           (self.preference, "preferences-after.bin")):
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
    try:
        proof.run()
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error),
            waiting_for=proof.waiting_for, traceback=traceback.format_exc(),
            child_exit=proof.process.poll() if proof.process is not None else None)
        raise
    finally:
        proof.cleanup()


if __name__ == "__main__": main()
