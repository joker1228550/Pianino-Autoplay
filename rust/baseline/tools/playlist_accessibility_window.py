#!/usr/bin/env python3
"""Exercise the actual L05 queue through owned cross-process UI Automation.

Usage: playlist_accessibility_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
The two distinct sources are the existing original nine-note exercise and its
track-name-only variant. Output uses the established isolated clocked CI sink.
This does not certify physical audio, Narrator speech or a user's library.
"""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require, tree
from assist_owner_receipt import geometry
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
from r2_personal_assist_window import Proof as PersonalProof
from playlist_accessibility_receipt import (CAPTURES, FLAGS, METRICS, SCHEMA,
    preserved, queue_surface, source_binding)


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started + 180
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit),
                             **dict.fromkeys(FLAGS, False))
        self.retain(self.music / "music.pnlib", "library-before.pnlib")

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "queue proof exceeded its 180 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic() + 12 < self.deadline, "queue UIA call cannot fit its bounded deadline")
        return super().call(label, op, **args)

    def observe(self, step, *, check=None, phase=None):
        self.wait(lambda: phase is None or self.phase() == phase, step, 20)
        for attempt in range(SNAPSHOT_ATTEMPTS):
            self.owned()
            reply = self.call(f"{step}-snapshot-{attempt}", "snapshot", allow_error=True)
            nodes = tree(reply["result"], self.process.pid) if snapshot_reply(reply) else None
            if nodes is not None and (check is None or check(nodes)):
                geometry(nodes, self.size)
                break
            time.sleep(.025)
        else:
            raise ValueError("queue visible UIA state did not settle: " + step)
        self.evidence["observations"].append(dict(step=step, process=self.label,
            pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]),
            size=list(self.size), phase=self.phase(), values=self.values(), game_open=self.sound(100),
            project_sha256=b"".join((self.ui.message(self.hwnd, 0x8165, key) & 0xffffffff).to_bytes(4, "little")
                                    for key in range(48, 56)).hex(),
            document_metrics={str(key): self.ui.message(self.hwnd, 0x816a, key) for key in (18, 19)}))
        return nodes

    def values(self):
        return {str(key): self.metric(key) for key in METRICS}

    def queue(self, step, current, selected, phase, *, repeat=0, shuffle=0, fast=False):
        expected = (current, selected, phase, repeat, shuffle)
        def ready(nodes):
            values = self.values()
            if tuple(values[str(key)] for key in (212, 214, 215, 216, 217)) != expected:
                return False
            if current and step != "stopped" and values["223"] == 0:
                return False
            try:
                queue_surface(nodes, values, fast=fast)
                return True
            except (KeyError, ValueError):
                return False
        nodes = self.observe(step, check=ready)
        preserved(self.before, self.evidence["observations"][-1])
        return nodes

    def shot(self, name):
        require(name in CAPTURES, "unexpected queue capture")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=self.evidence["observations"][-1]["step"], command=len(self.evidence["commands"]),
            pid=self.process.pid, hwnd=int(self.hwnd))

    def run(self):
        self.launch("playlist")
        self.load_library()
        self.before = self.evidence["observations"][-1]
        # At the ordinary compact Studio size, the visible Composition control
        # opens this same library; no hidden Search/More target is invoked.
        self.invoke("open-manager", "studio.music")
        self.observe("library", check=lambda nodes: "library.song.44" in nodes)
        self.call("select-first", "select", id="library.song.43")
        self.call("add-second", "add-selection", id="library.song.44")
        self.observe("library-two", check=lambda nodes:
            nodes.get("library.list", {}).get("selection") == ["library.song.43", "library.song.44"])
        self.invoke("append-selected", "library.action.append")
        self.observe("library-appended", check=lambda _: self.metric(211) == 2)
        self.invoke("open-queue", "library.action.queue")
        self.queue("queue-ready", 0, 43, 0)
        self.call("select-second", "select", id="playlist.song.44")
        self.queue("selected-second", 0, 44, 0)
        self.retain(self.music / "queue.pnq", "queue-selected.pnq")
        self.call("select-start", "select", id="playlist.song.43")
        self.queue("selected-first", 0, 43, 0)
        self.ui.foreground(self.hwnd)
        self.invoke("play-first", "playlist.play")
        self.queue("playing-first", 43, 43, 2)
        # Let the actual clock finish the first source and publish its next
        # source. Selection must remain on 43 throughout that real transition.
        self.wait(lambda: self.metric(212) == 44 and self.metric(215) == 2
                  and self.metric(223) > 0, "automatic queue transition to second source", 20)
        self.invoke("pause-second", "playlist.pause")
        self.queue("paused-second", 44, 43, 3)
        self.call("keep-row", "keep", id="playlist.song.44", key="old-queue-row")
        self.invoke("speed-up", "playlist.faster")
        self.queue("speed-up", 44, 43, 3, fast=True)
        self.invoke("repeat-one", "playlist.repeat")
        self.queue("repeat-one", 44, 43, 3, repeat=1, fast=True)
        self.call("shuffle-on", "toggle", id="playlist.shuffle")
        self.queue("saved-options", 44, 43, 3, repeat=1, shuffle=1, fast=True)
        self.retain(self.music / "queue.pnq", "queue-saved.pnq")
        self.resize(1366, 768)
        self.queue("queue-wide", 44, 43, 3, repeat=1, shuffle=1, fast=True)
        self.shot("playlist-wide-1366x768.png")
        self.invoke("back-to-library", "playlist.back")
        self.observe("queue-closed", check=lambda nodes:
            "library.action.queue" in nodes and self.metric(210) == 0)
        self.invoke("reopen-queue", "library.action.queue")
        self.queue("reopened", 44, 44, 0, repeat=1, shuffle=1, fast=True)
        self.call("browse-reopened", "select", id="playlist.song.43")
        self.queue("reselected", 44, 43, 0, repeat=1, shuffle=1, fast=True)
        for label, operation in (("stale-select", "retained-select"), ("stale-invoke", "retained-invoke")):
            reply = self.call(label, operation, key="old-queue-row", allow_error=True)
            require(reply.get("ok") is False
                    and reply.get("error") == "System.Windows.Automation.ElementNotAvailableException"
                    and reply.get("hresult") == -2147220991, "prior queue visit accepted an old row")
        self.queue("stale-refused", 44, 43, 0, repeat=1, shuffle=1, fast=True)
        self.retain(self.music / "queue.pnq", "queue-reopened.pnq")
        self.resize()
        self.queue("queue-compact", 44, 43, 0, repeat=1, shuffle=1, fast=True)
        self.shot("playlist-compact-880x520.png")
        self.invoke("stop-queue", "playlist.stop")
        self.queue("stopped", 44, 43, 4, repeat=1, shuffle=1, fast=True)
        self.retain(self.music / "queue.pnq", "queue-stopped.pnq")
        self.invoke("final-back", "playlist.back")
        self.observe("final-library", check=lambda nodes: "library.action.back" in nodes)
        self.invoke("return-studio", "library.action.back")
        self.observe("final-studio", check=lambda nodes: "studio.play" in nodes)
        preserved(self.before, self.evidence["observations"][-1])
        self.retain(self.music / "music.pnlib", "library-after.pnlib")
        self.retain(self.midi, "source-after.mid")
        self.retain(self.variant, "variant-after.mid")
        self.retain(self.profile, "skill-after.json")
        self.close()
        self.client.finish()
        require(time.monotonic() < self.deadline, "queue proof exceeded its deadline")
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
