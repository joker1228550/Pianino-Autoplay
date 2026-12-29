"""Only synthetic isolated note events; no model or audio."""
import itertools
import random
import unittest
import transkun_onset_hybrid_local as h

def note(a,b,p=60,program=0,drum=False,v=64):
    return h.q.ev.note(a,b,p,program,drum,v)

class HybridTests(unittest.TestCase):
    def test_unique_preserves_every_non_onset_field(self):
        old=[note(.1,.25,v=82),note(.4,.5,program=1,v=93)]
        alt=[note(.11,.19,v=12),note(.39,.8,program=1,v=7)]
        out,counts=h.hybrid(old,alt)
        self.assertEqual(counts["mutually_unique"],2)
        self.assertEqual(counts["changed"],2)
        self.assertEqual(out,[dict(old[0],on=.11),dict(old[1],on=.39)])
        self.assertEqual(old[0]["on"],.1)
    def test_wrong_instrument_and_ambiguity(self):
        old=[note(.1,.3),note(.13,.2),note(.7,.9,program=7)]
        alt=[note(.115,.4),note(.71,.8,program=0)]
        out,counts=h.hybrid(old,alt)
        self.assertEqual(out,old)
        self.assertEqual(counts["mutually_unique"],0)
    def test_invalid_new_onset(self):
        old=[note(.1,.11)]
        out,counts=h.hybrid(old,[note(.12,.2)])
        self.assertEqual(out,old)
        self.assertEqual(counts["invalid_new_onset"],1)
    def test_group_rejected_on_new_overlap_including_other_change(self):
        old=[note(.1,.29),note(.3,.5),note(.6,.8)]
        out,counts=h.hybrid(old,[note(.11,.2),note(.28,.4),note(.61,.7)])
        self.assertEqual(out,old)
        self.assertEqual(counts["guard_rejected_changes"],3)
        self.assertEqual(counts["guard_rejected_groups"],1)
    def test_nonadjacent_overlap_detected(self):
        old=[note(.1,.48),note(.2,.3),note(.5,.8)]
        new=[dict(old[0]),dict(old[1]),dict(old[2],on=.47)]
        self.assertFalse(h.group_guard(old,new,[0,1,2]))
    def test_existing_overlap_is_not_new_overlap(self):
        old=[note(.1,.4),note(.3,.5)]
        out,counts=h.hybrid(old,[note(.11,.2),note(.29,.4)])
        self.assertEqual(counts["changed"],2)
    def test_exact_tolerance_subtraction(self):
        self.assertEqual(h.unique_near([(h.q.ev.ONSET,0)],0),0)
        self.assertIsNone(h.unique_near([(h.q.ev.ONSET+1e-10,0)],0))
    def test_order_and_tie(self):
        old=[note(.1,.4),note(.2,.5)]
        self.assertFalse(h.group_guard(old,[dict(old[0],on=.21),dict(old[1])],[0,1]))
        self.assertFalse(h.group_guard(old,[dict(old[0],on=.2),dict(old[1])],[0,1]))
    def test_aggregate_receipt_and_negative_binding(self):
        import test_transkun_local as fixture
        import json
        f=fixture.ReceiptTests("test_three_arms_no_admission")
        f.setUp()
        try:
            report=h.evaluate(f.manifest,f.base,f.pin)
            row=report["results"][0]
            self.assertEqual(row["counts"]["mutually_unique"],1)
            self.assertEqual(row["counts"]["changed"],0)
            self.assertEqual(row["hybrid"]["onset_f1"],1)
            self.assertFalse(report["candidate_admitted"])
            self.assertFalse(report["midi_written"])
            self.assertNotIn('"pitch":',json.dumps(report))
            f.manifest["cases"][0]["predictions"][h.c.ENGINES[2]]["source_sha256"]="0"*64
            with self.assertRaises(ValueError):
                h.evaluate(f.manifest,f.base,f.pin)
        finally:
            f.doCleanups()
    def test_linear_guard_matches_literal_all_pairs(self):
        random.seed(421)
        for _ in range(1000):
            old=[]
            for i in range(9):
                a=random.randint(0,20)/20
                b=a+random.randint(1,10)/20
                old.append(note(a,b))
            proposed=[dict(n,on=max(0,min(n["off"]-.001,n["on"]+random.randint(-4,4)/20))) for n in old]
            order=sorted(range(len(old)),key=lambda i:(old[i]["on"],old[i]["off"],i))
            literal=not any((proposed[v]["on"]<=proposed[u]["on"] and old[v]["on"]>old[u]["on"])
                or (old[u]["off"]<=old[v]["on"] and proposed[u]["off"]>proposed[v]["on"])
                for u,v in itertools.combinations(order,2))
            self.assertEqual(h.group_guard(old,proposed,order),literal)

if __name__=="__main__":
    unittest.main()
