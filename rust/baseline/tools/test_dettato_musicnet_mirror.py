"""Generated test pairs only; no network or model inference in unit tests."""
import copy
import hashlib
import io
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import wave

import dettato_musicnet_mirror as mirror
from dettato_eval import LOCK, SOURCE, REPLAY_MIN_NOTES


def pin(data):
    return len(data),hashlib.sha1(b"blob "+str(len(data)).encode()+b"\0"+data).hexdigest()


def fixture():
    audio=io.BytesIO()
    with wave.open(audio,"wb") as w:
        w.setparams((1,2,44100,0,"NONE","not compressed"))
        w.writeframes(b"\x01\x02"*44100*30)
    labels=("start_time,end_time,instrument,note,start_beat,end_beat,note_value\n"
            "100,441000,41,60,0,1,Quarter\n"
            "882000,1234800,43,64,1,1,Quarter\n").encode()
    return audio.getvalue(),labels


class FakeResponse(io.BytesIO):
    def __init__(self,data,url):
        super().__init__(data)
        self.url=url
        self.headers={"Content-Length":str(len(data))}
    def geturl(self):
        return self.url


class MusicNetMirrorTests(unittest.TestCase):
    def test_published_pins_and_budget(self):
        specs=mirror.member_specs()
        self.assertEqual(len(specs),6)
        self.assertLess(sum(r[3] for r in specs),mirror.TOTAL_MAX)
        self.assertTrue(all(len(r[4])==40 for r in specs))

    def test_roundtrip_and_source_proof(self):
        audio,labels=fixture()
        pins={"2382":(pin(audio),pin(labels))}
        class Opener:
            def open(self,req,timeout):
                return FakeResponse(audio if req.full_url.endswith(".wav") else labels,req.full_url)
        with tempfile.TemporaryDirectory() as tmp,patch.object(mirror,"PAIRS",pins),patch(
                "urllib.request.build_opener",return_value=Opener()):
            root=Path(tmp)/"source"; work=Path(tmp)/"work"
            mirror.stage(root,work)
            proof=mirror.checked_proof(root,work)
            self.assertEqual(len(proof["members"]),2)
            self.assertTrue(proof["source_proof"]["local_pairs_verified"])
            self.assertFalse(proof["official_archive_equivalence_verified"])
            self.assertEqual(proof["source_proof"]["recordings"][0]["windows"][0]["notes"],2)
            with (root/"test_data/2382.wav").open("r+b") as f:
                f.seek(44); f.write(b"\x99")
            with self.assertRaisesRegex(ValueError,"Git blob"):
                mirror.checked_proof(root,work)

    def test_transfer_refuses_wrong_pin_and_length(self):
        data=b"abc"
        class Opener:
            def open(self,req,timeout):
                return FakeResponse(data,req.full_url)
        with tempfile.TemporaryDirectory() as tmp,patch("urllib.request.build_opener",return_value=Opener()):
            root=Path(tmp); (root/"test_labels").mkdir()
            with self.assertRaisesRegex(ValueError,"Git blob"):
                mirror.download_member(root,("2382","test_labels","a.csv",3,"0"*40))
            with self.assertRaisesRegex(ValueError,"transfer length"):
                mirror.download_member(root,("2382","test_labels","b.csv",2,"0"*40))

    def test_url_restriction(self):
        self.assertTrue(mirror.allowed_url(mirror.BASE+"test_data/2382.wav"))
        self.assertFalse(mirror.allowed_url("https://raw.githubusercontent.com.evil/a"))
        self.assertFalse(mirror.allowed_url(mirror.BASE+"x?token=1"))
        self.assertFalse(mirror.allowed_url("https://example.com"))

    def test_separate_paths(self):
        with tempfile.TemporaryDirectory() as tmp:
            path=Path(tmp)/"a"
            with self.assertRaisesRegex(ValueError,"separate"):
                mirror.stage(path,path/"work")

    def test_replay_aggregation_and_rejections(self):
        def score(t,p,n,unknown=True):
            return dict(matched=t,predicted=p,reference=n,false_positive=p-t,missed=n-t,
                        velocity_mae=None if unknown else 1.0)
        corpus=[]; rows=[]
        for track,n,base,new in (("2382",2,1,2),("2416",8,4,5)):
            name=f"musicnet-{track}-0-1234800"
            case=dict(id=name,source_sha256="a"*64,seconds=28,kind="recorded",dataset="musicnet",truth=[{}]*n)
            corpus.append(case)
            variants=[dict(min_notes=m,policy="distinct-evidence-v1" if m==30 else "fixed-minimum",
                notes=n,source_pitch=score(n,n,n),source_program=score(new,n,n),
                upstream_program=score(new,n,n,False),quality=dict(identity_exact=True,accepted=False,
                    annotation=dict(drum_events_exact=True)),shared_neural_predictions=True,
                production_default_changed=False,midi_sha256="b"*64) for m in REPLAY_MIN_NOTES]
            rows.append(dict(case=name,kind="recorded",source_seconds=28,source_sha256="a"*64,
                midi_sha256="c"*64,measured=True,source_instrument_quality=dict(native=dict(program_metrics=score(base,n,n))),
                reference_truth=score(n,n,n),partition_replay=dict(schema="pianino-dettato-partition-replay-v2",
                    complete=True,variants=variants)))
        evaluation=dict(schema="pianino-dettato-long-evaluation-v1",model_lock_sha256=LOCK,
            original_source_commit=SOURCE,results=rows,partition_replay_requested=True,partition_replay_complete=True)
        r=mirror.aggregate_replay(corpus,evaluation)
        self.assertTrue(r["complete"])
        self.assertAlmostEqual(r["policies"][0]["source_program"]["micro"]["onset_f1"],.7)
        self.assertAlmostEqual(r["policies"][0]["source_program"]["recording_macro_f1"],.8125)
        self.assertFalse(r["policies"][0]["existing_candidate_gate_all"])
        self.assertFalse(r["promoted"])
        bad=copy.deepcopy(evaluation); bad["results"][0]["measured"]=False
        self.assertFalse(mirror.aggregate_replay(corpus,bad)["complete"])
        bad=copy.deepcopy(evaluation); bad["results"][0]["partition_replay"]["variants"].pop()
        with self.assertRaises(ValueError):
            mirror.aggregate_replay(corpus,bad)
        bad=copy.deepcopy(evaluation); bad["results"][0]["partition_replay"]["variants"][0]["notes"]=999
        with self.assertRaises(ValueError):
            mirror.aggregate_replay(corpus,bad)


if __name__=="__main__":
    unittest.main()
