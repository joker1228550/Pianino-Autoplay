import copy
import unittest

import dettato_whole_context as p


class WholeContextTests(unittest.TestCase):
    def rows(self):
        result=[]
        score=dict(pitch=dict(onset_f1=.8,offset_f1=.7),gm=dict(onset_f1=.7,offset_f1=.6),
                   seams=dict(missing_near_attacks=0,unmatched_near_attacks=0,continuous_crossings=1))
        for track,names in p.CASES.items():
            for name in names:
                result.append(dict(id=name,track=track,prior_gate=name not in p.FAILURES,
                                   strict_gate=True,reference_metrics_reproduced=True,
                                   lost_groups=[],baseline=copy.deepcopy(score),candidate=copy.deepcopy(score)))
        return result

    def test_complete_cohort_and_independent_guards(self):
        rows=self.rows()
        report=p.summarize(rows)
        self.assertEqual(report["cases"],10)
        self.assertEqual(report["prior_strict_pass_count"],6)
        self.assertTrue(report["candidate_qualifies_for_expanded_study"])
        self.assertFalse(report["release_accepted"])
        for field,value in (("strict_gate",False),("reference_metrics_reproduced",False),
                            ("lost_groups",[{"program":40}])):
            modified=self.rows()
            modified[0][field]=value
            self.assertFalse(p.summarize(modified)["candidate_qualifies_for_expanded_study"])

    def test_class_and_seam_regression_not_hidden_by_aggregate(self):
        rows=self.rows()
        rows[0]["candidate"]["gm"]["onset_f1"]-=.031
        self.assertFalse(p.summarize(rows)["candidate_qualifies_for_expanded_study"])
        rows=self.rows()
        rows[1]["candidate"]["seams"]["missing_near_attacks"]=1
        self.assertFalse(p.summarize(rows)["candidate_qualifies_for_expanded_study"])
        with self.assertRaises(ValueError):
            p.summarize(rows[:-1])

    def test_geometry_checks_no_restoration_or_partial_scope(self):
        frames,rate=160000,8000
        d=dict(segment_receipts=[dict(segment_info=1,core=[0,frames],context=[0,frames],
                  drum_model=None,router=None,drum_hits=0)],
               stitch_receipt=dict(stitch_info="source-samples-v1",frames=frames,rate=rate,
                                   segments=1,duplicates=0,continuations=0,notes=10),
               stages=[dict(stage="chunk_complete",segment=1,total=1)])
        self.assertEqual(p.geometry(d,frames,rate,10)["core"],[0,frames])
        d["segment_receipts"][0]["core"]=[0,frames-1]
        with self.assertRaises(ValueError):
            p.geometry(d,frames,rate,10)


if __name__=="__main__":
    unittest.main()
