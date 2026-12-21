"""Generated transport controls only, not a real music cohort or acceptance."""
import copy
import io
import json
from pathlib import Path
import tempfile
import unittest

import mido
import recognition_corpus_freeze as freeze
import recognition_quality as q
import test_recognition_corpus_freeze as fixtures


def midi_bytes(notes,ppq=480,tempo=500000):
    mid=mido.MidiFile(type=1,ticks_per_beat=ppq)
    conductor=mid.add_track()
    conductor.append(mido.MetaMessage("set_tempo",tempo=tempo))
    conductor.append(mido.MetaMessage("end_of_track"))
    for index,(key,rows) in enumerate(groups(notes).items()):
        drum,program=key
        track=mid.add_track()
        channel=9 if drum else (index if index<9 else index+1)
        track.append(mido.Message("program_change",channel=channel,program=program))
        events=[]
        for n in rows:
            begin=round(n["on"]*ppq*1_000_000/tempo)
            end=round(n["off"]*ppq*1_000_000/tempo)
            events.extend(((begin,1,n["pitch"],n["velocity"]),(end,0,n["pitch"],0)))
        previous=0
        for tick,attack,pitch,velocity in sorted(events):
            track.append(mido.Message("note_on" if attack else "note_off",channel=channel,
                                      note=pitch,velocity=velocity,time=tick-previous))
            previous=tick
        track.append(mido.MetaMessage("end_of_track"))
    output=io.BytesIO()
    mid.save(file=output)
    return output.getvalue()


def groups(notes):
    result={}
    for n in notes:
        result.setdefault((n["drum"],n["program"]),[]).append(n)
    return result


class QualityTests(unittest.TestCase):
    def setUp(self):
        # Reuse the frozen transport fixture construction without inheriting
        # its TestCase (no repeated test discovery).
        base=fixtures.FreezeTests("test_full_structure_and_cli_round_trip")
        base.setUp()
        self.addCleanup(base.doCleanups)
        self.base=base
        self.root=base.root
        self.receipt=self.root/"freeze.json"
        self.receipt.write_text(json.dumps(freeze.freeze(base.manifest)),encoding="utf-8")
        self.pred=self.root/"predictions.json"
        runs=[]
        for engine,implementation in q.ARMS:
            folder=self.root/engine/implementation
            folder.mkdir(parents=True)
            records=[]
            for case in base.cases[:15]:
                pin=next(p for p in freeze.read_json(self.receipt)[1]["cases"] if p["id"]==case["id"])
                raw=midi_bytes(case["truth"]) if case["truth"] else None
                if raw is not None:
                    (folder/(case["id"]+".mid")).write_bytes(raw)
                records.append(dict(id=case["id"],source_sha256=pin["wav_sha256"],
                                    pcm_geometry_sha256=pin["pcm_geometry_sha256"],
                                    status="completed" if raw else "no-notes",
                                    midi_sha256=freeze.digest(raw) if raw else None,
                                    wall_seconds=.5,peak_rss_bytes=1000,cache_bytes=0))
            runs.append(dict(engine=engine,implementation=implementation,
                             executable_sha256="a"*64,model_sha256="b"*64,cases=records))
        self.doc=dict(schema=q.SCHEMA,freeze_sha256=freeze.digest(self.receipt.read_bytes()),
                      split="development",runs=runs)
        self.save()

    def save(self):
        self.pred.write_text(json.dumps(self.doc),encoding="utf-8")

    def run_report(self):
        self.save()
        return q.evaluate(self.base.manifest,self.receipt,self.pred)

    def replace(self,arm,index,notes):
        row=self.doc["runs"][arm]["cases"][index]
        engine,implementation=q.ARMS[arm]
        raw=midi_bytes(notes)
        (self.root/engine/implementation/(row["id"]+".mid")).write_bytes(raw)
        row.update(status="completed",midi_sha256=freeze.digest(raw))

    def test_exact_both_engines_with_frozen_bytes(self):
        r=self.run_report()
        self.assertEqual(r["case_count"],15)
        self.assertTrue(r["all_nonregression_pass"])
        self.assertTrue(r["actual_midi_readback_verified"])
        self.assertFalse(r["independent_inference_verified"])
        self.assertFalse(r["release_accepted"])

    def test_gm_loss_without_pitch_loss_is_rejected(self):
        notes=[dict(n,program=71) for n in self.base.cases[0]["truth"]]
        self.replace(3,0,notes)
        r=self.run_report()
        self.assertFalse(r["all_nonregression_pass"])
        d=r["engines"]["dettato"]
        self.assertEqual(d["rows"][0]["rust"]["pitch"]["onset_f1"],1)
        self.assertEqual(d["rows"][0]["rust"]["gm"]["onset_f1"],0)
        self.assertTrue(any(x["reason"]=="lost-annotated-group" for x in d["issues"]))

    def test_silence_and_seam_regression(self):
        self.replace(1,9,[dict(on=.1,off=.2,pitch=60,program=0,drum=False,velocity=64)])
        self.replace(1,10,self.base.cases[10]["truth"][:1])
        r=self.run_report()
        self.assertFalse(r["all_nonregression_pass"])
        self.assertEqual({x["reason"] for x in r["engines"]["basic-pitch"]["issues"]},
                         {"additional-silence-attacks","seam-regression"})

    def test_wrong_pcm_missing_case_and_declared_failure(self):
        original=copy.deepcopy(self.doc)
        self.doc["runs"][0]["cases"][0]["pcm_geometry_sha256"]="c"*64
        with self.assertRaises(ValueError):
            self.run_report()
        self.doc=copy.deepcopy(original)
        self.doc["runs"][1]["cases"].pop()
        with self.assertRaises(ValueError):
            self.run_report()
        self.doc=original
        self.doc["runs"][2]["cases"][0]["status"]="timeout"
        with self.assertRaises(ValueError):
            self.run_report()

    def test_tampered_midi_and_extra_output(self):
        path=self.root/"basic-pitch"/"legacy"/"case-00.mid"
        original=path.read_bytes()
        path.write_bytes(original+b"extra")
        with self.assertRaises(ValueError):
            self.run_report()
        path.write_bytes(original)
        (path.parent/"unbound.mid").write_bytes(original)
        with self.assertRaises(ValueError):
            self.run_report()


class ParserTests(unittest.TestCase):
    def test_tempo_and_duplicate_fifo(self):
        n=dict(on=.1,off=.3,pitch=60,program=40,drum=False,velocity=64)
        notes=q.parse_midi(midi_bytes([n,n],ppq=960,tempo=400000),1)
        self.assertEqual(len(notes),2)
        self.assertEqual(notes[0],n)
        self.assertEqual(notes[1],n)

    def test_truncated_or_trailing_file(self):
        raw=midi_bytes([dict(on=.1,off=.2,pitch=60,program=0,drum=False,velocity=64)])
        for data in (raw[:-1],raw+b"extra"):
            with self.assertRaises(ValueError):
                q.parse_midi(data,1)


if __name__=="__main__":
    unittest.main()
