#!/usr/bin/env python3
"""Actual E07 source selection, reviewed exact copies and owned Sound return.

Usage: source_material_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
Four isolated ordinary app processes use only local basic exercises. The CI
picker supplies the destination; every product action uses the actual UIA
provider. No external provider, physical device or native file dialog is used.
"""
import argparse
from hashlib import sha256
from pathlib import Path
import struct
import time
import traceback

from accessibility_receipt import require
from r2_personal_assist_window import Proof as PersonalProof
from score_fragment_receipt import button, owned_surface, stale_refusal
from search_rehearsal_receipt import refused_open
from source_material_receipt import (CAPTURES, COPIES, OUTPUTS, PROCESSES, SCHEMA, SOURCE_NAMES, TITLES,
    archive, context, current, digest, export_surface, fixtures, library_item, material_menu,
    prepared, refused, saved, sound_surface, source_binding)


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started + 450
        self.target, self.source, self.nodes = None, None, {}
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit))
        self.sources = {}
        for name, raw in fixtures().items():
            path = self.music / SOURCE_NAMES[name]
            path.write_bytes(raw)
            self.sources[name] = path
            self.retain(path, path.name)

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "E07 four-process proof exceeded its 450 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic() + 12 < self.deadline, "E07 UIA call cannot fit deadline")
        return super().call(label, op, **args)

    def environment(self):
        env = super().environment()
        require(self.target is not None and self.target.is_absolute(), "E07 absolute destination before launch")
        env["PIANINO_EXPORT_TARGET"] = str(self.target)
        return env

    def launch(self, name):
        require(self.process is None, "E07 previous source process is still active")
        self.target, self.source = self.output / OUTPUTS[name], self.sources[name]
        require(not self.target.exists() and not self.target.is_symlink(), "E07 preserve existing destination")
        # Install a normal three-row isolated PNlib before starting the app.
        # No source, index or output bytes are written while that app is alive.
        index = bytearray(b"PNMUSIC1" + struct.pack("<QII", 46, 3, 0))
        for ident, title, path in ((43, TITLES[name], self.source),
                (44, "Variant nine-note exercise", self.variant), (45, "ZZ corrupt local fixture", self.corrupt)):
            index += struct.pack("<QB", ident, 0) + sha256(path.read_bytes()).digest()
            for value in (title, str(path)):
                raw = value.encode("utf-8")
                index += struct.pack("<I", len(raw)) + raw
        (self.music / "music.pnlib").write_bytes(index + sha256(index).digest())
        self.retain(self.music / "music.pnlib", name + "-library-before.pnlib")
        super().launch(name)
        self.evidence["launch_attempts"][-1].update(export_target=str(self.target), source_sha256=digest(self.source.read_bytes()))

    def observe(self, step, *, check=None, phase="Ready"):
        self.nodes = super().observe(step, check=check, phase=phase)
        owned_surface(self.nodes, dict(pid=self.process.pid, hwnd=int(self.hwnd)))
        exists = self.target.exists()
        state = dict(target=self.target.name, exists=exists,
            regular=exists and self.target.is_file() and not self.target.is_symlink(),
            source_sha256=digest(self.source.read_bytes()), library_sha256=digest((self.music / "music.pnlib").read_bytes()))
        if exists:
            raw = self.target.read_bytes()
            state.update(bytes=len(raw), sha256=digest(raw))
        self.evidence["observations"][-1].update(file_state=state,
            sound_metrics={str(key): self.sound(key) for key in (80, 85, 87, 88, 90)})
        return self.nodes

    def state(self, step, check):
        def ready(nodes):
            try:
                check(nodes)
                return True
            except ValueError:
                return False
        return self.observe(step, check=ready)

    def action(self, label, identity, *, op="invoke", enabled=True):
        def ready(nodes):
            if identity.startswith("export."):
                export_surface(nodes, self.label)
                current(nodes, identity, enabled)
            elif identity == "library.song.43": library_item(nodes, self.label)
            else: button(nodes, identity, enabled)
        nodes = self.state(label + "-before", ready)
        if identity.startswith("export."): identity = current(nodes, identity, enabled)
        reply = self.call(label, op, id=identity, allow_error=not enabled)
        if not enabled: refused_open(reply)

    def keep(self, label, identity, key):
        nodes = self.observe(label + "-before")
        if identity.startswith("export."): identity = current(nodes, identity)
        else: button(nodes, identity)
        self.call(label, "keep", id=identity, key=key)

    def stale(self, label, key):
        self.observe(label + "-before")
        stale_refusal(self.call(label, "retained-invoke", key=key, allow_error=True))

    def shot(self, name):
        row = self.evidence["observations"][-1]
        require(CAPTURES[name] == row["step"] and self.size == (880, 520), "E07 capture must bind actual visible state")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size, step=row["step"],
            command=row["command"], process=self.label, pid=self.process.pid, hwnd=int(self.hwnd),
            capture_hwnd=int(self.hwnd), kind="studio")

    def load_source(self):
        name = self.label
        self.observe(name + "-home", check=lambda nodes: "home.music" in nodes)
        self.action(name + "-open-library", "home.music")
        self.state(name + "-library", lambda nodes: library_item(nodes, name))
        self.action(name + "-open-song", "library.song.43")
        self.observe(name + "-studio", check=lambda nodes: "workspace.more" in nodes and self.metric(286) == 43
            and self.metric(70) == (2 if name == "sound" else 1) and self.metric(981) == 0)
        self.action(name + "-more", "workspace.more")
        self.action(name + "-source", "studio.source")
        self.state(name + "-source-ready", lambda nodes: button(nodes, "source.action.midi-events"))
        self.action(name + "-events", "source.action.midi-events")
        self.state(name + "-archive", lambda nodes: archive(nodes, name, 0))
        self.action(name + "-workspace", "source.archive.workspace")

    def exact_copy(self, name):
        self.state(name + "-selected", lambda nodes: archive(nodes, name))
        self.shot(name + "-selected-880x520.png")
        self.action(name + "-material", "source.archive.material")
        self.state(name + "-menu", lambda nodes: material_menu(nodes, name))
        self.action(name + "-open-exact", "source.archive.exact-source")
        self.state(name + "-context", lambda nodes: context(nodes, name))
        self.action(name + "-destination", "export.destination")
        self.action(name + "-preview", "export.preview")
        self.state(name + "-preview", lambda nodes: prepared(nodes, name))
        self.shot(name + "-preview-880x520.png")
        self.action(name + "-disabled-unack", "export.save", enabled=False)
        self.state(name + "-unack-refused", lambda nodes: prepared(nodes, name))
        self.action(name + "-ack", "export.acknowledge")
        self.state(name + "-ready", lambda nodes: prepared(nodes, name, True))
        self.keep(name + "-keep-save", "export.save", name + "-old-save")
        self.action(name + "-save", "export.save")
        self.state(name + "-saved", lambda nodes: saved(nodes, name))
        require(self.target.is_file() and not self.target.is_symlink(), "E07 Save did not publish a regular output")
        # The product is the sole writer of export-* files. Retain its actual
        # bytes in place before testing refusal against that same path.
        raw = self.target.read_bytes()
        self.evidence["files"].append(dict(file=self.target.name, bytes=len(raw), sha256=digest(raw)))
        self.action(name + "-cancel", "export.cancel")
        self.state(name + "-restored-menu", lambda nodes: material_menu(nodes, name))
        self.action(name + "-open-existing", "source.archive.exact-source")
        self.action(name + "-destination-existing", "export.destination")
        self.action(name + "-preview-existing", "export.preview")
        self.state(name + "-existing-refused", lambda nodes: refused(nodes, name))
        self.shot(name + "-existing-refused-880x520.png")
        self.action(name + "-disabled-existing", "export.save", enabled=False)
        self.state(name + "-existing-save-refused", lambda nodes: refused(nodes, name))
        self.stale(name + "-stale-save", name + "-old-save")
        self.state(name + "-old-save-refused", lambda nodes: refused(nodes, name))
        self.action(name + "-cancel-existing", "export.cancel")
        self.state(name + "-returned-menu", lambda nodes: material_menu(nodes, name))
        self.action(name + "-back-events", "source.archive.material")
        self.state(name + "-returned", lambda nodes: archive(nodes, name))

    def sound_return(self):
        self.state("sound-workspace-selected", lambda nodes: archive(nodes, "sound"))
        self.action("sound-next", "source.archive.next")
        self.state("sound-next-selected", lambda nodes: archive(nodes, "sound", cursor=1))
        self.action("sound-focus", "source.archive.next", op="focus")
        self.state("sound-selected", lambda nodes: archive(nodes, "sound", cursor=1, focused="next"))
        self.shot("sound-selected-880x520.png")
        self.keep("sound-keep-next", "source.archive.next", "sound-old-next")
        self.action("sound-open", "source.archive.sound")
        self.state("sound-opened", sound_surface)
        self.shot("sound-opened-880x520.png")
        self.stale("sound-stale-next", "sound-old-next")
        self.state("sound-old-next-refused", sound_surface)
        self.action("sound-cancel", "sound.cancel")
        self.state("sound-returned", lambda nodes: archive(nodes, "sound", cursor=1, focused="next"))
        self.shot("sound-returned-880x520.png")
        self.action("sound-fresh-next", "source.archive.next")
        self.state("sound-progressed", lambda nodes: archive(nodes, "sound", cursor=2, focused="next"))

    def run(self):
        for name in PROCESSES:
            self.launch(name)
            self.load_source()
            if name in COPIES: self.exact_copy(name)
            else: self.sound_return()
            self.close()
            self.retain(self.music / "music.pnlib", name + "-library-after.pnlib")
            self.retain(self.sources[name], "after-" + SOURCE_NAMES[name])
        self.retain(self.midi, "source-after.mid")
        self.retain(self.variant, "variant-after.mid")
        self.retain(self.corrupt, "corrupt-after.mid")
        self.retain(self.profile, "skill-after.json")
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
