import copy
import unittest

import dettato_real_context_readback as p


class ReadbackContracts(unittest.TestCase):
    def test_exact_envelope_and_no_promotion(self):
        track = "1819"
        ids = list(p.loc.CASES[track])
        ids.insert(1, "control")
        a, b = "a" * 64, "b" * 64
        report = dict(schema=p.loc.SCHEMA, track=track, complete=True,
                      production_default_changed=False, release_accepted=False,
                      model_lock_sha256=p.ev.LOCK, source_commit=p.ev.SOURCE,
                      prior_evaluation_sha256=a, prior_measurement_sha256=b,
                      native_sha256=a, results=[dict(id=x) for x in p.loc.CASES[track]])
        prior = dict(schema="pianino-dettato-long-evaluation-v1",
                     model_lock_sha256=p.ev.LOCK, original_source_commit=p.ev.SOURCE,
                     native_sha256=a, results=[dict(case=x) for x in ids])
        measure = dict(schema="pianino-musicnet-expanded-measurement-v1",
                       evaluation_sha256=a, measurement_complete=True,
                       heldout_confirmed=False, release_accepted=False,
                       stage=dict(records=[dict(track=track)]), rows=[dict(id=x) for x in ids])
        p.validate_header(report, prior, measure, a, b, track)
        for field, value in (("release_accepted", True), ("prior_evaluation_sha256", b),
                             ("results", report["results"][::-1]), ("native_sha256", "unknown"),
                             ("production_default_changed", True)):
            changed = copy.deepcopy(report)
            changed[field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                p.validate_header(changed, prior, measure, a, b, track)
        changed = copy.deepcopy(measure)
        changed["heldout_confirmed"] = True
        with self.assertRaises(ValueError):
            p.validate_header(report, prior, changed, a, b, track)

    def test_retained_trace_not_promoted(self):
        context = dict(native_sha256=None, native_sha256_independently_bound=False,
                       same_source_pcm_every_context=True, full_composition_gate_unchanged=True,
                       model_quality_accepted=False, automatic_program_relabeling=False,
                       release_accepted=False)
        row = dict(native_midi_exact=True, native_trace_reused=True,
                   native_trace_host_sha256_independently_bound=False,
                   native_trace_source_run=50836161948, context_pre_writer=context)
        p.verify_provenance(row, True)
        for field, value in (("native_sha256", "a" * 64),
                             ("model_quality_accepted", True),
                             ("native_sha256_independently_bound", True)):
            changed = copy.deepcopy(row)
            changed["context_pre_writer"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                p.verify_provenance(changed, True)
        with self.assertRaises(ValueError):
            p.verify_provenance(row, False)

    def test_remaining_frozen_tracks_do_not_reuse_native_trace(self):
        for track in ("2382", "2416"):
            self.assertNotIn(track, p.loc.RETAINED_TRACKS)
            self.assertEqual(p.loc.EXPECTED[track], (True, False))
            self.assertEqual(len(p.loc.CASES[track]), 2)
            self.assertTrue(all(x.startswith("musicnet-" + track + "-") for x in p.loc.CASES[track]))

    def test_receipts_require_exact_json(self):
        self.assertTrue(p.same_json({"a": 1, "b": 2}, {"b": 2, "a": 1}))
        self.assertFalse(p.same_json({"a": 1}, {"a": True}))
        self.assertFalse(p.same_json({"states": [1, 2]}, {"states": [2, 1]}))
        with self.assertRaises(ValueError):
            p.same_json({"x": float("nan")}, {"x": float("nan")})


if __name__ == "__main__":
    unittest.main()
