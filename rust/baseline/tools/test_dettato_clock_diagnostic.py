import copy
import unittest

from dettato_clock_diagnostic import analyze,groups,score,fit


class ClockDiagnosticTests(unittest.TestCase):
    def test_ordered_matching_multiplicity(self):
        truth=groups([(60,.1),(60,.1),(61,.2),(62,1.)])
        pred=groups([(60,.1),(60,.1),(60,.1),(61,.2),(62,1.051)])
        self.assertEqual(score(truth,pred),3)

    def test_cross_half_detects_consistent_offset_without_changing_source(self):
        truth=[(60+i%12,.25+i*.8) for i in range(34)]
        predicted=[(pitch,on+.12) for pitch,on in truth]
        before=copy.deepcopy((truth,predicted))
        report=analyze(truth,predicted,28.)
        self.assertEqual(report["baseline_matched"],0)
        self.assertEqual(report["constant_fit"]["matched"],34)
        self.assertTrue(all(x["fit"]["drift_ppm"]==0 for x in report["cross_half_diagnostics"]))
        self.assertTrue(all(x["test_transformed_matched"]>x["test_baseline_matched"]
                            for x in report["cross_half_diagnostics"]))
        self.assertEqual((truth,predicted),before)
        self.assertFalse(report["source_alignment_error_proven"])
        self.assertFalse(report["production_changed"])

    def test_identity_and_tie_break(self):
        rows=[(60,1.),(61,18.)]
        a=groups(rows)
        self.assertEqual(fit(a,a,True),dict(shift_ms=0,drift_ppm=0,matched=2))
        self.assertEqual(analyze(rows,rows,28.)["baseline_matched"],2)

    def test_reject_bad_geometry(self):
        with self.assertRaises(ValueError):
            analyze([(60,float("nan"))],[],28.)
        with self.assertRaises(ValueError):
            analyze([(60,30.)],[],28.)
        with self.assertRaises(ValueError):
            groups([(128,.2)])


if __name__=="__main__":
    unittest.main()
