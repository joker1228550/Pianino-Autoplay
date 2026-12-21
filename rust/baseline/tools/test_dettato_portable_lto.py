"""Offline build and promotion controls."""
import unittest
import dettato_portable_lto as p


class BuildTests(unittest.TestCase):
    def rows(self):
        rows=[]
        for case,round_no,optimized in p.PLAN:
            rows.append(dict(case=case,round=round_no,optimized=optimized,
                process=dict(exit_code=0,timeout=False,wall_seconds=100.,peak_rss_kib=1000),
                cpu=dict(user_seconds=95.,system_seconds=5.,cpu_seconds=100.,peak_rss_kib=1000),
                source_sha256="source",midi_sha256="midi",configuration={},status={},geometry={},
                segment_receipts=[],stitch_receipt={},stage_sequence=[],trace_sha256="trace",layer_calls={}))
        return rows

    def test_exact_output_is_not_cpu_speedup(self):
        r=p.summarize(self.rows())
        self.assertFalse(r["candidate_qualifies"])
        self.assertFalse(r["promoted"])

    def test_gate_requires_both_orders_both_sources(self):
        rows=self.rows()
        for row in rows:
            if row["optimized"]:
                row["cpu"].update(user_seconds=91.,cpu_seconds=96.)
                row["process"]["wall_seconds"]=96.
        self.assertTrue(p.summarize(rows)["candidate_qualifies"])
        rows[-2]["cpu"].update(user_seconds=94.,cpu_seconds=99.)
        self.assertFalse(p.summarize(rows)["candidate_qualifies"])

    def test_refuse_wrong_midi_and_trace(self):
        rows=self.rows()
        rows[1]["midi_sha256"]="changed"
        with self.assertRaises(ValueError):
            p.summarize(rows)
        rows=self.rows()
        rows[1]["trace_sha256"]="different"
        with self.assertRaises(ValueError):
            p.summarize(rows)
        with self.assertRaises(ValueError):
            p.summarize(self.rows()[::-1])
