"""Offline worker-receipt and promotion controls."""
import unittest
import dettato_caller_blocks as p


class CallerTests(unittest.TestCase):
    def rows(self):
        rows=[]
        for case,round_no,caller in p.PLAN:
            rows.append(dict(case=case,round=round_no,caller=caller,
                worker_counts=dict(caller_blocks_study="v1",caller=caller,calls=5,partitions=18,
                    spawned=13 if caller else 18,inline=5 if caller else 0),
                process=dict(exit_code=0,timeout=False,wall_seconds=100.,peak_rss_kib=1000),
                cpu=dict(user_seconds=95.,system_seconds=5.,cpu_seconds=100.,peak_rss_kib=1000),
                source_sha256="source",midi_sha256="midi",configuration={},status={},geometry={},
                segment_receipts=[],stitch_receipt={},stage_sequence=[],trace_sha256="trace",layer_calls={}))
        return rows

    def test_exact_reduction_is_not_cpu_speedup(self):
        r=p.summarize(self.rows())
        self.assertTrue(r["thread_launch_reduction_verified"])
        self.assertFalse(r["candidate_qualifies"])
        self.assertFalse(r["promoted"])

    def test_gate_requires_both_orders_both_sources(self):
        rows=self.rows()
        for row in rows:
            if row["caller"]:
                row["cpu"].update(user_seconds=91.,cpu_seconds=96.)
                row["process"]["wall_seconds"]=96.
        self.assertTrue(p.summarize(rows)["candidate_qualifies"])
        rows[-2]["cpu"].update(user_seconds=94.,cpu_seconds=99.)
        self.assertFalse(p.summarize(rows)["candidate_qualifies"])

    def test_refuse_wrong_counts_and_trace(self):
        rows=self.rows()
        rows[1]["worker_counts"]["spawned"]+=1
        with self.assertRaises(ValueError):
            p.summarize(rows)
        rows=self.rows()
        rows[1]["trace_sha256"]="different"
        with self.assertRaises(ValueError):
            p.summarize(rows)
        with self.assertRaises(ValueError):
            p.summarize(self.rows()[::-1])
