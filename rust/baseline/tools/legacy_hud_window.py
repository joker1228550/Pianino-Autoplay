#!/usr/bin/env python3
"""Bounded owned-window HUD import and session proof against the original CLR."""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import zlib

from accessibility_window import Client
from accessibility_receipt import require
from audio_profiles_window import Proof as AudioProof
from browser_window import MAIN_CLASS
from browser_receipt import png_bytes
from legacy_hud_fixture import FILES as CLR_FILES, verify_vectors
from legacy_hud_receipt import (SCHEMA, SUBDIR, METRICS, INITIAL, FINAL, ORACLE,
    guidance_midi, sources, verify, negative_controls)


class Proof(AudioProof):
    schema = SCHEMA
    output_subdir = SUBDIR
    source_names = staticmethod(sources)

    def __init__(self, *args):
        super().__init__(*args)
        # Keep the original prepared bundle identity. The actual opened score
        # is a separately retained two-pitch Assist fixture, never relabelled
        # as the prepared neon-etude.mid input.
        self.evidence["prepared_midi_sha256"] = self.evidence["midi_sha256"]
        self.midi = self.output / "guidance.mid"
        self.retain_bytes(self.midi.name, guidance_midi())
        self.evidence["midi_sha256"] = sha256(self.midi.read_bytes()).hexdigest()
        self.evidence["hud_captures"] = []

    def oracle(self, fixture, tests):
        verify_vectors(fixture)
        require(set(p.name for p in fixture.iterdir()) == set(CLR_FILES) | {"fixture.json"},
                "HUD CLR fixture inventory")
        for path in sorted(fixture.iterdir()):
            require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 512 * 1024,
                    "HUD CLR file bound")
            self.retain_bytes("clr-" + path.name, path.read_bytes())
        env = {key: value for key, value in os.environ.items() if not key.startswith("PIANINO_")}
        env["PIANINO_LEGACY_HUD_FIXTURE"] = str(fixture)
        argv = [str(tests), ORACLE, "--ignored", "--exact", "--nocapture", "--test-threads=1"]
        # GUI-subsystem Windows test PEs must be waited on directly; a bare
        # PowerShell invocation is not evidence of test completion.
        run = subprocess.run(argv, env=env, capture_output=True, timeout=25)
        stdout = self.retain_bytes("oracle.stdout.log", run.stdout)
        stderr = self.retain_bytes("oracle.stderr.log", run.stderr)
        self.evidence["oracle"] = dict(name=ORACLE, exit_code=run.returncode,
            test_executable_sha256=sha256(tests.read_bytes()).hexdigest(),
            stdout=stdout, stderr=stderr, capture="synchronous-subprocess-wait")
        text = run.stdout.decode("utf-8")
        require(run.returncode == 0 and not run.stderr
            and "LEGACY_HUD_ORACLE settings=6 bounds=54 ranges=6 settings_refused=2 original_pitch_refused=2" in text
            and len(re.findall(r"(?m)^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; \d+ filtered out;", text)) == 1,
            "production Rust does not agree with direct original CLR vectors")

    def launch(self, work, label):
        self.profile, self.label = work / "desktop-settings.v1", label
        env = {key: value for key, value in os.environ.items() if not key.startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work / "LocalAppData"), PIANINO_DESKTOP_PROFILE=str(self.profile),
            PIANINO_LIBRARY_DIR=str(work / "Music"), PIANINO_OFFLINE_METADATA="1",
            PIANINO_DIRECT_CLIENT_FRAME=str(work / "direct.bgra"),
            PIANINO_CLIENT_FRAME=str(work / "submitted.bgra"),
            PIANINO_HUD_FRAME=str(work / "hud.bgra"), PIANINO_LEGACY_HUD_INPUT=str(self.source))
        argv = [str(self.exe), "--ci", "--extended-keys", "--part", "easy", "--fixed",
                str(self.bank), str(self.midi)]
        self.process = subprocess.Popen(argv, cwd=self.exe.parent, env=env,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "HUD owner creation", 20)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous HUD owner")
        self.hwnd = windows[0]
        self.wait(lambda: self.metric(695) == 3 and self.metric(697) == 1
                  and not self.metric(690) and self.metric(981) == 1, "actual Assist fixture", 20)
        self.resize()
        self.work = work
        self.evidence["processes"].append(dict(label=label, pid=self.process.pid, hwnd=int(self.hwnd),
            ci=True, mode="--part easy --fixed", midi_sha256=self.evidence["midi_sha256"]))
        if self.client is None:
            self.client = Client(self.output, self.evidence)
        self.call(label + "_bind", "bind", pid=self.process.pid, hwnd=int(self.hwnd))

    def popup(self, visible):
        windows = self.ui.find(self.process, "Pianino.Neon.Hud.M1")
        require(len(windows) == int(visible), "owned HUD visibility differs")
        if not visible:
            return None
        rect, pid = W.RECT(), W.DWORD()
        require(self.ui.get_rect(windows[0], C.byref(rect))
            and self.ui.pid(windows[0], C.byref(pid)) and pid.value == self.process.pid,
            "HUD popup ownership differs")
        return dict(hwnd=int(windows[0]), pid=pid.value,
            bounds=[rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top])

    def observe_hud(self, step, *, editing=False, legacy=False, review=False, error=False,
                    visible=False, phase=0):
        expected = {710: int(editing), 970: int(legacy), 977: int(review), 719: int(error),
                    973: int(visible), 979: phase, 981: 1}
        self.wait(lambda: all(self.metric(key) == value for key, value in expected.items()),
                  step, expected=expected)
        nodes = self.snapshot(step, lambda n: ("hud.save" in n) is editing
            and ("hud.width-up" in n) is (editing and legacy))
        require(self.metric(43) == 0, "HUD import started an audio audition")
        if phase == 0:
            require(self.metric(0) == 0, "HUD preference action started playback")
        endpoint = b"".join(self.metric(723, part).to_bytes(4, "little") for part in range(8))
        self.evidence["observations"].append(dict(step=step, process=self.label,
            command=len(self.evidence["commands"]), values={str(k): self.metric(k) for k in METRICS},
            parameters=[self.metric(978, i) for i in range(7)],
            viewport=[self.metric(980, i) for i in range(4)], popup=self.popup(visible),
            endpoint_sha256=endpoint.hex(), midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            source=self.retain_bytes(step + ".source", self.source.read_bytes()) if self.source.exists() else None,
            profile=self.retain_bytes(step + ".settings", self.profile.read_bytes())))
        return nodes

    def capture_hud(self, step):
        self.owned()
        popup = self.popup(True)
        path = self.work / "hud.bgra"
        path.unlink(missing_ok=True)
        require(self.ui.message(self.hwnd, 0x8151) == 1, "HUD submitted raster unavailable")
        raw = path.read_bytes()
        width, height = popup["bounds"][2:]
        require(0 < width <= 880 and 0 < height <= 520 and len(raw) == width * height * 4,
                "HUD submitted raster dimensions")
        rgb = bytearray(width * height * 3)
        rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
        data = png_bytes(width, height, rgb)
        frame = self.retain_bytes(step + "-hud.png", data)
        compressed = self.retain_bytes(step + "-hud.bgra.zlib", zlib.compress(raw, 9))
        self.evidence["hud_captures"].append(dict(step=step, process=self.label,
            command=len(self.evidence["commands"]), owner=int(self.hwnd), **popup,
            frame=frame, pixels=compressed, raw_sha256=sha256(raw).hexdigest(),
            opacity=self.metric(715), capture="owned submitted premultiplied DIB before global opacity"))

    def editor(self, prefix, *, load=True):
        self.invoke(prefix + "_controls", "studio.controls")
        self.snapshot(prefix + "_controls_ready", lambda n: "studio.hud-settings" in n)
        self.invoke(prefix + "_editor", "studio.hud-settings")
        self.snapshot(prefix + "_editor_ready", lambda n: "hud.legacy-import" in n)
        if load:
            self.invoke(prefix + "_import", "hud.legacy-import")

    def run(self, work, fixture, tests):
        self.oracle(fixture, tests)
        original = (fixture / "hud-import.json").read_bytes()
        self.source = work / "manual-overlay31710.json"
        self.source.write_bytes(original)
        (work / "desktop-settings.v1").write_bytes(INITIAL)
        self.launch(work, "initial")
        self.observe_hud("initial")
        self.editor("cancel", load=False)
        self.call("keep_save", "keep", id="hud.save", key="before-import")
        self.invoke("cancel_import", "hud.legacy-import")
        self.observe_hud("preview", editing=True, legacy=True, review=True, visible=True)
        self.capture_step("preview")
        self.capture_hud("preview")
        stale = self.call("stale_save", "retained-invoke", key="before-import", allow_error=True)
        require(stale.get("ok") is False
            and stale.get("error") == "System.Windows.Automation.ElementNotAvailableException",
            "retired HUD Save provider remained actionable")
        self.toggle("wide_keys", "hud.all-keys")
        self.observe_hud("wide", editing=True, legacy=True, review=True, visible=True)
        self.capture_hud("wide")
        self.toggle("narrow_keys", "hud.all-keys")
        self.invoke("width_increase", "hud.width-up")
        self.invoke("height_decrease", "hud.height-down")
        self.invoke("ahead_increase", "hud.ahead-up")
        self.toggle("auto_disable", "hud.auto-show")
        self.observe_hud("adjusted", editing=True, legacy=True, review=True, visible=True)
        self.capture_step("adjusted")
        self.invoke("cancel_draft", "hud.cancel")
        self.observe_hud("cancelled")
        require(self.profile.read_bytes() == INITIAL, "HUD Cancel wrote preferences")

        self.editor("stale")
        self.observe_hud("stale_draft", editing=True, legacy=True, review=True, visible=True)
        changed = original.replace(b'"LookAheadMs":5250', b'"LookAheadMs":6000')
        require(changed != original, "HUD source mutation unchanged")
        self.source.write_bytes(changed)
        self.invoke("stale_apply", "hud.save")
        self.observe_hud("stale_refused", editing=True, legacy=True, review=True, error=True, visible=True)
        self.capture_step("stale_refused")
        self.invoke("stale_cancel", "hud.cancel")
        self.source.write_bytes(original)

        self.editor("save")
        self.observe_hud("reloaded", editing=True, legacy=True, review=True, visible=True)
        stage = self.profile.with_name("desktop-settings.v1.writing")
        stage.write_bytes(b"legacy HUD fixture writer")
        self.invoke("blocked_apply", "hud.save")
        self.observe_hud("writer_refused", editing=True, legacy=True, review=True, error=True, visible=True)
        self.capture_step("writer_refused")
        require(stage.read_bytes() == b"legacy HUD fixture writer", "HUD save altered another writer")
        self.retain_bytes("blocked-writer.bin", stage.read_bytes())
        stage.unlink()
        self.invoke("save_apply", "hud.save")
        self.observe_hud("saved", legacy=True)
        require(self.profile.read_bytes() == FINAL and self.source.read_bytes() == original,
                "HUD save changed unrelated preferences or its source")
        self.close()
        self.source.unlink()

        self.launch(work, "restart")
        self.observe_hud("restart", legacy=True)
        self.capture_step("restart")
        self.editor("restored", load=False)
        self.observe_hud("restored_edit", editing=True, legacy=True, visible=True)
        self.invoke("restored_cancel", "hud.cancel")
        self.observe_hud("restart_ready", legacy=True)
        self.invoke("session_play", "studio.play")
        self.observe_hud("auto_playing", legacy=True, visible=True, phase=2)
        self.invoke("session_pause", "studio.pause")
        self.observe_hud("auto_paused", legacy=True, visible=True, phase=3)
        self.toggle("session_hide", "studio.hud")
        self.observe_hud("session_hidden", legacy=True, phase=3)
        self.invoke("session_resume", "studio.pause")
        self.observe_hud("resume_hidden", legacy=True, phase=2)
        self.invoke("session_stop", "studio.stop")
        self.observe_hud("stopped", legacy=True, phase=4)
        self.invoke("next_play", "studio.play")
        self.observe_hud("next_session", legacy=True, visible=True, phase=2)
        self.capture_hud("next_session")
        self.invoke("next_stop", "studio.stop")
        self.observe_hud("next_stopped", legacy=True, phase=4)

        self.editor("missing")
        self.observe_hud("missing_source", editing=True, legacy=True, visible=True, error=True, phase=4)
        self.capture_step("missing_source")
        self.invoke("missing_apply", "hud.save")
        self.observe_hud("missing_save_refused", editing=True, legacy=True, visible=True, error=True, phase=4)
        invalid = original.replace(b'"Version":2', b'"Version":3')
        require(invalid != original, "HUD invalid source mutation unchanged")
        self.source.write_bytes(invalid)
        self.invoke("invalid_import", "hud.legacy-import")
        self.observe_hud("invalid_source", editing=True, legacy=True, visible=True, error=True, phase=4)
        self.invoke("invalid_cancel", "hud.cancel")
        self.observe_hud("complete", legacy=True, phase=4)
        require(self.profile.read_bytes() == FINAL, "failed import rewrote the persisted HUD")
        self.close()
        self.client.finish()
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "midi", "output", "commit", "fixture", "tests"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
    with tempfile.TemporaryDirectory(prefix="pianino-legacy-hud-") as work:
        try:
            proof.run(Path(work), Path(args.fixture).resolve(strict=True), Path(args.tests).resolve(strict=True))
        except BaseException as error:
            proof.evidence["failure"] = dict(error=f"{type(error).__name__}: {error}", **proof.failure_state())
            raise
        finally:
            if proof.process is not None and proof.process.poll() is None:
                try:
                    proof.close()
                except BaseException as error:
                    proof.evidence["cleanup_errors"].append(str(error))
                    proof.process.kill(); proof.process.wait(timeout=10)
            if proof.client is not None and not proof.client.log.closed:
                proof.client.cleanup()
            (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    checked = verify(proof.output, proof.exe, args.commit, Path(args.tests))
    rejected = negative_controls(proof.output, proof.exe, args.commit, Path(args.tests))
    (proof.output / "readback.json").write_text(json.dumps(dict(checked=checked, negative_controls=rejected), indent=2) + "\n", encoding="utf-8")
    print(json.dumps(dict(checked=checked, negative_controls=rejected), ensure_ascii=False))


if __name__ == "__main__":
    main()
