#!/usr/bin/env python3
"""Exercise K01 search navigation without monitoring, recording or playback.

Usage: search_rehearsal_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
The original nine-note local exercise and isolated profile are inherited from
PersonalProof. An owned Down/Enter pair navigates once; no MIDI input is opened.
"""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from shortcut_confirmation_receipt import clear_confirmation
from r2_personal_assist_window import Proof as PersonalProof
from search_rehearsal_receipt import (CAPTURE, CUE, DIRTY_REASON, FLAGS, HOME_REASON,
    PREFERENCES, PROCESS, REHEARSAL, SCHEMA, button, cue_slider, owned_surface, rehearsal_surface, refused_open,
    auto_fragment_entry, search_surface, source_binding, stopped_rehearsal, unprepared_fragment)


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started + 180
        self.nodes = {}
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit), **dict.fromkeys(FLAGS, False))
        self.retain(self.music / "music.pnlib", "library-before.pnlib")

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "search proof exceeded its 180 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic() + 12 < self.deadline, "search UIA call cannot fit deadline")
        return super().call(label, op, **args)

    def observe(self, step, **kwargs):
        require(kwargs.pop("phase", "Ready") == "Ready", "search permits only idle Ready")
        self.nodes = super().observe(step, phase="Ready", **kwargs)
        owned_surface(self.nodes, dict(pid=self.process.pid, hwnd=int(self.hwnd)))
        values = {str(key): self.metric(key) for key in PREFERENCES}
        count = values["127"]
        require(type(count) is int and 3 <= count <= 256, "search binding count bound")
        profile = self.work / "Local/PianinoStudio/NeonPreview"
        self.evidence["observations"][-1].update(preferences=values,
            saved_bindings=[self.metric(122, i) for i in range(count)],
            draft_bindings=[self.metric(126, i) for i in range(count)] if values["120"] else None,
            rehearsal={str(key): self.sound(key) for key in REHEARSAL},
            shortcut_files=sorted(p.name for p in profile.glob("shortcuts.*")),
            take_files=sorted(p.name for p in self.music.glob("*.take*.mid")))
        return self.nodes

    def invoke(self, label, identity):
        row = self.nodes.get(identity, {})
        require(row.get("enabled") is True and row.get("offscreen") is False
                and 10000 in row.get("patterns", []), "search target is not currently actionable: " + identity)
        self.owned()
        self.call(label, "invoke", id=identity)

    def check(self, step, predicate):
        def settled(nodes):
            try:
                predicate(nodes)
                return True
            except ValueError:
                return False
        return self.observe(step, check=settled)

    def controls(self, step):
        return self.check(step, lambda nodes: button(nodes, "controls.find"))

    def hub(self, step):
        return self.check(step, lambda nodes: button(nodes, "settings.shortcuts"))

    def search(self, step, query, enabled=True, reason=None):
        return self.check(step, lambda nodes: search_surface(nodes, query, enabled, reason))

    def find(self, label, step):
        self.invoke(label, "controls.find")
        self.observe(step, check=lambda nodes: nodes.get("controls.find", {}).get("control_type") == 50004)

    def refused(self, label, step, reason):
        self.owned()
        button(self.nodes, "controls.open-rehearsal", False)
        reply = self.call(label, "invoke", id="controls.open-rehearsal", allow_error=True)
        refused_open(reply)
        self.search(step, "педаль", False, reason)

    def first_stage(self, step):
        self.check(step, rehearsal_surface)
        stopped_rehearsal(self.evidence["observations"][-1]["rehearsal"], 1)

    def press(self, step, key):
        self.owned()
        self.ui.foreground(self.hwnd)
        self.key(key)
        self.evidence["owned_keys"].append(dict(step=step, key=key, process=self.label,
            pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]),
            physical=False, messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]))

    def shot(self):
        require(self.size == (880, 520) and self.evidence["observations"][-1]["step"] == "pedal-compact",
                "search screenshot is not compact result")
        self.owned()
        self.capture(CAPTURE)
        self.evidence["captures"][-1].update(bytes=(self.output / CAPTURE).stat().st_size,
            step="pedal-compact", command=len(self.evidence["commands"]), process=self.label,
            pid=self.process.pid, hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd),
            kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def run(self):
        self.launch(PROCESS)
        self.resize(1366, 768)
        self.observe("home-wide", check=lambda nodes: "home.music" in nodes)
        self.invoke("home-open-settings", "navigation.settings")
        self.hub("home-settings")
        self.invoke("home-open-controls", "settings.shortcuts")
        self.controls("home-controls")
        self.find("home-find-action", "home-find")
        self.call("home-pedal-query", "set-value", id="controls.find", text="педаль")
        self.search("home-pedal", "педаль", False, HOME_REASON)
        self.refused("home-refuse-open", "home-refused", HOME_REASON)
        self.invoke("home-leave-find", "controls.cancel")
        self.controls("home-controls-returned")
        self.invoke("home-close-controls", "controls.cancel")
        self.hub("home-settings-returned")
        self.invoke("home-return", "navigation.studio")
        self.load_library()
        self.call("cue-source", "range", id="studio.seek", number=1.25)
        self.check("cued", auto_fragment_entry)
        require(self.metric(0) == CUE, "search exact source cue missing")
        self.invoke("open-unprepared-fragment", "studio.learn.fragment")
        self.check("exercise-unprepared", unprepared_fragment)
        self.invoke("return-unprepared-fragment", "learning.back")
        self.check("exercise-returned", auto_fragment_entry)
        self.invoke("loaded-open-controls", "workspace.controls")
        self.controls("loaded-controls")
        self.invoke("empty-bindings", "controls.empty")
        self.check("empty-confirmation", clear_confirmation)
        self.invoke("confirm-empty-bindings", "controls.empty.confirm")
        self.controls("empty-draft")
        self.find("dirty-find-action", "dirty-find")
        self.call("dirty-pedal-query", "set-value", id="controls.find", text="педаль")
        self.search("dirty-pedal", "педаль", False, DIRTY_REASON)
        self.refused("dirty-refuse-open", "dirty-refused", DIRTY_REASON)
        self.invoke("dirty-leave-find", "controls.cancel")
        self.controls("empty-controls")
        self.invoke("undo-empty", "controls.undo")
        self.controls("undo-restored")
        self.find("pedal-find-action", "pedal-find")
        self.call("pedal-query", "set-value", id="controls.find", text="педаль")
        self.search("pedal-ready", "педаль")
        self.resize()
        self.search("pedal-compact", "педаль")
        self.shot()
        self.invoke("pedal-open-invoke", "controls.open-rehearsal")
        self.first_stage("pedal-open")
        self.invoke("pedal-back", "rehearsal.back")
        self.search("pedal-returned", "педаль")
        self.call("take-query", "set-value", id="controls.find", text="дубль")
        self.search("take-ready", "дубль")
        self.press("take-down", 40)
        self.search("take-selected", "дубль")
        require(self.metric(138) == 1, "search did not select the second take result")
        self.press("take-enter", 13)
        self.first_stage("take-open")
        self.invoke("take-back", "rehearsal.back")
        self.search("take-returned", "дубль")
        self.resize(1366, 768)
        self.search("take-wide", "дубль")
        self.invoke("final-leave-find", "controls.cancel")
        self.controls("final-controls")
        self.invoke("final-close-controls", "controls.cancel")
        self.check("final-studio", cue_slider)
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                           (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json"),
                           (self.music / "music.pnlib", "library-after.pnlib")):
            self.retain(path, name)
        self.close()
        self.client.finish()
        require(time.monotonic() < self.deadline, "search proof exceeded deadline")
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
