#!/usr/bin/env python3
"""Score both recognition engines against a frozen, locally retained §13.4 corpus.

This reader never runs an engine, downloads a source, adjusts a threshold,
or publishes results. It independently parses actual MIDI outputs and verifies
their exact bindings. External inference/permission/holdout declarations are
not proven by a prediction receipt.
"""
import argparse
from collections import defaultdict, deque
from fractions import Fraction
import io
import json
import math
from pathlib import Path
import re
import statistics
import struct

import dettato_eval as ev
import recognition_corpus_freeze as freeze

SCHEMA="pianino-recognition-quality-input-v1"
REPORT="pianino-recognition-quality-report-v1"
ARMS=(("basic-pitch","legacy"),("basic-pitch","rust"),("dettato","legacy"),("dettato","rust"))
MAX_MIDI=16*1024**2
MAX_EVENTS=1_000_000
MAX_NOTES=200_000
MEAN_LIMIT=.01
CLASS_LIMIT=.03
EPS=1e-12
require=freeze.require


def canonical(value):
    return json.dumps(value,sort_keys=True,separators=(",",":"),allow_nan=False)


def keys(value,expected):
    require(isinstance(value,dict) and set(value)==set(expected),"Unexpected receipt fields")


def read_regular(path,limit):
    require(path.is_file() and not path.is_symlink(),"Missing regular MIDI: "+path.name)
    with path.open("rb") as stream:
        data=stream.read(limit+1)
    require(0<len(data)<=limit,"MIDI exceeds size bound")
    return data


def smf_chunks(raw):
    """Check complete chunk geometry before passing bytes to the second parser."""
    require(len(raw)>=14 and raw[:8]==b"MThd\0\0\0\x06","Invalid MIDI header")
    fmt,count,ppq=struct.unpack_from(">HHH",raw,8)
    require(fmt in (0,1) and 1<=count<=256 and (fmt!=0 or count==1)
            and 1<=ppq<=32767,"Unsupported MIDI clock or track count")
    pos=14
    for _ in range(count):
        require(pos+8<=len(raw) and raw[pos:pos+4]==b"MTrk","Missing MIDI track")
        length=struct.unpack_from(">I",raw,pos+4)[0]
        require(length>0 and pos+8+length<=len(raw),"Truncated MIDI track")
        pos+=8+length
    require(pos==len(raw),"Trailing MIDI bytes")
    return fmt,count,ppq


def parse_midi(raw,seconds):
    """Real SMF0/1, exact tempo clock and FIFO per (port,channel,pitch).

    Reject shared note routes across tracks and conflicting tempos rather than
    guess an instrument/interval. Preserve duplicate attacks and zero-velocity
    note-offs; silence is an explicit separate result, not a parse failure.
    """
    import mido
    fmt,count,ppq=smf_chunks(raw)
    midi=mido.MidiFile(file=io.BytesIO(raw),clip=False)
    require((midi.type,len(midi.tracks),midi.ticks_per_beat)==(fmt,count,ppq),
            "Independent MIDI header differs")
    events=[]
    for track_id,track in enumerate(midi.tracks):
        tick,port=0,0
        require(track and track[-1].type=="end_of_track"
                and sum(m.type=="end_of_track" for m in track)==1,"Invalid End-of-Track")
        for index,msg in enumerate(track):
            require(type(msg.time) is int and 0<=msg.time<=0x0fffffff,"Invalid delta")
            tick+=msg.time
            require(tick<=0x7fffffff and len(events)<MAX_EVENTS,"MIDI event bound")
            if msg.type=="midi_port":
                port=msg.port
            events.append((tick,track_id,index,port,msg))
    events.sort(key=lambda row:row[:3])
    previous=0
    tempo=500000
    elapsed=Fraction(0)
    programs={}
    active=defaultdict(deque)
    owners={}
    tempos={}
    notes=[]
    for tick,track_id,_,port,msg in events:
        elapsed+=Fraction((tick-previous)*tempo,ppq*1_000_000)
        previous=tick
        require(elapsed<=Fraction(1801),"MIDI duration exceeds bound")
        if msg.type=="set_tempo":
            require(0<msg.tempo<=0xffffff and tempos.get(tick,msg.tempo)==msg.tempo,
                    "Conflicting tempo events")
            tempos[tick]=msg.tempo
            tempo=msg.tempo
        elif msg.type=="program_change":
            route=(port,msg.channel)
            require(owners.get(route,track_id)==track_id,"Ambiguous shared program route")
            programs[route]=msg.program
            owners[route]=track_id
        elif msg.type in ("note_on","note_off"):
            route=(port,msg.channel)
            require(owners.get(route,track_id)==track_id,"Ambiguous shared note route")
            owners[route]=track_id
            drum=msg.channel==9
            key=(*route,msg.note)
            if msg.type=="note_on" and msg.velocity:
                active[key].append((elapsed,msg.velocity,0 if drum else programs.get(route,0)))
            else:
                require(active[key],"Unpaired MIDI release")
                start,velocity,program=active[key].popleft()
                require(start<elapsed and float(elapsed)<=seconds+1/9600+EPS
                        and len(notes)<MAX_NOTES,"Invalid MIDI note clock/count")
                notes.append(ev.note(float(start),float(elapsed),msg.note,program,drum,velocity))
    require(not any(active.values()) and notes,"Incomplete or empty MIDI output")
    return notes


def pitch_only(rows):
    return [dict(n,program=0,drum=False) for n in rows]


def metrics(case,notes,engine):
    truth=case["truth"]
    # Basic Pitch has no instrument identity. Dettato retains existing
    # drum-aware pitch and GM metrics; raw pitch-only is also visible.
    a,b=pitch_only(truth),pitch_only(notes)
    score=ev.compare(a,b)
    if case["velocity_truth"]=="not-annotated":
        score["velocity_mae"]=None
    result=dict(pitch=score,notes=len(notes),truth_notes=len(truth),
                silence_false_attacks=len(notes) if "silence" in case["classes"] else None,
                seams=ev.seam_report(a,b,case["seconds"]))
    if engine=="dettato":
        result["drum_aware_pitch"]=ev.annotation_comparison(case,notes)
        result["gm"]=ev.annotation_comparison(case,notes,True)
        programs={}
        for drum,program in sorted({(n["drum"],n["program"]) for n in truth}):
            reference=[n for n in truth if (n["drum"],n["program"])==(drum,program)]
            predicted=[n for n in notes if (n["drum"],n["program"])==(drum,program)]
            programs[f"{int(drum)}:{program}"]=ev.compare(reference,predicted,True)["matched"]
        result["annotated_group_matches"]=programs
    return result


def compare_arm(rows,engine):
    channels=("pitch",) if engine=="basic-pitch" else ("pitch","drum_aware_pitch","gm")
    groups={}
    for label,cohort in [("all",rows)]+[(c,[r for r in rows if c in r["classes"]]) for c in freeze.CLASSES]:
        require(cohort,"Missing class in measured split: "+label)
        bound=MEAN_LIMIT if label=="all" else CLASS_LIMIT
        summary={}
        for kind in channels:
            for name in ("onset_f1","offset_f1"):
                old=statistics.mean(r["legacy"][kind][name] for r in cohort)
                new=statistics.mean(r["rust"][kind][name] for r in cohort)
                summary[f"{kind}.{name}"]=dict(legacy=old,rust=new,delta=new-old,
                    permitted_loss=bound,pass_nonregression=new+bound+EPS>=old)
        groups[label]=dict(cases=len(cohort),scores=summary)
    issues=[]
    for row in rows:
        a,b=row["legacy"],row["rust"]
        if a["silence_false_attacks"] is not None and b["silence_false_attacks"]>a["silence_false_attacks"]:
            issues.append(dict(case=row["id"],reason="additional-silence-attacks"))
        old,new=a["seams"],b["seams"]
        if (new["missing_near_attacks"]>old["missing_near_attacks"]
                or new["unmatched_near_attacks"]>old["unmatched_near_attacks"]
                or new["continuous_crossings"]<old["continuous_crossings"]):
            issues.append(dict(case=row["id"],reason="seam-regression"))
        if engine=="dettato":
            for key,n in a["annotated_group_matches"].items():
                if n>0 and b["annotated_group_matches"].get(key,0)==0:
                    issues.append(dict(case=row["id"],reason="lost-annotated-group",group=key))
    passed=not issues and all(v["pass_nonregression"] for group in groups.values() for v in group["scores"].values())
    worst=sorted(rows,key=lambda r:(r["rust"]["pitch"]["onset_f1"]-r["legacy"]["pitch"]["onset_f1"],r["id"]))[:5]
    return dict(groups=groups,issues=issues,nonregression_pass=passed,
                worst_pitch_onset=[dict(id=r["id"],legacy=r["legacy"]["pitch"]["onset_f1"],
                                    rust=r["rust"]["pitch"]["onset_f1"]) for r in worst])


def nonnegative_number(value):
    return type(value) in (int,float) and math.isfinite(value) and value>=0


def evaluate(manifest,receipt,prediction_manifest):
    frozen=freeze.freeze(manifest)
    freeze_raw,stored=freeze.read_json(receipt)
    require(canonical(frozen)==canonical(stored),"Frozen corpus changed")
    _,plan=freeze.read_json(manifest)
    pred_raw,pred=freeze.read_json(prediction_manifest)
    keys(pred,("schema","freeze_sha256","split","runs"))
    require(pred["schema"]==SCHEMA and pred["freeze_sha256"]==freeze.digest(freeze_raw)
            and pred["split"] in freeze.SPLITS,"Incorrect frozen corpus/split")
    split=pred["split"]
    bindings={r["id"]:r for r in frozen["cases"] if r["split"]==split}
    cases={r["id"]:dict(r,seconds=bindings[r["id"]]["frames"]/bindings[r["id"]]["rate"])
           for r in plan["cases"] if r["split"]==split}
    require(isinstance(pred["runs"],list) and len(pred["runs"])==4,"Both engines and versions required")
    root=prediction_manifest.parent
    result={}
    run_bindings=[]
    checked_files={}
    for run,arm in zip(pred["runs"],ARMS):
        keys(run,("engine","implementation","executable_sha256","model_sha256","cases"))
        require((run["engine"],run["implementation"])==arm
                and all(isinstance(run[k],str) and freeze.HASH.fullmatch(run[k])
                        and run[k]!="0"*64 for k in ("executable_sha256","model_sha256")),
                "Invalid arm or declared executable/model identity")
        engine,implementation=arm
        require(isinstance(run["cases"],list) and [r.get("id") for r in run["cases"]]==list(cases),
                "Missing, duplicate or reordered prediction case")
        base=root/engine/implementation
        require(not (root/engine).is_symlink() and base.is_dir() and not base.is_symlink(),
                "Expected isolated prediction directory")
        wanted_files=set()
        for row in run["cases"]:
            keys(row,("id","source_sha256","pcm_geometry_sha256","status","midi_sha256",
                      "wall_seconds","peak_rss_bytes","cache_bytes"))
            name=row["id"]
            pin=bindings[name]
            require(row["source_sha256"]==pin["wav_sha256"]
                    and row["pcm_geometry_sha256"]==pin["pcm_geometry_sha256"],"Wrong prediction source clock")
            require(nonnegative_number(row["wall_seconds"]) and row["wall_seconds"]>0
                    and type(row["peak_rss_bytes"]) is int and row["peak_rss_bytes"]>0
                    and type(row["cache_bytes"]) is int and row["cache_bytes"]>=0,"Missing resource measurements")
            path=base/(name+".mid")
            if row["status"]=="no-notes":
                require(row["midi_sha256"] is None and not path.exists() and not path.is_symlink(),
                        "No-notes receipt contains output")
                notes=[]
            else:
                require(row["status"]=="completed" and isinstance(row["midi_sha256"],str)
                        and freeze.HASH.fullmatch(row["midi_sha256"]),"Failed/incomplete engine result")
                data=read_regular(path,MAX_MIDI)
                require(freeze.digest(data)==row["midi_sha256"],"Prediction MIDI SHA mismatch")
                notes=parse_midi(data,cases[name]["seconds"])
                checked_files[path]=row["midi_sha256"]
                wanted_files.add(path.name)
            score=metrics(cases[name],notes,engine)
            score.update(midi_sha256=row["midi_sha256"],status=row["status"],
                         wall_seconds=row["wall_seconds"],peak_rss_bytes=row["peak_rss_bytes"],cache_bytes=row["cache_bytes"])
            result[engine,implementation,name]=score
        require({p.name for p in base.iterdir()}==wanted_files,"Unbound prediction files")
        run_bindings.append({k:run[k] for k in ("engine","implementation","executable_sha256","model_sha256")})
    # Detect changes between initial parse and final report; never mutate inputs.
    require(all(freeze.digest(read_regular(p,MAX_MIDI))==sha for p,sha in checked_files.items()),
            "Prediction changed during readback")
    require(freeze.read_json(prediction_manifest)[0]==pred_raw and freeze.read_json(receipt)[0]==freeze_raw
            and canonical(freeze.freeze(manifest))==canonical(frozen),"Input changed during readback")
    engines={}
    for engine in ("basic-pitch","dettato"):
        rows=[dict(id=name,classes=case["classes"],legacy=result[engine,"legacy",name],
                   rust=result[engine,"rust",name]) for name,case in cases.items()]
        engines[engine]=dict(rows=rows,**compare_arm(rows,engine))
    return dict(schema=REPORT,split=split,case_count=len(cases),runs=run_bindings,
                freeze_sha256=freeze.digest(freeze_raw),prediction_manifest_sha256=freeze.digest(pred_raw),
                engines=engines,all_nonregression_pass=all(v["nonregression_pass"] for v in engines.values()),
                mean_limit=MEAN_LIMIT,class_limit=CLASS_LIMIT,actual_midi_readback_verified=True,
                independent_inference_verified=False,independent_holdout_verified=False,
                resource_declarations_independently_measured=False,physical_listening_verified=False,
                production_accepted=False,release_accepted=False)


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest",type=Path,required=True)
    parser.add_argument("--receipt",type=Path,required=True)
    parser.add_argument("--predictions",type=Path,required=True)
    parser.add_argument("--report",type=Path,required=True)
    args=parser.parse_args()
    report=evaluate(args.manifest,args.receipt,args.predictions)
    with args.report.open("x",encoding="utf-8",newline="\n") as out:
        json.dump(report,out,ensure_ascii=False,indent=2,allow_nan=False)
        out.write("\n")
    print("RECOGNITION_QUALITY_READBACK_COMPLETE",report["split"],report["case_count"],
          "nonregression",report["all_nonregression_pass"],"release acceptance false")
    if not report["all_nonregression_pass"]:
        raise SystemExit(3)
