#!/usr/bin/env python3
"""Actual owned-window UIA proof of one explicitly confirmed D02 replacement.

Usage: document_replace_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
The old target is a declared nonmusical fixture created before launch. After
launch this producer only reads the target and application-created backup.
"""
import argparse
from pathlib import Path
import stat
import time
import traceback

from accessibility_receipt import require
from document_replace_receipt import (BACKUP, CAPTURES, INITIAL, PROCESS, RETAINED_KEY, SCHEMA, STAMP, TARGET,
    cancelled, confirming, current, digest, prepared, published, selected, source_binding, surface)
from r2_personal_assist_window import Proof as PersonalProof
from score_fragment_receipt import button, library_song, owned_surface, stale_refusal


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started + 240
        self.target = self.output / TARGET
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit),
            late_cancel_race_verified=False, concurrent_writer_verified=False)
        self.retain(self.music / "music.pnlib", "library-before.pnlib")
        # This is an input fixture, never an application export. There are no
        # processes or UIA commands yet, and exclusive creation cannot replace
        # a destination left by another run.
        require(not self.evidence["processes"] and not self.evidence["commands"], "replacement fixture must precede launch")
        with self.target.open("xb") as stream:
            stream.write(INITIAL)
        self.evidence["existing_target_fixture"] = dict(file=TARGET, bytes=len(INITIAL), sha256=digest(INITIAL),
            origin="producer-local-fixture-before-launch", command=0, processes=0)
        self.retain(self.target, "initial-target.fixture")

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "replacement proof exceeded its 240 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic() + 12 < self.deadline, "replacement UIA call cannot fit deadline")
        return super().call(label, op, **args)

    def environment(self):
        env = super().environment()
        require(self.target.is_absolute() and self.target.read_bytes() == INITIAL, "replacement declared initial target")
        env["PIANINO_EXPORT_TARGET"] = str(self.target)
        return env

    def launch(self, label):
        require(label == PROCESS and not self.evidence["processes"], "replacement one ordinary launch")
        super().launch(label)
        self.evidence["launch_attempts"][-1].update(export_target=str(self.target), proof_directory=str(self.output))

    @staticmethod
    def regular(path, directory=False):
        info = path.lstat()
        return bool((stat.S_ISDIR(info.st_mode) if directory else stat.S_ISREG(info.st_mode))
            and not (getattr(info, "st_file_attributes", 0) & 0x400)
            and (directory or info.st_nlink == 1))

    def file_state(self):
        require(self.target.exists(), "replacement target disappeared")
        regular = self.regular(self.target)
        require(regular, "replacement target is not an ordinary owned file")
        raw = self.target.read_bytes()
        require(len(raw) <= 1024 * 1024, "replacement target fixture/output bound")
        state = dict(target=TARGET, exists=True, regular=True, bytes=len(raw), sha256=digest(raw),
            source_sha256=digest(self.midi.read_bytes()), library_sha256=digest((self.music / "music.pnlib").read_bytes()),
            stages=[], backups=[])
        directories = sorted(self.output.glob(".pianino-export-*"))
        require(len(directories) <= 1, "replacement unexpected publication stages")
        for directory in directories:
            require(self.regular(directory, True), "replacement recovery directory is linked or missing")
            children = sorted(directory.iterdir())
            state["stages"].append(dict(directory=directory.name, regular=True, files=[path.name for path in children]))
            for path in children:
                relative = path.relative_to(self.output).as_posix()
                match = BACKUP.fullmatch(relative)
                require(match is not None and int(match[1]) == self.process.pid and self.regular(path),
                        "replacement unexpected/linked recovery file")
                raw = path.read_bytes()
                require(len(raw) <= 1024 * 1024, "replacement backup bound")
                state["backups"].append(dict(file=relative, bytes=len(raw), sha256=digest(raw)))
        return state

    def observe(self, step, *, check=None, phase="Ready"):
        nodes = super().observe(step, check=check, phase=phase)
        owned_surface(nodes, dict(pid=self.process.pid, hwnd=int(self.hwnd)))
        self.evidence["observations"][-1]["file_state"] = self.file_state()
        return nodes

    def invoke(self, label, identity):
        nodes = self.observe(label + "-before")
        if identity.startswith("export."):
            surface(nodes)
            identity = current(nodes, identity)
        elif identity == "library.song.43": library_song(nodes, identity)
        else: button(nodes, identity)
        self.call(label, "invoke", id=identity)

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
        require(CAPTURES[name] == row["step"] and self.size == (880, 520), "replacement actual capture boundary")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=row["step"], command=row["command"], process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio")

    def run(self):
        self.launch(PROCESS)
        self.load_library()
        for label, identity in (("more", "workspace.more"), ("open-export", "studio.export"),
                ("format", "export.format.project"), ("version", "export.version.working"),
                ("destination", "export.destination"), ("mode", "export.replace.select")):
            self.invoke(PROCESS + "-" + label, identity)
        self.state("replacement-mode-selected", selected)
        self.invoke("replacement-preview", "export.preview")
        self.state("replacement-preview-ready", lambda nodes: prepared(nodes, str(self.target)))
        self.shot("replacement-preview-880x520.png")
        self.invoke("replacement-review", "export.replace")
        self.state("replacement-confirmation", lambda nodes: confirming(nodes, str(self.target)))
        self.shot("replacement-confirm-880x520.png")
        nodes = self.observe("replacement-keep-confirm-before")
        old = current(nodes, "export.replace.confirm")
        self.call("replacement-keep-confirm", "keep", id=old, key=RETAINED_KEY)
        self.invoke("replacement-cancel-confirm", "export.cancel")
        self.state("replacement-confirmation-cancelled", cancelled)
        nodes = self.observe("replacement-stale-confirm-before")
        previous, now = STAMP.fullmatch(old), STAMP.fullmatch(current(nodes, "export.save", False))
        require(previous[2] == now[2] and int(previous[3]) < int(now[3]), "replacement Cancel did not revoke consent")
        stale_refusal(self.call("replacement-stale-confirm", "retained-invoke", key=RETAINED_KEY, allow_error=True))
        self.state("replacement-stale-refused", cancelled)
        self.invoke("replacement-preview-again", "export.preview")
        self.state("replacement-preview-again-ready", lambda nodes: prepared(nodes, str(self.target)))
        self.invoke("replacement-review-again", "export.replace")
        self.state("replacement-confirmation-again", lambda nodes: confirming(nodes, str(self.target)))
        self.invoke("replacement-confirm", "export.replace.confirm")
        self.state("replacement-published", published)
        state = self.evidence["observations"][-1]["file_state"]
        require(len(state["backups"]) == 1, "replacement did not publish one distinct backup")
        self.evidence["backup"] = state["backups"][0]
        raw = self.target.read_bytes()
        self.evidence["files"].append(dict(file=TARGET, bytes=len(raw), sha256=digest(raw)))
        # This operation happens after an observed success. It proves result
        # retention on closing the panel, never a racing cancel/rollback.
        self.invoke("replacement-close-panel", "export.cancel")
        self.observe("replacement-returned", check=lambda nodes: "workspace.more" in nodes)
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
