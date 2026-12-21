import unittest
import dettato_reference_repeat as p


class ReferenceRepeatTests(unittest.TestCase):
    def test_multiset_does_not_collapse_duplicates_or_tolerate_one_tick(self):
        n=p.ev.note(1.,2.,60,40)
        a=p.notes_counter([n,n],20.,44100)
        b=p.notes_counter([n,dict(n,off=2.+1/9600)],20.,44100)
        self.assertNotEqual(p.fingerprint(a),p.fingerprint(b))
        d=p.note_delta(a,b)
        self.assertEqual((d["common"],d["removed"],d["added"]),(1,1,1))
        self.assertFalse(d["equal"])

    def test_order_only_is_exact_multiset(self):
        a=p.ev.note(1.,2.,60,40)
        b=p.ev.note(3.,4.,61,41)
        self.assertEqual(p.fingerprint(p.notes_counter([a,b],20.,44100)),
                         p.fingerprint(p.notes_counter([b,a],20.,44100)))

    def test_refuses_invalid_reference_events(self):
        n=p.ev.note(1.,2.,60,40)
        for value in (dict(n,on=float("nan")),dict(n,off=30.),dict(n,program=128),dict(n,drum=0)):
            with self.assertRaises(ValueError):
                p.notes_counter([value],20.,44100)

    def test_reference_metrics_do_not_follow_note_count_alone(self):
        n=p.ev.note(1.,2.,60,40)
        a=p.notes_counter([n],20.,44100)
        b=p.notes_counter([dict(n,program=41)],20.,44100)
        self.assertFalse(p.note_delta(a,b)["equal"])


if __name__=="__main__":
    unittest.main()
