#!/usr/bin/env python3
"""Owned native window proof of the global decoration preference."""
import argparse
from hashlib import sha256
import json
import shutil
from pathlib import Path
import tempfile
import time

from accessibility_receipt import require
from text_scale_window import Proof as TextProof, CI

class Proof(TextProof):
    def open_motion(self, prefix):
        self.call(prefix+"_controls", "invoke", id="home.controls")
        self.snapshot(prefix+"_controls", lambda n: "controls.find" in n)
        self.call(prefix+"_find", "invoke", id="controls.find")
        self.snapshot(prefix+"_find", lambda n: n.get("controls.find",{}).get("value") == "")
        self.call(prefix+"_query", "set-value", id="controls.find", text="меньше движения")
        self.snapshot(prefix+"_query", lambda n: "controls.open-appearance" in n)
        self.call(prefix+"_open", "invoke", id="controls.open-appearance")
        return self.snapshot(prefix+"_open", lambda n: "appearance.motion" in n)

    def check(self, step, expected):
        self.wait(lambda: self.appearance(37) == expected, step)
        reduced = self.appearance(37)
        effective = self.appearance(38)
        windows = self.appearance(39)
        contrast = self.appearance(3)
        require(effective == int(not reduced and windows and not contrast), step+" effective motion")
        require(self.metric(0) == self.metric(43) == 0, step+" playback changed")
        require(self.metric(716) == self.hud_still, step+" HUD setting changed")
        self.evidence["observations"].append(dict(step=step,reduced=reduced,effective=effective,
            windows=windows,contrast=contrast,hud_still=self.metric(716)))

    def run(self, work):
        self.launch(work,"initial")
        self.evidence["schema"]="pianino.global-motion.native.v1"
        self.hud_still=self.metric(716)
        require(self.hud_still in (0,1), "HUD diagnostic not available")
        motion=self.settings.with_name("motion-settings.v1")
        require(not motion.exists(), "opening clean profile writes motion preference")
        self.check("default",0)
        self.open_motion("first")
        self.call("draft125", "select", id="appearance.scale.125")
        self.wait(lambda:self.appearance(34)==125,"scale draft")
        self.capture("motion_off.png")
        self.call("enable_motion_reduction","invoke",id="appearance.motion")
        self.check("reduced",1)
        require(motion.read_bytes()==b"PNMOTN1\x00\x01", "setting not durably stored")
        require(not self.settings.exists(), "motion changed text-scale file")
        require(self.appearance(34)==125 and self.appearance(31)==100 and self.appearance(36)==1,
            "motion changed text-scale draft/applied state")
        self.capture("motion_on.png")
        self.call("cancel_text_draft","invoke",id="appearance.cancel")
        self.snapshot("cancelled",lambda n:"controls.cancel" in n)
        self.call("return_home","invoke",id="controls.cancel")
        self.snapshot("home_again",lambda n:"home.controls" in n)
        self.check("cancel_only_text",1)
        require(motion.read_bytes()==b"PNMOTN1\x00\x01" and not self.settings.exists(), "cancel lost preference")
        self.close()

        self.launch(work,"restart")
        self.check("restarted",1)
        self.close()
        # Copy the entire inactive profile as a backup, then move the active
        # profile directory to a different owner's root (no app writes).
        backup=work/"BackupProfile"
        moved=work/"MovedProfile"
        backup.mkdir(); moved.mkdir()
        shutil.copytree(work/"LocalAppData",backup/"LocalAppData")
        backup_motion=backup/"LocalAppData/PianinoStudio/NeonPreview/motion-settings.v1"
        require(backup_motion.read_bytes()==b"PNMOTN1\x00\x01","backup lost preference")
        shutil.move(str(work/"LocalAppData"),str(moved/"LocalAppData"))
        require(not (work/"LocalAppData").exists(),"old profile still present")
        self.launch(moved,"relocated_profile")
        self.check("relocated_profile",1)
        motion=self.settings.with_name("motion-settings.v1")
        require(motion.read_bytes()==backup_motion.read_bytes(),"relocated setting differs from backup")
        self.open_motion("second")
        self.call("disable_motion_reduction","invoke",id="appearance.motion")
        self.check("unreduced",0)
        require(motion.read_bytes()==b"PNMOTN1\x00\x00","disabled preference did not persist")
        self.call("close_appearance","invoke",id="appearance.cancel")
        self.snapshot("closed_appearance",lambda n:"controls.cancel" in n)
        self.call("close_controls","invoke",id="controls.cancel")
        self.snapshot("home_after_disable",lambda n:"home.controls" in n)
        self.owned()
        require(self.ui.message(self.hwnd,CI,1,1)==1,"owned contrast fixture failed")
        self.check("forced_contrast",0)
        require(self.appearance(3)==1 and self.appearance(38)==0,"contrast did not prohibit motion")
        require(self.ui.message(self.hwnd,CI,1,0)==1,"restore actual palette failed")
        self.check("actual_restored",0)
        self.close()
        self.launch(moved,"restart_unreduced")
        self.check("restart_unreduced",0)
        self.close()
        require(not self.settings.exists(),"independent motion created legacy appearance file")
        require(motion.read_bytes()==b"PNMOTN1\x00\x00","restart changed stored preference")
        require(backup_motion.read_bytes()==b"PNMOTN1\x00\x01","editing moved profile changed backup")
        self.client.finish(); self.client=None
        self.evidence["fixture_after_sha256"]=sha256(self.midi.read_bytes()).hexdigest()
        self.evidence["passed"]=True

def main():
    p=argparse.ArgumentParser(description=__doc__)
    for n in ("exe","bank","output","commit"): p.add_argument(n)
    a=p.parse_args()
    proof=Proof(a.exe,a.bank,a.output,a.commit,standalone=True)
    with tempfile.TemporaryDirectory(prefix="pianino-global-motion-") as d:
        try: proof.run(Path(d))
        except BaseException as e:
            proof.evidence["failure"]=f"{type(e).__name__}: {e}"
            proof.evidence["failure_state"]=proof.failure_state()
            raise
        finally:
            if proof.client is not None: proof.client.cleanup()
            if proof.process is not None and proof.process.poll() is None:
                proof.process.kill(); proof.process.wait(timeout=10)
            proof.evidence["duration_ms"]=round((time.monotonic()-proof.started)*1000)
            (proof.output/"global-motion-check.json").write_text(json.dumps(proof.evidence,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(dict(passed=True, observations=proof.evidence["observations"]),ensure_ascii=False))

if __name__=="__main__": main()
