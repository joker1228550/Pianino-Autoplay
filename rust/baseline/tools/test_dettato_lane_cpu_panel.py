"""Reject false speed/CPU qualification without invoking the model."""
import unittest
import dettato_lane_cpu_panel as p
from test_dettato_lane_profile import arm


class CpuPanelTests(unittest.TestCase):
    def rows(self):
        rows=[]
        for label,kernel in p.PLAN:
            r=arm(label,kernel,True)
            r["cpu"]=dict(user_seconds=95.,system_seconds=5.,cpu_seconds=100.,peak_rss_kib=100000)
            rows.append(r)
        return rows

    def test_raw_gnu_time(self):
        self.assertEqual(p.cpu_stats("1.23\n0.42\n1000\n")["cpu_seconds"],1.23+.42)
        for bad in ("1\n2\n3", "1.00\n0.00\n0", "0.00\n0.00\n4", "nan\n0.01\n5", "1.00\n0.00\n4\n5"):
            with self.subTest(bad=bad),self.assertRaises(ValueError):
                p.cpu_stats(bad)

    def test_requires_cpu_wall_lane_and_rss_in_both_orders(self):
        rows=self.rows()
        self.assertFalse(p.summarize(rows)["panel_qualifies_for_followup"])
        candidates=[r for r in rows if r["kernel"]=="pair-panel"]
        for r in candidates:
            r["cpu"].update(user_seconds=90.,cpu_seconds=95.)
            r["process"]["wall_seconds"]=95.
            r["profile"]["inclusive_us"]=950000
        self.assertTrue(p.summarize(rows)["panel_qualifies_for_followup"])
        candidates[0]["cpu"].update(user_seconds=94.,cpu_seconds=99.)
        self.assertFalse(p.summarize(rows)["panel_qualifies_for_followup"])
        candidates[0]["cpu"].update(user_seconds=90.,cpu_seconds=95.)
        candidates[1]["process"]["peak_rss_kib"]=102000
        candidates[1]["cpu"]["peak_rss_kib"]=102000
        self.assertFalse(p.summarize(rows)["panel_qualifies_for_followup"])

    def test_identity_and_false_cpu_receipt(self):
        rows=self.rows()
        self.assertFalse(p.summarize(rows)["production_speedup_verified"])
        with self.assertRaises(ValueError):
            p.summarize(rows[::-1])
        rows[1]["trace_sha256"]="different"
        with self.assertRaises(ValueError):
            p.summarize(rows)
        rows=self.rows()
        rows[1]["cpu"]["cpu_seconds"]=90.
        with self.assertRaises(ValueError):
            p.summarize(rows)
