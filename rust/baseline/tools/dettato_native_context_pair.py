#!/usr/bin/env python3
"""Full T18 real development cohort: actual native paired pass, fresh original reference.

Frozen 30 fragments, exact model/source/annotation identities, ordinary and
whole-context inference over one immutable PCM snapshot. This is NOT an
independent holdout or final musical acceptance.
"""
import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import wave

import dettato_eval as ev
import dettato_instrument_scope as scope
import dettato_musicnet_expanded as expanded
import dettato_whole_context as whole
from dettato_musicnet_verified import bounded_read
from dettato_context_labels import geometry, labels

require=ev.require
SCHEMA="pianino-native-context-label-pair-v1"


def preflight(host):
    env=scope.clean_environment(os.environ)
    with tempfile.TemporaryDirectory() as directory:
        folder=Path(directory)
        wav=folder/"too-long.wav"
        with wave.open(str(wav),"wb") as f:
            f.setparams((1,2,8000,0,"NONE","not compressed"))
            f.writeframes(b"\0\0"*(24*8000+1))
        target=folder/"output.mid"
        args=[str(host),"--dettato-native-context-labels",str(folder/"absent"),str(wav),str(target)]
        r=subprocess.run(args,capture_output=True,text=True,encoding="utf-8",errors="replace",env=env,timeout=20)
        require(r.returncode!=0 and "24 секунд" in r.stderr and not target.exists(),"Bound refusal changed")
        target.write_bytes(b"foreign")
        r=subprocess.run(args,capture_output=True,text=True,encoding="utf-8",errors="replace",env=env,timeout=20)
        require(r.returncode!=0 and target.read_bytes()==b"foreign","Foreign output changed")
        target.unlink()
        flag=folder/"cancel"
        flag.touch()
        r=subprocess.run(args+["--cancel-file",str(flag)],capture_output=True,text=True,encoding="utf-8",errors="replace",env=env,timeout=20)
        require(r.returncode==130 and json.loads(r.stdout)=={"status":"cancelled"} and not r.stderr
                and not target.exists() and not target.with_name("output.mid.partial").exists(),"Cancellation publication changed")
    print("NATIVE_CONTEXT_PAIR_PREFLIGHT_PASS",flush=True)


def parse_pair(log,frames,rate):
    require(log.is_file() and log.stat().st_size<=8*1024*1024,"Invalid paired native log")
    rows=[json.loads(line) for line in log.read_text(encoding="utf-8").splitlines()
          if line.startswith("{")]
    receipts=[r for r in rows if r.get("context_pair")=="native-v1"]
    require(len(receipts)==1,"Missing native PCM/graph pair")
    row=receipts[0]
    require(row["source_frames"]==frames and row["source_rate"]==rate and row["model_loads"]==1
            and len(bytes.fromhex(row["pcm_sha256"]))==32,"Wrong source clock")
    wanted=[dict(core=[start,min(start+16*rate,frames)],
                 context=[max(0,start-4*rate),min(start+20*rate,frames)]) for start in range(0,frames,16*rate)]
    require(row["ordinary_geometry"]==wanted and row["whole_geometry"]==[dict(core=[0,frames],context=[0,frames])],
            "Wrong inference ownership")
    progress=[r for r in rows if r.get("context_pair_progress")=="v1"]
    require([r["segment"] for r in progress if not r["whole"] and r["stage"]=="ChunkComplete"]==list(range(1,len(wanted)+1))
            and [r["segment"] for r in progress if r["whole"] and r["stage"]=="ChunkComplete"]==[1]
            and not any(r["stage"]=="ChunkRestored" for r in progress),"Incomplete real inference")
    blobs=[]
    for key in ("baseline_hex","donor_hex"):
        require(type(row[key]) is str and 0<len(row[key])<=1024*1024,"Bounded native MIDI proof")
        blobs.append(bytes.fromhex(row.pop(key)))
    return row,*blobs


def score_case(case,baseline,candidate,donor,reference,receipt):
    require(geometry(baseline)==geometry(candidate),"Original exact note geometry changed")
    changed=len(baseline)-sum((labels(baseline)&labels(candidate)).values())
    require(receipt["status"]=="completed" and receipt["engine"]=="dettato-native-context-labels-v1"
            and receipt["notes"]==len(baseline)==len(candidate) and receipt["changed"]==changed
            and receipt["geometry_exact"] is True
            and sum(receipt[k] for k in ("matched","unmatched","ambiguous","offset_rejected"))
            ==sum(not r["drum"] for r in baseline),"Actual native label receipt mismatch")
    a=whole.scores(case,baseline,reference)
    b=whole.scores(case,candidate,reference)
    w=whole.scores(case,donor,reference)
    return a,b,w


def run(root,work,host,source,prior_folder,full,track):
    stage,cases=expanded.check_stage(root,work,full)
    require([r["track"] for r in stage["records"]]==[track],"Wrong frozen shard")
    evidence=work/"evidence"
    old,old_sha=bounded_read(prior_folder/"long-evaluation.json")
    prev,prev_sha=bounded_read(prior_folder/"expanded-measurement.json")
    require(old["original_source_commit"]==ev.SOURCE and old["model_lock_sha256"]==ev.LOCK
            and prev["stage"]==stage and prev["evaluation_sha256"]==old_sha and prev["measurement_complete"] is True,
            "Wrong retained original measurement")
    require([c["id"] for c in cases]==[x["case"] for x in old["results"]]==[x["id"] for x in prev["rows"]],
            "Changed cohort order")
    models=ev.verify_models(work/"models")
    host_sha=ev.digest(host)
    rows=[]
    for case,past,proof in zip(cases,old["results"],prev["rows"],strict=True):
        name=case["id"]
        source_wav=work/"corpus"/case["file"]
        prior_midi=prior_folder/(name+".long.mid")
        require(past["measured"] is True and ev.digest(prior_midi)==past["midi_sha256"]==proof["native_midi_sha256"]
                and ev.digest(source_wav)==case["source_sha256"]==past["source_sha256"],"Changed original sources")
        env=scope.clean_environment(os.environ)
        rr,_=ev.measured([sys.executable,Path(ev.__file__).resolve(),"reference-child","--work",work,
                         "--source",source,"--case",name],evidence,name+".pair-reference",1200,env)
        whole.successful(rr,name,evidence/(name+".pair-reference.stderr.txt"))
        reference=ev.read_json(evidence/(name+".reference.json"))
        require(reference["source_commit"]==ev.SOURCE and reference["input_sha256"]==case["source_sha256"],
                "Wrong original reference")
        out=evidence/(name+".pair.mid")
        nr,stdout=ev.measured([host,"--dettato-native-context-labels",work/"models",source_wav,out],
                              evidence,name+".pair-native",2400,env)
        whole.successful(nr,name,evidence/(name+".pair-native.stderr.txt"))
        receipt=json.loads(stdout)
        with wave.open(str(source_wav),"rb") as f:
            frames,rate=f.getnframes(),f.getframerate()
        pair,a,w=parse_pair(evidence/(name+".pair-native.stderr.txt"),frames,rate)
        # Store the actual in-process baseline and donor for independent reading.
        for suffix,data in ((".baseline.mid",a),(".donor.mid",w)):
            with (evidence/(name+suffix)).open("xb") as file:
                file.write(data)
        inspect=lambda data: ev.inspect_native_smf(data,case["seconds"])["notes"]
        baseline,candidate,donor=map(inspect,(a,out.read_bytes(),w))
        refnotes=reference["notes"]
        bs,cs,ws=score_case(case,baseline,candidate,donor,refnotes,receipt)
        oldnotes=inspect(prior_midi.read_bytes())
        oldscore=whole.scores(case,oldnotes,refnotes)
        reference_exact=(whole.canonical(oldscore["parity_pitch"])==whole.canonical(past["parity_pitch"])
            and whole.canonical(oldscore["parity_gm"])==whole.canonical(past["parity_program"])
            and whole.canonical(ev.annotation_comparison(case,refnotes))==whole.canonical(past["reference_truth"])
            and whole.canonical(ev.annotation_comparison(case,refnotes,True))==whole.canonical(proof["gm_annotation"]["upstream"]))
        baseline_exact=hashlib.sha256(a).hexdigest()==past["midi_sha256"]
        row=dict(id=name,track=track,source_sha256=case["source_sha256"],baseline_exact=baseline_exact,
                 historical_reference_exact=reference_exact,baseline=bs,candidate=cs,whole=ws,
                 prior_strict=past["diagnostic_parity_pass"],candidate_strict=whole.gate(cs["parity_pitch"],cs["parity_gm"]),
                 fresh_baseline_strict=whole.gate(bs["parity_pitch"],bs["parity_gm"]),
                 lost_groups=whole.lost_groups(case,baseline,candidate),receipt=receipt,pair=pair,
                 process=nr,reference_process=rr,
                 prior_midi_sha256=past["midi_sha256"],baseline_midi_sha256=hashlib.sha256(a).hexdigest(),
                 donor_midi_sha256=hashlib.sha256(w).hexdigest(),candidate_midi_sha256=ev.digest(out))
        rows.append(row)
        print("NATIVE_CONTEXT_PAIR_CASE",json.dumps(dict(id=name,baseline_exact=baseline_exact,reference_exact=reference_exact,
              strict=row["candidate_strict"],baseline_gm=bs["parity_gm"]["onset_f1"],candidate_gm=cs["parity_gm"]["onset_f1"],
              changed=receipt["changed"],lost=row["lost_groups"],rss_kib=nr["peak_rss_kib"],wall=nr["wall_seconds"]),allow_nan=False),flush=True)
        ev.write_json(evidence/(name+".pair-result.json"),row)
    require(ev.verify_models(work/"models")==models and ev.digest(host)==host_sha
            and ev.digest(prior_folder/"long-evaluation.json")==old_sha
            and ev.digest(prior_folder/"expanded-measurement.json")==prev_sha,"Source closure changed")
    expanded.check_stage(root,work,full)
    ev.write_json(evidence/"native-context-pair.json",dict(schema=SCHEMA,track=track,rows=rows,stage=stage,
                  native_sha256=host_sha,model_lock_sha256=ev.LOCK,source_commit=ev.SOURCE,
                  complete=True,release_accepted=False))


def aggregate(folder):
    rows=[]
    for track in expanded.TRACKS:
        d=folder/("native-context-pair-"+track)
        shard=ev.read_json(d/"native-context-pair.json")
        require(shard["schema"]==SCHEMA and shard["track"]==track and shard["complete"] is True
                and shard["source_commit"]==ev.SOURCE and shard["model_lock_sha256"]==ev.LOCK
                and shard["release_accepted"] is False,"Incomplete real cohort")
        cases=ev.read_json(d/"corpus.json")
        require([c["id"] for c in cases]==[r["id"] for r in shard["rows"]] and len(cases)==3,"Wrong shard")
        for case,row in zip(cases,shard["rows"],strict=True):
            n=row["id"]
            notes=[]
            for suffix,key in ((".baseline.mid","baseline_midi_sha256"),(".pair.mid","candidate_midi_sha256"),(".donor.mid","donor_midi_sha256")):
                path=d/(n+suffix)
                require(ev.digest(path)==row[key],"Retained MIDI changed")
                notes.append(ev.inspect_native_smf(path.read_bytes(),case["seconds"])["notes"])
            ref=ev.read_json(d/(n+".reference.json"))["notes"]
            a,b,w=score_case(case,*notes,ref,row["receipt"])
            require(whole.canonical((a,b,w))==whole.canonical((row["baseline"],row["candidate"],row["whole"]))
                    and row["lost_groups"]==whole.lost_groups(case,notes[0],notes[1])
                    and row["candidate_strict"]==whole.gate(b["parity_pitch"],b["parity_gm"]),"Actual quality changed")
            rows.append(row)
    require(len(rows)==30 and len({r["id"] for r in rows})==30,"Incomplete fixed cohort")
    metrics={}
    for scope_name in ("all",*expanded.TRACKS):
        subset=[r for r in rows if scope_name=="all" or r["track"]==scope_name]
        for kind in ("pitch","gm"):
            for key in ("onset_f1","offset_f1"):
                a,b=(statistics.mean(r[arm][kind][key] for r in subset) for arm in ("baseline","candidate"))
                metrics[scope_name+"."+kind+"."+key]=dict(baseline=a,candidate=b,delta=b-a,
                    passes=b+(.01 if scope_name=="all" else .03)+1e-12>=a)
    seam_regressions=[r["id"] for r in rows if any(r["candidate"]["seams"][key]>r["baseline"]["seams"][key]
        for key in ("missing_near_attacks","unmatched_near_attacks"))
        or r["candidate"]["seams"]["continuous_crossings"]<r["baseline"]["seams"]["continuous_crossings"]]
    report=dict(schema="pianino-native-context-pair-summary-v1",cases=len(rows),
                prior_strict=sum(r["prior_strict"] for r in rows),fresh_baseline_strict=sum(r["fresh_baseline_strict"] for r in rows),
                candidate_strict=sum(r["candidate_strict"] for r in rows),
                baseline_mismatches=[r["id"] for r in rows if not r["baseline_exact"]],
                reference_mismatches=[r["id"] for r in rows if not r["historical_reference_exact"]],
                strict_failures=[r["id"] for r in rows if not r["candidate_strict"]],
                lost_groups=[r["id"] for r in rows if r["lost_groups"]],seam_regressions=seam_regressions,
                metrics=metrics,rows=rows,independent_holdout=False,production_default_changed=False,release_accepted=False)
    report["qualifies_for_next_study"]=(report["candidate_strict"]==30 and not any(report[k] for k in
        ("baseline_mismatches","reference_mismatches","lost_groups","seam_regressions"))
        and all(m["passes"] for m in metrics.values()))
    ev.write_json(folder/"native-context-pair-summary.json",report)
    print("NATIVE_CONTEXT_PAIR_SUMMARY",json.dumps({k:v for k,v in report.items() if k not in ("rows","metrics")}),flush=True)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("action",choices=("preflight","measure","aggregate"))
    for name in ("root","work","host","source","prior-folder","full"):
        p.add_argument("--"+name,type=Path)
    p.add_argument("--track",choices=expanded.TRACKS)
    a=p.parse_args()
    if a.action=="preflight":
        preflight(a.host)
    elif a.action=="measure":
        run(a.root,a.work,a.host,a.source,a.prior_folder,a.full,a.track)
    else:
        aggregate(a.work)
