"""Independent LOCAL comparison; no model execution, download or quality admission."""
import argparse
import io
import json
import math
from pathlib import Path
from collections import defaultdict
from fractions import Fraction

import recognition_quality as q
import recognition_corpus_freeze as freeze
import transkun_local_pin as pin

C35 = "c93ead567b7360d22d45aea4da3d1199ad59de94"
ENGINES = ("basic-pitch", "dettato", "transkun-2.0.1-v2-no-ext")
require = freeze.require

def local_file(base, value):
    relative = Path(value)
    require(not relative.is_absolute() and ".." not in relative.parts, "Use local relative path")
    p = base / relative
    require(not p.is_symlink() and p.is_file(), "Missing local regular file")
    require(p.resolve().is_relative_to(base.resolve()), "File outside local evaluation folder")
    return p

def check_hash(raw, expected):
    require(isinstance(expected, str) and freeze.HASH.fullmatch(expected)
            and freeze.digest(raw) == expected, "Digest mismatch")

def pedal_intervals(raw, seconds):
    import mido
    q.smf_chunks(raw)
    midi = mido.MidiFile(file=io.BytesIO(raw), clip=False)
    events = []
    for ti, track in enumerate(midi.tracks):
        tick = port = 0
        for i, msg in enumerate(track):
            tick += msg.time
            if msg.type == "midi_port":
                port = msg.port
            if msg.type == "set_tempo" or (msg.type == "control_change" and msg.control == 64):
                events.append((tick, ti, i, port, msg))
    events.sort(key=lambda event: event[:3])
    tempo, prev, t = 500000, 0, Fraction(0)
    active, owners, tempos, rows = {}, {}, {}, []
    for tick, ti, _, port, msg in events:
        t += Fraction((tick-prev)*tempo, midi.ticks_per_beat*1_000_000)
        prev = tick
        if msg.type == "set_tempo":
            require(tempos.get(tick, msg.tempo) == msg.tempo, "Conflicting tempo")
            tempos[tick] = msg.tempo
            tempo = msg.tempo
            continue
        route = (port, msg.channel)
        require(owners.setdefault(route, ti) == ti, "Ambiguous pedal route")
        require(float(t) <= seconds + 1/9600, "Pedal outside source")
        if msg.value >= 64:
            active.setdefault(route,t)
        elif route in active:
            start = active.pop(route)
            require(start < t,"Zero-length pedal")
            rows.append([float(start),float(t)])
    require(not active,"Unreleased pedal")
    require(len(owners)<=1,"Ambiguous solo-piano pedal channels")
    return sorted(rows)

def pedal_score(truth, predictions):
    # Reuse independent matching path with a single artificial label for intervals.
    def rows(intervals):
        return [q.ev.note(a,b,60,0,False,64) for a,b in intervals]
    if not truth and not predictions:
        return {"truth":0,"predicted":0,"onset_f1":1.0,"offset_f1":1.0}
    if not truth or not predictions:
        return {"truth":len(truth),"predicted":len(predictions),"onset_f1":0.0,"offset_f1":0.0}
    score=q.ev.compare(rows(truth),rows(predictions))
    return {"truth":len(truth),"predicted":len(predictions),"onset_f1":score["onset_f1"],
            "offset_f1":score["offset_f1"]}

def evaluate(manifest, base, wheel_pin):
    require(manifest["schema"]=="pianino-transkun-local-comparison-v1","Wrong schema")
    require(manifest["c35"]==C35,"Wrong comparison source")
    require(wheel_pin["wheel_sha256"]==pin.SHA256,"Wrong Transkun wheel pin")
    require(wheel_pin["candidate"]==ENGINES[2],"Wrong model variant")
    for name in (pin.WEIGHT,pin.CONFIG):
        require(freeze.HASH.fullmatch(wheel_pin["members"][name]["sha256"]),
                "Missing checked packaged member digest")
    result=[]
    ids=set()
    for case in manifest["cases"]:
        require(case["id"] not in ids and freeze.TOKEN.fullmatch(case["id"]), "Duplicate/invalid case ID")
        ids.add(case["id"])
        require(case["permission"] in ("cc0-recording","public-domain-recording","user-provided"),
                "No explicit recording permission")
        require(case["annotation_convention"] in ("raw-key-release","score-aligned",
            "pedal-extended","unknown"),"Unknown reference convention")
        require(case["split"] in ("development","final"),"Unknown split")
        require("clean-piano" in case["classes"],"Not solo piano")
        require(not set(case["classes"]) & {"mixed-orchestra","drums","vocal-accompaniment"},"Mixed source")
        require(case["velocity_truth"] in ("annotation","not-annotated"),"Missing velocity convention")
        audio=local_file(base,case["file"])
        with audio.open("rb") as f:
            raw=f.read(64*1024*1024+1)
        require(len(raw)<=64*1024*1024,"Audio exceeds comparison limit")
        check_hash(raw,case["source_sha256"])
        import wave
        with wave.open(io.BytesIO(raw),"rb") as w:
            require(w.getsampwidth()==2 and w.getnchannels() in (1,2)
                    and w.getframerate()==44100 and w.getcomptype()=="NONE","Expected identical 44.1kHz PCM16 WAV")
            seconds=w.getnframes()/44100
            require(0<seconds<=128,"Unsupported duration")
            require(len(w.readframes(w.getnframes()))==w.getnframes()*w.getnchannels()*2,
                    "Truncated PCM")
        require(abs(seconds-case["seconds"])<1e-9,"Source clock mismatch")
        freeze.check_truth(case["truth"],seconds,case["classes"],case["velocity_truth"])
        truth_pedal=case["pedal_truth"]
        if truth_pedal is not None:
            require(isinstance(truth_pedal,list),"Invalid pedal annotation")
            previous=0
            for a,b in truth_pedal:
                require(all(type(x) in (float,int) and math.isfinite(x) for x in (a,b))
                        and previous<=a<b<=seconds,"Invalid pedal interval")
                previous=b
        require(set(case["predictions"])==set(ENGINES),"Missing candidate arm")
        measurements={}
        for engine in ENGINES:
            receipt=case["predictions"][engine]
            require(receipt["source_sha256"]==case["source_sha256"],"Different audio input")
            require(type(receipt["wall_seconds"]) in (int,float) and math.isfinite(receipt["wall_seconds"])
                    and receipt["wall_seconds"]>0,"Missing measured elapsed time")
            if engine==ENGINES[2]:
                require(receipt["device"]=="cpu" and receipt["wheel_sha256"]==pin.SHA256
                        and receipt["weight_sha256"]==wheel_pin["members"][pin.WEIGHT]["sha256"]
                        and receipt["config_sha256"]==wheel_pin["members"][pin.CONFIG]["sha256"],
                        "Wrong Transkun inference receipt")
                require(receipt["variant"]==ENGINES[2],"Wrong variant")
                require(receipt["weights_only"] is True,"Unsafe or unverified load")
                require(receipt["versions"].get("transkun")=="2.0.1" and receipt["versions"].get("torch")
                        and receipt["threads"] in range(1,9),"Missing local CPU provenance")
            else:
                require(receipt["candidate_sha"]==C35,"Wrong native candidate")
                require(freeze.HASH.fullmatch(receipt["model_sha256"])
                        and freeze.HASH.fullmatch(receipt["exe_sha256"]),"Missing native model/EXE binding")
            raw=q.read_regular(local_file(base,receipt["midi"]),q.MAX_MIDI)
            check_hash(raw,receipt["midi_sha256"])
            notes=q.parse_midi(raw,seconds)
            m=q.metrics(case,notes,engine)["pitch"]
            m["programs"] = sorted({(n["drum"],n["program"]) for n in notes})
            m["wall_seconds"]=receipt["wall_seconds"]
            # Score-aligned or pedal-extended offsets remain descriptive, never raw-key equivalence.
            m["raw_key_offset_comparable"]=case["annotation_convention"]=="raw-key-release"
            m["pedal"]=({"status":"not-annotated"} if truth_pedal is None else
                        pedal_score(truth_pedal,pedal_intervals(raw,seconds)))
            measurements[engine]=m
        result.append({"case":case["id"],"split":case["split"],
                       "annotation_convention":case["annotation_convention"],"measurements":measurements})
    require(result,"No compared samples")
    return {"schema":"pianino-transkun-local-report-v1","c35":C35,"candidate_admitted":False,
            "provenance":"Local hashes checked; external permission, run provenance and labels are declared",
            "cases":result}

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("manifest",type=Path)
    p.add_argument("wheel",type=Path)
    args=p.parse_args()
    _,manifest=freeze.read_json(args.manifest)
    print(json.dumps(evaluate(manifest,args.manifest.parent,pin.verify_wheel(args.wheel)),
                     ensure_ascii=False,indent=2,allow_nan=False))
if __name__=="__main__":
    main()
