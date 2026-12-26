#!/usr/bin/env python3
"""Native L04→L06 return/save/cancel over an isolated original fixture.

Usage: cover_details_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
The one-pixel BMP feeds the established CI file/clipboard paths. Online fields
are edited but never submitted. No external image or musical material is read.
"""
import argparse
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from r2_personal_assist_window import Proof as PersonalProof
from cover_details_receipt import (CAPTURES, COVER, DETAILS, FLAGS, LINK, METRICS, PROCESS, SCHEMA, STATES,
    TITLE, bitmap, cover_choice, digest, fixture_bytes, index_state, owned_surface, source_binding,
    source_state, stale_refusal, surface)


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started+240
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit), fixture_file_picker=True,
            fixture_clipboard=True, **dict.fromkeys(FLAGS, False))
        self.picture = self.work/"cover-fixture.bmp"
        self.picture.write_bytes(bitmap())
        self.retain(self.picture, "cover-fixture.bmp")
        self.initial = (self.music/"music.pnlib").read_bytes()

    def environment(self):
        env = super().environment()
        env.update(PIANINO_COVER_INPUT=str(self.picture), PIANINO_ONLINE_FIXTURE=str(self.picture))
        return env

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline-time.monotonic()
        require(remaining > 0, "L06 exceeded its 240 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic()+12 < self.deadline, "L06 UIA call cannot fit its deadline")
        return super().call(label, op, **args)

    def observe(self, step):
        state = STATES[step]
        if state["view"][0] != "home":
            self.wait(lambda: self.metric(298) == 0, "cover background completion: "+step, 20)
        def ready(nodes):
            try:
                surface(nodes, state)
                return True
            except (ValueError, KeyError): return False
        nodes = super().observe(step, phase="Ready", check=ready)
        owned_surface(nodes, dict(pid=self.process.pid, hwnd=int(self.hwnd)))
        row = self.evidence["observations"][-1]
        row["cover_metrics"] = {str(key): self.metric(key) for key in METRICS}
        source_state(self.evidence["observations"][0], row)
        index = self.music/"music.pnlib"
        index_state(index.read_bytes(), self.initial, "initial")
        self.retain(index, "index-"+step+".pnlib")
        directory = self.music/"pn-covers"
        paths = list(directory.iterdir()) if directory.exists() else []
        expected_name = "43-"+digest(fixture_bytes())+".pncover"
        if state["persisted"]:
            require(len(paths) == 1 and paths[0].name == expected_name and paths[0].is_file() and not paths[0].is_symlink(), "L06 cover inventory differs")
            raw = paths[0].read_bytes(); cover_choice(raw, state["persisted"])
            row["cover_choice"] = dict(exists=True, name=expected_name, sha256=digest(raw))
            self.retain(paths[0], "cover-"+step+".pncover")
        else:
            require(not paths, "L06 preview/cancel unexpectedly published a cover")
            row["cover_choice"] = dict(exists=False)
        return nodes

    def invoke(self, label, identity):
        self.owned(); self.call(label, "invoke", id=identity)

    def shot(self, name):
        row = self.evidence["observations"][-1]
        require(name in CAPTURES and row["step"] == CAPTURES[name] and self.size == (880, 520), "L06 screenshot boundary")
        self.owned(); self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output/name).stat().st_size,
            step=row["step"], command=row["command"], process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def escape(self):
        self.owned(); self.ui.foreground(self.hwnd); self.key(27)
        self.evidence["owned_keys"].append(dict(step="clipboard-cancel", key=27, physical=False,
            pid=self.process.pid, hwnd=int(self.hwnd), process=self.label, command=len(self.evidence["commands"]),
            messages=[[0x100, 27, 1], [0x101, 27, 1 | (1 << 30) | (1 << 31)]]))

    def run(self):
        self.launch(PROCESS[0]); self.observe("home")
        self.invoke("open-library", "home.music")
        self.call("filter", "set-value", id="library.search", text=".mid")
        self.call("select-first", "select", id="library.song.43"); self.observe("selected")
        self.invoke("open-details", "library.action.details"); self.observe("metadata-open")
        self.invoke("edit-title", DETAILS+"title"); self.observe("title-editor")
        self.call("type-title", "set-value", id=DETAILS+"value", text=TITLE); self.observe("title-value")
        self.call("keep-parent-value", "keep", id=DETAILS+"value", key="parent-value")
        self.invoke("apply-title-draft", DETAILS+"title"); self.observe("draft-ready")
        self.call("keep-parent-save", "keep", id=DETAILS+"save", key="parent-save")
        self.invoke("open-cover", DETAILS+"cover"); self.observe("cover-first")
        stale_refusal(self.call("stale-parent-value", "retained-set-value", key="parent-value", text="MUST NOT APPLY", allow_error=True))
        stale_refusal(self.call("stale-parent-save", "retained-invoke", key="parent-save", allow_error=True)); self.observe("parent-refused")
        self.invoke("preview-file", COVER+"file"); self.observe("file-preview"); self.shot("cover-file-preview-880x520.png")
        self.call("keep-cover-apply", "keep", id=COVER+"apply", key="cover-apply")
        self.invoke("replace-candidate", COVER+"hide")
        stale_refusal(self.call("stale-cover-apply", "retained-invoke", key="cover-apply", allow_error=True)); self.observe("candidate-refused")
        self.invoke("preview-file-again", COVER+"file"); self.observe("file-again")
        self.invoke("cancel-file", COVER+"cancel"); self.observe("file-cancelled")
        self.invoke("open-paste-cover", DETAILS+"cover"); self.observe("cover-paste")
        self.invoke("preview-clipboard", COVER+"clipboard"); self.observe("clipboard-preview")
        self.call("focus-clipboard-cancel", "focus", id=COVER+"cancel"); self.escape(); self.observe("clipboard-cancelled")
        self.invoke("open-search-cover", DETAILS+"cover"); self.observe("cover-search")
        self.invoke("open-search", COVER+"search"); self.observe("search-open")
        self.call("type-search", "set-value", id=COVER+"online.field.0", text="Original fixture"); self.observe("search-value")
        self.call("keep-search-value", "keep", id=COVER+"online.field.0", key="search-value")
        self.invoke("cancel-search", COVER+"online.cancel")
        self.invoke("open-link", COVER+"link"); self.observe("link-open")
        stale_refusal(self.call("stale-search-value", "retained-set-value", key="search-value", text="MUST NOT APPLY", allow_error=True)); self.observe("link-refused")
        self.call("type-link", "set-value", id=COVER+"online.field.0", text=LINK); self.observe("link-value")
        self.invoke("cancel-link", COVER+"online.cancel"); self.observe("link-cancelled")
        self.invoke("preview-save-file", COVER+"file"); self.observe("save-preview")
        self.invoke("save-cover", COVER+"apply"); self.observe("cover-saved")
        self.invoke("cancel-metadata", DETAILS+"back"); self.observe("metadata-cancelled")
        self.invoke("open-second-details", "library.action.details"); self.observe("second-metadata")
        self.invoke("open-stored-cover", DETAILS+"cover"); self.observe("stored-cover")
        self.invoke("preview-hide", COVER+"hide"); self.observe("hide-preview"); self.shot("cover-hide-preview-880x520.png")
        self.invoke("save-hidden-cover", COVER+"apply"); self.observe("hidden-saved")
        self.invoke("leave-hidden-details", DETAILS+"back"); self.observe("hidden-return")
        self.close()
        self.launch(PROCESS[1]); self.observe("restart-home")
        self.invoke("restart-library", "home.music")
        self.call("restart-filter", "set-value", id="library.search", text=".mid")
        self.call("restart-select", "select", id="library.song.43"); self.observe("restart-selected")
        self.invoke("restart-details", "library.action.details"); self.observe("restart-metadata")
        self.invoke("restart-cover", DETAILS+"cover"); self.observe("restart-cover")
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                           (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json")):
            self.retain(path, name)
        self.close(); self.client.finish()
        require(time.monotonic() < self.deadline, "L06 proof exceeded deadline")
        self.evidence["execution_completed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output"): parser.add_argument(name, type=Path)
    parser.add_argument("commit"); parser.add_argument("inputs", type=Path)
    args = parser.parse_args(); proof = Proof(args.exe, args.bank, args.output, args.commit, args.inputs)
    try: proof.run()
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error), waiting_for=proof.waiting_for,
            traceback=traceback.format_exc(), child_exit=proof.process.poll() if proof.process is not None else None)
        raise
    finally: proof.cleanup()

if __name__ == "__main__": main()
