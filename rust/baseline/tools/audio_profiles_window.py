#!/usr/bin/env python3
"""Bounded real UIA buffer-profile choice/save/restart proof, without audio."""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import tempfile
import time

from accessibility_window import Client
from accessibility_receipt import parse_json, require, tree
from browser_window import Win32
from desktop_settings_window import Proof as NativeProof
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
from audio_profiles_receipt import (ROOT, SCHEMA, SUBDIR, METRICS,
                                    encoded, sources, verify, negative_controls)


class Proof(NativeProof):
    schema = SCHEMA
    output_subdir = SUBDIR
    source_names = staticmethod(sources)

    def __init__(self, exe, bank, midi, output, commit):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        parent = Path(output).resolve(strict=True)
        self.output = parent / self.output_subdir
        self.output.mkdir()
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.waiting_for, self.expected = "initialization", {}
        self.started = time.monotonic()
        self.evidence = dict(schema=self.schema, commit=commit, passed=False,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            physical_input=False, physical_sound=False, physical_game=False,
            acoustic_latency_measured=False, release_accepted=False,
            fixture_device_only=True, clean_exits=0, processes=[], process_exits=[],
            commands=[], observations=[], captures=[], files=[], source_files=[], cleanup_errors=[])
        inputs = (parent.parent / "inputs.json").read_bytes()
        prepared = parse_json(inputs)
        require(prepared.get("schema") == "pianino.draft-transfer.focused-inputs.v1",
                "audio profile focused input schema")
        for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256"):
            require(prepared.get(key) == self.evidence[key], "audio profile prepared input differs: " + key)
        self.retain_bytes("focused-inputs.json", inputs)
        names = self.source_names()
        stream = subprocess.check_output(["git", "cat-file", "--batch"], cwd=ROOT,
            input="".join(f"{commit}:{name}\n" for name in names).encode())
        cursor = 0
        for name in names:
            end = stream.index(b"\n", cursor); header = stream[cursor:end].split()
            require(len(header) == 3 and header[1] == b"blob", "audio profile source not committed: " + name)
            size = int(header[2]); cursor = end + 1
            raw = stream[cursor:cursor + size]; cursor += size + 1
            require(raw == (ROOT / name).read_bytes(), "audio profile uncommitted source: " + name)
            self.evidence["source_files"].append(dict(file=name, bytes=size, sha256=sha256(raw).hexdigest()))
        require(cursor == len(stream), "audio profile source stream bound")

    def retain_bytes(self, name, raw):
        path = self.output / name
        require(not path.exists(), "duplicate retained audio profile file")
        path.write_bytes(raw)
        row = dict(file=name, bytes=len(raw), sha256=sha256(raw).hexdigest())
        self.evidence["files"].append(row)
        return row

    def owned(self):
        pid = W.DWORD()
        require(self.process is not None and self.process.poll() is None
                and self.hwnd and self.ui.is_window(self.hwnd)
                and self.ui.pid(self.hwnd, C.byref(pid)) and pid.value == self.process.pid,
                "audio profile window ownership changed")

    def call(self, label, op, **args):
        self.owned()
        self.waiting_for = label
        return self.client.call(label, op, **args)

    def invoke(self, label, identifier):
        return self.call(label, "invoke", id=identifier)

    def toggle(self, label, identifier):
        return self.call(label, "toggle", id=identifier)

    def launch(self, work, label):
        self.profile = work / "desktop-settings.v1"
        self.label = label
        super().launch(work, self.profile)
        self.owned()
        self.evidence["processes"].append(dict(label=label, pid=self.process.pid, hwnd=int(self.hwnd), ci=True))
        if self.client is None:
            self.client = Client(self.output, self.evidence)
        self.call(label + "_bind", "bind", pid=self.process.pid, hwnd=int(self.hwnd))

    def snapshot(self, step, predicate):
        for attempt in range(SNAPSHOT_ATTEMPTS):
            response = self.call(f"{step}_snapshot_{attempt}", "snapshot", allow_error=True)
            if snapshot_reply(response):
                nodes = tree(response["result"], self.process.pid)
                if predicate(nodes):
                    return nodes
            time.sleep(.025)
        raise ValueError("audio profile visible state did not settle: " + step)

    def observe(self, step, active, *, picker=None, endpoint=0, error=0):
        self.wait(lambda: self.metric(724) == active and self.metric(718) == endpoint
                  and self.metric(721) == error, step)
        if picker is None:
            nodes = self.snapshot(step, lambda n: "sound.output.low-latency" not in n)
        else:
            nodes = self.snapshot(step, lambda n: n.get("sound.output.low-latency", {}).get("toggle") == picker)
        require(self.metric(0) == 0 and self.metric(43) == 0, "audio profile proof unexpectedly played")
        profile = self.retain_bytes(step + ".settings", self.profile.read_bytes()) if self.profile.exists() else None
        self.evidence["observations"].append(dict(step=step, process=self.label,
            command=len(self.evidence["commands"]), values={str(k): self.metric(k) for k in METRICS},
            profile=profile, source_sha256=sha256(self.midi.read_bytes()).hexdigest()))
        return nodes

    def capture_step(self, step):
        self.owned()
        super().capture(step + ".png")
        self.owned()
        self.evidence["captures"][-1].update(step=step, process=self.label,
            pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]))

    def picker(self, prefix):
        self.invoke(prefix + "_sound", "studio.sound")
        # Sound prepares the existing A/B comparison on its own worker. Keep
        # the established 20-second preparation gate before reading controls;
        # no product action or snapshot is retried to make this preparation.
        self.wait(lambda: self.sound(80) == 1 and self.sound(81) == 0 and self.sound(94) > 0,
                  prefix + " sound comparison preparation", 20)
        self.snapshot(prefix + "_sound_ready", lambda n: n.get("sound.apply", {}).get("enabled") is True)
        self.invoke(prefix + "_output", "sound.output")
        self.snapshot(prefix + "_output_ready", lambda n: "sound.output.low-latency" in n)

    def choose(self, prefix):
        self.invoke(prefix + "_choose", "sound.output.select")
        self.snapshot(prefix + "_chosen", lambda n: n.get("sound.apply", {}).get("enabled") is True)

    def close(self):
        self.owned()
        pid, hwnd = self.process.pid, int(self.hwnd)
        super().close()
        self.evidence["process_exits"].append(dict(label=self.label, pid=pid, hwnd=hwnd, exit_code=0))

    def run(self, work):
        self.launch(work, "initial")
        self.observe("initial_default", 0)
        self.picker("cancel")
        self.observe("stable_picker", 0, picker=0)
        self.capture_step("stable_picker")
        self.toggle("cancel_low", "sound.output.low-latency")
        self.observe("cancel_low_draft", 0, picker=1)
        self.choose("cancel")
        self.invoke("cancel_dismiss", "sound.cancel")
        self.observe("cancel_unchanged", 0)
        require(not self.profile.exists(), "cancel saved a desktop profile")

        self.picker("save")
        self.invoke("save_endpoint", "sound.output.next")
        self.snapshot("save_endpoint_ready", lambda n: n.get("sound.output.device", {}).get("name") == "Наушники · USB")
        self.toggle("save_low", "sound.output.low-latency")
        self.toggle("save_remember", "sound.output.remember")
        self.observe("remember_low_draft", 0, picker=1)
        self.capture_step("remember_low_draft")
        self.choose("save")
        stage = self.profile.with_name("desktop-settings.v1.writing")
        stage.write_bytes(b"owned profile writer sentinel")
        self.invoke("blocked_apply", "sound.apply")
        self.observe("blocked_save", 0, error=1)
        self.capture_step("blocked_save")
        require(not self.profile.exists() and stage.read_bytes() == b"owned profile writer sentinel",
                "refused save changed active settings or another writer")
        self.retain_bytes("blocked-writer.bin", stage.read_bytes())
        stage.unlink()  # Remove only this fixture's exact known sentinel.
        self.invoke("save_apply", "sound.apply")
        self.observe("saved_low", 1, endpoint=1)
        low = self.profile.read_bytes()
        require(low == encoded(True, "fixture-a"), "native LowLatency save differs")
        self.close()

        self.launch(work, "restart")
        self.observe("restart_low", 1, endpoint=1)
        require(self.profile.read_bytes() == low, "restart rewrote the saved profile")
        self.picker("stable")
        self.observe("restart_low_picker", 1, picker=1, endpoint=1)
        self.capture_step("restart_low_picker")
        self.toggle("stable_mode", "sound.output.low-latency")
        self.toggle("stable_remember", "sound.output.remember")
        self.observe("stable_draft", 1, picker=0, endpoint=1)
        self.choose("stable")
        self.invoke("stable_apply", "sound.apply")
        self.observe("saved_stable", 0, endpoint=1)
        require(self.profile.read_bytes() == encoded(False, "fixture-a"), "Stable save changed native HUD preferences")
        self.close()

        # Public disconnected identity is written as an explicit input fixture,
        # not reported as a device ever opened or a user migration result.
        self.profile.write_bytes(encoded(True, "disconnected-profile-fixture"))
        self.launch(work, "disconnected")
        self.observe("missing_selected", 1, endpoint=1)
        self.picker("missing")
        nodes = self.observe("missing_picker", 1, picker=1, endpoint=1)
        require(nodes["sound.output.select"]["enabled"] is False, "missing endpoint became available")
        self.capture_step("missing_picker")
        self.invoke("missing_back", "sound.output.cancel")
        self.invoke("missing_sound_cancel", "sound.cancel")
        self.observe("missing_preserved", 1, endpoint=1)
        require(self.profile.read_bytes() == encoded(True, "disconnected-profile-fixture"),
                "disconnected endpoint/profile fell back or was rewritten")
        self.close()
        self.client.finish()
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
    with tempfile.TemporaryDirectory(prefix="pianino-audio-profiles-") as work:
        try:
            proof.run(Path(work))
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
    checked = verify(proof.output, proof.exe, args.commit)
    rejected = negative_controls(proof.output, proof.exe, args.commit)
    (proof.output / "readback.json").write_text(json.dumps(dict(checked=checked, negative_controls=rejected), indent=2) + "\n", encoding="utf-8")
    print(json.dumps(dict(checked=checked, negative_controls=rejected), ensure_ascii=False))


if __name__ == "__main__":
    main()
