#!/usr/bin/env python3
"""Exercise L07 through actual UIA over a private, genuinely migrated fixture.

Usage: legacy_accessibility_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
The existing t08/t05 exercises are copied by the adjacent profile companion.
No user profile, transport Start, external music, or input injection is used.
"""
import argparse
from pathlib import Path
import time
import traceback
import zipfile

from accessibility_receipt import require
import legacy_recovery_fixture as fixture
from r2_personal_assist_window import Proof as PersonalProof
from legacy_accessibility_receipt import (CAPTURES, FLAGS, METRICS, PROCESS, SCHEMA, STAGES,
    PREFIX, button, legacy_surface, mark_id, owned_surface, row_id, source_binding,
    source_state, stale_refusal, state_metrics)


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline, self.nodes = self.started + 180, {}
        self.legacy_root = self.output / "work/Legacy"
        fixture.create(self.exe.with_name("pianino-profile.exe"), self.legacy_root, self.output, commit)
        self.music = self.legacy_root / "Working" / fixture.PROFILE / "Music"
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit), synthetic_legacy_fixture=True,
            stage_boundaries=[dict(stage="initial", command=0)], **dict.fromkeys(FLAGS, False))
        self.retain(self.output / fixture.FIXTURE_NAME, fixture.FIXTURE_NAME)

    def environment(self):
        env = super().environment()
        control = self.legacy_root / "Control"
        env.update(LOCALAPPDATA=str(self.legacy_root / "Working"), APPDATA=str(control / "Roaming"),
            TEMP=str(control), TMP=str(control), PIANINO_LIBRARY_DIR=str(self.music),
            PIANINO_RECOVERY_DIR=str(control / "Versions"), PIANINO_DIAGNOSTICS_DIR=str(control / "Diagnostics"))
        return env

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "L07 exceeded its 180 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic() + 12 < self.deadline, "L07 UIA call cannot fit its deadline")
        return super().call(label, op, **args)

    def observe(self, step, *, predicate=None):
        expected = state_metrics(step)
        self.wait(lambda: all(self.metric(key) == value for key, value in expected.items()), step, 25, expected)
        def ready(nodes):
            try:
                if predicate is not None:
                    predicate(nodes)
                if expected[600]:
                    legacy_surface(nodes, step)
                return True
            except (ValueError, KeyError):
                return False
        self.nodes = super().observe(step, phase="Ready", check=ready)
        owned_surface(self.nodes, dict(pid=self.process.pid, hwnd=int(self.hwnd)))
        row = self.evidence["observations"][-1]
        row["legacy_metrics"] = {str(key): self.metric(key) for key in METRICS}
        source_state(self.evidence["observations"][0], row)
        return self.nodes

    def action(self, label, op, identity):
        node = self.nodes.get(identity, {})
        pattern = {"invoke": 10000, "select": 10010, "toggle": 10015}[op]
        require(node.get("enabled") is True and node.get("offscreen") is False
                and pattern in node.get("patterns", []), "L07 unavailable action: " + identity)
        self.owned()
        self.call(label, op, id=identity)

    def invoke(self, label, identity):
        self.action(label, "invoke", identity)

    def stage(self, name):
        require(name in STAGES and name != "initial", "unknown L07 retained stage")
        fixture.capture(self.legacy_root, name)
        self.evidence["stage_boundaries"].append(dict(stage=name, command=len(self.evidence["commands"])))

    def shot(self, name):
        row = self.evidence["observations"][-1]
        require(name in CAPTURES and row["step"] == CAPTURES[name] and self.size == (880, 520),
                "L07 capture is not its expected compact pane")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=row["step"], command=row["command"], process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def pack(self):
        evidence = self.legacy_root / "Evidence"
        paths = sorted(evidence.rglob("*"))
        require(all(not path.is_symlink() for path in paths), "L07 evidence contains a symlink")
        paths = [path for path in paths if path.is_file()]
        require(len(paths) <= 2048 and sum(path.stat().st_size for path in paths) <= 8*1024*1024
                and all(path.stat().st_size <= fixture.MAX_FILE for path in paths), "L07 evidence archive bounds")
        target = self.output / "legacy-accessibility-files.zip"
        with zipfile.ZipFile(target, "x", compression=zipfile.ZIP_STORED) as archive:
            for path in paths:
                archive.writestr(path.relative_to(evidence).as_posix(), path.read_bytes())
        fixture.safe_zip(target.read_bytes())
        self.retain(target, target.name)

    def run(self):
        self.launch(PROCESS)
        self.observe("home", predicate=lambda nodes: button(nodes, "home.music"))
        self.invoke("open-library", "home.music")
        self.observe("library", predicate=lambda nodes: button(nodes, "library.action.arrange"))
        self.invoke("open-actions", "library.action.arrange")
        self.observe("actions", predicate=lambda nodes: button(nodes, "library.action.preserved"))
        self.invoke("open-preserved", "library.action.preserved")
        self.observe("trash-initial")
        self.stage("opened")
        self.action("select-c", "select", row_id(1, fixture.C))
        self.observe("selected-c")
        self.action("mark-b", "toggle", mark_id(0, fixture.B))
        self.observe("marked-b")
        self.shot("legacy-marked-880x520.png")
        self.call("keep-prepare", "keep", id=PREFIX + "prepare-restore", key="old-prepare")
        self.invoke("prepare-restore-first", PREFIX + "prepare-restore")
        self.observe("restore-confirm-first")
        stale_refusal(self.call("stale-prepare", "retained-invoke", key="old-prepare", allow_error=True))
        self.observe("stale-prepare-refused")
        self.call("keep-confirm", "keep", id=PREFIX + "confirm-restore", key="old-confirm")
        self.invoke("cancel-restore", PREFIX + "back")
        self.observe("restore-cancelled")
        self.stage("restore-cancelled")
        self.invoke("prepare-restore-second", PREFIX + "prepare-restore")
        self.observe("restore-confirm-second")
        stale_refusal(self.call("stale-confirm", "retained-invoke", key="old-confirm", allow_error=True))
        self.observe("stale-confirm-refused")
        self.shot("legacy-restore-confirm-880x520.png")
        self.invoke("confirm-restore", PREFIX + "confirm-restore")
        self.observe("restored-b")
        self.stage("restored-b")
        self.action("select-queue", "select", PREFIX + "queue")
        self.observe("queue-initial")
        self.invoke("prepare-queue-all", PREFIX + "prepare-queue")
        self.observe("queue-all-refused")
        self.stage("queue-all-refused")
        self.action("available-only", "toggle", PREFIX + "available-only")
        self.observe("queue-available")
        self.invoke("prepare-queue-first", PREFIX + "prepare-queue")
        self.observe("queue-confirm-first")
        self.call("keep-queue-confirm", "keep", id=PREFIX + "confirm-queue", key="old-queue-confirm")
        self.invoke("cancel-queue", PREFIX + "back")
        self.observe("queue-cancelled")
        self.stage("queue-cancelled")
        stale_refusal(self.call("stale-queue-confirm", "retained-invoke", key="old-queue-confirm", allow_error=True))
        self.observe("stale-queue-refused")
        self.invoke("prepare-queue-second", PREFIX + "prepare-queue")
        self.observe("queue-confirm-second")
        self.shot("legacy-queue-confirm-880x520.png")
        self.invoke("confirm-queue", PREFIX + "confirm-queue")
        self.observe("queue-applied")
        self.stage("queue-applied")
        self.invoke("back-to-library", PREFIX + "back")
        self.observe("library-returned", predicate=lambda nodes: button(nodes, "library.action.preserved"))
        self.stage("finished")
        self.pack()
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                           (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json")):
            self.retain(path, name)
        self.close()
        self.client.finish()
        require(time.monotonic() < self.deadline, "L07 proof exceeded deadline")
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
