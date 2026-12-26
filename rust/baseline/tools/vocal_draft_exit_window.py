#!/usr/bin/env python3
"""Exercise G02/G03 explicit draft exit with owned native UI and local fixtures."""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from r2_personal_assist_window import Proof as PersonalProof
from vocal_library_window import Proof as VocalProof
from vocal_library_receipt import NAMES, binding_bytes, button, digest, stale
from vocal_draft_exit_receipt import (CAPTURES, FLAGS, PROMPTS, SCHEMA, exit_surface, removal_surface, source_binding)


class Proof(VocalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        PersonalProof.__init__(self, exe, bank, output, commit, inputs)
        self.deadline = self.started + 180
        self.nodes = {}
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit),
                             storage=[], audio_inventory=[], **dict.fromkeys(FLAGS, False))
        self.library = self.music / "music.pnlib"
        self.retain(self.library, "library-before.pnlib")
        self.vocals = self.work / "Vocals"
        self.vocals.mkdir()
        self.audio = (Path(__file__).resolve().parents[3] / "rust/fixtures/p09/synthetic.mp3").read_bytes()
        self.source = self.vocals / NAMES[0]
        self.source.write_bytes(self.audio)
        self.retain(self.source, "synthetic.mp3")
        self.records = self.music / "P09/vocals.v1"
        self.records.mkdir(parents=True)
        self.current = self.records / ("000000000000002b-" + digest(self.midi.read_bytes()) + ".pnv")
        self.current.write_bytes(binding_bytes(43, bytes.fromhex(digest(self.midi.read_bytes())), self.source, self.audio))
        self.vocal_profile = self.music / "P09/acapella.v1"
        self.retain(self.current, "binding-before.pnv")
        self.audio_inventory("before")

    def audio_inventory(self, stage):
        raw = self.source.read_bytes()
        self.evidence["audio_inventory"].append(dict(stage=stage, bytes=len(raw), sha256=digest(raw),
                                                   mtime_ns=self.source.stat().st_mtime_ns))

    def observe(self, step, **kwargs):
        nodes = super().observe(step, **kwargs)
        def identity(path):
            if not path.exists(): return None
            raw = path.read_bytes()
            return dict(bytes=len(raw), sha256=digest(raw))
        require(not list(self.records.glob("*.writing")) and not self.vocal_profile.with_suffix(".v1.writing").exists(),
                "unfinished draft publication")
        self.evidence["storage"].append(dict(step=step, command=len(self.evidence["commands"]),
            binding=identity(self.current), profile=identity(self.vocal_profile), library=identity(self.library)))
        return nodes

    def prompt(self, step, track, profile):
        require(PROMPTS[step][:2] == (track, profile), "draft exit expected scope differs")
        return self.observe(step, predicate=lambda nodes: exit_surface(nodes, *PROMPTS[step]), expected={129: 0, 140: 0})

    def settings(self, step, dirty, automatic, attached=True):
        def visible(nodes):
            button(nodes, "p09.save-track")
            button(nodes, "p09.auto-seat")
            require(nodes["p09.auto-seat"]["name"] == ("Автоматическая посадка включена" if automatic else "Ручная посадка"),
                    "draft profile choice differs")
            require("p09.exit.title" not in nodes and "p09.removal.title" not in nodes,
                    "confirmation remained over settings")
        return self.observe(step, predicate=visible, expected={129: 0, 130: int(attached), 138: int(dirty), 140: 0})

    def removal(self, step):
        return self.observe(step, predicate=lambda nodes: removal_surface(nodes, self.source),
                            expected={129: 0, 130: 1, 138: 0, 140: 0})

    def shot(self, name):
        row = self.evidence["observations"][-1]
        require(CAPTURES[name] == row["step"] and self.size == (880, 520), "draft exit capture state")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output/name).stat().st_size,
            step=row["step"], command=row["command"], process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def edit_both(self, label, volume):
        self.invoke(label+"-volume", "p09.volume-"+volume)
        self.invoke(label+"-profile", "p09.auto-seat")

    def run(self):
        self.launch("vocal-draft")
        self.open_song("")
        self.settings("settings", False, True)
        self.invoke("clean-back", "p09.back")
        self.observe("clean-return", predicate=lambda nodes: button(nodes, "game.acapella"))
        self.invoke("clean-reopen", "game.acapella")
        self.settings("clean-reopened", False, True)
        self.edit_both("edit", "down")
        self.settings("draft-both", True, False)
        self.invoke("ask-exit", "p09.back")
        self.prompt("exit-both", True, True)
        self.shot("vocal-draft-exit-880x520.png")
        self.call("keep-cancel-discard", "keep", id="p09.exit-discard", key="cancel-discard")
        self.press("cancel-exit", 27)
        self.settings("continued", True, False)
        stale(self.call("stale-cancel-discard", "retained-invoke", key="cancel-discard", allow_error=True))
        self.invoke("ask-exit-again", "p09.back")
        self.prompt("exit-again", True, True)
        self.call("keep-split-discard", "keep", id="p09.exit-discard", key="split-discard")
        self.invoke("save-binding-first", "p09.save-track")
        self.prompt("track-saved", False, True)
        self.retain(self.current, "binding-first.pnv")
        stale(self.call("stale-split-discard", "retained-invoke", key="split-discard", allow_error=True))
        self.invoke("discard-profile", "p09.exit-discard")
        self.observe("track-return", predicate=lambda nodes: button(nodes, "game.acapella"))
        self.invoke("reopen-after-track", "game.acapella")
        self.settings("track-reopened", False, True)
        self.edit_both("second-edit", "down")
        self.settings("draft-second", True, False)
        self.invoke("ask-second-exit", "p09.back")
        self.prompt("exit-second", True, True)
        self.invoke("save-profile-first", "p09.save-profile")
        self.prompt("profile-saved", True, False)
        self.retain(self.vocal_profile, "profile-first.v1")
        self.shot("vocal-draft-partial-save-880x520.png")
        self.invoke("discard-binding", "p09.exit-discard")
        self.observe("profile-return", predicate=lambda nodes: button(nodes, "game.acapella"))
        self.retain(self.current, "binding-discarded.pnv")
        self.close()
        self.launch("vocal-draft-restart")
        self.open_song("restart-")
        self.settings("reopened", False, False)
        self.retain(self.current, "binding-reopened.pnv")
        self.retain(self.vocal_profile, "profile-reopened.v1")
        self.edit_both("final-edit", "up")
        self.settings("final-draft", True, True)
        self.invoke("ask-final-exit", "p09.back")
        self.prompt("final-exit", True, True)
        self.invoke("final-save-binding", "p09.save-track")
        self.prompt("final-track-saved", False, True)
        self.invoke("final-save-profile", "p09.save-profile")
        self.observe("final-return", predicate=lambda nodes: button(nodes, "game.acapella"))
        self.retain(self.current, "binding-final.pnv")
        self.retain(self.vocal_profile, "profile-final.v1")
        self.invoke("reopen-for-removal", "game.acapella")
        self.settings("removal-settings", False, True)
        self.invoke("ask-removal", "p09.remove")
        self.removal("removal-asked")
        self.shot("vocal-binding-removal-880x520.png")
        self.call("keep-removal-confirm", "keep", id="p09.remove-confirm", key="removal-confirm")
        self.press("cancel-removal", 27)
        self.settings("removal-cancelled", False, True)
        stale(self.call("stale-removal-confirm", "retained-invoke", key="removal-confirm", allow_error=True))
        self.invoke("ask-removal-again", "p09.remove")
        self.removal("removal-confirmation")
        self.invoke("confirm-removal", "p09.remove-confirm")
        self.settings("removal-draft", True, True, attached=False)
        self.invoke("ask-removal-exit", "p09.back")
        self.prompt("removal-exit", True, False)
        self.invoke("discard-removal", "p09.exit-discard")
        self.observe("removal-discarded", predicate=lambda nodes: button(nodes, "game.acapella"))
        self.invoke("reopen-discarded-removal", "game.acapella")
        self.settings("removal-restored", False, True)
        self.invoke("ask-final-removal", "p09.remove")
        self.removal("removal-final-asked")
        self.invoke("confirm-final-removal", "p09.remove-confirm")
        self.settings("removal-final-draft", True, True, attached=False)
        self.invoke("save-removal", "p09.save-track")
        self.settings("removal-saved", False, True, attached=False)
        require(not self.current.exists(), "explicit saved removal retained a binding")
        self.close()
        self.launch("vocal-removed-restart")
        self.open_song("removed-")
        self.settings("removal-reopened", False, True, attached=False)
        require(not self.current.exists(), "removed binding reappeared after restart")
        self.retain(self.vocal_profile, "profile-removed-reopened.v1")
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json"), (self.library, "library-after.pnlib")):
            self.retain(path, name)
        self.audio_inventory("after")
        self.close()
        self.client.finish()
        require(time.monotonic() < self.deadline, "draft exit proof exceeded deadline")
        self.evidence["execution_completed"] = True


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output"): parser.add_argument(name, type=Path)
    parser.add_argument("commit"); parser.add_argument("inputs", type=Path)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit, args.inputs)
    try:
        proof.run()
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error), waiting_for=proof.waiting_for,
            traceback=traceback.format_exc(), child_exit=proof.process.poll() if proof.process is not None else None)
        raise
    finally:
        proof.cleanup()
