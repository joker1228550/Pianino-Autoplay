"""Synthetic contract tests, no audio/music/model download."""
import hashlib
import base64
import io
import unittest
import zipfile
import mido

import transkun_local_pin as p
import transkun_compare_local as c

class PinTests(unittest.TestCase):
    def package(self, bad=False, extra=None):
        buf=io.BytesIO()
        with zipfile.ZipFile(buf,"w") as z:
            data={p.WEIGHT:b"mock-weight",p.CONFIG:b"mock-config","transkun/__init__.py":b"#mock"}
            rows=[]
            for name,content in data.items():
                z.writestr(name,content)
                h=base64.urlsafe_b64encode(hashlib.sha256(content).digest()).decode().rstrip("=")
                rows.append(f"{name},sha256={h},{len(content)+(bad and name==p.WEIGHT)}")
            z.writestr(p.RECORD,"\n".join(rows))
            if extra:
                z.writestr(extra,b"x")
        return zipfile.ZipFile(io.BytesIO(buf.getvalue()))
    def test_pin_members(self):
        with self.package() as z:
            self.assertEqual(p.verify_members(z)[p.WEIGHT]["sha256"],p.digest(b"mock-weight"))
    def test_record_tamper(self):
        with self.package(bad=True) as z:
            with self.assertRaises(ValueError): p.verify_members(z)
    def test_path_traversal(self):
        with self.package(extra="../escape") as z:
            with self.assertRaises(ValueError): p.verify_members(z)

class PedalTests(unittest.TestCase):
    def midi(self, release=True):
        m=mido.MidiFile(ticks_per_beat=480)
        t=mido.MidiTrack()
        m.tracks.append(t)
        t.append(mido.Message("control_change",control=64,value=127,time=480))
        t.append(mido.MetaMessage("set_tempo",tempo=1000000,time=480))
        if release:
            t.append(mido.Message("control_change",control=64,value=0,time=480))
        b=io.BytesIO()
        m.save(file=b)
        return b.getvalue()
    def test_tempo(self):
        self.assertEqual(c.pedal_intervals(self.midi(),3),[[0.5,2.0]])
    def test_unreleased(self):
        with self.assertRaises(ValueError): c.pedal_intervals(self.midi(False),3)
    def test_empty(self):
        self.assertEqual(c.pedal_score([],[])["offset_f1"],1)
        self.assertEqual(c.pedal_score([[0,1]],[])["offset_f1"],0)
    def test_score(self):
        self.assertEqual(c.pedal_score([[0.1,0.5]],[[0.1,0.5]])["offset_f1"],1)
        self.assertEqual(c.pedal_score([[0.1,0.5]],[[0.1,1]])["offset_f1"],0)
if __name__=="__main__":
    unittest.main()
