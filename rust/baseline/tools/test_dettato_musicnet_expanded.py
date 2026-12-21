import unittest
import dettato_musicnet_expanded as p


class ExpandedTests(unittest.TestCase):
    def test_fixed_plan_30_windows_10_groups(self):
        plan,_=p.load_plan()
        self.assertEqual(len(plan["recordings"]),10)
        self.assertEqual(sum(len(r["windows"]) for r in plan["recordings"]),30)
        self.assertEqual(sum(w["notes"] for r in plan["recordings"] for w in r["windows"]),6214)
        self.assertEqual(plan["role"],"development-only")
        self.assertEqual(plan["model_training_exposure"],"unverified")

    def test_monophonic_source_and_exact_multiplicity(self):
        w=dict(first=100,last=200,notes=2,programs=[40])
        events=[(100,150,40,60),(150,200,40,60),(200,220,40,62)]
        result=p.clean_notes(events,w,220)
        self.assertEqual(len(result),2)
        self.assertEqual(result[0]["on"],0)
        self.assertEqual(result[1]["off"],100/p.RATE)
        self.assertEqual([n["velocity"] for n in result],[64,64])

    def test_wrong_boundary_count_and_program_refused(self):
        w=dict(first=100,last=200,notes=1,programs=[40])
        for events in ([(99,150,40,60)],[(150,201,40,60)],[(100,150,42,60)],[]):
            with self.assertRaises(ValueError):
                p.clean_notes(events,w,220)

if __name__=="__main__":
    unittest.main()
