#!/usr/bin/env python3
"""Exercise the actual extracted R2 Portable through ordinary owned UIA paths.

The supplied exercise is the existing synthetic nine-note fixture. Three owned
T key messages are software input, and --ci uses the established output clock.
No physical keyboard, audio device, game, private library or model is accessed.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import time

from accessibility_receipt import parse_json, require, tree
from assist_owner_receipt import METRICS, geometry, native_tree
from assist_owner_window import Proof as AssistProof, is_enabled, window_owner
from attempt_review_receipt import saved_action_ready
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
from unified_r2_receipt import (ROOT, SCHEMA, SKILL_ORIGIN, MODES, LEARNING, CAPTURES, HIT_TIMES,
    navigation, main_screen, mode_screen, prepared_preview, review_ready, skill_fixture, visible)


class Proof(AssistProof):
    def __init__(self, exe, bank, output, commit):
        super().__init__(exe, bank, output, commit)
        self.evidence["schema"] = SCHEMA
        self.evidence["skill_fixture"] = SKILL_ORIGIN
        self.extra_environment = {"PIANINO_SKILL_NATIVE": "1"}
        self.skill_path = self.output / "skill-input" / "neon-performance3187.json"
        self.skill_path.parent.mkdir()
        self.skill_path.write_bytes(skill_fixture())

    def observe(self, step, *, page=None, check=None, phase=None):
        # R2 creates Training only after explicit preparation. Preserve the
        # real -1 sentinels while requiring idle Training once it exists; the
        # inherited C4 observer incorrectly waited for busy == 0 on empty Home.
        self.wait(lambda: review_ready(self.metric(981), self.review(0), self.review(1), page)
                  and (phase is None or self.phase() == phase), step, 20)
        for attempt in range(SNAPSHOT_ATTEMPTS):
            self.owned()
            response = self.call(f"{step}-snapshot-{attempt}", "snapshot", allow_error=True)
            read = native_tree if self.kind == "panel" else tree
            nodes = read(response["result"], self.process.pid) if snapshot_reply(response) else None
            if nodes is not None and (check is None or check(nodes)):
                geometry(nodes, self.size if self.kind == "studio" else None)
                break
            time.sleep(.025)
        else:
            raise ValueError("R2 visible state did not settle: " + step)
        item = dict(step=step, process=self.label, pid=self.process.pid, hwnd=int(self.hwnd),
            command=len(self.evidence["commands"]), kind=self.kind, size=list(self.size), phase=self.phase(),
            values={str(key): self.metric(key) for key in (*METRICS, 57)},
            review={str(key): self.review(key) for key in range(20)},
            skill={str(key): self.metric(key) for key in (400, 401, 402, 403, 404, 405)})
        require(review_ready(item["values"]["981"], item["review"]["0"], item["review"]["1"], page),
                "R2 Training changed during observation: " + step)
        if self.kind == "panel":
            panel_geometry = self.panel.geometry()
            item.update(panel_hwnd=int(self.panel.hwnd), panel_owner=int(window_owner(self.panel.hwnd, 4)),
                        parent_enabled=bool(is_enabled(self.hwnd)), panel_size=panel_geometry["client"])
        self.evidence["observations"].append(item)
        return nodes

    def shot(self, name):
        require(name in CAPTURES, "Unexpected R2 capture")
        if self.kind == "panel":
            self.evidence["captures"].append(self.panel.capture(self.output / name))
        else:
            self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=self.evidence["observations"][-1]["step"], command=len(self.evidence["commands"]),
            pid=self.process.pid, hwnd=int(self.hwnd), kind=self.kind)

    def checked(self, validator, **kwargs):
        def ready(nodes):
            try:
                validator(nodes, **kwargs)
                return True
            except ValueError:
                return False
        return ready

    def mode(self, mode):
        def ready(nodes):
            try:
                mode_screen(nodes, mode)
                return True
            except ValueError:
                return False
        return ready

    def choices(self, step, mode, ceiling, speed):
        return self.observe(step, phase="Ready",
            check=self.checked(prepared_preview, mode=mode, ceiling=ceiling, speed=speed))

    def select_skill(self):
        self.ui.message(self.hwnd, 7)
        self.invoke("open-profile", "calibration.profile.choose")
        # Reuse the existing real system-dialog helper. It rechecks the owned
        # HWND/PID and reads the filename back before posting its Open button.
        command = r'''
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
. $env:PN_HELPER
$proc = Get-Process -Id ([int]$env:PN_PID)
$owner = [IntPtr]([long]$env:PN_OWNER)
$result = Invoke-PianinoLibraryDialog -Process $proc -Owner $owner -Skill -Paths @($env:PN_INPUT)
$result['pid'] = $proc.Id
$result['hwnd'] = [long]$owner
$result | ConvertTo-Json -Compress
'''
        result = subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-Command", command],
            env=dict(os.environ, PN_HELPER=str(ROOT / "rust/baseline/tools/library_dialog.ps1"),
                     PN_PID=str(self.process.pid), PN_OWNER=str(self.hwnd), PN_INPUT=str(self.skill_path)),
            capture_output=True, timeout=35, check=False)
        target = self.output / "skill-picker.json"
        target.write_bytes(result.stdout)
        (self.output / "skill-picker.stderr.log").write_bytes(result.stderr)
        require(result.returncode == 0, "R2 actual system Skill picker failed")
        row = parse_json(result.stdout)
        require(row.get("system_dialog") is True and row.get("owner_verified") is True
                and row.get("names_verified") is True and row.get("command") == 1,
                "R2 system Skill picker did not select the owned fixture")
        self.retain(target, "skill-picker.json")

    def strike(self, milliseconds):
        # The route explicitly switches Studio -> Virtual Piano. C4 is then
        # physical-position T (scan20); this is the same Mapping::Virtual
        # definition exercised by the production Rust tests, not character IO.
        wanted, end = milliseconds * 441 // 10, time.monotonic() + 10
        while (before := self.metric(0)) < wanted:
            self.owned()
            require(time.monotonic() < end, "R2 short fixture clock stalled")
            time.sleep(.01 if wanted - before > 4400 else .002)
        self.owned()
        down = 1 | (20 << 16)
        up = down | (1 << 30) | (1 << 31)
        self.ui.message(self.hwnd, 0x100, 0x54, down)
        self.ui.message(self.hwnd, 0x101, 0x54, up)
        self.evidence["strikes"].append(dict(pid=self.process.pid, hwnd=int(self.hwnd), key=0x54,
            planned_ms=milliseconds, before_frame=before, after_frame=self.metric(0), physical=False,
            scan=20, keydown_lparam=down, keyup_lparam=up, message="WM_KEYDOWN/WM_KEYUP"))

    def run(self):
        self.launch("r2")
        self.resize(1280, 720)
        self.observe("home", check=self.checked(navigation))
        self.shot("r2-home-1280.png")
        self.retain(self.midi, "original.mid")
        self.retain(self.skill_path, "skill-profile.json")
        self.invoke("open-library", "home.music")
        self.observe("library", check=lambda n: "library.song.43" in n)
        self.invoke("open-song", "library.song.43")
        self.observe("studio", phase="Ready", check=self.checked(main_screen))
        self.shot("r2-studio-1280.png")
        self.resize(880, 520)
        self.observe("studio-small", phase="Ready", check=self.checked(main_screen, compact=True))
        self.shot("r2-studio-880.png")
        self.invoke("open-compact-navigation", "navigation.menu")
        self.observe("studio-small-navigation", phase="Ready", check=self.checked(navigation))
        self.shot("r2-navigation-880.png")
        self.invoke("close-compact-navigation", "navigation.menu")
        self.resize(1280, 720)
        self.invoke("choose-manual", MODES[2])
        self.observe("manual-selected", phase="Ready", check=self.mode(MODES[2]))
        self.shot("r2-manual-1280.png")
        self.invoke("choose-automatic", MODES[0])
        self.observe("automatic-selected", phase="Ready", check=self.mode(MODES[0]))
        self.shot("r2-automatic-1280.png")

        self.invoke("choose-semi", MODES[1])
        self.bind_panel("semi-panel-bind")
        self.choices("assist-choices", 2, 2, 3)
        self.choose("choose-adaptive", 1001, 5)
        self.choose("choose-hard-ceiling", 1002, 3)
        self.choose("choose-full-speed", 1003, 3)
        self.choices("assist-selected", 5, 3, 3)
        self.shot("r2-assist-options.png")
        self.panel_close("assist-prepare", 1006)
        self.observe("semi-selected", phase="Ready", check=self.mode(MODES[1]))
        require(self.metric(0) == 0, "R2 mode preparation started playback")
        self.shot("r2-semi-1280.png")
        self.invoke("open-assist-settings", "studio.skill.setup")
        self.bind_panel("settings-panel-bind")
        self.choices("settings-reopened", 5, 3, 3)
        self.panel_close("cancel-settings", 1007)
        self.observe("settings-cancelled", phase="Ready", check=self.mode(MODES[1]))

        self.invoke("open-learning", "navigation.learning")
        self.observe("learning", phase="Ready", check=self.checked(visible, identities=LEARNING))
        self.shot("r2-learning-1280.png")
        self.invoke("choose-virtual-keyboard", "learning.keyboard")
        self.observe("virtual-keyboard", phase="Ready", check=self.checked(visible, identities=LEARNING))
        self.invoke("open-assessment", "learning.assess")
        self.observe("assessment", phase="Ready", check=lambda n: "calibration.back" in n and self.metric(400) == 1)
        self.shot("r2-assessment-1280.png")
        self.select_skill()
        self.observe("profile-choice", phase="Ready", check=lambda n:
            "calibration.profile.confirm" in n and self.metric(400) == 5 and self.metric(404) == -1)
        self.shot("r2-profile-choice-1280.png")
        self.invoke("confirm-profile", "calibration.profile.confirm")
        self.observe("profile-confirmed", phase="Ready", check=lambda n: self.metric(400) == 0 and self.metric(404) == 20125)
        self.invoke("assessment-to-learning", "navigation.learning")
        self.observe("learning-return", phase="Ready", check=self.checked(visible, identities=LEARNING))
        self.invoke("learning-to-studio", "navigation.studio")
        self.observe("semi-restored", phase="Ready", check=self.mode(MODES[1]))
        self.shot("r2-profile-applied-1280.png")

        self.ui.message(self.hwnd, 7)
        self.invoke("assist-start", "studio.play")
        self.observe("playing", phase="Playing", check=lambda _: self.metric(57) == 20125)
        for milliseconds in HIT_TIMES:
            self.strike(milliseconds)
        self.observe("finished", phase="Finished")
        self.shot("r2-finished-1280.png")
        self.invoke("open-analysis", "studio.skill.review")
        live = self.observe("analysis", check=lambda n: "review.save" in n)
        self.invoke("save-review", "review.save")
        self.wait(lambda: self.review(1) == 0 and len(list((self.practice / "AttemptReviews").glob("*.pnreview"))) == 1,
                  "R2 saved ordinary attempt details", 20)
        self.observe("analysis-saved", check=lambda n: saved_action_ready(n, live))
        self.retain(self.detail_path(), "saved-detail.pnreview")
        self.invoke("open-saved", "review.saved")
        self.observe("saved-list", page=1, check=lambda n: "review.item.0" in n)
        self.invoke("open-detail", "review.open")
        self.observe("saved-detail", page=2, check=lambda n: "review.context" in n)
        self.shot("r2-saved-review-1280.png")
        self.invoke("prepare-exercise", "review.repeat")
        self.observe("exercise-ready", page=4, phase="Ready", check=lambda n: n.get("review.return", {}).get("enabled") is True)
        self.shot("r2-exercise-1280.png")
        self.ui.message(self.hwnd, 7)
        self.invoke("start-exercise", "lesson.command.13")
        self.observe("exercise-finished", page=4, phase="Finished")
        self.invoke("return-exercise", "review.return")
        self.observe("exercise-returned", page=2)
        self.retain(self.detail_path(), "returned-detail.pnreview")
        self.invoke("return-studio", "navigation.studio")
        self.observe("studio-returned", check=self.checked(main_screen))
        self.retain(self.midi, "source-after.mid")
        self.retain(self.skill_path, "skill-profile-after.json")
        self.close()
        self.client.finish()
        self.client = None
        self.evidence["execution_completed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit)
    try:
        proof.run()
    except BaseException as error:
        proof.evidence["failure"] = f"{type(error).__name__}: {error}"
        proof.evidence["failure_state"] = proof.failure_state()
        raise
    finally:
        if proof.client is not None:
            try:
                proof.client.cleanup()
            except Exception as error:
                proof.evidence["cleanup_errors"].append(f"client: {type(error).__name__}: {error}")
        if proof.process is not None and proof.process.poll() is None:
            try:
                proof.process.kill()
                proof.process.wait(timeout=10)
            except Exception as error:
                proof.evidence["cleanup_errors"].append(f"process: {type(error).__name__}: {error}")
        proof.evidence["duration_ms"] = round((time.monotonic() - proof.started) * 1000)
        (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(dict(execution_completed=True, actual_processes=1, captures=len(proof.evidence["captures"]))))


if __name__ == "__main__":
    main()
