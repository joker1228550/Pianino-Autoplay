#!/usr/bin/env python3
"""Inspect an owned duplicate group through UIA and ordinary Enter/Escape.

Usage: duplicate_groups_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
Only existing local original test exercises and the isolated profile are used.
"""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from r2_personal_assist_window import Proof as PersonalProof
from duplicate_groups_receipt import CAPTURES, FLAGS, MEMBERS, METRICS, OVERVIEW, PREFIX, PROCESS, SCHEMA, source_binding, source_index, stale_refusal, surface


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started+240
        self.initial = (self.music/"music.pnlib").read_bytes()
        self.rows = source_index(self.initial)
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit), **dict.fromkeys(FLAGS, False))
        self.retain(self.music/"music.pnlib", "library-before.pnlib")

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline-time.monotonic()
        require(remaining > 0, "group route exceeded deadline")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic()+12 < self.deadline, "group call cannot fit deadline")
        return super().call(label, op, **args)

    def observe(self, step):
        if step in OVERVIEW | MEMBERS:
            self.wait(lambda: self.metric(270) == 1 and self.metric(271) == 2, "completed whole-library comparison", 30)
        def ready(nodes):
            try: surface(nodes, step, self.rows); return True
            except (ValueError, KeyError): return False
        nodes = super().observe(step, check=ready)
        self.evidence["observations"][-1]["audit_metrics"] = {str(k): self.metric(k) for k in METRICS}
        require((self.music/"music.pnlib").read_bytes() == self.initial, "group inspection wrote the library")
        return nodes

    def press(self, label, key):
        self.owned(); self.key(key)
        self.evidence["owned_keys"].append(dict(label=label, key=key, process=PROCESS, pid=self.process.pid,
            hwnd=int(self.hwnd), command=len(self.evidence["commands"]), physical=False,
            messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]))

    def shot(self, name):
        row = self.evidence["observations"][-1]
        require(CAPTURES.get(name) == row["step"] and self.size == (880, 520), "group capture stage")
        self.owned(); self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output/name).stat().st_size, step=row["step"], command=row["command"],
            process=PROCESS, pid=self.process.pid, hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def run(self):
        self.launch(PROCESS); self.observe("home")
        self.invoke("open-library", "home.music")
        self.call("filter-original", "set-value", id="library.search", text="Original nine")
        self.call("select-original", "select", id="library.song.43"); self.observe("filtered")
        self.invoke("open-actions", "library.action.arrange"); self.observe("actions-open")
        self.invoke("compare-library", "library.action.duplicates"); self.observe("groups")
        self.shot("duplicate-groups-880x520.png")
        self.call("keep-group", "keep", id=PREFIX+"group.1", key="old-group")
        self.call("keep-back", "keep", id=PREFIX+"back", key="old-back")
        self.invoke("open-group", PREFIX+"group.1"); self.observe("members")
        self.shot("duplicate-members-880x520.png")
        stale_refusal(self.call("stale-group", "retained-invoke", key="old-group", allow_error=True)); self.observe("stale-group-refused")
        stale_refusal(self.call("stale-back", "retained-invoke", key="old-back", allow_error=True)); self.observe("stale-back-refused")
        self.invoke("back-groups", PREFIX+"back"); self.observe("returned-groups")
        self.call("focus-group", "focus", id=PREFIX+"group.1"); self.observe("group-focused")
        self.press("keyboard-members", 13); self.observe("keyboard-members")
        self.press("keyboard-groups", 27); self.observe("keyboard-groups")
        self.call("keep-visit", "keep", id=PREFIX+"group.1", key="old-visit")
        self.invoke("leave-report", PREFIX+"back"); self.observe("returned-library")
        self.invoke("compare-again", "library.action.duplicates"); self.observe("new-groups")
        stale_refusal(self.call("stale-visit", "retained-invoke", key="old-visit", allow_error=True)); self.observe("stale-visit-refused")
        self.invoke("leave-again", PREFIX+"back"); self.observe("final-library")
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                           (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json"), (self.music/"music.pnlib", "library-after.pnlib")):
            self.retain(path, name)
        self.close(); self.client.finish()
        require(time.monotonic() < self.deadline, "group deadline")
        self.evidence["execution_completed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output"): parser.add_argument(name, type=Path)
    parser.add_argument("commit"); parser.add_argument("inputs", type=Path)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit, args.inputs)
    try: proof.run()
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error), waiting_for=proof.waiting_for,
            traceback=traceback.format_exc(), child_exit=proof.process.poll() if proof.process is not None else None)
        raise
    finally: proof.cleanup()


if __name__ == "__main__": main()
