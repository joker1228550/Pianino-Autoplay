import unittest
import dettato_lto_recorded as p


class RecordedLtoTests(unittest.TestCase):
    def rows(self):
        return [dict(round=r,thin=thin,case=p.CASE,source_sha256=p.SOURCE_SHA,midi_sha256=p.MIDI_SHA,
                     clock="linux-gnu-time",status={},geometry={},configuration={},segment_receipts=[],
                     stitch_receipt={},stage_sequence=[],layer_calls={},
                     process=dict(exit_code=0,timeout=False,wall_seconds=95. if thin else 100.,peak_rss_kib=1000),
                     cpu=dict(user_seconds=90. if thin else 95.,system_seconds=5.,
                              cpu_seconds=95. if thin else 100.,peak_rss_kib=1000)) for r,thin in p.PLAN]

    def test_does_not_override_short_gate(self):
        r=p.summarize(self.rows())
        self.assertTrue(r["real_recording_candidate_qualifies"])
        self.assertFalse(r["short_fixture_admission_overridden"])
        self.assertFalse(r["full_pre_midi_numeric_trace_verified"])
        self.assertFalse(r["release_accepted"])

    def test_all_orders_required(self):
        rows=self.rows()
        rows[1]["process"]["wall_seconds"]=98.
        self.assertFalse(p.summarize(rows)["real_recording_candidate_qualifies"])
        rows=self.rows()
        rows[1]["cpu"]["peak_rss_kib"]=1020
        rows[1]["process"]["peak_rss_kib"]=1020
        self.assertFalse(p.summarize(rows)["real_recording_candidate_qualifies"])

    def test_refuses_different_midi_clock_or_order(self):
        for field,value in (("midi_sha256","wrong"),("clock","windows"),("segment_receipts",[1])):
            rows=self.rows()
            rows[1][field]=value
            with self.assertRaises(ValueError):
                p.summarize(rows)
        with self.assertRaises(ValueError):
            p.summarize(self.rows()[::-1])


if __name__=="__main__":
    unittest.main()
