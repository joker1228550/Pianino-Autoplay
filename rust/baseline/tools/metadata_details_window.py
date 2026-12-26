#!/usr/bin/env python3
"""Exercise L04 through ordinary, owned Windows UIA controls.

Usage: metadata_details_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
Only the existing original fixture and isolated metadata profile are used.
The route never starts transport and never retries a mutating action.
"""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from r2_personal_assist_window import Proof as PersonalProof
from metadata_details_receipt import (CAPTURES, FLAGS, LIBRARY_STATES, METRICS, PREFIX, PROCESS,
    SCHEMA, STATES, button, card_surface, index_state, library_information, library_surface, owned_surface,
    source_binding, source_state, stale_refusal)


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started + 240
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit),
                             **dict.fromkeys(FLAGS, False))
        self.initial = (self.music / "music.pnlib").read_bytes()

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "L04 exceeded its 240 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic() + 12 < self.deadline, "L04 UIA call cannot fit its deadline")
        return super().call(label, op, **args)

    def observe(self, step):
        state = dict(STATES.get(step, {}))
        stage = state.pop("stage", LIBRARY_STATES.get(step, "single" if step == "restart-home" else "initial"))
        def ready(nodes):
            try:
                if state:
                    card_surface(nodes, **state)
                elif step in LIBRARY_STATES:
                    library_surface(nodes, marked=(43,) if step == "single-saved" else (43, 44))
                    library_information(nodes, self.initial, (self.music / "music.pnlib").read_bytes())
                else:
                    button(nodes, "home.music")
                return True
            except (ValueError, KeyError):
                return False
        nodes = super().observe(step, phase="Ready", check=ready)
        owned_surface(nodes, dict(pid=self.process.pid, hwnd=int(self.hwnd)))
        row = self.evidence["observations"][-1]
        row["metadata_metrics"] = {str(key): self.metric(key) for key in METRICS}
        source_state(self.evidence["observations"][0], row)
        index = self.music / "music.pnlib"
        index_state(index.read_bytes(), self.initial, stage)
        self.retain(index, "index-" + step + ".pnlib")
        return nodes

    def invoke(self, label, identity):
        self.owned()
        self.call(label, "invoke", id=identity)

    def field(self, prefix, action, value, *, keep=False):
        self.invoke(prefix, PREFIX + action)
        self.observe(prefix + "-editor")
        self.call(prefix + "-input", "set-value", id=PREFIX + "value", text=value)
        self.observe(prefix + "-value")
        if keep:
            self.call("keep-value", "keep", id=PREFIX + "value", key="old-value")
            self.call("keep-apply", "keep", id=PREFIX + action, key="old-apply")
        self.invoke(prefix + "-apply", PREFIX + action)
        self.observe(prefix + "-applied")

    def group_draft(self, prefix):
        self.invoke(prefix + "-details", "library.action.details")
        self.observe(prefix + "-open")
        self.field(prefix + "-tags", "add-tags", "Учебное, Общий", keep=prefix == "cancel")
        self.field(prefix + "-title", "title", "Набор")
        self.call(prefix + "-verify", "toggle", id=PREFIX + "verified")
        self.observe(prefix + "-verified")

    def shot(self, name):
        row = self.evidence["observations"][-1]
        require(name in CAPTURES and row["step"] == CAPTURES[name] and self.size == (880, 520),
                "L04 capture is not its expected compact card")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=row["step"], command=row["command"], process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def run(self):
        self.launch(PROCESS[0])
        self.observe("home")
        self.invoke("open-library", "home.music")
        self.call("filter-fixture", "set-value", id="library.search", text=".mid")
        self.call("select-first", "select", id="library.song.43")
        self.call("mark-second", "add-selection", id="library.song.44")
        self.observe("selected")
        self.group_draft("cancel")
        self.shot("metadata-draft-880x520.png")
        self.call("keep-save", "keep", id=PREFIX + "save", key="old-save")
        self.invoke("cancel-all", PREFIX + "back")
        self.observe("cancelled")
        self.invoke("reopen-after-cancel", "library.action.details")
        self.invoke("reopen-field", PREFIX + "add-tags")
        stale_refusal(self.call("stale-value", "retained-set-value", key="old-value", text="MUST NOT APPLY", allow_error=True))
        stale_refusal(self.call("stale-apply", "retained-invoke", key="old-apply", allow_error=True))
        stale_refusal(self.call("stale-save", "retained-invoke", key="old-save", allow_error=True))
        self.observe("stale-refused")
        self.invoke("cancel-reopened-field", PREFIX + "back")
        self.invoke("cancel-reopened-card", PREFIX + "back")
        self.group_draft("save")
        self.invoke("save-all", PREFIX + "save")
        self.observe("group-saved")
        self.shot("library-information-880x520.png")
        self.invoke("tags-details", "library.action.details")
        self.observe("tags-open")
        self.invoke("replace-tags", PREFIX + "replace-tags")
        self.observe("replace-editor")
        self.call("replace-input", "set-value", id=PREFIX + "value", text="Заменено, Убрать")
        self.observe("replace-value")
        self.invoke("replace-apply", PREFIX + "replace-tags")
        self.observe("replace-applied")
        self.invoke("remove-tags", PREFIX + "remove-tags")
        self.observe("remove-editor")
        self.call("remove-input", "set-value", id=PREFIX + "value", text="убрать")
        self.observe("remove-value")
        self.invoke("remove-apply", PREFIX + "remove-tags")
        self.observe("remove-applied")
        self.invoke("save-tag-changes", PREFIX + "save")
        self.observe("tags-saved")
        self.call("select-single", "select", id="library.song.43")
        self.invoke("single-details", "library.action.details")
        self.observe("single-open")
        self.field("single-title", "title", "Соло")
        self.call("single-verify", "toggle", id=PREFIX + "verified")
        self.observe("single-verified")
        self.invoke("save-single", PREFIX + "save")
        self.observe("single-saved")
        self.close()
        self.launch(PROCESS[1])
        self.observe("restart-home")
        self.invoke("restart-library", "home.music")
        self.call("restart-filter", "set-value", id="library.search", text=".mid")
        self.call("restart-first", "select", id="library.song.43")
        self.call("restart-second", "add-selection", id="library.song.44")
        self.observe("restart-selected")
        self.invoke("restart-card", "library.action.details")
        self.observe("restart-details")
        self.shot("metadata-reopened-880x520.png")
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                           (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json")):
            self.retain(path, name)
        self.close()
        self.client.finish()
        require(time.monotonic() < self.deadline, "L04 proof exceeded deadline")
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
