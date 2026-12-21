import unittest
import dettato_recorded_midi_difference as p


def note(on,off,program=40,velocity=80,pitch=60):
    return p.ev.note(on/9600,off/9600,pitch,program,False,velocity)


class MidiDifferenceTests(unittest.TestCase):
    def test_multiplicity_and_order(self):
        a=[note(0,100),note(0,100),note(200,300)]
        b=[a[2],a[0],a[1]]
        result=p.compare_notes(a,b)
        self.assertTrue(result["interval_program_velocity"]["exact"])
        self.assertEqual(result["interval_program_velocity"]["matched"],3)
        result=p.compare_notes(a,b[:2])
        self.assertEqual(result["interval_program_velocity"]["missing"],1)
        self.assertEqual(result["interval_program_velocity"]["missing_rows"][0]["count"],1)

    def test_distinguishes_program_duration_velocity_and_attack_tick(self):
        a=[note(0,100),note(200,300),note(400,500),note(600,700)]
        b=[note(0,100,program=41),note(200,301),note(400,500,velocity=81),note(601,700)]
        result=p.compare_notes(a,b)
        self.assertEqual([result[k]["matched"] for k in
                         ("attack_tick","interval_ticks","interval_and_program","interval_program_velocity")],
                         [3,2,1,0])
        self.assertTrue(result["exact_note_count"])
        self.assertEqual(result["pitch_onset_metrics"]["onset_f1"],1.)

    def test_drum_is_not_same_as_pitched(self):
        a=[note(0,100)]
        b=[dict(a[0],drum=True)]
        self.assertFalse(p.compare_notes(a,b)["attack_tick"]["exact"])

    def test_exact_midi_gate_is_not_replaced_by_tolerance(self):
        a=[note(100,200)]
        b=[note(101,200)]
        result=p.compare_notes(a,b)
        self.assertEqual(result["pitch_onset_metrics"]["onset_f1"],1.)
        self.assertFalse(result["attack_tick"]["exact"])


if __name__=="__main__":
    unittest.main()
