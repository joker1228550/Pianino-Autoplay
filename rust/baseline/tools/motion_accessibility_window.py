#!/usr/bin/env python3
"""Exercise U03 motion Save/Cancel/restart in ordinary owned Windows processes.

Only the original nine-note local exercise and an isolated profile are used.
Windows animation is observed through a read-only getter. The explicit refresh
probe is an owned WM_SETTINGCHANGE, not a Windows preference change/broadcast.
"""
import argparse
import ctypes as C
from pathlib import Path
import time
import traceback

from accessibility_receipt import require, tree
from assist_owner_receipt import geometry
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
from r2_personal_assist_window import Proof as PersonalProof
from motion_accessibility_receipt import (CAPTURES, FLAGS, METRICS, PROFILE,
    REDUCED_BYTES, SCHEMA, SYSTEM_BYTES, digest, motion_editor, slider, source_binding)


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started + 180
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit),
            profile_checks=[], system_refresh_requests=[], cursor_samples=[], read_only_system_getter=True,
            **dict.fromkeys(FLAGS, False))
        self.spi = C.WinDLL("user32", use_last_error=True).SystemParametersInfoW
        self.spi.argtypes = (C.c_uint, C.c_uint, C.c_void_p, C.c_uint)
        self.spi.restype = C.c_int
        self.nodes = {}

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "motion proof exceeded its 180 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic() + 12 < self.deadline, "motion UIA call cannot fit deadline")
        return super().call(label, op, **args)

    def os_animation(self):
        value = C.c_int(0)
        succeeded = self.spi(0x1042, 0, C.byref(value), 0) != 0
        return dict(succeeded=succeeded, value=int(value.value != 0) if succeeded else -1)

    def launch(self, label):
        super().launch(label)
        self.owned()
        self.ui.message(self.hwnd, 26, 0, 0)
        self.evidence["system_refresh_requests"].append(dict(process=label,
            pid=self.process.pid, hwnd=int(self.hwnd), message=26, wparam=0, lparam=0,
            command=len(self.evidence["commands"]),
            kind="owned read-only refresh probe; not an OS broadcast"))

    def observe(self, step, **kwargs):
        self.nodes = super().observe(step, **kwargs)
        before_ns = time.monotonic_ns()
        before = self.os_animation()
        values = {str(key): self.ui.message(self.hwnd, 0x8168, key) for key in METRICS}
        after = self.os_animation()
        self.evidence["observations"][-1].update(motion_metrics=values,
            hud_still=self.metric(716), system_animation=dict(before=before, after=after,
                before_ns=before_ns, after_ns=time.monotonic_ns()))
        return self.nodes

    def invoke(self, label, identity):
        # Navigation is deliberately wide/labelled here. Every destination is
        # required in the last actual snapshot; no hidden drawer target is used.
        node = self.nodes.get(identity, {})
        require(node.get("enabled") is True and node.get("offscreen") is False,
                "motion action is not currently visible: " + identity)
        self.owned()
        self.call(label, "invoke", id=identity)

    def editor(self, step, selected):
        def ready(nodes):
            try:
                motion_editor(nodes, selected)
                return True
            except ValueError:
                return False
        return self.observe(step, check=ready)

    def hub(self, step, phase="Ready"):
        return self.observe(step, phase=phase, check=lambda nodes:
            nodes.get("settings.appearance", {}).get("enabled") is True)

    def studio(self, step, *, phase="Ready", cue=None):
        def ready(nodes):
            try:
                require(nodes.get("studio.mode.automatic", {}).get("selected") is True,
                        "motion source is not ordinary Automatic")
                slider(nodes, exact=cue)
                return True
            except ValueError:
                return False
        return self.observe(step, check=ready, phase=phase)

    def profile_bytes(self, step, expected, retain=None):
        path = self.output / PROFILE
        exists = path.exists()
        staged = path.with_name(path.name + ".writing").exists()
        row = dict(step=step, command=len(self.evidence["commands"]), process=self.label,
            pid=self.process.pid, exists=exists, stage_exists=staged)
        require(exists == (expected is not None) and not staged, "motion profile boundary: " + step)
        if exists:
            raw = path.read_bytes()
            require(raw == expected, "motion profile bytes: " + step)
            row.update(bytes=len(raw), sha256=digest(raw))
        self.evidence["profile_checks"].append(row)
        if retain:
            self.retain(path, retain)

    def cursor_sample(self, step, after):
        # Keep three samples independent of read-only diagnostics that also
        # dispatch ordinary messages. In this sequence only the Player getter
        # 0x8152 (CaptureKind::Transient), external PID/title reads and raw UIA
        # snapshots are used. No appearance/project/game GET, capture or action.
        for attempt in range(SNAPSHOT_ATTEMPTS):
            self.owned()
            reply = self.call(f"{step}-snapshot-{attempt}", "snapshot", allow_error=True)
            if snapshot_reply(reply):
                nodes = tree(reply["result"], self.process.pid)
                position = slider(nodes)
                frame, phase = self.metric(0), self.phase()
                if position > after and frame > 55125 and phase == "Playing":
                    geometry(nodes, self.size)
                    self.evidence["cursor_samples"].append(dict(step=step, process=self.label,
                        pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]),
                        size=list(self.size), phase=phase, frame=frame))
                    return position
            time.sleep(.025)
        raise ValueError("motion UIA cursor did not advance without diagnostic refresh: " + step)

    def shot(self, name):
        step, size = CAPTURES[name]
        require(self.size == size and self.evidence["observations"][-1]["step"] == step,
                "motion screenshot state/size")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=step, command=len(self.evidence["commands"]), process=self.label,
            pid=self.process.pid, hwnd=int(self.hwnd), dpi=int(self.ui.get_dpi(self.hwnd)))

    def run(self):
        self.launch("motion")
        self.load_library()
        self.profile_bytes("motion-studio", None)
        self.resize(1366, 768)
        self.studio("source-wide", cue=0)
        self.invoke("open-initial-settings", "navigation.settings")
        self.hub("initial-settings")
        self.invoke("open-initial-appearance", "settings.appearance")
        self.editor("initial-editor", 0)
        self.invoke("choose-reduced", "appearance.motion.reduced")
        self.editor("reduced-draft", 1)
        self.resize()
        self.editor("reduced-draft-small", 1)
        self.profile_bytes("reduced-draft-small", None)
        self.shot("motion-draft-880x520.png")
        self.resize(1366, 768)
        self.editor("reduced-draft-wide", 1)
        self.invoke("cancel-reduced", "appearance.cancel")
        self.hub("reduced-cancelled-settings")
        self.invoke("return-after-cancel", "navigation.studio")
        self.studio("reduced-cancelled-studio", cue=0)
        self.profile_bytes("reduced-cancelled-studio", None)
        self.invoke("open-save-settings", "navigation.settings")
        self.hub("save-settings")
        self.invoke("open-save-appearance", "settings.appearance")
        self.editor("save-original", 0)
        self.invoke("save-reduced-choice", "appearance.motion.reduced")
        self.editor("save-reduced-draft", 1)
        self.invoke("save-reduced", "appearance.save")
        self.hub("reduced-saved")
        self.profile_bytes("reduced-saved", REDUCED_BYTES, "reduced-saved.bin")
        self.invoke("return-reduced", "navigation.studio")
        self.studio("reduced-studio", cue=0)
        self.close()

        self.launch("motion-restart")
        self.load_library()
        self.resize(1366, 768)
        self.studio("restart-wide", cue=0)
        self.profile_bytes("restart-wide", REDUCED_BYTES, "reduced-restarted.bin")
        self.call("cue-reduced", "range", id="studio.seek", number=1.25)
        self.studio("cued", cue=1.25)
        self.invoke("open-system-settings", "navigation.settings")
        self.hub("system-settings")
        self.invoke("open-system-appearance", "settings.appearance")
        self.editor("system-original", 1)
        self.invoke("choose-system", "appearance.motion.system")
        self.editor("system-draft", 0)
        self.profile_bytes("system-draft", REDUCED_BYTES)
        self.invoke("cancel-system", "appearance.cancel")
        self.hub("system-cancelled-settings")
        self.invoke("return-after-system-cancel", "navigation.studio")
        self.studio("system-cancelled-studio", cue=1.25)
        self.profile_bytes("system-cancelled-studio", REDUCED_BYTES)
        self.ui.foreground(self.hwnd)
        self.invoke("play-reduced", "studio.play")
        self.wait(lambda: self.metric(0) > 55125, "motion real player past retained cue")
        self.studio("playing-first", phase="Playing")
        self.shot("motion-playing-first-1366x768.png")
        first_position = self.cursor_sample("cursor-first", 1.25)
        second_position = self.cursor_sample("cursor-second", first_position + .1)
        self.cursor_sample("cursor-third", second_position + .1)
        self.studio("playing-second", phase="Playing")
        self.shot("motion-playing-second-1366x768.png")
        self.invoke("stop-reduced", "studio.stop")
        self.studio("stopped", phase="Stopped")
        self.profile_bytes("stopped", REDUCED_BYTES, "reduced-after-playback.bin")
        self.invoke("open-canonical-settings", "navigation.settings")
        self.hub("canonical-settings", phase="Stopped")
        self.invoke("open-canonical-appearance", "settings.appearance")
        self.editor("canonical-original", 1)
        self.invoke("canonical-system-choice", "appearance.motion.system")
        self.editor("canonical-draft", 0)
        self.invoke("canonical-save", "appearance.save")
        self.hub("canonical-saved", phase="Stopped")
        self.profile_bytes("canonical-saved", SYSTEM_BYTES, "system-saved.bin")
        self.close()

        self.launch("motion-canonical")
        self.load_library()
        self.resize(1366, 768)
        self.studio("canonical-wide", cue=0)
        self.profile_bytes("canonical-wide", SYSTEM_BYTES, "system-restarted.bin")
        self.retain(self.midi, "source-after.mid")
        self.retain(self.variant, "variant-after.mid")
        self.retain(self.profile, "skill-after.json")
        self.close()
        self.client.finish()
        require(time.monotonic() < self.deadline, "motion proof exceeded deadline")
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
