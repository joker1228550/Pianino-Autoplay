import unittest
import dettato_distinct_cohort as d
import dettato_eval as ev


class DistinctContract(unittest.TestCase):
    def receipt(self):
        return dict(schema="pianino-dettato-partition-replay-v2", complete=True,
                    promoted=False, release_accepted=False, native_neural_passes_per_context=1,
                    variants=[dict(min_notes=n, policy=d.POLICY if n == 30 else "fixed-minimum",
                                   shared_neural_predictions=True, production_default_changed=False)
                              for n in ev.REPLAY_MIN_NOTES])

    def test_fixed_candidate_not_best_scoring_minimum(self):
        r = self.receipt()
        r["variants"][0]["score"] = 1
        r["variants"][-1]["score"] = .1
        self.assertEqual(d.fixed_variant(r)["min_notes"], 30)
        self.assertEqual(d.fixed_variant(r)["score"], .1)
        r["variants"].pop(1)
        with self.assertRaises(ValueError):
            d.fixed_variant(r)

    def test_refuse_changed_policy_default_or_promotion(self):
        for change in ("policy", "production_default_changed", "promoted"):
            r = self.receipt()
            if change == "promoted":
                r[change] = True
            else:
                r["variants"][-1][change] = True
            with self.assertRaises(ValueError):
                d.fixed_variant(r)

    def test_exact_identity_preserves_multiplicity_clock_velocity_and_drums(self):
        note = ev.note(.1, .2, 60, 40, False, 90)
        self.assertEqual(d.event_identity([note]),
                         d.event_identity([dict(note, program=42)]))
        for edit in (dict(on=.1002), dict(off=.2002), dict(velocity=89), dict(pitch=61)):
            self.assertNotEqual(d.event_identity([note]), d.event_identity([dict(note, **edit)]))
        self.assertNotEqual(d.event_identity([note]), d.event_identity([note, note]))
        drum = dict(note, drum=True, program=0)
        self.assertNotEqual(d.event_identity([drum]), d.event_identity([dict(drum, program=1)]))

    def test_original_strict_thresholds_are_inclusive_and_independent(self):
        p = dict(onset_f1=.95, offset_f1=.90)
        g = dict(onset_f1=.90)
        self.assertTrue(d.strict_pitch_program(p, g))
        self.assertFalse(d.strict_pitch_program(dict(p, onset_f1=.949999), g))
        self.assertFalse(d.strict_pitch_program(dict(p, offset_f1=.899999), g))
        self.assertFalse(d.strict_pitch_program(p, dict(g, onset_f1=.899999)))


if __name__ == "__main__":
    unittest.main()
