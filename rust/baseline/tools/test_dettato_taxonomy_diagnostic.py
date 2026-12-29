"""Synthetic event controls, no audio, engine inference or model-admission claim."""
import copy
import json
import os
from pathlib import Path
import unittest

import dettato_eval as ev
import dettato_taxonomy_diagnostic as diag


def n(on, pitch, program=0, drum=False):
    return ev.note(on, on + .2, pitch, program, drum, 64)


class TaxonomyTests(unittest.TestCase):
    def setUp(self):
        self.truth = [n(.1, 60, 29), n(.3, 64, 29), n(.5, 40, 33),
                      n(.7, 65), n(.9, 36, 0, True)]
        self.pred = [n(.1, 60, 26), n(.3, 64, 26), n(.5, 40),
                     n(.7, 65), n(.9, 36, 0, True)]

    def report(self):
        return diag.diagnose(self.truth, self.pred, 2.)

    def test_exact_gate_vs_alias_and_real_bass_error(self):
        original = copy.deepcopy((self.truth, self.pred))
        report = self.report()
        self.assertEqual((self.truth, self.pred), original)
        self.assertEqual(report["native"]["strict_exact_gm"], ev.compare(self.truth, self.pred, True))
        self.assertEqual(report["native"]["strict_pitch_drum_aware"]["matched"], 5)
        self.assertEqual(report["native"]["strict_exact_gm"]["matched"], 2)
        self.assertEqual(report["native"]["canonical_class_diagnostic_only"]["matched"], 4)
        ceiling = report["native"]["exact_label_ceiling"]
        self.assertEqual(ceiling["exact_label_unrepresentable_count"], 2)
        self.assertAlmostEqual(ceiling["fixed_prediction_count_exact_f1_upper_bound"], .6)
        rows = {v["truth_program"]: v for v in report["native"]["by_pitched_truth_program"]}
        self.assertEqual(rows[29]["mutually_unique_canonical_alias"], 2)
        self.assertEqual(rows[29]["mutually_unique_wrong_class"], 0)
        self.assertFalse(rows[29]["exact_program_representable"])
        self.assertEqual(rows[33]["mutually_unique_wrong_class"], 1)
        self.assertTrue(rows[33]["exact_program_representable"])
        self.assertEqual(rows[33]["predicted_programs"], [{"program": 0, "count": 1}])
        self.assertFalse(report["exact_gm_gate_changed"])
        self.assertFalse(report["quality_accepted"])
        self.assertFalse(report["model_admission"])
        self.assertFalse(report["relabelled_midi_written"])
        self.assertIsNone(report["upstream"])

    def test_upstream_and_native_separate(self):
        original = [n(.1, 60, 26), n(.3, 64, 26), n(.5, 40, 33), n(.7, 65), n(.9, 36, 0, True)]
        report = diag.diagnose(self.truth, self.pred, 2., original)
        self.assertEqual(report["upstream"]["strict_exact_gm"]["matched"], 3)
        self.assertEqual(report["upstream"]["canonical_class_diagnostic_only"]["matched"], 5)
        bass = [r for r in report["upstream"]["by_pitched_truth_program"] if r["truth_program"] == 33][0]
        self.assertEqual(bass["mutually_unique_exact"], 1)
        self.assertFalse(report["physical_source_identity_verified"])

    def test_ambiguous_unison_never_pretends_alias(self):
        self.truth.extend([n(1.3, 67, 29), n(1.3, 67, 33)])
        self.pred.append(n(1.3, 67, 26))
        rows = {v["truth_program"]: v for v in self.report()["native"]["by_pitched_truth_program"]}
        self.assertEqual(rows[29]["ambiguous"], 1)
        self.assertEqual(rows[33]["ambiguous"], 1)
        self.assertEqual(rows[29]["mutually_unique_canonical_alias"], 2)

    def test_missing_bass_distinct_from_wrong_class(self):
        self.pred.pop(2)
        rows = {v["truth_program"]: v for v in self.report()["native"]["by_pitched_truth_program"]}
        self.assertEqual(rows[33]["missing_pitch_onset"], 1)
        self.assertEqual(rows[33]["mutually_unique_wrong_class"], 0)

    def test_noncanonical_output_refused(self):
        self.pred[0]["program"] = 29
        with self.assertRaisesRegex(ValueError, "not in native"):
            self.report()

    def test_bad_reference_labels_refused(self):
        self.truth[0]["program"] = 128
        with self.assertRaisesRegex(ValueError, "Invalid MIDI event labels"):
            self.report()

    def test_class_map_complete_and_distinct(self):
        self.assertEqual(len(diag.GM), 128)
        self.assertEqual(len(diag.CANONICAL), 73)
        self.assertEqual([diag.GM[i] for i in range(26, 32)], [26] * 6)
        self.assertEqual([diag.GM[i] for i in range(33, 38)], [33] * 5)
        self.assertNotEqual(diag.GM[29], diag.GM[33])

    def test_report_contains_no_note_rows(self):
        raw = json.dumps(self.report(), sort_keys=True)
        for key in ('"pitch":', '"on":', '"off":', '"velocity":'):
            self.assertNotIn(key, raw)


class NativeReadbackTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.source = Path(os.environ["PN_TAXONOMY_SOURCE"]).read_bytes()
        cls.log = Path(os.environ["PN_TAXONOMY_LOG"]).read_bytes()

    def test_exact_real_native_receipt(self):
        receipt = diag.verify_native(self.source, self.log)
        self.assertEqual(receipt["classes"], 73)
        self.assertEqual(receipt["programs"], 128)
        self.assertTrue(receipt["all_native_names_order_programs_family_exact"])
        self.assertFalse(receipt["production_changed"])

    def test_changed_source_refused(self):
        with self.assertRaisesRegex(ValueError, "source blob differs"):
            diag.verify_native(self.source + b" ", self.log)

    def test_unexpected_native_program_refused(self):
        changed = self.log.replace(b'"name":"electric_guitar","program":26',
                                   b'"name":"electric_guitar","program":29')
        self.assertNotEqual(self.log, changed)
        with self.assertRaisesRegex(ValueError, "native taxonomy differs"):
            diag.verify_native(self.source, changed)

    def test_duplicate_receipt_refused(self):
        with self.assertRaisesRegex(ValueError, "single native taxonomy"):
            diag.verify_native(self.source, self.log + self.log)


if __name__ == "__main__":
    unittest.main()
