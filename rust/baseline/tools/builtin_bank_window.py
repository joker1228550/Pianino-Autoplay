#!/usr/bin/env python3
"""Exercise explicit bundled-bank substitution through the owned Sound panel.

Uses only the normal UI handlers, an isolated profile and simulated output.
The source MIDI remains unchanged. Two actual WAV exports are compared exactly.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import tempfile

from accessibility_receipt import require
from accessibility_window import Client
from audio_profiles_window import Proof as AudioProof
from builtin_bank_receipt import SCHEMA, SUBDIR, SOUND, fixture, sources, verify, negative_controls


class Proof(AudioProof):
    schema = SCHEMA
    output_subdir = SUBDIR
    source_names = staticmethod(sources)

    def sound(self, key):
        # 0x8153 keys >= 100 belong to Game. These two read-only Sound facts
        # have dedicated slots in the general Studio metric dispatcher.
        return self.metric(key) if key in (982, 983) else super().sound(key)

    def failure_state(self):
        state = super().failure_state()
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                state["sound"] = {str(key): self.sound(key) for key in SOUND}
            except Exception as error:
                state["sound_readback_error"] = f"{type(error).__name__}: {error}"
        return state

    def observe_bank(self, step, selection, issue, ready, *, phase=None, confirm=0):
        self.wait(lambda: self.sound(80) == 1 and self.sound(81) == 0
                  and self.sound(982) == selection and self.sound(983) == issue
                  and self.sound(87) == confirm
                  and (self.sound(94) > 0) is ready
                  and (phase is None or self.sound(85) == phase), step, 20,
                  expected=dict(selection=selection, issue=issue, ready=ready, phase=phase, confirm=confirm))
        def settled(nodes):
            choice = nodes.get("sound.builtin-bank")
            return ((choice is not None) is bool(issue and not confirm)
                    and (choice is None or choice.get("toggle") == selection)
                    and nodes.get("sound.apply", {}).get("enabled") is ready)
        nodes = self.snapshot(step, settled)
        require(self.metric(0) == self.metric(43) == 0, "bank choice started the Studio transport")
        require(not self.profile.exists(), "temporary bank choice wrote desktop settings")
        self.evidence["observations"].append(dict(step=step, process=self.label,
            command=len(self.evidence["commands"]), sound={str(k): self.sound(k) for k in SOUND},
            main_frame=self.metric(0), main_audition=self.metric(43),
            source_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            profile_created=self.profile.exists(),
            controls={key: {k: value[k] for k in ("bounds", "enabled", "offscreen", "process_id", "toggle", "control_type", "patterns") if k in value}
                      for key, value in nodes.items() if key.startswith("sound.")
                      and any(pattern in value.get("patterns", []) for pattern in (10000, 10015))}))
        return nodes

    def open_bank(self, prefix):
        self.invoke(prefix + "_open", "studio.sound")

    def observe_studio(self, step, phase):
        self.wait(lambda: self.sound(80) == 0 and self.metric(979) == phase
                  and (self.metric(0) > 0) is (phase == 2), step)
        self.snapshot(step, lambda nodes: "sound.apply" not in nodes
                      and nodes.get("studio.stop", {}).get("enabled") is (phase == 2))
        self.evidence.setdefault("studio_observations", []).append(dict(
            step=step, process=self.label, command=len(self.evidence["commands"]),
            phase=self.metric(979), frame=self.metric(0), sound_open=self.sound(80),
            profile_created=self.profile.exists()))

    def run(self, work):
        # Start the UIA helper before opening the first application window.
        self.client = Client(self.output, self.evidence, startup_timeout=45)
        self.midi = work / "missing-bank.mid"
        self.midi.write_bytes(fixture(True))
        self.retain_bytes("missing-bank.mid", self.midi.read_bytes())
        self.launch(work, "missing")
        self.open_bank("missing")
        self.observe_bank("missing", 0, 1, False)
        self.capture_step("missing")

        self.toggle("draft_cancel_choice", "sound.builtin-bank")
        self.observe_bank("draft_cancel", 1, 1, True)
        self.invoke("draft_cancel", "sound.cancel")
        self.open_bank("cancel_restored")
        self.observe_bank("cancel_restored", 0, 1, False)

        self.toggle("draft_apply_choice", "sound.builtin-bank")
        self.observe_bank("draft_apply", 1, 1, True)
        self.capture_step("draft_apply")
        self.invoke("commit_bank", "sound.apply")
        self.wait(lambda: self.sound(80) == 0, "applied bank closes panel")
        require(self.metric(0) == 0, "applying bank started Studio playback")
        self.invoke("studio_explicit_play", "studio.play")
        self.observe_studio("studio_playing", 2)
        self.invoke("studio_explicit_stop", "studio.stop")
        self.observe_studio("studio_stopped", 4)
        self.open_bank("applied")
        self.observe_bank("applied_reopened", 1, 1, True)
        self.invoke("explicit_audition", "sound.variant-a")
        self.wait(lambda: self.sound(85) == 2 and self.sound(94) > 0, "actual simulated audition")
        self.observe_bank("playing", 1, 1, True, phase=2)
        self.invoke("stop_audition", "sound.stop")
        self.observe_bank("stopped", 1, 1, True, phase=4)

        self.invoke("review_export", "sound.export")
        self.observe_bank("export_review", 1, 1, True, confirm=1)
        self.capture_step("export_review")
        self.invoke("save_export", "sound.apply")
        self.wait(lambda: self.sound(88) == 0 and self.sound(90) == 1, "actual substituted WAV")
        self.observe_bank("exported", 1, 1, True)
        substitute = self.midi.with_suffix(".wav").read_bytes()
        self.retain_bytes("substitute.wav", substitute)

        self.toggle("revoke_draft", "sound.builtin-bank")
        self.observe_bank("revoked_draft", 0, 1, False)
        self.invoke("cancel_revocation", "sound.cancel")
        self.open_bank("cancel_preserves")
        self.observe_bank("cancel_preserves_applied", 1, 1, True)
        self.invoke("change_source", "sound.source")
        self.observe_bank("source_reset", 0, 1, False)
        self.invoke("cancel_source", "sound.cancel")
        self.open_bank("source_preserves")
        self.observe_bank("source_cancel_preserves", 1, 1, True)
        self.invoke("close_before_restart", "sound.cancel")
        require(self.midi.read_bytes() == fixture(True), "fallback changed the MIDI source")
        self.close()

        self.launch(work, "restart")
        self.open_bank("restart")
        self.observe_bank("restart_requested", 0, 1, False)
        self.invoke("close_restart", "sound.cancel")
        self.close()

        self.midi = work / "standard-bank.mid"
        self.midi.write_bytes(fixture(False))
        self.retain_bytes("standard-bank.mid", self.midi.read_bytes())
        self.launch(work, "standard")
        self.open_bank("standard")
        self.observe_bank("standard_bank", 0, 0, True)
        self.invoke("standard_export", "sound.export")
        self.wait(lambda: self.sound(87) == 1, "standard WAV review")
        self.invoke("standard_save", "sound.apply")
        self.wait(lambda: self.sound(88) == 0 and self.sound(90) == 1, "actual standard WAV")
        self.observe_bank("standard_exported", 0, 0, True)
        standard = self.midi.with_suffix(".wav").read_bytes()
        self.retain_bytes("standard.wav", standard)
        require(substitute == standard, "substitution differs from the explicit standard-bank source")
        require(self.midi.read_bytes() == fixture(False), "standard rendering changed the MIDI source")
        self.invoke("close_standard", "sound.cancel")
        self.close()
        self.client.finish()
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
    with tempfile.TemporaryDirectory(prefix="pianino-builtin-bank-") as work:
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
                    proof.process.kill()
                    proof.process.wait(timeout=10)
            if proof.client is not None and not proof.client.log.closed:
                proof.client.cleanup()
            (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    result = dict(readback=verify(proof.output, proof.exe, proof.bank, args.commit),
                  negative_controls=negative_controls(proof.output, proof.exe, proof.bank, args.commit))
    (proof.output / "readback.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result))


if __name__ == "__main__":
    main()
