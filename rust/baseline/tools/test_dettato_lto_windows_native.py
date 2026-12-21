import unittest

import dettato_lto_recorded as p
from test_dettato_lto_recorded import RecordedLtoTests


class WindowsNativeLtoTests(unittest.TestCase):
    def rows(self):
        rows=RecordedLtoTests().rows()
        for row in rows:
            row.update(clock="windows-get-process-times-100ns",midi_sha256=p.WINDOWS_REAL)
        return rows

    def test_native_equivalence_is_separate_from_strict_history(self):
        r=p._summarize(self.rows(),True)
        self.assertTrue(r["windows_native_candidate_qualifies"])
        self.assertTrue(r["windows_native_midi_exact"])
        for key in ("exact_historical_midi","real_recording_candidate_qualifies",
                    "historical_admission_overridden","cross_os_midi_parity",
                    "short_fixture_admission_overridden","production_default_changed","release_accepted"):
            self.assertFalse(r[key],key)
        with self.assertRaises(ValueError):
            p.summarize(self.rows())

    def test_no_new_or_learned_baseline_is_allowed(self):
        for value in (p.MIDI_SHA,"a"*64):
            rows=self.rows()
            for row in rows:
                row["midi_sha256"]=value
            with self.assertRaises(ValueError):
                p._summarize(rows,True)

    def test_both_rounds_and_actual_platform_must_match(self):
        rows=self.rows()
        rows[-1]["midi_sha256"]=p.MIDI_SHA
        with self.assertRaises(ValueError):
            p._summarize(rows,True)
        rows=self.rows()
        for row in rows:
            row["clock"]="linux-gnu-time"
        with self.assertRaises(ValueError):
            p._summarize(rows,True)
        rows=self.rows()
        rows[1]["process"]["wall_seconds"]=98.
        self.assertFalse(p._summarize(rows,True)["windows_native_candidate_qualifies"])

    def test_existing_historical_pass_unchanged(self):
        self.assertTrue(p.summarize(RecordedLtoTests().rows())["real_recording_candidate_qualifies"])


if __name__=="__main__":
    unittest.main()
