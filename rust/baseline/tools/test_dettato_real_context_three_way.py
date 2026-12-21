import unittest
from collections import Counter
import dettato_real_context_three_way as p


def row(n,f,c,state):
    return dict(on=.1,pitch=60,segment=1,native=n,whole_source=f,same_context=c,state=state)


class ThreeWayTests(unittest.TestCase):
    def test_legacy_matches_neither_distinguishes_two_equal_from_all_different(self):
        self.assertEqual(p.classify(row(40,41,41,"matches-neither")),"whole-equals-context-only")
        self.assertEqual(p.classify(row(40,41,42,"matches-neither")),"all-three-different")

    def test_all_equality_partitions_and_unmatched(self):
        inputs=[(40,40,40,"matches-both"),(40,41,40,"full-disagreement-reproduced-by-context"),
                (40,40,41,"matches-full-only"),(40,41,41,"matches-neither"),
                (40,41,42,"matches-neither"),(40,None,None,"unmatched-whole-source"),
                (40,None,40,"unmatched-whole-source"),(40,40,None,"unmatched-context")]
        self.assertEqual(len({p.classify(row(*x)) for x in inputs}),8)

    def test_scope_balance_and_false_gate(self):
        rows=[row(40,41,41,"matches-neither"),row(40,41,42,"matches-neither"),
              row(40,41,40,"full-disagreement-reproduced-by-context")]
        scope=dict(rows=rows,states=dict(Counter(x["state"] for x in rows)),
                   whole_source_mapping_previous=True,whole_source_inference_repeated=False,
                   context_release_stitch_verified=False,automatic_program_relabeling=False,
                   mapping="existing-greedy-onset-matching")
        result=p.summarize(scope)
        self.assertEqual(result["residual_context_disagreement"],2)
        self.assertFalse(result["annotation_truth_used"])
        for k,v in (("states",{}),("automatic_program_relabeling",True),
                    ("whole_source_inference_repeated",True)):
            with self.assertRaises(ValueError):
                p.summarize(dict(scope,**{k:v}))

    def test_reject_forged_states_and_programs(self):
        for value in (row(40,41,41,"matches-both"),row(True,41,41,"matches-neither"),
                      row(40,128,41,"matches-neither")):
            with self.assertRaises(ValueError):
                p.classify(value)


if __name__=="__main__":
    unittest.main()
