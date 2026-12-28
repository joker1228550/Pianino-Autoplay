#!/usr/bin/env python3
"""Actual Assist feedback opt-out: native Toggle, Space, accepted Start and Learning.

No scoring clock or result is injected. The compared exercises use real paired
window key edges and retain the original UIA transcript, journal and pixels.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import traceback

from accessibility_receipt import require
from assist_owner_receipt import ROOT, feedback_toggle
from assist_owner_window import Proof as AssistProof
from attempt_review_receipt import fixture_bytes
from fragment_feedback_window import Proof as FragmentProof
from fragment_feedback_receipt import GAIN
from learning_choice_window import LearningChoiceFlow
from learning_choice_receipt import native_choice, stored_selection
from assist_hints_receipt import EXTRA_SOURCES, LEGACY, GAME, SCHEMA, profile, verify


class Proof(LearningChoiceFlow, FragmentProof):
    def __init__(self, exe, bank, output, commit):
        super().__init__(exe, bank, output, commit)
        self.preference = self.output / "shared-profile" / "assist-settings.v1"
        self.game_preference = self.output / "shared-profile" / "game-assist-settings.v1"
        self.preference.parent.mkdir()
        self.preference.write_bytes(LEGACY)
        self.game_preference.write_bytes(GAME)
        self.evidence.update(schema=SCHEMA, cases=[], configurations=[], cancelled=[],
            keyboard_toggles=[], authority=[], surface=[],
            scope="ordinary success-feedback opt-out only; unchanged adaptation, scoring and transport")

    def sources(self, commit):
        rows = super().sources(commit)
        known = {row["file"] for row in rows}
        for name in EXTRA_SOURCES:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT),
                    "Uncommitted feedback proof source: " + name)
            if name not in known:
                rows.append(dict(file=name, bytes=len(raw), sha256=sha256(raw).hexdigest()))
        return rows

    def launch(self, label):
        AssistProof.launch(self, label, assist_profile=self.preference,
                           game_assist_profile=self.game_preference)

    def retained(self, source, name):
        self.retain(source, name)
        return self.evidence["files"][-1]

    def shot(self, name):
        if self.kind == "panel":
            row = self.panel.capture(self.output / name)
            self.evidence["captures"].append(row)
            stage = self.evidence["observations"][-1]
            row.update(bytes=(self.output / name).stat().st_size, step=stage["step"],
                       command=stage["command"], pid=self.process.pid, hwnd=int(self.hwnd),
                       panel_hwnd=int(self.panel.hwnd), kind="panel")
        else:
            super().shot(name)

    def hints(self, step, expected, choice=(False, 2, 70)):
        def ready(nodes):
            return ("1012" in nodes and feedback_toggle(nodes["1012"]) == expected
                    and nodes["1012"]["enabled"] and not nodes["1012"]["offscreen"]
                    and native_choice(nodes) == choice)
        return self.observe(step, phase="Ready", check=ready)

    def configure(self, label, hints, *, cancel_first=False):
        self.ordinary(label)
        before = self.retained(self.preference, label + "-before.bin")
        initial = stored_selection(self.preference.read_bytes(), "studio")[3]
        self.hints(label + "-initial", initial)
        if cancel_first:
            require(initial is True and self.preference.read_bytes() == LEGACY,
                    "Legacy default is not the ordinary before selection")
            self.call("cancel-toggle-off", "toggle", id="1012")
            self.hints("cancel-off", False)
            self.shot("cancel-off.png")
            self.call("cancel-focus-hints", "focus", id="1012")
            nodes = self.hints("cancel-focused", False)
            child = nodes["1012"]
            require(child["focused"], "Keyboard feedback control was not focused")
            down, up = 1 | (57 << 16), 1 | (57 << 16) | (1 << 30) | (1 << 31)
            self.ui.message(child["native_window_handle"], 0x100, 0x20, down)
            self.ui.message(child["native_window_handle"], 0x101, 0x20, up)
            self.hints("cancel-space-on", True)
            self.evidence["keyboard_toggles"].append(dict(pid=self.process.pid,
                panel_hwnd=int(self.panel.hwnd), child_hwnd=child["native_window_handle"],
                before="cancel-focused", after="cancel-space-on", key=0x20, scan=57,
                keydown_lparam=down, keyup_lparam=up, message="WM_KEYDOWN/WM_KEYUP", physical=False))
            self.call("cancel-again-off", "toggle", id="1012")
            self.hints("cancel-again-off-ready", False)
            self.panel_close("cancel-close", 1007)
            self.observe("cancel-source", phase="Ready")
            require([self.metric(k) for k in (0, 741, 740, 981, 43)] == [0] * 5,
                    "Unaccepted feedback choice started or replaced the original source")
            after = self.retained(self.preference, "cancel-after.bin")
            require(self.preference.read_bytes() == LEGACY and self.game_preference.read_bytes() == GAME,
                    "Opening, Toggle, Space or Cancel migrated a preference")
            self.evidence["cancelled"].append(dict(before=before, after=after, step="cancel-source"))
            self.invoke("cancel-reopen", "studio.assist")
            self.bind_panel("cancel-rebind")
            self.hints("cancel-restored", True)
        if initial != hints:
            self.call(label + "-choose-feedback", "toggle", id="1012")
        self.hints(label + "-accepted-preview", hints)
        self.panel_close(label + "-start", 1006)
        self.observe(label + "-playing", phase="Playing")
        require(self.metric(741) > 0 and self.metric(981) == 1, "Accepted choice did not start its real take")
        self.invoke(label + "-stop", "studio.stop")
        self.observe(label + "-stopped", phase="Stopped")
        self.wait(lambda: self.preference.read_bytes() == profile(hints), label + " accepted v2 preferences")
        after = self.retained(self.preference, label + "-after.bin")
        require(self.game_preference.read_bytes() == GAME and self.midi.read_bytes() == fixture_bytes(),
                "Local accepted choice changed Game preferences or the MIDI")
        self.evidence["configurations"].append(dict(label=label, hints=hints, before=before,
            after=after, run_id=self.metric(741), source_sha256=sha256(self.midi.read_bytes()).hexdigest()))
        self.close()

    def exercise(self, label, hints):
        self.source(label)
        before = self.retained(self.preference, label + "-preference-before.bin")
        self.setup(label)
        if not hints:
            # A second instance may accept another preference after this
            # Training has been prepared. Its current plan retains authority.
            self.preference.write_bytes(profile(True))
            changed = self.retained(self.preference, "current-external-change.bin")
        self.invoke(label + "-inspect-choice", "lesson.command.1795")
        self.bind_panel(label + "-choice-bind")
        self.hints(label + "-choice-restored", hints)
        self.shot(label + "-choice-restored.png")
        self.panel_close(label + "-cancel-choice", 1007)
        self.observe(label + "-setup-retained", phase="Ready")
        require([self.metric(k) for k in (0, 741, 740, 981)] == [0, 0, 0, 1],
                "Reading the current feedback choice started transport")
        if not hints:
            require(self.preference.read_bytes() == profile(True), "Cancel overwrote a newer preference")
            self.evidence["authority"].append(dict(changed=changed, step=label + "-choice-restored"))
            self.preference.write_bytes(profile(False))
        require(self.preference.read_bytes() == profile(hints), "Learning entry changed persisted feedback")
        case = dict(name=label, hints=hints, preference_before=before, attempts=[])
        previous = 0
        for index, hits in enumerate((6, 7)):
            step = f"{label}-{hits}"
            self.invoke(step + "-start", "lesson.command.13" if index == 0 else "studio.play")
            run_id = self.playing(step + "-playing", 70, previous)
            for note in range(hits):
                self.strike(step, 70, note, run_id)
            row = self.result(step + "-finished", 70, hits, run_id)
            row["history"] = self.history(step, index + 1)
            case["attempts"].append(row)
            previous = run_id
        status = self.evidence["observations"][-1]["status"]
        require((GAIN in status) == hints and "7 из 8" in status,
                "The actual result did not respect the success-feedback opt-out")
        self.shot(label + "-7-finished.png")
        self.return_source(label)
        case["preference_after"] = self.retained(self.preference, label + "-preference-after.bin")
        require(self.preference.read_bytes() == profile(hints) and self.game_preference.read_bytes() == GAME,
                "Learning/Return wrote an accepted preference")
        self.evidence["cases"].append(case)
        self.close()

    def surface(self):
        self.learning_source("surface", layout="virtual", from_game=True)
        original = [self.metric(k) for k in (0, 316, 741, 740, 981)]
        self.invoke("surface-learning", "studio.learning")
        self.observe("surface-learning-ready", check=lambda n: "learning.step.2" in n)
        self.invoke("surface-fragment", "learning.step.2")
        self.observe("surface-setup", phase="Ready", check=lambda n: "lesson.command.1795" in n)
        self.invoke("surface-choice", "lesson.command.1795")
        self.bind_panel("surface-choice-bind")
        self.hints("surface-local-choice", True, choice=(True, 1, 85))
        self.shot("surface-local-choice.png")
        self.panel_close("surface-cancel", 1007)
        self.observe("surface-setup-returned", phase="Ready", check=lambda n: "review.back" in n)
        self.invoke("surface-back", "review.back")
        self.observe("surface-returned", phase="Ready", check=lambda n:
                     n.get("studio.place.game", {}).get("selected") is True and self.metric(981) == 0)
        require([self.metric(k) for k in (0, 316, 741, 740, 981)] == original,
                "Learning feedback read lost the original Game selection or cue")
        self.evidence["surface"].append(dict(before=original, after=original,
            local=self.retained(self.preference, "surface-local.bin"),
            game=self.retained(self.game_preference, "surface-game.bin")))
        require(self.preference.read_bytes() == profile(True) and self.game_preference.read_bytes() == GAME,
                "Learning used or rewrote the separately accepted Game flag")
        self.close()

    def run(self):
        self.configure("configure-off", False, cancel_first=True)
        self.exercise("off", False)
        self.configure("configure-on", True)
        self.exercise("on", True)
        self.surface()
        self.client.finish()
        self.evidence["source_preserved"] = self.sources(self.evidence["commit"]) == self.evidence["source_files"]
        require(self.evidence["source_preserved"], "Proof source changed during native execution")
        self.evidence.update(execution_completed=True, passed=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("commit")
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit)
    try:
        proof.run()
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error),
            waiting_for=proof.waiting_for, traceback=traceback.format_exc())
        raise
    finally:
        proof.cleanup()
    result = verify(proof.output)
    (proof.output / "readback.json").write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
