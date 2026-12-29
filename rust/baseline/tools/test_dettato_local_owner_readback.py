"""Research local-owner receipt controls on original transport events."""
import unittest

import dettato_instrument_scope as scope
from test_dettato_instrument_scope import fixture, refuse


def local_fixture():
    data = fixture()
    data[0].update(instrument_scope=scope.LOCAL_SCOPE, decision_scope="local-owner",
                   local_policy="distinct-evidence-v1", source_decisions=2,
                   local_owner_programs=[[68, 68, 26], [0, 68]])
    return data


class LocalOwnerReadbackTests(unittest.TestCase):
    def test_exact_local_projection_and_ordinary_gate_unchanged(self):
        data = local_fixture()
        report, midi, notes = scope.validate_scope(*data, local_owner=True)
        self.assertEqual(len(notes), 4)
        self.assertEqual(midi.hex(), data[0]["midi_hex"])
        self.assertEqual(report["changed_notes"], 2)
        self.assertTrue(report["source_lineage_and_projected_coverage_verified"])
        self.assertFalse(report["feature_tensor_values_verified"])
        with self.assertRaises(ValueError):
            scope.validate_scope(*data)
        with self.assertRaises(ValueError):
            scope.validate_scope(*fixture(), local_owner=True)

    def test_local_labels_are_bound_to_exact_owner_not_track_name(self):
        for mutation in (
            lambda r: r["local_owner_programs"][0].__setitem__(1, 33),
            lambda r: r["local_owner_programs"][1].pop(),
            lambda r: r["local_owner_programs"][0].__setitem__(2, 29),
            lambda r: r.update(local_policy="min1-unverified"),
            lambda r: r.update(source_decisions=1),
        ):
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                data = local_fixture()
                mutation(data[0])
                scope.validate_scope(*data, local_owner=True)

    def test_ambiguity_refusal_does_not_publish(self):
        data = refuse(local_fixture(), True)
        data[0]["reason"] = "local-ambiguous-owner"
        report, midi, notes = scope.validate_scope(*data, local_owner=True)
        self.assertEqual(report["reason"], "local-ambiguous-owner")
        self.assertIsNone(midi)
        self.assertIsNone(notes)
        self.assertEqual(report["changed_notes"], 0)

    def test_early_refusal_no_labels(self):
        data = refuse(local_fixture())
        data[0]["local_owner_programs"] = []
        report, midi, notes = scope.validate_scope(*data, local_owner=True)
        self.assertIsNone(midi)
        self.assertEqual(report["source_decisions"], 0)


if __name__ == "__main__":
    unittest.main()
