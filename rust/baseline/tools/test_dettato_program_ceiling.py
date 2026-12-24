import unittest
from dettato_program_ceiling import label_ceiling


def note(on, pitch, program):
    return dict(on=on,off=on+.2,pitch=pitch,program=program,drum=False,velocity=64)


class ProgramCeiling(unittest.TestCase):
    def test_label_vs_partition_with_fixed_pairs(self):
        truth=[note(0,60,40),note(1,62,40),note(2,64,42),note(3,65,42)]
        pred=[note(0,60,41),note(1,62,41),note(2,64,41),note(3,65,42)]
        r=label_ceiling(truth,pred)
        self.assertEqual((r["fixed_pairs"],r["correct_fixed_labels"],r["conditional_label_maximum"]),(4,1,3))
        self.assertEqual(r["residual_mixed_label_pairs"],1)
        self.assertEqual(r["recoverable_by_one_label_per_output"],2)
        self.assertEqual(r["unique"]["pairs"],4)

    def test_ties_and_unmatched_and_ambiguous_pairs(self):
        truth=[note(0,60,40),note(0,60,42),note(2,65,40)]
        pred=[note(0,60,41),note(0,60,41),note(3,65,41)]
        r=label_ceiling(truth,pred)
        self.assertEqual(r["fixed_pairs"],2)
        self.assertEqual(r["conditional_label_maximum"],1)
        self.assertEqual(r["output_programs"][0]["possible_labels"],[40,42])
        self.assertEqual(r["unique"]["pairs"],0)
        self.assertEqual(r["unmatched_truth"],1)
        self.assertEqual(r["unmatched_prediction"],1)
        self.assertEqual(label_ceiling([],pred)["conditional_label_maximum"],0)
        self.assertEqual(label_ceiling(truth,[])["unmatched_truth"],3)


if __name__=="__main__":
    unittest.main()
