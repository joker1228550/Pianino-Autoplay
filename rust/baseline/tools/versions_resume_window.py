#!/usr/bin/env python3
"""Exercise the ordinary E06 Versions → Resume route without starting playback.

Usage: versions_resume_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
Only metadata is seeded: twelve recovery envelopes and one explicit session over
the existing original 126-byte nine-note exercise. The producer never generates
music, invokes transport Start, rewrites a user profile or retries an action.
"""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from accessibility_versions_fixture import filename, item_id
from r2_personal_assist_window import Proof as PersonalProof
from versions_resume_receipt import (CAPTURES, COUNT, CUE, FLAGS, FOCUSED, METRICS, PROCESS, SCHEMA, SELECTED,
    button, fixture_metadata, owned_surface, resume_surface, resumed_surface, same_version_return,
    source_binding, source_state, stale_refusal, version_surface)


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started + 180
        self.nodes = {}
        self.versions = self.work / "Versions"
        self.versions.mkdir()
        for name, raw in fixture_metadata().items():
            path = self.music / name if name == "studio.pns" else self.versions / name
            with path.open("xb") as stream:
                stream.write(raw)
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit), synthetic_session_fixture=True,
            metadata_inventory=[], **dict.fromkeys(FLAGS, False))
        self.retain(self.music / "music.pnlib", "library-before.pnlib")
        self.metadata("before")

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "E06 exceeded its 180 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic() + 12 < self.deadline, "E06 UIA call cannot fit its deadline")
        return super().call(label, op, **args)

    def observe(self, step, *, predicate=None, expected=None):
        if expected:
            self.wait(lambda: all(self.metric(key) == value for key, value in expected.items()), step, 25, expected)
        def ready(nodes):
            try:
                if predicate is not None: predicate(nodes)
                return True
            except (ValueError, KeyError):
                return False
        self.nodes = super().observe(step, phase="Ready", check=ready)
        owned_surface(self.nodes, dict(pid=self.process.pid, hwnd=int(self.hwnd)))
        row = self.evidence["observations"][-1]
        row["resume_metrics"] = {str(key): self.metric(key) for key in METRICS}
        source_state(self.evidence["observations"][0], row, step == "resumed")
        return self.nodes

    def invoke(self, label, identity):
        button(self.nodes, identity)
        self.owned()
        self.call(label, "invoke", id=identity)

    def versions_view(self, step, selected, focused, first):
        return self.observe(step, predicate=lambda nodes: version_surface(nodes, selected, focused, first),
            expected={180: 1, 181: COUNT, 182: COUNT - selected, 1190: 0})

    def resume_view(self, step):
        return self.observe(step, predicate=resume_surface, expected={180: 1, 281: 1, 282: 43, 283: CUE,
            284: 1, 285: 0, 1190: 2, 1192: 0})

    def metadata(self, stage):
        paths = list(self.versions.iterdir())
        require(all(path.is_file() and not path.is_symlink() for path in paths)
                and sorted(path.name for path in paths) == [filename(serial) for serial in range(1, COUNT + 1)],
                "E06 Versions inventory changed before Close")
        expected = fixture_metadata()
        require((self.music / "studio.pns").read_bytes() == expected["studio.pns"]
                and not (self.music / "studio.pns.writing").exists(), "E06 fixture session changed during navigation")
        self.retain(self.music / "studio.pns", f"session-{stage}.pns")
        for serial in range(1, COUNT + 1):
            path = self.versions / filename(serial)
            require(path.read_bytes() == expected[path.name], "E06 changed a recovery image")
            self.retain(path, f"{stage}-{path.name}")
        require(not self.midi.with_suffix(".pianino").exists(), "E06 silently created a working project")
        self.evidence["metadata_inventory"].append(dict(stage=stage,
            command=len(self.evidence["commands"]), files=sorted(expected)))

    def shot(self, name):
        row = self.evidence["observations"][-1]
        require(name in CAPTURES and row["step"] == CAPTURES[name] and self.size == (880, 520),
                "E06 capture is not its expected compact pane")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=row["step"], command=row["command"], process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def run(self):
        self.launch(PROCESS)
        self.observe("home", predicate=lambda nodes: button(nodes, "home.versions"))
        self.invoke("open-versions", "home.versions")
        self.versions_view("versions-initial", 12, 12, 0)
        self.call("scroll-bottom", "scroll-percent", id="versions.list", horizontal=-1, vertical=100)
        self.versions_view("versions-bottom", 12, 12, 7)
        self.call("select-version", "select", id=item_id(SELECTED))
        self.versions_view("versions-selected", 3, 3, 5)
        self.call("scroll-selected-bottom", "scroll-percent", id="versions.list", horizontal=-1, vertical=100)
        self.versions_view("versions-selected-bottom", 3, 3, 7)
        self.call("focus-version", "focus", id=item_id(FOCUSED))
        self.versions_view("versions-focused", 3, 2, 7)
        self.shot("versions-list-880x520.png")
        # Ordinary UIA Invoke normally focuses its target before invoking it.
        # Observe that real entry focus explicitly; Back must preserve this
        # exact Panel state, including its distinct selection and viewport.
        self.call("focus-resume-entry", "focus", id="versions.action.resume")
        before = self.versions_view("versions-entry-focused", 3, "resume", 7)
        self.invoke("open-resume", "versions.action.resume")
        self.resume_view("resume-first")
        self.call("keep-continue", "keep", id="session.continue", key="old-continue")
        self.invoke("refresh-resume", "session.refresh")
        self.resume_view("resume-refreshed")
        stale_refusal(self.call("stale-continue", "retained-invoke", key="old-continue", allow_error=True))
        self.resume_view("stale-continue-refused")
        self.invoke("back-after-refresh", "session.back")
        same_version_return(before, self.versions_view("versions-returned", 3, "resume", 7))
        self.invoke("reopen-second", "versions.action.resume")
        self.resume_view("resume-second")
        self.call("keep-back", "keep", id="session.back", key="old-back")
        self.invoke("back-second", "session.back")
        same_version_return(before, self.versions_view("versions-returned-second", 3, "resume", 7))
        self.invoke("reopen-third", "versions.action.resume")
        self.resume_view("resume-third")
        stale_refusal(self.call("stale-back", "retained-invoke", key="old-back", allow_error=True))
        self.resume_view("stale-back-refused")
        self.shot("versions-resume-880x520.png")
        self.invoke("continue-captured", "session.continue")
        self.observe("resumed", predicate=resumed_surface,
            expected={0: CUE, 70: 9, 180: 0, 281: 0, 286: 43, 315: 0, 690: 0, 691: 0, 1190: 0})
        self.metadata("after")
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                           (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json"),
                           (self.music / "music.pnlib", "library-after.pnlib")):
            self.retain(path, name)
        self.close()
        self.client.finish()
        require(time.monotonic() < self.deadline, "E06 proof exceeded deadline")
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
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error), waiting_for=proof.waiting_for,
            traceback=traceback.format_exc(), child_exit=proof.process.poll() if proof.process is not None else None)
        raise
    finally:
        proof.cleanup()


if __name__ == "__main__":
    main()
