"""Independent canonical SMF fixtures for baseline FIFO conflict readback."""
import copy
import json
from pathlib import Path
import tempfile
import unittest
import dettato_eval as ev
import dettato_pairing_witness as p
from test_dettato_instrument_scope import smf


class WitnessTests(unittest.TestCase):
    def setUp(self):
        self.notes=[ev.note(.25,1.5,60,68,velocity=80),ev.note(.5,1.,60,68,velocity=90)]
        self.midi=smf(self.notes,17.)
        self.witness=dict(instrument_scope_pairing=p.WITNESS,drum=False,program=68,pitch=60,
                          first=[2400,14400,80],second=[4800,9600,90])
        self.receipt=dict(status="refused",reason="midi-pairing-ambiguity",source_decisions=0,
                          identity_preserved=False,midi_hex=None,lineage=[])

    def test_nested_pair_valid_but_raw_identity_not_recoverable(self):
        r=p.validate(self.witness,self.receipt,self.midi,17.)
        self.assertTrue(r["observed"])
        self.assertTrue(r["attack_and_release_multisets_verified"])
        self.assertFalse(r["raw_owner_identity_recovered"])
        self.assertFalse(r["accepted"])

    def test_missing_witness_not_invented(self):
        r=p.validate(None,self.receipt,self.midi,17.)
        self.assertFalse(r["observed"])

    def test_wrong_pitch_program_or_velocity(self):
        for field,v in (("pitch",61),("program",69),("first",[2400,14400,81])):
            with self.subTest(field=field),self.assertRaises(ValueError):
                p.validate(dict(self.witness,**{field:v}),self.receipt,self.midi,17.)

    def test_wrong_release(self):
        with self.assertRaises(ValueError):
            p.validate(dict(self.witness,first=[2400,14401,80]),self.receipt,self.midi,17.)

    def test_nonconflicting_pair(self):
        with self.assertRaises(ValueError):
            p.validate(dict(self.witness,first=[2400,9600,80],second=[4800,14400,90]),
                       self.receipt,self.midi,17.)

    def test_equal_attacks_do_not_prove_order(self):
        with self.assertRaises(ValueError):
            p.validate(dict(self.witness,second=[2400,9600,80]),self.receipt,self.midi,17.)

    def test_wrong_refusal_or_post_decision(self):
        for change in (dict(status="candidate"),dict(source_decisions=1),
                       dict(source_decisions=False),dict(reason="mixed-tuning-ratios")):
            with self.subTest(change=change),self.assertRaises(ValueError):
                p.validate(self.witness,dict(self.receipt,**change),self.midi,17.)

    def test_duplicate_witness(self):
        with tempfile.TemporaryDirectory() as temp:
            path=Path(temp)/"native.txt"
            row=json.dumps(self.witness)
            path.write_text(row+"\n",encoding="utf-8")
            self.assertEqual(p.extract(path),self.witness)
            path.write_text(row+"\n"+row+"\n",encoding="utf-8")
            with self.assertRaises(ValueError):
                p.extract(path)


if __name__=="__main__":
    unittest.main()
