#!/usr/bin/env python3
"""Actual ordinary Assist preference persistence, cancellation and recovery.

Each process enters through Home and the indexed library. The original tiny
exercise and isolated preference path are shared only for this proof; every
selection, recovery, Start and Stop uses the real native UIA controls.
"""
import argparse
from hashlib import sha256
from pathlib import Path
import subprocess
import traceback

from accessibility_receipt import require
from assist_owner_window import Proof as AssistProof
from assist_owner_receipt import LEVELS, MODES, SPEEDS
from attempt_review_receipt import fixture_bytes

ROOT = Path(__file__).resolve().parents[3]
SOURCES = (
    "rust/baseline/tools/assist_choice_window.py",
    "rust/crates/neon/src/win/assist_settings.rs",
    "rust/crates/neon/src/training/setup.rs",
    "rust/crates/neon/src/training/setup/preferences.rs",
    "rust/crates/neon/src/training/setup/preferences/tests.rs",
)


class Proof(AssistProof):
    def __init__(self, exe, bank, output, commit):
        super().__init__(exe, bank, output, commit)
        self.preference = self.output / "shared-profile" / "assist-settings.v1"
        self.evidence.update(schema="pianino.assist-choice.native.v1", passed=False,
            scope="accepted choice restart, cancellation, keyboard isolation and explicit damaged recovery",
            preference_states=[], silent_preparations=[])
        known = {row["file"] for row in self.evidence["source_files"]}
        for name in SOURCES:
            raw = (ROOT / name).read_bytes()
            pinned = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT)
            require(raw == pinned, "uncommitted Assist preference source: " + name)
            if name not in known:
                self.evidence["source_files"].append(dict(file=name, bytes=len(raw),
                                                          sha256=sha256(raw).hexdigest()))

    def launch(self, label):
        super().launch(label, assist_profile=self.preference)

    def quiet(self, step):
        state = dict(frame=self.metric(0), duration=self.metric(316),
                     phase=self.metric(740), run_id=self.metric(741), training=self.metric(981),
                     audition=self.metric(43))
        require(state["frame"] == state["phase"] == state["run_id"]
                == state["training"] == state["audition"] == 0,
                "preference read or draft selection started or replaced the source: " + step)
        self.evidence["silent_preparations"].append(dict(step=step, **state))

    def selection(self, step, mode, ceiling, speed):
        def ready(nodes):
            return (nodes.get("1001", {}).get("selection_names") == [MODES[mode]]
                    and nodes.get("1003", {}).get("selection_names") == [SPEEDS[speed]]
                    and nodes.get("1006", {}).get("enabled") is True
                    and (mode != 5 or (
                        nodes.get("1002", {}).get("selection_names") == [LEVELS[ceiling]]
                        and nodes["1002"]["enabled"] and not nodes["1002"]["offscreen"])))
        rows = self.observe(step, phase="Ready", check=ready)
        self.quiet(step)
        return rows

    def configure(self, step, mode, ceiling, speed):
        self.choose(step + "-mode", 1001, mode)
        if mode == 5:
            self.choose(step + "-ceiling", 1002, ceiling)
        self.choose(step + "-speed", 1003, speed)
        return self.selection(step + "-preview", mode, ceiling, speed)

    def config(self, step, studio, virtual):
        expected = bytearray(b"PNASST1\0")
        for choice in (studio, virtual):
            expected.extend(b"\0\0\0\0" if choice is None else bytes((1, *choice)))
        raw = self.preference.read_bytes()
        require(raw == expected, "accepted Assist choice differs after restart: " + step)
        self.retain(self.preference, step + ".bin")
        self.evidence["preference_states"].append(dict(step=step, studio=studio, virtual=virtual,
                                                       bytes=len(raw), sha256=sha256(raw).hexdigest()))
        return raw

    def panel_capture(self, name):
        self.evidence["captures"].append(self.panel.capture(self.output / name))

    def start_stop(self, step):
        self.panel_close(step + "-start", 1006)
        self.observe(step + "-playing", phase="Playing")
        require(self.metric(741) > 0 and self.metric(981) == 1,
                "explicit Start did not own a real Assist run")
        self.invoke(step + "-stop", "studio.stop")
        self.observe(step + "-stopped", phase="Stopped")

    def close_source(self, step):
        require(self.midi.read_bytes() == fixture_bytes(), "Assist choices changed the original MIDI")
        self.close()
        require(self.midi.read_bytes() == fixture_bytes(), "closing changed the original MIDI")
        self.evidence["preference_states"].append(dict(step=step, original_midi_unchanged=True))

    def virtual_panel(self, step):
        self.panel_close(step + "-leave-studio-choice", 1007)
        self.invoke(step + "-virtual-layout", "studio.mapping")
        self.observe(step + "-virtual-selected", phase="Ready", check=lambda rows:
            "Virtual Piano" in rows.get("studio.mapping", {}).get("name", ""))
        self.invoke(step + "-open-virtual-assist", "studio.assist")
        self.bind_panel(step + "-virtual-bind")

    def run(self):
        self.ordinary("fresh-cancel")
        self.selection("fresh-default", 2, 2, 3)
        self.configure("fresh-unaccepted", 5, 3, 1)
        self.panel_close("fresh-cancel-draft", 1007)
        require(not self.preference.exists() and not self.preference.parent.exists(),
                "viewing or cancelling an unaccepted choice wrote a profile")
        self.close_source("fresh-closed")

        self.ordinary("remember-adaptive")
        self.selection("cancel-left-default", 2, 2, 3)
        self.configure("accepted-adaptive", 5, 3, 1)
        self.start_stop("accepted-adaptive")
        retained = self.config("adaptive-retained", (0, 3, 70), None)
        self.close_source("accepted-closed")

        self.ordinary("restart-cancel")
        self.selection("restarted-adaptive", 5, 3, 1)
        self.panel_capture("restarted-adaptive.png")
        self.configure("changed-but-cancelled", 4, 4, 0)
        self.panel_close("cancel-replacement", 1007)
        require(self.preference.read_bytes() == retained, "cancel replaced the accepted choice")
        self.close_source("cancelled-replacement-closed")

        self.ordinary("layout-isolation")
        self.selection("studio-choice-before-layout", 5, 3, 1)
        self.virtual_panel("layout-isolation")
        self.selection("virtual-default-not-studio-choice", 2, 2, 3)
        self.configure("accepted-virtual-fixed", 1, 1, 2)
        self.start_stop("accepted-virtual-fixed")
        retained = self.config("both-layouts-retained", (0, 3, 70), (1, 1, 85))
        self.close_source("virtual-choice-closed")

        self.ordinary("both-layouts-restarted")
        self.selection("studio-choice-still-independent", 5, 3, 1)
        self.virtual_panel("both-layouts-restarted")
        self.selection("virtual-choice-restarted", 1, 1, 2)
        self.panel_capture("restarted-virtual-fixed.png")
        self.panel_close("cancel-restarted-virtual", 1007)
        require(self.preference.read_bytes() == retained, "restoring preferences rewrote their file")
        self.close_source("both-restarted-closed")

        damaged = b"PNASST9\0unknown preferences kept for explicit recovery"
        self.preference.write_bytes(damaged)
        self.ordinary("damaged-cancel")
        rows = self.selection("damaged-falls-back-without-start", 2, 2, 3)
        require("повреждён" in rows["1005"]["name"]
                and rows.get("1008", {}).get("enabled") is True,
                "damaged preferences lack an explicit recovery explanation")
        self.panel_capture("damaged-preference.png")
        self.invoke("stage-recovery-only", "1008")
        self.selection("recovery-draft-is-silent", 2, 2, 3)
        self.panel_close("cancel-recovery-draft", 1007)
        require(self.preference.read_bytes() == damaged
                and list(self.preference.parent.glob("*.recovery*")) == [],
                "cancelling recovery changed or archived the original file")
        self.close_source("cancelled-recovery-closed")

        self.ordinary("damaged-local-start")
        self.configure("damaged-use-explicit-choice", 1, 1, 2)
        self.start_stop("damaged-use-explicit-choice")
        require(self.preference.read_bytes() == damaged,
                "ordinary Start silently replaced a damaged preference")
        self.close_source("damaged-local-closed")

        self.ordinary("recover-accepted")
        self.invoke("explicitly-recover-choice", "1008")
        self.configure("recovered-choice", 5, 1, 0)
        require(self.preference.read_bytes() == damaged, "recovery wrote before explicit Start")
        self.start_stop("recovered-choice")
        retained = self.config("recovered-retained", (0, 1, 50), None)
        backup = self.preference.with_name(self.preference.name + ".recovery")
        require(backup.read_bytes() == damaged, "recovery did not preserve the exact damaged source")
        self.retain(backup, "damaged-preference-backup.bin")
        self.close_source("recovered-closed")

        self.ordinary("recovered-restarted")
        self.selection("recovered-choice-restarted", 5, 1, 0)
        self.panel_capture("recovered-choice.png")
        self.panel_close("leave-recovered-choice", 1007)
        require(self.preference.read_bytes() == retained and backup.read_bytes() == damaged,
                "reading recovered defaults changed the settings or their backup")
        self.close_source("recovered-restarted-closed")
        self.client.finish()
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


if __name__ == "__main__":
    main()
