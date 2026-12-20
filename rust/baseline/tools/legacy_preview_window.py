#!/usr/bin/env python3
"""Bounded UIA proof: legacy audio preferences require review and explicit rebind."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import tempfile

from accessibility_receipt import parse_json, require
from audio_profiles_window import Proof as AudioProof
from legacy_preview_receipt import (SCHEMA, SUBDIR, METRICS, INITIAL, FINAL, sources,
                                    verify, negative_controls)


class Proof(AudioProof):
    schema = SCHEMA
    output_subdir = SUBDIR
    source_names = staticmethod(sources)

    def observe_legacy(self, step, volume, cursor=-1, error=0, legacy=False):
        self.wait(lambda: self.metric(717) == volume and self.metric(721) == error
            and self.metric(722) == cursor, step)
        def ready(nodes):
            return (("sound.output.legacy-source" in nodes) is legacy
                and (("sound.output.device" in nodes) is (cursor >= 0)))
        nodes = self.snapshot(step, ready)
        require(self.metric(0) == self.metric(43) == 0, "legacy import started playback")
        endpoint = b"".join(self.metric(723, part).to_bytes(4, "little") for part in range(8))
        source = self.retain_bytes(step + ".source", self.source.read_bytes()) if self.source.exists() else None
        self.evidence["observations"].append(dict(step=step, process=self.label,
            command=len(self.evidence["commands"]), values={str(k): self.metric(k) for k in METRICS},
            endpoint_sha256=endpoint.hex(), draft_volume=self.sound(86) if self.sound(80) else None,
            source=source, profile=self.retain_bytes(step + ".settings", self.profile.read_bytes()),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest()))
        return nodes

    def import_legacy(self, prefix):
        self.picker(prefix)
        self.invoke(prefix + "_legacy", "sound.output.legacy-preview")

    def run(self, work, fixture):
        for path in sorted(fixture.iterdir()):
            require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 512 * 1024,
                    "legacy CLR fixture file bound")
            self.retain_bytes("clr-" + path.name, path.read_bytes())
        original = (fixture / "preview-audio.json").read_bytes()
        require(original.startswith(b"\xef\xbb\xbf"), "CLR fixture did not preserve UTF-8 BOM")
        self.source = work / "preview-audio.json"
        self.source.write_bytes(original)
        self.extra_environment = dict(PIANINO_LEGACY_PREVIEW_INPUT=str(self.source))
        (work / "desktop-settings.v1").write_bytes(INITIAL)
        self.launch(work, "initial")
        self.observe_legacy("initial", 65)
        self.import_legacy("cancel")
        self.observe_legacy("legacy_preview", 65, 1, legacy=True)
        self.capture_step("legacy_preview")
        self.invoke("cancel_picker", "sound.output.cancel")
        self.invoke("cancel_sound", "sound.cancel")
        self.observe_legacy("cancelled", 65)
        require(self.profile.read_bytes() == INITIAL, "legacy Cancel changed settings")

        self.import_legacy("stale")
        self.snapshot("stale_source_loaded", lambda n: "sound.output.legacy-source" in n)
        self.invoke("stale_endpoint", "sound.output.next")
        self.choose("stale")
        self.observe_legacy("stale_draft", 65)
        changed = original.replace(b'"VolumePercent":37', b'"VolumePercent":44')
        require(changed != original, "legacy stale source fixture unchanged")
        self.source.write_bytes(changed)
        self.invoke("stale_apply", "sound.apply")
        self.observe_legacy("stale_refused", 65, error=1)
        self.capture_step("stale_refused")
        require(self.profile.read_bytes() == INITIAL and self.source.read_bytes() == changed,
                "stale import touched profile/source")
        self.invoke("stale_cancel", "sound.cancel")
        self.source.write_bytes(original)

        self.import_legacy("save")
        self.observe_legacy("legacy_reloaded", 65, 1, legacy=True)
        self.invoke("save_endpoint", "sound.output.next")
        self.choose("save")
        stage = self.profile.with_name("desktop-settings.v1.writing")
        stage.write_bytes(b"legacy preview fixture writer")
        self.invoke("blocked_apply", "sound.apply")
        self.observe_legacy("writer_refused", 65, error=1)
        self.capture_step("writer_refused")
        require(self.profile.read_bytes() == INITIAL and stage.read_bytes() == b"legacy preview fixture writer",
                "legacy refused writer altered profile/sentinel")
        self.retain_bytes("blocked-writer.bin", stage.read_bytes())
        stage.unlink()  # Only this fixture owns and removes its exact sentinel.
        self.invoke("save_apply", "sound.apply")
        self.observe_legacy("saved", 37)
        self.capture_step("saved")
        require(self.profile.read_bytes() == FINAL and self.source.read_bytes() == original,
                "explicit legacy rebind differs or modified the source")
        self.close()

        self.source.unlink()
        self.launch(work, "restart")
        self.observe_legacy("restart", 37)
        self.capture_step("restart")
        self.import_legacy("missing")
        self.observe_legacy("missing_source", 37, 2, 1)
        self.capture_step("missing_source")
        self.source.write_bytes(original.replace(b'"SchemaVersion":1', b'"SchemaVersion":2'))
        self.invoke("invalid_legacy", "sound.output.legacy-preview")
        self.observe_legacy("invalid_source", 37, 2, 1)
        self.invoke("midi_row", "sound.output.next")
        nodes = self.observe_legacy("midi_no_import", 37, 3, 1)
        require("sound.output.legacy-preview" not in nodes, "legacy audio import offered for MIDI")
        self.invoke("restart_picker_cancel", "sound.output.cancel")
        self.invoke("restart_sound_cancel", "sound.cancel")
        require(self.profile.read_bytes() == FINAL, "refused subsequent import changed saved settings")
        self.close()
        self.client.finish()
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "midi", "output", "commit", "fixture"): parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
    with tempfile.TemporaryDirectory(prefix="pianino-legacy-preview-") as work:
        try:
            proof.run(Path(work), Path(args.fixture).resolve(strict=True))
        except BaseException as error:
            proof.evidence["failure"] = dict(error=f"{type(error).__name__}: {error}", **proof.failure_state())
            raise
        finally:
            if proof.process is not None and proof.process.poll() is None:
                try: proof.close()
                except BaseException as error:
                    proof.evidence["cleanup_errors"].append(str(error))
                    proof.process.kill(); proof.process.wait(timeout=10)
            if proof.client is not None and not proof.client.log.closed: proof.client.cleanup()
            (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    checked = verify(proof.output, proof.exe, args.commit)
    controls = negative_controls(proof.output, proof.exe, args.commit)
    result = dict(checked=checked, negative_controls=controls)
    (proof.output / "readback.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result))


if __name__ == "__main__":
    main()
