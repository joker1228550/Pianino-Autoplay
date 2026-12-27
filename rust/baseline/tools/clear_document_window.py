#!/usr/bin/env python3
"""Exercise S03.A012 through the real owned window and UI Automation."""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from clear_document_receipt import (CANCEL, CONFIRM, PROCESS, SCHEMA, confirmation,
    source_binding, stale_refusal)
from search_rehearsal_window import Proof as SearchProof


class Proof(SearchProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started + 240
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit), recovery=[], pointer=[])

    def open_clear(self, label):
        self.invoke(label + "-menu", "workspace.more")
        self.observe(label + "-menu", check=lambda n: n.get("studio.clear", {}).get("enabled") is True)
        self.invoke(label + "-open", "studio.clear")
        self.check(label + "-confirmation", confirmation)

    def shot(self):
        self.owned()
        self.capture("clear-document-880x520.png")
        row = self.evidence["observations"][-1]
        self.evidence["captures"][-1].update(bytes=(self.output / "clear-document-880x520.png").stat().st_size,
            step=row["step"], command=row["command"], process=PROCESS, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def run(self):
        self.launch(PROCESS)
        self.load_library()
        self.call("cue", "range", id="studio.seek", number=1.25)
        self.observe("cued")
        self.open_clear("first")
        self.shot()
        self.call("keep-old-confirm", "keep", id=CONFIRM, key="old-clear-confirm")
        self.call("focus-cancel", "focus", id=CANCEL)
        self.observe("cancel-focused", check=lambda n: n.get(CANCEL, {}).get("focused") is True)
        self.press("cancel-enter", 13)
        self.observe("cancelled", check=lambda n: "studio.play" in n and CONFIRM not in n)
        self.open_clear("second")
        stale_refusal(self.call("stale-confirm", "retained-invoke", key="old-clear-confirm", allow_error=True))
        self.check("stale-refused", confirmation)
        self.press("cancel-escape", 27)
        self.observe("escaped", check=lambda n: "studio.play" in n and CONFIRM not in n)
        self.open_clear("final")
        self.owned()
        self.click(4, 100)
        self.evidence["pointer"].append(dict(step="outside-pointer", point=[4, 100], pid=self.process.pid,
            hwnd=int(self.hwnd), command=len(self.evidence["commands"]), physical=False,
            messages=[[0x200, 0], [0x201, 1], [0x202, 0]]))
        self.check("outside-retained", confirmation)
        self.call("focus-confirm", "focus", id=CONFIRM)
        self.observe("confirm-focused", check=lambda n: n.get(CONFIRM, {}).get("focused") is True)
        self.press("confirm-enter", 13)
        self.observe("cleared", check=lambda n: "home.music" in n and "studio.play" not in n and CONFIRM not in n)
        stale_refusal(self.call("stale-after-clear", "retained-invoke", key="old-clear-confirm", allow_error=True))
        self.observe("home-retained", check=lambda n: "home.music" in n)
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                           (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json"),
                           (self.music / "music.pnlib", "library-after.pnlib")):
            self.retain(path, name)
        versions = sorted((self.work / "Versions").glob("*.pnversion"))
        require(len(versions) == 1, "clear must create exactly one recovery version")
        for index, path in enumerate(versions):
            name = f"recovery-{index}.pnversion"
            self.retain(path, name)
            self.evidence["recovery"].append(name)
        self.close()
        self.client.finish()
        require(time.monotonic() < self.deadline, "clear proof exceeded deadline")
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
