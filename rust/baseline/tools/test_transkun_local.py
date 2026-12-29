"""Synthetic contract tests, no audio/music/model download."""
import hashlib
import base64
import io
import unittest
import copy
from pathlib import Path
import tempfile
import wave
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
class ReceiptTests(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.base=Path(self.tmp.name)
        # Silence PCM and one synthetic test event exercise bytes and contracts,
        # not model quality or a real rendition.
        with wave.open(str(self.base/"fixture.wav"),"wb") as w:
            w.setnchannels(1)
            w.setsampwidth(2)
            w.setframerate(44100)
            w.writeframes(b"\\0" * 88200)
        m=mido.MidiFile(ticks_per_beat=480)
        t=mido.MidiTrack()
        m.tracks.append(t)
        t.append(mido.Message("note_on",note=60,velocity=64,time=96))
        t.append(mido.Message("note_off",note=60,velocity=0,time=384))
        m.save(self.base/"fixture.mid")
        sha=p.digest((self.base/"fixture.wav").read_bytes())
        msh=p.digest((self.base/"fixture.mid").read_bytes())
        self.pin={"candidate":c.ENGINES[2],"wheel_sha256":p.SHA256,
                  "members":{p.WEIGHT:{"sha256":"1"*64},p.CONFIG:{"sha256":"2"*64}}}
        receipts={}
        for engine in c.ENGINES:
            receipt={"source_sha256":sha,"midi":"fixture.mid","midi_sha256":msh,"wall_seconds":1}
            if engine==c.ENGINES[2]:
                receipt.update(device="cpu",wheel_sha256=p.SHA256,weight_sha256="1"*64,
                               config_sha256="2"*64,variant=engine,weights_only=True,
                               versions={"transkun":"2.0.1","torch":"2.6.0+cpu"},threads=1)
            else:
                receipt.update(candidate_sha=c.C35,model_sha256="3"*64,exe_sha256="4"*64)
            receipts[engine]=receipt
        case={"id":"synthetic-contract","classes":["clean-piano"],"seconds":1,
              "file":"fixture.wav","source_sha256":sha,"permission":"user-provided",
              "annotation_convention":"raw-key-release","split":"development",
              "velocity_truth":"annotation","truth":[{"on":0.1,"off":0.5,"pitch":60,
                    "velocity":64,"drum":False,"program":0}],"pedal_truth":None,
              "predictions":receipts}
        self.manifest={"schema":"pianino-transkun-local-comparison-v1","c35":c.C35,"cases":[case]}
    def check(self):
        return c.evaluate(self.manifest,self.base,self.pin)
    def test_three_arms_no_admission(self):
        result=self.check()
        self.assertFalse(result["candidate_admitted"])
        for score in result["cases"][0]["measurements"].values():
            self.assertEqual(score["onset_f1"],1)
            self.assertEqual(score["offset_f1"],1)
            self.assertEqual(score["pedal"],{"status":"not-annotated"})
    def test_wrong_source(self):
        self.manifest["cases"][0]["predictions"][c.ENGINES[0]]["source_sha256"]="0"*64
        with self.assertRaises(ValueError): self.check()
    def test_wrong_model(self):
        self.manifest["cases"][0]["predictions"][c.ENGINES[2]]["weight_sha256"]="0"*64
        with self.assertRaises(ValueError): self.check()
    def test_wrong_midi(self):
        self.manifest["cases"][0]["predictions"][c.ENGINES[1]]["midi_sha256"]="0"*64
        with self.assertRaises(ValueError): self.check()
    def test_missing_arm(self):
        del self.manifest["cases"][0]["predictions"][c.ENGINES[1]]
        with self.assertRaises(ValueError): self.check()

if __name__=="__main__":
    unittest.main()
