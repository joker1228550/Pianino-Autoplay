"""Offline adversaries for worker-profile transport, not inference."""
import copy
import json
import unittest
from unittest.mock import patch

import dettato_lane_profile as p


def line(name, elapsed=20, ok=True):
    return json.dumps(dict(layer_profile=name, elapsed_us=elapsed, ok=ok))


def logs(enabled=True):
    return ([line(n) for n in p.NAMES] if enabled else []) + [line("lane_post_depthwise", 50)]


def arm(label, kernel, enabled, wall=100., lane=1000000, rss=100000):
    return dict(label=label,kernel=kernel,breakdown=enabled,
                process=dict(exit_code=0,timeout=False,wall_seconds=wall,peak_rss_kib=rss),
                native_status={"notes":2}, configuration=dict(dense_kernel=kernel,worker_cap=2),
                source_geometry={"frames":24000}, segment_receipts=[{"segment":1}],
                stitch_receipt={"notes":2}, stage_sequence=[["read",None,None]],
                trace_sha256="trace",trace_records=4,midi_sha256=p.MIDI,
                profile=dict(calls=2,inclusive_us=lane,worker_us={"pw1":lane} if enabled else None))


class ProfileTests(unittest.TestCase):
    def test_each_call_and_totals(self):
        r=p.per_call_profile(logs()+logs(),True)
        self.assertEqual(r["calls"],2)
        self.assertEqual(r["inclusive_us"],100)
        self.assertEqual(r["worker_sum_us"],200)
        self.assertEqual(set(r["worker_us"]),set(p.NAMES))
        self.assertTrue(r["worker_elapsed_is_not_wall_or_exclusive_cpu"])

    def test_no_worker_rows_in_control(self):
        self.assertIsNone(p.per_call_profile(logs(False),False)["worker_us"])
        with self.assertRaises(ValueError):
            p.per_call_profile(logs(),False)

    def test_duplicate_row_cannot_mask_missing_other_invocation(self):
        a=logs()+logs()
        a[1]=a[0]
        with self.assertRaises(ValueError):
            p.per_call_profile(a,True)

    def test_missing_row(self):
        with self.assertRaises(ValueError):
            p.per_call_profile(logs()[1:],True)

    def test_no_unclosed_worker_batch(self):
        with self.assertRaises(ValueError):
            p.per_call_profile(logs()+[line(p.NAMES[0])],True)

    def test_interleaved_parent(self):
        a=logs()
        a.insert(2,line("lane_depthwise"))
        with self.assertRaises(ValueError):
            p.per_call_profile(a,True)

    def test_reject_failed_and_boolean_timing(self):
        for row in (line(p.NAMES[0],ok=False),line(p.NAMES[0],elapsed=True),
                    line(p.NAMES[0],elapsed=-1)):
            with self.subTest(row=row),self.assertRaises(ValueError):
                p.per_call_profile([row]+logs()[1:],True)

    def test_empty_or_unknown_worker(self):
        for rows in ([],[line("lane_worker_unrecognized")]+logs()):
            with self.assertRaises(ValueError):
                p.per_call_profile(rows,True)

    def test_fixed_plan_and_clean_env(self):
        plan=p.plan_record("a"*64)
        self.assertEqual(plan["planned_processes"],7)
        self.assertEqual(plan["upstream_processes"],0)
        with patch.dict(p.os.environ,{"PIANINO_DETTATO_PARTITION_PROBE":"1",
                                      "PIANINO_DETTATO_UNKNOWN":"1"},clear=True):
            env=p.environment("pair",True)
            self.assertNotIn("PIANINO_DETTATO_UNKNOWN",env)
            self.assertNotIn("PIANINO_DETTATO_PARTITION_PROBE",env)
            self.assertEqual(env["PIANINO_DETTATO_CPU_LIMIT"],"2")
            self.assertEqual(env["PIANINO_DETTATO_DENSE_KERNEL"],"pair")

    def arms(self):
        return [arm(*x) for x in p.PLAN]

    def test_exact_identity_and_no_promotion(self):
        r=p.summarize(self.arms())
        self.assertTrue(r["measurement_complete"])
        self.assertFalse(r["pair_qualifies_for_followup"])
        self.assertFalse(r["production_speedup_verified"])
        self.assertFalse(r["accepted"])

    def test_candidate_requires_both_orders_and_both_controls(self):
        rows=self.arms()
        for row in rows:
            if row["kernel"]=="pair":
                row["process"]["wall_seconds"]=95.
                row["profile"]["inclusive_us"]=950000
        self.assertTrue(p.summarize(rows)["pair_qualifies_for_followup"])
        rows[4]["process"]["wall_seconds"]=99.
        self.assertFalse(p.summarize(rows)["pair_qualifies_for_followup"])
        rows[4]["process"]["wall_seconds"]=95.
        rows[5]["process"]["peak_rss_kib"]=102000
        self.assertFalse(p.summarize(rows)["pair_qualifies_for_followup"])

    def test_reject_changed_config_trace_geometry_and_midi(self):
        for field,value in (("configuration",dict(worker_cap=1,dense_kernel="wide")),
                            ("trace_sha256","different"),("source_geometry",{}),
                            ("midi_sha256","different"),("stage_sequence",[])):
            rows=self.arms()
            rows[1][field]=value
            with self.subTest(field=field),self.assertRaises(ValueError):
                p.summarize(rows)

    def test_missing_or_reordered_arm_and_workload(self):
        rows=self.arms()
        for changed in (rows[:-1],list(reversed(rows))):
            with self.assertRaises(ValueError):
                p.summarize(changed)
        rows=copy.deepcopy(rows)
        rows[2]["profile"]["calls"]=3
        with self.assertRaises(ValueError):
            p.summarize(rows)


if __name__=="__main__":
    unittest.main()
