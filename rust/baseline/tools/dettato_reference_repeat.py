#!/usr/bin/env python3
"""Repeat the unchanged upstream on the exact 2416 reference mismatch.

Two fresh original processes per independent Linux runner. Compare note
multisets as well as complete scores. Do not reconstruct missing historical
upstream notes, tune a seed, or relax musical acceptance.
"""
import argparse
from collections import Counter
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import sys

import dettato_eval as ev
import dettato_musicnet_expanded as expanded
import dettato_instrument_scope as scope
from dettato_musicnet_verified import bounded_read

CASE="musicnet-2416-10206-893406"
TRACK="2416"
SCHEMA="pianino-upstream-reference-repeat-v1"
REPLICAS=("a","b")
ROUNDS=(1,2)
require=ev.require
canonical=expanded.canonical


def read(path):
    require(path.is_file() and not path.is_symlink() and 0<path.stat().st_size<=32*1024*1024,
            "Missing bounded evidence: "+path.name)
    return bounded_read(path)[0]


def notes_counter(rows,seconds,rate):
    require(type(rows) is list and 0<len(rows)<=200000,"Invalid reference notes")
    result=Counter()
    for n in rows:
        require(type(n) is dict and set(n)=={"on","off","pitch","program","drum","velocity"}
                and all(type(n[k]) in (float,int) and math.isfinite(n[k]) for k in ("on","off"))
                and 0<=n["on"]<n["off"]<=seconds+1/rate
                and type(n["pitch"]) is int and 0<=n["pitch"]<=127
                and type(n["program"]) is int and 0<=n["program"]<=127
                and type(n["drum"]) is bool and type(n["velocity"]) is int and 1<=n["velocity"]<=127,
                "Invalid reference event")
        # Canonical JSON distinguishes exact source values and keeps duplicates.
        result[canonical(n)]+=1
    return result


def note_delta(left,right):
    return dict(equal=left==right,common=sum((left&right).values()),
                removed=sum((left-right).values()),added=sum((right-left).values()),
                removed_rows=[dict(note=json.loads(k),count=v) for k,v in sorted((left-right).items())],
                added_rows=[dict(note=json.loads(k),count=v) for k,v in sorted((right-left).items())])


def fingerprint(counter):
    return hashlib.sha256(canonical(sorted(counter.items())).encode("utf-8")).hexdigest()


def scores(case,native,ref):
    return dict(annotation_pitch=ev.annotation_comparison(case,ref),
                annotation_gm=ev.annotation_comparison(case,ref,True),
                parity_pitch=ev.compare(ref,native),parity_gm=ev.compare(ref,native,True),
                reference_seams=ev.seam_report(case["truth"],ref,case["seconds"]))


def reference_notes(reference,case,dependencies=None):
    require(reference["engine"]=="upstream-2.0.1" and reference["source_commit"]==ev.SOURCE
            and reference["device"]=="cpu" and reference["threads"]==2
            and reference["input_sha256"]==case["source_sha256"]
            and abs(reference["seconds"]-case["seconds"])<=1/case["rate"]
            and (dependencies is None or reference["dependencies"]==dependencies),
            "Reference identity differs")
    return notes_counter(reference["notes"],case["seconds"],case["rate"])


def bind(folder,prior,fresh,full_path):
    full=read(full_path)
    _,plan_sha=expanded.load_plan()
    require(full["schema"]==expanded.SCHEMA and full["plan_sha256"]==plan_sha
            and full["case_count"]==30 and full["release_accepted"] is False,"Wrong frozen cohort")
    stage=read(folder/"expanded-stage.json")
    cases=read(folder/"corpus.json")
    previous,old_sha=bounded_read(prior/"long-evaluation.json")
    measured=read(prior/"expanded-measurement.json")
    require(previous["schema"]=="pianino-dettato-long-evaluation-v1"
            and previous["model_lock_sha256"]==ev.LOCK and previous["original_source_commit"]==ev.SOURCE
            and measured["schema"]=="pianino-musicnet-expanded-measurement-v1"
            and measured["evaluation_sha256"]==old_sha and measured["measurement_complete"] is True
            and measured["release_accepted"] is False and measured["heldout_confirmed"] is False
            and stage==measured["stage"] and stage["corpus_sha256"]==ev.digest(folder/"corpus.json")
            and stage["records"]==[r for r in full["records"] if r["track"]==TRACK]
            and stage["members"]==[r for r in full["members"] if r["track"]==TRACK],
            "Wrong original stage or prior report")
    windows=stage["records"][0]["windows"]
    require(len(cases)==3 and [c["id"] for c in cases]==[w["id"] for w in windows]
            ==[r["case"] for r in previous["results"]]==[r["id"] for r in measured["rows"]],
            "Wrong frozen case inventory")
    case=next(c for c in cases if c["id"]==CASE)
    window=next(w for w in windows if w["id"]==CASE)
    old=next(r for r in previous["results"] if r["case"]==CASE)
    measure=next(r for r in measured["rows"] if r["id"]==CASE)
    require(case["source_sha256"]==window["wav_sha256"]==old["source_sha256"]==measure["source_sha256"]
            and expanded.truth_hash(case["truth"])==window["truth_sha256"]==measure["truth_sha256"]
            and len(case["truth"])==window["notes"] and case["rate"]==window["rate"]
            and case["seconds"]==window["frames"]/window["rate"]
            and case["velocity_truth"]=="not-annotated" and old["measured"] is True
            and old["diagnostic_parity_pass"] is True,"Wrong exact 2416 control")
    midi=prior/(CASE+".long.mid")
    require(ev.digest(midi)==old["midi_sha256"]==measure["native_midi_sha256"],"Prior native MIDI changed")
    native=ev.inspect_native_smf(midi.read_bytes(),case["seconds"])["notes"]
    require(canonical(ev.annotation_comparison(case,native))==canonical(old["native_truth"])
            and canonical(ev.annotation_comparison(case,native,True))==canonical(measure["gm_annotation"]["native"]),
            "Prior native score differs")
    original=dict(annotation_pitch=old["reference_truth"],annotation_gm=measure["gm_annotation"]["upstream"],
                  parity_pitch=old["parity_pitch"],parity_gm=old["parity_program"],
                  reference_seams=old["reference_seams"])
    prior_fresh=read(fresh/"whole-context-result.json")
    require(prior_fresh["schema"]=="pianino-whole-context-measured-v1"
            and prior_fresh["track"]==TRACK and prior_fresh["stage"]==stage
            and prior_fresh["complete"] is True and prior_fresh["release_accepted"] is False
            and prior_fresh["original_source_commit"]==ev.SOURCE and prior_fresh["model_lock_sha256"]==ev.LOCK,
            "Wrong previously measured whole-context reference")
    result=next(r for r in prior_fresh["rows"] if r["id"]==CASE)
    require(result["reference_metrics_reproduced"] is False
            and result["source_sha256"]==case["source_sha256"]
            and result["baseline_midi_sha256"]==old["midi_sha256"],"Wrong reference mismatch witness")
    ref=read(fresh/(CASE+".reference.json"))
    prior_count=reference_notes(ref,case)
    current=scores(case,native,ref["notes"])
    require(canonical(current["parity_pitch"])==canonical(result["baseline"]["parity_pitch"])
            and canonical(current["parity_gm"])==canonical(result["baseline"]["parity_gm"])
            and original["annotation_pitch"]["predicted"]==200
            and len(ref["notes"])==201
            and canonical(current)!=canonical(original),"Known reference discrepancy not reproduced")
    return case,native,original,ref,prior_count


def weight_receipt(folder):
    r=read(folder/"weights.json")
    files=[dict(model=n,revision=v,file=f,bytes=s,sha256=h) for n,v,f,s,h in ev.pinned_files()]
    require(r["verified"] is True and r["lock_sha256"]==ev.LOCK and r["files"]==files,
            "Original model receipt differs")


def runner_identity():
    require(sys.platform.startswith("linux"),"Linux original CPU required")
    text=Path("/proc/cpuinfo").read_text(encoding="utf-8")
    lines=text.split("\n")
    names=sorted({v.split(":",1)[1].strip() for v in lines if v.startswith("model name") and ":" in v})
    flags=sorted({v.split(":",1)[1].strip() for v in lines if v.startswith("flags") and ":" in v})
    require(names and flags,"CPU provenance unavailable")
    return dict(machine=platform.machine(),models=names,flags=flags,
                logical_cpus=os.cpu_count(),affinity=sorted(os.sched_getaffinity(0)))


def check_round(folder,index,case,native,original,old_fresh,old_count):
    path=folder/f"repeat-{index}.reference.json"
    ref=read(path)
    count=reference_notes(ref,case,old_fresh["dependencies"])
    proc=read(folder/f"repeat-{index}.measurement.json")
    scope.process_succeeded(proc,CASE)
    metrics=scores(case,native,ref["notes"])
    return dict(round=index,reference_file_sha256=ev.digest(path),notes_sha256=fingerprint(count),
                count=len(ref["notes"]),matches_historical_metrics=canonical(metrics)==canonical(original),
                matches_previous_fresh_notes=count==old_count,
                prior_fresh_delta=note_delta(old_count,count),metrics=metrics,process=proc),count


def verify_run(folder,prior,fresh,full_path,replica):
    case,native,original,old_fresh,old_count=bind(folder,prior,fresh,full_path)
    weight_receipt(folder)
    receipt=read(folder/"runner.json")
    require(receipt["replica"]==replica and replica in REPLICAS
            and receipt["source_sha256"]==case["source_sha256"]
            and receipt["model_lock_sha256"]==ev.LOCK and receipt["source_commit"]==ev.SOURCE
            and receipt["cpu"]["models"] and receipt["cpu"]["flags"] and receipt["cpu"]["affinity"],
            "Invalid runner provenance")
    rounds=[]; counts=[]
    for index in ROUNDS:
        row,count=check_round(folder,index,case,native,original,old_fresh,old_count)
        rounds.append(row);counts.append(count)
    return dict(schema=SCHEMA,replica=replica,source_sha256=case["source_sha256"],
                model_lock_sha256=ev.LOCK,runner=receipt,rounds=rounds,
                same_runner_delta=note_delta(*counts),historical_reference_notes_retained=False,
                historical_acceptance_changed=False,release_accepted=False)


def run(root,work,source,prior,fresh,full,replica):
    stage,cases=expanded.check_stage(root,work,full)
    require([r["track"] for r in stage["records"]]==[TRACK],"Wrong fresh stage")
    folder=work/"evidence"
    case,*_=bind(folder,prior,fresh,full)
    models=ev.verify_models(work/"models")
    weight_receipt(folder)
    ev.write_json(folder/"runner.json",dict(replica=replica,cpu=runner_identity(),
        source_sha256=case["source_sha256"],source_commit=ev.SOURCE,model_lock_sha256=ev.LOCK))
    for index in ROUNDS:
        path=folder/(CASE+".reference.json")
        target=folder/f"repeat-{index}.reference.json"
        require(not path.exists() and not target.exists(),"Refusing to overwrite reference")
        proc,_=ev.measured([sys.executable,Path(ev.__file__).resolve(),"reference-child",
            "--work",work,"--source",source,"--case",CASE],folder,f"repeat-{index}",1200,
            scope.clean_environment(os.environ))
        scope.process_succeeded(proc,CASE)
        os.link(path,target)
        path.unlink()
        require(ev.verify_models(work/"models")==models,"Model inventory changed")
    expanded.check_stage(root,work,full)
    result=verify_run(folder,prior,fresh,full,replica)
    ev.write_json(folder/"reference-repeat.json",result)
    print("REFERENCE_REPEAT",json.dumps(dict(replica=replica,
        notes=[r["count"] for r in result["rounds"]],
        note_hashes=[r["notes_sha256"] for r in result["rounds"]],
        historical_matches=[r["matches_historical_metrics"] for r in result["rounds"]],
        same_runner_exact=result["same_runner_delta"]["equal"]),sort_keys=True),flush=True)


def aggregate(folder,prior,fresh,full):
    rows=[];counts=[]
    for replica in REPLICAS:
        evidence=folder/("reference-repeat-"+replica)
        result=verify_run(evidence,prior,fresh,full,replica)
        require(canonical(result)==canonical(read(evidence/"reference-repeat.json")),"Independent replica differs")
        rows.append(result)
        case,*_=bind(evidence,prior,fresh,full)
        counts.extend(reference_notes(read(evidence/f"repeat-{i}.reference.json"),case) for i in ROUNDS)
    between=[dict(left=i,right=j,delta=note_delta(counts[i],counts[j]))
             for i in range(2) for j in range(2,4)]
    report=dict(schema="pianino-upstream-reference-repeat-summary-v1",replicas=rows,
                processes=4,cross_runner_comparisons=between,
                all_exact=all(r["same_runner_delta"]["equal"] for r in rows) and all(r["delta"]["equal"] for r in between),
                historical_gate_unchanged=True,reference_determinism_generalized=False,
                numerical_cause_proven=False,production_default_changed=False,release_accepted=False)
    ev.write_json(folder/"reference-repeat-summary.json",report)
    print("REFERENCE_REPEAT_AGGREGATE",json.dumps(dict(processes=4,all_exact=report["all_exact"],
        within_runner=[r["same_runner_delta"]["equal"] for r in rows],
        between_runner=[r["delta"]["equal"] for r in between],
        historical_matches=[[r["matches_historical_metrics"] for r in p["rounds"]] for p in rows],
        note_counts=[[r["count"] for r in p["rounds"]] for p in rows]),sort_keys=True),flush=True)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("action",choices=("measure","aggregate"))
    for k in ("root","work","source","prior","fresh","full"):
        p.add_argument("--"+k,type=Path)
    p.add_argument("--replica",choices=REPLICAS)
    a=p.parse_args()
    if a.action=="measure":
        run(a.root,a.work,a.source,a.prior,a.fresh,a.full,a.replica)
    else:
        aggregate(a.work,a.prior,a.fresh,a.full)
