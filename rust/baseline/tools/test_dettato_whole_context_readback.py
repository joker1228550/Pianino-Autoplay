import unittest
import dettato_whole_context_readback as p


class ReadbackTests(unittest.TestCase):
    def test_exact_metric_difference_and_schema(self):
        self.assertEqual(p.differences({"a":{"b":1.}},{"a":{"b":1.}}),[])
        self.assertEqual(p.differences({"a":{"b":1.}},{"a":{"b":1.00000001}}),
                         [{"field":"a.b","previous":1.,"fresh":1.00000001}])
        with self.assertRaises(ValueError):
            p.differences({"a":1},{"b":1})

    def test_seam_loss_and_recovery_are_separate(self):
        truth=[p.ev.note(15.9,16.2,60,40),p.ev.note(16.2,16.4,61,40)]
        case=dict(truth=truth,seconds=20.)
        a=[truth[0]]
        b=[p.ev.note(15.9,15.99,60,40),truth[1]]
        row,=p.witness(case,a,b)
        self.assertEqual(row["lost_continuous_truth"],[0])
        self.assertEqual(row["recovered_near_truth"],[1])
        self.assertEqual(row["recovered_continuous_truth"],[])

    def test_program_loss_keeps_pitch_match(self):
        truth=[p.ev.note(1.,2.,60,40)]
        case=dict(truth=truth)
        new=[dict(truth[0],program=41)]
        row,=p.program_rows(case,truth,new)
        self.assertEqual(row["baseline_matched"],1)
        self.assertEqual(row["candidate_matched"],0)
        self.assertEqual(p.whole.lost_groups(case,truth,new),[{"drum":False,"program":40}])

    def test_same_attack_multiplicity_not_silently_collapsed(self):
        truth=[p.ev.note(1.,2.,60,40)]*2
        row,=p.program_rows(dict(truth=truth),truth,truth[:1])
        self.assertEqual((row["truth"],row["baseline_matched"],row["candidate_matched"]),(2,2,1))


if __name__=="__main__":
    unittest.main()
