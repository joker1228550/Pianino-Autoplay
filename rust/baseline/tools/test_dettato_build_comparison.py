import copy
import sys
from pathlib import Path
import tempfile
import unittest

from dettato_eval import EXACT_SWITCHES
from dettato_build_comparison import decision, measured_host


def receipt():
    diagnostic={field:convert("1") for field,convert in EXACT_SWITCHES.values()}
    diagnostic.update(kernel_mode="forced",dense_kernel="wide",
                      segment_receipts=[dict(repaired=7)],stitch_receipt=dict(notes=7))
    return dict(status=dict(notes=7),midi_sha256="a"*64,trace_sha256="b"*64,
                historical_midi_exact=True,diagnostics=diagnostic,
                process=dict(wall_seconds=100.,peak_rss_kib=10000))


class BuildComparisonTests(unittest.TestCase):
    def test_exact_time_and_memory(self):
        a=receipt(); b=copy.deepcopy(a); b["process"]["wall_seconds"]=60.
        r=decision(a,b)
        self.assertTrue(r["exact"])
        self.assertAlmostEqual(r["wall_speedup"],100/60)
        self.assertFalse(r["promoted"])

    def test_each_invariant_detects_change(self):
        a=receipt()
        for field in ("midi_sha256","trace_sha256","historical_midi_exact","status"):
            b=copy.deepcopy(a); b[field]=False
            self.assertFalse(decision(a,b)["exact"])
        for field in ("segment_receipts","stitch_receipt","dense_kernel"):
            b=copy.deepcopy(a); b["diagnostics"][field]=None
            self.assertFalse(decision(a,b)["exact"])

    def test_long_composition_does_not_claim_pre_midi_trace(self):
        a=receipt(); a["trace_sha256"]=None
        r=decision(a,copy.deepcopy(a))
        self.assertTrue(r["exact"])
        self.assertFalse(r["full_pre_midi_trace_verified"])

    def test_v2_absent_equal_or_malformed_traces_cannot_satisfy_exactness(self):
        for value in (None, "", False, "not-a-hash", "A"*64):
            a=receipt(); a["trace_sha256"]=value
            r=decision(a,copy.deepcopy(a),require_trace=True)
            self.assertFalse(r["exact"])
            self.assertFalse(r["checks"]["exact_trace"])
            self.assertFalse(r["full_pre_midi_trace_verified"])
        a=receipt()
        self.assertTrue(decision(a,copy.deepcopy(a),require_trace=True)["exact"])

    def test_lower_bound_memory_is_not_complete(self):
        a=receipt()
        b=copy.deepcopy(a)
        b["process"]["peak_memory_final_read"]=False
        r=decision(a,b)
        self.assertTrue(r["exact"])
        self.assertFalse(r["peak_memory_complete"])

    @unittest.skipUnless(sys.platform=="win32","Windows peak working set fixture")
    def test_windows_process_memory_and_timeout(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder=Path(tmp)
            r,stdout=measured_host([sys.executable,"-c",
                "import time; a=bytearray(8*1024*1024); print('ok'); time.sleep(.2)"],
                folder,"memory",10,None)
            self.assertEqual(r["exit_code"],0)
            self.assertEqual(stdout.strip(),"ok")
            self.assertGreater(r["peak_rss_kib"],0)
            self.assertEqual(r["peak_memory_metric"],"windows-peak-working-set")
            r,_=measured_host([sys.executable,"-c","import time; time.sleep(10)"],
                folder,"timeout",.15,None)
            self.assertTrue(r["timeout"])
            self.assertNotEqual(r["exit_code"],0)

    def test_invalid_measurement(self):
        a=receipt(); b=copy.deepcopy(a); b["process"]["wall_seconds"]=0
        with self.assertRaises(ValueError):
            decision(a,b)


if __name__=="__main__":
    unittest.main()
