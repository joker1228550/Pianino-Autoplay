import unittest
from dettato_partition_readback import explain


def note(pitch,program,on):
    return dict(pitch=pitch,program=program,drum=False,on=on,off=on+.25,velocity=80)


class PartitionReadbackTests(unittest.TestCase):
    def test_upstream_agreement_cannot_hide_wrong_annotation_partition(self):
        truth=[note(60,0,0.),note(64,71,.5)]
        collapsed=[note(60,80,0.),note(64,80,.5)]
        q,r=explain(truth,collapsed,collapsed,collapsed)
        self.assertFalse(q["accepted"])
        self.assertEqual(r["candidate_upstream_program_f1"],1.)
        self.assertEqual(r["candidate_annotation_program_f1"],0.)
        self.assertIn("annotation_partition_not_exact",r["reasons"])

    def test_probe_identity_must_preserve_musical_events(self):
        truth=[note(60,0,0.)]
        with self.assertRaises(ValueError):
            explain(truth,truth,truth,[note(61,0,0.)])


if __name__=="__main__":
    unittest.main()
