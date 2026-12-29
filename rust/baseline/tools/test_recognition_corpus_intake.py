"""Local generated transport fixtures only; no corpus/inference acceptance."""
import copy
import io
import json
from pathlib import Path
import unittest

import mido
import recognition_corpus_freeze as freeze
import recognition_corpus_intake as intake
import test_recognition_corpus_freeze as fixtures
from test_recognition_quality import midi_bytes


def smf(events):
    mid = mido.MidiFile(type=0, ticks_per_beat=480)
    track = mid.add_track()
    track.extend(events)
    track.append(mido.MetaMessage("end_of_track"))
    file = io.BytesIO()
    mid.save(file=file)
    return file.getvalue()


class IntakeTests(unittest.TestCase):
    def setUp(self):
        base = fixtures.FreezeTests("test_full_structure_and_cli_round_trip")
        base.setUp()
        self.addCleanup(base.doCleanups)
        self.root = base.root
        self.recipe = self.root / "recipe.json"
        self.plan = self.root / "prepared.json"
        self.rows = copy.deepcopy(base.cases)
        self.add_ref(0, [fixtures.note(.125, .25, 60), fixtures.note(.125, .375, 72)])
        self.add_ref(15, [fixtures.note(.125, .25, 67)])
        self.rows[0]["velocity_truth"] = "annotation"
        self.write()

    def add_ref(self, i, notes, raw=None):
        self.rows[i].pop("truth", None)
        p = self.root / ("ref-" + str(i) + ".mid")
        b = midi_bytes(notes) if raw is None else raw
        p.write_bytes(b)
        self.rows[i]["reference"] = dict(file=p.name, sha256=freeze.digest(b), clock=intake.CLOCK)
        return p

    def write(self):
        self.recipe.write_text(json.dumps(dict(schema=intake.SCHEMA, cases=self.rows)), encoding="utf-8")

    def fail(self, pattern):
        self.write()
        with self.assertRaisesRegex(ValueError, pattern):
            intake.prepare(self.recipe, self.plan)
        self.assertFalse(self.plan.exists())

    def test_full_freeze_plan_and_manual_rows(self):
        before = self.recipe.read_bytes()
        report = intake.prepare(self.recipe, self.plan)
        self.assertEqual(report["case_count"], 30)
        self.assertEqual(report["hand_annotated_cases"], 28)
        self.assertEqual([r["note_count"] for r in report["reference_cases"]], [2, 1])
        self.assertFalse(report["accepted"])
        self.assertFalse(report["alignment_independently_verified"])
        self.assertFalse(report["permission_independently_verified"])
        self.assertFalse(report["independent_holdout_verified"])
        self.assertFalse(report["recognition_measured"])
        self.assertEqual(before, self.recipe.read_bytes())
        frozen = freeze.freeze(self.plan)
        self.assertEqual(frozen["split_counts"], {"development": 15, "final": 15})
        _, plan = freeze.read_json(self.plan)
        self.assertEqual(sorted(n["pitch"] for n in plan["cases"][0]["truth"]), [60, 72])
        self.assertEqual(plan["cases"][3], self.rows[3])  # hand-annotated pedal
        self.assertEqual(plan["cases"][9], self.rows[9])  # hand-annotated silence
        self.assertIn(self.rows[0]["reference"]["sha256"], plan["cases"][0]["annotation"])
        original = self.plan.read_bytes()
        with self.assertRaisesRegex(ValueError, "already exists"):
            intake.prepare(self.recipe, self.plan)
        self.assertEqual(self.plan.read_bytes(), original)

    def test_tempo_and_zero_velocity_release(self):
        raw = smf([mido.Message("program_change", program=48),
            mido.Message("note_on", note=60, velocity=90, time=120),
            mido.MetaMessage("set_tempo", tempo=1000000, time=120),
            mido.Message("note_on", note=60, velocity=0, time=120)])
        self.assertEqual(intake.reference_notes(raw, 1), [
            dict(on=.125, off=.5, pitch=60, program=48, drum=False, velocity=90)])

    def test_velocity_not_annotated(self):
        self.rows[15]["velocity_truth"] = "not-annotated"
        self.add_ref(15, [dict(fixtures.note(.125, .25, 67), velocity=115)])
        self.write()
        intake.prepare(self.recipe, self.plan)
        _, plan = freeze.read_json(self.plan)
        self.assertEqual(plan["cases"][15]["truth"][0]["velocity"], 64)

    def test_wrong_reference_sha(self):
        self.rows[0]["reference"]["sha256"] = "0" * 64
        self.fail("MIDI SHA-256 differs")

    def test_wrong_audio_sha(self):
        self.rows[0]["source_sha256"] = "0" * 64
        self.fail("WAV SHA-256 differs")

    def test_wrong_clock(self):
        self.rows[0]["reference"]["clock"] = "automatic"
        self.fail("human must attest")

    def test_traversal(self):
        self.rows[0]["reference"]["file"] = "../ref-0.mid"
        self.fail("local reference MIDI basename")

    def test_pedal_class_requires_manual(self):
        self.rows[0]["classes"].append("pedal-chords")
        self.fail("Pedal or silence reference requires")

    def test_cc64_refuses_not_off_clock(self):
        raw = smf([mido.Message("note_on", note=60, velocity=80),
            mido.Message("control_change", control=64, value=127, time=100),
            mido.Message("note_off", note=60, time=100),
            mido.Message("control_change", control=64, value=0, time=100)])
        self.add_ref(0, [], raw)
        self.fail("controllers or other non-note semantics")

    def test_pitch_bend_refuses(self):
        raw = smf([mido.Message("note_on", note=60, velocity=80),
            mido.Message("pitchwheel", pitch=200, time=100),
            mido.Message("note_off", note=60, time=100)])
        self.add_ref(0, [], raw)
        self.fail("controllers or other non-note semantics")

    def test_overlapping_voice_refuses(self):
        raw = smf([mido.Message("note_on", note=60, velocity=80),
            mido.Message("note_on", note=60, velocity=90, time=100),
            mido.Message("note_off", note=60, time=100),
            mido.Message("note_off", note=60, time=100)])
        self.add_ref(0, [], raw)
        self.fail("Overlapping reference attacks")

    def test_audio_bound(self):
        self.add_ref(0, [fixtures.note(.125, 1.00005)])
        # The helper does not allow final-overrun tolerance. A tempo/tick
        # quantization exactly one tick past WAV is rejected by the reader.
        self.add_ref(0, [fixtures.note(.125, 1.01)])
        self.fail("Invalid MIDI note clock")

    def test_reference_split_duplicate_refuses(self):
        self.rows[15]["reference"] = copy.deepcopy(self.rows[0]["reference"])
        self.fail("Same reference MIDI crosses split")

    def test_existing_full_gate_refuses_missing_class(self):
        for row in self.rows[15:]:
            if "vocal-accompaniment" in row["classes"]:
                row["classes"] = ["fast-repeat"]
        self.fail("final:vocal-accompaniment")

    def test_manual_bad_truth_refuses(self):
        self.rows[3]["truth"][0]["off"] = -1
        self.fail("Invalid annotation clock")


if __name__ == "__main__":
    unittest.main()
