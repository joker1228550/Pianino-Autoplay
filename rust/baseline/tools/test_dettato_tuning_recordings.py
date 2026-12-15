"""Negative acceptance oracles; no downloads, WAVs, or model weights."""
import copy
import struct
import unittest

from dettato_tuning_recordings import (CORPUS, FIXED, KINDS, SCHEMA, checked,
                                        checked_platform, collect, review)


def bits(values):
    return [struct.pack('>d', n).hex() for n in values]


def make_receipt(name):
    source, frames, _ = FIXED[name]
    windows = []
    for start in (0, 441000, frames - 352800):
        cases = []
        for kind, target, derived in KINDS:
            count = round(128000 * target / 16000)
            pcm = ('b' if derived else 'a') * 64
            result = dict(tuning_bits=bits((0., 0., 0., 1.)),
                          retuned_frames=count, retuned_pcm=pcm)
            cases.append(dict(kind=kind, derived=derived, target_rate=target,
                              frames=count, pcm=pcm, native=copy.deepcopy(result),
                              portable=copy.deepcopy(result), repeatable=True))
        windows.append(dict(start_frame=start, end_frame=start + 352800,
                            source_pcm='c'*64, mono_pcm='a'*64,
                            mono_frames=128000, cases=cases))
    return dict(schema=SCHEMA, source_sha256=source, rate=44100, frames=frames,
                window_seconds=8, windows=windows, source_original=True,
                derived_controls_distinct=True, inference=False,
                midi_identity_verified=False, production_dispatch_changed=False,
                promoted=False, release_accepted=False)


def make_platform(platform):
    return dict(schema='pianino-dettato-tuning-real-platform-v1', platform=platform,
                commit='e'*40, corpus_sha256=CORPUS, complete=True,
                recordings=[dict(case=n, receipt=make_receipt(n)) for n in sorted(FIXED)],
                raw_audio_retained=False, original_audio_unchanged=True,
                midi_identity_verified=False, heldout_confirmed=False,
                production_dispatch_changed=False, promoted=False, release_accepted=False)


class OriginalRecordingTuningTests(unittest.TestCase):
    def test_exact_original_and_derived_cohort_remains_research_only(self):
        linux, windows = make_platform('linux'), make_platform('windows')
        result = review(linux, windows)
        self.assertEqual((result['recordings'], result['original_windows'],
                          result['derived_controls'], len(result['cases'])), (3, 9, 18, 27))
        self.assertTrue(result['portable_all_exact'])
        self.assertFalse(result['actual_music_quality_verified'])
        self.assertFalse(result['historical_midi_verified'])
        self.assertFalse(result['release_accepted'])
        self.assertFalse(result['promoted'])

    def test_reject_change_to_source_and_window_or_truth_gate(self):
        name = sorted(FIXED)[0]
        for field, changed in (('source_sha256', '0'*64), ('source_original', False),
                               ('midi_identity_verified', True), ('rate', 48000)):
            row = make_receipt(name)
            row[field] = changed
            with self.subTest(field=field), self.assertRaises(ValueError):
                checked(row, name)
        row = make_receipt(name)
        row['windows'][2]['start_frame'] += 1
        with self.assertRaises(ValueError):
            checked(row, name)

    def test_refuse_inactive_rewrite_nonfinite_tuning_and_missing_variant(self):
        name = sorted(FIXED)[0]
        row = make_receipt(name)
        row['windows'][0]['cases'][0]['portable']['retuned_pcm'] = 'd'*64
        with self.assertRaises(ValueError):
            checked(row, name)
        row = make_receipt(name)
        row['windows'][1]['cases'][0]['portable']['tuning_bits'][0] = '7ff8000000000000'
        with self.assertRaises(ValueError):
            checked(row, name)
        row = make_receipt(name)
        row['windows'][0]['cases'].pop()
        with self.assertRaises(ValueError):
            checked(row, name)

    def test_nonidentical_portable_bits_do_not_count_as_exact(self):
        linux, windows = make_platform('linux'), make_platform('windows')
        windows['recordings'][0]['receipt']['windows'][0]['cases'][0]['portable']['tuning_bits'] = bits((9., .8, 0., 1.))
        result = review(linux, windows)
        self.assertFalse(result['portable_all_exact'])
        self.assertFalse(result['candidate_for_further_validation'])

    def test_source_pcm_mismatch_and_commit_mismatch_refused(self):
        linux, windows = make_platform('linux'), make_platform('windows')
        windows['recordings'][0]['receipt']['windows'][0]['source_pcm'] = 'd'*64
        with self.assertRaises(ValueError):
            review(linux, windows)
        windows = make_platform('windows')
        windows['commit'] = 'b'*40
        with self.assertRaises(ValueError):
            review(linux, windows)

    def test_duplicate_measurement_refused_even_if_each_is_valid(self):
        name = sorted(FIXED)[0]
        prefix = 'M1_TUNING_REAL_RECORDING '
        import json
        line = prefix + json.dumps(make_receipt(name))
        self.assertEqual(collect(line, name)['schema'], SCHEMA)
        with self.assertRaises(ValueError):
            collect(line + '\n' + line, name)

    def test_partial_and_promotion_receipts_refused(self):
        a = make_platform('linux')
        a['complete'] = False
        with self.assertRaises(ValueError):
            checked_platform(a, 'linux')
        a = make_platform('linux')
        a['promoted'] = True
        with self.assertRaises(ValueError):
            checked_platform(a, 'linux')


if __name__ == '__main__':
    unittest.main()
