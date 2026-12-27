#!/usr/bin/env python3
"""Real Assist-to-Manual refusal and success, using an original tiny fixture.

The ordinary Home/Library/Assist route plays the existing nine-note exercise
through the clocked CI sink. Its bass is valid accompaniment but has no manual
key in the Studio layout. A refused Manual choice must preserve that completed
attempt; explicitly switching to Virtual Piano then permits a silent visit.
"""
import argparse
from hashlib import sha256
from pathlib import Path
import subprocess
import traceback

from accessibility_receipt import require
from assist_owner_window import Proof as AssistProof
from assist_owner_receipt import fixed_manual_record

ROOT = Path(__file__).resolve().parents[3]
STATE = (0, 1, 2, 3, 5, 7, 8, 9, 11, 20, 29, 43, 70, 286, 316, 740, 741, 981)
REFUSAL = "Для ноты нет клавиши. Проверьте раскладку"


class Proof(AssistProof):
    def __init__(self, exe, bank, output, commit):
        super().__init__(exe, bank, output, commit)
        self.evidence.update(schema="pianino.assist-manual-transition.native.v1", passed=False,
            scope="atomic refused Assist-to-Manual choice and silent compatible visit",
            preservation=[], states=[])
        for name in ("rust/baseline/tools/assist_manual_transition_window.py",
                     "rust/crates/neon/src/win/manual.rs",
                     "rust/crates/neon/src/win/studio_mode.rs"):
            raw = (ROOT / name).read_bytes()
            pinned = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT)
            require(raw == pinned, "uncommitted Manual transition source: " + name)
            self.evidence["source_files"].append(dict(file=name, bytes=len(raw),
                                                       sha256=sha256(raw).hexdigest()))

    def state(self, step):
        row = dict(step=step, phase=self.phase(), values={str(key): self.metric(key) for key in STATE})
        self.evidence["states"].append(row)
        return row

    def fixed_record(self):
        paths = (("source", self.midi),
                 ("ranking", self.practice / "Records/neon-performance-results3187.json"),
                 ("ranking-backup", self.practice / "Records/neon-performance-results3187.json.bak"))
        data = {}
        for label, path in paths:
            require(path.is_file() and not path.is_symlink(), "missing original data: " + label)
            data[label] = path.read_bytes()
        absent = all(not path.exists() and not path.is_symlink()
                     for path in (self.practice / "practice.pnh", self.practice / "practice.pnh.bak"))
        record = fixed_manual_record(data["source"], data["ranking"], data["ranking-backup"],
                                     summary_absent=absent)
        return paths, data, record

    def fixed_record_ready(self):
        try:
            self.fixed_record()
        except (OSError, ValueError) as error:
            self.expected = dict(fixed_record=f"{type(error).__name__}: {error}")
            return False
        self.expected = {}
        return True

    def preserved(self, step):
        paths, data, record = self.fixed_record()
        files = {}
        for label, path in paths:
            self.retain(path, step + "-" + label + ".bin")
            files[label] = self.evidence["files"][-1]
        self.evidence["preservation"].append(dict(step=step, files=files,
            adaptive_summary_absent=True, completed_fixed_record=record))
        return data

    def run(self):
        self.ordinary("transition")
        self.choose("choose-fixed-easy", 1001, 1)
        self.choose("choose-full-speed", 1003, 3)
        self.choices("fixed-easy-prepared", 1, 2, 3)
        self.panel_close("start-one-attempt", 1006)
        self.observe("actual-assist-playing", phase="Playing")
        self.observe("completed-assist", phase="Finished", check=lambda nodes:
            nodes.get("studio.mode.manual", {}).get("enabled") is True)
        self.wait(self.fixed_record_ready, "completed fixed ranking saved", 20)
        before = self.state("before-refused-manual")
        require(before["values"]["0"] > 0 and before["values"]["981"] == 1
                and before["values"]["7"] == before["values"]["8"] == before["values"]["20"] == 8
                and before["values"]["43"] == 0 and before["values"]["70"] == 9
                and before["values"]["286"] == 43, "completed nine-note Assist baseline differs")
        original = self.preserved("before")
        self.capture("assist-before-refusal.png")

        self.invoke("choose-incompatible-manual", "studio.mode.manual")
        refused = self.observe("incompatible-manual-refused", check=lambda nodes:
            REFUSAL in nodes.get("screen.status", {}).get("name", ""))
        after = self.state("after-refused-manual")
        # This assertion fails on the previous two-step route: it publishes
        # Automatic at frame zero before Guide rejects the bass note.
        require(after["phase"] == before["phase"] and after["values"] == before["values"]
                and refused.get("studio.mode.assisted", {}).get("selected") is True
                and "manual.back" not in refused,
                "refused Manual choice destroyed the existing Assist attempt or cue")
        require(self.preserved("after-refusal") == original,
                "refused Manual choice changed source, history or ranking")
        self.capture("assist-after-refusal.png")

        self.invoke("choose-compatible-keyboard", "studio.mapping")
        self.observe("virtual-keyboard-selected", phase="Finished", check=lambda nodes:
            "Virtual Piano" in nodes.get("studio.mapping", {}).get("name", ""))
        self.invoke("choose-compatible-manual", "studio.mode.manual")
        self.observe("compatible-manual-ready", phase="Ready", check=lambda nodes:
            nodes.get("manual.back", {}).get("enabled") is True)
        require(self.metric(981) == 0 and self.metric(140) == 0 and self.metric(141) == 9
                and self.metric(143) == 9 and self.metric(142) == self.metric(144) == 0
                and self.metric(0) == self.metric(43) == self.metric(741) == 0,
                "compatible Manual choice lost notes or started playback")
        self.state("manual-ready-without-playback")
        require(self.preserved("manual-ready") == original,
                "successful Manual choice changed an already completed attempt")
        self.capture("manual-ready.png")
        self.invoke("leave-manual-visit", "manual.back")
        self.observe("ordinary-source-restored", phase="Ready", check=lambda nodes:
            nodes.get("studio.mode.automatic", {}).get("selected") is True)
        require(self.metric(981) == 0 and self.metric(0) == self.metric(43) == self.metric(741) == 0
                and self.metric(70) == 9 and self.metric(286) == 43,
                "Manual return started playback or changed its source")
        self.state("returned-without-playback")
        require(self.preserved("after-return") == original,
                "Manual return duplicated or changed the completed attempt")
        self.close()
        require(self.preserved("after-close") == original,
                "closing after Manual return recorded the previous attempt again")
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
