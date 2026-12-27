#!/usr/bin/env python3
"""Actual E04 Apply followed by D02 Game MIDI Preview, loss consent and Save.

Usage: document_game_export_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
The producer never creates or rewrites the export. Its only musical input is
the repository's existing nine-note exercise in an isolated local library.
"""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require, tree
from document_game_export_receipt import (CAPTURES, GAME_METRICS, PROCESS, REVIEW, SCHEMA, TARGET,
    current, digest, export_surface, geometry, preview, require_ordinary, review_ready, saved, source_binding)
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
from r2_personal_assist_window import METRICS, Proof as PersonalProof
from score_fragment_receipt import button, library_song, owned_surface
from search_rehearsal_receipt import refused_open


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started + 240
        self.target = self.output / TARGET
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit))
        self.retain(self.music / "music.pnlib", "library-before.pnlib")

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "accepted Game MIDI proof exceeded its 240 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic() + 12 < self.deadline, "accepted Game MIDI UIA call cannot fit deadline")
        return super().call(label, op, **args)

    def environment(self):
        env = super().environment()
        require(self.target.is_absolute() and not self.target.exists(), "accepted Game MIDI fresh absolute destination")
        env["PIANINO_EXPORT_TARGET"] = str(self.target)
        return env

    def launch(self, label):
        require(label == PROCESS and not self.evidence["processes"], "accepted Game MIDI one launch")
        super().launch(label)
        self.evidence["launch_attempts"][-1]["export_target"] = str(self.target)

    def file_state(self):
        exists = self.target.exists()
        state = dict(target=TARGET, exists=exists, regular=exists,
            source_sha256=digest(self.midi.read_bytes()), library_sha256=digest((self.music / "music.pnlib").read_bytes()))
        if exists:
            require_ordinary(self.target)
            require(self.target.stat().st_size <= 4096, "accepted Game MIDI output exceeds bounded exercise")
            raw = self.target.read_bytes()
            state.update(bytes=len(raw), sha256=digest(raw))
        return state

    def observe(self, step, *, check=None, phase="Ready"):
        # Personal Assist's observer correctly forbids an open Game panel.
        # This E04 route explicitly observes that panel, retaining the same
        # owned-window snapshot, geometry and immutable Book measurements.
        self.wait(lambda: phase is None or self.phase() == phase, step, 20)
        for attempt in range(SNAPSHOT_ATTEMPTS):
            self.owned()
            reply = self.call(f"{step}-snapshot-{attempt}", "snapshot", allow_error=True)
            nodes = tree(reply["result"], self.process.pid) if snapshot_reply(reply) else None
            if nodes is not None and (check is None or check(nodes)):
                geometry(nodes, self.size)
                owned_surface(nodes, dict(pid=self.process.pid, hwnd=int(self.hwnd)))
                break
            time.sleep(.025)
        else:
            raise ValueError("accepted Game MIDI state did not settle: " + step)
        values = {str(key): self.metric(key) for key in METRICS}
        require(all(values[str(key)] == 0 for key in (0, 43, 981)), "accepted Game MIDI started playback/audition/Assist")
        self.evidence["observations"].append(dict(step=step, process=self.label, pid=self.process.pid, hwnd=int(self.hwnd),
            command=len(self.evidence["commands"]), kind="studio", size=list(self.size), phase=self.phase(), values=values,
            game_open=self.sound(100), game_metrics={str(key): self.sound(key) for key in GAME_METRICS},
            project_sha256=b"".join((self.ui.message(self.hwnd, 0x8165, key) & 0xffffffff).to_bytes(4, "little")
                for key in range(48, 56)).hex(),
            document_metrics={str(key): self.ui.message(self.hwnd, 0x816a, key) for key in (18, 19)},
            file_state=self.file_state()))
        return nodes

    def invoke(self, label, identity, *, enabled=True):
        nodes = self.observe(label + "-before")
        if identity.startswith("export."):
            export_surface(nodes)
            identity = current(nodes, identity, enabled)
        elif identity == "library.song.43": library_song(nodes, identity)
        else: button(nodes, identity, enabled)
        reply = self.call(label, "invoke", id=identity, allow_error=not enabled)
        if not enabled: refused_open(reply)

    def state(self, step, check):
        def ready(nodes):
            try:
                check(nodes)
                return True
            except ValueError:
                return False
        return self.observe(step, check=ready)

    def prepared_review(self, nodes):
        review_ready(nodes)
        require({key: self.sound(key) for key in GAME_METRICS} == REVIEW, "accepted Game MIDI plan has not settled")

    def shot(self, name):
        row = self.evidence["observations"][-1]
        require(CAPTURES[name] == row["step"] and self.size == (880, 520), "accepted Game MIDI capture boundary")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=row["step"], command=row["command"], process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio")

    def run(self):
        self.launch(PROCESS)
        self.load_library()
        self.invoke(PROCESS + "-more-adapt", "workspace.more")
        self.invoke(PROCESS + "-open-adapt", "studio.game")
        self.state(PROCESS + "-review-ready", self.prepared_review)
        self.shot("accepted-game-review-880x520.png")
        self.invoke(PROCESS + "-accept", "game.apply")
        self.observe(PROCESS + "-accepted", check=lambda nodes:
            "workspace.more" in nodes and self.sound(100) == 0 and self.sound(106) == 1 and self.sound(111) == 10)
        for label, identity in (("more-export", "workspace.more"), ("open-export", "studio.export"),
                ("format", "export.format.game-midi"), ("version", "export.version.adapted"),
                ("destination", "export.destination"), ("preview", "export.preview")):
            self.invoke(PROCESS + "-" + label, identity)
        self.state(PROCESS + "-preview", preview)
        self.shot("accepted-game-export-880x520.png")
        self.invoke(PROCESS + "-disabled-save", "export.save", enabled=False)
        self.state(PROCESS + "-save-refused", preview)
        self.invoke(PROCESS + "-ack", "export.acknowledge")
        self.state(PROCESS + "-ready", lambda nodes: preview(nodes, True))
        self.invoke(PROCESS + "-save", "export.save")
        self.state(PROCESS + "-saved", saved)
        require_ordinary(self.target)
        raw = self.target.read_bytes()
        self.evidence["files"].append(dict(file=TARGET, bytes=len(raw), sha256=digest(raw)))
        self.invoke(PROCESS + "-close-panel", "export.cancel")
        self.observe(PROCESS + "-returned", check=lambda nodes: "workspace.more" in nodes)
        self.close()
        self.retain(self.midi, "source-after.mid")
        self.retain(self.variant, "variant-after.mid")
        self.retain(self.corrupt, "corrupt-after.mid")
        self.retain(self.music / "music.pnlib", "library-after.pnlib")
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
            waiting_for=proof.waiting_for, traceback=traceback.format_exc())
        raise
    finally:
        proof.cleanup()


if __name__ == "__main__":
    main()
