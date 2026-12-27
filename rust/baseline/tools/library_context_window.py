#!/usr/bin/env python3
"""Owned L02 row context menus over the repository's isolated existing fixtures.

Usage: library_context_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
Apps/Escape and pointer messages target the verified application HWND. No
physical input, audible playback, game performance or external source is used.
"""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from r2_personal_assist_window import Proof as PersonalProof
from library_context_receipt import (CAPTURES, CONTEXT, DETAILS, FLAGS, METRICS, PROCESS, SCHEMA, SET_QUERY, SET_TITLE, STATES,
    index_state, owned_surface, queue_state, source_binding, source_state, stale_refusal, surface)


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started + 240
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit), owned_pointer=[],
                             owned_context=[], **dict.fromkeys(FLAGS, False))
        self.initial = (self.music / "music.pnlib").read_bytes()
        self.nodes = None

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "L02 exceeded its 240 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic() + 12 < self.deadline, "L02 UIA call cannot fit its deadline")
        return super().call(label, op, **args)

    def observe(self, step):
        state = STATES[step]
        def ready(nodes):
            try:
                surface(nodes, state)
                return True
            except (ValueError, KeyError):
                return False
        self.nodes = super().observe(step, phase="Ready", check=ready)
        owned_surface(self.nodes, dict(pid=self.process.pid, hwnd=int(self.hwnd)))
        row = self.evidence["observations"][-1]
        row["context_metrics"] = {str(key): self.metric(key) for key in METRICS}
        source_state(self.evidence["observations"][0], row)
        index = self.music / "music.pnlib"
        index_state(index.read_bytes(), self.initial, state["favorite"], state["collection"], state["excluded"])
        self.retain(index, "index-" + step + ".pnlib")
        queue = self.music / "queue.pnq"
        row["queue_exists"] = queue.exists()
        if state["queue"] is None:
            require(not queue.exists(), "L02 navigation created a queue")
        else:
            queue_state(queue.read_bytes(), state["queue"])
            self.retain(queue, "queue-" + step + ".pnq")
        return self.nodes

    def invoke(self, label, identity):
        self.owned()
        self.call(label, "invoke", id=identity)

    def event(self, step):
        self.owned()
        return dict(step=step, process=self.label, pid=self.process.pid, hwnd=int(self.hwnd),
                    command=len(self.evidence["commands"]), physical=False)

    def press(self, step, key):
        row = self.event(step)
        self.ui.foreground(self.hwnd)
        self.key(key)
        row.update(key=key, messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]])
        self.evidence["owned_keys"].append(row)

    def keyboard_context(self, step):
        row = self.event(step)
        self.ui.message(self.hwnd, 0x7b, int(self.hwnd), -1)
        row.update(messages=[[0x7b, int(self.hwnd), -1]])
        self.evidence["owned_context"].append(row)

    def right_click(self, step, identity):
        row = self.event(step)
        node = self.nodes[identity]
        x, y, width, height = node["bounds"]
        client = self.nodes["pianino.studio"]["bounds"][:2]
        point = [int(x + width / 2 - client[0]), int(y + height / 2 - client[1])]
        require(node["offscreen"] is False and all(0 <= v < size for v, size in zip(point, self.size)),
                "L02 context pointer is outside its visible owned row")
        packed = point[0] | (point[1] << 16)
        messages = [[0x200, 0, packed], [0x204, 2, packed], [0x205, 0, packed]]
        for message, keys, value in messages:
            self.ui.message(self.hwnd, message, keys, value)
        row.update(target=identity, basis=self.evidence["observations"][-1]["step"], point=point,
                   bounds=node["bounds"], size=list(self.size), messages=messages)
        self.evidence["owned_pointer"].append(row)

    def shot(self, name):
        row = self.evidence["observations"][-1]
        require(CAPTURES.get(name) == row["step"] and self.size == (880, 520), "L02 capture boundary")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=row["step"], command=row["command"], process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def run(self):
        self.launch(PROCESS[0]); self.observe("home")
        self.invoke("open-library", "home.music")
        self.call("filter", "set-value", id="library.search", text=".mid")
        self.call("select-first", "select", id="library.song.43")
        self.call("mark-second", "add-selection", id="library.song.44")
        self.call("focus-search", "focus", id="library.search"); self.observe("group-ready")
        self.call("keep-base", "keep", id="library.action.favorite", key="base-favorite")
        self.press("apps-group", 0x5d); self.observe("group-root")
        stale_refusal(self.call("stale-base", "retained-invoke", key="base-favorite", allow_error=True))
        self.observe("base-refused")
        self.call("keep-root", "keep", id=CONTEXT+"favorite", key="root-favorite")
        self.invoke("group-edit", CONTEXT+"edit"); self.observe("group-edit")
        self.shot("context-group-edit-880x520.png")
        self.invoke("group-tags", CONTEXT+"tags"); self.observe("group-tags")
        self.invoke("tags-back", CONTEXT+"back"); self.observe("group-edit-returned")
        self.invoke("edit-back", CONTEXT+"back"); self.observe("group-root-returned")
        stale_refusal(self.call("stale-root", "retained-invoke", key="root-favorite", allow_error=True))
        self.observe("submenu-refused")
        self.press("escape-group", 27); self.observe("group-escaped")
        self.right_click("pointer-member", "library.song.44"); self.observe("group-pointer")
        self.call("keep-pointer", "keep", id=CONTEXT+"remove", key="pointer-remove")
        self.invoke("group-favorite", CONTEXT+"favorite"); self.observe("group-favorited")
        self.right_click("pointer-other", "library.song.45"); self.observe("single-pointer")
        stale_refusal(self.call("stale-pointer", "retained-invoke", key="pointer-remove", allow_error=True))
        self.observe("row-refused")
        self.press("escape-single", 27); self.observe("single-escaped")
        self.call("select-metadata", "select", id="library.song.43"); self.observe("single-ready")
        self.keyboard_context("context-keyboard"); self.observe("single-keyboard")
        self.invoke("single-edit", CONTEXT+"edit"); self.observe("single-edit")
        self.invoke("rename", CONTEXT+"rename"); self.observe("rename-editor")
        self.call("rename-input", "set-value", id=DETAILS+"value", text="Не сохранять")
        self.observe("rename-value")
        self.invoke("cancel-rename", DETAILS+"back")
        self.invoke("cancel-details", DETAILS+"back"); self.observe("rename-cancelled")
        self.press("apps-queue", 0x5d); self.observe("queue-root")
        self.invoke("queue-menu", CONTEXT+"queue"); self.observe("queue-menu")
        self.invoke("append", CONTEXT+"append"); self.observe("queue-added")
        self.press("apps-remove-queue", 0x5d); self.observe("queued-root")
        self.invoke("queued-menu", CONTEXT+"queue"); self.observe("queued-menu")
        self.invoke("remove-queue", CONTEXT+"remove-queue"); self.observe("queue-removed")
        self.invoke("queue-back", "playlist.back"); self.observe("queue-returned")
        self.press("apps-remove-record", 0x5d); self.observe("remove-root")
        self.invoke("request-remove", CONTEXT+"remove"); self.observe("remove-confirmation")
        self.press("cancel-remove", 27); self.observe("remove-cancelled")
        self.close()
        self.launch(PROCESS[1]); self.observe("restart-home")
        self.invoke("restart-library", "home.music")
        self.call("restart-filter", "set-value", id="library.search", text=".mid")
        self.call("restart-first", "select", id="library.song.43")
        self.call("restart-second", "add-selection", id="library.song.44"); self.observe("restart-selected")
        self.press("apps-restart", 0x5d); self.observe("restart-menu")
        self.shot("context-persisted-group-880x520.png")
        self.press("escape-restart", 27); self.observe("restart-returned")
        self.call("clear-pair-filter", "set-value", id="library.search", text="nine-note"); self.observe("clear-pair")
        self.invoke("clear-open-sets", "library.action.sets"); self.observe("clear-picker")
        self.invoke("clear-save-set", "library.set.save"); self.observe("clear-name")
        self.call("clear-set-name", "set-value", id="library.set.name", text=SET_TITLE); self.observe("clear-named")
        self.invoke("clear-create-set", "library.set.save"); self.observe("clear-set-saved")
        self.invoke("clear-enter-set", "library.set.open"); self.observe("clear-set-open")
        self.call("clear-single-filter", "set-value", id="library.search", text=SET_QUERY)
        self.invoke("clear-actions", "library.action.arrange"); self.observe("clear-filtered")
        self.invoke("clear-request", "library.action.clear"); self.observe("clear-confirmation")
        self.invoke("clear-confirm", "library.action.clear"); self.observe("clear-applied")
        self.call("clear-show-hidden", "set-value", id="library.search", text=""); self.observe("clear-hidden-retained")
        self.close()
        self.launch(PROCESS[2]); self.observe("clear-restart-home")
        self.invoke("clear-restart-library", "home.music"); self.observe("clear-restart-library")
        self.invoke("clear-restart-sets", "library.action.sets"); self.observe("clear-restart-picker")
        self.invoke("clear-restart-open", "library.set.open"); self.observe("clear-restart-set")
        self.invoke("clear-restart-actions", "library.action.arrange"); self.observe("clear-restart-actions")
        self.invoke("clear-undo", "library.action.restore"); self.observe("clear-restored")
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                           (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json")):
            self.retain(path, name)
        self.close(); self.client.finish()
        require(time.monotonic() < self.deadline, "L02 proof exceeded deadline")
        self.evidence["execution_completed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("commit"); parser.add_argument("inputs", type=Path)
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


if __name__ == "__main__": main()
