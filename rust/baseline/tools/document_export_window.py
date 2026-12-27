#!/usr/bin/env python3
"""Bounded actual D02 UIA exports of the original local nine-note exercise.

Usage: document_export_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
The documented CI destination picker supplies an absolute path before each
process starts. No OS dialog, external music, physical input or device is claimed.
"""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from document_export_receipt import (CAPTURES, OUTPUTS, PROCESSES, SUCCESS_FORMATS, SCHEMA, STAMP,
    current, digest, export_surface, first_note, prepared, refused, saved, source_binding, velocity)
from r2_personal_assist_window import Proof as PersonalProof
from score_fragment_receipt import button, library_song, owned_surface, stale_refusal
from search_rehearsal_receipt import refused_open


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started + 450
        self.target, self.nodes = None, {}
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit))
        self.retain(self.music / "music.pnlib", "library-before.pnlib")

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "D02 six-process proof exceeded its 450 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic() + 12 < self.deadline, "D02 UIA call cannot fit deadline")
        return super().call(label, op, **args)

    def environment(self):
        env = super().environment()
        require(self.target is not None and self.target.is_absolute(), "D02 absolute target before launch")
        env["PIANINO_EXPORT_TARGET"] = str(self.target)
        return env

    def launch(self, label):
        self.target = self.output / OUTPUTS[label]
        require(not self.target.exists(), "D02 target unexpectedly already exists")
        super().launch(label)
        self.evidence["launch_attempts"][-1]["export_target"] = str(self.target)

    def observe(self, step, *, check=None, phase="Ready"):
        self.nodes = super().observe(step, check=check, phase=phase)
        owned_surface(self.nodes, dict(pid=self.process.pid, hwnd=int(self.hwnd)))
        exists = self.target.exists()
        state = dict(target=self.target.name, exists=exists,
            regular=exists and self.target.is_file() and not self.target.is_symlink(),
            source_sha256=digest(self.midi.read_bytes()),
            library_sha256=digest((self.music / "music.pnlib").read_bytes()))
        if exists:
            raw = self.target.read_bytes()
            state.update(bytes=len(raw), sha256=digest(raw))
        self.evidence["observations"][-1]["file_state"] = state
        return self.nodes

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

    def shot(self, name):
        row = self.evidence["observations"][-1]
        require(CAPTURES[name] == row["step"] and self.size == (880, 520), "D02 actual preview capture boundary")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=row["step"], command=row["command"], process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio")

    def open_export(self, *, existing=False):
        suffix = "-existing" if existing else ""
        self.invoke(self.label + "-more" + suffix, "workspace.more")
        self.invoke(self.label + ("-open-existing" if existing else "-open-export"), "studio.export")
        if not existing:
            choice = "game-midi" if self.label == "game-refusal" else self.label
            self.invoke(self.label + "-format", "export.format." + choice)
        self.invoke(self.label + "-destination" + suffix, "export.destination")
        self.invoke(self.label + "-preview" + suffix, "export.preview")

    def edit_first_note(self):
        self.invoke("edited-midi-more-source", "workspace.more")
        self.invoke("edited-midi-source", "studio.source")
        self.state("edited-midi-source-ready", first_note)
        nodes = self.observe("edited-midi-select-first-before")
        first_note(nodes)
        self.call("edited-midi-select-first", "select", id="source.note.0.3")
        self.state("edited-midi-first-selected", lambda nodes: first_note(nodes, True))
        self.invoke("edited-midi-edit", "source.action.edit")
        self.state("edited-midi-edit-open", lambda nodes: velocity(nodes, 60))
        nodes = self.observe("edited-midi-velocity-before")
        velocity(nodes, 60)
        self.call("edited-midi-velocity", "range", id="source.field.velocity", number=91)
        self.state("edited-midi-velocity-changed", lambda nodes: velocity(nodes, 91))
        self.invoke("edited-midi-apply", "source.action.apply")
        self.observe("edited-midi-applied", check=lambda nodes: "source.notes" in nodes and self.metric(42) == 1)
        self.invoke("edited-midi-back", "source.action.back")
        self.observe("edited-midi-edited", check=lambda nodes: "workspace.more" in nodes and self.metric(42) == 1)

    def stale_version(self):
        nodes = self.observe("wav-keep-save-before")
        identity = current(nodes, "export.save")
        self.call("wav-keep-save", "keep", id=identity, key="wav-old-save")
        self.invoke("wav-version-original", "export.version.original")
        self.state("wav-version-changed", lambda nodes: current(nodes, "export.save", False))
        nodes = self.observe("wav-stale-save-before")
        latest = current(nodes, "export.save", False)
        old, new = STAMP.fullmatch(identity), STAMP.fullmatch(latest)
        require(old[2] == new[2] and int(old[3]) < int(new[3]), "D02 version did not invalidate old Save")
        stale_refusal(self.call("wav-stale-save", "retained-invoke", key="wav-old-save", allow_error=True))
        self.observe("wav-stale-refused")
        self.invoke("wav-preview-original", "export.preview")
        self.state("wav-original-preview", lambda nodes: prepared(nodes, "wav", version="original"))
        self.invoke("wav-ack-original", "export.acknowledge")
        self.state("wav-original-ready", lambda nodes: prepared(nodes, "wav", True, "original"))

    def run(self):
        for name in PROCESSES:
            self.launch(name)
            self.load_library()
            if name == "edited-midi": self.edit_first_note()
            self.open_export()
            if name == "game-refusal":
                self.state(name + "-preview", lambda nodes: refused(nodes, "game"))
                self.invoke(name + "-disabled-save", "export.save", enabled=False)
                self.observe(name + "-save-refused")
            else:
                self.state(name + "-preview", lambda nodes: prepared(nodes, name))
                self.shot(name + "-preview-880x520.png")
                if name in SUCCESS_FORMATS[1:]:
                    self.invoke(name + "-ack", "export.acknowledge")
                    self.state(name + "-ready", lambda nodes: prepared(nodes, name, True))
                if name == "wav": self.stale_version()
                self.invoke(name + "-save", "export.save")
                self.state(name + "-saved", saved)
                require(self.target.is_file(), "D02 Save did not publish target")
                # Record the application's bytes in place. The producer never
                # creates or rewrites an export, including a retained copy.
                raw = self.target.read_bytes()
                self.evidence["files"].append(dict(file=self.target.name, bytes=len(raw), sha256=digest(raw)))
            self.invoke(name + "-cancel", "export.cancel")
            if name == "project":
                self.open_export(existing=True)
                self.state("project-existing-refused", lambda nodes: refused(nodes, "exists"))
                self.invoke("project-disabled-save", "export.save", enabled=False)
                self.observe("project-existing-save-refused")
                self.invoke("project-cancel-existing", "export.cancel")
            self.observe(name + "-returned", check=lambda nodes: "workspace.more" in nodes)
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
