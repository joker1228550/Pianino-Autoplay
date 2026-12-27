#!/usr/bin/env python3
"""Exercise explicit K01 navigation with owned local fixtures and a real UIA client."""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from shortcut_confirmation_receipt import clear_confirmation
from command_navigation_receipt import (CAPTURES, CLEAR, CLOSE, NOTES, OPEN, PROCESS, SCHEMA, VERSIONS,
    button, categories_surface, destination_surface, refused_open, search_surface, source_binding, stale_refusal)
from search_rehearsal_window import Proof as SearchProof


class Proof(SearchProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started + 240
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit), pointer=[])

    def navigation(self, step, query, title=None, enabled=True):
        return self.check(step, lambda nodes: search_surface(nodes, query, title, enabled))

    def destination(self, step, title):
        return self.check(step, lambda nodes: destination_surface(nodes, title))

    def click_open(self):
        self.owned()
        button(self.nodes, OPEN)
        row = self.evidence["observations"][-1]
        rx, ry, _, _ = self.nodes["pianino.studio"]["bounds"]
        x, y, width, height = self.nodes[OPEN]["bounds"]
        point = [int(x - rx + width // 2), int(y - ry + height // 2)]
        require(0 <= point[0] < self.size[0] and 0 <= point[1] < self.size[1], "K01 pointer outside owned client")
        self.click(*point)
        self.evidence["pointer"].append(dict(label="notes-pointer", id=OPEN, point=point,
            pid=self.process.pid, hwnd=int(self.hwnd), command=row["command"], physical=False,
            messages=[[0x200, 0], [0x201, 1], [0x202, 0]]))

    def shot(self, name):
        row = self.evidence["observations"][-1]
        require(CAPTURES.get(name) == row["step"] and self.size == (880, 520), "K01 capture boundary")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=row["step"], command=row["command"], process=PROCESS, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def run(self):
        self.launch(PROCESS)
        self.load_library()
        self.call("cue", "range", id="studio.seek", number=1.25)
        self.observe("cued")
        self.call("focus-origin", "focus", id="workspace.controls")
        self.observe("origin-focused", check=lambda nodes: nodes.get("workspace.controls", {}).get("focused") is True)
        self.invoke("open-controls", "workspace.controls")
        self.controls("controls")
        self.invoke("empty-draft", "controls.empty")
        self.check("empty-confirmation", clear_confirmation)
        self.invoke("confirm-empty-draft", "controls.empty.confirm")
        self.controls("empty")
        self.find("dirty-find", "dirty-find")
        self.call("dirty-query", "set-value", id="controls.find", text="ноты")
        self.navigation("dirty-ready", "ноты", NOTES, False)
        refused_open(self.call("dirty-refusal", "invoke", id=OPEN, allow_error=True))
        self.navigation("dirty-refused", "ноты", NOTES, False)
        self.invoke("leave-dirty-find", "controls.cancel")
        self.controls("dirty-controls")
        self.invoke("undo-draft", "controls.undo")
        self.controls("draft-restored")
        self.find("find", "find")
        self.call("notes-query", "set-value", id="controls.find", text="ноты")
        self.navigation("notes-ready", "ноты", NOTES)
        self.shot("command-search-880x520.png")
        self.call("keep-notes-open", "keep", id=OPEN, key="old-notes-open")
        self.call("versions-query", "set-value", id="controls.find", text="версии")
        self.navigation("versions-ready", "версии", VERSIONS)
        stale_refusal(self.call("stale-notes-open", "retained-invoke", key="old-notes-open", allow_error=True))
        self.navigation("stale-refused", "версии", VERSIONS)
        self.press("versions-enter", 13)
        self.destination("versions-open", VERSIONS)
        self.press("versions-escape", 27)
        self.navigation("versions-returned", "версии", VERSIONS)
        self.call("notes-query-again", "set-value", id="controls.find", text="ноты")
        self.navigation("notes-ready-again", "ноты", NOTES)
        self.call("focus-open", "focus", id=OPEN)
        self.navigation("notes-focused", "ноты", NOTES)
        self.click_open()
        self.destination("notes-open", NOTES)
        self.shot("command-source-880x520.png")
        self.invoke("notes-back", "source.action.back")
        self.navigation("notes-returned", "ноты", NOTES)
        self.invoke("clear", CLEAR)
        self.check("categories", categories_surface)
        self.invoke("close-search", CLOSE)
        self.observe("origin-returned", check=lambda nodes: nodes.get("workspace.controls", {}).get("focused") is True)
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                           (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json"),
                           (self.music / "music.pnlib", "library-after.pnlib")):
            self.retain(path, name)
        self.close()
        self.client.finish()
        require(time.monotonic() < self.deadline, "K01 proof exceeded its bounded deadline")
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
