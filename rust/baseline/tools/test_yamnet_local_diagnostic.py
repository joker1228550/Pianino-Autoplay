"""Synthetic score contract only; no model, music, audio or external service."""
import unittest
import subprocess
import sys

import yamnet_local_diagnostic as y

def rows(n, updates=()):
    out=[[0.0]*521 for _ in range(n)]
    for w,idx,score in updates:out[w][idx]=score
    return out

class DiagnosticTests(unittest.TestCase):
    def test_geometry_full_range_and_tail(self):
        self.assertEqual(y.geometry(1),[0])
        self.assertEqual(y.geometry(y.FRAME),[0])
        self.assertEqual(y.geometry(y.FRAME+1),[0,1])
        starts=y.geometry(y.FRAME+y.HOP*4+7)
        self.assertEqual(starts[-1],y.HOP*4+7)
        self.assertTrue(all(b-a<=y.HOP for a,b in zip(starts,starts[1:])))
    def test_piano_is_only_evidence_never_exclusivity(self):
        r=y.aggregate({"mono":rows(3,[(0,148,.9),(1,148,.9)])})
        self.assertEqual(r["thresholds"]["0.8"]["finding"],"piano-like-unknown")
        self.assertFalse(any(x["piano_only_certified"] for x in r["thresholds"].values()))
    def test_bass_not_mixed(self):
        r=y.aggregate({"mono":rows(3,[(0,137,1),(1,137,1),(0,135,1),(1,135,1)])})
        self.assertEqual(r["thresholds"]["0.8"]["families"],["plucked"])
        self.assertEqual(r["thresholds"]["0.8"]["finding"],"other-family-evidence")
    def test_late_right_channel_not_lost_in_mix(self):
        piano=[(0,148,.9),(1,148,.9)]
        late=[(6,137,.9),(7,137,.9)]
        r=y.aggregate({"mix":rows(8,piano),"left":rows(8,piano),"right":rows(8,late)})
        self.assertEqual(r["thresholds"]["0.8"]["finding"],"multiple-family-evidence")
    def test_same_timestamp_different_channels_not_consecutive(self):
        r=y.aggregate({"left":rows(2,[(0,137,1)]),"right":rows(2,[(0,137,1)])})
        self.assertEqual(r["thresholds"]["0.2"]["finding"],"unknown")
    def test_weak_one_window_unknown(self):
        r=y.aggregate({"mono":rows(2,[(0,148,1)])})
        self.assertEqual(r["thresholds"]["0.2"]["finding"],"unknown")
    def test_invalid_score_and_missing_windows(self):
        for bad in ({"mono":[]},{"mono":[[0]*520]},{"mono":rows(2,[(0,137,float("nan"))])}):
            with self.assertRaises(ValueError):y.aggregate(bad)
    def test_seccomp_probe_is_child_only(self):
        r=subprocess.run([sys.executable,"-c","import yamnet_local_diagnostic as y; y.guard_network(); print('denied')"],
                         capture_output=True,text=True,check=True)
        self.assertEqual(r.stdout.strip(),"denied")

if __name__=="__main__":
    unittest.main()
