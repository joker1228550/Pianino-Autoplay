#!/usr/bin/env python3
"""Native P04 measured navigation and exact original/clip return.

Usage: learning_review_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
An original nine-note exercise finishes via the real fixture output clock.
No score/event injection, physical keyboard, external music or audio claim.
"""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from r2_personal_assist_window import Proof as PersonalProof
from learning_review_receipt import (CAPTURES, FLAGS, PROCESS, SCHEMA, TIMELINE,
    button, library_song, review_surface, source_binding)
from score_fragment_receipt import owned_surface, stale_refusal


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.nodes = {}
        self.deadline = self.started + 240
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit), pointer=[],
            **dict.fromkeys(FLAGS, False))

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline-time.monotonic()
        require(remaining > 0, "P04 exceeded its 240 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic()+12 < self.deadline, "P04 UIA call cannot fit deadline")
        return super().call(label, op, **args)

    def observe(self, step, *, check=None, phase=None):
        self.nodes = super().observe(step, check=check, phase=phase)
        row = self.evidence["observations"][-1]
        if self.kind == "studio": owned_surface(self.nodes, dict(pid=self.process.pid, hwnd=int(self.hwnd)))
        count = self.metric(20) if self.metric(981) else 0
        require(0 <= count <= 16, "P04 fixture event bound")
        row["review"] = dict(owner=self.review(27), active=self.review(17),
            selected=self.review(30), cursor=self.review(31), count=self.review(32),
            range=[self.review(33), self.review(34)], problems=self.review(35),
            event=[self.review(i) for i in range(36, 40)],
            events=[[self.ui.message(self.hwnd, 0x816a, i, j) for i in range(40, 47)] for j in range(count)],
            timing=[self.review(i) for i in range(47, 50)],
            assigned=[self.ui.message(self.hwnd, 0x816a, 26, j) for j in range(9)] if self.metric(981) else None,
            draft=[self.metric(i) for i in (12, 14, 15, 17, 18, 23)])
        return self.nodes

    def invoke(self, label, identity):
        if identity == "library.song.43": library_song(self.nodes, identity)
        elif self.kind == "studio": button(self.nodes, identity)
        self.owned()
        self.call(label, "invoke", id=identity)

    def reviewed(self, step, selected=-1, cursor=0):
        def ready(nodes):
            try:
                review_surface(nodes)
                return self.review(30) == selected and self.review(31) == cursor
            except ValueError:
                return False
        return self.observe(step, check=ready, phase="Finished")

    def press(self, label, key):
        self.owned()
        self.key(key)
        self.evidence["owned_keys"].append(dict(label=label, key=key, process=PROCESS,
            pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]), physical=False,
            messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]))

    def pointer(self, label, msg, point, wp):
        self.owned()
        x, y = point
        require(-32768 <= x <= 32767 and -32768 <= y <= 32767, "P04 pointer coordinate bound")
        self.ui.message(self.hwnd, msg, wp, (x & 0xffff) | ((y & 0xffff) << 16))
        self.evidence["pointer"].append(dict(label=label, message=msg, point=[x, y], wp=wp,
            process=PROCESS, pid=self.process.pid, hwnd=int(self.hwnd),
            command=len(self.evidence["commands"]), physical=False))

    def shot(self, name):
        row = self.evidence["observations"][-1]
        step, width, height = CAPTURES[name]
        require(row["step"] == step and self.size == (width, height), "P04 capture boundary")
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
        self.choose("mode", 1001, 5)
        self.choose("ceiling", 1002, 4)
        self.choose("speed", 1003, 1)
        self.invoke("select-profile", "1009")
        self.choices("choices", 5, 4, 1, True, True)
        self.panel_close("prepare", 1006)
        self.observe("prepared", phase="Ready", check=lambda n: n.get("learning.exercise.start", {}).get("enabled") is True)
        self.invoke("source-back", "learning.back")
        self.observe("source-ready", phase="Ready", check=lambda n: n.get("studio.play", {}).get("enabled") is True)
        self.invoke("source-play", "studio.play")
        self.observe("source-playing", phase="Playing")
        self.observe("source-finished", phase="Finished")
        self.invoke("learn-result", "studio.learn.fragment")
        self.observe("result-exercise", phase="Finished", check=lambda n: n.get("learning.review", {}).get("enabled") is True)
        self.invoke("result-review", "learning.review")
        self.reviewed("all")
        total = self.review(32)
        require(total == 4 and self.review(35) == 2, "P04 exact selected profile/problem coverage")
        self.invoke("next-note", "learning.review.note.next")
        self.reviewed("second-note", cursor=1)
        self.invoke("last-note", "learning.review.note.last")
        self.reviewed("last-note", cursor=total-1)
        self.invoke("first-note", "learning.review.note.first")
        self.reviewed("first-note")
        self.call("focus-timeline", "focus", id=TIMELINE)
        self.reviewed("timeline-focused")
        for label, key, selected, cursor in (("right", 39, -1, 1), ("end", 35, -1, total-1),
                ("home", 36, -1, 0), ("second-problem", 50, 1, 0), ("all-notes", 48, -1, 0)):
            self.press(label, key)
            self.reviewed("key-"+label, selected, cursor)
        rx, ry, _, _ = self.nodes["pianino.studio"]["bounds"]
        x, y, width, height = self.nodes[TIMELINE]["bounds"]
        point = [round(x-rx+width-2), round(y-ry+height/2)]
        self.pointer("last-down", 0x201, point, 1)
        self.pointer("last-up", 0x202, point, 0)
        self.reviewed("pointer-last", cursor=total-1)
        self.invoke("problem-one", "learning.review.problem.0")
        self.reviewed("first-problem", 0)
        self.invoke("problem-next", "learning.review.problem.next")
        self.reviewed("next-problem", 1)
        self.invoke("problem-previous", "learning.review.problem.previous")
        self.reviewed("previous-problem", 0)
        self.invoke("problem-two", "learning.review.problem.1")
        self.reviewed("second-problem", 1)
        self.shot("learning-review-880x520.png")
        self.resize(1366, 768)
        self.reviewed("wide-problem", 1)
        self.shot("learning-review-1366x768.png")
        self.call("keep-old-review", "keep", id="learning.review.all", key="old-review")
        self.invoke("repeat-problem", "learning.exercise.repeat")
        self.observe("repeat-setup", phase="Finished", check=lambda n:
            n.get("learning.tab.exercises", {}).get("selected") is True)
        self.invoke("start-repeat", "learning.exercise.start")
        self.observe("repeat-playing", phase="Playing")
        self.observe("repeat-finished", phase="Finished")
        self.invoke("clip-review", "learning.tab.review")
        self.reviewed("clip-all")
        self.call("keep-clip-review", "keep", id="learning.review.all", key="old-clip-review")
        self.invoke("return-exercise", "learning.review.return")
        self.reviewed("original-restored", 1)
        stale_refusal(self.call("stale-clip-review", "retained-invoke", key="old-clip-review", allow_error=True))
        self.reviewed("clip-stale-refused", 1)
        self.invoke("navigation-repeat", "learning.exercise.repeat")
        self.observe("navigation-repeat-setup", phase="Finished", check=lambda n:
            n.get("learning.tab.exercises", {}).get("selected") is True)
        self.invoke("navigation-start", "learning.exercise.start")
        self.observe("navigation-repeat-playing", phase="Playing")
        self.observe("navigation-repeat-finished", phase="Finished")
        self.invoke("navigation-clip-review", "learning.tab.review")
        self.reviewed("navigation-clip-all")
        self.call("keep-navigation-review", "keep", id="learning.review.all", key="navigation-clip-review")
        self.invoke("navigate-settings", "navigation.settings")
        self.observe("navigation-settings", phase="Finished", check=lambda n:
            "settings.appearance" in n and TIMELINE not in n)
        self.invoke("settings-return", "navigation.learning")
        self.reviewed("navigation-restored", 1)
        stale_refusal(self.call("stale-navigation-review", "retained-invoke", key="navigation-clip-review", allow_error=True))
        self.reviewed("navigation-stale-refused", 1)
        self.invoke("original-review", "learning.review.all")
        self.reviewed("original-all")
        stale_refusal(self.call("stale-review", "retained-invoke", key="old-review", allow_error=True))
        self.reviewed("stale-refused")
        self.invoke("repeat-whole", "learning.review.repeat-take")
        self.observe("whole-setup", phase="Finished", check=lambda n:
            n.get("learning.tab.exercises", {}).get("selected") is True)
        self.invoke("whole-review", "learning.review")
        self.reviewed("whole-all")
        self.invoke("save-current", "learning.review.save")
        self.wait(lambda: self.review(1) == 0
            and len(list((self.practice / "AttemptReviews").glob("*.pnreview"))) == 1,
            "P04 explicit save completed", 20)
        self.observe("saved", phase="Finished", check=lambda n:
            n.get("learning.review.save", {}).get("enabled") is False
            and n.get("learning.status", {}).get("name") == "Разбор сохранён. Он доступен после повторного открытия")
        paths = list((self.practice / "AttemptReviews").glob("*.pnreview"))
        require(len(paths) == 1 and not paths[0].is_symlink(), "P04 exact saved detail")
        self.retain(paths[0], "saved-review.pnreview")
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
