#!/usr/bin/env python3
"""Exercise the ordinary HUD editor on a clean isolated Windows profile.

The existing original exercise is opened through Home and the library. No
legacy import or transport action is used. UIA, owned keyboard messages and
the real owned popup are observed within an explicit 180 second deadline.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import time
import traceback

from accessibility_receipt import require, tree
from assist_owner_receipt import geometry
from assist_owner_window import window_owner
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
from r2_personal_assist_window import Proof as PersonalProof
from hud_preferences_receipt import (CAPTURES, DEFAULT, EDITED, FLAGS, METRICS, SAVED, SCHEMA,
    WRITER, button, digest, hud_surface, popup_contract, source_binding, stale)


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started + 180
        self.desktop = self.work / "Local/PianinoStudio/NeonPreview/desktop-settings.v1"
        self.stage = self.desktop.with_name(self.desktop.name + ".writing")
        self.library = self.music / "music.pnlib"
        self.nodes = {}
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit),
            profile_checks=[], **dict.fromkeys(FLAGS, False))
        self.retain(self.library, "library-before.pnlib")

    def environment(self):
        env = super().environment()
        env.update(PIANINO_DESKTOP_PROFILE=str(self.desktop))
        return env

    def launch(self, label):
        try:
            super().launch(label)
        finally:
            if self.evidence["launch_attempts"] and self.evidence["launch_attempts"][-1]["label"] == label:
                self.evidence["launch_attempts"][-1]["desktop_profile"] = str(self.desktop)

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "G06 exceeded its 180 second deadline")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic() + 12 < self.deadline, "G06 UIA call cannot fit its deadline")
        return super().call(label, op, **args)

    def popup(self, visible):
        windows = self.ui.find(self.process, "Pianino.Neon.Hud.M1")
        require(len(windows) == int(visible), "G06 owned popup visibility differs")
        if not visible:
            return None
        hwnd, rect, pid = windows[0], W.RECT(), W.DWORD()
        require(self.ui.get_rect(hwnd, C.byref(rect)) and self.ui.pid(hwnd, C.byref(pid))
                and pid.value == self.process.pid and window_owner(hwnd, 4) == self.hwnd,
                "G06 popup ownership changed")
        return dict(hwnd=int(hwnd), pid=pid.value, owner=int(self.hwnd),
            bounds=[rect.left, rect.top, rect.right-rect.left, rect.bottom-rect.top],
            dpi=int(self.ui.get_dpi(hwnd)))

    def observe(self, step, *, editing=False, visible=False, changed=False, error=False, check=None):
        expected = {710: int(editing), 719: int(error), 970: 0, 973: int(visible), 977: 0}
        self.wait(lambda: all(self.metric(key) == value for key, value in expected.items()), step, 20, expected)
        for attempt in range(SNAPSHOT_ATTEMPTS):
            self.owned()
            response = self.call(f"{step}-snapshot-{attempt}", "snapshot", allow_error=True)
            nodes = tree(response["result"], self.process.pid) if snapshot_reply(response) else None
            if nodes is not None:
                try:
                    if editing:
                        hud_surface(nodes, EDITED if changed else DEFAULT, error)
                    else:
                        require("hud.save" not in nodes, "G06 editor did not close")
                    if check:
                        require(check(nodes), "G06 ordinary route did not settle")
                    geometry(nodes, self.size)
                    break
                except (ValueError, KeyError):
                    pass
            time.sleep(.025)
        else:
            raise ValueError("G06 visible state did not settle: " + step)
        self.nodes = nodes
        row = dict(step=step, process=self.label, pid=self.process.pid, hwnd=int(self.hwnd),
            command=len(self.evidence["commands"]), kind="studio", size=list(self.size), phase=self.phase(),
            values={str(key): self.metric(key) for key in METRICS}, game_open=self.sound(100),
            viewport=[self.metric(980, part) for part in range(4)], popup=self.popup(visible),
            project_sha256=b"".join((self.ui.message(self.hwnd, 0x8165, key) & 0xffffffff).to_bytes(4, "little")
                for key in range(48, 56)).hex(),
            document_metrics={str(key): self.ui.message(self.hwnd, 0x816a, key) for key in (18, 19)})
        require(row["values"]["0"] == row["values"]["43"] == row["game_open"] == 0,
                "G06 preferences started transport or game output")
        popup_contract(row, EDITED if changed else DEFAULT, visible)
        self.evidence["observations"].append(row)
        return nodes

    def invoke(self, label, identity):
        if identity.startswith("library.song."):
            row = self.nodes.get(identity, {})
            require(row.get("control_type") == 50007 and row.get("enabled") is True
                    and row.get("offscreen") is False and 10000 in row.get("patterns", []),
                    "G06 ordinary source row")
        else:
            button(self.nodes, identity)
        self.owned()
        self.call(label, "invoke", id=identity)

    def toggle(self, label, identity):
        require(self.nodes.get(identity, {}).get("control_type") == 50002
                and 10015 in self.nodes[identity].get("patterns", []), "G06 checkbox lacks TogglePattern")
        self.owned()
        self.call(label, "toggle", id=identity)

    def open_song(self, prefix):
        self.observe(prefix+"home", check=lambda nodes: "home.music" in nodes)
        self.invoke(prefix+"open-library", "home.music")
        self.observe(prefix+"library", check=lambda nodes: "library.song.43" in nodes)
        self.invoke(prefix+"open-song", "library.song.43")
        self.wait(lambda: self.metric(286) == 43 and self.metric(690) == 0, "G06 ordinary source opened", 20)
        self.observe(prefix+"studio", changed=bool(prefix), check=lambda nodes: "workspace.controls" in nodes)

    def editor(self, prefix, changed=False):
        self.invoke(prefix+"controls", "workspace.controls")
        self.observe(prefix+"controls-ready", changed=changed, check=lambda nodes: "studio.hud-settings" in nodes)
        self.invoke(prefix+"editor", "studio.hud-settings")
        self.observe(prefix+"editor-ready", editing=True, visible=True, changed=changed)

    def edit(self, prefix, keyboard=False):
        if keyboard:
            self.call(prefix+"focus-width", "focus", id="hud.width-down")
            self.owned()
            self.key(13)
            self.evidence["owned_keys"].append(dict(step=prefix+"width-enter", key=13,
                message="WM_KEYDOWN/WM_KEYUP", keydown_lparam=1, keyup_lparam=1 | (1 << 30) | (1 << 31),
                pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]), physical=False))
        else:
            self.invoke(prefix+"width", "hud.width-down")
        for name, identity in (("height", "hud.height-up"), ("ahead", "hud.ahead-up"),
                ("right", "hud.right"), ("down", "hud.down"), ("zoom", "hud.zoom-in"),
                ("opacity", "hud.opacity-down")):
            self.invoke(prefix+name, identity)
        for name, identity in (("auto", "hud.auto-show"), ("all", "hud.all-keys"), ("motion", "hud.motion")):
            self.toggle(prefix+name, identity)
        self.invoke(prefix+"reset", "hud.reset-position")
        self.observe(prefix+"draft", editing=True, visible=True, changed=True)

    def profile_check(self, step, *, saved=False, blocked=False, retain=False):
        require(self.desktop.exists() is saved and self.stage.exists() is blocked,
                "G06 profile publication timing: " + step)
        row = dict(step=step, command=len(self.evidence["commands"]), exists=saved, stage_exists=blocked)
        if saved:
            raw = self.desktop.read_bytes()
            require(raw == SAVED, "G06 explicit saved values or unrelated audio preferences differ")
            row.update(bytes=len(raw), sha256=digest(raw))
            if retain:
                self.retain(self.desktop, step+".settings")
        if blocked:
            require(self.stage.read_bytes() == WRITER, "G06 save changed another writer")
            row["stage_sha256"] = digest(WRITER)
            self.retain(self.stage, "blocked-writer.bin")
        self.evidence["profile_checks"].append(row)

    def shot(self, name):
        row = self.evidence["observations"][-1]
        require(CAPTURES.get(name) == row["step"] and self.size == (880, 520), "G06 capture state")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output/name).stat().st_size,
            step=row["step"], command=row["command"], process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def run(self):
        self.profile_check("clean")
        self.launch("hud-clean")
        self.open_song("")
        self.editor("cancel-")
        self.shot("hud-clean-880x520.png")
        self.call("keep-cancel-save", "keep", id="hud.save", key="cancel-save")
        self.edit("cancel-")
        self.profile_check("draft")
        self.invoke("cancel-draft", "hud.cancel")
        self.observe("cancelled")
        self.profile_check("cancelled")
        stale(self.call("stale-cancel-save", "retained-invoke", key="cancel-save", allow_error=True))
        self.editor("save-")
        self.edit("save-", keyboard=True)
        self.profile_check("before-save")
        self.stage.parent.mkdir(parents=True, exist_ok=True)
        with self.stage.open("xb") as stream:
            stream.write(WRITER)
        self.invoke("blocked-save", "hud.save")
        self.observe("writer-refused", editing=True, visible=True, changed=True, error=True)
        self.profile_check("writer-refused", blocked=True)
        self.stage.unlink()
        self.invoke("explicit-save", "hud.save")
        self.observe("saved", changed=True)
        self.profile_check("saved", saved=True, retain=True)
        self.close()
        self.launch("hud-restart")
        self.open_song("restart-")
        self.profile_check("restarted", saved=True, retain=True)
        self.editor("restart-", changed=True)
        self.shot("hud-restarted-880x520.png")
        self.invoke("restart-cancel", "hud.cancel")
        self.observe("restart-cancelled", changed=True)
        self.profile_check("restart-cancelled", saved=True, retain=True)
        self.toggle("explicit-show", "studio.hud")
        self.observe("shown", visible=True, changed=True)
        self.toggle("explicit-hide", "studio.hud")
        self.observe("hidden", changed=True)
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json"), (self.library, "library-after.pnlib")):
            self.retain(path, name)
        self.close()
        self.client.finish()
        require(time.monotonic() < self.deadline, "G06 proof exceeded deadline")
        self.evidence["execution_completed"] = True


if __name__ == "__main__":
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
