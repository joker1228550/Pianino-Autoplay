"""Synthetic logic tests for paired real-source diagnostics (no inference)."""
import random
import tempfile
import unittest
from collections import Counter
from pathlib import Path

from dettato_eval import note, ONSET
from dettato_partition_report import (VARIANTS, checked_midi, compare_cohort,
                                     partition, unique_pairs)


class CohortTests(unittest.TestCase):
    def case(self):
        truth = [note(.1,.3,60,40),note(.5,.7,62,40),
                 note(.9,1.1,48,42),note(1.3,1.5,50,42)]
        return dict(truth=truth,seconds=3.,velocity_truth="not-annotated")

    def variants(self, case):
        truth = case["truth"]
        merged = [dict(n,program=40) for n in truth]
        return dict(baseline=merged,probe=truth,upstream_full=truth,upstream_context=merged)

    def test_refine_collapse_vs_scope(self):
        case=self.case()
        r=compare_cohort(case,self.variants(case))
        self.assertEqual(r["four_way_common_notes"],4)
        self.assertEqual(r["fixed_cohort"]["baseline"]["merged_pairs"],4)
        self.assertEqual(r["fixed_cohort"]["baseline"]["merge_fraction"],1)
        self.assertEqual(r["fixed_cohort"]["upstream_context"]["merged_pairs"],4)
        self.assertEqual(r["fixed_cohort"]["probe"]["merged_pairs"],0)
        self.assertEqual(r["paired_transitions"]["corrected"],2)
        self.assertEqual(r["paired_transitions"]["unchanged_correct"],2)
        self.assertEqual(r["transitions_by_program"][1]["program"],42)
        self.assertTrue(r["musical_identity"]["exact"])
        self.assertIsNone(r["strict_source_metrics"]["probe"]["velocity_mae"])
        self.assertFalse(r["release_accepted"])

    def test_removed_notes_do_not_look_correct(self):
        case=self.case()
        v=self.variants(case)
        v["probe"]=v["probe"][:2]
        r=compare_cohort(case,v)
        self.assertEqual(r["four_way_common_notes"],2)
        self.assertEqual(r["lost_unique_notes"],2)
        self.assertEqual(r["strict_source_metrics"]["probe"]["missed"],2)
        self.assertFalse(r["musical_identity"]["exact"])
        self.assertIsNone(r["fixed_cohort"]["probe"]["merge_fraction"])

    def test_unison_and_repeat_excluded(self):
        case=self.case()
        case["truth"] += [note(.1,.4,60,42),note(.51,.72,62,42)]
        r=compare_cohort(case,self.variants(case))
        self.assertEqual(r["four_way_common_notes"],2)
        self.assertEqual(r["truth_pitched_notes"],6)

    def test_no_common_notes(self):
        case=self.case()
        v=self.variants(case)
        v["upstream_context"]=[]
        r=compare_cohort(case,v)
        self.assertEqual(r["four_way_common_notes"],0)
        self.assertEqual(r["baseline_probe_common_notes"],4)
        self.assertIsNone(r["fixed_cohort"]["baseline"]["split_fraction"])

    def test_regression_and_changed_wrong_label(self):
        case=self.case()
        v=self.variants(case)
        v["probe"]=[dict(n,program=41) for n in case["truth"]]
        r=compare_cohort(case,v)
        self.assertEqual(r["paired_transitions"]["regressed"],2)
        self.assertEqual(r["paired_transitions"]["wrong_to_other"],2)

    def test_bad_scope_or_event(self):
        case=self.case()
        v=self.variants(case)
        del v["upstream_context"]
        with self.assertRaisesRegex(ValueError,"Incomplete"):
            compare_cohort(case,v)
        v=self.variants(case)
        v["probe"]=[dict(case["truth"][0],on=float("nan"))]
        with self.assertRaisesRegex(ValueError,"Invalid diagnostic event"):
            compare_cohort(case,v)

    def test_drum_identity_preserved(self):
        case=self.case()
        v=self.variants(case)
        v["baseline"]=v["baseline"]+[note(.2,.3,36,drum=True)]
        r=compare_cohort(case,v)
        self.assertEqual(r["four_way_common_notes"],4)
        self.assertFalse(r["musical_identity"]["exact"])

    def test_midi_receipt_refuses_wrong_bytes(self):
        with tempfile.TemporaryDirectory() as tmp:
            path=Path(tmp)/"a.mid"
            self.assertEqual(checked_midi(path,None,3),[])
            path.write_bytes(b"fake MIDI")
            with self.assertRaisesRegex(ValueError,"Unexpected"):
                checked_midi(path,None,3)
            with self.assertRaisesRegex(ValueError,"hash"):
                checked_midi(path,"0"*64,3)

    def test_seeded_unique_and_partition_oracle(self):
        rng=random.Random(194)
        for _ in range(200):
            def rows():
                return [note(t,t+.2,rng.choice((60,61,62)),rng.choice((40,42,71)))
                        for t in (rng.choice((0.,.05,.1,.15,.2,1.,1.05,1.1,8.))
                                  for _ in range(rng.randrange(25)))]
            a,b=rows(),rows()
            expected={}
            for i,n in enumerate(a):
                hits=[j for j,p in enumerate(b) if p["pitch"]==n["pitch"] and abs(p["on"]-n["on"])<=ONSET]
                if len(hits)==1:
                    p=b[hits[0]]
                    if sum(q["pitch"]==p["pitch"] and abs(q["on"]-p["on"])<=ONSET for q in a)==1:
                        expected[i]=hits[0]
            self.assertEqual(unique_pairs(a,b),expected)
            truth=[rng.choice((40,42,71)) for _ in range(30)]
            pred=[rng.choice((40,42,71)) for _ in truth]
            counts=Counter()
            for i in range(len(truth)):
                for j in range(i):
                    if truth[i]!=truth[j] and pred[i]==pred[j]:
                        counts["merge"]+=1
                    if truth[i]==truth[j] and pred[i]!=pred[j]:
                        counts["split"]+=1
            p=partition(truth,pred)
            self.assertEqual(p["merged_pairs"],counts["merge"])
            self.assertEqual(p["split_pairs"],counts["split"])


if __name__=="__main__":
    unittest.main()
