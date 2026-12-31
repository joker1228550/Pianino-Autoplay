"""Synthetic capture receipt controls only; no music source or model inference."""
import io
import json
import subprocess
import sys
from pathlib import Path
import unittest

import mido
import recognition_corpus_freeze as f
import recognition_capture_receipt as cap
import test_recognition_corpus_freeze as fixtures


class CaptureTests(unittest.TestCase):
    def write(self):
        fixtures.FreezeTests.write(self)

    def setUp(self):
        fixtures.FreezeTests.setUp(self)
        self.frozen = f.freeze(self.manifest)
        self.receipt.write_text(json.dumps(self.frozen), encoding="utf-8")
        self.sidecar = self.root / "capture.json"
        self.capture_receipt = self.root / "capture-receipt.json"
        self.plan = dict(schema=cap.SCHEMA,
                         freeze_sha256=f.digest(self.receipt.read_bytes()),
                         manifest_sha256=self.frozen["manifest_sha256"],
                         cases=[dict(id=c["id"], status="unannotated") for c in self.cases])
        self.add_case(0, False)
        self.add_case(3, True)
        self.save()

    def add_case(self, index, held, reset=False, duplicate_marker=False):
        mf = mido.MidiFile(type=0, ticks_per_beat=480)
        t = mido.MidiTrack()
        mf.tracks.append(t)
        t.append(mido.MetaMessage("midi_port", port=1))
        t.append(mido.MetaMessage("marker", text=cap.PREFIX+"EARLY"))
        t.append(mido.Message("note_on", channel=2, note=60, velocity=64, time=96))
        t.append(mido.Message("note_off", channel=2, note=60, velocity=0, time=96))
        if held:
            t.append(mido.Message("control_change", channel=2, control=64, value=89, time=48))
            t.append(mido.Message("control_change", channel=2, control=64, value=63, time=48))
            if reset:
                t.append(mido.Message("control_change", channel=2, control=121, value=0))
            elapsed = 288
        else:
            elapsed = 192
        t.append(mido.MetaMessage("marker", text=cap.PREFIX+"MID", time=480-elapsed))
        if duplicate_marker:
            t.append(mido.MetaMessage("marker", text=cap.PREFIX+"MID"))
        t.append(mido.MetaMessage("marker", text=cap.PREFIX+"LATE", time=480))
        buffer = io.BytesIO()
        mf.save(file=buffer)
        data = buffer.getvalue()
        case = self.cases[index]
        name = case["id"] + ".mid"
        (self.root / name).write_bytes(data)
        self.plan["cases"][index] = dict(id=case["id"], status="synthetic",
            wav_sha256=case["source_sha256"], midi_file=name, midi_sha256=f.digest(data),
            recorder="synthetic test fixture", capture_route="generated note/controller stream",
            clock_basis="synthetic MIDI clock", audio_marker_method="synthetic PCM frame coordinates",
            dropped_events=0, initial_cc64=[dict(port=1, channel=2, value=0)],
            markers=[dict(name=n, wav_frame=frame, midi_tick=tick) for n, frame, tick in
                     zip(cap.MARKERS, (0, 4000, 8000), (0, 480, 960))])

    def save(self):
        self.sidecar.write_text(json.dumps(self.plan), encoding="utf-8")

    def run_receipt(self):
        self.save()
        return cap.verify_inputs(self.manifest, self.receipt, self.sidecar)

    def reject(self, pattern):
        with self.assertRaisesRegex(ValueError, pattern):
            self.run_receipt()

    def cli(self, action):
        return subprocess.run([sys.executable, cap.__file__, action, "--manifest", str(self.manifest),
                               "--note-receipt", str(self.receipt), "--sidecar", str(self.sidecar),
                               "--receipt", str(self.capture_receipt)], capture_output=True, text=True)

    def test_dry_held_unannotated_distinct(self):
        r = self.run_receipt()
        dry, missing, held = (r["cases"][i] for i in (0, 1, 3))
        self.assertEqual(dry["controller_data"], "captured-empty")
        self.assertTrue(dry["dry_by_declared_capture"])
        self.assertIsNone(missing["controller_data"])
        self.assertIsNone(missing["dry_by_declared_capture"])
        self.assertFalse(held["dry_by_declared_capture"])
        self.assertEqual([e["value"] for e in held["cc64_events"]], [89, 63])
        self.assertEqual([e["down"] for e in held["cc64_events"]], [True, False])
        self.assertTrue(all(e["port"] == 1 and e["channel"] == 2 for e in held["cc64_events"]))
        self.assertEqual(held["cc64_events"][0]["wav_seconds"], [1, 4])
        self.assertFalse(r["accepted"])
        self.assertFalse(r["capture_authenticity_verified"])
        self.assertEqual(f.freeze(self.manifest), self.frozen)

    def test_initial_held_without_events_is_not_dry(self):
        self.plan["cases"][0]["initial_cc64"][0]["value"] = 127
        dry = self.run_receipt()["cases"][0]
        self.assertEqual(dry["controller_data"], "captured-empty")
        self.assertFalse(dry["dry_by_declared_capture"])

    def test_marker_span_and_midpoint(self):
        self.plan["cases"][3]["markers"][1]["wav_frame"] += 120
        self.reject("midpoint clock residual")
        self.plan["cases"][3]["markers"][1]["wav_frame"] = 4000
        self.plan["cases"][3]["markers"][2]["wav_frame"] = 7000
        self.reject("do not span")

    def test_raw_marker_check(self):
        self.plan["cases"][3]["markers"][1]["midi_tick"] += 1
        self.reject("Incorrect raw MIDI marker")

    def test_calibration_drift_is_preserved_not_fit_to_notes(self):
        row = self.plan["cases"][3]
        # Exact synthetic skew in frame coordinates: 8000 -> 8002.
        row["markers"][1]["wav_frame"] = 4001
        row["markers"][2]["wav_frame"] = 8002
        self.assertEqual(self.run_receipt()["cases"][3]["clock"]["slope"], [4001, 4000])

    def test_splice_wrong_audio(self):
        self.plan["cases"][3]["wav_sha256"] = self.plan["cases"][0]["wav_sha256"]
        self.reject("Capture WAV identity")

    def test_splice_midi(self):
        row = self.plan["cases"][3]
        row["midi_file"] = self.plan["cases"][0]["midi_file"]
        self.reject("Raw MIDI SHA mismatch")
        row["midi_sha256"] = self.plan["cases"][0]["midi_sha256"]
        self.reject("reused across cases")

    def test_missing_initial_and_drop(self):
        self.plan["cases"][3]["initial_cc64"][0]["channel"] = 5
        self.reject("Missing initial channel state")
        self.plan["cases"][3]["initial_cc64"][0]["channel"] = 2
        self.plan["cases"][3]["dropped_events"] = 1
        self.reject("dropped")

    def test_controller_reset_rejected(self):
        self.add_case(3, True, reset=True)
        self.reject("Reset controllers")

    def test_duplicate_marker_rejected(self):
        self.add_case(3, True, duplicate_marker=True)
        self.reject("duplicate sync marker")

    def test_raw_file_tamper(self):
        p = self.root / self.plan["cases"][3]["midi_file"]
        p.write_bytes(p.read_bytes()+b"x")
        self.reject("Raw MIDI SHA mismatch")

    def test_no_promotion_and_no_overwrite(self):
        self.assertEqual(self.cli("freeze").returncode, 0)
        self.assertEqual(self.cli("verify").returncode, 0)
        raw = self.capture_receipt.read_bytes()
        self.assertNotEqual(self.cli("freeze").returncode, 0)
        self.assertEqual(self.capture_receipt.read_bytes(), raw)
        r = json.loads(raw)
        r["accepted"] = True
        self.capture_receipt.write_text(json.dumps(r))
        self.assertNotEqual(self.cli("verify").returncode, 0)

    def test_no_receipt_is_not_verified_dry(self):
        self.assertEqual(self.cli("freeze").returncode, 0)
        self.plan["cases"][3] = dict(id=self.cases[3]["id"], status="unannotated")
        self.save()
        self.assertEqual(f.freeze(self.manifest), self.frozen)
        self.assertNotEqual(self.cli("verify").returncode, 0)
        self.assertIsNone(self.run_receipt()["cases"][3]["cc64_events"])

    def test_provenance_not_silently_promoted(self):
        self.plan["cases"][0]["status"] = "declared-recorded"
        self.reject("Recorded vs synthetic provenance")


if __name__ == "__main__":
    unittest.main()
